// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Cutting out characters, making cards, collecting panels: the clicks and drags on the page for them.

use super::CbzApp;
use super::drawing::ACCENT;
use super::drawing::to_page;
use super::groups::Studios;
use super::session::Extracting;
use super::tool::PickTool;
use crate::analysis::PageIndex;
use crate::cards;
use crate::clips::Make;
use crate::geometry::NormRect;
use crate::hotkeys::Action;

impl CbzApp {
    pub(super) fn toggle_extract(&mut self) {
        self.pick.extract_error = None;
        if self.pick.switch(PickTool::Extract) {
            self.drop_xray_answer();
        }
    }

    pub(super) fn toggle_card(&mut self) {
        self.comic.card_error = None;
        if self.pick.switch(PickTool::Card) {
            self.drop_xray_answer();
        }
    }

    pub(super) fn toggle_clip(&mut self) {
        if self.pick.switch(PickTool::Clip) {
            self.drop_xray_answer();
        }
    }

    /// Opens the panel reel from the current page on, with the panels found so far.
    pub(super) fn start_reel(&mut self, ctx: &egui::Context) {
        let Some(comic) = self.book.path.clone() else {
            return;
        };
        let detector = self.settings.detector;
        let known = (self.comic.analysis.panels.iter())
            .filter(|((_, kind), _)| *kind == detector)
            .filter_map(|((page, _), panels)| Some((*page, panels.as_deref().ok()?.to_vec())))
            .collect();
        let job = crate::reel::Job {
            name: cards::comic_name(self.comic.title.as_deref(), &comic),
            comic,
            first_page: self.book.page,
            pages: self.book.pages,
            detector,
            custom_model: self.settings.custom_model.clone(),
            known,
            rtl: self.direction.rtl(),
            strength: self.settings.depth_strength,
        };
        self.studios.reel.start(ctx, job, &self.settings.reel);
    }

    /// Collects the panel under the pointer on a click, or takes it out again. An area
    /// can be dragged out by hand.
    pub(super) fn handle_clip_clicks(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        can_pan: bool,
    ) {
        let Some(comic) = self.book.path.clone() else {
            return;
        };
        let mut picked = None;
        if let Some(pos) = response.hover_pos()
            && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(pos))
            && self.pick.area_start.is_none()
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
            let known = (self.studios.collected.of(&comic))
                .filter(|(_, p, pick)| *p == page && pick.rect().contains_point(x, y))
                .map(|(_, _, pick)| pick)
                .last();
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
        if let Some((page, pick)) = picked {
            let title = self.comic.title.as_deref();
            let name = || cards::comic_name(title, &comic);
            self.studios.collected.toggle(&comic, name, page, pick);
        }
        for (i, page, pick) in self.studios.collected.of(&comic) {
            let Some((_, page_rect)) = drawn.iter().find(|(p, _)| *p == page) else {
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
        self.draw_collect_bar(ui.ctx(), response.rect);
    }

    /// What to do with the collected panels. Its buttons turn the pages too, because a click on
    /// the page picks a panel now.
    fn draw_collect_bar(&mut self, ctx: &egui::Context, page_area: egui::Rect) {
        let place = page_area.center_top() + egui::vec2(0.0, 8.0);
        let count = self.studios.collected.len();
        let comics = self.studios.collected.comics();
        let mut turn = None;
        let mut make = None;
        egui::Area::new(egui::Id::unique("clip_bar"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(place)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(if count < crate::clips::MOST_PANELS {
                        "Click panels in their order, on any pages and in any comics. \
                         Click one again to take it out."
                    } else {
                        "No more panels fit in. Click one again to take it out."
                    });
                    if comics > 1 {
                        ui.label(format!("{count} panels from {comics} comics so far."));
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Previous page").clicked() {
                            turn = Some(Action::PrevPage);
                        }
                        if ui.button("Next page").clicked() {
                            turn = Some(Action::NextPage);
                        }
                        ui.separator();
                        let pictures = egui::Button::new(format!("Save as pictures ({count})"));
                        if ui
                            .add_enabled(count > 0, pictures)
                            .on_hover_text(
                                "All in one picture, on pages with frames, or each in its own",
                            )
                            .clicked()
                        {
                            make = Some(Make::Pictures);
                        }
                        let clip = egui::Button::new(format!("Make a clip ({count})"));
                        if ui
                            .add_enabled(count > 0, clip)
                            .on_hover_text("A video or an animated GIF")
                            .clicked()
                        {
                            make = Some(Make::Clip);
                        }
                        ui.separator();
                        if ui
                            .add_enabled(count > 0, egui::Button::new("Clear"))
                            .on_hover_text("Take all panels out, also those of other comics")
                            .clicked()
                        {
                            self.studios.collected.clear();
                        }
                        if ui.button("Close").on_hover_text("Esc").clicked() {
                            self.pick.tool = PickTool::None;
                        }
                    });
                });
            });
        if let Some(action) = turn {
            self.do_action(ctx, action, Self::now(ctx));
        }
        if let Some(make) = make {
            let rtl = self.direction.rtl();
            let Studios {
                clips, collected, ..
            } = &mut self.studios;
            clips.start(ctx, make, collected, rtl);
        }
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
            && self.pick.area_start.is_none()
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
            self.analyzer
                .card(self.book.generation, PageIndex::new(page), pick);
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
            self.pick.area_start = response.interact_pointer_pos();
        }
        let area =
            egui::Rect::from_two_pos(self.pick.area_start?, response.interact_pointer_pos()?);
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
        self.pick.area_start = None;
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
        let Some(comic) = self.book.path.clone() else {
            return;
        };
        let refine = !include || ui.input(|i| i.modifiers.shift);
        let (prompts, replace) = match self.studios.cutouts.last_on_page(&comic, page) {
            Some(last) if refine => {
                let mut prompts = last.prompts.clone();
                prompts.push(prompt);
                (prompts, Some(last.id))
            }
            None if !include => return,
            _ => (vec![prompt], None),
        };
        self.pick.xray_requests += 1;
        self.pick.extract_error = None;
        self.comic.picks.extract_pending = Some(Extracting {
            request: self.pick.xray_requests,
            page,
            prompts: prompts.clone(),
            replace,
            spot: pos,
        });
        self.analyzer.extract(
            self.book.generation,
            self.pick.xray_requests,
            PageIndex::new(page),
            prompts,
        );
    }
}
