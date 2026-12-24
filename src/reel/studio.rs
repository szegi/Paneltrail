//! The reel window: loading pages from the current one on, previewing the reel and saving it.

use super::film::{Reel, Source};
use super::render::Page;
use super::{Container, LENGTHS, ReelSettings, Shape, Shot, ends, most_shots, shots};
use crate::archive::ComicArchive;
use crate::cards;
use crate::clips::{Export, Progress, write_file};
use crate::cutouts::{open_path, to_color_image};
use crate::geometry::NormRect;
use crate::loader::guarded;
use crate::panels::{DetectorKind, PanelDetectors};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};

/// Longer side of the preview in pixels.
const PREVIEW: f32 = 640.0;
/// How many of its last seconds the preview shows when the end is chosen.
const END_SHOWN: f32 = 2.5;
/// Pages beyond this are not loaded, however few panels they have.
const MOST_PAGES: usize = 16;
/// Pages are made smaller than this on their longer side; more is never seen.
const LARGEST_PAGE: u32 = 3200;

/// What the reel is made of, as the reader's window knows it.
#[derive(Clone)]
pub struct Job {
    pub comic: PathBuf,
    pub name: String,
    pub first_page: usize,
    pub pages: usize,
    pub detector: DetectorKind,
    pub custom_model: Option<PathBuf>,
    /// Panels the window has found already, by page.
    pub known: HashMap<usize, Vec<NormRect>>,
    pub rtl: bool,
    /// Of the depth effect, 0..1.
    pub strength: f32,
}

