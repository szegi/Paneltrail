//! Social-media cards: a panel or a speech balloon, cleanly cropped, on a blurred copy of its
//! surroundings, in 16:9 or 9:16 and with an optional line saying where it is from. Cut-out
//! objects can stand in front of it, or on a card of their own.

use crate::cutouts::{Board, Item, open_path, save_temp, to_color_image};
use crate::geometry::NormRect;
use crate::lettering::{label, main_color};
use image::RgbaImage;
use image::imageops::{self, FilterType};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    #[default]
    Wide,
    Tall,
}

impl Format {
    const ALL: [Self; 2] = [Self::Wide, Self::Tall];

    pub fn size(self) -> [u32; 2] {
        match self {
            Self::Wide => [1920, 1080],
            Self::Tall => [1080, 1920],
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Wide => "16:9",
            Self::Tall => "9:16",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Wide => "1920 × 1080, for thumbnails and posts",
            Self::Tall => "1080 × 1920, for stories, reels and shorts",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CardSettings {
    pub format: Format,
    /// Write the comic and the page on the card.
    pub citation: bool,
}

impl Default for CardSettings {
    fn default() -> Self {
        Self {
            format: Format::Wide,
            citation: true,
        }
    }
}

/// What the reader picked on a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Balloon {
        balloon: NormRect,
        panel: NormRect,
    },
    Panel(NormRect),
    /// Drawn by hand, so it is taken exactly as it is.
    Area(NormRect),
}

impl Pick {
    /// The balloon or else the panel at a point of the page; the whole page outside both.
    pub fn at(balloons: &[NormRect], panels: &[NormRect], x: f32, y: f32) -> Self {
        let smallest = |rects: &[NormRect], x: f32, y: f32| {
            rects
                .iter()
                .filter(|r| r.contains_point(x, y))
                .min_by(|a, b| a.area().total_cmp(&b.area()))
                .copied()
        };
        match smallest(balloons, x, y) {
            Some(balloon) => {
                let (cx, cy) = balloon.center();
                let panel = smallest(panels, cx, cy).or_else(|| smallest(panels, x, y));
                Self::Balloon {
                    balloon,
                    panel: panel.unwrap_or(NormRect::FULL),
                }
            }
            None => Self::Panel(smallest(panels, x, y).unwrap_or(NormRect::FULL)),
        }
    }

    pub fn rect(&self) -> NormRect {
        match *self {
            Self::Balloon { balloon, .. } => balloon,
            Self::Panel(rect) | Self::Area(rect) => rect,
        }
    }
}

/// The pictures a card is made of.
pub struct Source {
    page: Option<usize>,
    /// Cut out along its outline where possible.
    balloon: Option<RgbaImage>,
    panel: RgbaImage,
    /// The panel is only there for the background.
    bare: bool,
}

impl Source {
    pub fn cut(page: &RgbaImage, index: usize, pick: &Pick) -> Self {
        let (balloon, panel) = match pick {
            Pick::Balloon { balloon, panel } => (
                Some(cut_balloon(page, balloon).unwrap_or_else(|| crop(page, balloon))),
                crop(page, &tidy(page, panel)),
            ),
            Pick::Panel(panel) => (None, crop(page, &tidy(page, panel))),
            Pick::Area(area) => (None, crop(page, area)),
        };
        Self {
            page: Some(index),
            balloon,
            panel,
            bare: false,
        }
    }

