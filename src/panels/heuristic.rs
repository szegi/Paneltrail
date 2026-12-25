//! The built-in panel finder: no download, no model. Comics leave strips of bare paper between
//! their panels, so the page is cut along its widest strip, then each part along its own widest
//! strip, until no strip is left (recursive X-Y cut). Also fills in what the ML models miss.

use crate::geometry::NormRect;
use image::{GrayImage, RgbaImage, imageops};

/// Pages are shrunk to this long side first; strips stay visible and dust disappears.
const LONG_SIDE: u32 = 800;
/// How far from the paper's brightness something counts as drawn.
const CONTRAST: u8 = 42;
/// Share of drawn pixels a line may have and still be paper: dust, and balloons poking out.
const STAINS: f32 = 0.025;
/// Narrowest strip, as a share of the page's long side.
const STRIP: f32 = 0.004;
/// Share of a strip between two frames that something may cross: a balloon, or a figure that
/// steps out of its panel.
const CROSSED: f32 = 0.35;
/// Share of the line right beside such a strip that has to be drawn, on both sides: the frames.
const FRAMED: f32 = 0.7;
/// Widest strip of that kind, as a share of the page's long side.
const WIDEST_CROSSED: f32 = 0.05;
/// Panels cut apart along such a strip are at least this share of the page's side: lines in a
/// drawing part off slivers.
const CROSSED_SIDE: f32 = 0.13;
/// Smallest panel, as shares of the page's side and area.
const PANEL_SIDE: f32 = 0.05;
const PANEL_AREA: f32 = 0.015;
/// More parts than this are crumbs of a drawing without panels.
const MOST_PANELS: usize = 25;
/// Panels that fill less of the page than this were not really found.
const FILLED: f32 = 0.33;

/// Half-open ranges of columns and rows.
#[derive(Clone, Copy)]
struct Part {
    x: (u32, u32),
    y: (u32, u32),
}

#[derive(Clone, Copy)]
enum Line {
    Row,
    Column,
}

/// Where the page is drawn on, summed up so that any rectangle is counted in one step.
struct Ink {
    width: u32,
    height: u32,
    /// Drawn pixels above and to the left of each corner, `width + 1` to a row.
    sums: Vec<u32>,
}

impl Ink {
    fn of(page: &RgbaImage) -> Self {
        let (w, h) = page.dimensions();
        let shrink = f64::from(LONG_SIDE) / f64::from(w.max(h).max(1));
        if shrink < 1.0 {
            let side = |s: u32| ((f64::from(s) * shrink) as u32).max(1);
            Self::in_gray(&imageops::grayscale(&crate::scale::shrink(
                page,
                side(w),
                side(h),
            )))
        } else {
            Self::in_gray(&imageops::grayscale(page))
        }
    }

    fn in_gray(gray: &GrayImage) -> Self {
        let (width, height) = gray.dimensions();
        let on_edge = |x: u32, y: u32| x < 4 || y < 4 || x + 4 >= width || y + 4 >= height;
        let paper = most_common(
            gray.enumerate_pixels()
                .filter(|(x, y, _)| on_edge(*x, *y))
                .map(|(_, _, p)| p.0[0]),
        );

        let row = width as usize + 1;
        let mut sums = vec![0; row * (height as usize + 1)];
        for y in 0..height as usize {
            let mut in_row = 0;
            for x in 0..width as usize {
                let level = gray.get_pixel(x as u32, y as u32).0[0];
                in_row += u32::from(level.abs_diff(paper) > CONTRAST);
                sums[(y + 1) * row + x + 1] = sums[y * row + x + 1] + in_row;
            }
        }
        Self {
            width,
            height,
            sums,
        }
    }

    fn drawn(&self, part: &Part) -> u32 {
        let sum = |x: u32, y: u32| self.sums[y as usize * (self.width as usize + 1) + x as usize];
        sum(part.x.1, part.y.1) + sum(part.x.0, part.y.0)
            - sum(part.x.0, part.y.1)
            - sum(part.x.1, part.y.0)
    }

    /// Whether row or column `at` of `part` is bare paper.
    fn is_bare(&self, part: &Part, line: Line, at: u32) -> bool {
        self.share(part, line, at) <= STAINS
    }

