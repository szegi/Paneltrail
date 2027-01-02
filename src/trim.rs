//! Cuts the empty borders off pages and turns crooked scans straight. This happens right after
//! a page is decoded, so everything else only ever sees the page as it is shown. What is kept on
//! disk (translations and pins) is measured on the page as it is in the file, and is converted
//! here.

use crate::geometry::NormRect;
use image::{DynamicImage, GrayImage, ImageBuffer, Pixel, Rgb, imageops};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

/// Height of the small copy that is looked at.
const LOOKED_AT: u32 = 900;
/// Scans are rarely more crooked than this, in degrees.
const MOST_CROOKED: f32 = 3.0;
/// Less is not worth the softer picture.
const LEAST_CROOKED: f32 = 0.2;
/// How much sharper lines have to come out than on the page as it is.
const CLEARLY_BETTER: f32 = 1.12;
/// Share of a side that can be cut off.
const MOST_CUT: f32 = 0.22;
/// Less than this stays.
const LEAST_CUT: f32 = 0.008;
/// Paper that is left around the picture.
const LEFT_OVER: f32 = 0.006;
/// Darker borders belong to the drawing.
const PAPER: u8 = 150;
const INK: u8 = 42;
/// Ink in a row of pixels that is taken for dirt.
const DIRT: f32 = 0.008;

/// How a page is changed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trim {
    /// Clockwise turn in degrees that makes the page straight.
    turn: f32,
    /// What is kept of the page after that.
    kept: NormRect,
    /// Width by height of the page in the file.
    shape: f32,
}

/// Bit 1 cuts borders off, bit 2 straightens.
static WANTED: AtomicU8 = AtomicU8::new(0);

type Known = HashMap<(PathBuf, usize), Trim>;

/// The pages that are changed, as far as they were decoded.
fn known() -> MutexGuard<'static, Known> {
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Mutex::default);
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Says from now on what is done to pages. Gives true if that is something else than before:
/// pages that are already decoded have to be decoded again.
pub fn set(crop: bool, straighten: bool) -> bool {
    let wanted = u8::from(crop) | u8::from(straighten) << 1;
    let changed = WANTED.swap(wanted, Ordering::Relaxed) != wanted;
    if changed {
        known().clear();
    }
    changed
}

/// Tells pages apart that were changed in different ways.
pub fn code() -> u8 {
    WANTED.load(Ordering::Relaxed)
}

/// A page of a comic as it is to be shown.
pub fn apply(comic: &Path, page: usize, image: DynamicImage) -> DynamicImage {
    match look_at(comic, page, &image) {
        Some(trim) => trim.cut(image),
        None => image,
    }
}

/// How a page of a comic is changed to be shown.
pub fn look_at(comic: &Path, page: usize, image: &DynamicImage) -> Option<Trim> {
    let wanted = code();
    if wanted == 0 {
        return None;
    }
    let trim = with_code(image, wanted);
    let mut known = known();
    // Not if something else is wanted in the meantime.
    if code() == wanted {
        let id = (comic.to_owned(), page);
        match trim {
            Some(trim) => known.insert(id, trim),
            None => known.remove(&id),
        };
    }
    trim
}

/// How a page would be changed by one of the [`code`]s.
pub fn with_code(image: &DynamicImage, code: u8) -> Option<Trim> {
    Trim::find(image, code & 1 != 0, code & 2 != 0)
}

/// How a page of a comic was changed, if it was. `None` also before it was decoded.
pub fn of(comic: &Path, page: usize) -> Option<Trim> {
    known().get(&(comic.to_owned(), page)).copied()
}

/// As if a page had been decoded and its borders cut off, leaving `kept`.
#[cfg(test)]
pub fn crop_for_test(comic: &Path, page: usize, kept: NormRect) {
    let trim = Trim {
        turn: 0.0,
        kept,
        shape: 0.7,
    };
    known().insert((comic.to_owned(), page), trim);
}