    /// Nothing but the background for a cut-out object.
    fn behind(item: &Item) -> Self {
        let panel = item.cutout.around.clone().unwrap_or_else(|| {
            let mut own = item.cutout.image.clone();
            for p in own.pixels_mut() {
                let cover = f32::from(p.0[3]) / 255.0;
                let on_gray = |v: u8| (f32::from(v) * cover + 110.0 * (1.0 - cover)) as u8;
                p.0 = [on_gray(p.0[0]), on_gray(p.0[1]), on_gray(p.0[2]), 255];
            }
            own
        });
        Self {
            page: item.page,
            balloon: None,
            panel,
            bare: true,
        }
    }
}

/// A picked panel or area without its surroundings.
pub fn cut_panel(page: &RgbaImage, pick: &Pick) -> RgbaImage {
    Source::cut(page, 0, pick).panel
}

/// `rect` in whole pixels: left, top, width and height.
fn pixels(page: &RgbaImage, rect: &NormRect) -> [u32; 4] {
    let (w, h) = (page.width() as f32, page.height() as f32);
    let x0 = ((rect.x0 * w).round() as u32).min(page.width() - 1);
    let y0 = ((rect.y0 * h).round() as u32).min(page.height() - 1);
    let x1 = ((rect.x1 * w).round() as u32).clamp(x0 + 1, page.width());
    let y1 = ((rect.y1 * h).round() as u32).clamp(y0 + 1, page.height());
    [x0, y0, x1 - x0, y1 - y0]
}

fn crop(page: &RgbaImage, rect: &NormRect) -> RgbaImage {
    let [x, y, w, h] = pixels(page, rect);
    imageops::crop_imm(page, x, y, w, h).to_image()
}

/// Moves the sides of a detected panel to where the gutter ends, so that neither a strip of
/// paper nor a piece of the next panel gets onto the card.
fn tidy(page: &RgbaImage, panel: &NormRect) -> NormRect {
    /// How far a detected side may be off, as a share of the page's shorter side.
    const OFF: f32 = 0.015;
    /// How different from the paper a pixel of the gutter may be.
    const PAPER: u8 = 24;

    let (w, h) = page.dimensions();
    let rim = (0..w)
        .flat_map(|x| [(x, 1.min(h - 1)), (x, h.saturating_sub(2))])
        .chain((0..h).flat_map(|y| [(1.min(w - 1), y), (w.saturating_sub(2), y)]));
    let Some(paper) = main_color(rim.map(|(x, y)| page.get_pixel(x, y).0)) else {
        return *panel;
    };
    let is_paper = |x: u32, y: u32| {
        let p = page.get_pixel(x, y).0;
        (0..3).all(|c| p[c].abs_diff(paper[c]) <= PAPER)
    };
    let [x, y, pw, ph] = pixels(page, panel);
    // The corners are left out: panels may be a little crooked.
    let (across, down) = (x + pw / 10..x + pw - pw / 10, y + ph / 10..y + ph - ph / 10);
    // How much of a line across the page is not paper.
    let drawn = |vertical: bool, at: u32| {
        let line = if vertical { &down } else { &across };
        let other = line.clone().filter(|&along| {
            let (x, y) = if vertical { (at, along) } else { (along, at) };
            !is_paper(x, y)
        });
        other.count() as f32 / line.len().max(1) as f32
    };
    let gutter = |vertical: bool, at: u32| drawn(vertical, at) <= 0.02;
    // Scanned frames fade into the paper over a few pixels.
    let past_soft_edge = |vertical: bool, line: i64, inwards: i64| -> u32 {
        (0..6)
            .map(|step| line + step * inwards)
            .filter(|l| (0..i64::from(if vertical { w } else { h })).contains(l))
            .find(|&l| drawn(vertical, l as u32) > 0.9)
            .map_or(line, |solid| {
                solid + if solid == line { 0 } else { inwards }
            }) as u32
    };
    let off = ((w.min(h) as f32 * OFF) as i64).max(1);
    // Comes from outside: past the neighbour's edge if need be, through the gutter, and stops
    // at the first line that has something drawn on it.
    let side = |vertical: bool, at: u32, inwards: i64, end: u32| -> u32 {
        let mut in_gutter = false;
        for step in -off..=off {
            let line = i64::from(at) + step * inwards;
            if !(0..i64::from(end)).contains(&line) {
                continue;
            }
            match (gutter(vertical, line as u32), in_gutter) {
                (true, _) => in_gutter = true,
                (false, true) => return past_soft_edge(vertical, line, inwards),
                (false, false) => {}
            }
        }
        at
    };
    let x0 = side(true, x, 1, w);
    let x1 = side(true, x + pw - 1, -1, w) + 1;
    let y0 = side(false, y, 1, h);
    let y1 = side(false, y + ph - 1, -1, h) + 1;
    if x1 <= x0 || y1 <= y0 {
        return *panel;
    }
    let (w, h) = (w as f32, h as f32);
    NormRect::new(x0 as f32 / w, y0 as f32 / h, x1 as f32 / w, y1 as f32 / h)
}

/// Cuts a balloon out along its drawn outline; `None` when it has no closed shape.
fn cut_balloon(page: &RgbaImage, rect: &NormRect) -> Option<RgbaImage> {
    let (cut, _, _) = cut_balloon_in_place(page, rect)?;
    Some(cut)
}

/// Cuts out all balloons of a page whole, each with its exact place. Balloons that are joined
/// are cut out together. `None` for those without a closed shape.
pub fn cut_balloons(page: &RgbaImage, rects: &[NormRect]) -> Vec<Option<(RgbaImage, NormRect)>> {
    /// Joined balloons are this close, as a share of the page.
    const NEAR: f32 = 0.01;
    rects
        .iter()
        .map(|rect| {
            let mut together = *rect;
            // Each round takes in the neighbours of what was cut off.
            for _ in 0..4 {
                if let Some((cut, area, true)) = cut_balloon_in_place(page, &together) {
                    // Not if only a neighbour was found.
                    let found = area.intersection_area(rect) >= 0.7 * rect.area();
                    return found.then_some((cut, area));
                }
                let reach = together.inflate(NEAR);
                let wider = rects
                    .iter()
                    .filter(|r| reach.intersection_area(r) > 0.0)
                    .fold(together, |all, r| all.union(r));
                if wider == together {
                    return None;
                }
                together = wider;
            }
            None
        })
        .collect()
}

/// The balloon, its place on the page, and whether all of it is there.
fn cut_balloon_in_place(page: &RgbaImage, rect: &NormRect) -> Option<(RgbaImage, NormRect, bool)> {
    /// Room for the outline and the tail around the detected box, as a share of the page.
    /// More is tried when a long tail, or a second balloon joined to this one, is cut off.
    const ROOM: [f32; 3] = [0.012, 0.05, 0.12];

    let mut cut_short = None;
    for room in ROOM {
        match cut_balloon_within(page, rect, &rect.inflate(room).clamped()) {
            Some(found) if found.2 => return Some(found),
            found => cut_short = cut_short.or(found),
        }
    }
    cut_short
}

/// Looks for the balloon at `rect` no further than `room`; also says whether all of it is there.
fn cut_balloon_within(
    page: &RgbaImage,
    rect: &NormRect,
    room: &NormRect,
) -> Option<(RgbaImage, NormRect, bool)> {
    /// How different from the balloon's colour its inside may be.
    const TOLERANCE: u8 = 40;
    /// Smaller than this share of its box, the area found is not the balloon.
    const SMALLEST: f32 = 0.35;
    /// Larger than this, it is more than a balloon.
    const LARGEST: f32 = 4.0;

    let [box_x, box_y, box_w, box_h] = pixels(page, rect);
    let [room_x, room_y, _, _] = pixels(page, room);
    let image = crop(page, room);
    let (w, h) = (image.width() as usize, image.height() as usize);
    if w < 12 || h < 12 {
        return None;
    }
    let pixel = |i: usize| image.get_pixel((i % w) as u32, (i / w) as u32).0;
    // The middle of the detected box.
    let (left, top) = ((box_x - room_x) as usize, (box_y - room_y) as usize);
    let (box_w, box_h) = (box_w as usize, box_h as usize);
    let columns = left + box_w / 5..left + box_w - box_w / 5;
    let rows = top + box_h / 5..top + box_h - box_h / 5;
    let in_middle = |i: &usize| columns.contains(&(i % w)) && rows.contains(&(i / w));
    let middle = (0..w * h).filter(in_middle);
    let color = main_color(middle.clone().map(pixel))?;
    let plain: Vec<bool> = (0..w * h)
        .map(|i| {
            let p = pixel(i);
            (0..3).all(|c| p[c].abs_diff(color[c]) <= TOLERANCE)
        })
        .collect();
    let (labels, count) = label(&plain, true, w, h);
    let mut sizes = vec![0usize; count];
    for l in middle.map(|i| labels[i]).filter(|l| *l != usize::MAX) {
        sizes[l] += 1;
    }
    let (inside, _) = sizes.iter().enumerate().max_by_key(|(_, s)| **s)?;
    let mut mask: Vec<bool> = labels.iter().map(|&l| l == inside).collect();

    let on_rim = |i: usize| i.is_multiple_of(w) || i % w == w - 1 || i / w == 0 || i / w == h - 1;
    let leaks = (0..w * h).filter(|&i| on_rim(i) && mask[i]).count();
    if leaks * 8 > 2 * (w + h) {
        return None; // The paper runs on into the gutter or the next balloon.
    }
    // Letters are holes; whatever reaches the rim is the art around the balloon.
    let (labels, count) = label(&mask, false, w, h);
    let mut outside = vec![false; count];
    for i in (0..w * h).filter(|&i| on_rim(i) && labels[i] != usize::MAX) {
        outside[labels[i]] = true;
    }
    for (cell, &l) in mask.iter_mut().zip(&labels) {
        *cell |= l != usize::MAX && !outside[l];
    }
    let found = mask.iter().filter(|m| **m).count() as f32 / (box_w * box_h) as f32;
    if !(SMALLEST..=LARGEST).contains(&found) {
        return None;
    }

    // The outline is taken equally wide all around, so that dark art behind the balloon does
    // not hang on to it: as wide as most of what lies around the balloon is dark.
    let light = |p: [u8; 4]| p[..3].iter().map(|&v| u32::from(v)).sum::<u32>();
    let ink = light([color[0], color[1], color[2], 0]) / 3;
    let widest = (page.width().min(page.height()) / 150).max(3);
    let mut grown = mask.clone();
    for step in 0..widest {
        let before = grown.clone();
        let (mut ring, mut dark) = (0, 0);
        for i in (0..w * h).filter(|&i| !before[i]) {
            let (x, y) = (i % w, i / w);
            let (left, right) = (x > 0, x + 1 < w);
            let (up, down) = (y > 0, y + 1 < h);
            // Straight and diagonal neighbours by turns make round corners.
            let diagonal = step % 2 == 1;
            if (left && before[i - 1])
                || (right && before[i + 1])
                || (up && before[i - w])
                || (down && before[i + w])
                || (diagonal
                    && ((left && up && before[i - w - 1])
                        || (right && up && before[i - w + 1])
                        || (left && down && before[i + w - 1])
                        || (right && down && before[i + w + 1])))
            {
                grown[i] = true;
                ring += 1;
                dark += usize::from(light(pixel(i)) < ink);
            }
        }
        if dark * 2 > ring {
            mask.clone_from(&grown);
        }
    }

    let mut cut = image.clone();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        // A soft edge: the share of neighbours that belong to it too.
        let around = (y.saturating_sub(1)..=(y + 1).min(h - 1))
            .flat_map(|y| (x.saturating_sub(1)..=(x + 1).min(w - 1)).map(move |x| y * w + x));
        let (mut all, mut covered) = (0u32, 0u32);
        for n in around {
            all += 1;
            covered += u32::from(mask[n]);
        }
        let alpha = if mask[i] { 255 * covered / all } else { 0 };
        cut.get_pixel_mut(x as u32, y as u32).0[3] = alpha as u8;
        if mask[i] {
            (x0, y0) = (x0.min(x), y0.min(y));
            (x1, y1) = (x1.max(x + 1), y1.max(y + 1));
        }
    }
    let size = ((x1 - x0) as u32, (y1 - y0) as u32);
    let cut = imageops::crop_imm(&cut, x0 as u32, y0 as u32, size.0, size.1).to_image();
    let (page_w, page_h) = (page.width() as f32, page.height() as f32);
    let (left, top) = (room_x as f32, room_y as f32);
    let area = NormRect::new(
        (left + x0 as f32) / page_w,
        (top + y0 as f32) / page_h,
        (left + x1 as f32) / page_w,
        (top + y1 as f32) / page_h,
    );
    // What ends at the edge of the page is not cut off.
    let cut_off = (room_x > 0 && x0 == 0)
        || (room_y > 0 && y0 == 0)
        || (room_x + (w as u32) < page.width() && x1 == w)
        || (room_y + (h as u32) < page.height() && y1 == h);
    Some((cut, area, !cut_off))
}

