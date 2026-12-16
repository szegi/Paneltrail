//! Clips to share: a few panels one after the other, as an animated GIF or as a video. Every
//! panel stands on a blurred copy of itself. Videos are written by Windows itself, and by
//! `ffmpeg` on other systems.

use crate::archive::ComicArchive;
use crate::cards::{self, Format, Pick};
use crate::cutouts::{open_path, to_color_image};
use crate::loader::guarded;
use crate::retouch::by_rows;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    Video,
    Gif,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    #[default]
    Tall,
    Square,
    Wide,
}

impl Shape {
    const ALL: [(Self, &'static str, &'static str); 3] = [
        (Self::Tall, "9:16", "For stories, reels and shorts"),
        (Self::Square, "1:1", "For posts and chats"),
        (Self::Wide, "16:9", "For screens"),
    ];

    /// GIFs are kept small: they get large quickly.
    fn size(self, kind: Kind) -> [u32; 2] {
        match (self, kind) {
            (Self::Tall, Kind::Video) => [1080, 1920],
            (Self::Square, Kind::Video) => [1080, 1080],
            (Self::Wide, Kind::Video) => [1920, 1080],
            (Self::Tall, Kind::Gif) => [540, 960],
            (Self::Square, Kind::Gif) => [640, 640],
            (Self::Wide, Kind::Gif) => [960, 540],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Movement {
    Still,
    #[default]
    Zoom,
    /// Enlarges panels that do not have the shape of the clip and moves along them.
    Pan,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    Cut,
    Fade,
    #[default]
    Slide,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipSettings {
    pub kind: Kind,
    pub shape: Shape,
    pub movement: Movement,
    pub change: Change,
    /// How long each panel is shown.
    pub seconds: f32,
    /// Write the comic and the pages on the clip.
    pub citation: bool,
}

impl Default for ClipSettings {
    fn default() -> Self {
        Self {
            kind: Kind::Video,
            shape: Shape::Tall,
            movement: Movement::Zoom,
            change: Change::Slide,
            seconds: 2.5,
            citation: true,
        }
    }
}

impl ClipSettings {
    fn movement(&self) -> Movement {
        match self.kind {
            Kind::Video => self.movement,
            // Every moving frame would be one more full picture in the file.
            Kind::Gif => Movement::Still,
        }
    }

    /// Seconds that one panel takes to give way to the next.
    fn change_time(&self) -> f32 {
        match self.change {
            Change::Cut => 0.0,
            Change::Fade | Change::Slide => 0.4,
        }
    }
}

const FRAMES_PER_SECOND: u32 = 30;
/// Frames of a GIF in which one panel gives way to the next.
const GIF_STEPS: u32 = 6;
/// Share of the clip a panel fills at most.
const FIT: [f32; 2] = [0.94, 0.84];
/// Panels get blurry beyond this.
const MOST_ENLARGED: f32 = 3.2;
/// How much a slow zoom adds.
const ZOOM: f32 = 1.06;
/// Longer side of the preview in pixels.
const PREVIEW: f32 = 720.0;
/// More would make very large files.
pub const MOST_PANELS: usize = 24;

/// Left, top and size of a picture on the clip.
type Place = [f32; 4];

/// One panel, ready to be drawn.
struct Scene {
    back: RgbaImage,
    /// As large as it gets.
    picture: RgbaImage,
    from: Place,
    to: Place,
    /// Moves along the panel instead of only coming a little closer.
    travels: bool,
}

impl Scene {
    fn new(
        panel: &RgbaImage,
        at: usize,
        w: u32,
        h: u32,
        settings: &ClipSettings,
        rtl: bool,
    ) -> Self {
        let (fw, fh) = (w as f32, h as f32);
        let (pw, ph) = (panel.width() as f32, panel.height() as f32);
        // Measured on the full size, so that the preview shows the same.
        let full = settings.shape.size(Kind::Video)[0] as f32 / fw;
        let most = MOST_ENLARGED / full;
        let fitted = (fw * FIT[0] / pw).min(fh * FIT[1] / ph).min(most);
        let middle = |scale: f32| {
            let (dw, dh) = (pw * scale, ph * scale);
            [(fw - dw) / 2.0, (fh - dh) / 2.0, dw, dh]
        };
        let near = (fw / pw).max(fh / ph).min(fitted * 2.2).min(most);
        let travels = settings.movement() == Movement::Pan && near > fitted * 1.25;
        let (from, to) = if travels {
            let [x, y, dw, dh] = middle(near);
            // From one end to the other, with a little room beyond both.
            let ends = |start: f32, size: f32, room: f32| {
                let margin = room * 0.03;
                if size > room {
                    (margin, room - size - margin)
                } else {
                    (start, start)
                }
            };
            let (left, right) = ends(x, dw, fw);
            let (top, bottom) = ends(y, dh, fh);
            let (first, last) = if rtl { (right, left) } else { (left, right) };
            ([first, top, dw, dh], [last, bottom, dw, dh])
        } else if settings.movement() == Movement::Still {
            (middle(fitted), middle(fitted))
        } else if at.is_multiple_of(2) {
            (middle(fitted), middle(fitted * ZOOM))
        } else {
            (middle(fitted * ZOOM), middle(fitted))
        };
        let size = |i: usize| (from[i].max(to[i]).round() as u32).max(1);
        let back = match settings.kind {
            Kind::Video => cards::backdrop(panel, w, h),
            // The few colors of a GIF are better used for the panel.
            Kind::Gif => RgbaImage::from_pixel(w, h, dark_color(panel)),
        };
        Self {
            back,
            picture: cards::resize(panel.clone(), size(2), size(3)),
            from,
            to,
            travels,
        }
    }

    /// Draws the panel after a share `at` of the time it is on screen.
    fn draw(&self, at: f32) -> RgbaImage {
        let at = at.clamp(0.0, 1.0);
        let at = if self.travels { ease(at) } else { at };
        let place = |i: usize| self.from[i] + (self.to[i] - self.from[i]) * at;
        let (left, top, wide, high) = (place(0), place(1), place(2), place(3));
        let (pw, ph) = (
            self.picture.width() as usize,
            self.picture.height() as usize,
        );
        let data = self.picture.as_raw();
        let mut frame = self.back.clone();
        let row = frame.width() as usize * 4;
        // How much of a pixel is covered, so that the sides glide instead of jumping.
        let cover = |v: f32, size: f32| (v + 0.5).min(size - v + 0.5).clamp(0.0, 1.0);
        // Where a point is between two pixels of the picture.
        let between = |v: f32, size: f32, of: usize| {
            let v = (v / size * of as f32 - 0.5).clamp(0.0, of as f32 - 1.0);
            let first = v as usize;
            (first, (first + 1).min(of - 1), v - first as f32)
        };
        by_rows(&mut frame, row, |y, line| {
            let y = y as f32 + 0.5 - top;
            let cover_y = cover(y, high);
            if cover_y <= 0.0 {
                return;
            }
            let (y0, y1, fy) = between(y, high, ph);
            for (x, pixel) in line.chunks_exact_mut(4).enumerate() {
                let x = x as f32 + 0.5 - left;
                let share = cover_y * cover(x, wide);
                if share <= 0.0 {
                    continue;
                }
                let (x0, x1, fx) = between(x, wide, pw);
                for (c, value) in pixel.iter_mut().take(3).enumerate() {
                    let get = |x: usize, y: usize| f32::from(data[(y * pw + x) * 4 + c]);
                    let upper = get(x0, y0) * (1.0 - fx) + get(x1, y0) * fx;
                    let lower = get(x0, y1) * (1.0 - fx) + get(x1, y1) * fx;
                    let new = upper * (1.0 - fy) + lower * fy;
                    *value = (f32::from(*value) * (1.0 - share) + new * share + 0.5) as u8;
                }
            }
        });
        frame
    }
}

fn ease(v: f32) -> f32 {
    v * v * (3.0 - 2.0 * v)
}

fn dark_color(panel: &RgbaImage) -> image::Rgba<u8> {
    let mut sums = [0u64; 3];
    for p in panel.pixels() {
        for (sum, value) in sums.iter_mut().zip(p.0) {
            *sum += u64::from(value);
        }
    }
    let count = u64::from(panel.width()) * u64::from(panel.height());
    let [r, g, b] = sums.map(|sum| (sum / count.max(1) / 4) as u8);
    image::Rgba([r, g, b, 255])
}

/// What is on screen at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Moment {
    panel: usize,
    /// How much of its time is over.
    at: f32,
    /// The panel that takes its place, how much of its time is over, and how far that is.
    next: Option<(usize, f32, f32)>,
}

fn moment(time: f32, panels: usize, settings: &ClipSettings) -> Moment {
    let (stay, change) = (settings.seconds, settings.change_time());
    let panel = ((time / stay) as usize).min(panels - 1);
    let into = time - panel as f32 * stay;
    let share = |time: f32| ((time + change) / (stay + change)).clamp(0.0, 1.0);
    let left = stay - into;
    // Both kinds start again at the end, but only a GIF does so by itself.
    let next = match panel + 1 {
        next if next < panels => Some(next),
        _ if settings.kind == Kind::Gif && panels > 1 => Some(0),
        _ => None,
    };
    let next = next.filter(|_| left < change);
    Moment {
        panel,
        at: share(into),
        next: next.map(|next| (next, share(-left), 1.0 - left / change)),
    }
}

/// Everything that is needed to draw the clip in one size.
struct Film {
    scenes: Vec<Scene>,
    settings: ClipSettings,
    line: Option<cards::Line>,
    /// In relation to the full size of a card.
    scale: f32,
}

impl Film {
    fn new(
        panels: &[Arc<RgbaImage>],
        size: [u32; 2],
        settings: &ClipSettings,
        rtl: bool,
        line: Option<cards::Line>,
    ) -> Self {
        let [w, h] = size;
        let scene =
            |(at, panel): (usize, &Arc<RgbaImage>)| Scene::new(panel, at, w, h, settings, rtl);
        Self {
            scenes: panels.iter().enumerate().map(scene).collect(),
            settings: settings.clone(),
            line,
            scale: scale_of(size, settings.shape),
        }
    }

    fn seconds(&self) -> f32 {
        self.scenes.len() as f32 * self.settings.seconds
    }

    fn frame(&self, time: f32) -> RgbaImage {
        let moment = moment(time, self.scenes.len(), &self.settings);
        let mut frame = self.scenes[moment.panel].draw(moment.at);
        if let Some((next, at, share)) = moment.next {
            let next = self.scenes[next].draw(at);
            let row = frame.width() as usize * 4;
            let data = next.as_raw();
            match self.settings.change {
                Change::Slide => {
                    let moved = (ease(share) * frame.width() as f32).round() as usize * 4;
                    by_rows(&mut frame, row, |y, line| {
                        line.copy_within(moved.., 0);
                        let from = y * row;
                        line[row - moved..].copy_from_slice(&data[from..from + moved]);
                    });
                }
                _ => by_rows(&mut frame, row, |y, line| {
                    for (x, value) in line.iter_mut().enumerate() {
                        let (old, new) = (f32::from(*value), f32::from(data[y * row + x]));
                        *value = (old + (new - old) * share + 0.5) as u8;
                    }
                }),
            }
        }
        if let Some(line) = &self.line {
            let format = match self.settings.shape {
                Shape::Tall => Format::Tall,
                Shape::Square | Shape::Wide => Format::Wide,
            };
            cards::write_line(&mut frame, line, format, self.scale);
        }
        frame
    }

    /// Writes the clip to a file; false if it was stopped.
    fn write(&self, path: &Path, progress: &Progress) -> Result<bool, String> {
        match self.settings.kind {
            Kind::Gif => self.write_gif(path, progress),
            Kind::Video => self.write_video(path, progress),
        }
    }

    fn write_gif(&self, path: &Path, progress: &Progress) -> Result<bool, String> {
        use image::codecs::gif::{GifEncoder, Repeat};
        let failed = |e: image::ImageError| e.to_string();
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut encoder = GifEncoder::new_with_speed(std::io::BufWriter::new(file), 10);
        encoder.set_repeat(Repeat::Infinite).map_err(failed)?;
        let moments = gif_moments(self.scenes.len(), &self.settings);
        for (i, (time, delay)) in moments.iter().enumerate() {
            if !progress.go_on(i, moments.len()) {
                return Ok(false);
            }
            let delay = image::Delay::from_numer_denom_ms(*delay, 1);
            let frame = image::Frame::from_parts(self.frame(*time), 0, 0, delay);
            encoder.encode_frame(frame).map_err(failed)?;
        }
        Ok(true)
    }

    fn write_video(&self, path: &Path, progress: &Progress) -> Result<bool, String> {
        let [w, h] = self.settings.shape.size(Kind::Video);
        let mut video = video::File::create(path, w, h, FRAMES_PER_SECOND)?;
        let frames = (self.seconds() * FRAMES_PER_SECOND as f32).round() as usize;
        for i in 0..frames {
            if !progress.go_on(i, frames) {
                return Ok(false);
            }
            video.add(&self.frame(i as f32 / FRAMES_PER_SECOND as f32))?;
        }
        video.finish()?;
        Ok(true)
    }
}

fn scale_of(size: [u32; 2], shape: Shape) -> f32 {
    size[0] as f32 / shape.size(Kind::Video)[0] as f32
}

/// When the frames of a GIF are taken, and for how many milliseconds each is shown.
fn gif_moments(panels: usize, settings: &ClipSettings) -> Vec<(f32, u32)> {
    // Times in GIFs are counted in hundredths of a second.
    let rounded = |seconds: f32| (seconds * 100.0).round() as u32 * 10;
    let change = if panels > 1 {
        settings.change_time()
    } else {
        0.0
    };
    let mut moments = Vec::new();
    for panel in 0..panels {
        let start = panel as f32 * settings.seconds;
        moments.push((start, rounded(settings.seconds - change)));
        if change > 0.0 {
            let step = change / GIF_STEPS as f32;
            moments.extend((0..GIF_STEPS).map(|i| {
                let into = settings.seconds - change + (i as f32 + 0.5) * step;
                (start + into, rounded(step))
            }));
        }
    }
    moments
}

/// Shared with the thread that writes the file.
#[derive(Default)]
struct Progress {
    /// In thousandths.
    done: AtomicU32,
    stop: AtomicBool,
}

impl Progress {
    fn go_on(&self, done: usize, of: usize) -> bool {
        let share = done * 1000 / of.max(1);
        self.done.store(share as u32, Ordering::Relaxed);
        !self.stop.load(Ordering::Relaxed)
    }
}

/// `None` if it was stopped, otherwise the file and its size.
type Written = Result<Option<(PathBuf, u64)>, String>;

struct Export {
    progress: Arc<Progress>,
    result: Receiver<Written>,
}

impl Drop for Export {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

/// Writes next to the wanted file first, so that a half-finished clip never replaces one.
fn write_file(film: &Film, path: &Path, progress: &Progress) -> Written {
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    let draft = path.with_extension(format!("unfinished.{ending}"));
    let result = guarded(|| film.write(&draft, progress)).and_then(|finished| {
        if !finished {
            return Ok(None);
        }
        std::fs::rename(&draft, path).map_err(|e| e.to_string())?;
        let bytes = std::fs::metadata(path).map_or(0, |data| data.len());
        Ok(Some((path.to_owned(), bytes)))
    });
    if !matches!(result, Ok(Some(_))) {
        let _ = std::fs::remove_file(&draft);
    }
    result
}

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
            let passed = ui.input(|i| i.stable_dt).min(0.1);
            self.time = (self.time + passed) % preview.film.seconds();
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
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

/// Red, green and blue to the brightness and color values of HD video.
#[cfg_attr(not(windows), allow(dead_code))]
fn to_nv12(frame: &RgbaImage, data: &mut [u8]) {
    let (w, h) = (frame.width() as usize, frame.height() as usize);
    let source = frame.as_raw();
    let light =
        |p: &[u8]| 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]);
    let (bright, colors) = data.split_at_mut(w * h);
    by_rows(bright, w, |y, row| {
        let line = &source[y * w * 4..(y + 1) * w * 4];
        for (value, pixel) in row.iter_mut().zip(line.chunks_exact(4)) {
            *value = (16.5 + light(pixel) * (219.0 / 255.0)) as u8;
        }
    });
    // One pair of color values for four pixels.
    by_rows(&mut colors[..w * h / 2], w, |y, row| {
        for (x, pair) in row.chunks_exact_mut(2).enumerate() {
            let mut mean = [0u8; 3];
            for (c, value) in mean.iter_mut().enumerate() {
                let at = |dx: usize, dy: usize| {
                    u32::from(source[((y * 2 + dy) * w + x * 2 + dx) * 4 + c])
                };
                *value = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
            }
            let light = light(&mean);
            let part = |value: u8, range: f32| {
                let off = (f32::from(value) - light) / range * (224.0 / 255.0);
                (128.5 + off).clamp(0.0, 255.0) as u8
            };
            pair[0] = part(mean[2], 1.8556);
            pair[1] = part(mean[0], 1.5748);
        }
    });
}

/// Windows brings a video encoder along. It is looked up when it is needed, because the
/// editions without media features could not start the app otherwise.
#[cfg(windows)]
mod video {
    use image::RgbaImage;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::core::{GUID, HRESULT, Interface, PCSTR, PCWSTR, s, w};

    type Make = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
    type MakeBuffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
    type MakeWriter =
        unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
    type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
    type Shutdown = unsafe extern "system" fn() -> HRESULT;

    const NO_ENCODER: &str =
        "this Windows has no video encoder. Install the Media Feature Pack, or save a GIF";

    fn failed(e: windows::core::Error) -> String {
        e.to_string()
    }

    fn library(name: PCWSTR) -> Result<HMODULE, String> {
        // SAFETY: the name is a constant, and the library is only looked for in Windows' own
        // folder.
        unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map_err(|_| NO_ENCODER.to_owned())
    }

    /// SAFETY: `F` has to be the type of the function with that name.
    unsafe fn function<F: Copy>(library: HMODULE, name: PCSTR) -> Result<F, String> {
        let found = unsafe { GetProcAddress(library, name) }.ok_or(NO_ENCODER)?;
        assert_eq!(size_of::<F>(), size_of_val(&found));
        Ok(unsafe { std::mem::transmute_copy(&found) })
    }

    /// Calls a function that gives a new object.
    fn new_object<T: Interface>(
        make: impl FnOnce(*mut *mut c_void) -> HRESULT,
    ) -> Result<T, String> {
        let mut object = std::ptr::null_mut();
        make(&mut object).ok().map_err(failed)?;
        // SAFETY: after success this is a new object of that type, which belongs to us.
        Ok(unsafe { T::from_raw(object) })
    }

    /// Keeps Media Foundation running on this thread.
    struct Session {
        shutdown: Shutdown,
        com: bool,
    }

    impl Drop for Session {
        fn drop(&mut self) {
            // SAFETY: each ends what was started in `File::create`.
            unsafe {
                let _ = (self.shutdown)();
                if self.com {
                    CoUninitialize();
                }
            }
        }
    }

    pub struct File {
        writer: IMFSinkWriter,
        stream: u32,
        make_sample: Make,
        make_buffer: MakeBuffer,
        bytes: u32,
        frame: i64,
        per_second: i64,
        /// Last, so that it ends after everything else is gone.
        _session: Session,
    }

    impl File {
        pub fn create(path: &Path, w: u32, h: u32, per_second: u32) -> Result<Self, String> {
            let platform = library(w!("mfplat.dll"))?;
            let writing = library(w!("mfreadwrite.dll"))?;
            // SAFETY: the types are those of the functions in the Windows SDK. All objects are
            // used on this thread only.
            unsafe {
                let startup: Startup = function(platform, s!("MFStartup"))?;
                let shutdown: Shutdown = function(platform, s!("MFShutdown"))?;
                let make_type: Make = function(platform, s!("MFCreateMediaType"))?;
                let make_sample: Make = function(platform, s!("MFCreateSample"))?;
                let make_buffer: MakeBuffer = function(platform, s!("MFCreateMemoryBuffer"))?;
                let make_writer: MakeWriter = function(writing, s!("MFCreateSinkWriterFromURL"))?;
                let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                if let Err(e) = startup(MF_VERSION, MFSTARTUP_LITE).ok() {
                    if com {
                        CoUninitialize();
                    }
                    return Err(failed(e));
                }
                let session = Session { shutdown, com };

                let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
                let none = std::ptr::null_mut();
                let writer: IMFSinkWriter =
                    new_object(|out| make_writer(PCWSTR(name.as_ptr()), none, none, out))?;
                let pair = |a: u32, b: u32| u64::from(a) << 32 | u64::from(b);
                let describe = |format: &GUID| -> Result<IMFMediaType, String> {
                    let kind: IMFMediaType = new_object(|out| make_type(out))?;
                    let set = || -> windows::core::Result<()> {
                        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                        kind.SetGUID(&MF_MT_SUBTYPE, format)?;
                        kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
                        kind.SetUINT64(&MF_MT_FRAME_RATE, pair(per_second, 1))?;
                        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                        let numbers = [
                            (MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0),
                            (MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0),
                            (MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0),
                            (MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0),
                            (MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0),
                        ];
                        for (what, number) in numbers {
                            kind.SetUINT32(&what, number as u32)?;
                        }
                        Ok(())
                    };
                    set().map_err(failed)?;
                    Ok(kind)
                };
                let output = describe(&MFVideoFormat_H264)?;
                // Lines and lettering need more than films do.
                let bits = (w * h * per_second) as f32 * 0.14;
                let start = || -> windows::core::Result<u32> {
                    output.SetUINT32(&MF_MT_AVG_BITRATE, bits as u32)?;
                    output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
                    writer.AddStream(&output)
                };
                let stream = start().map_err(failed)?;
                let input = describe(&MFVideoFormat_NV12)?;
                writer
                    .SetInputMediaType(stream, &input, None)
                    .map_err(|_| NO_ENCODER.to_owned())?;
                writer.BeginWriting().map_err(failed)?;
                Ok(Self {
                    writer,
                    stream,
                    make_sample,
                    make_buffer,
                    bytes: w * h * 3 / 2,
                    frame: 0,
                    per_second: i64::from(per_second),
                    _session: session,
                })
            }
        }

        pub fn add(&mut self, frame: &RgbaImage) -> Result<(), String> {
            let bytes = self.bytes;
            if frame.width() * frame.height() * 3 / 2 != bytes {
                return Err("a frame has another size".into());
            }
            // In units of 100 nanoseconds.
            let time = |frame: i64| frame * 10_000_000 / self.per_second;
            let (start, end) = (time(self.frame), time(self.frame + 1));
            // SAFETY: the buffer has room for `bytes`, and nobody else has it while it is
            // locked.
            unsafe {
                let buffer: IMFMediaBuffer = new_object(|out| (self.make_buffer)(bytes, out))?;
                let sample: IMFSample = new_object(|out| (self.make_sample)(out))?;
                let mut data = std::ptr::null_mut();
                buffer.Lock(&mut data, None, None).map_err(failed)?;
                let room = std::slice::from_raw_parts_mut(data, bytes as usize);
                super::to_nv12(frame, room);
                let pass_on = || -> windows::core::Result<()> {
                    buffer.Unlock()?;
                    buffer.SetCurrentLength(bytes)?;
                    sample.AddBuffer(&buffer)?;
                    sample.SetSampleTime(start)?;
                    sample.SetSampleDuration(end - start)?;
                    self.writer.WriteSample(self.stream, &sample)
                };
                pass_on().map_err(failed)?;
            }
            self.frame += 1;
            Ok(())
        }

        pub fn finish(self) -> Result<(), String> {
            // SAFETY: writing has begun, and ends here.
            unsafe { self.writer.Finalize() }.map_err(failed)
        }
    }
}

/// `ffmpeg` writes the video, if it is installed.
#[cfg(not(windows))]
mod video {
    use image::RgbaImage;
    use std::io::Write;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};

    pub struct File {
        ffmpeg: Child,
        /// What ffmpeg says went wrong, read as it comes so that its pipe never fills up.
        errors: Option<std::thread::JoinHandle<String>>,
    }

    impl File {
        pub fn create(path: &Path, w: u32, h: u32, per_second: u32) -> Result<Self, String> {
            let mut ffmpeg = Command::new("ffmpeg")
                .args([
                    "-y",
                    "-loglevel",
                    "error",
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgba",
                ])
                .args(["-s", &format!("{w}x{h}"), "-r", &per_second.to_string()])
                .args([
                    "-i",
                    "-",
                    "-vf",
                    "scale=out_color_matrix=bt709:out_range=tv",
                ])
                .args(["-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p"])
                .args(["-colorspace", "bt709", "-color_primaries", "bt709"])
                .args(["-color_trc", "bt709", "-movflags", "+faststart"])
                .arg(path)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|_| "videos need ffmpeg. Install it, or save a GIF".to_owned())?;
            let mut stderr = ffmpeg.stderr.take();
            let errors = std::thread::spawn(move || {
                let mut text = String::new();
                if let Some(stderr) = &mut stderr {
                    let _ = std::io::Read::read_to_string(stderr, &mut text);
                }
                text
            });
            Ok(Self {
                ffmpeg,
                errors: Some(errors),
            })
        }

        pub fn add(&mut self, frame: &RgbaImage) -> Result<(), String> {
            let input = self.ffmpeg.stdin.as_mut().ok_or("ffmpeg is gone")?;
            input
                .write_all(frame.as_raw())
                .map_err(|e| format!("ffmpeg stopped: {e}"))
        }

        pub fn finish(mut self) -> Result<(), String> {
            drop(self.ffmpeg.stdin.take());
            let status = self.ffmpeg.wait();
            let errors = self.errors.take().and_then(|e| e.join().ok());
            let errors = errors.unwrap_or_default();
            match status {
                Ok(status) if status.success() => Ok(()),
                Ok(status) => match errors.lines().map(str::trim).rfind(|l| !l.is_empty()) {
                    Some(said) => Err(format!("ffmpeg ended with {status}: {said}")),
                    None => Err(format!("ffmpeg ended with {status}")),
                },
                Err(e) => Err(e.to_string()),
            }
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            // Does nothing if it has ended.
            let _ = self.ffmpeg.kill();
            let _ = self.ffmpeg.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(w: u32, h: u32, color: [u8; 3]) -> Arc<RgbaImage> {
        let [r, g, b] = color;
        Arc::new(RgbaImage::from_pixel(w, h, image::Rgba([r, g, b, 255])))
    }

    fn settings(kind: Kind, movement: Movement, change: Change) -> ClipSettings {
        ClipSettings {
            kind,
            movement,
            change,
            seconds: 2.0,
            citation: false,
            ..ClipSettings::default()
        }
    }

    #[test]
    fn panels_follow_each_other() {
        let video = settings(Kind::Video, Movement::Zoom, Change::Fade);
        assert_eq!(moment(1.0, 3, &video).panel, 0);
        assert_eq!(moment(1.0, 3, &video).next, None);
        let (next, _, share) = moment(1.8, 3, &video).next.unwrap();
        assert!(next == 1 && (share - 0.5).abs() < 0.01);
        // The time of a panel goes on evenly when it has taken its place.
        let (_, before, _) = moment(1.999, 3, &video).next.unwrap();
        assert!((moment(2.0, 3, &video).at - before).abs() < 0.01);
        // A video ends with its last panel, a GIF goes back to the first.
        assert_eq!(moment(5.9, 3, &video).next, None);
        let gif = settings(Kind::Gif, Movement::Zoom, Change::Fade);
        assert_eq!(moment(5.9, 3, &gif).next.unwrap().0, 0);
        let sudden = settings(Kind::Video, Movement::Zoom, Change::Cut);
        assert_eq!(moment(1.99, 3, &sudden).next, None);
    }

    #[test]
    fn a_gif_takes_as_long_as_it_says() {
        let gif = settings(Kind::Gif, Movement::Zoom, Change::Slide);
        let moments = gif_moments(3, &gif);
        assert_eq!(moments.len(), 3 * 7);
        let sum: u32 = moments.iter().map(|m| m.1).sum();
        assert!(sum.abs_diff(6000) <= 100, "{sum}");
        assert_eq!(gif_moments(1, &gif), [(0.0, 2000)]);
    }

    #[test]
    fn a_wide_panel_is_travelled_in_reading_direction() {
        let wide = panel(900, 300, [200, 60, 40]);
        let pan = settings(Kind::Video, Movement::Pan, Change::Cut);
        let scene = |rtl| Scene::new(&wide, 0, 540, 960, &pan, rtl);
        let western = scene(false);
        assert!(western.travels && western.from[0] > 0.0 && western.to[0] < 0.0);
        let manga = scene(true);
        assert!(manga.from[0] < 0.0 && manga.to[0] > 0.0);
        // All of it fits if it only comes closer.
        let zoom = settings(Kind::Video, Movement::Zoom, Change::Cut);
        let near = Scene::new(&wide, 0, 540, 960, &zoom, false);
        assert!(!near.travels && near.to[0] >= 0.0 && near.to[2] > near.from[2]);
    }

    #[test]
    fn the_next_panel_slides_in_from_the_right() {
        let panels = [panel(400, 700, [250, 0, 0]), panel(400, 700, [0, 0, 250])];
        let slide = settings(Kind::Video, Movement::Still, Change::Slide);
        let film = Film::new(&panels, [270, 480], &slide, false, None);
        let is_blue = |frame: &RgbaImage, x| frame.get_pixel(x, 240).0[2] > 200;
        let before = film.frame(1.0);
        assert!(!is_blue(&before, 60) && !is_blue(&before, 210));
        let halfway = film.frame(1.8);
        assert!(!is_blue(&halfway, 60) && is_blue(&halfway, 210));
        let after = film.frame(2.0);
        assert!(is_blue(&after, 60) && is_blue(&after, 210));
    }

    #[test]
    fn colors_are_those_of_hd_video() {
        let frame = |r, g, b| RgbaImage::from_pixel(4, 2, image::Rgba([r, g, b, 255]));
        let mut data = [0u8; 12];
        to_nv12(&frame(255, 255, 255), &mut data);
        assert_eq!(
            data,
            [235, 235, 235, 235, 235, 235, 235, 235, 128, 128, 128, 128]
        );
        to_nv12(&frame(255, 0, 0), &mut data);
        assert_eq!((data[0], data[8], data[9]), (63, 102, 240));
    }

    #[test]
    fn a_gif_can_be_read_again() {
        use image::AnimationDecoder;
        let panels = [panel(300, 200, [250, 0, 0]), panel(200, 300, [0, 0, 250])];
        let gif = settings(Kind::Gif, Movement::Still, Change::Fade);
        let film = Film::new(&panels, [108, 192], &gif, false, None);
        let path = std::env::temp_dir().join(format!("paneltrail-{}.gif", std::process::id()));
        let written = write_file(&film, &path, &Progress::default()).unwrap();
        assert!(written.unwrap().1 > 100);
        let file = std::io::BufReader::new(std::fs::File::open(&path).unwrap());
        let decoder = image::codecs::gif::GifDecoder::new(file).unwrap();
        let frames = decoder.into_frames().collect_frames().unwrap();
        assert_eq!(frames.len(), 14);
        assert!(frames[0].buffer().get_pixel(54, 96).0[0] > 200);
        assert!(frames[7].buffer().get_pixel(54, 96).0[2] > 200);
        // Nothing is left of one that was stopped.
        let stopped = Progress::default();
        stopped.stop.store(true, Ordering::Relaxed);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(write_file(&film, &path, &stopped).unwrap(), None);
        assert!(!path.exists() && !path.with_extension("unfinished.gif").exists());
    }

    /// `PANELTRAIL_TEST_PAGES="comic.cbz|3;other.cbz|5" cargo test clips_of_real_panels --
    /// --ignored --nocapture`
    #[test]
    #[ignore]
    fn clips_of_real_panels() {
        let Ok(pages) = std::env::var("PANELTRAIL_TEST_PAGES") else {
            return;
        };
        let out = std::env::temp_dir().join("paneltrail_clips");
        std::fs::create_dir_all(&out).unwrap();
        let mut panels = Vec::new();
        for page in pages.split(';') {
            let (comic, number) = page.split_once('|').unwrap();
            let archive = ComicArchive::open(Path::new(comic.trim())).unwrap();
            let page = archive.decode_page(number.trim().parse().unwrap()).unwrap();
            let page = page.into_rgba8();
            let (w, h) = page.dimensions();
            for top in [0.04, 0.35] {
                let y = (h as f32 * top) as u32;
                let part = image::imageops::crop_imm(&page, w / 20, y, w * 9 / 10, h * 3 / 10);
                panels.push(Arc::new(part.to_image()));
            }
        }
        for (name, kind, movement, change) in [
            ("zoom.mp4", Kind::Video, Movement::Zoom, Change::Slide),
            ("pan.mp4", Kind::Video, Movement::Pan, Change::Fade),
            ("slide.gif", Kind::Gif, Movement::Zoom, Change::Slide),
            ("fade.gif", Kind::Gif, Movement::Zoom, Change::Fade),
        ] {
            let settings = settings(kind, movement, change);
            let start = std::time::Instant::now();
            let film = Film::new(&panels, settings.shape.size(kind), &settings, false, None);
            let written = write_file(&film, &out.join(name), &Progress::default());
            println!("{name}: {written:?} in {:?}", start.elapsed());
            written.unwrap();
        }
    }
}
