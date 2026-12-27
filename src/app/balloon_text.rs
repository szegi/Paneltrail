// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Lettering translations into balloons whose own text was taken out.

use crate::geometry::NormRect;

/// Name of the font family used inside balloons.
use crate::fonts::LETTERING as LETTERING_FONT;

/// A balloon of the comic with its lettering removed.
pub(super) struct BlankBalloon {
    patch: egui::TextureHandle,
    area: NormRect,
    shape: crate::lettering::Shape,
    dark: bool,
}

impl BlankBalloon {
    pub(super) fn new(ctx: &egui::Context, balloon: crate::lettering::Balloon) -> Self {
        let size = [
            balloon.patch.width() as usize,
            balloon.patch.height() as usize,
        ];
        Self {
            patch: ctx.load_texture(
                "balloon",
                egui::ColorImage::from_rgba_unmultiplied(size, balloon.patch.as_raw()),
                egui::TextureOptions::LINEAR,
            ),
            area: balloon.area,
            shape: balloon.shape,
            dark: balloon.dark,
        }
    }

    /// Replaces the old lettering with `text`; false (drawing nothing) if it cannot fit.
    pub(super) fn write(&self, painter: &egui::Painter, text: &str, page_rect: egui::Rect) -> bool {
        /// Text is measured once at this size, then scaled.
        const MEASURED_AT: f32 = 32.0;
        let font = |size| egui::FontId::new(size, egui::FontFamily::Name(LETTERING_FONT.into()));
        let ink = if self.dark {
            egui::Color32::WHITE
        } else {
            egui::Color32::BLACK
        };
        let measure = |text: &str| {
            let galley = painter.layout_no_wrap(text.to_owned(), font(MEASURED_AT), ink);
            galley.size() / MEASURED_AT
        };
        let pieces = crate::lettering::pieces(text);
        let measured = crate::lettering::Measured {
            pieces: pieces.iter().map(|(p, gap)| (measure(p).x, *gap)).collect(),
            space: measure("a a").x - measure("aa").x,
            line_height: measure("A").y * 0.9,
        };
        let r = self.area.on_screen(page_rect);
        let Some((size, lines)) = self.shape.fit(&measured, r.width(), r.height()) else {
            return false;
        };
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(self.patch.id(), r, uv, egui::Color32::WHITE);
        for line in lines {
            let mut words = String::new();
            for (piece, gap) in &pieces[line.pieces] {
                if *gap && !words.is_empty() {
                    words.push(' ');
                }
                words.push_str(piece);
            }
            let top = r.min + egui::vec2(line.center_x, line.top);
            painter.text(top, egui::Align2::CENTER_TOP, words, font(size), ink);
        }
        true
    }
}

/// Notes under options stay smaller than the rest, but not as small as egui makes them.
pub(super) fn enlarge_small_text(ctx: &egui::Context) {
    const SIZE: f32 = 10.5;
    ctx.all_styles_mut(|style| {
        if let Some(font) = style.text_styles.get_mut(&egui::TextStyle::Small) {
            font.size = SIZE;
        }
    });
}

/// Letters balloons with the system's Comic Sans where there is one, else egui's own font.
pub(super) fn install_lettering_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    crate::fonts::add_fallbacks(&mut fonts);
    crate::fonts::add_faces(&mut fonts);
    crate::theme::semibold_is_there();
    let mut family = fonts.families[&egui::FontFamily::Proportional].clone();
    let file = std::env::var_os("WINDIR")
        .map(|dir| std::path::Path::new(&dir).join("Fonts").join("comic.ttf"))
        .and_then(|path| std::fs::read(path).ok());
    if let Some(file) = file {
        let font = std::sync::Arc::new(egui::FontData::from_owned(file));
        fonts.font_data.insert(LETTERING_FONT.into(), font);
        family.insert(0, LETTERING_FONT.into());
    }
    fonts
        .families
        .insert(egui::FontFamily::Name(LETTERING_FONT.into()), family);
    ctx.set_fonts(fonts);
}

/// Covers text that is not in a plain balloon with a box holding its translation.
pub(super) fn paint_balloon(
    painter: &egui::Painter,
    rect: egui::Rect,
    text: &str,
    corner: f32,
    smallest_font: f32,
) {
    painter.rect_filled(
        rect,
        corner,
        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 245),
    );
    painter.rect_stroke(
        rect,
        corner,
        egui::Stroke::new(1.0, egui::Color32::from_gray(160)),
        egui::StrokeKind::Inside,
    );
    let galley = fitted_galley(painter, text, rect, smallest_font);
    painter.galley(
        rect.center() - galley.rect.center().to_vec2(),
        galley,
        egui::Color32::BLACK,
    );
}

/// Lays out `text` at the largest font size that fits inside a balloon.
fn fitted_galley(
    painter: &egui::Painter,
    text: &str,
    rect: egui::Rect,
    smallest: f32,
) -> std::sync::Arc<egui::Galley> {
    let wrap = (rect.width() - 6.0).max(8.0);
    let height = (rect.height() - 4.0).max(6.0);
    let layout = |size: f32| {
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            egui::FontId::proportional(size),
            egui::Color32::BLACK,
            wrap,
        );
        job.halign = egui::Align::Center;
        painter.layout_job(job)
    };
    let (mut low, mut high) = (smallest, 32.0f32);
    for _ in 0..7 {
        let mid = (low + high) * 0.5;
        let galley = layout(mid);
        if galley.size().y <= height && galley.size().x <= wrap + 1.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    layout(low)
}
