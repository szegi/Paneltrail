//! The list of downloaded models in Settings: what they are for, how much space they take,
//! whether the files are still as published, and deleting the ones that are not needed.

use crate::analysis::Downloadable;
use crate::lang::tr;
use crate::models::{self, ModelPack};
use crate::panels::DetectorKind;
use crate::state::AppSettings;
use crate::translate::offline::OfflinePack;
use crate::translate::{Engine, Reader};
use eframe::egui;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// How long the sizes on the list are believed.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// A model with all its files. No file belongs to two of them.
struct Model {
    name: String,
    purpose: &'static str,
    files: Vec<ModelPack>,
    /// What to ask for to get missing files again.
    item: Downloadable,
}

fn all_models() -> Vec<Model> {
    let own = |packs: &[ModelPack]| -> Vec<ModelPack> {
        let shared = models::COMIC_TEXT_DETECTOR;
        packs.iter().copied().filter(|p| *p != shared).collect()
    };
    let mut list: Vec<Model> = DetectorKind::ALL
        .into_iter()
        .filter_map(|kind| {
            Some(Model {
                name: kind.label().to_owned(),
                purpose: "Finds panels",
                files: vec![kind.pack()?],
                item: Downloadable::Detector(kind),
            })
        })
        .collect();
    let mut add = |name: &str, purpose, files, item| {
        list.push(Model {
            name: name.to_owned(),
            purpose,
            files,
            item,
        });
    };
    add(
        "Speech balloon finder",
        "Bubble pop, cards and offline reading",
        vec![models::COMIC_TEXT_DETECTOR],
        Downloadable::BalloonFinder,
    );
    add(
        "PaddleOCR",
        "Reads text offline",
        own(&models::OFFLINE_READER),
        Downloadable::OfflineReader,
    );
    add(
        "Manga OCR",
        "Reads Japanese offline",
        own(&models::LOCAL_MANGA_READER),
        Downloadable::MangaReader,
    );
    add(
        "MobileSAM",
        "Cuts out objects",
        models::SEGMENTER.to_vec(),
        Downloadable::Segmenter,
    );
    add(
        "Depth Anything",
        "Depth effect",
        vec![models::DEPTH_ANYTHING],
        Downloadable::DepthModel,
    );
    add(
        "Real-ESRGAN",
        "Enlarges low-res pages",
        vec![models::UPSCALER],
        Downloadable::Upscaler,
    );
    add(
        "Manga Colorization v2",
        "Colors black-and-white pages",
        vec![models::COLORIZER],
        Downloadable::Colorizer,
    );
    add(
        "EmbeddingGemma 2",
        "Joins series in the library",
        models::SERIES_NAMES.to_vec(),
        Downloadable::SeriesNames,
    );
    let single = [
        OfflinePack::Nllb,
        OfflinePack::M2m100,
        OfflinePack::EuroLlm,
        OfflinePack::Gemma3,
        OfflinePack::HyMt,
        OfflinePack::Lfm2Small,
        OfflinePack::Lfm2,
        OfflinePack::SmolLm2Small,
        OfflinePack::SmolLm2,
        OfflinePack::Phi4Mini,
    ];
    for voice in crate::speech::Voice::ALL {
        for pack in voice.packs() {
            add(
                &pack.label(),
                "Reads balloons aloud",
                pack.files(),
                Downloadable::Voice(pack),
            );
        }
    }
    for pack in OfflinePack::all_opus().chain(single) {
        add(
            &pack.label(),
            "Translates offline",
            pack.packs(),
            Downloadable::Translator(pack),
        );
    }
    list
}

