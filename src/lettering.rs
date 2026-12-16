//! Puts translations into the comic's own balloons: finds the balloon around a piece of text,
//! paints over the old lettering in the balloon's colour, and lays new text out to its shape.

use crate::geometry::NormRect;
use image::{Rgba, RgbaImage};

/// How far (per colour channel) a pixel may be from the balloon's colour and still belong to it.
const TOLERANCE: u8 = 40;
/// The text's box grows by this share on each side, as it may hug the lettering.
const MARGIN: f32 = 0.12;
/// Less of the box than this in one colour means there is no plain balloon here.
const SMALLEST_SHARE: f32 = 0.3;
/// Anything larger inside the balloon is a picture, not a letter.
const LARGEST_LETTER_SHARE: f32 = 0.2;
/// Old lettering is painted over a little beyond its edge, where it blurs into the balloon.
const FEATHER: usize = 5;
/// The balloon's outline is stored as this many horizontal slices.
const ROWS: usize = 64;

/// A balloon with its lettering removed, ready for new text.
pub struct Balloon {
    /// Covers the old lettering; transparent elsewhere, so the drawn balloon stays visible.
    pub patch: RgbaImage,
    /// Where `patch` goes on the page.
    pub area: NormRect,
    pub shape: Shape,
    /// The balloon is dark, so its text should be light.
    pub dark: bool,
}

/// Room for text inside a balloon, in coordinates relative to its `area` (0 to 1).
pub struct Shape {
    /// Places to centre the text on: the middle of the old lettering first, then others.
    spots: Vec<Spot>,
    /// Height of the old capital letters.
    letter_height: f32,
}

/// The room around one point of a balloon.
struct Spot {
    /// Left and right edge of each horizontal slice; an empty slice has left >= right.
    rows: Vec<(f32, f32)>,
    center: (f32, f32),
}

/// Finds the balloon around the text in `text`; `None` when it is not on a plain background.
pub fn blank_balloon(page: &RgbaImage, text: &NormRect) -> Option<Balloon> {
    let (page_w, page_h) = (page.width() as f32, page.height() as f32);
    let (dx, dy) = (text.width() * MARGIN, text.height() * MARGIN);
    let area = NormRect::new(text.x0 - dx, text.y0 - dy, text.x1 + dx, text.y1 + dy).clamped();
    let left = (area.x0 * page_w) as u32;
    let top = (area.y0 * page_h) as u32;
    let w = ((area.x1 * page_w).ceil() as u32)
        .min(page.width())
        .checked_sub(left)? as usize;
    let h = ((area.y1 * page_h).ceil() as u32)
        .min(page.height())
        .checked_sub(top)? as usize;
    if w < 12 || h < 12 {
        return None;
    }
    let pixel = |i: usize| {
        page.get_pixel(left + (i % w) as u32, top + (i / w) as u32)
            .0
    };
    // The text's own box, in pixels of the crop.
    let in_text = |x: usize, y: usize| {
        let x = (left as f32 + x as f32) / page_w;
        let y = (top as f32 + y as f32) / page_h;
        text.contains_point(x, y)
    };
    let text_pixels = (text.width() * page_w * text.height() * page_h).max(1.0);

    // The corners of a round balloon's box show the page behind it: look at the middle only.
    let in_middle = |i: &usize| {
        let (x, y) = (i % w, i / w);
        (w / 5..w - w / 5).contains(&x) && (h / 5..h - h / 5).contains(&y)
    };
    let color = main_color((0..w * h).filter(in_middle).map(pixel))?;
    let plain: Vec<bool> = (0..w * h)
        .map(|i| {
            let p = pixel(i);
            (0..3).all(|c| p[c].abs_diff(color[c]) <= TOLERANCE)
        })
        .collect();

    // The balloon is the largest area of that colour within the text's box.
    let (labels, count) = label(&plain, true, w, h);
    let mut sizes = vec![0usize; count];
    for (i, &l) in labels.iter().enumerate() {
        if l != usize::MAX && in_text(i % w, i / w) {
            sizes[l] += 1;
        }
    }
    let (inside, &size) = sizes.iter().enumerate().max_by_key(|(_, s)| **s)?;
    if (size as f32) < text_pixels * SMALLEST_SHARE {
        return None;
    }
    let mut balloon: Vec<bool> = labels.iter().map(|&l| l == inside).collect();

    // Letters are the holes in it; the outline and the art around it reach the crop's edge.
    let (labels, count) = label(&balloon, false, w, h);
    let holes = find_holes(&labels, count, (w, h), in_text, text_pixels);
    let letter_height = letter_height(&holes)?;

    let fill = Rgba([color[0], color[1], color[2], 255]);
    let (patch, columns, lines) = erase_letters(&labels, &holes, &mut balloon, (w, h), fill);

    let spots = find_spots(&balloon, (w, h), columns, lines);
    let luma = 0.3 * f32::from(color[0]) + 0.59 * f32::from(color[1]) + 0.11 * f32::from(color[2]);
    Some(Balloon {
        patch,
        area: NormRect::new(
            left as f32 / page_w,
            top as f32 / page_h,
            (left as usize + w) as f32 / page_w,
            (top as usize + h) as f32 / page_h,
        ),
        shape: Shape {
            spots,
            letter_height: letter_height as f32 / h as f32,
        },
        dark: luma < 110.0,
    })
}

