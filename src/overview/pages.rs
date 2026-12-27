//! Drawing the pages of the bird's-eye view, with their marks.

use super::sheet::Camera;
use super::{GAP_Y, MARK, Overview, Scene};
use crate::thumbs::Edges;
use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

impl Overview {
    /// Draws the pages on screen, and returns those that wait for a sharper picture, with their
    /// distance from the middle.
    pub(super) fn draw_pages(
        &self,
        painter: &egui::Painter,
        scene: &Scene,
        camera: Camera,
        marked: Option<Edges>,
        pixels: f32,
    ) -> Vec<(f32, usize)> {
        let window = scene.window;
        let colors = crate::theme::of(&painter.ctx().global_style().visuals);
        let tile = camera.scale(window);
        let mut nearest: Vec<(f32, usize)> = Vec::new();
        for page in 0..scene.total {
            let rect = camera.to_screen(scene.page(&self.small, page), window);
            if !rect.expand(tile * GAP_Y).intersects(window) {
                continue;
            }
            let small = self.small.get(&page);
            // The small picture is the better one for small sizes: it is always there.
            let enough = small.is_some_and(|s| s.texture.size()[1] as f32 * 1.2 >= pixels);
            let texture = match scene.full.get(&page) {
                // A full page takes a moment to draw for the first time, so the others wait for
                // their small picture.
                Some(texture) if page == self.cursor || (small.is_some() && !enough) => {
                    Some(texture)
                }
                _ => small.map(|s| &s.texture),
            };
            match texture {
                Some(texture) => {
                    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                    painter.image(texture.id(), rect, uv, Color32::WHITE);
                }
                None => {
                    painter.rect_filled(rect, 0.0, colors.button);
                    if self.failed.contains(&page) && tile > 60.0 {
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "Cannot be read",
                            FontId::proportional((tile * 0.06).clamp(8.0, 14.0)),
                            colors.quiet,
                        );
                    }
                }
            }
            if small.is_some() && !enough {
                nearest.push((rect.center().distance(window.center()), page));
            }
            if self.leaving.is_some() {
                continue;
            }
            let place = camera.to_screen(scene.layout.place(page), window);
            let highlight = Highlight {
                pinned: self.pinned.contains(&page),
                marked: marked.is_some() && small.map(|s| s.edges) == marked,
                frame: if page == scene.current {
                    Some(colors.accent)
                } else if page == self.cursor {
                    Some(colors.text)
                } else {
                    None
                },
            };
            draw_page_marks(painter, page, rect, place, tile, &highlight);
        }
        nearest
    }
}

/// How a page stands out: a line under unusual edges, and a frame for the page being read
/// (accent) or picked (white).
struct Highlight {
    /// Marked in its corner, as on the page slider.
    pinned: bool,
    marked: bool,
    frame: Option<Color32>,
}

fn draw_page_marks(
    painter: &egui::Painter,
    page: usize,
    rect: Rect,
    place: Rect,
    tile: f32,
    highlight: &Highlight,
) {
    let colors = crate::theme::of(&painter.ctx().global_style().visuals);
    if highlight.marked {
        let line = (tile * 0.025).clamp(2.0, 6.0);
        painter.rect_filled(
            Rect::from_min_size(
                rect.left_bottom() + vec2(0.0, 1.0),
                vec2(rect.width(), line),
            ),
            0.0,
            MARK,
        );
    }
    if highlight.pinned {
        let side = (tile * 0.16).clamp(6.0, 22.0);
        let corner = rect.right_top();
        let points = vec![corner - vec2(side, 0.0), corner, corner + vec2(0.0, side)];
        let edge = Stroke::new(1.0, Color32::BLACK);
        painter.add(egui::Shape::convex_polygon(
            points,
            crate::theme::GLOW,
            edge,
        ));
    }
    if let Some(color) = highlight.frame {
        let width = (tile * 0.02).clamp(2.0, 4.0);
        painter.rect_stroke(rect, 0.0, Stroke::new(width, color), StrokeKind::Outside);
    }
    if tile >= 75.0 {
        painter.text(
            pos2(place.center().x, place.bottom() + tile * GAP_Y * 0.55),
            Align2::CENTER_CENTER,
            (page + 1).to_string(),
            FontId::proportional((tile * 0.075).round().clamp(8.0, 15.0)),
            colors.quiet,
        );
    }
}
