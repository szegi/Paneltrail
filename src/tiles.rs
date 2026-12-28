//! What the menus with drawings share: the frame of a picture, the pen, and small signs.

use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::theme::{self, Palette};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

const TILE: Vec2 = vec2(176.0, 146.0);
const PLATE: f32 = 80.0;
const GAP: f32 = 8.0;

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

    /// A cover of 36 by 52 points.
    pub(crate) fn cover(&self, x: f32, y: f32, color: Color32) {
        self.sheet(self.area(x, y, 36.0, 52.0));
        self.fill(self.area(x + 4.0, y + 12.0, 28.0, 36.0), color);
        self.fill(self.area(x + 4.0, y + 4.0, 28.0, 5.0), self.colors.text);
    }

    /// A folder of 56 by 42 points.
    pub(crate) fn folder(&self, x: f32, y: f32, color: Color32) {
        self.sheet(self.area(x, y, 26.0, 14.0));
        self.sheet(self.area(x, y + 6.0, 56.0, 36.0));
        self.fill(self.area(x + 4.0, y + 12.0, 48.0, 26.0), color);
    }

    /// A globe of 28 points around its middle.
    pub(crate) fn globe(&self, x: f32, y: f32) {
        let ink = self.ink();
        let middle = self.at(x, y);
        self.painter.circle(middle, 28.0, self.colors.surface, ink);
        self.painter
            .add(Shape::ellipse_stroke(middle, vec2(12.0, 28.0), ink));
        for (down, half) in [(-12.0, 25.0), (0.0, 28.0), (12.0, 25.0)] {
            self.line(&[(x - half, y + down), (x + half, y + down)], ink);
        }
    }

    /// A speech balloon with lines of text; its tail hangs 8 points below it.
    pub(crate) fn balloon(&self, x: f32, y: f32, w: f32, h: f32, fill: Color32, text: Color32) {
        let tail = [
            (x + w * 0.25, y + h - 2.0),
            (x + w * 0.5, y + h - 2.0),
            (x + w * 0.2, y + h + 8.0),
        ];
        self.shape(&tail, fill);
        self.painter
            .rect_filled(self.area(x, y, w, h), h * 0.35, fill);
        let lines = ((h - 6.0) / 6.0).floor().max(1.0);
        let first = y + (h - (lines - 1.0) * 6.0) / 2.0;
        for i in 0..lines as usize {
            let short = if i % 2 == 1 { 0.3 } else { 0.2 };
            let down = first + 6.0 * i as f32;
            let ends = [(x + w * short, down), (x + w * (1.0 - short), down)];
            self.line(&ends, Stroke::new(2.0, text));
        }
    }

    pub(crate) fn plus(&self, x: f32, y: f32, color: Color32) {
        let stroke = Stroke::new(3.0, color);
        self.line(&[(x - 6.0, y), (x + 6.0, y)], stroke);
        self.line(&[(x, y - 6.0), (x, y + 6.0)], stroke);
    }

    /// A round sign for more, or for less.
    pub(crate) fn badge(&self, x: f32, y: f32, more: bool) {
        let edge = Stroke::new(2.0, self.colors.surface);
        self.painter
            .circle(self.at(x, y), 12.0, self.colors.accent, edge);
        if more {
            self.plus(x, y, self.colors.on_accent);
        } else {
            let stroke = Stroke::new(3.0, self.colors.on_accent);
            self.line(&[(x - 6.0, y), (x + 6.0, y)], stroke);
        }
    }
}

/// The windows of the program, with a small sign of each.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WindowSign {
    Stats,
    FullScreen,
    Settings,
    Shortcuts,
    About,
}

fn draw_sign(painter: &Painter, middle: Pos2, window: WindowSign, color: Color32) {
    let ink = Stroke::new(1.5, color);
    let at = |x: f32, y: f32| middle + vec2(x, y);
    match window {
        WindowSign::Stats => {
            for (x, height) in [(-5.0, 6.0), (0.0, 13.0), (5.0, 9.0)] {
                let bar = Rect::from_min_max(at(x - 1.5, 6.0 - height), at(x + 1.5, 6.0));
                painter.rect_filled(bar, 0.0, color);
            }
            painter.line_segment([at(-8.0, 7.0), at(8.0, 7.0)], ink);
        }
        WindowSign::FullScreen => {
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let corner = [
                    at(7.5 * x, 2.0 * y),
                    at(7.5 * x, 6.0 * y),
                    at(3.0 * x, 6.0 * y),
                ];
                painter.line(corner.to_vec(), ink);
            }
        }
        WindowSign::Settings => {
            for (y, x) in [(-5.0, -3.0), (0.0, 4.0), (5.0, -1.0)] {
                painter.line_segment([at(-8.0, y), at(8.0, y)], ink);
                painter.circle_filled(at(x, y), 2.8, color);
            }
        }
        WindowSign::Shortcuts => {
            let key = Rect::from_center_size(middle, vec2(16.0, 13.0));
            painter.rect_stroke(key, 3.0, ink, StrokeKind::Inside);
            painter.line_segment([at(-3.5, 2.5), at(3.5, 2.5)], ink);
            painter.circle_filled(at(0.0, -2.0), 1.3, color);
        }
        WindowSign::About => {
            painter.circle_stroke(middle, 7.5, ink);
            painter.circle_filled(at(0.0, -3.5), 1.3, color);
            painter.line_segment([at(0.0, -0.8), at(0.0, 4.2)], ink);
        }
    }
}

