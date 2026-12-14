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
out vec4 o_color;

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

void main() {
    vec3 color = texelFetch(u_picture, ivec2(gl_FragCoord.xy - u_origin), 0).rgb;
    float cover = cover_at(gl_FragCoord.xy);
    if (u_scratched > 0) {
        vec2 at = (gl_FragCoord.xy - u_page.xy) / u_page.zw;
        cover *= 1.0 - textureLod(u_scratches, vec2(at.x, 1.0 - at.y), 0.0).r;
    }
    if (cover <= 0.0) {
        o_color = vec4(color, 1.0);
        return;
    }
    vec3 covered = color;
    if (u_radius > 0.0) {
        vec2 size = vec2(textureSize(u_picture, 0));
        // Nothing from outside the page may bleed in.
        vec2 low = max(u_page.xy - u_origin, vec2(0.0)) + 1.0;
        vec2 high = min(u_page.xy + u_page.zw - u_origin, size) - 1.0;
        float radius = max(u_radius * cover, 1.0);
        float level = max(log2(radius * 0.45), 0.0);
        vec4 sum = vec4(0.0);
        for (int i = 0; i < 32; i++) {
            float ring = sqrt((float(i) + 0.5) / 32.0);
            float angle = float(i) * 2.39996;
            vec2 at = gl_FragCoord.xy - u_origin + radius * ring * vec2(cos(angle), sin(angle));
            float weight = exp(-2.0 * ring * ring);
            at = clamp(at, low, max(low, high));
            sum += weight * vec4(textureLod(u_picture, at / size, level).rgb, 1.0);
        }
        covered = sum.rgb / sum.a;
    }
    covered = mix(covered, vec3(0.04), u_dark);
    o_color = vec4(mix(color, covered, smoothstep(0.0, 0.6, cover)), 1.0);
}
";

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

    /// Covers each panel of the page drawn at `page_rect` as much as it says (0 to 1), but not
    /// where `scratches` are.
    pub fn apply(
        &self,
        painter: &egui::Painter,
        page_rect: egui::Rect,
        panels: &[(NormRect, f32)],
        cover: Cover,
        strength: f32,
        scratches: Option<egui::TextureId>,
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
        let (radius, dark) = match cover {
            Cover::Blur => (page_rect.width() * (0.01 + 0.04 * strength), 0.15),
            Cover::Dark => (0.0, 0.75 + 0.25 * strength),
        };
        self.0.add(painter, page_rect, move |pass| {
            pass.rect("u_page", page_rect);
            pass.vec4s("u_panels", &rects);
            pass.numbers("u_cover", &covers);
            pass.integer("u_count", rects.len() as i32);
            pass.number("u_radius", pass.pixels(radius));
            pass.number("u_dark", dark);
            pass.integer("u_scratched", i32::from(scratches.is_some()));
            if let Some(scratches) = scratches {
                pass.texture("u_scratches", scratches);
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
}
