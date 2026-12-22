//! The clip studio: picking panels, previewing the film and saving it as a video or a GIF.

use super::{
    Change, ClipSettings, Export, Film, Kind, Movement, PREVIEW, Progress, Shape, scale_of,
    write_file,
};
use crate::archive::ComicArchive;
use crate::cards::{self, Pick};
use crate::cutouts::{open_path, to_color_image};
use crate::loader::guarded;
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};

struct Panel {
    page: usize,
    image: Arc<RgbaImage>,
    texture: egui::TextureHandle,
}

struct Preview {
    settings: ClipSettings,
    line: Option<String>,
    film: Film,
    texture: egui::TextureHandle,
    /// The moment the texture shows.
    time: f32,
}

/// A panel picture and the page it comes from.
type NumberedPanel = (usize, RgbaImage);

#[derive(Default)]
pub struct Studio {
    pub open: bool,
    loading: Option<Receiver<Result<Vec<NumberedPanel>, String>>>,
    panels: Vec<Panel>,
    rtl: bool,
    name: String,
    /// `None` until the reader writes one.
    citation: Option<String>,
    preview: Option<Preview>,
    paused: bool,
    time: f32,
    /// When the preview last moved on, by the clock of egui. A real clock, because the frames
    /// come only every 33 ms and making one can take longer, so the time between frames that
    /// egui guesses would play the clip slower than it is.
    ticked: Option<f64>,
    export: Option<Export>,
    written: Option<PathBuf>,
    message: Option<String>,
}

