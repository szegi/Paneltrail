//! What the menus with drawings share: the frame of a picture, the pen, and small signs.

use crate::theme::{self, Palette};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, vec2};

/// The frame of a picture to click, and a check mark in its corner when it is on.
pub(crate) fn draw_frame(
    painter: &egui::Painter,
    at: Rect,
    colors: &theme::Palette,
    on: bool,
    pointed: bool,
) {
    let (width, color) = match (on, pointed) {
        (true, _) => (3.0, colors.accent),
        (false, true) => (2.0, colors.text),
        _ => (1.0, colors.outline),
    };
    let edge = egui::Stroke::new(width, color);
    painter.rect_stroke(at, 0.0, edge, egui::StrokeKind::Outside);
    if on {
        let middle = at.min + vec2(12.0, 12.0);
        painter.circle_filled(middle, 9.0, colors.accent);
        let check = [vec2(-4.0, 0.0), vec2(-1.0, 3.5), vec2(4.5, -3.5)];
        let check = check.map(|by| middle + by).to_vec();
        painter.line(check, egui::Stroke::new(2.0, colors.on_accent));
    }
}

/// Draws on a canvas of 160 by 72 points. The accent is for what the tool makes, all else has
/// the colors of text.
pub(crate) struct Pen<'a> {
    pub(crate) painter: &'a Painter,
    pub(crate) corner: Pos2,
    pub(crate) colors: &'a Palette,
}

impl Pen<'_> {
    pub(crate) fn at(&self, x: f32, y: f32) -> Pos2 {
        self.corner + vec2(x, y)
    }

    pub(crate) fn area(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.at(x, y), vec2(w, h))
    }

    pub(crate) fn ink(&self) -> Stroke {
        Stroke::new(2.0, self.colors.text)
    }

    pub(crate) fn soft(&self) -> Color32 {
        self.colors.quiet.gamma_multiply(0.55)
    }

    /// A panel or window with an outline.
    pub(crate) fn sheet(&self, place: Rect) {
        let fill = self.colors.surface;
        self.painter
            .rect(place, 1.0, fill, self.ink(), StrokeKind::Inside);
    }

    pub(crate) fn fill(&self, place: Rect, color: Color32) {
        self.painter.rect_filled(place, 1.0, color);
    }

    pub(crate) fn line(&self, points: &[(f32, f32)], stroke: Stroke) {
        let points = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter.line(points, stroke);
    }

    pub(crate) fn shape(&self, points: &[(f32, f32)], color: Color32) {
        let points = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter
            .add(Shape::convex_polygon(points, color, Stroke::NONE));
    }

    pub(crate) fn arrow(&self, from: f32, to: f32, y: f32) {
        self.line(&[(from, y), (to, y)], self.ink());
        self.line(
            &[(to - 5.0, y - 5.0), (to, y), (to - 5.0, y + 5.0)],
            self.ink(),
        );
    }

    /// A page of six panels.
    pub(crate) fn page(&self, x: f32, y: f32) {
        self.sheet(self.area(x, y, 44.0, 60.0));
        for (px, py, w, h) in [
            (4.0, 4.0, 36.0, 24.0),
            (4.0, 31.0, 17.0, 25.0),
            (23.0, 31.0, 17.0, 25.0),
        ] {
            self.fill(self.area(x + px, y + py, w, h), self.soft());
        }
    }

    /// Head and body, around x.
    pub(crate) fn figure(&self, x: f32, color: Color32) {
        self.painter.circle_filled(self.at(x, 25.0), 9.0, color);
        let body = [
            (x - 7.0, 36.0),
            (x + 7.0, 36.0),
            (x + 14.0, 60.0),
            (x - 14.0, 60.0),
        ];
        self.shape(&body, color);
    }

    pub(crate) fn pin(&self, x: f32, y: f32) {
        let accent = self.colors.accent;
        self.line(&[(x, y), (x, y + 20.0)], Stroke::new(2.5, accent));
        self.painter.circle_filled(self.at(x, y), 8.0, accent);
    }
}

/// The windows of the program, with a small sign of each.
#[derive(Clone, Copy)]
pub(crate) enum Window {
    Stats,
    Settings,
    Shortcuts,
    About,
}

pub(crate) fn draw_sign(painter: &Painter, middle: Pos2, window: Window, color: Color32) {
    let ink = Stroke::new(1.5, color);
    let at = |x: f32, y: f32| middle + vec2(x, y);
    match window {
        Window::Stats => {
            for (x, height) in [(-5.0, 6.0), (0.0, 13.0), (5.0, 9.0)] {
                let bar = Rect::from_min_max(at(x - 1.5, 6.0 - height), at(x + 1.5, 6.0));
                painter.rect_filled(bar, 0.0, color);
            }
            painter.line_segment([at(-8.0, 7.0), at(8.0, 7.0)], ink);
        }
        Window::Settings => {
            for (y, x) in [(-5.0, -3.0), (0.0, 4.0), (5.0, -1.0)] {
                painter.line_segment([at(-8.0, y), at(8.0, y)], ink);
                painter.circle_filled(at(x, y), 2.8, color);
            }
        }
        Window::Shortcuts => {
            let key = Rect::from_center_size(middle, vec2(16.0, 13.0));
            painter.rect_stroke(key, 3.0, ink, StrokeKind::Inside);
            painter.line_segment([at(-3.5, 2.5), at(3.5, 2.5)], ink);
            painter.circle_filled(at(0.0, -2.0), 1.3, color);
        }
        Window::About => {
            painter.circle_stroke(middle, 7.5, ink);
            painter.circle_filled(at(0.0, -3.5), 1.3, color);
            painter.line_segment([at(0.0, -0.8), at(0.0, 4.2)], ink);
        }
    }
}