struct Loading {
    result: Receiver<Result<Source, String>>,
    pages_done: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl Drop for Loading {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Preview {
    settings: ReelSettings,
    line: Option<String>,
    end: Option<Shot>,
    reel: Reel,
    texture: egui::TextureHandle,
    time: f32,
}

#[derive(Default)]
pub struct Studio {
    pub open: bool,
    job: Option<Job>,
    loading: Option<Loading>,
    source: Option<Arc<Source>>,
    /// Whether the loaded pages have depth maps.
    with_depth: bool,
    citation: Option<String>,
    preview: Option<Preview>,
    /// The last panel, if the reader chose it.
    end: Option<Shot>,
    /// The end was just chosen: the preview goes there.
    show_end: bool,
    paused: bool,
    time: f32,
    export: Option<Export>,
    written: Option<PathBuf>,
    message: Option<String>,
    typing: bool,
}

/// The depth effect needs its model.
fn depth_ready() -> bool {
    cfg!(feature = "onnx") && crate::models::DEPTH_ANYTHING.is_installed()
}

impl Studio {
    /// Opens the window and starts to load the pages from `job.first_page` on.
    pub fn start(&mut self, ctx: &egui::Context, job: Job, settings: &ReelSettings) {
        *self = Self {
            open: true,
            ..Self::default()
        };
        self.load(ctx, job, settings.depth && depth_ready());
        ctx.send_viewport_cmd_to(Self::viewport(), egui::ViewportCommand::Focus);
    }

    fn load(&mut self, ctx: &egui::Context, job: Job, depth: bool) {
        let (tx, result) = mpsc::channel();
        let pages_done = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (done, stopped, repaint, theirs) =
            (pages_done.clone(), stop.clone(), ctx.clone(), job.clone());
        std::thread::spawn(move || {
            let loaded = guarded(|| load_pages(&theirs, depth, &done, &stopped));
            let _ = tx.send(loaded);
            repaint.request_repaint();
        });
        self.loading = Some(Loading {
            result,
            pages_done,
            stop,
        });
        self.job = Some(job);
        self.with_depth = depth;
        self.source = None;
        self.preview = None;
    }

    fn viewport() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("paneltrail_reel")
    }

    pub fn show_window(&mut self, ctx: &egui::Context, settings: &mut ReelSettings) {
        if !self.open {
            return;
        }
        self.receive();
        // Depth maps are found only when they are wanted.
        if settings.depth
            && !self.with_depth
            && depth_ready()
            && self.export.is_none()
            && let Some(job) = self.job.clone()
        {
            self.load(ctx, job, true);
        }
        let closed = ctx.show_viewport_immediate(
            Self::viewport(),
            egui::ViewportBuilder::default()
                .with_title("Paneltrail — panel reel")
                .with_inner_size([820.0, 860.0]),
            |ui, _| {
                self.ui(ui, settings);
                crate::cards::asks_to_close(ui, &mut self.typing, self.export.is_some())
            },
        );
        if closed {
            // This also stops loading and writing.
            *self = Self::default();
        }
    }

    fn receive(&mut self) {
        if let Some(loaded) = self.loading.as_ref().and_then(|l| l.result.try_recv().ok()) {
            self.loading = None;
            match loaded {
                Ok(source) if source.pages.is_empty() => {
                    self.message = Some("There are no pages from here on.".into());
                }
                Ok(source) => self.source = Some(Arc::new(source)),
                Err(message) => self.message = Some(format!("Could not load the pages: {message}")),
            }
        }
        if let Some(result) = self.export.as_ref().and_then(|e| e.result.try_recv().ok()) {
            self.export = None;
            self.message = Some(match result {
                Ok(Some((path, bytes))) => {
                    let size = bytes as f32 / 1_048_576.0;
                    let message = format!("Saved {} ({size:.1} MB)", path.display());
                    self.written = Some(path);
                    message
                }
                Ok(None) => "Stopped.".into(),
                Err(message) => format!("Could not write the reel: {message}"),
            });
        }
    }

    /// The comic and the pages the reel shows.
    fn own_citation(&self) -> String {
        let name = self.job.as_ref().map_or("", |job| job.name.as_str());
        match self.preview.as_ref().and_then(|p| p.reel.page_numbers()) {
            Some((first, last)) if first < last => format!("{name} · p. {first}–{last}"),
            Some((first, _)) => format!("{name} · p. {first}"),
            None => name.to_owned(),
        }
    }

    fn line_text(&self, settings: &ReelSettings) -> Option<String> {
        let text = self.citation.clone().unwrap_or_else(|| self.own_citation());
        let text = text.trim();
        (settings.citation && !text.is_empty()).then(|| text.to_owned())
    }

    fn reel(
        &self,
        ctx: &egui::Context,
        source: Arc<Source>,
        settings: &ReelSettings,
        size: [u32; 2],
    ) -> Reel {
        let scale = size[0] as f32 / settings.shape.size()[0] as f32;
        let line = self.line_text(settings).and_then(|text| {
            cards::draw_line(ctx, &text, cards::LINE_SIZE * scale, size[0] as f32 * 0.8)
        });
        let mut settings = settings.clone();
        settings.depth &= self.with_depth;
        let strength = self.job.as_ref().map_or(0.5, |job| job.strength);
        Reel::new(source, size, &settings, strength, line, self.end)
    }

    fn ui(&mut self, ui: &mut egui::Ui, settings: &mut ReelSettings) {
        egui::Panel::top("reel_toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            self.draw_choices(ui, settings);
            self.draw_end(ui, settings);
            self.draw_saving(ui, settings);
            ui.add_space(2.0);
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_gray(40)))
            .show(ui, |ui| self.draw_preview(ui, settings));
    }

    fn draw_choices(&mut self, ui: &mut egui::Ui, settings: &mut ReelSettings) {
        ui.horizontal_wrapped(|ui| {
            for (shape, label, use_for) in Shape::ALL {
                let [w, h] = shape.size();
                ui.selectable_value(&mut settings.shape, shape, label)
                    .on_hover_text(format!("{w} × {h}. {use_for}"));
            }
            ui.separator();
            ui.selectable_value(&mut settings.container, Container::Mp4, "MP4")
                .on_hover_text("H.264, plays everywhere");
            ui.selectable_value(&mut settings.container, Container::Webm, "WebM")
                .on_hover_text("VP9, for the web. Needs ffmpeg to be installed");
            ui.separator();
            for seconds in LENGTHS {
                ui.selectable_value(&mut settings.seconds, seconds, format!("{seconds} s"));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut settings.overview, "Whole page first")
                .on_hover_text("Shows each page whole before the camera goes to its first panel");
            let ready = depth_ready();
            let hint = if ready {
                "Characters sway gently against the background"
            } else {
                "Needs the depth model: download it in Settings, under the depth effect"
            };
            ui.add_enabled(
                ready,
                egui::Checkbox::new(&mut settings.depth, "Depth effect"),
            )
            .on_hover_text(hint)
            .on_disabled_hover_text(hint);
        });
    }

