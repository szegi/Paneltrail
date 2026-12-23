//! The collected panels as still pictures: together on one sheet, in the frames of pages, or each
//! in a file of its own.

use super::pages::{Frame, PAGE_HEIGHT, Slots, Template};
use super::plan::{GAP, Plan, STRIP};
use super::{Progress, Recording};
use crate::cards::{self, Line};
use image::{Rgba, RgbaImage, imageops};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Arrangement {
    /// In rows that are filled from side to side.
    #[default]
    Rows,
    /// One below the other, like a webtoon.
    Column,
    /// One beside the other, equally tall.
    Strip,
    /// In the frames of a page.
    Page,
    /// Not on a sheet at all: every panel becomes a file.
    Files,
}

impl Arrangement {
    pub(super) const ALL: [(Self, &'static str, &'static str); 5] = [
        (
            Self::Rows,
            "Rows",
            "All panels in one picture, in rows that fit their shapes",
        ),
        (
            Self::Column,
            "One below the other",
            "All panels in one tall picture, for scrolling",
        ),
        (
            Self::Strip,
            "Side by side",
            "All panels in one wide picture, equally tall",
        ),
        (
            Self::Page,
            "Page with frames",
            "Choose a page and put the panels into its frames",
        ),
        (
            Self::Files,
            "Separate pictures",
            "Every panel in its own PNG file, in full size",
        ),
    ];
}

/// How a panel is fitted into a frame of another shape. It is never stretched.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fit {
    /// All of it is there, with some paper beside it.
    #[default]
    Whole,
    /// It fills the frame, and what sticks out is cut off.
    Fill,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    #[default]
    White,
    Black,
}