/// Whether the current settings can make use of a model. Balloons and cut-outs have no switch,
/// so their models always count as needed.
fn is_needed(item: Downloadable, settings: &AppSettings) -> bool {
    let translation = &settings.translation;
    let offline = translation.reader == Reader::LocalManga;
    match item {
        Downloadable::Detector(kind) => settings.detector == kind,
        Downloadable::BalloonFinder | Downloadable::Segmenter => true,
        Downloadable::OfflineReader | Downloadable::MangaReader => offline,
        Downloadable::DepthModel => settings.depth_effect,
        Downloadable::Upscaler => settings.cleanup.upscale,
        Downloadable::Colorizer => settings.cleanup.colorize,
        Downloadable::SeriesNames => settings.library.like_names,
        Downloadable::Translator(OfflinePack::Opus(index)) => {
            let (from, to, _) = models::OPUS_MT[index as usize];
            let target = crate::translate::iso_code(&translation.target_language);
            let source = crate::translate::iso_code(&translation.source_language);
            // Other pairs go through English.
            let leads_there = Some(to) == target || (to == "en" && Some(from) != target);
            let comes_from = source.is_none_or(|source| source == from || from == "en");
            translation.engine == Engine::OpusMt && leads_there && comes_from
        }
        Downloadable::Translator(pack) => translation.engine.single_pack() == Some(pack),
        Downloadable::Voice(pack) => settings.speech.on && settings.speech.voice == pack.voice(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verdict {
    Good,
    Damaged,
}

enum Note {
    Progress(u64),
    Checked(&'static str, Result<Verdict, String>),
}

/// Files being checked; dropping it stops the work.
struct Check {
    notes: Receiver<Note>,
    stop: Arc<AtomicBool>,
    done: u64,
    total: u64,
}

impl Drop for Check {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Deletion {
    One(Downloadable),
    Unneeded,
}

#[derive(Default)]
pub struct Manager {
    /// Bytes on the disk for each file that is there, by local name.
    sizes: HashMap<&'static str, u64>,
    /// Unfinished downloads, and everything else that lies in the folder.
    left_over: u64,
    others: u64,
    looked: Option<Instant>,
    verdicts: HashMap<&'static str, Verdict>,
    check: Option<Check>,
    asked: Option<Deletion>,
    message: Option<String>,
}

impl Manager {
    fn look(&mut self, list: &[Model]) {
        if self.looked.is_some_and(|at| at.elapsed() < LOOK_EVERY) {
            return;
        }
        self.looked = Some(Instant::now());
        let files = list.iter().flat_map(|m| &m.files);
        self.sizes = files
            .filter_map(|f| Some((f.local_name, std::fs::metadata(f.path()).ok()?.len())))
            .collect();
        (self.left_over, self.others) = (0, 0);
        visit(&models::models_dir(), &mut |path, size| {
            if is_left_over(path) {
                self.left_over += size;
            } else {
                self.others += size;
            }
        });
        self.others = self.others.saturating_sub(self.sizes.values().sum());
        let sizes = &self.sizes;
        self.verdicts.retain(|name, _| sizes.contains_key(name));
    }

    fn size_of(&self, model: &Model) -> u64 {
        let sizes = model.files.iter().map(|f| self.sizes.get(f.local_name));
        sizes.flatten().sum()
    }

    fn start_check(&mut self, ctx: &egui::Context, files: Vec<ModelPack>) {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, notes) = mpsc::channel();
        self.message = None;
        self.verdicts.clear();
        self.check = Some(Check {
            notes,
            stop: stop.clone(),
            done: 0,
            total: files.iter().map(|f| self.sizes[f.local_name]).sum(),
        });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for file in files {
                let sum = models::sha256_of(&file.path(), |bytes| {
                    let _ = tx.send(Note::Progress(bytes));
                    ctx.request_repaint();
                    !stop.load(Ordering::Relaxed)
                });
                let verdict = match sum {
                    Ok(None) => return,
                    Ok(Some(sum)) if sum == file.sha256() => Ok(Verdict::Good),
                    Ok(Some(_)) => Ok(Verdict::Damaged),
                    Err(e) => Err(format!("Cannot read {}: {e}", file.local_name)),
                };
                if tx.send(Note::Checked(file.local_name, verdict)).is_err() {
                    return;
                }
            }
            ctx.request_repaint();
        });
    }

    fn take_notes(&mut self) {
        let Some(check) = &mut self.check else { return };
        loop {
            match check.notes.try_recv() {
                Ok(Note::Progress(bytes)) => check.done += bytes,
                Ok(Note::Checked(name, Ok(verdict))) => {
                    self.verdicts.insert(name, verdict);
                }
                Ok(Note::Checked(_, Err(message))) => self.message = Some(message),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }
        self.check = None;
        if self.message.is_none() {
            let bad = self.verdicts.values();
            let bad = bad.filter(|v| **v == Verdict::Damaged).count();
            self.message = Some(match bad {
                0 => "All files are as published.".to_owned(),
                1 => "One file is damaged or was changed.".to_owned(),
                n => format!("{n} files are damaged or were changed."),
            });
        }
    }

    fn delete(&mut self, files: &[ModelPack]) {
        let mut failed = None;
        for file in files {
            models::unload(&file.path());
            match remove(&models::models_dir(), file.local_name) {
                Ok(()) => {
                    self.verdicts.remove(file.local_name);
                }
                Err(e) => failed = Some(format!("Cannot delete {}: {e}", file.local_name)),
            }
        }
        self.message = failed;
        self.looked = None;
    }

    /// Draws the list. `busy` while something is being downloaded. Gives back what to download.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        settings: &AppSettings,
        busy: bool,
    ) -> Option<Downloadable> {
        let list = all_models();
        self.look(&list);
        self.take_notes();
        let present: Vec<&Model> = list.iter().filter(|m| self.size_of(m) > 0).collect();
        let total: u64 = self.sizes.values().sum();
        let files: Vec<ModelPack> = present
            .iter()
            .flat_map(|m| &m.files)
            .filter(|f| self.sizes.contains_key(f.local_name))
            .copied()
            .collect();
        let unneeded: Vec<&&Model> = present
            .iter()
            .filter(|m| !is_needed(m.item, settings))
            .collect();

        let mut download = None;
        ui.label(tr(if present.is_empty() {
            "No models downloaded yet.".to_owned()
        } else {
            format!("{} models, {}", present.len(), readable(total))
        }));
        self.draw_models(ui, &present, settings, busy, &mut download);

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            self.draw_check(ui, &files, busy);
            self.draw_delete_unneeded(ui, &unneeded, busy);
            self.draw_left_over(ui, busy);
            let folder = models::models_dir();
            if folder.is_dir() && ui.button(tr("Open folder")).clicked() {
                self.message = crate::cutouts::open_path(&folder).err();
            }
        });
        if let Some(message) = &self.message {
            ui.label(tr(message));
        }
        if self.others > 0 {
            ui.label(weak(format!(
                "The folder also has {} in files that Paneltrail did not download.",
                readable(self.others)
            )));
        }
        download
    }

    fn draw_models(
        &mut self,
        ui: &mut egui::Ui,
        present: &[&Model],
        settings: &AppSettings,
        busy: bool,
        download: &mut Option<Downloadable>,
    ) {
        egui::Grid::new("downloaded_models")
            .num_columns(4)
            .striped(true)
            .spacing([14.0, 4.0])
            .show(ui, |ui| {
                for model in present {
                    let size = self.size_of(model);
                    ui.vertical(|ui| {
                        // Of one width: it would become as narrow as the longest word, and a long
                        // purpose would make the window wider.
                        ui.set_width(180.0);
                        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                        ui.label(tr(&model.name));
                        ui.label(weak(model.purpose.to_owned()));
                    })
                    .response
                    .on_hover_ui(|ui| self.describe(ui, model));
                    ui.label(tr(readable(size)));
                    self.draw_state(ui, model, settings, busy, download);
                    if self.asked == Some(Deletion::One(model.item)) {
                        ui.horizontal(|ui| {
                            // First, so that a double click on the button before deletes nothing.
                            if ui.button(tr("Keep")).clicked() {
                                self.asked = None;
                            }
                            if ui.button(tr("Delete")).clicked() {
                                self.asked = None;
                                self.delete(&model.files);
                            }
                        });
                    } else if ui
                        .add_enabled(!busy, egui::Button::new(tr("Delete...")).small())
                        .clicked()
                    {
                        self.asked = Some(Deletion::One(model.item));
                    }
                    ui.end_row();
                }
            });
    }

    /// Checking the files against their checksums, or the button that starts it.
    fn draw_check(&mut self, ui: &mut egui::Ui, files: &[ModelPack], busy: bool) {
        if let Some(check) = &self.check {
            let part = check.done as f32 / check.total.max(1) as f32;
            ui.add(
                egui::ProgressBar::new(part)
                    .desired_width(180.0)
                    .text(tr("Checking...")),
            );
            if ui.button(tr("Stop")).clicked() {
                self.check = None;
            }
        } else if !files.is_empty()
            && ui
                .add_enabled(!busy, egui::Button::new(tr("Check files (SHA-256)")))
                .on_hover_text(tr(
                    "Compares every file with the checksum published for it.",
                ))
                .clicked()
        {
            self.start_check(ui.ctx(), files.to_vec());
        }
    }

    /// Deleting the models nothing in the settings uses, after asking.
    fn draw_delete_unneeded(&mut self, ui: &mut egui::Ui, unneeded: &[&&Model], busy: bool) {
        if !unneeded.is_empty() {
            let size = readable(unneeded.iter().map(|m| self.size_of(m)).sum());
            if self.asked == Some(Deletion::Unneeded) {
                let names: Vec<&str> = unneeded.iter().map(|m| m.name.as_str()).collect();
                ui.label(tr(format!("Delete {} ({size})?", names.join(", "))));
                if ui.button(tr("Delete")).clicked() {
                    self.asked = None;
                    let files: Vec<ModelPack> =
                        unneeded.iter().flat_map(|m| &m.files).copied().collect();
                    self.delete(&files);
                }
                if ui.button(tr("Keep")).clicked() {
                    self.asked = None;
                }
            } else if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(tr(format!("Delete unused ({size})"))),
                )
                .on_hover_text(tr("Models that nothing in your current settings uses."))
                .clicked()
            {
                self.asked = Some(Deletion::Unneeded);
            }
        }
    }

    fn draw_left_over(&mut self, ui: &mut egui::Ui, busy: bool) {
        if self.left_over > 0
            && !busy
            && ui
                .button(tr(format!(
                    "Remove unfinished downloads ({})",
                    readable(self.left_over)
                )))
                .clicked()
        {
            visit(&models::models_dir(), &mut |path, _| {
                if is_left_over(path) {
                    let _ = std::fs::remove_file(path);
                }
            });
            self.looked = None;
        }
    }

    fn draw_state(
        &mut self,
        ui: &mut egui::Ui,
        model: &Model,
        settings: &AppSettings,
        busy: bool,
        download: &mut Option<Downloadable>,
    ) {
        let damaged: Vec<ModelPack> = model
            .files
            .iter()
            .filter(|f| self.verdicts.get(f.local_name) == Some(&Verdict::Damaged))
            .copied()
            .collect();
        let incomplete = model
            .files
            .iter()
            .any(|f| self.sizes.get(f.local_name) != Some(&f.bytes));
        if incomplete || !damaged.is_empty() {
            ui.vertical(|ui| {
                let text = if damaged.is_empty() {
                    "Incomplete"
                } else {
                    "Damaged"
                };
                ui.colored_label(ui.visuals().error_fg_color, tr(text));
                let button = egui::Button::new(tr("Download again")).small();
                if ui.add_enabled(!busy, button).clicked() {
                    self.delete(&damaged);
                    if self.message.is_none() {
                        *download = Some(model.item);
                    }
                }
            });
            return;
        }
        let good = |f: &ModelPack| self.verdicts.get(f.local_name) == Some(&Verdict::Good);
        let checked = model.files.iter().all(good);
        let state = match (is_needed(model.item, settings), checked) {
            (true, true) => "Checked",
            (true, false) => "",
            (false, true) => "Checked, unused",
            (false, false) => "Unused",
        };
        ui.label(egui::RichText::new(tr(state)).weak());
    }

    fn describe(&self, ui: &mut egui::Ui, model: &Model) {
        for file in &model.files {
            crate::theme::strong(ui, tr(file.local_name));
            ui.small(tr(format!("From huggingface.co/{}", file.repo)));
            ui.small(tr(format!("SHA-256 {}", file.sha256())));
        }
    }
}