    /// Where the reel ends.
    fn draw_end(&mut self, ui: &mut egui::Ui, settings: &ReelSettings) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let ends = ends(&source.stops, settings.overview, settings.seconds as f32);
        let name = |end: &Shot| {
            let page = source.numbers[end.page] + 1;
            let stops = &source.stops[end.page];
            match stops.iter().position(|stop| *stop == end.stop) {
                Some(panel) if stops.len() > 1 => {
                    format!("Page {page}, panel {} of {}", panel + 1, stops.len())
                }
                _ => format!("Page {page}"),
            }
        };
        let mut chosen = self.end;
        ui.horizontal_wrapped(|ui| {
            ui.label("Ends with:");
            let auto = format!("As much as fits into {} s", settings.seconds);
            let shown = match &self.end {
                Some(end) if ends.contains(end) => name(end),
                Some(end) => format!("{} (needs a longer reel)", name(end)),
                None => auto.clone(),
            };
            egui::ComboBox::from_id_salt("reel_end")
                .selected_text(shown)
                .width(220.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, None, auto);
                    for end in &ends {
                        ui.selectable_value(&mut chosen, Some(*end), name(end));
                    }
                });
            let here = ui.add_enabled(self.preview.is_some(), egui::Button::new("End here"));
            if here
                .on_hover_text("The panel in the preview becomes the last one")
                .clicked()
                && let Some(preview) = &self.preview
            {
                let shown = preview.reel.shown_until(self.time);
                let last = shown.iter().rev().find(|shot| ends.contains(shot));
                chosen = last.or(ends.first()).copied();
            }
        });
        if chosen != self.end {
            self.end = chosen;
            self.show_end = chosen.is_some();
        }
    }

    fn draw_saving(&mut self, ui: &mut egui::Ui, settings: &mut ReelSettings) {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut settings.citation, "Citation:")
                .on_hover_text("Write the comic and the pages on the reel");
            let mut text = self.citation.clone().unwrap_or_else(|| self.own_citation());
            let edit = egui::TextEdit::singleline(&mut text).desired_width(300.0);
            if ui.add_enabled(settings.citation, edit).changed() {
                self.citation = Some(text);
            }
            ui.separator();
            if let Some(export) = &self.export {
                let share = export.progress.done.load(Ordering::Relaxed) as f32 / 1000.0;
                ui.add(
                    egui::ProgressBar::new(share)
                        .desired_width(160.0)
                        .show_percentage(),
                );
                if ui.button("Stop").clicked() {
                    export.progress.stop.store(true, Ordering::Relaxed);
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(200));
            } else {
                let ready = self.source.is_some();
                if ui
                    .add_enabled(ready, egui::Button::new("Save..."))
                    .clicked()
                {
                    self.save(ui.ctx(), settings);
                }
                if let Some(path) = &self.written
                    && ui
                        .button("Open")
                        .on_hover_text("With the app that plays such files")
                        .clicked()
                    && let Err(message) = open_path(path)
                {
                    self.message = Some(message);
                }
            }
        });
        let hint = match &self.preview {
            Some(preview) => {
                let reel = &preview.reel;
                format!(
                    "{} shots, {:.1} seconds, 30 frames a second. Nothing is posted anywhere.",
                    reel.shots(),
                    reel.seconds()
                )
            }
            None => String::new(),
        };
        let text = self.message.as_deref().unwrap_or(&hint);
        ui.label(cards::message_text(ui, text));
    }

    fn draw_preview(&mut self, ui: &mut egui::Ui, settings: &ReelSettings) {
        let area = ui.available_rect_before_wrap().shrink(16.0);
        let Some(source) = self.source.clone() else {
            let text = match (&self.loading, &self.message) {
                (Some(loading), _) => {
                    let done = loading.pages_done.load(Ordering::Relaxed);
                    let what = if self.with_depth {
                        "Finding panels and depth"
                    } else {
                        "Finding panels"
                    };
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(200));
                    format!("{what}... {done} pages")
                }
                (None, Some(message)) => message.clone(),
                (None, None) => String::new(),
            };
            ui.painter().text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(15.0),
                egui::Color32::from_gray(200),
            );
            return;
        };
        let ctx = ui.ctx().clone();
        let [w, h] = settings.shape.size().map(|v| v as f32);
        let points = (area.width() / w).min(area.height() / h).max(0.01);
        let frame = egui::Rect::from_center_size(area.center(), egui::vec2(w, h) * points);

        let line = self.line_text(settings);
        let current = (self.preview.as_ref())
            .is_some_and(|p| p.settings == *settings && p.line == line && p.end == self.end);
        if !current {
            let shrink = PREVIEW / w.max(h);
            // Even sides, as video needs.
            let size = [w, h].map(|v| ((v * shrink / 2.0).round() as u32 * 2).max(2));
            let reel = self.reel(&ctx, source, settings, size);
            self.time %= reel.seconds().max(0.1);
            if std::mem::take(&mut self.show_end) {
                self.time = (reel.seconds() - END_SHOWN).max(0.0);
            }
            let picture = to_color_image(&reel.frame(self.time));
            let texture = ctx.load_texture("reel", picture, egui::TextureOptions::LINEAR);
            self.preview = Some(Preview {
                settings: settings.clone(),
                line,
                end: self.end,
                reel,
                texture,
                time: self.time,
            });
        }
        let response = ui.interact(
            frame,
            ui.scope_id().with("reel_preview"),
            egui::Sense::click(),
        );
        if response.clicked() {
            self.paused = !self.paused;
        }
        response.on_hover_text(if self.paused {
            "Click to play"
        } else {
            "Click to stop"
        });
        let Some(preview) = &mut self.preview else {
            return;
        };
        let length = preview.reel.seconds().max(0.1);
        // Writing the file needs the processor more.
        if !self.paused && self.export.is_none() {
            let passed = ui.input(|i| i.stable_dt).min(0.1);
            self.time = (self.time + passed) % length;
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
        if preview.time != self.time {
            preview.time = self.time;
            let picture = to_color_image(&preview.reel.frame(self.time));
            preview.texture.set(picture, egui::TextureOptions::LINEAR);
        }
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let painter = ui.painter();
        painter.image(preview.texture.id(), frame, uv, egui::Color32::WHITE);
        let mut bar = frame;
        bar.min.y = bar.max.y - 3.0;
        bar.set_width(frame.width() * self.time / length);
        painter.rect_filled(bar, 0.0, egui::Color32::from_rgb(255, 170, 40));
    }

    fn save(&mut self, ctx: &egui::Context, settings: &ReelSettings) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let ending = settings.container.ending();
        let name = cards::plain_name(&self.own_citation());
        let Some(path) = rfd::FileDialog::new()
            .add_filter(settings.container.about(), &[ending])
            .set_file_name(format!("{name} reel.{ending}"))
            .save_file()
        else {
            return;
        };
        let path = match cards::with_ending(path, &[ending]) {
            Ok(path) => path,
            Err(message) => {
                self.message = Some(message);
                return;
            }
        };
        self.message = None;
        self.written = None;
        // Its text needs the fonts of the window.
        let reel = self.reel(ctx, source, settings, settings.shape.size());
        let progress = Arc::new(Progress::default());
        let (tx, result) = mpsc::channel();
        let (theirs, repaint) = (progress.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(write_file(&reel, &path, &theirs));
            repaint.request_repaint();
        });
        self.export = Some(Export { progress, result });
    }
}

