//! Spoiler cover: the page stays whole on screen, but the panels that were not read yet are
//! blurred or darkened until the reader steps forward.

use crate::geometry::NormRect;
use crate::gpu::Effect;
use eframe::{egui, glow};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// How long a panel takes to clear up, in seconds.
pub const FADE_SECONDS: f32 = 0.35;
/// The shader has room for this many panels on a page; must match `FRAGMENT`.
pub const MOST_PANELS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cover {
    #[default]
    Blur,
    Dark,
}

impl Cover {
    pub const ALL: [Self; 2] = [Self::Blur, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blur => "Blur",
            Self::Dark => "Darken",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Blur => "Colors and rough shapes stay, details and lettering do not.",
            Self::Dark => "Panels lie in shadow; at full strength nothing shows.",
        }
    }
}

/// How long a panel takes to dissolve instead of fading, in seconds.
pub const DISSOLVE_SECONDS: f32 = 0.18;
/// How far the flashlight shines around the pointer, as a radius on screen.
pub const FLASHLIGHT: f32 = 90.0;
/// One beat of the glow around the next panel, in seconds.
pub const PULSE_SECONDS: f64 = 1.6;
/// How wide the glow around the next panel is, on screen.
const GLOW: f32 = 7.0;

/// A printed look for the cover, over the blur or the shadow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Style {
    #[default]
    Plain,
    Halftone,
    Screentone,
    Frosted,
    Ink,
}

impl Style {
    pub const ALL: [Self; 5] = [
        Self::Plain,
        Self::Halftone,
        Self::Screentone,
        Self::Frosted,
        Self::Ink,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Plain => "Plain",
            Self::Halftone => "Ben-Day dots",
            Self::Screentone => "Screentone",
            Self::Frosted => "Frosted glass",
            Self::Ink => "Heavy ink",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Plain => "Only the blur or the shadow.",
            Self::Halftone => {
                "Coloured printing dots on old newsprint, as in the comics of the sixties."
            }
            Self::Screentone => {
                "Black dots of manga screentone; the darker the art, the bigger the dots."
            }
            Self::Frosted => "Matte glass over the panel, with the grain of paper.",
            Self::Ink => "Covered with heavy black ink and hatching.",
        }
    }

    /// How `FRAGMENT` knows it.
    fn number(self) -> i32 {
        match self {
            Self::Plain => 0,
            Self::Halftone => 1,
            Self::Screentone => 2,
            Self::Frosted => 3,
            Self::Ink => 4,
        }
    }
}

/// The panel a point of the page belongs to, chosen as in `FRAGMENT`.
pub fn panel_at(panels: &[NormRect], x: f32, y: f32) -> Option<usize> {
    let away = |r: &NormRect| (r.x0 - x).max(x - r.x1).max(0.0) + (r.y0 - y).max(y - r.y1).max(0.0);
    let order = |a: &NormRect, b: &NormRect| {
        away(a)
            .total_cmp(&away(b))
            .then(a.area().total_cmp(&b.area()))
    };
    (0..panels.len()).min_by(|a, b| order(&panels[*a], &panels[*b]))
}

/// What a step forward did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Uncovered one more panel.
    Uncovered,
    /// The panels of a page are still being found; skipping it would be wrong.
    Wait,
    /// Nothing is covered any more: time to turn the page.
    Turn,
}

/// How far the open comic has been read.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    /// Pages before this one have been passed and stay clear.
    reached: usize,
    /// Panels read on pages from there on.
    read: HashMap<usize, usize>,
}

impl Progress {
    pub fn new(reached: usize) -> Self {
        Self {
            reached,
            read: HashMap::new(),
        }
    }

    pub fn reached(&self) -> usize {
        self.reached
    }

    /// Notes that a page was opened. `step` is how many pages are turned at once: the pages
    /// skipped by a longer jump were not read.
    pub fn visit(&mut self, page: usize, step: usize) {
        if page <= self.reached + step {
            self.reached = self.reached.max(page);
        }
    }

    /// Whether the reader has been on a page.
    pub fn opened(&self, page: usize) -> bool {
        page <= self.reached || self.read.contains_key(&page)
    }

    /// Notes that the first `panels` panels of a page have been read.
    pub fn note(&mut self, page: usize, panels: usize) {
        let read = self.read.entry(page).or_default();
        *read = panels.max(*read);
    }

    /// How many of a page's `panels` are clear.
    pub fn clear(&self, page: usize, panels: usize) -> usize {
        if page < self.reached {
            return panels;
        }
        self.read.get(&page).copied().unwrap_or(0).min(panels)
    }

