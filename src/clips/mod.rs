//! Collected panels to share: one after the other as an animated GIF or a video, or as still
//! pictures. In a clip every panel stands on a blurred copy of itself. Videos are written by Windows itself, and by
//! `ffmpeg` on other systems.

use crate::cards::{self, Format};
use crate::loader::guarded;
use crate::retouch::by_rows;
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Receiver;

mod collection;
mod kept;
mod pages;
mod panels;
mod pictures;
mod plan;
mod studio;
mod studio_pictures;
pub mod unfinished;
pub use collection::{Collection, MOST_PANELS};
pub use pictures::PictureSettings;
pub use studio::{Make, Studio};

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
    /// For the panels as still pictures, which have the citation in common with the clip.
    pub pictures: PictureSettings,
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
            pictures: PictureSettings::default(),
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
const MOST_IN_CLIP: usize = 24;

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
    line: Option<(cards::Line, cards::Spot)>,
    /// In relation to the full size of a card.
    scale: f32,
    /// The highest and the lowest row any panel gets to; the citation keeps clear of them.
    reach: Option<[f32; 2]>,
}

impl Film {
    fn new(
        panels: &[Arc<RgbaImage>],
        size: [u32; 2],
        settings: &ClipSettings,
        rtl: bool,
        line: Option<(cards::Line, cards::Spot)>,
    ) -> Self {
        let [w, h] = size;
        let scene =
            |(at, panel): (usize, &Arc<RgbaImage>)| Scene::new(panel, at, w, h, settings, rtl);
        let scenes: Vec<Scene> = panels.iter().enumerate().map(scene).collect();
        let sides = scenes.iter().flat_map(|scene| [scene.from, scene.to]);
        let reach = sides
            .map(|[_, top, _, high]| [top, top + high])
            .reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])]);
        Self {
            scenes,
            reach,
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
        if let Some((line, spot)) = &self.line {
            let format = match self.settings.shape {
                Shape::Tall => Format::Tall,
                Shape::Square => Format::Square,
                Shape::Wide => Format::Wide,
            };
            cards::write_line(&mut frame, line, format, *spot, self.scale, self.reach);
        }
        frame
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
pub(crate) struct Progress {
    /// In thousandths.
    pub(crate) done: AtomicU32,
    pub(crate) stop: AtomicBool,
}

impl Progress {
    pub(crate) fn go_on(&self, done: usize, of: usize) -> bool {
        let share = done * 1000 / of.max(1);
        self.done.store(share as u32, Ordering::Relaxed);
        !self.stop.load(Ordering::Relaxed)
    }
}

/// `None` if it was stopped, otherwise the file and its size.
pub(crate) type Written = Result<Option<(PathBuf, u64)>, String>;

pub(crate) struct Export {
    pub(crate) progress: Arc<Progress>,
    pub(crate) result: Receiver<Written>,
}

/// Something that can be written to a file frame by frame.
pub(crate) trait Recording {
    /// Writes it to `path`; false if it was stopped.
    fn write(&self, path: &Path, progress: &Progress) -> Result<bool, String>;
}

impl Recording for Film {
    fn write(&self, path: &Path, progress: &Progress) -> Result<bool, String> {
        match self.settings.kind {
            Kind::Gif => self.write_gif(path, progress),
            Kind::Video => self.write_video(path, progress),
        }
    }
}

impl Drop for Export {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

/// Writes next to the wanted file first, so that a half-finished clip never replaces one.
pub(crate) fn write_file(film: &impl Recording, path: &Path, progress: &Progress) -> Written {
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    let draft = path.with_extension(format!("unfinished.{ending}"));
    let _note = unfinished::Note::new(&draft);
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

/// `ffmpeg` writes videos, if it is installed: MP4 on other systems than Windows, and WebM
/// everywhere.
#[path = "video_ffmpeg.rs"]
pub(crate) mod ffmpeg;

/// Windows brings a video encoder along. It is looked up when it is needed, because the
/// editions without media features could not start the app otherwise.
#[cfg(windows)]
#[path = "video_windows.rs"]
pub(crate) mod video;

#[cfg(not(windows))]
pub(crate) mod video {
    pub use super::ffmpeg::File;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::ComicArchive;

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
