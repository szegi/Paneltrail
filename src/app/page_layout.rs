// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Laying out the pages outside the guided view: one, two side by side, or a strip to scroll.

use super::CbzApp;
use super::canvas::{Canvas, Drawn, draw_loading};
use super::drawing::{SPREAD_GAP, fit_size};
use crate::comfort;

impl CbzApp {
    /// The scroll view: the pages one under another, from the current one down.
    pub(super) fn draw_scroll_pages(&mut self, canvas: &Canvas, drawn: &mut Drawn) {
        let Canvas { painter, rect, .. } = *canvas;
        self.scroll.view_height = rect.height();
        let width = self.scroll_width(rect);
        // A drag moves the strip up and down; it stays in the middle sideways.
        if self.camera.pan.y != 0.0 {
            let by = -self.camera.pan.y;
            self.camera.pan.y = 0.0;
            self.camera.glide.jump(self.camera.zoom, self.camera.pan);
            self.scroll_by(by, width);
        }
        self.camera.pan.x = 0.0;
        // A page above the window that came in taller or shorter than taken for
        // it: the window stays on the same picture.
        if let Some(ratio) = self.scroll.guesses.get(&self.current_page).copied()
            && self.comic.textures.contains_key(&self.current_page)
        {
            self.scroll.guesses.remove(&self.current_page);
            let real = self.scroll_height(self.current_page, width);
            self.scroll.offset = (self.scroll.offset + real - ratio * width).clamp(0.0, real);
        }
        self.scroll
            .guesses
            .retain(|page, _| *page <= self.current_page);
        let left = rect.center().x - width * 0.5;
        let mut top = rect.top() - self.scroll.offset;
        let mut page = self.current_page;
        let mut shown = Vec::new();
        while page < self.total_pages && top < rect.bottom() {
            let height = self.scroll_height(page, width);
            let place = egui::Rect::from_min_size(egui::pos2(left, top), egui::vec2(width, height));
            match self.comic.textures.get(&page) {
                Some(tex) => {
                    comfort::draw_page(painter, tex, place, 0);
                    drawn.plain.push((page, place));
                }
                None => draw_loading(painter, place.intersect(rect)),
            }
            shown.push(page);
            top += height;
            page += 1;
        }
        // The next few are wanted too, so that scrolling does not wait for them.
        shown.extend(page..(page + 3).min(self.total_pages));
        self.scroll.shown = shown;
    }

    /// The current page alone, fitted to the window. Says whether it was there to draw.
    pub(super) fn draw_single_page(&mut self, canvas: &Canvas, drawn: &mut Drawn) -> bool {
        let Canvas {
            painter,
            rect,
            zoom,
            pan,
            ..
        } = *canvas;
        let Some(tex) = self.comic.textures.get(&self.current_page) else {
            return false;
        };
        let quarters = self.quarters(self.current_page);
        let size = comfort::turned_size(tex.size_vec2(), quarters);
        let fitted = fit_size(size, rect.size());
        self.camera.pan = clamp_pan(self.camera.pan, fitted * self.camera.zoom, rect.size());
        let img_rect = egui::Rect::from_center_size(rect.center() + pan, fitted * zoom);
        comfort::draw_page(painter, tex, img_rect, quarters);
        drawn.push(self.current_page, img_rect, quarters);
        true
    }

    /// Two pages side by side, in reading order; the last page alone.
    pub(super) fn draw_two_pages(&mut self, canvas: &Canvas, drawn: &mut Drawn) {
        let Canvas {
            painter,
            rect,
            zoom,
            pan,
            ..
        } = *canvas;
        let first = self.comic.textures.get(&self.current_page);
        let second = self.comic.textures.get(&(self.current_page + 1));

        match (first, second) {
            (Some(first_tex), Some(second_tex)) => {
                let first_page = self.current_page;
                let second_page = self.current_page + 1;
                let ((l_tex, l_page), (r_tex, r_page)) = if self.rtl_mode {
                    ((second_tex, second_page), (first_tex, first_page))
                } else {
                    ((first_tex, first_page), (second_tex, second_page))
                };

                let gap = SPREAD_GAP;
                let (l_turns, r_turns) = (self.quarters(l_page), self.quarters(r_page));
                let l_sz = comfort::turned_size(l_tex.size_vec2(), l_turns);
                let r_sz = comfort::turned_size(r_tex.size_vec2(), r_turns);

                let norm_l_w = l_sz.x / l_sz.y;
                let norm_r_w = r_sz.x / r_sz.y;
                let combined_aspect = norm_l_w + norm_r_w;

                let avail = egui::vec2((rect.width() - gap).max(1.0), rect.height());
                let fitted_h = (avail.y).min(avail.x / combined_aspect);
                let base_h = fitted_h * zoom;
                let l_draw = egui::vec2(norm_l_w * base_h, base_h);
                let r_draw = egui::vec2(norm_r_w * base_h, base_h);
                let total_w = l_draw.x + gap + r_draw.x;

                let goal_h = fitted_h * self.camera.zoom;
                let goal = egui::vec2(combined_aspect * goal_h + gap, goal_h);
                self.camera.pan = clamp_pan(self.camera.pan, goal, rect.size());
                let center = rect.center() + pan;
                let left_x = center.x - total_w * 0.5;
                let top_y = center.y - base_h * 0.5;

                let l_rect = egui::Rect::from_min_size(egui::pos2(left_x, top_y), l_draw);
                let r_rect =
                    egui::Rect::from_min_size(egui::pos2(left_x + l_draw.x + gap, top_y), r_draw);

                comfort::draw_page(painter, l_tex, l_rect, l_turns);
                comfort::draw_page(painter, r_tex, r_rect, r_turns);
                drawn.push(l_page, l_rect, l_turns);
                drawn.push(r_page, r_rect, r_turns);
            }
            (Some(_), None) if self.current_page + 1 >= self.total_pages => {
                self.draw_single_page(canvas, drawn);
            }
            _ => draw_loading(painter, rect),
        }
    }
}

fn clamp_pan(pan: egui::Vec2, content_size: egui::Vec2, viewport: egui::Vec2) -> egui::Vec2 {
    let max_x = ((content_size.x + viewport.x) * 0.5 - 60.0).max(0.0);
    let max_y = ((content_size.y + viewport.y) * 0.5 - 60.0).max(0.0);
    egui::vec2(pan.x.clamp(-max_x, max_x), pan.y.clamp(-max_y, max_y))
}