/// How a picture sits on the card.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    /// 1 fits it into the card with a margin around it.
    zoom: f32,
    /// Distance of its middle from the card's, as a share of the card.
    offset: [f32; 2],
}

impl Layout {
    const START: Self = Self {
        zoom: 1.0,
        offset: [0.0; 2],
    };

    /// The sides of the picture on a card of `w` by `h` pixels: left, top, right and bottom.
    fn place(&self, picture: &RgbaImage, format: Format, w: f32, h: f32) -> [f32; 4] {
        let enlarged = fitted(picture, format) * self.zoom * w / format.size()[0] as f32;
        let (dw, dh) = (
            picture.width() as f32 * enlarged,
            picture.height() as f32 * enlarged,
        );
        let left = w * (0.5 + self.offset[0]) - dw / 2.0;
        let top = h * (0.5 + self.offset[1]) - dh / 2.0;
        [left, top, left + dw, top + dh]
    }
}

/// A line of text as a mask, one byte per pixel.
pub struct Line {
    width: u32,
    height: u32,
    cover: Vec<u8>,
}

/// Share of the card the picture fills at most before the reader zooms.
const FIT: [f32; 2] = [0.88, 0.80];
/// Scans get blurry beyond this, so small balloons do not fill the card by themselves.
const MOST_ENLARGED: f32 = 2.6;
const ZOOM: std::ops::RangeInclusive<f32> = 0.3..=4.0;

/// Pixels of a full-size card for each pixel of the picture at zoom 1.
fn fitted(picture: &RgbaImage, format: Format) -> f32 {
    let [w, h] = format.size().map(|v| v as f32);
    let (pw, ph) = (picture.width() as f32, picture.height() as f32);
    (w * FIT[0] / pw).min(h * FIT[1] / ph).min(MOST_ENLARGED)
}

/// The zoom at which the picture covers all of the card.
fn filling(picture: &RgbaImage, format: Format) -> f32 {
    let [w, h] = format.size().map(|v| v as f32);
    let (pw, ph) = (picture.width() as f32, picture.height() as f32);
    ((w / pw).max(h / ph) / fitted(picture, format)).clamp(*ZOOM.start(), *ZOOM.end())
}

/// Draws the card at `scale` of its full size, the last picture in front.
fn compose(
    pictures: &[(&RgbaImage, Layout)],
    surroundings: &RgbaImage,
    format: Format,
    scale: f32,
    line: Option<&Line>,
) -> RgbaImage {
    let [w, h] = format
        .size()
        .map(|v| ((v as f32 * scale).round() as u32).max(1));
    let mut card = backdrop(surroundings, w, h);
    for (picture, layout) in pictures {
        let [left, top, right, bottom] = layout.place(picture, format, w as f32, h as f32);
        let (dw, dh) = (right - left, bottom - top);
        // Only the part that is on the card is enlarged.
        let (x0, x1) = (left.max(0.0).round(), right.min(w as f32).round());
        let (y0, y1) = (top.max(0.0).round(), bottom.min(h as f32).round());
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let part = NormRect::new(
            (x0 - left) / dw,
            (y0 - top) / dh,
            (x1 - left) / dw,
            (y1 - top) / dh,
        );
        let shown = crop(picture, &part.clamped());
        let shown = resize(shown, (x1 - x0) as u32, (y1 - y0) as u32);
        cast_shadow(&mut card, &shown, x0 as u32, y0 as u32);
        imageops::overlay(&mut card, &shown, x0 as i64, y0 as i64);
    }
    if let Some(line) = line {
        write_line(&mut card, line, format, scale);
    }
    card
}