/// A place on the page in the file, measured on the page as it is shown. The same if the page
/// is not changed, or was not decoded yet.
pub fn shown(comic: &Path, page: usize, rect: NormRect) -> NormRect {
    match known().get(&(comic.to_owned(), page)) {
        Some(trim) => trim.shown(rect),
        None => rect,
    }
}

/// The other way round.
pub fn in_file(comic: &Path, page: usize, rect: NormRect) -> NormRect {
    match known().get(&(comic.to_owned(), page)) {
        Some(trim) => trim.in_file(rect),
        None => rect,
    }
}

/// `shown` for a point.
pub fn point_shown(comic: &Path, page: usize, (x, y): (f32, f32)) -> (f32, f32) {
    shown(comic, page, NormRect::new(x, y, x, y)).center()
}

/// `in_file` for a point.
pub fn point_in_file(comic: &Path, page: usize, (x, y): (f32, f32)) -> (f32, f32) {
    in_file(comic, page, NormRect::new(x, y, x, y)).center()
}

impl Trim {
    fn find(image: &DynamicImage, crop: bool, straighten: bool) -> Option<Self> {
        if image.width() < 200 || image.height() < 200 {
            return None;
        }
        let small = image.thumbnail(LOOKED_AT * 2, LOOKED_AT).into_luma8();
        let turn = if straighten { crookedness(&small) } else { 0.0 };
        let kept = match (crop, turn == 0.0) {
            (false, _) => NormRect::FULL,
            (true, true) => without_borders(&small),
            (true, false) => {
                let paper = image::Luma([paper_of(&small)]);
                without_borders(&turned(&small, turn, &NormRect::FULL, paper))
            }
        };
        (turn != 0.0 || kept != NormRect::FULL).then_some(Self {
            turn,
            kept,
            shape: image.width() as f32 / image.height() as f32,
        })
    }

    pub fn cut(&self, image: DynamicImage) -> DynamicImage {
        if self.turn == 0.0 {
            let (w, h) = (image.width() as f32, image.height() as f32);
            let (x, y) = ((self.kept.x0 * w) as u32, (self.kept.y0 * h) as u32);
            let (right, bottom) = ((self.kept.x1 * w) as u32, (self.kept.y1 * h) as u32);
            return image.crop_imm(x, y, (right - x).max(1), (bottom - y).max(1));
        }
        match image {
            DynamicImage::ImageLuma8(gray) => {
                let paper = image::Luma([paper_of(&gray)]);
                DynamicImage::ImageLuma8(turned(&gray, self.turn, &self.kept, paper))
            }
            other => {
                let page = other.into_rgb8();
                let small = imageops::thumbnail(&page, 60, 90);
                let mut edge: Vec<[u8; 3]> = small
                    .enumerate_pixels()
                    .filter(|(x, y, _)| *x < 2 || *x > 57 || *y < 2 || *y > 87)
                    .map(|(_, _, p)| p.0)
                    .collect();
                edge.sort_by_key(|p| p.iter().map(|v| u32::from(*v)).sum::<u32>());
                let paper = Rgb(edge[edge.len() / 2]);
                DynamicImage::ImageRgb8(turned(&page, self.turn, &self.kept, paper))
            }
        }
    }

    fn shown(&self, rect: NormRect) -> NormRect {
        if rect == NormRect::FULL {
            return rect;
        }
        let (x, y) = turn_point(rect.center(), -self.turn, self.shape);
        let (w, h) = (self.kept.width(), self.kept.height());
        let (x, y) = ((x - self.kept.x0) / w, (y - self.kept.y0) / h);
        around(x, y, rect.width() / w, rect.height() / h)
    }

