// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Settings for models: which ones are used, downloads, and lists of models.

use crate::lang::tr;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use super::CbzApp;
use super::groups::StopTarget;
use super::model_choice::{self, choose, row};
use super::settings_notes::with_note;
use crate::analysis::Downloadable;
use crate::hotkeys::{self, Action};
use crate::panels::DetectorKind;
use crate::translate::ModelSource;

pub(super) enum ModelList {
    Loading,
    Ready(Vec<String>),
    Failed(String),
}

pub(super) type ModelListReply = (ModelSource, Result<Vec<String>, String>);

/// The models each service offers, and the channel the lists arrive by.
pub(super) struct ModelLists {
    pub(super) lists: HashMap<ModelSource, ModelList>,
    pub(super) tx: Sender<ModelListReply>,
    pub(super) rx: Receiver<ModelListReply>,
}

impl Default for ModelLists {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            lists: HashMap::new(),
            tx,
            rx,
        }
    }
}

pub(super) enum DownloadState {
    Running { received: u64, total: u64 },
    Failed(String),
}

impl CbzApp {
    pub(super) fn draw_download_button(&mut self, ui: &mut egui::Ui, item: Downloadable) {
        let megabytes = item.megabytes();
        match self.downloads.states.get(&item) {
            Some(DownloadState::Running { received, total }) => {
                ui.add(
                    egui::ProgressBar::new(*received as f32 / (*total).max(1) as f32)
                        .text(tr(format!("Downloading {megabytes} MB...")))
                        .animate(true),
                );
            }
            _ if crate::lock::is_locked() => {
                ui.label(tr(super::locking::LOCKED));
            }
            state => {
                if let Some(DownloadState::Failed(message)) = state {
                    ui.colored_label(ui.visuals().error_fg_color, tr(message));
                }
                let sources: Vec<String> = item.packs().iter().map(|p| p.url()).collect();
                if ui
                    .button(tr(format!("Download ({megabytes} MB)")))
                    .on_hover_text(tr(sources.join("\n")))
                    .clicked()
                {
                    self.start_download(item);
                }
            }
        }
    }

    pub(super) fn start_download(&mut self, item: Downloadable) {
        if crate::lock::is_locked() {
            self.chrome.notice = Some(super::locking::LOCKED.into());
            return;
        }
        self.downloads.states.insert(
            item,
            DownloadState::Running {
                received: 0,
                total: item.bytes(),
            },
        );
        self.analyzer.download(item);
    }

    pub(super) fn draw_detector_settings(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.detector;
        let lines = model_choice::finders(self.direction.rtl());
        let find = |line: &&model_choice::Line<_>| line.value == before;
        let (facts, note) = lines
            .iter()
            .find(find)
            .map(|line| (line.facts.clone(), line.note.clone()))
            .unwrap_or_default();
        let detector = &mut self.settings.detector;
        row(ui, "Model:", |ui| choose(ui, "detector", detector, lines));
        model_choice::facts_below(ui, &facts);
        ui.label(egui::RichText::new(note).small().weak());
        let kind = self.settings.detector;
        if kind.pack().is_some_and(|pack| !pack.is_installed()) {
            self.draw_download_button(ui, Downloadable::Detector(kind));
        }
        if kind == DetectorKind::CustomYolo {
            self.draw_own_detector(ui);
        }
        if before != self.settings.detector {
            self.guide.pending_stop = Some(StopTarget::First);
        }
    }

    /// The file of a model of the reader's own.
    fn draw_own_detector(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button(tr("Choose...")).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("ONNX model", &["onnx", "ort"])
                    .pick_file()
            {
                self.settings.custom_model = Some(path);
                self.comic
                    .analysis
                    .forget_detector(DetectorKind::CustomYolo);
            }
            let file = self.settings.custom_model.as_ref();
            let label = file.map_or("No file chosen".to_string(), |p| p.display().to_string());
            ui.add(egui::Label::new(egui::RichText::new(tr(label)).small()).truncate());
        });
    }

    pub(super) fn draw_extraction_settings(&mut self, ui: &mut egui::Ui) {
        let note = format!(
            "Press {} (or Extract) and click objects to cut them out with MobileSAM; they collect \
             in the cut-outs window, where you can arrange, export, copy or open them in your \
             image editor.",
            hotkeys::primary_label(Action::ToggleExtract)
        );
        with_note(ui, &note, |ui| {
            ui.label(tr("Cuts objects out of the picture"));
        });
        let item = Downloadable::Segmenter;
        if item.is_installed() {
            ui.label(egui::RichText::new(tr("MobileSAM downloaded.")).small());
        } else {
            self.draw_download_button(ui, item);
        }
    }

    pub(super) fn draw_model_list(&mut self, ui: &mut egui::Ui) {
        let running = |state: &DownloadState| matches!(state, DownloadState::Running { .. });
        let busy = self.downloads.states.values().any(running);
        if let Some(item) = self.downloads.manager.show(ui, &self.settings, busy) {
            self.start_download(item);
        }
        let active: Vec<Downloadable> = self.downloads.states.keys().copied().collect();
        for item in active {
            self.draw_download_button(ui, item);
        }
    }
}

/// A field for a key, which may also stand in the environment.
pub(super) fn key_row(ui: &mut egui::Ui, label: &str, key: &mut String, env: &str) {
    row(ui, label, |ui| {
        let field = egui::TextEdit::singleline(key).password(true);
        let field = field.hint_text(tr(format!("or set {env}")));
        ui.add(field.desired_width(f32::INFINITY));
    });
}

/// A model name field with a pick list (fetched from the provider when available) and a
/// refresh button. Returns true when the user asks to fetch the provider's list.
pub(super) fn model_picker(
    ui: &mut egui::Ui,
    id: &str,
    model: &mut String,
    suggested: &[&str],
    fetched: Option<&ModelList>,
) -> bool {
    let mut fetch = false;
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(model).desired_width(180.0));
            ui.menu_button(tr("..."), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(id)
                    .max_height(320.0)
                    .show(ui, |ui| {
                        let names: Vec<&str> = match fetched {
                            Some(ModelList::Ready(names)) => {
                                names.iter().map(String::as_str).collect()
                            }
                            _ => suggested.to_vec(),
                        };
                        for name in names {
                            if ui.selectable_label(model == name, tr(name)).clicked() {
                                *model = name.to_string();
                                ui.close();
                            }
                        }
                    });
            })
            .response
            .on_hover_text(tr("Pick a model"));
            fetch = ui
                .button(tr("Refresh"))
                .on_hover_text(tr("Ask the provider which models are available"))
                .clicked();
        });
        match fetched {
            Some(ModelList::Loading) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(egui::RichText::new(tr("Fetching models...")).small());
                });
            }
            Some(ModelList::Ready(names)) => {
                ui.label(
                    egui::RichText::new(tr(format!("{} models available", names.len())))
                        .small()
                        .weak(),
                );
            }
            Some(ModelList::Failed(message)) => {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    egui::RichText::new(tr(message)).small(),
                );
            }
            None => {}
        }
    });
    fetch
}