/// The holes in the balloon, with the letters among them marked.
fn find_holes(
    labels: &[usize],
    count: usize,
    (w, h): (usize, usize),
    in_text: impl Fn(usize, usize) -> bool,
    text_pixels: f32,
) -> Vec<Hole> {
    let mut holes = vec![Hole::default(); count];
    for (i, &l) in labels.iter().enumerate() {
        if l != usize::MAX {
            holes[l].add(i % w, i / w);
        }
    }
    for hole in &mut holes {
        hole.is_letter = hole.x0 > 0
            && hole.y0 > 0
            && hole.x1 + 1 < w
            && hole.y1 + 1 < h
            && in_text((hole.x0 + hole.x1) / 2, (hole.y0 + hole.y1) / 2)
            && (hole.pixels as f32) < text_pixels * LARGEST_LETTER_SHARE;
    }
    holes
}

/// Height of the capital letters, in pixels; `None` without letters.
fn letter_height(holes: &[Hole]) -> Option<usize> {
    let mut letter_heights: Vec<usize> = holes
        .iter()
        .filter(|hole| hole.is_letter && hole.pixels >= 12)
        .map(|hole| hole.y1 - hole.y0 + 1)
        .collect();
    if letter_heights.is_empty() {
        return None;
    }
    letter_heights.sort_unstable();
    Some(letter_heights[letter_heights.len() * 3 / 5])
}

/// Fills the letters into the balloon, and returns the patch that covers them, with the columns
/// and lines they were on.
fn erase_letters(
    labels: &[usize],
    holes: &[Hole],
    balloon: &mut [bool],
    (w, h): (usize, usize),
    fill: Rgba<u8>,
) -> (RgbaImage, Vec<usize>, Vec<usize>) {
    let (mut columns, mut lines) = (Vec::new(), Vec::new());
    let mut erase = vec![false; w * h];
    for (i, &l) in labels.iter().enumerate() {
        if l != usize::MAX && holes[l].is_letter {
            balloon[i] = true;
            erase[i] = true;
            columns.push(i % w);
            lines.push(i / w);
        }
    }
    let mut patch = RgbaImage::new(w as u32, h as u32);
    for i in (0..w * h).filter(|&i| erase[i]) {
        let (x, y) = (i % w, i / w);
        for ny in y.saturating_sub(FEATHER)..(y + FEATHER + 1).min(h) {
            for nx in x.saturating_sub(FEATHER)..(x + FEATHER + 1).min(w) {
                if balloon[ny * w + nx] {
                    patch.put_pixel(nx as u32, ny as u32, fill);
                }
            }
        }
    }
    (patch, columns, lines)
}

/// The room around a point of the balloon.
fn spot(balloon: &[bool], (w, h): (usize, usize), center_x: usize, center_y: f32) -> Spot {
    Spot {
        rows: (0..ROWS)
            .map(|row| {
                let y = (row * 2 + 1) * h / (ROWS * 2);
                let filled = |x: usize| balloon[y * w + x];
                if !filled(center_x) {
                    return (0.0, 0.0);
                }
                let x0 = (0..=center_x).rev().take_while(|&x| filled(x)).last();
                let x1 = (center_x..w).take_while(|&x| filled(x)).last();
                (
                    x0.unwrap_or(center_x) as f32 / w as f32,
                    (x1.unwrap_or(center_x) + 1) as f32 / w as f32,
                )
            })
            .collect(),
        center: ((center_x as f32 + 0.5) / w as f32, center_y),
    }
}

