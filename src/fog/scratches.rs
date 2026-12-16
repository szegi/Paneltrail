//! Scratch-off cover: the reader wipes the cover away with a finger or a pen.

use super::{MOST_PANELS, panel_at};
use crate::geometry::NormRect;
use eframe::egui;
use std::collections::HashSet;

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
    pub(super) fn wiped(&self, panels: &[NormRect], panel: usize) -> f32 {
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
