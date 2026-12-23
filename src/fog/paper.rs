//! Where the paper is: the gutters around the panels, and which panel each drawn island belongs to.

use super::{MOST_PANELS, panel_at};
use crate::geometry::NormRect;
use eframe::egui;

/// Paper is looked for in cells this many to a row.
const PAPER_ACROSS: usize = 384;
const MOST_PAPER_DOWN: usize = 960;
/// How far from the paper's brightness something counts as drawn.
const PAPER_CONTRAST: u8 = 40;
/// Share of the page's edge that has to be paper for gutters to be trusted.
const PAPER_EDGE: f32 = 0.35;
/// More paper than this is a drawing on white, not gutters.
const MOST_PAPER: f32 = 0.5;

/// The bare paper around and between the panels of a page, reached from its edge without
/// crossing a line, and the drawn islands it leaves. The islands have the panels' real shape,
/// slanted or round, which their boxes do not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaperMap {
    size: [usize; 2],
    /// 0 for paper, otherwise the number of the island, from 1.
    cells: Vec<u32>,
    islands: usize,
}

fn brightness([r, g, b]: [u8; 3]) -> u8 {
    // At most 256 * 255, which still fits.
    ((77 * u16::from(r) + 150 * u16::from(g) + 29 * u16::from(b)) >> 8) as u8
}

impl PaperMap {
    /// Where the paper is, or `None` when the page has no gutters to trust: art to the edges,
    /// or a drawing on a white page.
    pub fn find(page: &image::RgbaImage) -> Option<Self> {
        let (width, height) = (page.width() as usize, page.height() as usize);
        if width < 8 || height < 8 {
            return None;
        }
        let across = PAPER_ACROSS.min(width);
        let down = (across * height / width)
            .clamp(8, MOST_PAPER_DOWN)
            .min(height);
        let level = |x: usize, y: usize| {
            let [r, g, b, _] = page.get_pixel(x as u32, y as u32).0;
            brightness([r, g, b])
        };
        // The paper is what most of the edge is.
        let edge = |x: usize, y: usize| {
            x < width / 100 + 2
                || y < height / 100 + 2
                || x + width / 100 + 2 >= width
                || y + height / 100 + 2 >= height
        };
        let step = (width.max(height) / 600).max(1);
        let on_edge: Vec<u8> = (0..height)
            .step_by(step)
            .flat_map(|y| (0..width).step_by(step).map(move |x| (x, y)))
            .filter(|&(x, y)| edge(x, y))
            .map(|(x, y)| level(x, y))
            .collect();
        let paper = crate::panels::heuristic::most_common(on_edge.iter().copied());
        let like_paper = |l: u8| l.abs_diff(paper) < PAPER_CONTRAST;
        let share = on_edge.iter().filter(|l| like_paper(**l)).count() as f32;
        if share < PAPER_EDGE * on_edge.len().max(1) as f32 {
            return None;
        }
        // A cell is paper only when nothing in it is drawn, so that thin lines still hold.
        let mut drawn = vec![false; across * down];
        // The lines of a row of cells together first, which goes many pixels at a time.
        let mut inked = vec![false; width];
        let mut lines = page.as_raw().chunks_exact(width * 4).enumerate().peekable();
        while let Some((y, line)) = lines.next() {
            for (inked, px) in inked.iter_mut().zip(line.as_chunks::<4>().0) {
                *inked |= !like_paper(brightness([px[0], px[1], px[2]]));
            }
            let row = y * down / height;
            if lines.peek().is_none_or(|(y, _)| y * down / height != row) {
                for (x, inked) in inked.iter_mut().enumerate() {
                    drawn[row * across + x * across / width] |= std::mem::take(inked);
                }
            }
        }
        const UNSEEN: u32 = u32::MAX;
        let mut cells = vec![UNSEEN; across * down];
        let neighbours = |i: usize| {
            let (x, y) = (i % across, i / across);
            [
                (x > 0).then(|| i - 1),
                (x + 1 < across).then(|| i + 1),
                (y > 0).then(|| i - across),
                (y + 1 < down).then(|| i + across),
            ]
            .into_iter()
            .flatten()
        };
        // Paper first, from the edge.
        let mut queue: Vec<usize> = (0..across)
            .flat_map(|x| [x, (down - 1) * across + x])
            .chain((0..down).flat_map(|y| [y * across, y * across + across - 1]))
            .filter(|&i| !drawn[i])
            .collect();
        let mut found = 0;
        while let Some(i) = queue.pop() {
            if cells[i] != UNSEEN || drawn[i] {
                continue;
            }
            cells[i] = 0;
            found += 1;
            queue.extend(neighbours(i).filter(|&n| cells[n] == UNSEEN && !drawn[n]));
        }
        if found == 0 || found as f32 > MOST_PAPER * cells.len() as f32 {
            return None;
        }
        // Then each island the paper goes around.
        let mut islands = 0;
        for start in 0..cells.len() {
            if cells[start] != UNSEEN {
                continue;
            }
            islands += 1;
            queue.push(start);
            while let Some(i) = queue.pop() {
                if cells[i] != UNSEEN {
                    continue;
                }
                cells[i] = islands as u32;
                queue.extend(neighbours(i).filter(|&n| cells[n] == UNSEEN));
            }
        }
        Some(Self {
            size: [across, down],
            cells,
            islands,
        })
    }

