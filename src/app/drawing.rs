// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Small helpers for drawing, shared by the parts of the window.

const DIM_OUTSIDE_STOP: egui::Color32 = egui::Color32::from_black_alpha(200);
pub(super) const MAP_DIM: egui::Color32 = egui::Color32::from_black_alpha(140);
pub(super) const ACCENT: egui::Color32 = egui::Color32::from_rgb(255, 170, 40);

/// Behind the library and the start screen. Around a page is the color from the settings.
pub(super) const CANVAS_COLOR: egui::Color32 = egui::Color32::from_gray(20);

/// Between two pages next to each other, in points.
pub(super) const SPREAD_GAP: f32 = 6.0;

pub(super) fn percent_slider(value: &mut f32) -> egui::Slider<'_> {
    egui::Slider::new(value, 0.0..=1.0)
        .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
        .custom_parser(|s| Some(s.trim_end_matches('%').trim().parse::<f64>().ok()? / 100.0))
        .text(crate::lang::tr("Strength"))
}

pub(super) fn to_page(pos: egui::Pos2, page_rect: egui::Rect) -> (f32, f32) {
    (
        ((pos.x - page_rect.min.x) / page_rect.width()).clamp(0.0, 1.0),
        ((pos.y - page_rect.min.y) / page_rect.height()).clamp(0.0, 1.0),
    )
}

pub(super) fn fit_size(image_size: egui::Vec2, viewport: egui::Vec2) -> egui::Vec2 {
    if image_size.x <= 0.0 || image_size.y <= 0.0 {
        return egui::Vec2::ZERO;
    }
    let scale = (viewport.x / image_size.x).min(viewport.y / image_size.y);
    image_size * scale
}

/// What a picture tool does or why it failed, along the upper edge of the page. The art under it
/// may be of any color, so it has a ground of its own.
pub(super) fn draw_tool_hint(painter: &egui::Painter, rect: egui::Rect, text: &str, failed: bool) {
    let color = if failed {
        egui::Color32::LIGHT_RED
    } else {
        ACCENT
    };
    let font = egui::FontId::proportional(14.0);
    let galley = painter.layout(crate::lang::tr(text), font, color, rect.width() - 40.0);
    let size = galley.size() + egui::vec2(20.0, 10.0);
    let top = rect.center_top() + egui::vec2(0.0, 8.0);
    let place = egui::Align2::CENTER_TOP.anchor_size(top, size);
    painter.rect_filled(place, 4.0, egui::Color32::from_black_alpha(215));
    painter.galley(place.min + egui::vec2(10.0, 5.0), galley, color);
}

/// Darkens everything in `area` outside `keep`, spotlighting the current panel.
pub(super) fn dim_outside(painter: &egui::Painter, area: egui::Rect, keep: egui::Rect) {
    let color = if area.width() > 600.0 {
        DIM_OUTSIDE_STOP
    } else {
        MAP_DIM
    };
    for band in around(area, keep) {
        painter.rect_filled(band, 0.0, color);
    }
}

/// The parts of `area` outside `keep`.
pub(super) fn around(area: egui::Rect, keep: egui::Rect) -> impl Iterator<Item = egui::Rect> {
    let keep = keep.intersect(area);
    let bands = [
        egui::Rect::from_min_max(area.min, egui::pos2(area.max.x, keep.min.y)),
        egui::Rect::from_min_max(egui::pos2(area.min.x, keep.max.y), area.max),
        egui::Rect::from_min_max(
            egui::pos2(area.min.x, keep.min.y),
            egui::pos2(keep.min.x, keep.max.y),
        ),
        egui::Rect::from_min_max(
            egui::pos2(keep.max.x, keep.min.y),
            egui::pos2(area.max.x, keep.max.y),
        ),
    ];
    bands.into_iter().filter(egui::Rect::is_positive)
}