    /// How much of row or column `at` of `part` is drawn.
    fn share(&self, part: &Part, line: Line, at: u32) -> f32 {
        let (one, length) = match line {
            Line::Row => (
                Part {
                    y: (at, at + 1),
                    ..*part
                },
                part.x.1 - part.x.0,
            ),
            Line::Column => (
                Part {
                    x: (at, at + 1),
                    ..*part
                },
                part.y.1 - part.y.0,
            ),
        };
        self.drawn(&one) as f32 / length.max(1) as f32
    }

    /// The widest strip across `part` that something crosses, but that has the frames of panels
    /// on both sides.
    fn crossed_strip(&self, part: &Part, line: Line, narrowest: u32) -> Option<(u32, u32)> {
        let (from, to) = match line {
            Line::Row => part.y,
            Line::Column => part.x,
        };
        let widest = (self.width.max(self.height) as f32 * WIDEST_CROSSED) as u32;
        let side = match line {
            Line::Row => self.height,
            Line::Column => self.width,
        };
        let smallest = (side as f32 * CROSSED_SIDE) as usize;
        let shares: Vec<f32> = (from..to).map(|at| self.share(part, line, at)).collect();
        // The frame may be a little askew or soft.
        let framed = |lines: &[f32]| lines.iter().any(|share| *share >= FRAMED);
        let mut found: Option<(u32, u32)> = None;
        let mut start = 0;
        while start < shares.len() {
            let open = shares[start..]
                .iter()
                .take_while(|s| **s <= CROSSED)
                .count();
            let end = start + open;
            let before = &shares[start.saturating_sub(4)..start];
            let after = &shares[end..(end + 4).min(shares.len())];
            let wide = open as u32;
            if (narrowest..=widest).contains(&wide)
                && start >= smallest
                && shares.len() - end >= smallest
                && framed(before)
                && framed(after)
                && found.is_none_or(|(a, b)| wide > b - a)
            {
                found = Some((from + start as u32, from + end as u32));
            }
            start = end + 1;
        }
        found
    }

    /// The stretches of bare lines across `part`.
    fn strips(&self, part: &Part, line: Line) -> Vec<(u32, u32)> {
        let (from, to) = match line {
            Line::Row => part.y,
            Line::Column => part.x,
        };
        let mut strips: Vec<(u32, u32)> = Vec::new();
        for at in (from..to).filter(|&at| self.is_bare(part, line, at)) {
            match strips.last_mut() {
                Some(strip) if strip.1 == at => strip.1 += 1,
                _ => strips.push((at, at + 1)),
            }
        }
        strips
    }
}

pub(crate) fn most_common(levels: impl Iterator<Item = u8>) -> u8 {
    // Sixteen neighbouring shades each, so that a slightly uneven scan still has one winner.
    let mut counts = [0u32; 16];
    let mut sums = [0u32; 16];
    for level in levels {
        counts[usize::from(level) / 16] += 1;
        sums[usize::from(level) / 16] += u32::from(level);
    }
    let best = (0..16).max_by_key(|&i| counts[i]).unwrap_or(15);
    sums[best].checked_div(counts[best]).unwrap_or(255) as u8
}

/// The panels of a page, in no particular order. None when it does not look like a page of panels.
pub fn detect(page: &RgbaImage) -> Vec<NormRect> {
    panels_in(&Ink::of(page))
}

fn panels_in(ink: &Ink) -> Vec<NormRect> {
    let panels = find(ink, true);
    if panels.is_empty() {
        // Columns of text can fall apart into crumbs.
        return find(ink, false);
    }
    panels
}

/// `crossed` also looks for strips that something crosses.
fn find(ink: &Ink, crossed: bool) -> Vec<NormRect> {
    let narrowest = ((ink.width.max(ink.height) as f32 * STRIP) as u32).max(2);
    let mut parts = vec![Part {
        x: (0, ink.width),
        y: (0, ink.height),
    }];
    let mut panels = Vec::new();
    while let Some(part) = parts.pop() {
        match cut(ink, part, narrowest, crossed) {
            Cut::Empty => {}
            Cut::Two(a, b) => parts.extend([a, b]),
            Cut::Whole(panel) => {
                let (w, h) = (ink.width as f32, ink.height as f32);
                let panel = NormRect::new(
                    panel.x.0 as f32 / w,
                    panel.y.0 as f32 / h,
                    panel.x.1 as f32 / w,
                    panel.y.1 as f32 / h,
                );
                if panel.width().min(panel.height()) >= PANEL_SIDE && panel.area() >= PANEL_AREA {
                    panels.push(panel);
                }
            }
        }
    }
    let filled: f32 = panels.iter().map(NormRect::area).sum();
    if panels.len() > MOST_PANELS || filled < FILLED {
        panels.clear();
    }
    panels
}

