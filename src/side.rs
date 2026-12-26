//! Windows of their own for the bird's-eye view, the pinboard and the X-ray answer, to be put
//! on a second monitor while the page stays on the first.

use crate::lang::tr;
use eframe::egui;
use serde::{Deserialize, Serialize};

/// Whether a view has its own window, and where that was last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub own: bool,
    position: Option<[f32; 2]>,
    size: Option<[f32; 2]>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Places {
    pub overview: Place,
    pub pins: Place,
    pub xray: Place,
}

pub struct Window {
    name: &'static str,
    title: &'static str,
    size: [f32; 2],
    open: bool,
    /// As it was opened. Changing it later would move the window.
    builder: Option<egui::ViewportBuilder>,
}

impl Window {
    pub fn new(name: &'static str, title: &'static str, size: [f32; 2]) -> Self {
        Self {
            name,
            title,
            size,
            open: false,
            builder: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.builder = None;
    }

    /// Draws the window. `focus` is whether it comes to the front when it opens. Closes it
    /// when the reader does, which gives back `None`. `draw` can run twice in a frame, when egui
    /// finds out that something needs more room.
    pub fn show<T>(
        &mut self,
        ctx: &egui::Context,
        place: &mut Place,
        focus: bool,
        mut draw: impl FnMut(&mut egui::Ui) -> T,
    ) -> Option<T> {
        if !self.open {
            return None;
        }
        let builder = self.builder.get_or_insert_with(|| {
            let builder = egui::ViewportBuilder::default()
                .with_title(tr(self.title))
                .with_inner_size(place.size.unwrap_or(self.size))
                .with_min_inner_size([260.0, 180.0])
                .with_active(focus);
            let scale = ctx.native_pixels_per_point().unwrap_or(1.0);
            match place.position.filter(|at| is_on_a_monitor(*at, scale)) {
                Some(position) => builder.with_position(position),
                None => builder,
            }
        });
        let id = egui::ViewportId::from_hash_of(("paneltrail_side", self.name));
        let (drawn, closed) = ctx.show_viewport_immediate(id, builder.clone(), |ui, _| {
            let frame = egui::Frame::central_panel(ui.style()).inner_margin(0.0);
            let drawn = egui::CentralPanel::default()
                .frame(frame)
                .show(ui, &mut draw)
                .inner;
            let (outer, inner, small, closed) = ui.input(|i| {
                let window = i.viewport();
                let small = window.minimized == Some(true) || window.maximized == Some(true);
                let closed = window.close_requested();
                (window.outer_rect, window.inner_rect, small, closed)
            });
            if let (Some(outer), Some(inner), false) = (outer, inner, small) {
                place.position = Some(outer.min.into());
                place.size = Some(inner.size().into());
            }
            (drawn, closed)
        });
        if closed {
            self.close();
            return None;
        }
        Some(drawn)
    }
}

/// Gives the keys back to the window with the page.
pub fn focus_reader(ctx: &egui::Context) {
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
}

/// Writes a hint on a plate, so that it can be read on any picture.
pub fn draw_hint(
    painter: &egui::Painter,
    at: egui::Pos2,
    anchor: egui::Align2,
    text: impl Into<String>,
) {
    let colors = crate::theme::of(&painter.ctx().global_style().visuals);
    let width = (painter.clip_rect().width() - 40.0).max(80.0);
    let font = egui::FontId::proportional(14.0);
    let text = painter.layout(crate::lang::tr(text.into()), font, colors.text, width);
    let place = anchor.anchor_size(at, text.size());
    let plate = place.expand2(egui::vec2(10.0, 5.0));
    painter.rect_filled(plate, 6.0, colors.surface);
    let edge = egui::Stroke::new(1.0, colors.line);
    painter.rect_stroke(plate, 6.0, edge, egui::StrokeKind::Inside);
    painter.galley(place.min, text, colors.text);
}

/// Whether the top of a window at this place could be seen: the monitor may have been unplugged.
#[cfg(windows)]
fn is_on_a_monitor([x, y]: [f32; 2], scale: f32) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromPoint};
    let point = POINT {
        x: ((x + 80.0) * scale) as i32,
        y: ((y + 15.0) * scale) as i32,
    };
    !unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONULL) }.is_invalid()
}

#[cfg(not(windows))]
fn is_on_a_monitor(_place: [f32; 2], _scale: f32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn windows_do_not_open_where_no_monitor_is() {
        assert!(is_on_a_monitor([50.0, 50.0], 1.0));
        assert!(!is_on_a_monitor([900_000.0, 50.0], 1.0));
    }

    #[test]
    fn old_settings_have_no_windows_of_their_own() {
        let places: Places = serde_json::from_str("{}").unwrap();
        assert!(!places.overview.own && !places.pins.own && !places.xray.own);
    }
}