/// Loads pages from the first one on until there are enough shots for the longest reel, with
/// their stops in reading order and, if wanted, their depth.
fn load_pages(
    job: &Job,
    depth: bool,
    done: &AtomicUsize,
    stop: &AtomicBool,
) -> Result<Source, String> {
    let archive = ComicArchive::open(&job.comic)?;
    let mut detectors = PanelDetectors::new();
    #[cfg(feature = "onnx")]
    let mut model = depth.then(crate::depth::Model::default);
    #[cfg(not(feature = "onnx"))]
    let _ = depth;
    let wanted = most_shots(*LENGTHS.iter().max().unwrap_or(&60) as f32);
    let mut source = Source {
        pages: Vec::new(),
        numbers: Vec::new(),
        stops: Vec::new(),
        rtl: job.rtl,
    };
    let last = job.pages.min(job.first_page + MOST_PAGES);
    for number in job.first_page..last {
        if stop.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        let image = match crate::retouch::finished(&job.comic, number) {
            Some(image) => image::DynamicImage::ImageRgb8(image).into_rgba8(),
            None => archive.load_page(number)?,
        };
        let by_hand = crate::cuts::on(&job.comic, number);
        let is_cut = by_hand.is_some();
        let panels = match by_hand.or_else(|| job.known.get(&number).cloned()) {
            Some(panels) => panels,
            None => detectors
                .detect(&image, job.detector, job.custom_model.as_ref())
                .or_else(|_| detectors.detect(&image, DetectorKind::Heuristic, None))?,
        };
        let (w, h) = image.dimensions();
        let stops = crate::guided::stops(&panels, job.rtl);
        // What was cut by hand is not joined again.
        let stops = if is_cut {
            stops
        } else {
            crate::guided::regrouped(&stops, w as f32 / h.max(1) as f32)
        };
        #[cfg(feature = "onnx")]
        let map = match &mut model {
            Some(model) => Some(model.measure(&image, &stops)?),
            None => None,
        };
        #[cfg(not(feature = "onnx"))]
        let map = None;
        let shrink = (LARGEST_PAGE as f32 / w.max(h) as f32).min(1.0);
        let image = if shrink < 1.0 {
            let side = |v: u32| ((v as f32 * shrink).round() as u32).max(1);
            cards::resize(image, side(w), side(h))
        } else {
            image
        };
        source.pages.push(Page::new(image, map));
        source.numbers.push(number);
        source.stops.push(stops);
        done.fetch_add(1, Ordering::Relaxed);
        if shots(&source.stops, false).len() >= wanted {
            break;
        }
    }
    Ok(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `PANELTRAIL_TEST_COMIC=comic.cbz PANELTRAIL_TEST_PAGE=2 cargo test reel_of_real_comic --
    /// --ignored --nocapture`
    #[test]
    #[ignore]
    fn reel_of_real_comic() {
        let Ok(comic) = std::env::var("PANELTRAIL_TEST_COMIC") else {
            return;
        };
        let first_page = std::env::var("PANELTRAIL_TEST_PAGE").map_or(0, |p| p.parse().unwrap());
        let comic = PathBuf::from(comic);
        let pages = ComicArchive::open(&comic).unwrap().page_count();
        let job = Job {
            comic,
            name: "Test".into(),
            first_page,
            pages,
            detector: DetectorKind::Heuristic,
            custom_model: None,
            known: HashMap::new(),
            rtl: false,
            strength: 0.5,
        };
        let started = std::time::Instant::now();
        let source = load_pages(&job, false, &AtomicUsize::new(0), &AtomicBool::new(false));
        let source = Arc::new(source.unwrap());
        println!("{} pages in {:?}", source.pages.len(), started.elapsed());
        let out = std::env::temp_dir().join("paneltrail_reel");
        std::fs::create_dir_all(&out).unwrap();
        for (name, shape, container) in [
            ("tall.mp4", Shape::Tall, Container::Mp4),
            ("wide.webm", Shape::Wide, Container::Webm),
        ] {
            let settings = ReelSettings {
                shape,
                container,
                citation: false,
                ..ReelSettings::default()
            };
            let reel = Reel::new(source.clone(), shape.size(), &settings, 0.5, None, None);
            let started = std::time::Instant::now();
            let written = write_file(&reel, &out.join(name), &Progress::default());
            println!("{name}: {written:?} in {:?}", started.elapsed());
            written.unwrap();
        }
    }
}