impl Paper {
    /// The color of the paper and of the writing on it.
    fn colors(self) -> (u8, u8) {
        match self {
            Self::White => (255, 40),
            Self::Black => (0, 215),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PictureSettings {
    pub arrangement: Arrangement,
    pub paper: Paper,
    pub template: Template,
    pub fit: Fit,
    /// Draw the frames of a page.
    pub outlines: bool,
}

impl PictureSettings {
    /// The frames of the chosen page, for a width of 1.
    pub(super) fn page_frames(&self, rtl: bool) -> Vec<Frame> {
        self.template.frames(rtl, GAP)
    }
}

/// Height of the citation's letters as a share of the width, and of the strip it stands in.
const LETTERS: f32 = 0.017;
const FOOTER: f32 = 0.034;

/// How thick the lines around frames are, as a share of the width.
const LINE: f32 = 0.003;

/// A part of a panel and where it goes.
struct Placed {
    panel: Arc<RgbaImage>,
    /// Left, top, width and height in pixels.
    part: [u32; 4],
    frame: Frame,
}

impl Placed {
    /// Fits a panel into a frame, in the middle of it and in its own proportions.
    fn new(panel: &Arc<RgbaImage>, frame: Frame, fit: Fit) -> Self {
        let [x, y, w, h] = frame;
        let (pw, ph) = (panel.width() as f32, panel.height() as f32);
        let (part, frame) = match fit {
            Fit::Whole => {
                let scale = (w / pw).min(h / ph);
                let (dw, dh) = (pw * scale, ph * scale);
                let place = [x + (w - dw) / 2.0, y + (h - dh) / 2.0, dw, dh];
                ([0, 0, panel.width(), panel.height()], place)
            }
            Fit::Fill => {
                let scale = (w / pw).max(h / ph);
                let side = |frame: f32, of: u32| ((frame / scale).round() as u32).clamp(1, of);
                let (cw, ch) = (side(w, panel.width()), side(h, panel.height()));
                let part = [(panel.width() - cw) / 2, (panel.height() - ch) / 2, cw, ch];
                (part, frame)
            }
        };
        Self {
            panel: panel.clone(),
            part,
            frame,
        }
    }
}

/// One picture with panels on it.
pub(super) struct Sheet {
    placed: Vec<Placed>,
    /// Frames to draw a line around.
    outlines: Vec<Frame>,
    /// Without the citation, for a width of 1.
    tall: f32,
    /// What the size of the citation goes by, as a share of the width.
    unit: f32,
    paper: Paper,
    line: Option<Line>,
    width: u32,
}

/// Draws the citation in letters of a height, and at most so wide.
pub(super) type Writer<'a> = &'a dyn Fn(f32, f32) -> Option<Line>;

impl Sheet {
    /// How wide the preview of a sheet or a page is, and how tall that of a strip.
    pub(super) const PREVIEW: f32 = 720.0;
    const PREVIEW_STRIP: f32 = 420.0;
    /// Graphics cards do not take pictures of any size.
    const PREVIEW_MOST: f32 = 4096.0;

    /// All panels on one sheet.
    pub(super) fn all(
        panels: &[Arc<RgbaImage>],
        settings: &PictureSettings,
        rtl: bool,
        preview: bool,
        write: Writer,
    ) -> Self {
        let shape = |p: &Arc<RgbaImage>| p.width() as f32 / p.height().max(1) as f32;
        let shapes: Vec<f32> = panels.iter().map(shape).collect();
        let plan = Plan::new(&shapes, settings.arrangement, rtl);
        let placed = (panels.iter().zip(&plan.frames))
            .map(|(panel, frame)| Placed::new(panel, *frame, Fit::Whole))
            .collect();
        let strip = settings.arrangement == Arrangement::Strip;
        let unit = if strip { plan.height * STRIP } else { 1.0 };
        let sheet = Self {
            placed,
            outlines: Vec::new(),
            tall: plan.height,
            unit,
            paper: settings.paper,
            line: None,
            width: 0,
        };
        let shown = if strip {
            Self::PREVIEW_STRIP / plan.height
        } else {
            Self::PREVIEW
        };
        let width = if preview {
            let tallest = Self::PREVIEW_MOST / (sheet.tall + FOOTER * unit);
            shown.min(Self::PREVIEW_MOST).min(tallest)
        } else {
            sheet.full_width()
        };
        sheet.sized(width, write)
    }

    /// The panels in the frames of as many pages as they need, all of the same size.
    pub(super) fn pages(
        panels: &[Arc<RgbaImage>],
        slots: &Slots,
        settings: &PictureSettings,
        rtl: bool,
        preview: bool,
        write: Writer,
    ) -> Vec<Self> {
        let frames = settings.page_frames(rtl);
        let pages: Vec<Self> = (0..slots.pages(frames.len()))
            .map(|page| {
                let placed = frames.iter().enumerate().filter_map(|(i, frame)| {
                    let panel = panels.get(slots.get(page * frames.len() + i)?)?;
                    Some(Placed::new(panel, *frame, settings.fit))
                });
                Self {
                    placed: placed.collect(),
                    outlines: if settings.outlines {
                        frames.clone()
                    } else {
                        Vec::new()
                    },
                    tall: PAGE_HEIGHT,
                    unit: 1.0,
                    paper: settings.paper,
                    line: None,
                    width: 0,
                }
            })
            .collect();
        let width = if preview {
            Self::PREVIEW
        } else {
            pages.iter().map(Self::full_width).fold(0.0, f32::max)
        };
        (pages.into_iter())
            .map(|page| page.sized(width, write))
            .collect()
    }

    fn sized(mut self, width: f32, write: Writer) -> Self {
        // A tall one is kept within the same limits.
        let width = width.min(Self::MOST_SIDE / (self.tall + FOOTER * self.unit));
        self.width = (width as u32).max(1);
        let unit = width * self.unit;
        self.line = write(unit * LETTERS, width * 0.9);
        self
    }

    /// Pictures with longer sides are refused by many programs.
    const MOST_SIDE: f32 = 30_000.0;

    /// Wide enough that panels keep their size, within what other programs still open.
    fn full_width(&self) -> f32 {
        /// Of a sheet, or of a piece of a strip that is as long as a sheet is wide.
        const WIDTHS: std::ops::RangeInclusive<f32> = 600.0..=3000.0;
        const PIXELS: f32 = 60_000_000.0;

        let mut own: Vec<f32> = (self.placed.iter())
            .map(|placed| placed.part[2] as f32 / placed.frame[2])
            .collect();
        own.sort_by(f32::total_cmp);
        let middle = own.get(own.len() / 2).copied().unwrap_or(0.0);
        let height = self.tall + FOOTER * self.unit;
        // One large panel among small ones should not lose half of its lines.
        let largest = own.last().copied().unwrap_or(0.0);
        largest
            .min(middle * 1.6)
            .clamp(*WIDTHS.start() / self.unit, *WIDTHS.end() / self.unit)
            .min((PIXELS / height).sqrt())
            .min(Self::MOST_SIDE)
    }

    pub(super) fn size(&self) -> [u32; 2] {
        let footer = if self.line.is_some() { FOOTER } else { 0.0 };
        let height = (self.tall + footer * self.unit) * self.width as f32;
        [self.width, (height.ceil() as u32).max(1)]
    }

    /// Where a frame is in pixels. Both sides are rounded, so that the gaps stay even.
    fn pixels(&self, frame: &Frame) -> [i64; 4] {
        let side = |start: f32, size: f32| {
            let from = (start * self.width as f32).round();
            let to = ((start + size) * self.width as f32).round();
            (from as i64, (to - from).max(1.0) as i64)
        };
        let ((x, w), (y, h)) = (side(frame[0], frame[2]), side(frame[1], frame[3]));
        [x, y, w, h]
    }

    /// The sheet, or `None` if it was stopped.
    pub(super) fn draw(&self, progress: &Progress) -> Option<RgbaImage> {
        let (paper, ink) = self.paper.colors();
        let [width, height] = self.size();
        let mut sheet = RgbaImage::from_pixel(width, height, Rgba([paper, paper, paper, 255]));
        for (i, placed) in self.placed.iter().enumerate() {
            if !progress.go_on(i, self.placed.len() + 1) {
                return None;
            }
            let [x, y, w, h] = self.pixels(&placed.frame);
            let (w, h) = (w as u32, h as u32);
            let [left, top, pw, ph] = placed.part;
            let part = imageops::crop_imm(placed.panel.as_ref(), left, top, pw, ph);
            let picture = if w * 2 < pw {
                // Much smaller: the mean of the pixels is as good and far quicker.
                imageops::thumbnail(&*part, w, h)
            } else {
                cards::resize(part.to_image(), w, h)
            };
            imageops::overlay(&mut sheet, &picture, x, y);
        }
        let thick = ((LINE * width as f32).round() as u32).max(1);
        for frame in &self.outlines {
            outline(&mut sheet, self.pixels(frame), thick, ink);
        }
        if let Some(line) = &self.line {
            let [w, h] = line.size().map(i64::from);
            let left = (i64::from(width) - w) / 2;
            // In the middle of what is below the panels.
            let below = (self.tall - GAP * self.unit) * width as f32;
            let top = (below as i64 + i64::from(height) - h) / 2;
            line.write(&mut sheet, [left, top], ink);
        }
        Some(sheet)
    }
}

/// Draws the four sides of a frame, inside it.
fn outline(sheet: &mut RgbaImage, [x, y, w, h]: [i64; 4], thick: u32, ink: u8) {
    let (x, y, w, h) = (x as u32, y as u32, w as u32, h as u32);
    let color = Rgba([ink, ink, ink, 255]);
    let (right, bottom) = ((x + w).min(sheet.width()), (y + h).min(sheet.height()));
    for py in y..bottom {
        for px in x..right {
            let near = (px - x)
                .min(right - 1 - px)
                .min(py - y)
                .min(bottom - 1 - py);
            if near < thick {
                sheet.put_pixel(px, py, color);
            }
        }
    }
}

pub(super) fn is_jpeg(path: &Path) -> bool {
    let ending = path.extension().unwrap_or_default().to_ascii_lowercase();
    ending == "jpg" || ending == "jpeg"
}

impl Recording for Sheet {
    fn write(&self, path: &Path, progress: &Progress) -> Result<bool, String> {
        let Some(sheet) = self.draw(progress) else {
            return Ok(false);
        };
        let failed = |e: image::ImageError| e.to_string();
        if is_jpeg(path) {
            let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
            let sheet = image::DynamicImage::ImageRgba8(sheet).into_rgb8();
            image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 92)
                .encode_image(&sheet)
                .map_err(failed)?;
        } else {
            sheet
                .save_with_format(path, image::ImageFormat::Png)
                .map_err(failed)?;
        }
        Ok(true)
    }
}

/// A picture on its way to a file: what the file is called, and how the picture is made. That
/// gives `None` if it was stopped.
pub(super) type Named = (String, Box<dyn Fn(&Progress) -> Option<RgbaImage> + Send>);

/// Writes PNG files to a new folder inside `parent`. Gives the folder and the size of all files,
/// or `None` if it was stopped.
pub(super) fn write_files(
    pictures: &[Named],
    parent: &Path,
    name: &str,
    progress: &Progress,
) -> super::Written {
    let folder = new_folder(parent, name)?;
    let write = || -> Result<Option<u64>, String> {
        let mut bytes = 0;
        for (i, (file, make)) in pictures.iter().enumerate() {
            if !progress.go_on(i, pictures.len()) {
                return Ok(None);
            }
            let Some(picture) = make(progress) else {
                return Ok(None);
            };
            let path = folder.join(format!("{file}.png"));
            picture
                .save_with_format(&path, image::ImageFormat::Png)
                .map_err(|e| e.to_string())?;
            bytes += std::fs::metadata(&path).map_or(0, |data| data.len());
        }
        Ok(Some(bytes))
    };
    let result = crate::loader::guarded(write);
    if !matches!(result, Ok(Some(_))) {
        // It was made just now, so only some of these pictures can be in it.
        let _ = std::fs::remove_dir_all(&folder);
    }
    Ok(result?.map(|bytes| (folder, bytes)))
}

/// Makes a folder that was not there before, so that nothing in it is written over.
fn new_folder(parent: &Path, name: &str) -> Result<PathBuf, String> {
    for number in 1..1000 {
        let folder = match number {
            1 => parent.join(name),
            _ => parent.join(format!("{name} ({number})")),
        };
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{}: {e}", folder.display())),
        }
    }
    Err(format!(
        "{} is there too often",
        parent.join(name).display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clips::write_file;
    use std::sync::atomic::Ordering;

    fn panel(w: u32, h: u32, color: [u8; 3]) -> Arc<RgbaImage> {
        let [r, g, b] = color;
        Arc::new(RgbaImage::from_pixel(w, h, Rgba([r, g, b, 255])))
    }

    fn sheet(arrangement: Arrangement, rtl: bool) -> Sheet {
        let panels = vec![panel(500, 500, [250, 0, 0]), panel(500, 500, [0, 0, 250])];
        let settings = PictureSettings {
            arrangement,
            ..Default::default()
        };
        Sheet::all(&panels, &settings, rtl, false, &|_, _| None)
    }

    #[test]
    fn rows_follow_the_reading_direction() {
        let red_is_left = |rtl| {
            let sheet = sheet(Arrangement::Rows, rtl);
            let picture = sheet.draw(&Progress::default()).unwrap();
            let (w, h) = picture.dimensions();
            let left = picture.get_pixel(w / 4, h / 2).0;
            let right = picture.get_pixel(w * 3 / 4, h / 2).0;
            assert_ne!(left, right);
            left[0] > 200
        };
        assert!(red_is_left(false) && !red_is_left(true));
    }

    #[test]
    fn a_sheet_keeps_the_size_of_the_panels() {
        let column = sheet(Arrangement::Column, false);
        assert!(column.width.abs_diff(514) <= 90, "{}", column.width);
        // A great many tall panels still make a picture that can be opened.
        let panels = vec![panel(200, 2000, [9, 9, 9]); 48];
        let settings = PictureSettings {
            arrangement: Arrangement::Column,
            ..Default::default()
        };
        let long = Sheet::all(&panels, &settings, false, false, &|_, _| None);
        assert!(long.size()[1] <= 30_001 && long.width > 100);
        let strip = sheet(Arrangement::Strip, false);
        // As tall as the panels, and twice as wide.
        let [w, h] = strip.size();
        assert!(h.abs_diff(533) <= 5 && w.abs_diff(1050) <= 10, "{w} {h}");
        let settings = PictureSettings {
            arrangement: Arrangement::Strip,
            ..Default::default()
        };
        let wide = vec![panel(2000, 200, [9, 9, 9]); 48];
        let wide = Sheet::all(&wide, &settings, false, false, &|_, _| None);
        assert!(wide.width <= 30_000 && wide.size()[1] > 20);
    }

    #[test]
    fn panels_are_never_stretched_in_a_frame() {
        let frame = [0.1, 0.2, 0.6, 0.3];
        for (w, h) in [(400, 100), (100, 400), (200, 100)] {
            let panel = panel(w, h, [250, 0, 0]);
            for fit in [Fit::Whole, Fit::Fill] {
                let placed = Placed::new(&panel, frame, fit);
                let [_, _, pw, ph] = placed.part;
                let [x, y, fw, fh] = placed.frame;
                assert!(((pw as f32 / ph as f32) / (fw / fh) - 1.0).abs() < 0.02);
                assert!(x >= 0.099 && y >= 0.199 && x + fw <= 0.701 && y + fh <= 0.501);
                match fit {
                    Fit::Whole => assert_eq!((pw, ph), (w, h)),
                    Fit::Fill => assert_eq!(placed.frame, frame),
                }
            }
        }
    }

    #[test]
    fn panels_stand_in_the_frames_they_were_put_into() {
        let panels = [panel(300, 300, [250, 0, 0]), panel(300, 300, [0, 0, 250])];
        let settings = PictureSettings {
            arrangement: Arrangement::Page,
            template: Template::TwoRows,
            fit: Fit::Fill,
            ..Default::default()
        };
        let mut slots = Slots::in_order(2);
        slots.put(0, 2);
        let pages = Sheet::pages(&panels, &slots, &settings, false, false, &|_, _| None);
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].size(), pages[1].size());
        let color = |page: usize, share: f32| {
            let picture = pages[page].draw(&Progress::default()).unwrap();
            let (w, h) = picture.dimensions();
            picture.get_pixel(w / 2, (h as f32 * share) as u32).0
        };
        assert_eq!(color(0, 0.25), [255, 255, 255, 255]);
        assert_eq!(color(0, 0.75), [0, 0, 250, 255]);
        assert_eq!(color(1, 0.25), [250, 0, 0, 255]);
    }

    #[test]
    fn files_never_replace_others() {
        let parent = std::env::temp_dir().join(format!("paneltrail-files-{}", std::process::id()));
        std::fs::create_dir_all(&parent).unwrap();
        let named = |name: &str, panel: Arc<RgbaImage>| -> Named {
            (name.into(), Box::new(move |_| Some((*panel).clone())))
        };
        let pictures = [
            named("01 p3", panel(30, 20, [250, 0, 0])),
            named("02 p8", panel(20, 30, [0, 0, 250])),
        ];
        let write = |progress: &Progress| write_files(&pictures, &parent, "Comic", progress);
        let (first, bytes) = write(&Progress::default()).unwrap().unwrap();
        assert!(first == parent.join("Comic") && bytes > 0);
        let last = image::open(first.join("02 p8.png")).unwrap();
        assert_eq!((last.width(), last.height()), (20, 30));
        let (second, _) = write(&Progress::default()).unwrap().unwrap();
        assert_eq!(second, parent.join("Comic (2)"));
        // One that was stopped leaves nothing, and the others stay.
        let stopped = Progress::default();
        stopped.stop.store(true, Ordering::Relaxed);
        assert_eq!(write(&stopped).unwrap(), None);
        assert!(!parent.join("Comic (3)").exists() && first.join("01 p3.png").exists());
        let _ = std::fs::remove_dir_all(parent);
    }

    #[test]
    fn a_sheet_is_written_as_its_ending_says() {
        for (ending, format) in [
            ("png", image::ImageFormat::Png),
            ("jpg", image::ImageFormat::Jpeg),
        ] {
            let name = format!("paneltrail-sheet-{}.{ending}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let sheet = sheet(Arrangement::Rows, false);
            write_file(&sheet, &path, &Progress::default())
                .unwrap()
                .unwrap();
            let bytes = std::fs::read(&path).unwrap();
            assert_eq!(image::guess_format(&bytes).unwrap(), format);
            let read = image::load_from_memory(&bytes).unwrap();
            assert_eq!(
                (read.width(), read.height()),
                (sheet.size()[0], sheet.size()[1])
            );
            std::fs::remove_file(path).unwrap();
        }
    }
}