enum Cut {
    /// Only paper.
    Empty,
    Two(Part, Part),
    /// Nothing to cut; the part without the paper around it.
    Whole(Part),
}

fn cut(ink: &Ink, mut part: Part, narrowest: u32, crossed: bool) -> Cut {
    // Taking paper off one side can bare a line on another, so until nothing changes.
    loop {
        let (rows, columns) = (
            ink.strips(&part, Line::Row),
            ink.strips(&part, Line::Column),
        );
        let (y, x) = (without_ends(part.y, &rows), without_ends(part.x, &columns));
        if y.0 >= y.1 || x.0 >= x.1 {
            return Cut::Empty;
        }
        if (y, x) != (part.y, part.x) {
            part = Part { x, y };
            continue;
        }
        let widest = |strips: Vec<(u32, u32)>| {
            let width = |s: &(u32, u32)| s.1 - s.0;
            strips
                .into_iter()
                .filter(|s| width(s) >= narrowest)
                .max_by_key(width)
                .map(|s| (width(&s), s))
        };
        let (mut row, mut column) = (widest(rows), widest(columns));
        if crossed && row.is_none() && column.is_none() {
            let crossed = |line| {
                let strip = ink.crossed_strip(&part, line, narrowest)?;
                Some((strip.1 - strip.0, strip))
            };
            (row, column) = (crossed(Line::Row), crossed(Line::Column));
        }
        return match (row, column) {
            (Some((high, (from, to))), other) if other.is_none_or(|(wide, _)| high >= wide) => {
                let (top, bottom) = ((part.y.0, from), (to, part.y.1));
                Cut::Two(Part { y: top, ..part }, Part { y: bottom, ..part })
            }
            (_, Some((_, (from, to)))) => {
                let (left, right) = ((part.x.0, from), (to, part.x.1));
                Cut::Two(Part { x: left, ..part }, Part { x: right, ..part })
            }
            _ => Cut::Whole(part),
        };
    }
}

