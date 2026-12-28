//! The line over the page while the sheet with the looks is open: left of it the page is as it
//! was drawn, right of it with all that is on. It is dragged to compare.

use super::CbzApp;
use super::canvas::{Canvas, Drawn};
use super::drawing::dim_outside;
use crate::colorfilter::ColorFilter;
use crate::comfort;
use crate::lang::tr;
use egui::{Align2, Color32, CursorIcon, Rect, Sense, Stroke, Vec2, pos2, vec2};

/// How far from the line it can be taken hold of.
const REACH: f32 = 14.0;
const HANDLE: f32 = 15.0;

impl CbzApp {
    /// Whether anything on this page looks other than it was drawn.
    fn is_page_changed(&self, page: usize) -> bool {
        let settings = &self.settings;
        let key = (page, settings.detector);
        let words = (page, settings.translation.fingerprint());
        let analysis = &self.comic.analysis;
        settings.comfort.is_night()
            || settings.color_filter != ColorFilter::Off
            || self.covering()
            || (settings.depth_effect && matches!(analysis.depths.get(&key), Some(Ok(_))))
            || (self.overlays.translation
                && matches!(analysis.translations.get(&words), Some(Ok(_))))
            || self.comic.unimproved.contains_key(&page)
    }

    pub(super) fn draw_comparison(&mut self, ui: &egui::Ui, canvas: &Canvas, drawn: &Drawn) {
        let Canvas { painter, rect, .. } = *canvas;
        let pages: Vec<(usize, Rect)> = drawn.plain.iter().chain(&drawn.turned).copied().collect();
        let in_the_way = self.pick.is_on() || self.dialog_open() || self.comic.picks.pops.is_out();
        if !self.looks.open
            || in_the_way
            || !pages.iter().any(|(page, _)| self.is_page_changed(*page))
        {
            return;
        }
        let area = pages.iter().map(|(_, place)| *place);
        let Some(area) = area.reduce(|a, b| a.union(b)).map(|a| a.intersect(rect)) else {
            return;
        };
        if area.width() < 4.0 * REACH {
            return;
        }
        let x = |line: f32| area.left() + line * area.width();
        let strip = Rect::from_center_size(
            pos2(x(self.looks.line), area.center().y),
            vec2(2.0 * REACH, area.height()),
        );
        // A click on it is not one on the page.
        let line = ui.interact(
            strip,
            egui::Id::unique("compare_line"),
            Sense::click_and_drag(),
        );
        if line.hovered() || line.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        if line.dragged()
            && let Some(at) = line.interact_pointer_pos()
        {
            self.looks.line = ((at.x - area.left()) / area.width()).clamp(0.0, 1.0);
        }
        line.widget_info(|| {
            let name = tr("Without effects on the left, with them on the right");
            egui::WidgetInfo::slider(true, f64::from(self.looks.line), name)
        });

        let x = x(self.looks.line);
        let left = rect.with_max_x(x);
        let before = painter.with_clip_rect(left.intersect(painter.clip_rect()));
        before.rect_filled(left, 0.0, canvas.background);
        for (page, place) in &pages {
            let textures = &self.comic.unimproved;
            let texture = textures.get(page).or(self.comic.textures.get(page));
            if let Some(texture) = texture {
                comfort::draw_page(&before, texture, *place, self.quarters(*page));
            }
        }
        if let Some(lit) = self.guide.lit.filter(|_| self.guide.on) {
            dim_outside(&before, rect, lit);
        }

        for (width, color) in [(4.0, Color32::from_black_alpha(120)), (2.0, Color32::WHITE)] {
            painter.vline(x, area.y_range(), Stroke::new(width, color));
        }
        let middle = pos2(x, area.center().y);
        painter.circle(
            middle,
            HANDLE,
            Color32::WHITE,
            Stroke::new(1.0, Color32::BLACK),
        );
        for side in [-1.0, 1.0] {
            let tip = middle + vec2(side * 9.0, 0.0);
            let arrow = [vec2(-side * 4.5, -4.5), Vec2::ZERO, vec2(-side * 4.5, 4.5)];
            let arrow = arrow.map(|by| tip + by).to_vec();
            painter.line(arrow, Stroke::new(2.0, Color32::BLACK));
        }
        for (text, align, corner, room) in [
            (
                "Without effects",
                Align2::LEFT_BOTTOM,
                area.left_bottom() + vec2(8.0, -8.0),
                x - area.left(),
            ),
            (
                "With effects",
                Align2::RIGHT_BOTTOM,
                area.right_bottom() - vec2(8.0, 8.0),
                area.right() - x,
            ),
        ] {
            let font = egui::FontId::proportional(13.0);
            let galley = painter.layout_no_wrap(tr(text), font, Color32::WHITE);
            let size = galley.size() + vec2(12.0, 6.0);
            if size.x + 16.0 > room {
                continue;
            }
            let tag = align.anchor_size(corner, size);
            painter.rect_filled(tag, 3.0, Color32::from_black_alpha(200));
            painter.galley(tag.min + vec2(6.0, 3.0), galley, Color32::WHITE);
        }
    }
}
