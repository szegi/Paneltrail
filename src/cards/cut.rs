//! Cutting a panel or a balloon cleanly out of its page.

use super::{Pick, Source};
use crate::geometry::NormRect;
use crate::lettering::{label, main_color};
use image::{RgbaImage, imageops};

/// A picked panel or area without its surroundings.
pub fn cut_panel(page: &RgbaImage, pick: &Pick) -> RgbaImage {
    Source::cut(page, 0, pick).panel
}

/// `rect` in whole pixels: left, top, width and height.
pub(super) fn pixels(page: &RgbaImage, rect: &NormRect) -> [u32; 4] {
    let (w, h) = (page.width() as f32, page.height() as f32);
    let x0 = ((rect.x0 * w).round() as u32).min(page.width() - 1);
    let y0 = ((rect.y0 * h).round() as u32).min(page.height() - 1);
    let x1 = ((rect.x1 * w).round() as u32).clamp(x0 + 1, page.width());
    let y1 = ((rect.y1 * h).round() as u32).clamp(y0 + 1, page.height());
    [x0, y0, x1 - x0, y1 - y0]
}

pub(super) fn crop(page: &RgbaImage, rect: &NormRect) -> RgbaImage {
    let [x, y, w, h] = pixels(page, rect);
    imageops::crop_imm(page, x, y, w, h).to_image()
}

/// Moves the sides of a detected panel to where the gutter ends, so that neither a strip of
/// paper nor a piece of the next panel gets onto the card.
pub(super) fn tidy(page: &RgbaImage, panel: &NormRect) -> NormRect {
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

/// Cuts a balloon out along its drawn outline; `None` when it has no closed shape, or when it is
/// a narration box without a frame that runs on into its neighbour.
pub(super) fn cut_balloon(page: &RgbaImage, rect: &NormRect) -> Option<RgbaImage> {
    let (cut, area, _) = cut_balloon_in_place(page, rect)?;
    (!runs_on(page, rect, &cut, &area)).then_some(cut)
}

/// Whether `cut` fills all of the detected box, corners too, and has a lot more on one side only.
/// Balloons are round, or stand out evenly around a box that was drawn tight.
fn runs_on(page: &RgbaImage, rect: &NormRect, cut: &RgbaImage, area: &NormRect) -> bool {
    /// This much of the box is covered when it has square corners.
    const SQUARE: f32 = 0.95;
    /// As shares of the box: what is stuck to one side, and what may be on the opposite one.
    const STUCK: f32 = 0.2;
    const EVEN: f32 = 0.05;

    let [x0, y0, w, h] = pixels(page, rect);
    let [left, top, _, _] = pixels(page, area);
    let mut inside = 0u32;
    let mut beyond = [0u32; 4];
    for (x, y, _) in cut.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 0) {
        let (x, y) = (left + x, top + y);
        let sides = [x < x0, x >= x0 + w, y < y0, y >= y0 + h];
        inside += u32::from(!sides.contains(&true));
        for (count, there) in beyond.iter_mut().zip(sides) {
            *count += u32::from(there);
        }
    }
    let share = |count: u32| count as f32 / (w * h) as f32;
    let lopsided = |a: u32, b: u32| share(a.max(b)) > STUCK && share(a.min(b)) < EVEN;
    share(inside) > SQUARE && (lopsided(beyond[0], beyond[1]) || lopsided(beyond[2], beyond[3]))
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

/// What tells the lettering of a balloon from the art around it.
struct Lettering<'a> {
    paper: &'a [bool],
    ink: &'a [bool],
    /// The detected box.
    rows: std::ops::Range<usize>,
    columns: std::ops::Range<usize>,
}

/// Letters that touch the outline hang together with the art outside. They belong to the balloon
/// where it goes on around them on all sides, or on three, if there is only ink on its paper.
fn take_in_lettering(mask: &mut [bool], (w, h): (usize, usize), seen: &Lettering) {
    /// Shares of what lies on three sides: known to be ink or paper, and at least of each.
    const KNOWN: f32 = 0.85;
    const EACH: f32 = 0.1;

    let mut sides = vec![0u8; w * h];
    let mut look = |line: &mut dyn Iterator<Item = usize>| {
        let mut met = false;
        for i in line {
            met |= mask[i];
            sides[i] += u8::from(met);
        }
    };
    for y in 0..h {
        look(&mut (y * w..(y + 1) * w));
        look(&mut (y * w..(y + 1) * w).rev());
    }
    for x in 0..w {
        look(&mut (0..h).map(|y| y * w + x));
        look(&mut (0..h).rev().map(|y| y * w + x));
    }
    let boxed = |i: usize| seen.rows.contains(&(i / w)) && seen.columns.contains(&(i % w));
    let near: Vec<bool> = (0..w * h)
        .map(|i| !mask[i] && sides[i] >= 3 && boxed(i))
        .collect();
    let (labels, count) = label(&near, true, w, h);
    // Cells, paper and ink of each piece.
    let mut pieces = vec![[0u32; 3]; count];
    for (i, &l) in labels.iter().enumerate().filter(|(_, l)| **l != usize::MAX) {
        pieces[l][0] += 1;
        pieces[l][1] += u32::from(seen.paper[i]);
        pieces[l][2] += u32::from(seen.ink[i]);
    }
    let lettering = |[all, paper, ink]: [u32; 3]| {
        let share = |part: u32| part as f32 / all as f32;
        share(paper + ink) >= KNOWN && share(paper) >= EACH && share(ink) >= EACH
    };
    for (i, cell) in mask.iter_mut().enumerate().filter(|(i, _)| near[*i]) {
        *cell |= sides[i] == 4 || lettering(pieces[labels[i]]);
    }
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
    let light = |p: [u8; 4]| p[..3].iter().map(|&v| u32::from(v)).sum::<u32>();
    let ink = light([color[0], color[1], color[2], 0]) / 3;
    let is_ink = |p: [u8; 4]| light(p) < ink;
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
    let seen = Lettering {
        paper: &plain,
        ink: &(0..w * h).map(|i| is_ink(pixel(i))).collect::<Vec<_>>(),
        rows: top..top + box_h,
        columns: left..left + box_w,
    };
    take_in_lettering(&mut mask, (w, h), &seen);
    let found = mask.iter().filter(|m| **m).count() as f32 / (box_w * box_h) as f32;
    if !(SMALLEST..=LARGEST).contains(&found) {
        return None;
    }

    // The outline is taken equally wide all around, so that dark art behind the balloon does
    // not hang on to it: as wide as most of what lies around the balloon is dark.
    let widest = (page.width().min(page.height()) / 150).max(3);
    grow_outline(&mut mask, (w, h), widest, |i| is_ink(pixel(i)));

    let (cut, [x0, y0, x1, y1]) = soft_cut(&image, &mask, (w, h));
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

/// Widens the balloon's outline a ring at a time, keeping each ring that is mostly dark.
fn grow_outline(
    mask: &mut Vec<bool>,
    (w, h): (usize, usize),
    widest: u32,
    is_dark: impl Fn(usize) -> bool,
) {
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
                dark += usize::from(is_dark(i));
            }
        }
        if dark * 2 > ring {
            mask.clone_from(&grown);
        }
    }
}

/// The balloon cut out with a soft edge, and the box around it within the crop.
fn soft_cut(image: &RgbaImage, mask: &[bool], (w, h): (usize, usize)) -> (RgbaImage, [usize; 4]) {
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
    (cut, [x0, y0, x1, y1])
}