    pub fn in_file(&self, rect: NormRect) -> NormRect {
        if rect == NormRect::FULL {
            return rect;
        }
        let (w, h) = (self.kept.width(), self.kept.height());
        let (x, y) = rect.center();
        let middle = (self.kept.x0 + x * w, self.kept.y0 + y * h);
        let (x, y) = turn_point(middle, self.turn, self.shape);
        around(x, y, rect.width() * w, rect.height() * h)
    }
}

fn around(x: f32, y: f32, w: f32, h: f32) -> NormRect {
    NormRect::new(x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0)
}

/// Where on the crooked page a point of the straight one is; the other way with `-turn`.
fn turn_point((x, y): (f32, f32), turn: f32, shape: f32) -> (f32, f32) {
    let (sin, cos) = turn.to_radians().sin_cos();
    let (x, y) = ((x - 0.5) * shape, y - 0.5);
    let (x, y) = (x * cos + y * sin, y * cos - x * sin);
    (x / shape + 0.5, y + 0.5)
}

/// The part `kept` of an image that was turned clockwise by `turn` degrees around its middle.
fn turned<P>(
    image: &ImageBuffer<P, Vec<u8>>,
    turn: f32,
    kept: &NormRect,
    paper: P,
) -> ImageBuffer<P, Vec<u8>>
where
    P: Pixel<Subpixel = u8> + Sync,
{
    let (w, h) = (image.width() as f32, image.height() as f32);
    let (left, top) = ((kept.x0 * w).round(), (kept.y0 * h).round());
    let wide = ((kept.width() * w).round() as u32).max(1);
    let high = ((kept.height() * h).round() as u32).max(1);
    let (sin, cos) = turn.to_radians().sin_cos();
    let data = image.as_raw();
    let channels = usize::from(P::CHANNEL_COUNT);
    let row = image.width() as usize * channels;
    let mut result = ImageBuffer::from_pixel(wide, high, paper);
    crate::retouch::by_rows(&mut result, wide as usize * channels, |y, line| {
        for (x, pixel) in line.chunks_exact_mut(channels).enumerate() {
            let dx = x as f32 + left + 0.5 - w / 2.0;
            let dy = y as f32 + top + 0.5 - h / 2.0;
            let from_x = dx * cos + dy * sin + w / 2.0 - 0.5;
            let from_y = dy * cos - dx * sin + h / 2.0 - 0.5;
            if from_x < 0.0 || from_y < 0.0 || from_x >= w - 1.0 || from_y >= h - 1.0 {
                continue;
            }
            let (fx, fy) = (from_x.fract(), from_y.fract());
            let at = from_y as usize * row + from_x as usize * channels;
            for (c, value) in pixel.iter_mut().enumerate() {
                let get = |i: usize| f32::from(data[i + c]);
                let upper = get(at) * (1.0 - fx) + get(at + channels) * fx;
                let lower = get(at + row) * (1.0 - fx) + get(at + row + channels) * fx;
                *value = (upper * (1.0 - fy) + lower * fy + 0.5) as u8;
            }
        }
    });
    result
}

/// The usual brightness along the edges.
fn paper_of(page: &GrayImage) -> u8 {
    let (w, h) = page.dimensions();
    let (rim_x, rim_y) = ((w / 60).max(1), (h / 60).max(1));
    let at_edge = |x: u32, y: u32| x < rim_x || y < rim_y || x >= w - rim_x || y >= h - rim_y;
    let edge = page.enumerate_pixels().filter(|(x, y, _)| at_edge(*x, *y));
    median(edge.map(|(_, _, p)| p.0[0]))
}

fn median(values: impl Iterator<Item = u8>) -> u8 {
    let mut counts = [0usize; 256];
    values.for_each(|v| counts[usize::from(v)] += 1);
    let half = counts.iter().sum::<usize>() / 2;
    let mut sum = 0;
    let passed = |count: &usize| {
        sum += count;
        sum > half
    };
    counts.iter().position(passed).unwrap_or(0) as u8
}

