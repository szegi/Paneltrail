// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Settings for models: which ones are used, downloads, and lists of models.

use crate::lang::tr;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use super::CbzApp;
use super::groups::StopTarget;
use super::model_choice::{self, choose, row};
use super::settings_notes::with_note;
use super::translation_ways::{self, name_and_about};
use crate::analysis::Downloadable;
use crate::hotkeys::{self, Action};
use crate::options::Tab;
use crate::panels::DetectorKind;
use crate::state::AppSettings;
use crate::translate::{self, Engine, ModelSource, Reader, TranslationSettings};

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
        with_note(ui, &note, |ui| {
            row(ui, "Model:", |ui| choose(ui, "detector", detector, lines));
        });
        model_choice::facts_below(ui, &facts);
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

    pub(super) fn draw_model_list(&mut self, ui: &mut egui::Ui) {
        let running = |state: &DownloadState| matches!(state, DownloadState::Running { .. });
        let busy = self.downloads.states.values().any(running);
        if let Some(item) = self.downloads.manager.show(ui, &self.settings, busy) {
            self.start_download(item);
        }
        let active: Vec<Downloadable> = self.downloads.states.keys().copied().collect();
        // Shown in its own row above.
        for item in active.into_iter().filter(|i| *i != Downloadable::Segmenter) {
            self.draw_download_button(ui, item);
        }
    }
}

impl CbzApp {
    /// To be called after keys or addresses could be changed; `before` is how they were.
    pub(super) fn after_keys(
        &mut self,
        ctx: &egui::Context,
        before: &TranslationSettings,
        fetch: Option<ModelSource>,
    ) {
        let now = &self.settings.translation;
        let lists = &mut self.downloads.lists.lists;
        // An answer to another key or address says nothing of this one.
        if now.openai_base_url != before.openai_base_url || now.keys.openai != before.keys.openai {
            lists.remove(&ModelSource::OpenAiCompatible);
        }
        if now.keys.claude != before.keys.claude {
            lists.remove(&ModelSource::Claude);
        }
        if now.keys.gemini != before.keys.gemini {
            lists.remove(&ModelSource::Gemini);
        }
        if let Some(source) = fetch {
            self.fetch_models(source, ctx);
        }
    }

    pub(super) fn go_to_tab(&mut self, tab: Tab) {
        self.settings_ui.tab = tab;
        self.settings_ui.search.clear();
    }

    /// Every use of a model with the one that is chosen, each leading to where it is set.
    pub(super) fn draw_model_use(&mut self, ui: &mut egui::Ui) {
        let mut asked = None;
        for (name, model, here, tab) in models_in_use(&self.settings) {
            if use_row(ui, name, &used(&model, here, "›")).clicked() {
                asked = Some(tab);
            }
        }
        if let Some(tab) = asked {
            self.go_to_tab(tab);
        }
        self.draw_extraction_use(ui);
    }

    /// Cutting out objects has one model and nothing to choose: its row gets the model itself.
    fn draw_extraction_use(&mut self, ui: &mut egui::Ui) {
        let item = Downloadable::Segmenter;
        let here = item.is_installed();
        let begun = self.downloads.states.contains_key(&item);
        let offer = tr(format!("Download ({} MB)", item.megabytes()));
        let model = used("MobileSAM", here, if here || begun { "" } else { &offer });
        let note = format!(
            "Press {} (or Extract) and click objects to cut them out with MobileSAM; they collect \
             in the cut-outs window, where you can arrange, export, copy or open them in your \
             image editor.",
            hotkeys::primary_label(Action::ToggleExtract)
        );
        let row = use_row(ui, "Object extraction", &model).on_hover_text(tr(note));
        if begun {
            self.draw_download_button(ui, item);
        } else if row.clicked() && !here {
            self.start_download(item);
        }
    }
}