/// Resizes a picture without the colors of transparent pixels getting into its edges.
pub fn resize(mut picture: RgbaImage, w: u32, h: u32) -> RgbaImage {
    let clear = picture.pixels().any(|p| p.0[3] < 255);
    if clear {
        for p in picture.pixels_mut() {
            let alpha = u32::from(p.0[3]);
            for c in 0..3 {
                p.0[c] = ((u32::from(p.0[c]) * alpha + 127) / 255) as u8;
            }
        }
    }
    let mut resized = imageops::resize(&picture, w, h, FilterType::CatmullRom);
    if clear {
        for p in resized.pixels_mut() {
            let alpha = u32::from(p.0[3]).max(1);
            for c in 0..3 {
                p.0[c] = ((u32::from(p.0[c]) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    resized
}

/// A blurred, slightly darkened copy of `picture` that covers the card.
pub fn backdrop(picture: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    /// Pixels along the card's longer side that are left of the picture.
    const COARSE: f32 = 96.0;
    const BRIGHTNESS: f32 = 0.72;

    let aspect = w as f32 / h as f32;
    let (pw, ph) = (picture.width() as f32, picture.height() as f32);
    let (cw, ch) = if pw / ph > aspect {
        (ph * aspect / pw, 1.0)
    } else {
        (1.0, pw / aspect / ph)
    };
    let part = crop(
        picture,
        &NormRect::new(
            0.5 - cw / 2.0,
            0.5 - ch / 2.0,
            0.5 + cw / 2.0,
            0.5 + ch / 2.0,
        ),
    );
    let shrink = COARSE / w.max(h) as f32;
    let side = |v: u32| ((v as f32 * shrink).round() as u32).max(2);
    let small = imageops::resize(&part, side(w), side(h), FilterType::Triangle);
    let mut small = imageops::blur(&small, 2.2);
    for p in small.pixels_mut() {
        for c in 0..3 {
            p.0[c] = (f32::from(p.0[c]) * BRIGHTNESS) as u8;
        }
        p.0[3] = 255;
    }
    imageops::resize(&small, w, h, FilterType::CatmullRom)
}

/// Darkens the card softly around `picture`, which will be drawn at `left`, `top`.
fn cast_shadow(card: &mut RgbaImage, picture: &RgbaImage, left: u32, top: u32) {
    const DARKEST: f32 = 0.5;
    let (w, h) = card.dimensions();
    let shrink = 120.0 / w.max(h) as f32;
    let (sw, sh) = (
        ((w as f32 * shrink).round() as u32).max(1),
        ((h as f32 * shrink).round() as u32).max(1),
    );
    let mut cover = image::GrayImage::new(w, h);
    for (x, y, p) in picture.enumerate_pixels() {
        cover.put_pixel(left + x, top + y, image::Luma([p.0[3]]));
    }
    let small = imageops::resize(&cover, sw, sh, FilterType::Triangle);
    let soft = imageops::resize(&imageops::blur(&small, 1.6), w, h, FilterType::Triangle);
    for (p, s) in card.pixels_mut().zip(soft.pixels()) {
        let keep = 1.0 - DARKEST * f32::from(s.0[0]) / 255.0;
        for c in 0..3 {
            p.0[c] = (f32::from(p.0[c]) * keep) as u8;
        }
    }
}

/// Height of the citation's letters, in pixels of a full-size card.
pub const LINE_SIZE: f32 = 30.0;

/// Puts the citation on a dark strip near the bottom.
pub fn write_line(card: &mut RgbaImage, line: &Line, format: Format, scale: f32) {
    let (w, h) = card.dimensions();
    let px = |v: f32| (v * scale).round() as i64;
    let (pad_x, pad_y) = (px(16.0), px(7.0));
    let (strip_w, strip_h) = (
        i64::from(line.width) + 2 * pad_x,
        i64::from(line.height) + 2 * pad_y,
    );
    let (left, top) = match format {
        Format::Wide => (
            i64::from(w) - strip_w - px(32.0),
            i64::from(h) - strip_h - px(28.0),
        ),
        // Apps put their buttons and captions over the bottom of a tall picture.
        Format::Tall => (
            (i64::from(w) - strip_w) / 2,
            (i64::from(h) as f32 * 0.86) as i64 - strip_h,
        ),
    };
    let radius = strip_h as f32 * 0.3;
    let mut mix = |x: i64, y: i64, color: u8, share: f32| {
        if x >= 0 && y >= 0 && x < i64::from(w) && y < i64::from(h) && share > 0.0 {
            let p = card.get_pixel_mut(x as u32, y as u32);
            for c in 0..3 {
                let old = f32::from(p.0[c]);
                p.0[c] = (old + (f32::from(color) - old) * share).round() as u8;
            }
        }
    };
    for y in 0..strip_h {
        for x in 0..strip_w {
            let beyond = |v: i64, size: i64| {
                let v = v as f32 + 0.5;
                (radius - v).max(v - (size as f32 - radius)).max(0.0)
            };
            let away = beyond(x, strip_w).hypot(beyond(y, strip_h));
            let inside = (radius - away + 0.5).clamp(0.0, 1.0);
            mix(left + x, top + y, 0, 0.55 * inside);
        }
    }
    for (i, &cover) in line.cover.iter().enumerate() {
        let (x, y) = (
            i as i64 % i64::from(line.width),
            i as i64 / i64::from(line.width),
        );
        let share = f32::from(cover) / 255.0 * 0.92;
        mix(left + pad_x + x, top + pad_y + y, 255, share);
    }
}

/// Draws text with the app's own fonts, `size` pixels high and at most `widest` pixels wide.
pub fn draw_line(ctx: &egui::Context, text: &str, size: f32, widest: f32) -> Option<Line> {
    let density = ctx.pixels_per_point();
    let mut font = egui::FontId::proportional(size / density);
    ctx.fonts_mut(|fonts| {
        let lay_out = |fonts: &mut egui::epaint::text::FontsView<'_>, font: &egui::FontId| {
            fonts.layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE)
        };
        let mut galley = lay_out(fonts, &font);
        let width = galley.size().x * density;
        if width > widest {
            font.size *= widest / width;
            galley = lay_out(fonts, &font);
        }
        let width = (galley.size().x * density).ceil() as u32;
        let height = (galley.size().y * density).ceil() as u32;
        if width == 0 || height == 0 {
            return None;
        }
        let atlas = fonts.image();
        let mut cover = vec![0u8; (width * height) as usize];
        for row in &galley.rows {
            for glyph in &row.row.glyphs {
                let uv = glyph.uv_rect;
                let corner = (row.pos.to_vec2() + glyph.pos.to_vec2() + uv.offset) * density;
                let (left, top) = (corner.x.round() as i64, corner.y.round() as i64);
                for v in uv.min[1]..uv.max[1] {
                    for u in uv.min[0]..uv.max[0] {
                        let x = left + i64::from(u - uv.min[0]);
                        let y = top + i64::from(v - uv.min[1]);
                        if x < 0 || y < 0 || x >= i64::from(width) || y >= i64::from(height) {
                            continue;
                        }
                        let ink = atlas.pixels[usize::from(v) * atlas.size[0] + usize::from(u)];
                        let cell = &mut cover[(y * i64::from(width) + x) as usize];
                        *cell = ink.a().max(*cell);
                    }
                }
            }
        }
        Some(Line {
            width,
            height,
            cover,
        })
    })
}

/// "Series #3 · p. 12", from the comic's own title or else its file name.
pub fn citation(title: Option<&str>, path: &Path, page: usize) -> String {
    format!("{} · p. {}", comic_name(title, path), page + 1)
}

/// The title of a comic, or else what its file is called.
pub fn comic_name(title: Option<&str>, path: &Path) -> String {
    title.map(str::to_owned).unwrap_or_else(|| {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        name.replace('_', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// Turns a citation into something a file can be called.
pub fn plain_name(citation: &str) -> String {
    let name: String = citation
        .replace(" · p. ", " p")
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .take(100)
        .collect();
    name.trim().to_owned()
}

fn file_name(citation: &str, format: Format) -> String {
    let shape = format.label().replace(':', "x");
    format!("{} {shape}.png", plain_name(citation))
}

/// A cut-out object on the card.
struct Figure {
    id: u64,
    /// Already turned around if `flipped`.
    image: RgbaImage,
    flipped: bool,
    layout: Layout,
}

/// All that the look of a card depends on, except its pictures.
#[derive(Clone, PartialEq)]
struct Look {
    format: Format,
    layout: Layout,
    balloon: bool,
    figures: Vec<(u64, bool, Layout)>,
    line: Option<String>,
    scale: f32,
}

struct Preview {
    look: Look,
    texture: egui::TextureHandle,
}

/// The window where a card is finished, saved and copied.
#[derive(Default)]
pub struct Studio {
    pub open: bool,
    source: Option<Source>,
    /// Show the balloon alone rather than its panel.
    balloon: bool,
    citation: String,
    /// Of the panel or balloon.
    layout: Option<Layout>,
    /// In front of it, the last one foremost.
    figures: Vec<Figure>,
    next_figure: u64,
    /// The figure being changed; otherwise the panel or balloon is.
    active: Option<u64>,
    preview: Option<Preview>,
    message: Option<String>,
}

impl Studio {
    /// Starts a new card; the window opens, or comes to the front.
    pub fn start(&mut self, ctx: &egui::Context, source: Source, citation: String) {
        if self.open {
            ctx.send_viewport_cmd_to(Self::viewport(), egui::ViewportCommand::Focus);
        }
        *self = Self {
            open: true,
            balloon: source.balloon.is_some(),
            source: Some(source),
            citation,
            ..Self::default()
        };
    }

    /// Puts a cut-out object on the open card, or on a new one of its own.
    pub fn add_cutout(&mut self, ctx: &egui::Context, item: &Item) {
        /// Leaves something to see of the picture behind it.
        const BESIDE: f32 = 0.7;

        if !self.open {
            self.start(ctx, Source::behind(item), item.citation.clone());
        } else {
            ctx.send_viewport_cmd_to(Self::viewport(), egui::ViewportCommand::Focus);
        }
        let alone = self.figures.is_empty() && self.picture().is_none();
        self.next_figure += 1;
        self.figures.push(Figure {
            id: self.next_figure,
            image: item.cutout.image.clone(),
            flipped: false,
            layout: Layout {
                zoom: if alone { 1.0 } else { BESIDE },
                ..Layout::START
            },
        });
        self.active = Some(self.next_figure);
        self.message = None;
    }

    fn active_figure(&mut self) -> Option<&mut Figure> {
        let id = self.active?;
        self.figures.iter_mut().find(|f| f.id == id)
    }

    fn remove_figure(&mut self, id: u64) {
        self.figures.retain(|f| f.id != id);
        self.active = None;
    }

    /// How the picture sits that is being changed.
    fn layout_mut(&mut self) -> &mut Layout {
        let at = self
            .active
            .and_then(|id| self.figures.iter().position(|f| f.id == id));
        match at {
            Some(at) => &mut self.figures[at].layout,
            None => self.layout.get_or_insert(Layout::START),
        }
    }

    fn viewport() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("paneltrail_card")
    }

    pub fn show_window(
        &mut self,
        ctx: &egui::Context,
        settings: &mut CardSettings,
        cutouts: &mut Board,
    ) {
        if !self.open {
            return;
        }
        let closed = ctx.show_viewport_immediate(
            Self::viewport(),
            egui::ViewportBuilder::default()
                .with_title("Paneltrail — card")
                .with_inner_size([980.0, 680.0]),
            |ui, _| {
                self.ui(ui, settings, cutouts);
                ui.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape))
            },
        );
        if closed {
            self.open = false;
            // The pictures are large.
            self.source = None;
            self.figures.clear();
            self.preview = None;
        }
    }

    /// The panel or balloon.
    fn picture(&self) -> Option<&RgbaImage> {
        let source = self.source.as_ref().filter(|s| !s.bare)?;
        let balloon = source.balloon.as_ref().filter(|_| self.balloon);
        Some(balloon.unwrap_or(&source.panel))
    }

    /// Everything in front of the background, from back to front.
    fn pictures(&self) -> Vec<(&RgbaImage, Layout)> {
        let picture = self
            .picture()
            .map(|p| (p, self.layout.unwrap_or(Layout::START)));
        picture
            .into_iter()
            .chain(self.figures.iter().map(|f| (&f.image, f.layout)))
            .collect()
    }

    /// The foremost figure at a point of the card, where it is not transparent.
    fn figure_at(&self, format: Format, x: f32, y: f32) -> Option<u64> {
        let [w, h] = format.size().map(|v| v as f32);
        let found = self.figures.iter().rev().find(|figure| {
            let [left, top, right, bottom] = figure.layout.place(&figure.image, format, w, h);
            let (u, v) = (
                (x * w - left) / (right - left),
                (y * h - top) / (bottom - top),
            );
            let (iw, ih) = (figure.image.width() as f32, figure.image.height() as f32);
            (0.0..1.0).contains(&u)
                && (0.0..1.0).contains(&v)
                && figure.image.get_pixel((u * iw) as u32, (v * ih) as u32).0[3] > 0
        });
        found.map(|figure| figure.id)
    }

    fn line_text(&self, settings: &CardSettings) -> Option<String> {
        let text = self.citation.trim();
        (settings.citation && !text.is_empty()).then(|| text.to_owned())
    }

    fn render(
        &self,
        ctx: &egui::Context,
        settings: &CardSettings,
        scale: f32,
    ) -> Option<RgbaImage> {
        let widest = settings.format.size()[0] as f32 * 0.8 * scale;
        let line = self
            .line_text(settings)
            .and_then(|text| draw_line(ctx, &text, LINE_SIZE * scale, widest));
        let source = self.source.as_ref()?;
        Some(compose(
            &self.pictures(),
            &source.panel,
            settings.format,
            scale,
            line.as_ref(),
        ))
    }

    fn ui(&mut self, ui: &mut egui::Ui, settings: &mut CardSettings, cutouts: &mut Board) {
        let ctx = ui.ctx().clone();
        if let Some(id) = self.active
            && !ctx.text_edit_focused()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
        {
            self.remove_figure(id);
        }
        egui::Panel::top("card_toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for format in Format::ALL {
                    let choice = ui.selectable_value(&mut settings.format, format, format.label());
                    if choice.on_hover_text(format.description()).clicked() {
                        self.layout = None;
                        for figure in &mut self.figures {
                            figure.layout.offset = [0.0; 2];
                        }
                    }
                }
                ui.separator();
                if self.source.as_ref().is_some_and(|s| s.balloon.is_some()) {
                    let before = self.balloon;
                    ui.selectable_value(&mut self.balloon, true, "Balloon");
                    ui.selectable_value(&mut self.balloon, false, "Whole panel");
                    if before != self.balloon {
                        self.layout = None;
                    }
                    ui.separator();
                }
                ui.add(
                    egui::Slider::new(&mut self.layout_mut().zoom, ZOOM)
                        .logarithmic(true)
                        .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                        .custom_parser(|s| {
                            Some(s.trim_end_matches('%').trim().parse::<f64>().ok()? / 100.0)
                        })
                        .text("Size"),
                );
                if ui
                    .button("Fit")
                    .on_hover_text("All of the picture, on its blurred copy")
                    .clicked()
                {
                    *self.layout_mut() = Layout::START;
                }
                if ui
                    .button("Fill")
                    .on_hover_text("Crop the picture to the shape of the card")
                    .clicked()
                {
                    let format = settings.format;
                    let zoom = match self.active_figure() {
                        Some(figure) => Some(filling(&figure.image, format)),
                        None => self.picture().map(|picture| filling(picture, format)),
                    };
                    if let Some(zoom) = zoom {
                        *self.layout_mut() = Layout {
                            zoom,
                            ..Layout::START
                        };
                    }
                }
                self.figure_buttons(ui, cutouts);
            });
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut settings.citation, "Citation:")
                    .on_hover_text("Write the comic and the page on the card");
                ui.add_enabled(
                    settings.citation,
                    egui::TextEdit::singleline(&mut self.citation).desired_width(320.0),
                );
                ui.separator();
                if ui.button("Save...").clicked() {
                    self.save(&ctx, settings);
                }
                if ui
                    .button("Copy")
                    .on_hover_text("Copy to the clipboard as an image")
                    .clicked()
                    && let Some(card) = self.render(&ctx, settings, 1.0)
                {
                    ctx.copy_image(to_color_image(&card));
                    self.message = Some("Card copied to the clipboard.".into());
                }
                if ui
                    .button("Open in image editor")
                    .on_hover_text("Saves a PNG and opens it with your default image app")
                    .clicked()
                    && let Some(card) = self.render(&ctx, settings, 1.0)
                {
                    let opened = save_temp(&card, "card").and_then(|path| open_path(&path));
                    self.message = Some(match opened {
                        Ok(()) => "Opened in your image editor.".into(),
                        Err(message) => message,
                    });
                }
            });
            let message = self.message.as_deref();
            let hint = if self.figures.is_empty() {
                "Drag the picture to move it, scroll to resize it."
            } else {
                "Click a cut-out to select it. Drag to move, scroll to resize, Delete removes it."
            };
            ui.label(egui::RichText::new(message.unwrap_or(hint)).small().weak());
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_gray(40)))
            .show(ui, |ui| self.draw_preview(ui, settings));
    }

    fn figure_buttons(&mut self, ui: &mut egui::Ui, cutouts: &mut Board) {
        if cutouts.items.is_empty() && self.figures.is_empty() {
            return;
        }
        ui.separator();
        let ctx = ui.ctx().clone();
        ui.add_enabled_ui(!cutouts.items.is_empty(), |ui| {
            ui.menu_button("Add cut-out", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(400.0)
                    .show(ui, |ui| {
                        for item in &mut cutouts.items {
                            let texture = item.texture(&ctx).clone();
                            let size = texture.size_vec2();
                            let fit = (64.0 / size.x.max(size.y)).min(1.0);
                            let picture = egui::Image::new((texture.id(), size * fit));
                            let label = format!("#{} · {}", item.id, item.origin());
                            let button = egui::Button::image_and_text(picture, label);
                            if ui.add(button).clicked() {
                                self.add_cutout(&ctx, item);
                                ui.close();
                            }
                        }
                    });
            })
            .response
            .on_hover_text("Put an object you extracted (E) in front of the picture");
        });
        let Some(id) = self.active else { return };
        if ui.button("Flip").clicked()
            && let Some(figure) = self.active_figure()
        {
            imageops::flip_horizontal_in_place(&mut figure.image);
            figure.flipped = !figure.flipped;
        }
        if self.figures.len() > 1
            && ui.button("Front").clicked()
            && let Some(at) = self.figures.iter().position(|f| f.id == id)
        {
            let figure = self.figures.remove(at);
            self.figures.push(figure);
        }
        if ui.button("Remove").on_hover_text("Delete key").clicked() {
            self.remove_figure(id);
        }
    }

    fn draw_preview(&mut self, ui: &mut egui::Ui, settings: &CardSettings) {
        let ctx = ui.ctx().clone();
        let area = ui.available_rect_before_wrap().shrink(16.0);
        let [w, h] = settings.format.size().map(|v| v as f32);
        let points = (area.width() / w).min(area.height() / h).max(0.01);
        let frame = egui::Rect::from_center_size(area.center(), egui::vec2(w, h) * points);

        let response = ui.interact(
            frame,
            ui.scope_id().with("card_preview"),
            egui::Sense::click_and_drag(),
        );
        let pressed = ui.input(|i| i.pointer.press_origin());
        if (response.drag_started() || response.clicked())
            && let Some(at) = pressed.or(response.interact_pointer_pos())
        {
            let at = (at - frame.min) / frame.size();
            self.active = self.figure_at(settings.format, at.x, at.y);
        }
        if response.dragged() {
            let moved = response.drag_delta() / frame.size();
            // Its middle stays on the card, so it cannot get lost.
            let offset = &mut self.layout_mut().offset;
            offset[0] = (offset[0] + moved.x).clamp(-0.5, 0.5);
            offset[1] = (offset[1] + moved.y).clamp(-0.5, 0.5);
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            let scroll = ui.input(|i| i.smooth_scroll_delta().y);
            if scroll != 0.0 {
                let zoom = &mut self.layout_mut().zoom;
                *zoom = (*zoom * (scroll * 0.002).exp()).clamp(*ZOOM.start(), *ZOOM.end());
            }
        }

        let scale = (points * ctx.pixels_per_point()).min(1.0);
        let look = Look {
            format: settings.format,
            layout: self.layout.unwrap_or(Layout::START),
            balloon: self.balloon,
            figures: (self.figures.iter())
                .map(|f| (f.id, f.flipped, f.layout))
                .collect(),
            line: self.line_text(settings),
            scale,
        };
        let current = self.preview.as_ref().is_some_and(|p| p.look == look);
        if !current && let Some(card) = self.render(&ctx, settings, scale) {
            let texture = ctx.load_texture(
                "card_preview",
                to_color_image(&card),
                egui::TextureOptions::LINEAR,
            );
            self.preview = Some(Preview { look, texture });
        }
        if let Some(preview) = &self.preview {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter()
                .image(preview.texture.id(), frame, uv, egui::Color32::WHITE);
        }
        if let Some(figure) = self.active_figure() {
            let size = frame.size();
            let [x0, y0, x1, y1] =
                (figure.layout).place(&figure.image, settings.format, size.x, size.y);
            let area = egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1));
            ui.painter_at(frame).rect_stroke(
                area.translate(frame.min.to_vec2()),
                0.0,
                egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 170, 40)),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn save(&mut self, ctx: &egui::Context, settings: &CardSettings) {
        let fallback = self
            .source
            .as_ref()
            .and_then(|s| s.page)
            .map_or_else(|| "card".into(), |page| format!("card p{}", page + 1));
        let name = if self.citation.trim().is_empty() {
            &fallback
        } else {
            &self.citation
        };
        let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .add_filter("JPEG image", &["jpg", "jpeg"])
            .set_file_name(file_name(name, settings.format))
            .save_file()
        else {
            return;
        };
        let Some(card) = self.render(ctx, settings, 1.0) else {
            return;
        };
        self.message = Some(match write_card(&card, &path) {
            Ok(()) => format!("Saved {}", path.display()),
            Err(e) => format!("Could not save {}: {e}", path.display()),
        });
    }
}

