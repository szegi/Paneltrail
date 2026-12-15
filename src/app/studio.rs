// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Cutting out characters, making cards and clips: the clicks and drags on the page for them.

use super::drawing::to_page;
use super::{ACCENT, CbzApp};
use crate::cards;
use crate::geometry::NormRect;

impl CbzApp {
    pub(super) fn toggle_extract(&mut self) {
        self.extract_mode = !self.extract_mode;
        self.extract_error = None;
        if self.extract_mode {
            self.xray_mode = false;
            self.drop_xray_answer();
            self.card_mode = false;
            self.clip_mode = false;
        }
    }

    /// Whether clicks pick something in the picture instead of turning pages.
    pub(super) fn picking(&self) -> bool {
        self.xray_mode || self.extract_mode || self.card_mode || self.clip_mode
    }

    pub(super) fn toggle_card(&mut self) {
        self.card_mode = !self.card_mode;
        self.comic.card_error = None;
        if self.card_mode {
            self.xray_mode = false;
            self.drop_xray_answer();
            self.extract_mode = false;
            self.clip_mode = false;
        }
    }

    pub(super) fn toggle_clip(&mut self) {
        self.clip_mode = !self.clip_mode;
        if self.clip_mode {
            self.xray_mode = false;
            self.drop_xray_answer();
            self.extract_mode = false;
            self.card_mode = false;
        }
    }