/// The name of a model, whether it is there, and what a click on its row does.
fn used(model: &str, here: bool, click: &str) -> String {
    let missing = if here {
        String::new()
    } else {
        format!(" ({})", tr("not downloaded"))
    };
    format!("{model}{missing}  {click}").trim_end().to_owned()
}

fn use_row(ui: &mut egui::Ui, name: &str, model: &str) -> egui::Response {
    let button = egui::Button::new(tr(name))
        .right_text(egui::RichText::new(model).weak())
        .truncate()
        .min_size(egui::vec2(ui.available_width(), 32.0));
    ui.add(button)
}

/// What a model is used for, its name, whether it is there, and the tab it is chosen on.
fn models_in_use(settings: &AppSettings) -> Vec<(&'static str, String, bool, Tab)> {
    let short = |label: &str| name_and_about(&tr(label)).0.to_owned();
    let served = |reader: Reader, model: &str| {
        if model.is_empty() {
            short(reader.label())
        } else {
            model.to_owned()
        }
    };
    let t = &settings.translation;
    let reads = t.reader != Reader::LocalManga || Downloadable::OfflineReader.is_installed();
    let mut translators = translation_ways::needed(t).into_iter();
    let translates =
        translators.all(|item| !matches!(item, Downloadable::Translator(_)) || item.is_installed());
    let translator = match t.engine {
        Engine::SameAsReader => served(t.reader, &t.reader_model),
        engine if engine.has_model() && !t.engine_model.is_empty() => t.engine_model.clone(),
        engine => short(engine.label()),
    };
    let voice = settings.speech.voice;
    let packs = voice.packs();
    let speaks = packs.is_empty() || packs.iter().any(|pack| pack.is_installed());
    let finder = settings.detector;
    let finds = finder.pack().is_none_or(|pack| pack.is_installed());
    let xray = &settings.xray;
    let mut uses = vec![
        ("Finding panels", short(finder.label()), finds, Tab::Panels),
        (
            "Reading balloons",
            served(t.reader, &t.reader_model),
            reads,
            Tab::Balloons,
        ),
        ("Translation", translator, translates, Tab::Translation),
        ("Reading aloud", short(voice.label()), speaks, Tab::Voice),
        (
            "X-ray view",
            served(xray.describer, &xray.model),
            true,
            Tab::Xray,
        ),
    ];
    for (on, name, model, item, tab) in [
        (
            settings.depth_effect,
            "Depth effect",
            "Depth Anything",
            Downloadable::DepthModel,
            Tab::Look,
        ),
        (
            settings.cleanup.colorize,
            "Coloring",
            "Manga Colorization v2",
            Downloadable::Colorizer,
            Tab::Look,
        ),
        (
            settings.cleanup.upscale,
            "Enlarging pages",
            "Real-ESRGAN",
            Downloadable::Upscaler,
            Tab::Look,
        ),
        (
            settings.library.like_names,
            "Series",
            "EmbeddingGemma 2",
            Downloadable::SeriesNames,
            Tab::Library,
        ),
    ] {
        if on {
            uses.push((name, model.to_owned(), item.is_installed(), tab));
        }
    }
    let library = &settings.library;
    if library.model_names {
        let model = served(library.namer, &library.namer_model);
        uses.push(("Names of series", model, true, Tab::Library));
    }
    uses
}

/// A field for a key, which may also stand in the environment.
pub(super) fn key_row(ui: &mut egui::Ui, label: &str, key: &mut String, env: &str) {
    row(ui, label, |ui| {
        let field = egui::TextEdit::singleline(key).password(true);
        let field = field.hint_text(tr(format!("or set {env}")));
        ui.add(field.desired_width(f32::INFINITY));
    });
}