/// By how many degrees the page has to be turned clockwise so that the frames of its panels and
/// its lines of text are level; 0 if it is straight or it cannot be told.
fn crookedness(page: &GrayImage) -> f32 {
    let (w, h) = (page.width() as usize, page.height() as usize);
    let data = page.as_raw();
    // Points on level and on upright edges: how far along the line, and across it.
    let (mut level, mut upright) = (Vec::new(), Vec::new());
    // Not at the very edge, where the shadow of the paper may run at another angle.
    let (rim_x, rim_y) = (w / 40 + 1, h / 40 + 1);
    for y in rim_y..h - rim_y {
        for x in rim_x..w - rim_x {
            let at = y * w + x;
            let down = i32::from(data[at + w]) - i32::from(data[at - w]);
            let across = i32::from(data[at + 1]) - i32::from(data[at - 1]);
            if down.abs() > 50 && down.abs() > 3 * across.abs() {
                level.push((x as f32 - w as f32 / 2.0, y as f32));
            } else if across.abs() > 50 && across.abs() > 3 * down.abs() {
                // Upright lines lean the other way.
                upright.push((h as f32 / 2.0 - y as f32, x as f32));
            }
        }
    }
    if level.len() + upright.len() < 2000 {
        return 0.0;
    }
    let mut counts = Vec::new();
    // Straight lines gather in few rows if the angle is right.
    let mut sharpness = |degrees: f32| -> f32 {
        let slope = degrees.to_radians().tan();
        let mut sum = 0.0;
        for (points, room) in [(&level, h), (&upright, w)] {
            counts.clear();
            counts.resize(room + 120, 0.0f32);
            for (along, across) in points {
                let place = across + along * slope + 60.0;
                if place < 0.0 || place >= (room + 119) as f32 {
                    continue;
                }
                let (at, part) = (place as usize, place.fract());
                counts[at] += 1.0 - part;
                counts[at + 1] += part;
            }
            sum += counts.iter().map(|c| c * c).sum::<f32>();
        }
        sum
    };
    let now = sharpness(0.0);
    let mut best = (now, 0.0f32);
    let mut look = |middle: f32, reach: f32, step: f32| {
        let steps = (reach / step).round() as i32;
        for i in -steps..=steps {
            let angle = middle + i as f32 * step;
            let found = sharpness(angle);
            if found > best.0 {
                best = (found, angle);
            }
        }
        best
    };
    let (_, middle) = look(0.0, MOST_CROOKED, 0.15);
    let (found, angle) = look(middle, 0.12, 0.03);
    let at_the_end = angle.abs() > MOST_CROOKED - 0.1;
    if angle.abs() < LEAST_CROOKED || at_the_end || found < now * CLEARLY_BETTER {
        return 0.0;
    }
    angle
}

/// The page without the paper around its picture.
fn without_borders(page: &GrayImage) -> NormRect {
    let (w, h) = (page.width() as usize, page.height() as usize);
    let data = page.as_raw();
    // How much to cut off on one side. Lines of pixels are counted from there; their ends are
    // left out, where a dark edge of the next side would look like ink.
    let side = |lines: usize, length: usize, at: &dyn Fn(usize, usize) -> u8| -> f32 {
        let inside = length / 20..length - length / 20;
        let edge = lines / 200..(lines / 60).max(2);
        let edge = edge.flat_map(|line| inside.clone().map(move |i| (line, i)));
        let paper = median(edge.map(|(line, i)| at(line, i)));
        if paper < PAPER {
            return 0.0;
        }
        let dirt = inside.len() as f32 * DIRT;
        let most = (lines as f32 * MOST_CUT) as usize;
        let empty = |line: &usize| {
            let ink = inside
                .clone()
                .filter(|&i| at(*line, i).abs_diff(paper) > INK);
            (ink.count() as f32) <= dirt
        };
        let cut = (0..most).take_while(empty).count() as f32 / lines as f32 - LEFT_OVER;
        if cut < LEAST_CUT { 0.0 } else { cut }
    };
    let left = side(w, h, &|line, i| data[i * w + line]);
    let top = side(h, w, &|line, i| data[line * w + i]);
    let right = side(w, h, &|line, i| data[i * w + w - 1 - line]);
    let bottom = side(h, w, &|line, i| data[(h - 1 - line) * w + i]);
    NormRect::new(left, top, 1.0 - right, 1.0 - bottom)
}