/// `range` without the strips that touch its ends.
fn without_ends(range: (u32, u32), strips: &[(u32, u32)]) -> (u32, u32) {
    let first = strips.first().filter(|s| s.0 == range.0);
    let last = strips.last().filter(|s| s.1 == range.1);
    (
        first.map_or(range.0, |s| s.1),
        last.map_or(range.1, |s| s.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hatched boxes on plain paper.
    fn page(paper: u8, panels: &[(u32, u32, u32, u32)]) -> RgbaImage {
        RgbaImage::from_fn(500, 700, |x, y| {
            let drawn = panels
                .iter()
                .any(|&(l, t, r, b)| (l..r).contains(&x) && (t..b).contains(&y));
            let v = if drawn {
                90 + (x + y) as u8 % 50
            } else {
                paper
            };
            image::Rgba([v, v, v, 255])
        })
    }

    const PANELS: [(u32, u32, u32, u32); 4] = [
        (20, 20, 160, 680),
        (175, 20, 480, 300),
        (175, 315, 320, 680),
        (335, 315, 480, 680),
    ];

    #[test]
    fn finds_panels_on_white_and_on_black_paper() {
        for paper in [250, 5] {
            let found = detect(&page(paper, &PANELS));
            assert_eq!(found.len(), PANELS.len());
            for (l, t, r, b) in PANELS {
                let [l, t, r, b] = [l, t, r, b].map(|v| v as f32);
                let panel = NormRect::new(l / 500.0, t / 700.0, r / 500.0, b / 700.0);
                assert!(found.iter().any(|f| f.iou(&panel) > 0.97));
            }
        }
    }

    #[test]
    fn a_balloon_across_the_gap_does_not_join_panels() {
        let mut panels = PANELS.to_vec();
        panels.push((100, 100, 240, 110));
        assert_eq!(detect(&page(250, &panels)).len(), PANELS.len());
    }

    #[test]
    fn frames_part_panels_even_if_a_large_balloon_crosses_the_gap() {
        let mut panels = vec![(20, 20, 480, 340), (20, 355, 480, 680)];
        panels.push((100, 300, 220, 400));
        assert_eq!(detect(&page(250, &panels)).len(), 2);
        // A pale band in a drawing has no frames beside it.
        let drawing = RgbaImage::from_fn(500, 700, |x, y| {
            let edge = x < 6 || y < 6 || x > 493 || y > 693;
            let pale = (330..350).contains(&y) && x > 150;
            let dots = (x / 5 + y / 5) % 2 == 0;
            let v = if edge || pale || dots { 250 } else { 60 };
            image::Rgba([v, v, v, 255])
        });
        assert!(detect(&drawing).len() <= 1);
    }

    #[test]
    fn nothing_is_found_on_empty_paper_or_in_a_small_drawing() {
        assert!(detect(&page(250, &[])).is_empty());
        assert!(detect(&page(250, &[(100, 100, 250, 250)])).is_empty());
    }

    /// The panels found on a page that was made small slowly, by `imageops`, and those found now:
    /// `PANELTRAIL_TEST_LIBRARY=path/to/comics cargo test --release same_panels -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a folder of comics"]
    fn same_panels_as_with_the_slow_way() {
        let Some(folder) = std::env::var_os("PANELTRAIL_TEST_LIBRARY") else {
            return;
        };
        let comics = crate::library::comics_in(folder.into());
        let (mut pages, mut other, mut slow, mut fast) = (0, 0, 0.0, 0.0);
        for path in comics.iter().step_by((comics.len() / 60).max(1)) {
            let Ok(comic) = crate::archive::ComicArchive::open(path) else {
                continue;
            };
            let count = comic.page_count();
            for index in [count / 5, count / 3, count / 2, count * 3 / 4] {
                let Ok(page) = comic.load_page(index) else {
                    continue;
                };
                let (w, h) = page.dimensions();
                let shrink = f64::from(LONG_SIDE) / f64::from(w.max(h));
                if shrink >= 1.0 {
                    continue;
                }
                let side = |s: u32| ((f64::from(s) * shrink) as u32).max(1);
                let start = std::time::Instant::now();
                let small = imageops::thumbnail(&page, side(w), side(h));
                let before = panels_in(&Ink::in_gray(&imageops::grayscale(&small)));
                slow += start.elapsed().as_secs_f64();
                let start = std::time::Instant::now();
                let after = detect(&page);
                fast += start.elapsed().as_secs_f64();
                pages += 1;
                let near = |a: &NormRect, b: &NormRect| {
                    let off = [a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1];
                    off.iter().all(|off| off.abs() < 0.01)
                };
                let same = before.len() == after.len()
                    && before.iter().all(|a| after.iter().any(|b| near(a, b)));
                if !same {
                    other += 1;
                    println!(
                        "{} {index}: {} and {}",
                        path.display(),
                        before.len(),
                        after.len()
                    );
                }
            }
        }
        let each = |seconds: f64| seconds * 1000.0 / f64::from(pages.max(1));
        println!(
            "{other} of {pages} pages differ; {:.1} ms and now {:.1} ms a page",
            each(slow),
            each(fast)
        );
        assert_eq!(other, 0);
    }

    /// Pages on which strips that something crosses make a difference, with the panels drawn on.
    /// `PANELTRAIL_TEST_COMIC=comic.cbz cargo test panels_of_real_pages -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn panels_of_real_pages() {
        let Ok(comic) = std::env::var("PANELTRAIL_TEST_COMIC") else {
            return;
        };
        let comic = std::path::PathBuf::from(comic);
        let out = std::env::temp_dir().join("paneltrail_panels");
        std::fs::create_dir_all(&out).unwrap();
        let archive = crate::archive::ComicArchive::open(&comic).unwrap();
        for number in 0..archive.page_count() {
            let page = archive.load_page(number).unwrap();
            let (before, after) = (find(&Ink::of(&page), false), detect(&page));
            println!("page {}: {} -> {}", number + 1, before.len(), after.len());
            if before.len() == after.len() {
                continue;
            }
            let (w, h) = (600, 600 * page.height() / page.width());
            let mut small = imageops::thumbnail(&page, w, h);
            for panel in &after {
                let at = |x: f32, y: f32| ((x * w as f32) as u32, (y * h as f32) as u32);
                let ((x0, y0), (x1, y1)) = (at(panel.x0, panel.y0), at(panel.x1, panel.y1));
                for (x, y, pixel) in small.enumerate_pixels_mut() {
                    let inside = |m: u32| x >= x0 + m && x + m < x1 && y >= y0 + m && y + m < y1;
                    if inside(0) && !inside(5) {
                        *pixel = image::Rgba([255, 0, 0, 255]);
                    }
                }
            }
            let name = comic.file_stem().unwrap().to_string_lossy();
            let path = out.join(format!("{name}-{}.png", number + 1));
            small.save(path).unwrap();
        }
    }
}