/// Places for the text: the middle of the old lettering first, then the widest runs at some
/// heights.
fn find_spots(
    balloon: &[bool],
    (w, h): (usize, usize),
    columns: Vec<usize>,
    lines: Vec<usize>,
) -> Vec<Spot> {
    let mut spots = vec![spot(
        balloon,
        (w, h),
        middle(columns),
        (middle(lines) as f32 + 0.5) / h as f32,
    )];
    // Joined or bent balloons may have more room elsewhere: try the widest run at some heights.
    for step in 4..=16 {
        let row = &balloon[h * step / 20 * w..][..w];
        let mut widest = 0..0;
        let mut start = 0;
        for x in 0..=w {
            if row.get(x).is_none_or(|filled| !filled) {
                if x - start > widest.len() {
                    widest = start..x;
                }
                start = x + 1;
            }
        }
        if !widest.is_empty() {
            spots.push(spot(
                balloon,
                (w, h),
                (widest.start + widest.end) / 2,
                step as f32 / 20.0,
            ));
        }
    }
    spots
}

/// Middle of the range the values cover, leaving out stray specks at either end.
fn middle(mut values: Vec<usize>) -> usize {
    values.sort_unstable();
    let stray = values.len() / 40;
    (values[stray] + values[values.len() - 1 - stray]) / 2
}

#[derive(Clone)]
struct Hole {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    pixels: usize,
    is_letter: bool,
}

impl Default for Hole {
    fn default() -> Self {
        Self {
            x0: usize::MAX,
            y0: usize::MAX,
            x1: 0,
            y1: 0,
            pixels: 0,
            is_letter: false,
        }
    }
}

impl Hole {
    fn add(&mut self, x: usize, y: usize) {
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
        self.pixels += 1;
    }
}

/// The most common colour, averaged over the pixels close to it.
pub fn main_color(pixels: impl Iterator<Item = [u8; 4]>) -> Option<[u8; 3]> {
    let mut bins = std::collections::HashMap::<[u8; 3], (u32, [u32; 3])>::new();
    for p in pixels {
        let bin = bins.entry([p[0] >> 5, p[1] >> 5, p[2] >> 5]).or_default();
        bin.0 += 1;
        for (sum, channel) in bin.1.iter_mut().zip(p) {
            *sum += u32::from(channel);
        }
    }
    let (n, sum) = bins.into_values().max_by_key(|(n, _)| *n)?;
    Some(sum.map(|s| (s / n) as u8))
}

/// Numbers the connected areas of cells equal to `value`; other cells get `usize::MAX`.
pub fn label(cells: &[bool], value: bool, w: usize, h: usize) -> (Vec<usize>, usize) {
    let mut labels = vec![usize::MAX; cells.len()];
    let mut count = 0;
    let mut stack = Vec::new();
    for start in 0..cells.len() {
        if cells[start] != value || labels[start] != usize::MAX {
            continue;
        }
        labels[start] = count;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            let mut visit = |n: usize| {
                if cells[n] == value && labels[n] == usize::MAX {
                    labels[n] = count;
                    stack.push(n);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        count += 1;
    }
    (labels, count)
}

/// Splits text where lines may break; the flag says whether a space comes before the piece.
/// Chinese and Japanese break between any two characters.
pub fn pieces(text: &str) -> Vec<(String, bool)> {
    let mut pieces: Vec<(String, bool)> = Vec::new();
    for word in text.split_whitespace() {
        let mut start = true;
        let mut after_wide = false;
        for c in word.chars() {
            let wide = matches!(c, '\u{3041}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}');
            match pieces.last_mut() {
                Some((last, _)) if !start && !wide && !(after_wide && c.is_alphanumeric()) => {
                    last.push(c);
                }
                _ => pieces.push((c.to_string(), start)),
            }
            start = false;
            after_wide = wide;
        }
    }
    pieces
}

/// One line of fitted text: which pieces it holds and where its top centre goes.
#[derive(Debug, PartialEq)]
pub struct Line {
    pub pieces: std::ops::Range<usize>,
    pub center_x: f32,
    pub top: f32,
}

/// Sizes of the text to fit, measured at font size 1.
pub struct Measured {
    /// Width of each piece, and whether a space comes before it.
    pub pieces: Vec<(f32, bool)>,
    pub space: f32,
    pub line_height: f32,
}

impl Shape {
    /// Finds the largest font size at which the text fits, no larger than the old lettering
    /// looked, for a balloon drawn `width` by `height`. Lines are relative to its corner.
    pub fn fit(&self, text: &Measured, width: f32, height: f32) -> Option<(f32, Vec<Line>)> {
        // Capitals are about 0.72 of the font size.
        let largest = (self.letter_height * height / 0.72 * 1.1).max(1.0);
        let (first, others) = self.spots.split_first()?;
        let best = first.fit(text, largest, width, height);
        if best
            .as_ref()
            .is_some_and(|(size, _)| *size >= largest * 0.9)
        {
            return best;
        }
        // Moving away from the old lettering has to pay off in larger letters.
        let score = |spot: &Spot, size: f32| {
            let (dx, dy) = (
                spot.center.0 - first.center.0,
                spot.center.1 - first.center.1,
            );
            size * (1.0 - dx.hypot(dy))
        };
        let moved = others.iter().filter_map(|spot| {
            let (size, lines) = spot.fit(text, largest, width, height)?;
            Some((score(spot, size), (size, lines)))
        });
        best.map(|fitted| (fitted.0, fitted))
            .into_iter()
            .chain(moved)
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, fitted)| fitted)
    }
}