    /// Which panel each island is, for the panels found on the page. With `bleed`, what sticks
    /// out of a panel's frame goes with it: islands mostly outside the box, and `balloons`
    /// over the paper.
    pub fn regions(&self, panels: &[NormRect], bleed: Option<&[NormRect]>) -> Regions {
        let [across, down] = self.size;
        let panels = &panels[..panels.len().min(MOST_PANELS)];
        let mut size = vec![0usize; self.islands + 1];
        // Whether an island touches the edge of the page.
        let mut edge = vec![false; self.islands + 1];
        for (i, &cell) in self.cells.iter().enumerate() {
            size[cell as usize] += 1;
            let (x, y) = (i % across, i / across);
            if x == 0 || y == 0 || x + 1 == across || y + 1 == down {
                edge[cell as usize] = true;
            }
        }
        // How much of each island lies in each panel's box, and how big the boxes are.
        let mut inside = vec![vec![0usize; panels.len()]; self.islands + 1];
        let mut boxes = vec![0usize; panels.len()];
        for (k, panel) in panels.iter().enumerate() {
            let range = |from: f32, to: f32, all: usize| {
                let at = |v: f32| (v * all as f32 - 0.5).ceil().clamp(0.0, all as f32) as usize;
                at(from)..at(to)
            };
            for y in range(panel.y0, panel.y1, down) {
                for x in range(panel.x0, panel.x1, across) {
                    inside[self.cells[y * across + x] as usize][k] += 1;
                    boxes[k] += 1;
                }
            }
        }
        let enough = if bleed.is_some() {
            BLEED_INSIDE
        } else {
            ISLAND_INSIDE
        };
        let mut owner = vec![UNKNOWN; self.islands + 1];
        owner[0] = PAPER;
        for island in 1..=self.islands {
            let Some(best) = (0..panels.len()).max_by_key(|&k| inside[island][k]) else {
                continue;
            };
            let within = inside[island][best] as f32 >= enough * size[island] as f32;
            // An island that holds most of another panel too is several panels drawn together.
            let alone = (0..panels.len())
                .filter(|&k| k != best)
                .all(|k| (inside[island][k] as f32) < 0.5 * boxes[k] as f32);
            if within && alone {
                owner[island] = best as u8 + 1;
            } else if inside[island].iter().all(|&n| n == 0)
                && (edge[island] || (size[island] as f32) < SPECK * self.cells.len() as f32)
            {
                // Dust, and the shadow along the edge of a scan: in no panel at all.
                owner[island] = PAPER;
            }
        }
        let mut cells: Vec<u8> = self
            .cells
            .iter()
            .map(|&cell| owner[cell as usize])
            .collect();
        // Small islands, such as the letters of a caption without a frame, are covered as one
        // block with the paper around them, not letter by letter.
        let small = SMALL * self.cells.len() as f32;
        for i in 0..self.cells.len() {
            let island = self.cells[i] as usize;
            let panel = owner[island];
            if island == 0 || panel == PAPER || panel == UNKNOWN || size[island] as f32 >= small {
                continue;
            }
            let (x, y) = (i % across, i / across);
            for near_y in y.saturating_sub(GROW)..(y + GROW + 1).min(down) {
                for near_x in x.saturating_sub(GROW)..(x + GROW + 1).min(across) {
                    let near = near_y * across + near_x;
                    if self.cells[near] == 0 {
                        cells[near] = panel;
                    }
                }
            }
        }
        for balloon in bleed.unwrap_or_default() {
            let Some(panel) = balloon_panel(panels, balloon) else {
                continue;
            };
            let cell = |v: f32, all: usize| ((v.max(0.0) * all as f32) as usize).min(all);
            for y in cell(balloon.y0, down)..cell(balloon.y1, down) {
                for x in cell(balloon.x0, across)..cell(balloon.x1, across) {
                    let cell = &mut cells[y * across + x];
                    // Not over another panel's art.
                    if *cell == PAPER || *cell == UNKNOWN {
                        *cell = panel as u8 + 1;
                    }
                }
            }
        }
        Regions {
            size: self.size,
            cells,
        }
    }
}