/// Saves as the file's extension says. Cards have no transparent parts.
fn write_card(card: &RgbaImage, path: &Path) -> Result<(), String> {
    let card = image::DynamicImage::ImageRgba8(card.clone()).into_rgb8();
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if matches!(extension.as_str(), "jpg" | "jpeg") {
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut file = std::io::BufWriter::new(file);
        return image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 92)
            .encode_image(&card)
            .map_err(|e| e.to_string());
    }
    card.save(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
    const BLACK: Rgba<u8> = Rgba([0, 0, 0, 255]);
    const RED: Rgba<u8> = Rgba([200, 30, 30, 255]);

    fn fill(page: &mut RgbaImage, [x0, y0, x1, y1]: [u32; 4], color: Rgba<u8>) {
        for y in y0..y1 {
            for x in x0..x1 {
                page.put_pixel(x, y, color);
            }
        }
    }

    /// Two framed panels side by side, with a gutter of 12 pixels.
    fn page() -> RgbaImage {
        let mut page = RgbaImage::from_pixel(600, 600, WHITE);
        for x in [40, 306] {
            fill(&mut page, [x, 40, x + 254, 300], BLACK);
            fill(&mut page, [x + 3, 43, x + 251, 297], RED);
        }
        page
    }

    #[test]
    fn panels_are_cropped_at_their_frame() {
        let page = page();
        let exact = [40, 40, 254, 260];
        for (dx0, dy0, dx1, dy1) in [(0, 0, 0, 0), (-6, -5, 6, 5), (5, 4, -5, -4)] {
            let rect = NormRect::new(
                (40 + dx0) as f32 / 600.0,
                (40 + dy0) as f32 / 600.0,
                (294 + dx1) as f32 / 600.0,
                (300 + dy1) as f32 / 600.0,
            );
            assert_eq!(pixels(&page, &tidy(&page, &rect)), exact);
        }
    }

    #[test]
    fn balloons_lose_what_is_around_them() {
        let mut page = RgbaImage::from_pixel(600, 600, RED);
        for (x, y, p) in page.enumerate_pixels_mut() {
            let away = (x as f32 - 300.0).hypot(y as f32 - 300.0);
            if away < 80.0 {
                *p = if away > 76.0 { BLACK } else { WHITE };
            }
        }
        // Lettering.
        fill(&mut page, [260, 290, 270, 310], BLACK);
        let rect = NormRect::new(0.37, 0.37, 0.63, 0.63);
        let cut = cut_balloon(&page, &rect).expect("a closed balloon");
        let (_, area) = cut_balloons(&page, &[rect])
            .remove(0)
            .expect("a whole balloon");
        assert_eq!(pixels(&page, &area)[2..], [cut.width(), cut.height()]);
        assert!((area.center().0 - 0.5).abs() < 0.005 && (area.center().1 - 0.5).abs() < 0.005);
        let (w, h) = cut.dimensions();
        assert!(w.abs_diff(159) <= 3 && h.abs_diff(159) <= 3, "{w} x {h}");
        assert_eq!(cut.get_pixel(2, 2).0[3], 0);
        assert_eq!(cut.get_pixel(w / 2, h / 2).0, WHITE.0);
        assert!(cut.pixels().any(|p| *p == BLACK));
        let red = cut.pixels().filter(|p| p.0[3] > 0 && p.0[0] == RED.0[0]);
        assert!(red.count() * 50 < (w * h) as usize);
    }

    #[test]
    fn joined_balloons_stay_together() {
        // Three in a chain, longer than the room that is searched around one of them.
        let mut page = RgbaImage::from_pixel(600, 1000, RED);
        for radius in [(104.0, BLACK), (100.0, WHITE)] {
            for (x, y, p) in page.enumerate_pixels_mut() {
                let inside = |cy: f32| (x as f32 - 300.0).hypot(y as f32 - cy) < radius.0;
                if [250.0, 430.0, 610.0].into_iter().any(inside) {
                    *p = radius.1;
                }
            }
        }
        let rects = [250.0, 430.0, 610.0]
            .map(|y: f32| NormRect::new(0.34, (y - 90.0) / 1000.0, 0.66, (y + 90.0) / 1000.0));
        for cut in cut_balloons(&page, &rects) {
            let (_, area) = cut.expect("a whole chain");
            assert!((area.y0 - 0.147).abs() < 0.005, "{area:?}");
            assert!((area.y1 - 0.713).abs() < 0.005, "{area:?}");
        }
    }

    #[test]
    fn the_pointer_takes_balloons_before_panels() {
        let panels = [NormRect::new(0.0, 0.0, 0.5, 0.5)];
        let balloons = [NormRect::new(0.1, 0.1, 0.2, 0.2)];
        let at = |x, y| Pick::at(&balloons, &panels, x, y);
        let (balloon, panel) = (balloons[0], panels[0]);
        assert_eq!(at(0.15, 0.15), Pick::Balloon { balloon, panel });
        assert_eq!(at(0.3, 0.3), Pick::Panel(panel));
        assert_eq!(at(0.8, 0.8), Pick::Panel(NormRect::FULL));
    }

    #[test]
    fn cards_have_the_right_size_and_show_all_of_the_picture() {
        let picture = RgbaImage::from_pixel(300, 200, RED);
        for format in Format::ALL {
            let mut layout = Layout::START;
            let card = compose(&[(&picture, layout)], &picture, format, 1.0, None);
            let [w, h] = format.size();
            assert_eq!(card.dimensions(), (w, h));
            assert_eq!(*card.get_pixel(w / 2, h / 2), RED);
            // The blurred copy around it is darker.
            assert!(card.get_pixel(3, 3).0[0] < 180);
            assert!(card.pixels().all(|p| p.0[3] == 255));

            layout.zoom = filling(&picture, format);
            let card = compose(&[(&picture, layout)], &picture, format, 0.25, None);
            assert_eq!(*card.get_pixel(0, 0), RED);
        }
    }

    #[test]
    fn a_picture_can_hang_over_the_edge() {
        let picture = RgbaImage::from_pixel(300, 200, RED);
        for offset in [[0.5, 0.5], [-0.5, -0.5]] {
            let layout = Layout { zoom: 4.0, offset };
            compose(&[(&picture, layout)], &picture, Format::Wide, 0.3, None);
        }
    }

    #[test]
    fn cut_outs_stand_in_front_of_the_panel() {
        let mut board = Board::default();
        // A white bar on a transparent background whose hidden color is black.
        let mut image = RgbaImage::new(90, 90);
        fill(&mut image, [30, 0, 60, 90], WHITE);
        let cutout = crate::extract::Cutout {
            image,
            rect: NormRect::FULL,
            around: None,
        };
        board.put(4, Vec::new(), cutout, None, "Comic · p. 5".into());
        let ctx = egui::Context::default();
        let format = Format::Wide;
        let render = |studio: &Studio| {
            let source = studio.source.as_ref().unwrap();
            compose(&studio.pictures(), &source.panel, format, 0.5, None)
        };

        // In front of a panel.
        let mut studio = Studio::default();
        let area = Pick::Area(NormRect::new(0.1, 0.1, 0.4, 0.4));
        let source = Source::cut(&page(), 0, &area);
        studio.start(&ctx, source, "Other · p. 1".into());
        studio.add_cutout(&ctx, &board.items[0]);
        assert_eq!((studio.pictures().len(), studio.active), (2, Some(1)));
        assert_eq!(studio.citation, "Other · p. 1");
        let card = render(&studio);
        assert_eq!(*card.get_pixel(480, 270), WHITE);
        // Beside the bar the panel shows through.
        let figure = &studio.figures[0];
        let [x0, _, x1, _] = figure.layout.place(&figure.image, format, 960.0, 540.0);
        let beside = (x0 + (x1 - x0) * 0.2) as u32;
        let through = card.get_pixel(beside, 270).0;
        assert!(through[0] > through[1], "{through:?}");
        assert_eq!(studio.figure_at(format, 0.5, 0.5), Some(1));
        assert_eq!(studio.figure_at(format, beside as f32 / 960.0, 0.5), None);

        // On a card of its own.
        let mut studio = Studio::default();
        studio.add_cutout(&ctx, &board.items[0]);
        assert_eq!(studio.pictures().len(), 1);
        assert_eq!(studio.citation, "Comic · p. 5");
        assert_eq!(*render(&studio).get_pixel(480, 270), WHITE);
        studio.remove_figure(1);
        assert!(studio.pictures().is_empty() && studio.open);
    }

    #[test]
    fn edges_keep_their_color_when_resized() {
        let mut picture = RgbaImage::new(40, 40);
        fill(&mut picture, [10, 10, 30, 30], WHITE);
        let resized = resize(picture, 133, 133);
        let edge: Vec<_> = resized.pixels().filter(|p| p.0[3] > 8).collect();
        assert!(edge.len() > 60 * 60);
        assert!(edge.iter().all(|p| p.0[0] >= 235), "a dark rim");
    }

    #[test]
    fn citations_make_good_file_names() {
        let path = Path::new("x/Some_Comic__03.cbz");
        let plain = citation(None, path, 11);
        assert_eq!(plain, "Some Comic 03 · p. 12");
        assert_eq!(
            file_name(&plain, Format::Tall),
            "Some Comic 03 p12 9x16.png"
        );
        let titled = citation(Some("Who? #3"), path, 0);
        assert_eq!(titled, "Who? #3 · p. 1");
        assert_eq!(file_name(&titled, Format::Wide), "Who  #3 p1 16x9.png");
    }

    #[test]
    fn the_citation_is_drawn_with_the_fonts_of_the_app() {
        let ctx = egui::Context::default();
        let mut drawn = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            drawn = draw_line(ui.ctx(), "Zażółć #3 · p. 12", 30.0, 1000.0);
        });
        // Nothing paints here, which egui checks in debug builds.
        output.textures_delta.clear();
        let line = drawn.expect("text");
        assert!(line.width > 150 && line.height >= 30);
        assert!(line.cover.iter().filter(|c| **c > 200).count() > 300);
    }
}