fn weak(text: String) -> egui::RichText {
    egui::RichText::new(tr(text)).small().weak()
}

fn is_left_over(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "part")
}

/// Every file in the models folder and the folders in it.
fn visit(folder: &Path, seen: &mut impl FnMut(&Path, u64)) {
    let inside = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in inside(folder) {
        match entry.metadata() {
            Ok(m) if m.is_file() => seen(&entry.path(), m.len()),
            Ok(m) if m.is_dir() => {
                for entry in inside(&entry.path()) {
                    if let Some(m) = entry.metadata().ok().filter(|m| m.is_file()) {
                        seen(&entry.path(), m.len());
                    }
                }
            }
            _ => {}
        }
    }
}

/// Deletes one model file, and its folder once nothing is left in it.
fn remove(models: &Path, local_name: &str) -> std::io::Result<()> {
    let path = models.join(local_name);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    if let Some(folder) = path.parent().filter(|folder| *folder != models) {
        // Fails while there are other files in it.
        let _ = std::fs::remove_dir(folder);
    }
    Ok(())
}

fn readable(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => "less than 1 MB".to_owned(),
        1_000_000..1_000_000_000 => format!("{} MB", bytes.div_ceil(1_000_000)),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_is_listed_once_with_its_checksum() {
        let files: Vec<ModelPack> = all_models().into_iter().flat_map(|m| m.files).collect();
        let mut names: Vec<&str> = files.iter().map(|f| f.local_name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count);
        assert_eq!(count, include_str!("models.sha256").lines().count());
        for file in files {
            let sum = file.sha256();
            assert!(
                sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit()),
                "{}",
                file.local_name
            );
        }
    }

    #[test]
    fn only_alternatives_that_are_not_chosen_are_unneeded() {
        let mut settings = AppSettings {
            detector: DetectorKind::Heuristic,
            ..AppSettings::default()
        };
        let translator = |from: &str, to: &str| {
            let place = models::OPUS_MT
                .iter()
                .position(|m| (m.0, m.1) == (from, to));
            Downloadable::Translator(OfflinePack::Opus(place.unwrap() as u8))
        };
        settings.translation.engine = Engine::OpusMt;
        settings.translation.source_language = String::new();
        settings.translation.target_language = "German".to_owned();
        assert!(is_needed(translator("en", "de"), &settings));
        assert!(is_needed(translator("pl", "en"), &settings));
        assert!(!is_needed(translator("en", "fr"), &settings));
        assert!(!is_needed(translator("de", "en"), &settings));
        settings.translation.source_language = "Polish".to_owned();
        assert!(is_needed(translator("pl", "en"), &settings));
        assert!(!is_needed(translator("es", "en"), &settings));
        settings.translation.engine = Engine::Nllb;
        assert!(!is_needed(translator("en", "de"), &settings));
        assert!(is_needed(
            Downloadable::Translator(OfflinePack::Nllb),
            &settings
        ));
        assert!(is_needed(Downloadable::Segmenter, &settings));
        assert!(!is_needed(Downloadable::DepthModel, &settings));
        let voice = Downloadable::Voice(crate::speech::Pack::Supertonic);
        settings.speech.voice = crate::speech::Voice::Supertonic;
        assert!(!is_needed(voice, &settings), "reading aloud is off");
        settings.speech.on = true;
        assert!(is_needed(voice, &settings));
    }

    #[test]
    fn deleting_takes_the_folder_along_but_nothing_else() {
        let folder = std::env::temp_dir().join(format!("paneltrail-models-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("pair")).unwrap();
        for name in ["pair/a.onnx", "pair/b.onnx", "mine.onnx"] {
            std::fs::write(folder.join(name), b"abc").unwrap();
        }
        remove(&folder, "pair/a.onnx").unwrap();
        assert!(folder.join("pair/b.onnx").exists());
        remove(&folder, "pair/b.onnx").unwrap();
        assert!(!folder.join("pair").exists());
        // Already gone.
        remove(&folder, "pair/b.onnx").unwrap();
        assert!(folder.join("mine.onnx").exists());
        let sum = models::sha256_of(&folder.join("mine.onnx"), |_| true).unwrap();
        assert_eq!(
            sum.unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