    /// Uncovers the next panel on the visible pages, given in reading order with their number
    /// of panels (`None` while that is not known).
    pub fn step(&mut self, pages: &[(usize, Option<usize>)]) -> Step {
        for &(page, panels) in pages {
            if page < self.reached {
                continue;
            }
            let Some(panels) = panels else {
                return Step::Wait;
            };
            let clear = self.clear(page, panels);
            if clear < panels {
                self.note(page, clear + 1);
                return Step::Uncovered;
            }
        }
        Step::Turn
    }

    /// The panel a step forward would uncover, as a page and a panel, if it is known.
    pub fn next(&self, pages: &[(usize, Option<usize>)]) -> Option<(usize, usize)> {
        for &(page, panels) in pages {
            if page < self.reached {
                continue;
            }
            let panels = panels?;
            let clear = self.clear(page, panels);
            if clear < panels {
                return Some((page, clear));
            }
        }
        None
    }
}

/// How wide a finger or pen wipes, as a radius on screen.
pub const FINGER: f32 = 26.0;
const CELLS_ACROSS: usize = 256;
const MOST_CELLS_DOWN: usize = 640;
/// Share of a panel that has to be wiped before the rest of it clears up by itself.
const ENOUGH: f32 = 0.5;

/// Where the cover of a page was wiped off.
pub struct Scratches {
    size: [usize; 2],
    /// From 0, covered, to 255.
    cells: Vec<u8>,
    /// Panels that were wiped enough.
    open: HashSet<usize>,
    changed: bool,
    texture: Option<egui::TextureHandle>,
}

impl Scratches {
    /// `shape` is the width of the page by its height.
    pub fn new(shape: f32) -> Self {
        let down = (CELLS_ACROSS as f32 / shape.max(0.01)).round() as usize;
        let size = [CELLS_ACROSS, down.clamp(16, MOST_CELLS_DOWN)];
        Self {
            size,
            cells: vec![0; size[0] * size[1]],
            open: HashSet::new(),
            changed: false,
            texture: None,
        }
    }

    pub fn is_open(&self, panel: usize) -> bool {
        self.open.contains(&panel)
    }

    pub fn texture(&self) -> Option<egui::TextureId> {
        self.texture.as_ref().map(|texture| texture.id())
    }

    /// Opens a whole panel at once, as a click with the flashlight does.
    pub fn open(&mut self, panel: usize) {
        self.open.insert(panel);
    }

    /// Wipes along a line between two points of the page, `radius` page widths to each side.
    pub fn rub(&mut self, from: (f32, f32), to: (f32, f32), radius: f32) {
        let [across, down] = self.size;
        // Counted in cells, which are square.
        let cell = |(x, y): (f32, f32)| egui::pos2(x * across as f32, y * down as f32);
        let (from, to) = (cell(from), cell(to));
        let radius = (radius * across as f32).max(1.0);
        let area = egui::Rect::from_two_pos(from, to).expand(radius);
        let columns =
            area.left().max(0.0) as usize..(area.right().max(0.0) as usize + 1).min(across);
        let rows = area.top().max(0.0) as usize..(area.bottom().max(0.0) as usize + 1).min(down);
        let way = to - from;
        for y in rows {
            for x in columns.clone() {
                let here = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                let along = (here - from).dot(way) / way.length_sq().max(1e-6);
                let away = here.distance(from + way * along.clamp(0.0, 1.0));
                // Soft at the edge.
                let wiped = ((radius - away) / (radius * 0.4)).clamp(0.0, 1.0);
                let cell = &mut self.cells[y * across + x];
                *cell = (*cell).max((wiped * 255.0) as u8);
            }
        }
        self.changed = true;
    }

    /// How much of a panel was wiped, from 0 to 1.
    fn wiped(&self, panels: &[NormRect], panel: usize) -> f32 {
        const STEP: usize = 3;
        let [across, down] = self.size;
        let rect = &panels[panel];
        let cells = |from: f32, to: f32, all: usize| {
            let end = (to * all as f32).ceil().clamp(0.0, all as f32) as usize;
            ((from * all as f32).max(0.0) as usize..end).step_by(STEP)
        };
        let (mut clear, mut all) = (0, 0);
        for y in cells(rect.y0, rect.y1, down) {
            for x in cells(rect.x0, rect.x1, across) {
                let at = |i: usize, all: usize| (i as f32 + 0.5) / all as f32;
                // Not what lies on top of it.
                if panel_at(panels, at(x, across), at(y, down)) == Some(panel) {
                    all += 1;
                    clear += usize::from(self.cells[y * across + x] >= 128);
                }
            }
        }
        clear as f32 / all.max(1) as f32
    }

    /// Opens the panels that were wiped enough.
    pub fn open_wiped(&mut self, panels: &[NormRect]) {
        for panel in 0..panels.len().min(MOST_PANELS) {
            if !self.open.contains(&panel) && self.wiped(panels, panel) >= ENOUGH {
                self.open.insert(panel);
            }
        }
    }