/// Server addresses and API keys of the reader, the translator, or both.
pub(super) fn key_or_server_rows(
    ui: &mut egui::Ui,
    t: &mut TranslationSettings,
    of_reader: bool,
    of_engine: bool,
) {
    let (reader, engine) = (t.reader, t.engine);
    let uses = |r: Reader, e: Engine| of_reader && reader == r || of_engine && engine == e;
    if uses(Reader::OpenAiCompatible, Engine::OpenAiCompatible) {
        row(ui, "Server URL:", |ui| {
            let url = egui::TextEdit::singleline(&mut t.openai_base_url);
            ui.add(url.desired_width(f32::INFINITY));
        });
        ui.horizontal_wrapped(|ui| {
            for (name, url) in translate::OPENAI_COMPATIBLE_PRESETS {
                if ui.button(tr(*name)).on_hover_text(*url).clicked() {
                    t.openai_base_url = url.to_string();
                }
            }
        });
    }
    if of_engine && engine == Engine::LibreTranslate {
        row(ui, "LibreTranslate URL:", |ui| {
            let url = egui::TextEdit::singleline(&mut t.libretranslate_url);
            ui.add(url.desired_width(f32::INFINITY));
        });
    }
    if uses(Reader::Claude, Engine::Claude) {
        key_row(
            ui,
            "Anthropic API key:",
            &mut t.keys.claude,
            "ANTHROPIC_API_KEY",
        );
    }
    if uses(Reader::Gemini, Engine::Gemini) {
        key_row(ui, "Gemini API key:", &mut t.keys.gemini, "GEMINI_API_KEY");
    }
    if uses(Reader::OpenAiCompatible, Engine::OpenAiCompatible) {
        key_row(
            ui,
            "Server API key:",
            &mut t.keys.openai,
            "OPENAI_API_KEY for api.openai.com",
        );
    }
    if of_engine && engine == Engine::DeepL {
        key_row(ui, "DeepL API key:", &mut t.keys.deepl, "DEEPL_API_KEY");
    }
    if of_engine && engine == Engine::GoogleCloud {
        key_row(
            ui,
            "Google Cloud API key:",
            &mut t.keys.google,
            "GOOGLE_TRANSLATE_API_KEY",
        );
    }
    if of_engine && engine == Engine::LibreTranslate {
        key_row(
            ui,
            "LibreTranslate key (optional):",
            &mut t.keys.libretranslate,
            "LIBRETRANSLATE_API_KEY",
        );
    }
}

/// The model of a service or server, and whether its key works. Returns true when the user asks
/// for the models there are.
pub(super) fn model_rows(
    ui: &mut egui::Ui,
    id: &str,
    source: ModelSource,
    model: &mut String,
    suggested: &[&str],
    list: Option<&ModelList>,
) -> bool {
    if source == ModelSource::OpenAiCompatible {
        // Every server has models of its own.
        return row(ui, "Model:", |ui| {
            model_picker(ui, id, model, suggested, list)
        });
    }
    row(ui, "Model:", |ui| {
        model_field(ui, id, model, suggested, list)
    });
    ui.horizontal_wrapped(|ui| {
        let loading = matches!(list, Some(ModelList::Loading));
        let check = ui.add_enabled(!loading, egui::Button::new(tr("Check the key")));
        match list {
            Some(ModelList::Loading) => {
                ui.spinner();
            }
            Some(ModelList::Ready(_)) => {
                ui.label(format!("✔ {}", tr("The key works")));
            }
            Some(ModelList::Failed(message)) => {
                ui.colored_label(ui.visuals().error_fg_color, tr(message));
            }
            None => {}
        }
        check.clicked()
    })
    .inner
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
            model_field(ui, id, model, suggested, fetched);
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

/// The name of a model, to type or to pick.
fn model_field(
    ui: &mut egui::Ui,
    id: &str,
    model: &mut String,
    suggested: &[&str],
    fetched: Option<&ModelList>,
) {
    ui.add(egui::TextEdit::singleline(model).desired_width(180.0));
    ui.menu_button(tr("..."), |ui| {
        egui::ScrollArea::vertical()
            .id_salt(id)
            .max_height(320.0)
            .show(ui, |ui| {
                let names: Vec<&str> = match fetched {
                    Some(ModelList::Ready(names)) => names.iter().map(String::as_str).collect(),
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
}