#[cfg(test)]
pub fn trimmed(image: DynamicImage) -> (DynamicImage, String) {
    match Trim::find(&image, true, true) {
        Some(trim) => {
            let text = format!("{:.2}° {:.3?}", trim.turn, trim.kept);
            (trim.cut(image), text)
        }
        None => (image, "as it was".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// White paper with framed panels, 1000 by 1500.
    fn page(paper: u8) -> GrayImage {
        let mut page = GrayImage::from_pixel(1000, 1500, image::Luma([paper]));
        for (top, left, right) in [(150, 100, 480), (150, 520, 900), (800, 100, 900)] {
            for y in top..top + 550 {
                for x in left..right {
                    let edge = y < top + 5 || y >= top + 545 || x < left + 5 || x >= right - 5;
                    let inside = 100 + ((x / 40 + y / 40) % 2 * 30) as u8;
                    page.put_pixel(x, y, image::Luma([if edge { 0 } else { inside }]));
                }
            }
        }
        page
    }

    #[test]
    fn borders_are_cut_off() {
        let image = DynamicImage::ImageLuma8(page(240));
        let trim = Trim::find(&image, true, true).unwrap();
        assert_eq!(trim.turn, 0.0);
        let NormRect { x0, y0, x1, y1 } = trim.kept;
        for (found, wanted) in [(x0, 0.1), (y0, 0.1), (x1, 0.9), (y1, 0.9)] {
            assert!((found - wanted).abs() < 0.012, "{:?}", trim.kept);
        }
        let cut = trim.cut(image);
        assert!(cut.width().abs_diff(812) < 12 && cut.height().abs_diff(1218) < 16);
        // Dark borders belong to the drawing, and nothing is done if nothing is wanted.
        let night = DynamicImage::ImageLuma8(page(20));
        assert_eq!(Trim::find(&night, true, true), None);
        assert_eq!(Trim::find(&night, false, false), None);
    }

    #[test]
    fn crooked_scans_are_straightened() {
        for angle in [-1.7f32, 0.6, 2.2] {
            let crooked = turned(&page(235), angle, &NormRect::FULL, image::Luma([235]));
            let image = DynamicImage::ImageLuma8(crooked);
            let trim = Trim::find(&image, false, true).unwrap();
            assert!((trim.turn + angle).abs() < 0.1, "{angle}: {}", trim.turn);
            // A panel is found again on either page.
            let panel = NormRect::new(0.1, 0.1, 0.48, 0.467);
            let there = trim.in_file(panel);
            assert!(there != panel);
            let back = trim.shown(there);
            assert!(panel.iou(&back) > 0.99, "{back:?}");
            let straight = trim.cut(image).into_luma8();
            // Just outside and just inside the upper frame, at both ends of the page.
            for x in [130, 870] {
                assert!(straight.get_pixel(x, 144).0[0] > 200);
                assert!(straight.get_pixel(x, 152).0[0] < 60);
            }
        }
    }

    #[test]
    fn places_fit_the_page_that_is_cut() {
        let trim = Trim {
            turn: 0.0,
            kept: NormRect::new(0.1, 0.2, 0.9, 1.0),
            shape: 0.7,
        };
        let shown = trim.shown(NormRect::new(0.1, 0.2, 0.5, 0.6));
        assert!(shown.iou(&NormRect::new(0.0, 0.0, 0.5, 0.5)) > 0.999);
        assert_eq!(trim.shown(NormRect::FULL), NormRect::FULL);
    }
}