    /// Hands the wiped places to the graphics card, if there are new ones.
    pub fn upload(&mut self, ctx: &egui::Context, page: usize) {
        if !std::mem::take(&mut self.changed) {
            return;
        }
        let picture = egui::ColorImage::from_gray(self.size, &self.cells);
        match &mut self.texture {
            Some(texture) => texture.set(picture, egui::TextureOptions::LINEAR),
            None => {
                let name = format!("scratches_{page}");
                self.texture = Some(ctx.load_texture(name, picture, egui::TextureOptions::LINEAR));
            }
        }
    }
}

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
            ((77 * u32::from(r) + 150 * u32::from(g) + 29 * u32::from(b)) >> 8) as u8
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
        let column: Vec<usize> = (0..width).map(|x| x * across / width).collect();
        let mut drawn = vec![false; across * down];
        for y in 0..height {
            let row = (y * down / height) * across;
            for x in 0..width {
                if !like_paper(level(x, y)) {
                    drawn[row + column[x]] = true;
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

const FRAGMENT: &str = "
uniform sampler2D u_picture;
uniform vec2 u_origin;
uniform vec4 u_page;
uniform vec4 u_panels[64];
uniform float u_cover[64];
uniform int u_count;
uniform float u_radius;
uniform float u_dark;
uniform sampler2D u_scratches;
uniform int u_scratched;
uniform sampler2D u_paper;
uniform int u_papered;
uniform int u_style;
uniform float u_cell;
uniform int u_dissolve;
uniform int u_next;
uniform float u_pulse;
uniform float u_glow;
uniform vec3 u_light;
out vec4 o_color;

const vec3 AMBER = vec3(1.0, 0.667, 0.157);

// Art between or beside the panels belongs to the panel next to it, and where panels overlap,
// to the smallest.
float cover_at(vec2 pixel) {
    vec2 p = vec2(pixel.x - u_page.x, u_page.y + u_page.w - pixel.y);
    float nearest = 1e9;
    float smallest = 1e9;
    float cover = 0.0;
    for (int i = 0; i < u_count; i++) {
        vec4 panel = u_panels[i] * vec4(u_page.zw, u_page.zw);
        vec2 outside = max(max(panel.xy - p, p - panel.zw), vec2(0.0));
        float away = outside.x + outside.y;
        float size = (panel.z - panel.x) * (panel.w - panel.y);
        if (away < nearest - 0.01 || (away < nearest + 0.01 && size < smallest)) {
            nearest = away;
            smallest = size;
            cover = u_cover[i];
        }
    }
    return cover;
}

// A texture laid over the page, at a point on screen.
float over_page(sampler2D map, vec2 pixel) {
    vec2 at = (pixel - u_page.xy) / u_page.zw;
    return textureLod(map, vec2(at.x, 1.0 - at.y), 0.0).r;
}

// The cell of the regions under a point on screen.
ivec2 region_cell(vec2 pixel) {
    vec2 at = (pixel - u_page.xy) / u_page.zw;
    ivec2 size = textureSize(u_paper, 0);
    return clamp(ivec2(vec2(at.x, 1.0 - at.y) * vec2(size)), ivec2(0), size - 1);
}

int region_of(ivec2 cell) {
    return int(texelFetch(u_paper, cell, 0).g * 255.0 + 0.5);
}

// The panel a point belongs to by its drawn shape: 0 for paper, 255 when up to the boxes,
// otherwise the panel's number from 1. Paper at the edge of a panel goes with the panel, so
// that its soft edge is covered as the panel is.
int region_at(vec2 pixel) {
    ivec2 cell = region_cell(pixel);
    int region = region_of(cell);
    if (region == 0) {
        ivec2 size = textureSize(u_paper, 0);
        for (int i = 0; i < 4; i++) {
            ivec2 step = i == 0 ? ivec2(1, 0) : i == 1 ? ivec2(-1, 0) : i == 2 ? ivec2(0, 1) : ivec2(0, -1);
            int beside = region_of(clamp(cell + step, ivec2(0), size - 1));
            if (beside != 0) {
                return beside;
            }
        }
    }
    return region;
}

float hash(vec2 p) {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}

float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}

float luma(vec3 color) {
    return dot(color, vec3(0.299, 0.587, 0.114));
}

// The picture around a point on screen, averaged over about `width` pixels.
vec3 around(vec2 pixel, float width) {
    vec2 size = vec2(textureSize(u_picture, 0));
    return textureLod(u_picture, (pixel - u_origin) / size, log2(max(width, 1.0))).rgb;
}

// Round dots on a grid of `cell` pixels turned by `angle`; `tone` from 0 to 1 sizes them.
// Gives how much of the pixel is dot and, in `ink`, the picture under the dot's middle.
float dots(vec2 pixel, float cell, float angle, float spread, out vec3 ink) {
    vec2 p = pixel - u_page.xy;
    mat2 turn = mat2(cos(angle), sin(angle), -sin(angle), cos(angle));
    vec2 q = turn * p / cell;
    vec2 middle = floor(q) + 0.5;
    ink = around(u_page.xy + (middle * cell) * turn, max(cell * 1.5, u_radius * 0.5));
    float tone = clamp(1.0 - luma(ink), 0.0, 1.0);
    float radius = spread + (0.74 - spread) * sqrt(tone);
    float soft = 1.0 / cell;
    return 1.0 - smoothstep(radius - soft, radius + soft, length(q - middle));
}

// The printed look of a covered pixel.
vec3 styled(vec3 covered, vec2 pixel) {
    vec2 p = pixel - u_page.xy;
    vec3 ink;
    if (u_style == 1) {
        // Ben-Day dots: coloured dots on yellowed newsprint.
        float spot = dots(pixel, u_cell, 0.2618, 0.22, ink);
        vec3 bright = clamp(mix(vec3(luma(ink)), ink, 1.6) * 0.9, 0.0, 1.0);
        vec3 paper = vec3(0.96, 0.93, 0.84) - 0.03 * noise(p * 0.35);
        return mix(paper, bright, spot);
    }
    if (u_style == 2) {
        // Screentone: black dots at 45 degrees that grow into each other in the dark.
        float spot = dots(pixel, u_cell * 0.8, 0.7854, 0.0, ink);
        return mix(vec3(0.97), vec3(0.07), spot);
    }
    if (u_style == 3) {
        // Frosted glass with the grain of paper.
        vec3 frost = mix(covered, vec3(0.93, 0.95, 0.97), 0.38);
        float grain = (noise(p * 0.8) - 0.5) * 0.08 + (hash(floor(p)) - 0.5) * 0.06;
        float fibres = (noise(vec2(p.x * 0.04, p.y * 0.5)) - 0.5) * 0.05;
        return clamp(frost + grain + fibres, 0.0, 1.0);
    }
    if (u_style == 4) {
        // Heavy ink: pooled black, hatching in the half-tones.
        ink = around(pixel, max(u_cell * 2.0, u_radius * 0.5));
        float level = luma(ink) + (noise(p / (u_cell * 1.5)) - 0.5) * 0.35;
        vec3 black = vec3(0.05, 0.05, 0.07);
        vec3 paper = vec3(0.95, 0.93, 0.88);
        float pooled = 1.0 - smoothstep(0.5, 0.56, level);
        float line = abs(fract((p.x + p.y) / (u_cell * 0.9)) - 0.5);
        float hatch = (1.0 - smoothstep(0.1, 0.16, line)) * (1.0 - smoothstep(0.74, 0.8, level));
        return mix(paper, black, max(pooled, hatch));
    }
    return covered;
}

// How much the edge of the next panel glows here.
float glow_at(vec2 pixel) {
    if (u_next < 0 || u_next >= u_count || u_pulse <= 0.0) {
        return 0.0;
    }
    vec4 panel = u_panels[u_next] * vec4(u_page.zw, u_page.zw);
    vec2 p = vec2(pixel.x - u_page.x, u_page.y + u_page.w - pixel.y);
    vec2 outside = max(panel.xy - p, p - panel.zw);
    float away = length(max(outside, 0.0)) + min(max(outside.x, outside.y), 0.0);
    float band = 1.0 - smoothstep(0.0, u_glow, abs(away + u_glow * 0.5));
    if (u_papered > 0) {
        // Along the panel's drawn edge, also where it is slanted or round.
        float near = 0.0;
        for (int i = 0; i < 9; i++) {
            float angle = float(i) * 0.785398;
            vec2 at = pixel + (i == 8 ? 0.0 : u_glow) * vec2(cos(angle), sin(angle));
            int region = region_of(region_cell(at));
            bool inside = region == u_next + 1;
            if (region == 255) {
                vec2 q = vec2(at.x - u_page.x, u_page.y + u_page.w - at.y);
                inside = all(greaterThanEqual(q, panel.xy)) && all(lessThanEqual(q, panel.zw));
            }
            near += inside ? 1.0 : 0.0;
        }
        band = 1.0 - abs(near / 9.0 * 2.0 - 1.0);
        band *= step(0.5, near) * step(near, 8.5);
    }
    return band * u_pulse * u_cover[u_next];
}

void main() {
    vec2 pixel = gl_FragCoord.xy;
    vec3 color = texelFetch(u_picture, ivec2(pixel - u_origin), 0).rgb;
    float own = cover_at(pixel);
    float paper = 0.0;
    if (u_papered > 0) {
        int region = region_at(pixel);
        if (region > 0 && region <= u_count) {
            own = u_cover[region - 1];
        }
        paper = over_page(u_paper, pixel);
    }
    // Paper, wiping and the flashlight lift the cover softly, also while it dissolves.
    float lift = 1.0 - paper;
    if (u_scratched > 0) {
        lift *= 1.0 - over_page(u_scratches, pixel);
    }
    if (u_light.z > 0.0) {
        lift *= smoothstep(u_light.z * 0.45, u_light.z, distance(pixel, u_light.xy));
    }
    float cover = own * lift;
    vec3 result = color;
    if (cover > 0.0) {
        vec3 covered = color;
        if (u_radius > 0.0 && (u_style == 0 || u_style == 3)) {
            vec2 size = vec2(textureSize(u_picture, 0));
            // Nothing from outside the page may bleed in.
            vec2 low = max(u_page.xy - u_origin, vec2(0.0)) + 1.0;
            vec2 high = min(u_page.xy + u_page.zw - u_origin, size) - 1.0;
            float radius = max(u_radius * (u_dissolve > 0 ? 1.0 : cover), 1.0);
            float level = max(log2(radius * 0.45), 0.0);
            vec4 sum = vec4(0.0);
            for (int i = 0; i < 32; i++) {
                float ring = sqrt((float(i) + 0.5) / 32.0);
                float angle = float(i) * 2.39996;
                vec2 at = pixel - u_origin + radius * ring * vec2(cos(angle), sin(angle));
                float weight = exp(-2.0 * ring * ring);
                at = clamp(at, low, max(low, high));
                sum += weight * vec4(textureLod(u_picture, at / size, level).rgb, 1.0);
            }
            covered = sum.rgb / sum.a;
        }
        covered = styled(covered, pixel);
        covered = mix(covered, vec3(0.04), u_dark);
        if (u_dissolve > 0) {
            // Clears up grain by grain instead of fading.
            vec2 p = pixel - u_page.xy;
            float grain = 0.7 * noise(p / max(u_cell * 1.8, 4.0)) + 0.3 * hash(floor(p / 2.0));
            float left = own * 1.2 - 0.1;
            float shown = smoothstep(grain - 0.04, grain + 0.04, left) * smoothstep(0.0, 0.6, lift);
            result = mix(color, covered, shown);
            float moving = step(0.001, own) * step(own, 0.999) * lift;
            float rim = (1.0 - smoothstep(0.0, 0.07, abs(left - grain))) * moving;
            result = mix(result, AMBER, rim * 0.6);
        } else {
            result = mix(color, covered, smoothstep(0.0, 0.6, cover));
        }
    }
    result = mix(result, AMBER, glow_at(pixel) * 0.55);
    o_color = vec4(result, 1.0);
}
";

/// How the cover looks, besides how much of each panel it covers.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub cover: Cover,
    pub strength: f32,
    pub style: Style,
    /// Panels clear up grain by grain.
    pub dissolve: bool,
    /// The panel whose edge glows, and how bright the glow is now, from 0 to 1.
    pub next: Option<(usize, f32)>,
    /// Where the flashlight shines on screen.
    pub light: Option<egui::Pos2>,
    /// Places that were wiped off.
    pub scratches: Option<egui::TextureId>,
    /// Which panel each place is by its drawn shape, from [`Regions::picture`]; the paper
    /// stays clear.
    pub paper: Option<egui::TextureId>,
}

impl Look {
    pub fn new(cover: Cover, strength: f32) -> Self {
        Self {
            cover,
            strength,
            style: Style::Plain,
            dissolve: false,
            next: None,
            light: None,
            scratches: None,
            paper: None,
        }
    }
}

/// How bright the glow around the next panel is `seconds` into its pulse.
pub fn pulse(seconds: f64) -> f32 {
    let beat = (seconds / PULSE_SECONDS).fract() as f32;
    0.35 + 0.65 * (0.5 - 0.5 * (beat * std::f32::consts::TAU).cos())
}

/// Covers unread panels on the graphics card.
pub struct Renderer(Effect);

impl Default for Renderer {
    fn default() -> Self {
        Self(Effect::with_smaller_copies(FRAGMENT))
    }
}

impl Renderer {
    /// Why the blur does not work on this computer, once that is known.
    pub fn error(&self) -> Option<String> {
        self.0.error()
    }

    /// Covers each panel of the page drawn at `page_rect` as much as it says (0 to 1), the way
    /// `look` says.
    pub fn apply(
        &self,
        painter: &egui::Painter,
        page_rect: egui::Rect,
        panels: &[(NormRect, f32)],
        look: Look,
    ) {
        let panels = &panels[..panels.len().min(MOST_PANELS)];
        if panels.iter().all(|(_, cover)| *cover <= 0.0) {
            return;
        }
        let rects: Vec<[f32; 4]> = panels
            .iter()
            .map(|(r, _)| [r.x0, r.y0, r.x1, r.y1])
            .collect();
        let covers: Vec<f32> = panels.iter().map(|(_, cover)| *cover).collect();
        let strength = look.strength;
        let (radius, dark) = match look.cover {
            Cover::Blur => (page_rect.width() * (0.01 + 0.04 * strength), 0.15),
            Cover::Dark => (0.0, 0.75 + 0.25 * strength),
        };
        // Printed patterns are bright already.
        let dark = match look.style {
            Style::Plain | Style::Frosted => dark,
            _ if look.cover == Cover::Blur => 0.0,
            _ => dark,
        };
        let (next, pulse) = look
            .next
            .filter(|(panel, _)| *panel < panels.len())
            .map_or((-1, 0.0), |(panel, pulse)| (panel as i32, pulse));
        self.0.add(painter, page_rect, move |pass| {
            pass.rect("u_page", page_rect);
            pass.vec4s("u_panels", &rects);
            pass.numbers("u_cover", &covers);
            pass.integer("u_count", rects.len() as i32);
            pass.number("u_radius", pass.pixels(radius));
            pass.number("u_dark", dark);
            pass.integer("u_style", look.style.number());
            pass.number("u_cell", pass.pixels(3.5 + 4.0 * strength));
            pass.integer("u_dissolve", i32::from(look.dissolve));
            pass.integer("u_next", next);
            pass.number("u_pulse", pulse);
            pass.number("u_glow", pass.pixels(GLOW));
            pass.circle("u_light", look.light, FLASHLIGHT);
            pass.integer("u_scratched", i32::from(look.scratches.is_some()));
            if let Some(scratches) = look.scratches {
                pass.texture("u_scratches", scratches);
            }
            pass.integer("u_papered", i32::from(look.paper.is_some()));
            if let Some(paper) = look.paper {
                pass.texture_in("u_paper", paper, 2);
            }
        });
    }

    pub fn destroy(&self, gl: &glow::Context) {
        self.0.destroy(gl);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_the_panels_and_then_turns_the_page() {
        let mut progress = Progress::new(3);
        progress.note(3, 1);
        assert_eq!(progress.clear(3, 3), 1);
        assert_eq!(progress.step(&[(3, Some(3))]), Step::Uncovered);
        assert_eq!(progress.step(&[(3, Some(3))]), Step::Uncovered);
        assert_eq!(progress.clear(3, 3), 3);
        assert_eq!(progress.step(&[(3, Some(3))]), Step::Turn);
    }

    #[test]
    fn a_spread_goes_on_to_its_second_page() {
        let mut progress = Progress::new(0);
        progress.note(0, 1);
        let pages = [(0, Some(2)), (1, Some(1))];
        assert_eq!(progress.step(&pages), Step::Uncovered);
        assert_eq!(progress.clear(1, 1), 0);
        assert_eq!(progress.step(&pages), Step::Uncovered);
        assert_eq!(progress.clear(1, 1), 1);
        assert_eq!(progress.step(&pages), Step::Turn);
    }

    #[test]
    fn points_belong_to_the_nearest_and_smallest_panel() {
        let panels = [
            NormRect::new(0.0, 0.0, 0.5, 0.5),
            NormRect::new(0.1, 0.1, 0.2, 0.2),
            NormRect::new(0.6, 0.0, 1.0, 0.5),
        ];
        assert_eq!(panel_at(&panels, 0.4, 0.4), Some(0));
        assert_eq!(panel_at(&panels, 0.15, 0.15), Some(1));
        assert_eq!(panel_at(&panels, 0.58, 0.3), Some(2));
        assert_eq!(panel_at(&[], 0.5, 0.5), None);
    }

    #[test]
    fn wiping_most_of_a_panel_opens_it() {
        let panels = [
            NormRect::new(0.0, 0.0, 1.0, 0.5),
            NormRect::new(0.0, 0.5, 1.0, 1.0),
        ];
        let mut scratches = Scratches::new(0.65);
        scratches.rub((0.0, 0.6), (1.0, 0.6), 0.05);
        scratches.open_wiped(&panels);
        assert!(!scratches.is_open(0) && !scratches.is_open(1));
        let part = scratches.wiped(&panels, 1);
        assert!(part > 0.05 && part < 0.3, "{part}");
        for y in [0.7, 0.8, 0.9, 1.0] {
            scratches.rub((0.0, y), (1.0, y), 0.08);
        }
        scratches.open_wiped(&panels);
        assert!(!scratches.is_open(0) && scratches.is_open(1));
        // Wiping beside the page does no harm.
        scratches.rub((-2.0, -2.0), (-1.0, 3.0), 0.08);
    }

    #[test]
    fn waits_for_unknown_panels_but_not_on_passed_pages() {
        let mut progress = Progress::new(2);
        assert_eq!(progress.step(&[(2, None)]), Step::Wait);
        assert_eq!(progress.step(&[(1, None)]), Step::Turn);
    }

    #[test]
    fn going_back_shows_passed_pages_clear() {
        let mut progress = Progress::new(0);
        for page in [1, 2, 3, 4, 1] {
            progress.visit(page, 1);
        }
        assert_eq!(progress.reached(), 4);
        assert_eq!(progress.clear(1, 5), 5);
        assert_eq!(progress.clear(4, 5), 0);
    }

    #[test]
    fn a_jump_does_not_count_the_skipped_pages_as_read() {
        let mut progress = Progress::new(2);
        progress.visit(9, 1);
        progress.note(9, 1);
        assert_eq!(progress.clear(5, 4), 0);
        assert!(progress.opened(9) && !progress.opened(5));
        progress.visit(4, 2);
        assert_eq!(progress.clear(3, 4), 4);
    }

    #[test]
    fn next_is_the_panel_a_step_would_uncover() {
        let mut progress = Progress::new(0);
        progress.note(0, 2);
        assert_eq!(progress.next(&[(0, Some(2)), (1, Some(3))]), Some((1, 0)));
        assert_eq!(progress.next(&[(0, Some(3))]), Some((0, 2)));
        assert_eq!(progress.next(&[(0, Some(2)), (1, None)]), None);
        assert_eq!(progress.next(&[(0, Some(2))]), None);
    }

    #[test]
    fn the_pulse_stays_soft_and_comes_back() {
        assert!((pulse(0.0) - 0.35).abs() < 1e-4);
        assert!((pulse(PULSE_SECONDS / 2.0) - 1.0).abs() < 1e-4);
        assert!((pulse(PULSE_SECONDS * 3.25) - pulse(PULSE_SECONDS * 0.25)).abs() < 1e-3);
    }

    /// White paper with dark panels: one upright, one with a slanted side.
    fn page_with_slanted_panel() -> image::RgbaImage {
        image::RgbaImage::from_fn(400, 600, |x, y| {
            let (x, y) = (x as f32, y as f32);
            let upright = (20.0..380.0).contains(&x) && (20.0..280.0).contains(&y);
            // The top edge falls from 300 on the left to 360 on the right.
            let slanted = (20.0..380.0).contains(&x) && y >= 300.0 + x * 0.15 && y < 580.0;
            if upright || slanted {
                image::Rgba([60, 90, 120, 255])
            } else {
                image::Rgba([250, 250, 245, 255])
            }
        })
    }

    #[test]
    fn paper_follows_a_slanted_panel() {
        let map = PaperMap::find(&page_with_slanted_panel()).expect("gutters");
        let boxes = [
            NormRect::new(0.05, 0.033, 0.95, 0.467),
            NormRect::new(0.05, 0.5, 0.95, 0.967),
        ];
        let regions = map.regions(&boxes, None);
        // Gutters and margins.
        assert_eq!(regions.at(0.01, 0.5), Region::Paper);
        assert_eq!(regions.at(0.5, 0.48), Region::Paper);
        // Inside the box of the slanted panel, above its slanted edge on the right.
        assert_eq!(regions.at(0.9, 0.53), Region::Paper);
        // The panels themselves.
        assert_eq!(regions.at(0.1, 0.53), Region::Panel(1));
        assert_eq!(regions.at(0.5, 0.2), Region::Panel(0));
        assert_eq!(regions.at(0.9, 0.8), Region::Panel(1));
    }

    #[test]
    fn a_thin_frame_keeps_white_inside_a_panel_covered() {
        // A white panel with a frame one pixel wide, smaller than a cell.
        let page = image::RgbaImage::from_fn(1600, 2400, |x, y| {
            let frame = (100..1500).contains(&x)
                && (100..2300).contains(&y)
                && (x == 100 || x == 1499 || y == 100 || y == 2299);
            let figure = (700..900).contains(&x) && (1100..1300).contains(&y);
            if frame || figure {
                image::Rgba([0, 0, 0, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        let map = PaperMap::find(&page).expect("margins");
        let regions = map.regions(&[NormRect::new(0.06, 0.04, 0.94, 0.96)], None);
        assert_eq!(regions.at(0.02, 0.02), Region::Paper);
        assert_eq!(regions.at(0.3, 0.3), Region::Panel(0));
    }

    #[test]
    fn no_paper_on_full_bleed_art_or_a_white_drawing() {
        let bleed = image::RgbaImage::from_fn(300, 450, |x, y| {
            image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255])
        });
        assert_eq!(PaperMap::find(&bleed), None);
        let sketch = image::RgbaImage::from_fn(300, 450, |x, y| {
            let line = (140..160).contains(&x) && (100..350).contains(&y);
            let gray = if line { 0 } else { 255 };
            image::Rgba([gray, gray, gray, 255])
        });
        assert_eq!(PaperMap::find(&sketch), None);
    }

    #[test]
    fn slanted_panels_whose_boxes_overlap_keep_their_own_shape() {
        // Two panels split by a slanted gutter; each box reaches into the other panel.
        let page = image::RgbaImage::from_fn(400, 600, |x, y| {
            let (x, y) = (x as f32, y as f32);
            let inner = (20.0..380.0).contains(&x) && (20.0..580.0).contains(&y);
            let gutter = (y - (250.0 + x * 0.25)).abs() < 8.0;
            if inner && !gutter {
                image::Rgba([90, 60, 40, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        let map = PaperMap::find(&page).expect("gutters");
        let boxes = [
            NormRect::new(0.05, 0.033, 0.95, 0.58),
            NormRect::new(0.05, 0.40, 0.95, 0.967),
        ];
        let regions = map.regions(&boxes, None);
        // Below the gutter on the left, where both boxes are: the lower panel.
        assert_eq!(regions.at(0.1, 0.5), Region::Panel(1));
        // Above it on the right, also in both boxes: the upper panel.
        assert_eq!(regions.at(0.9, 0.5), Region::Panel(0));
    }

    #[test]
    fn panels_drawn_together_are_left_to_their_boxes() {
        // Two panels touching along a line, with no paper between them.
        let page = image::RgbaImage::from_fn(300, 450, |x, y| {
            let inner = (15..285).contains(&x) && (15..435).contains(&y);
            if inner && y != 225 {
                image::Rgba([90, 60, 40, 255])
            } else if inner {
                image::Rgba([0, 0, 0, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        let map = PaperMap::find(&page).expect("margins");
        let boxes = [
            NormRect::new(0.05, 0.033, 0.95, 0.5),
            NormRect::new(0.05, 0.5, 0.95, 0.967),
        ];
        let regions = map.regions(&boxes, None);
        assert_eq!(regions.at(0.5, 0.3), Region::Unknown);
        assert_eq!(regions.at(0.01, 0.3), Region::Paper);
    }

    #[test]
    fn the_bleed_guard_keeps_what_sticks_out_with_its_panel() {
        // A panel with a figure that reaches far up out of its frame into the margin, and a
        // borderless balloon on the paper beside it.
        let page = image::RgbaImage::from_fn(400, 600, |x, y| {
            let panel = (20..380).contains(&x) && (200..580).contains(&y);
            let figure = (100..300).contains(&x) && (20..200).contains(&y);
            if panel || figure {
                image::Rgba([90, 60, 40, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        let map = PaperMap::find(&page).expect("margins");
        let panels = [NormRect::new(0.05, 0.333, 0.95, 0.967)];
        let head = (0.5, 0.15);
        assert_eq!(
            map.regions(&panels, None).at(head.0, head.1),
            Region::Unknown
        );
        let balloon = NormRect::new(0.8, 0.05, 0.97, 0.2);
        let guarded = map.regions(&panels, Some(&[balloon]));
        assert_eq!(guarded.at(head.0, head.1), Region::Panel(0));
        assert_eq!(guarded.at(0.9, 0.1), Region::Panel(0));
        assert_eq!(guarded.at(0.05, 0.2), Region::Paper);
    }

    #[test]
    fn scan_edges_stay_clear_and_captions_are_covered_as_a_block() {
        // A panel, a dark strip along the right edge of the scan, a speck of dust in the
        // margin, and a caption without a frame inside the panel's box, on paper.
        let page = image::RgbaImage::from_fn(400, 600, |x, y| {
            let panel = (20..380).contains(&x) && (200..580).contains(&y);
            let strip = x >= 394;
            let dust = (8..11).contains(&x) && (100..103).contains(&y);
            let letter = (40..120).contains(&x) && (60..72).contains(&y) && x % 10 < 5;
            if panel || strip || dust || letter {
                image::Rgba([30, 30, 30, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        let map = PaperMap::find(&page).expect("margins");
        let panels = [
            NormRect::new(0.05, 0.08, 0.35, 0.13),
            NormRect::new(0.05, 0.333, 0.95, 0.967),
        ];
        let regions = map.regions(&panels, None);
        assert_eq!(regions.at(0.995, 0.5), Region::Paper);
        assert_eq!(regions.at(0.024, 0.17), Region::Paper);
        // Between two letters.
        assert_eq!(regions.at(0.1375, 0.11), Region::Panel(0));
        assert_eq!(regions.at(0.5, 0.6), Region::Panel(1));
    }
}