    /// Adds the panel under the pointer to the clip on a click, or takes it out again. An area
    /// can be dragged out by hand.
    pub(super) fn handle_clip_clicks(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        can_pan: bool,
    ) {
        let mut picked = None;
        if let Some(pos) = response.hover_pos()
            && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(pos))
            && self.area_start.is_none()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            let (x, y) = to_page(pos, page_rect);
            let panels = self
                .comic
                .analysis
                .panels
                .get(&(page, self.settings.detector));
            let panels = panels.and_then(|p| p.as_deref().ok()).unwrap_or_default();
            // What was picked already goes first, so that a drawn area can be taken out too.
            let known = self.comic.picks.clip_picks.iter().rev();
            let known = known
                .filter(|(p, pick)| *p == page && pick.rect().contains_point(x, y))
                .map(|(_, pick)| *pick)
                .next();
            let found = known.unwrap_or_else(|| cards::Pick::at(&[], panels, x, y));
            painter.rect_stroke(
                found.rect().on_screen(page_rect),
                4.0,
                egui::Stroke::new(3.0, ACCENT),
                egui::StrokeKind::Outside,
            );
            if response.clicked() {
                picked = Some((page, found));
            }
        }
        if let Some(area) = self.drag_area(painter, response, can_pan)
            && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(area.center()))
        {
            let (x0, y0) = to_page(area.min, page_rect);
            let (x1, y1) = to_page(area.max, page_rect);
            let area = NormRect::new(x0, y0, x1, y1).clamped();
            picked = Some((page, cards::Pick::Area(area)));
        }
        if let Some(pick) = picked {
            match self
                .comic
                .picks
                .clip_picks
                .iter()
                .position(|known| *known == pick)
            {
                Some(at) => drop(self.comic.picks.clip_picks.remove(at)),
                None if self.comic.picks.clip_picks.len() < crate::clips::MOST_PANELS => {
                    self.comic.picks.clip_picks.push(pick);
                }
                None => {}
            }
        }
        for (i, (page, pick)) in self.comic.picks.clip_picks.iter().enumerate() {
            let Some((_, page_rect)) = drawn.iter().find(|(p, _)| p == page) else {
                continue;
            };
            let rect = pick.rect().on_screen(*page_rect);
            let stroke = egui::Stroke::new(2.0, ACCENT);
            painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);
            let middle = rect.center();
            painter.circle_filled(middle, 18.0, ACCENT);
            painter.text(
                middle,
                egui::Align2::CENTER_CENTER,
                i + 1,
                egui::FontId::proportional(20.0),
                egui::Color32::BLACK,
            );
        }
        self.draw_clip_bar(ui.ctx(), response.rect);
    }

    fn draw_clip_bar(&mut self, ctx: &egui::Context, page_area: egui::Rect) {
        let place = page_area.center_top() + egui::vec2(0.0, 8.0);
        egui::Area::new(egui::Id::unique("clip_bar"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(place)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let count = self.comic.picks.clip_picks.len();
                        ui.label("Clip: click panels in their order, on as many pages as you like");
                        let make = egui::Button::new(format!("Make the clip ({count})"));
                        if ui.add_enabled(count > 0, make).clicked()
                            && let Some(comic) = self.current_file.clone()
                        {
                            let title = self.comic.title.as_deref();
                            let name = cards::comic_name(title, &comic);
                            let picks = self.comic.picks.clip_picks.clone();
                            self.clip_studio
                                .start(ctx, comic, name, picks, self.rtl_mode);
                        }
                        if ui
                            .add_enabled(count > 0, egui::Button::new("Clear"))
                            .clicked()
                        {
                            self.comic.picks.clip_picks.clear();
                        }
                        if ui.button("Close").on_hover_text("Esc").clicked() {
                            self.clip_mode = false;
                        }
                    });
                });
            });
    }

    /// Marks what is under the pointer, and makes a card of it on a click or of an area
    /// dragged out by hand.
    pub(super) fn handle_card_clicks(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        can_pan: bool,
    ) {
        let mut pick = None;
        if let Some(pos) = response.hover_pos()
            && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(pos))
            && self.area_start.is_none()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            let (x, y) = to_page(pos, page_rect);
            let panels = self
                .comic
                .analysis
                .panels
                .get(&(page, self.settings.detector));
            let panels = panels.and_then(|p| p.as_deref().ok()).unwrap_or_default();
            let balloons = self.comic.analysis.balloon_boxes.get(&page);
            let balloons = balloons.and_then(|b| b.as_deref().ok()).unwrap_or_default();
            let found = cards::Pick::at(balloons, panels, x, y);
            painter.rect_stroke(
                found.rect().on_screen(page_rect),
                4.0,
                egui::Stroke::new(3.0, ACCENT),
                egui::StrokeKind::Outside,
            );
            if response.clicked() {
                pick = Some((page, found, pos));
            }
        }
        if let Some(area) = self.drag_area(painter, response, can_pan)
            && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(area.center()))
        {
            let (x0, y0) = to_page(area.min, page_rect);
            let (x1, y1) = to_page(area.max, page_rect);
            let area_on_page = cards::Pick::Area(NormRect::new(x0, y0, x1, y1));
            pick = Some((page, area_on_page, area.center()));
        }
        if let Some((page, pick, pos)) = pick {
            self.comic.card_error = None;
            self.comic.picks.card_pending = Some((page, pos));
            self.analyzer.card(self.generation, page, pick);
        }
        if let Some((_, spot)) = self.comic.picks.card_pending {
            painter.circle_filled(spot, 6.0, ACCENT);
        }

        let failed = drawn
            .iter()
            .find_map(|(page, _)| self.comic.analysis.balloon_boxes.get(page)?.as_ref().err());
        let error = self.comic.card_error.as_ref().or(failed).cloned();
        let hint = "Card: click a balloon or a panel · drag over an area · Esc to stop";
        painter.text(
            response.rect.center_top() + egui::vec2(0.0, 14.0),
            egui::Align2::CENTER_TOP,
            error.as_deref().unwrap_or(hint),
            egui::FontId::proportional(14.0),
            if error.is_some() {
                egui::Color32::LIGHT_RED
            } else {
                ACCENT
            },
        );
    }

    /// Follows a drag over the page; returns the area once the button is let go.
    pub(super) fn drag_area(
        &mut self,
        painter: &egui::Painter,
        response: &egui::Response,
        can_pan: bool,
    ) -> Option<egui::Rect> {
        if response.drag_started() && !can_pan {
            self.area_start = response.interact_pointer_pos();
        }
        let area = egui::Rect::from_two_pos(self.area_start?, response.interact_pointer_pos()?);
        if response.dragged() {
            painter.rect_filled(
                area,
                0.0,
                egui::Color32::from_rgba_unmultiplied(255, 170, 40, 30),
            );
            painter.rect_stroke(
                area,
                0.0,
                egui::Stroke::new(2.0, ACCENT),
                egui::StrokeKind::Outside,
            );
        }
        if !response.drag_stopped() {
            return None;
        }
        self.area_start = None;
        (area.width() >= 8.0 && area.height() >= 8.0).then_some(area)
    }

    pub(super) fn handle_extract_clicks(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        can_pan: bool,
    ) {
        use crate::extract::Prompt;
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let include = response.clicked();
        if !(include || response.secondary_clicked()) || (response.dragged() && can_pan) {
            return;
        }
        let Some(pos) = response.interact_pointer_pos() else {
            return;
        };
        let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(pos)) else {
            return;
        };
        let prompt = Prompt {
            x: (pos.x - page_rect.min.x) / page_rect.width(),
            y: (pos.y - page_rect.min.y) / page_rect.height(),
            include,
        };
        let refine = !include || ui.input(|i| i.modifiers.shift);
        let (prompts, replace) = match self.cutouts.last_on_page(page) {
            Some(last) if refine => {
                let mut prompts = last.prompts.clone();
                prompts.push(prompt);
                (prompts, Some(last.id))
            }
            None if !include => return,
            _ => (vec![prompt], None),
        };
        self.xray_requests += 1;
        self.extract_error = None;
        self.comic.picks.extract_pending =
            Some((self.xray_requests, page, prompts.clone(), replace, pos));
        self.analyzer
            .extract(self.generation, self.xray_requests, page, prompts);
    }
}