impl WindowSign {
    pub(crate) fn action(self) -> Option<Action> {
        Some(match self {
            Self::Stats => Action::ToggleReading,
            Self::FullScreen => Action::ToggleFullscreen,
            Self::Settings => Action::ToggleSettings,
            Self::Shortcuts => Action::ToggleAbout,
            Self::About => return None,
        })
    }
}

pub(crate) fn signed_button(ui: &mut egui::Ui, name: &str, sign: WindowSign) -> egui::Response {
    // The sign lies in the room before the name.
    let button = egui::Button::new(format!("       {}", tr(name)));
    let button = ui.add(button.min_size(vec2(0.0, 36.0)));
    let color = ui.style().interact(&button).text_color();
    let middle = pos2(button.rect.left() + 17.0, button.rect.center().y);
    draw_sign(ui.painter(), middle, sign, color);
    button
}

/// The row with the windows of the program. Gives the one that was clicked.
pub(crate) fn window_buttons(ui: &mut egui::Ui, full_screen: bool) -> Option<WindowSign> {
    let windows = [
        ("Reading stats", WindowSign::Stats),
        ("Full screen", WindowSign::FullScreen),
        ("Settings", WindowSign::Settings),
        ("Shortcuts", WindowSign::Shortcuts),
        ("About", WindowSign::About),
    ];
    let mut clicked = None;
    ui.spacing_mut().item_spacing = Vec2::splat(4.0);
    ui.horizontal_wrapped(|ui| {
        for (name, window) in windows {
            if window == WindowSign::FullScreen && !full_screen {
                continue;
            }
            let button = signed_button(ui, name, window);
            let button = match window.action() {
                Some(action) => button.on_hover_text(hotkeys::primary_label(action)),
                None => button.on_hover_text(tr("About Paneltrail")),
            };
            if button.clicked() {
                clicked = Some(window);
            }
        }
    });
    clicked
}

/// A menu made of tiles, up to `most` beside each other. It scrolls where the window is low.
pub(crate) fn tile_menu(ui: &mut egui::Ui, most: usize, draw: impl FnOnce(&mut egui::Ui, usize)) {
    let window = ui.ctx().content_rect();
    let columns = ((window.width() - 60.0 + GAP) / (TILE.x + GAP)).floor();
    let columns = columns.clamp(1.0, most as f32) as usize;
    let width = columns as f32 * (TILE.x + GAP) - GAP;
    ui.set_width(width);
    let height = (window.bottom() - ui.cursor().top() - 24.0).max(160.0);
    egui::ScrollArea::vertical()
        .max_height(height)
        .min_scrolled_height(height)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(GAP);
            draw(ui, columns);
        });
}

/// Gives the one that was clicked.
pub(crate) fn rows_of_tiles<T: Copy>(
    ui: &mut egui::Ui,
    columns: usize,
    all: &[T],
    mut draw: impl FnMut(&mut egui::Ui, T) -> egui::Response,
) -> Option<T> {
    let mut clicked = None;
    for row in all.chunks(columns) {
        ui.horizontal_top(|ui| {
            for &one in row {
                if draw(ui, one).clicked() {
                    clicked = Some(one);
                }
            }
        });
    }
    clicked
}

/// What is written on a tile, in the language of the program.
pub(crate) struct Tile {
    pub(crate) name: String,
    /// What comes out of it.
    pub(crate) gives: String,
    pub(crate) key: Option<String>,
    pub(crate) enabled: bool,
    pub(crate) on: bool,
}

/// A drawing to click, with its name, key and what it gives below.
pub(crate) fn tile(ui: &mut egui::Ui, look: Tile, draw: impl FnOnce(&Pen<'_>)) -> egui::Response {
    let Tile {
        name,
        gives,
        key,
        enabled,
        on,
    } = look;
    let colors = theme::of(ui.visuals());
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (place, response) = ui.allocate_exact_size(TILE, sense);
    let pointed = enabled && (response.hovered() || response.has_focus());
    if ui.is_rect_visible(place) {
        let painter = ui.painter();
        let plate = Rect::from_min_size(place.min, vec2(TILE.x, PLATE)).shrink(2.0);
        let ground = match (on, pointed) {
            (true, _) => colors.chosen,
            (false, true) => colors.hovered,
            _ => colors.button,
        };
        painter.rect_filled(plate, 0.0, ground);
        let mut drawing = painter.clone();
        let mut words = painter.clone();
        if !enabled {
            drawing.multiply_opacity(0.4);
            words.multiply_opacity(0.6);
        }
        draw(&Pen {
            painter: &drawing,
            corner: plate.center() - vec2(80.0, 36.0),
            colors,
        });
        draw_frame(painter, plate, colors, on, pointed);
        let mut width = TILE.x - 4.0;
        let top = plate.bottom() + 7.0;
        if let Some(key) = key.filter(|key| !key.is_empty()) {
            let at = pos2(plate.right(), top + 1.0);
            let font = egui::FontId::proportional(12.0);
            let align = egui::Align2::RIGHT_TOP;
            width -= words.text(at, align, key, font, colors.quiet).width() + 6.0;
        }
        let font = egui::FontId::new(14.0, theme::semibold());
        let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), font, colors.text);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        let title = words.layout_job(job);
        let below = top + title.size().y + 2.0;
        words.galley(pos2(plate.left(), top), title, colors.text);
        let font = egui::FontId::proportional(12.0);
        let mut job = egui::text::LayoutJob::simple(gives, font, colors.quiet, TILE.x - 4.0);
        job.wrap.max_rows = 2;
        let gives = words.layout_job(job);
        words.galley(pos2(plate.left(), below), gives, colors.quiet);
    }
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, name.clone()));
    response
}