/// The panel a speech balloon belongs to: the one it overlaps most, or else the nearest.
fn balloon_panel(panels: &[NormRect], balloon: &NormRect) -> Option<usize> {
    let overlap = |panel: &NormRect| {
        let width = (panel.x1.min(balloon.x1) - panel.x0.max(balloon.x0)).max(0.0);
        let height = (panel.y1.min(balloon.y1) - panel.y0.max(balloon.y0)).max(0.0);
        width * height
    };
    let best =
        (0..panels.len()).max_by(|a, b| overlap(&panels[*a]).total_cmp(&overlap(&panels[*b])));
    match best {
        Some(best) if overlap(&panels[best]) > 0.0 => Some(best),
        _ => {
            let (x, y) = balloon.center();
            panel_at(panels, x, y)
        }
    }
}

/// In [`Regions`], bare paper.
const PAPER: u8 = 0;
/// In [`Regions`], drawn, but not one panel alone.
const UNKNOWN: u8 = 255;
/// Share of an island that has to lie in a panel's box to be that panel.
const ISLAND_INSIDE: f32 = 0.85;
/// Islands in no panel and smaller than this share of the page are dust.
const SPECK: f32 = 0.002;
/// Islands smaller than this share of the page are letters or the like ...
const SMALL: f32 = 0.0015;
/// ... and take this many cells of the paper around them along.
const GROW: usize = 3;
/// The same with the bleed guard, for figures that stick far out of the frame.
const BLEED_INSIDE: f32 = 0.4;

/// The page cut along the paper: which panel each place belongs to by its real shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regions {
    size: [usize; 2],
    /// [`PAPER`], a panel's number from 1, or [`UNKNOWN`].
    cells: Vec<u8>,
}

/// What a place of a page is, by [`Regions`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Paper,
    Panel(usize),
    /// Up to the boxes of the panels.
    Unknown,
}

impl Regions {
    /// What a point of the page, from 0 to 1 each way, is.
    pub fn at(&self, x: f32, y: f32) -> Region {
        let [across, down] = self.size;
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
            return Region::Unknown;
        }
        let cell = |at: f32, all: usize| ((at * all as f32) as usize).min(all - 1);
        match self.cells[cell(y, down) * across + cell(x, across)] {
            PAPER => Region::Paper,
            UNKNOWN => Region::Unknown,
            panel => Region::Panel(usize::from(panel) - 1),
        }
    }

    /// For the graphics card: red is the paper, to be read smoothly, and green the panel, to
    /// be read cell by cell.
    pub fn picture(&self) -> egui::ColorImage {
        let pixels: Vec<u8> = self
            .cells
            .iter()
            .flat_map(|&cell| [if cell == PAPER { 255 } else { 0 }, cell, 0, 255])
            .collect();
        egui::ColorImage::from_rgba_unmultiplied(self.size, &pixels)
    }
}