impl Studio {
    /// Opens the window with the picked panels, which are cut out in the background.
    pub fn start(
        &mut self,
        ctx: &egui::Context,
        comic: PathBuf,
        name: String,
        picks: Vec<(usize, Pick)>,
        rtl: bool,
    ) {
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let result = guarded(|| cut_panels(&comic, &picks));
            let _ = tx.send(result);
            repaint.request_repaint();
        });
        *self = Self {
            open: true,
            loading: Some(rx),
            rtl,
            name,
            ..Self::default()
        };
        ctx.send_viewport_cmd_to(Self::viewport(), egui::ViewportCommand::Focus);
    }

    fn viewport() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("paneltrail_clip")
    }

    pub fn show_window(&mut self, ctx: &egui::Context, settings: &mut ClipSettings) {
        if !self.open {
            return;
        }
        self.receive(ctx);
        let closed = ctx.show_viewport_immediate(
            Self::viewport(),
            egui::ViewportBuilder::default()
                .with_title("Paneltrail — clip")
                .with_inner_size([900.0, 760.0]),
            |ui, _| {
                self.ui(ui, settings);
                ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape))
            },
        );
        if closed {
            // This also stops what is being written.
            *self = Self::default();
        }
    }

    fn receive(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.loading = None;
            match result {
                Ok(panels) => {
                    let panels = panels.into_iter().map(|(page, image)| {
                        let shrink = (160.0 / image.width().max(image.height()) as f32).min(1.0);
                        let side = |v: u32| ((v as f32 * shrink) as u32).max(1);
                        let (w, h) = (side(image.width()), side(image.height()));
                        let small = image::imageops::thumbnail(&image, w, h);
                        let small = to_color_image(&small);
                        let options = egui::TextureOptions::LINEAR;
                        Panel {
                            page,
                            image: Arc::new(image),
                            texture: ctx.load_texture("clip_panel", small, options),
                        }
                    });
                    self.panels = panels.collect();
                }
                Err(message) => self.message = Some(message),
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
                Err(message) => format!("Could not write the clip: {message}"),
            });
        }
    }

    /// Where the panels are from.
    fn own_citation(&self) -> String {
        let pages = self.panels.iter().map(|panel| panel.page + 1);
        let (first, last) = (pages.clone().min(), pages.max());
        match (first, last) {
            (Some(first), Some(last)) if first < last => {
                format!("{} · p. {first}–{last}", self.name)
            }
            (Some(first), _) => format!("{} · p. {first}", self.name),
            _ => self.name.clone(),
        }
    }

    fn line_text(&self, settings: &ClipSettings) -> Option<String> {
        let text = self.citation.clone().unwrap_or_else(|| self.own_citation());
        let text = text.trim();
        (settings.citation && !text.is_empty()).then(|| text.to_owned())
    }

    fn film(&self, ctx: &egui::Context, settings: &ClipSettings, size: [u32; 2]) -> Film {
        let scale = scale_of(size, settings.shape);
        let line = self.line_text(settings).and_then(|text| {
            cards::draw_line(ctx, &text, cards::LINE_SIZE * scale, size[0] as f32 * 0.8)
        });
        let panels: Vec<_> = self.panels.iter().map(|p| p.image.clone()).collect();
        Film::new(&panels, size, settings, self.rtl, line)
    }

    fn ui(&mut self, ui: &mut egui::Ui, settings: &mut ClipSettings) {
        egui::Panel::top("clip_toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            self.draw_choices(ui, settings);
            self.draw_saving(ui, settings);
            ui.add_space(2.0);
        });
        egui::Panel::left("clip_panels")
            .resizable(false)
            .default_size(190.0)
            .show(ui, |ui| self.draw_panels(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_gray(40)))
            .show(ui, |ui| self.draw_preview(ui, settings));
    }

    fn draw_choices(&mut self, ui: &mut egui::Ui, settings: &mut ClipSettings) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut settings.kind, Kind::Video, "Video")
                .on_hover_text("An MP4 without sound, in full size and with movement");
            ui.selectable_value(&mut settings.kind, Kind::Gif, "GIF")
                .on_hover_text("Plays by itself everywhere. Smaller, and each panel stands still");
            ui.separator();
            for (shape, label, use_for) in Shape::ALL {
                let [w, h] = shape.size(settings.kind);
                ui.selectable_value(&mut settings.shape, shape, label)
                    .on_hover_text(format!("{w} × {h}. {use_for}"));
            }
            ui.separator();
            ui.add(
                egui::Slider::new(&mut settings.seconds, 1.0..=8.0)
                    .step_by(0.5)
                    .suffix(" s")
                    .text("per panel"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(settings.kind == Kind::Video, |ui| {
                ui.label("Movement:");
                let choices = [
                    (Movement::Still, "None", "The panels stand still"),
                    (
                        Movement::Zoom,
                        "Slow zoom",
                        "Comes a little closer, or goes back",
                    ),
                    (
                        Movement::Pan,
                        "Along the panel",
                        "Enlarges wide panels in a tall clip and moves along them",
                    ),
                ];
                for (movement, label, about) in choices {
                    ui.selectable_value(&mut settings.movement, movement, label)
                        .on_hover_text(about);
                }
            });
            ui.separator();
            ui.label("Next panel:");
            ui.selectable_value(&mut settings.change, Change::Slide, "Slides in");
            ui.selectable_value(&mut settings.change, Change::Fade, "Fades in");
            ui.selectable_value(&mut settings.change, Change::Cut, "At once");
        });
    }

    fn draw_saving(&mut self, ui: &mut egui::Ui, settings: &mut ClipSettings) {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut settings.citation, "Citation:")
                .on_hover_text("Write the comic and the pages on the clip");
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
                let ready = !self.panels.is_empty();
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
        let count = self.panels.len();
        let length = count as f32 * settings.seconds;
        let plural = if count == 1 { "panel" } else { "panels" };
        let hint = format!("{count} {plural}, {length:.1} seconds. Nothing is posted anywhere.");
        let text = self.message.as_deref().unwrap_or(&hint);
        ui.label(egui::RichText::new(text).small().weak());
    }

    fn draw_panels(&mut self, ui: &mut egui::Ui) {
        enum Order {
            Swap(usize, usize),
            Remove(usize),
        }
        let mut order = None;
        let count = self.panels.len();
        ui.add_space(6.0);
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, panel) in self.panels.iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.label(format!("{}. page {}", i + 1, panel.page + 1));
                    let size = panel.texture.size_vec2();
                    let size = size * (ui.available_width() / size.x).min(110.0 / size.y).min(1.0);
                    ui.image((panel.texture.id(), size));
                    ui.horizontal(|ui| {
                        let up = egui::Button::new("Up").small();
                        if ui.add_enabled(i > 0, up).clicked() {
                            order = Some(Order::Swap(i, i - 1));
                        }
                        let down = egui::Button::new("Down").small();
                        if ui.add_enabled(i + 1 < count, down).clicked() {
                            order = Some(Order::Swap(i, i + 1));
                        }
                        if ui.small_button("Remove").clicked() {
                            order = Some(Order::Remove(i));
                        }
                    });
                    ui.add_space(8.0);
                });
            }
        });
        match order {
            Some(Order::Swap(a, b)) => self.panels.swap(a, b),
            Some(Order::Remove(i)) => drop(self.panels.remove(i)),
            None => return,
        }
        self.preview = None;
    }

    fn draw_preview(&mut self, ui: &mut egui::Ui, settings: &ClipSettings) {
        let area = ui.available_rect_before_wrap().shrink(16.0);
        if self.panels.is_empty() {
            let text = match (&self.loading, &self.message) {
                (Some(_), _) => "Cutting out the panels...",
                (None, Some(message)) => message,
                (None, None) => "No panels left. Close this window and pick some.",
            };
            let font = egui::FontId::proportional(15.0);
            let color = egui::Color32::from_gray(200);
            ui.painter().text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                text,
                font,
                color,
            );
            return;
        }
        let ctx = ui.ctx().clone();
        let [w, h] = settings.shape.size(Kind::Video).map(|v| v as f32);
        let points = (area.width() / w).min(area.height() / h).max(0.01);
        let frame = egui::Rect::from_center_size(area.center(), egui::vec2(w, h) * points);

        let line = self.line_text(settings);
        let current = (self.preview.as_ref())
            .is_some_and(|preview| preview.settings == *settings && preview.line == line);
        if !current {
            let shrink = PREVIEW / w.max(h);
            let size = [w, h].map(|v| (v * shrink).round() as u32);
            let film = self.film(&ctx, settings, size);
            self.time %= film.seconds();
            let picture = to_color_image(&film.frame(self.time));
            let texture = ctx.load_texture("clip", picture, egui::TextureOptions::LINEAR);
            self.preview = Some(Preview {
                settings: settings.clone(),
                line,
                film,
                texture,
                time: self.time,
            });
        }
        let response = ui.interact(
            frame,
            ui.scope_id().with("clip_preview"),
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
        // Writing the file needs the processor more.
        if !self.paused && self.export.is_none() {
            let now = ui.input(|i| i.time);
            let passed = self
                .ticked
                .map_or(0.0, |then| (now - then) as f32)
                .clamp(0.0, 0.1);
            self.ticked = Some(now);
            self.time = (self.time + passed) % preview.film.seconds();
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        } else {
            self.ticked = None;
        }
        if preview.time != self.time {
            preview.time = self.time;
            let picture = to_color_image(&preview.film.frame(self.time));
            preview.texture.set(picture, egui::TextureOptions::LINEAR);
        }
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let painter = ui.painter();
        painter.image(preview.texture.id(), frame, uv, egui::Color32::WHITE);
        // How far it is.
        let mut bar = frame;
        bar.min.y = bar.max.y - 3.0;
        bar.set_width(frame.width() * self.time / preview.film.seconds());
        painter.rect_filled(bar, 0.0, egui::Color32::from_rgb(255, 170, 40));
    }

    fn save(&mut self, ctx: &egui::Context, settings: &ClipSettings) {
        let (about, ending) = match settings.kind {
            Kind::Video => ("MP4 video", "mp4"),
            Kind::Gif => ("Animated GIF", "gif"),
        };
        let name = cards::plain_name(&self.own_citation());
        let Some(path) = rfd::FileDialog::new()
            .add_filter(about, &[ending])
            .set_file_name(format!("{name}.{ending}"))
            .save_file()
        else {
            return;
        };
        self.message = None;
        self.written = None;
        // Its text needs the fonts of the window.
        let size = settings.shape.size(settings.kind);
        let film = self.film(ctx, settings, size);
        let progress = Arc::new(Progress::default());
        let (tx, result) = mpsc::channel();
        let (theirs, repaint) = (progress.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(write_file(&film, &path, &theirs));
            repaint.request_repaint();
        });
        self.export = Some(Export { progress, result });
    }
}

/// The picked panels, from pages as they are on screen.
fn cut_panels(comic: &Path, picks: &[(usize, Pick)]) -> Result<Vec<(usize, RgbaImage)>, String> {
    let archive = ComicArchive::open(comic)?;
    let mut last: Option<(usize, RgbaImage)> = None;
    let mut panels = Vec::new();
    for (page, pick) in picks {
        if last.as_ref().is_none_or(|(known, _)| known != page) {
            let image = match crate::retouch::finished(comic, *page) {
                Some(image) => image::DynamicImage::ImageRgb8(image),
                None => archive.decode_page(*page)?,
            };
            last = Some((*page, image.into_rgba8()));
        }
        if let Some((_, image)) = &last {
            panels.push((*page, cards::cut_panel(image, pick)));
        }
    }
    Ok(panels)
}