impl Spot {
    fn fit(
        &self,
        text: &Measured,
        largest: f32,
        width: f32,
        height: f32,
    ) -> Option<(f32, Vec<Line>)> {
        let mut best = None;
        let (mut low, mut high) = (0.0, largest);
        for step in 0..9 {
            let size = if step == 0 {
                largest
            } else {
                (low + high) * 0.5
            };
            match self.lines(text, size, width, height) {
                Some(lines) => {
                    best = Some((size, lines));
                    if step == 0 {
                        break;
                    }
                    low = size;
                }
                None => high = size,
            }
        }
        best
    }

    fn lines(&self, text: &Measured, size: f32, width: f32, height: f32) -> Option<Vec<Line>> {
        let line_height = text.line_height * size;
        let center_x = self.center.0 * width;
        let most = ((height / line_height) as usize).min(text.pieces.len());
        (1..=most).find_map(|count| {
            let first_top = self.center.1 * height - count as f32 * line_height * 0.5;
            let mut lines = Vec::with_capacity(count);
            let mut next = 0;
            for n in 0..count {
                let top = first_top + n as f32 * line_height;
                let room =
                    self.room(top / height, (top + line_height) / height) * width - size * 0.5;
                let start = next;
                let mut used = 0.0;
                while let Some(&(piece, space)) = text.pieces.get(next) {
                    let gap = if space && next > start {
                        text.space
                    } else {
                        0.0
                    };
                    if used + (gap + piece) * size > room {
                        break;
                    }
                    used += (gap + piece) * size;
                    next += 1;
                }
                if next > start {
                    lines.push(Line {
                        pieces: start..next,
                        center_x,
                        top,
                    });
                }
            }
            (next == text.pieces.len()).then_some(lines)
        })
    }

    /// Width available around the centre for a line between two heights.
    fn room(&self, top: f32, bottom: f32) -> f32 {
        if top < 0.0 || bottom > 1.0 {
            return 0.0;
        }
        let count = self.rows.len();
        let first = (top * count as f32) as usize;
        let last = ((bottom * count as f32).ceil() as usize).clamp(first + 1, count);
        self.rows[first.min(count - 1)..last]
            .iter()
            .map(|&(left, right)| (self.center.0 - left).min(right - self.center.0) * 2.0)
            .fold(f32::INFINITY, f32::min)
            .max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A yellow oval with a black outline on blue, with two black "letters" in it.
    fn page() -> RgbaImage {
        RgbaImage::from_fn(200, 120, |x, y| {
            let (dx, dy) = ((x as f32 - 100.0) / 80.0, (y as f32 - 60.0) / 45.0);
            let r = (dx * dx + dy * dy).sqrt();
            let letter =
                (52..68).contains(&y) && ((80..88).contains(&x) || (110..118).contains(&x));
            if letter || (0.95..1.0).contains(&r) {
                Rgba([0, 0, 0, 255])
            } else if r < 0.95 {
                Rgba([250, 240, 60, 255])
            } else {
                Rgba([40, 80, 200, 255])
            }
        })
    }

    fn balloon() -> Balloon {
        blank_balloon(&page(), &NormRect::new(0.1, 0.125, 0.9, 0.875)).unwrap()
    }

    #[test]
    fn letters_go_and_the_outline_stays() {
        let balloon = balloon();
        let mut page = page();
        let (left, top) = (
            (balloon.area.x0 * 200.0).round() as i64,
            (balloon.area.y0 * 120.0).round() as i64,
        );
        image::imageops::overlay(&mut page, &balloon.patch, left, top);
        assert_eq!(page.get_pixel(84, 60).0, [250, 240, 60, 255]);
        assert_eq!(page.get_pixel(114, 60).0, [250, 240, 60, 255]);
        assert_eq!(page.get_pixel(22, 60).0, [0, 0, 0, 255]);
        assert!(!balloon.dark);
    }

    #[test]
    fn art_without_a_balloon_is_refused() {
        let noise = RgbaImage::from_fn(100, 100, |x, y| {
            Rgba([(x * 37 + y * 91) as u8, (x * 53) as u8, (y * 71) as u8, 255])
        });
        assert!(blank_balloon(&noise, &NormRect::new(0.2, 0.2, 0.8, 0.8)).is_none());
    }

    #[test]
    fn text_follows_the_shape() {
        let shape = balloon().shape;
        let text = Measured {
            pieces: vec![(2.0, true); 12],
            space: 0.3,
            line_height: 1.2,
        };
        let (size, lines) = shape.fit(&text, 200.0, 120.0).unwrap();
        assert!(size > 4.0, "{size}");
        assert_eq!(lines.last().unwrap().pieces.end, 12);
        for line in &lines {
            let room =
                shape.spots[0].room(line.top / 120.0, (line.top + 1.2 * size) / 120.0) * 200.0;
            assert!(line.pieces.len() as f32 * 2.0 * size <= room);
        }
    }

    #[test]
    fn specks_do_not_move_the_text() {
        let mut page = page();
        for (x, y) in [(40, 80), (41, 80), (40, 81), (41, 81)] {
            page.put_pixel(x, y, Rgba([0, 0, 0, 255]));
        }
        let text = NormRect::new(0.1, 0.125, 0.9, 0.875);
        let moved = blank_balloon(&page, &text).unwrap().shape.spots[0].center;
        let still = balloon().shape.spots[0].center;
        assert!((moved.0 - still.0).abs() < 0.02 && (moved.1 - still.1).abs() < 0.02);
    }

    #[test]
    fn chinese_breaks_anywhere() {
        let words = |text| pieces(text).into_iter().map(|p| p.0).collect::<Vec<_>>();
        assert_eq!(words("No way!"), ["No", "way!"]);
        assert_eq!(words("你好。"), ["你", "好。"]);
    }

    /// Saves real pages with their lettering removed, to look at.
    #[cfg(feature = "onnx")]
    #[test]
    #[ignore = "needs the models, PANELTRAIL_TEST_COMIC and PANELTRAIL_TEST_OUT"]
    fn blank_balloons_on_comic() {
        let comic = std::env::var("PANELTRAIL_TEST_COMIC").unwrap();
        let out = std::path::PathBuf::from(std::env::var("PANELTRAIL_TEST_OUT").unwrap());
        let archive = crate::archive::ComicArchive::open(std::path::Path::new(&comic)).unwrap();
        for index in 0..4 {
            let mut page = archive.load_page(index).unwrap();
            let bubbles = crate::translate::read_offline(&page, false, Some("pl")).unwrap();
            let started = std::time::Instant::now();
            let balloons: Vec<_> = bubbles
                .iter()
                .map(|b| (blank_balloon(&page, &b.rect), &b.original))
                .collect();
            println!(
                "page {} {:?} in {:?}",
                index + 1,
                page.dimensions(),
                started.elapsed()
            );
            for (balloon, text) in balloons {
                println!(
                    "  {} {text}",
                    if balloon.is_some() {
                        "found "
                    } else {
                        "NONE  "
                    }
                );
                if let Some(b) = balloon {
                    let x = (b.area.x0 * page.width() as f32).round() as i64;
                    let y = (b.area.y0 * page.height() as f32).round() as i64;
                    image::imageops::overlay(&mut page, &b.patch, x, y);
                }
            }
            page.save(out.join(format!("blank_{}.png", index + 1)))
                .unwrap();
        }
    }
}
