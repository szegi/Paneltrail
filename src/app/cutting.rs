//! Cutting apart panels that the finder took for one: the line under the pointer, the clicks, and
//! the bar above the page.

use super::CbzApp;
use super::drawing::{ACCENT, to_page};
use super::tool::PickTool;
use crate::cuts::{self, Way};
use crate::geometry::NormRect;
use crate::guided;
use crate::hotkeys::Action;
use crate::lang::tr;

/// What the bar was asked for.
enum Asked {
    Turn(Action),
    Undo,
    AsFound,
    Close,
}

impl CbzApp {
    pub(super) fn toggle_cutting(&mut self, now: f64) {
        if self.pick.switch(PickTool::Cut) {
            self.drop_xray_answer();
            // Any panel of the page may be cut, not only the one the guided view is on.
            if self.guide.on {
                self.show_whole_page(now);
            }
        }
    }

    /// The panels of a page: as the finder gave them, and as the guided view goes through them.
    fn panels_to_cut(&self, page: usize) -> Option<(Vec<NormRect>, Vec<NormRect>)> {
        let found = self
            .comic
            .analysis
            .panels
            .get(&(page, self.settings.detector))?;
        let panels = found.as_deref().unwrap_or_default().to_vec();
        let stops = guided::stops(&panels, self.direction.rtl());
        Some((panels, stops))
    }

    /// Shows the panels and where a click would cut. A right click turns the line.
    pub(super) fn handle_cuts(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
    ) {
        if response.secondary_clicked() {
            self.pick.cut_way = self.pick.cut_way.other();
        }
        let mut wanted = None;
        for &(page, page_rect) in drawn {
            let Some((panels, stops)) = self.panels_to_cut(page) else {
                continue;
            };
            for (i, stop) in stops.iter().enumerate() {
                let rect = guided::core(stop).on_screen(page_rect);
                let thick = |width, color| egui::Stroke::new(width, color);
                for stroke in [thick(4.0, egui::Color32::BLACK), thick(2.0, ACCENT)] {
                    painter.rect_stroke(rect, 2.0, stroke, egui::StrokeKind::Inside);
                }
                let badge = rect.left_top() + egui::vec2(18.0, 18.0);
                painter.circle_filled(badge, 14.0, ACCENT);
                painter.text(
                    badge,
                    egui::Align2::CENTER_CENTER,
                    i + 1,
                    egui::FontId::proportional(16.0),
                    egui::Color32::BLACK,
                );
            }
            let Some(pos) = response.hover_pos().filter(|pos| page_rect.contains(*pos)) else {
                continue;
            };
            let at = to_page(pos, page_rect);
            let Some(cut) = cuts::cut(&panels, &stops, at, self.pick.cut_way) else {
                continue;
            };
            let Some(panel) = cuts::panel_at(&panels, &stops, at) else {
                continue;
            };
            let panel = panel.on_screen(page_rect);
            let (ends, cursor) = match self.pick.cut_way {
                Way::Across => (
                    [
                        egui::pos2(panel.left(), pos.y),
                        egui::pos2(panel.right(), pos.y),
                    ],
                    egui::CursorIcon::ResizeVertical,
                ),
                Way::Down => (
                    [
                        egui::pos2(pos.x, panel.top()),
                        egui::pos2(pos.x, panel.bottom()),
                    ],
                    egui::CursorIcon::ResizeHorizontal,
                ),
            };
            painter.line_segment(ends, egui::Stroke::new(5.0, egui::Color32::BLACK));
            painter.line_segment(ends, egui::Stroke::new(3.0, egui::Color32::WHITE));
            ui.ctx().set_cursor_icon(cursor);
            if response.clicked() {
                wanted = Some((page, cut));
            }
        }
        if let Some((page, cut)) = wanted {
            let before = self.comic.analysis.by_hand.contains(&page);
            let before = before.then(|| self.panels_to_cut(page)).flatten();
            let before = before.map(|(panels, _)| panels);
            self.pick.cuts_before.push((page, before));
            self.keep_panels(page, Some(cut));
        }
    }

    /// Takes over the panels cut by hand, or has the finder look at the page again.
    fn keep_panels(&mut self, page: usize, panels: Option<Vec<NormRect>>) {
        let Some(comic) = self.book.path.clone() else {
            return;
        };
        cuts::set(&comic, page, panels.as_deref());
        let analysis = &mut self.comic.analysis;
        analysis.panels.retain(|(p, _), _| *p != page);
        analysis.panels_requested.retain(|(p, _)| *p != page);
        analysis.by_hand.remove(&page);
        if let Some(panels) = panels {
            let key = (page, self.settings.detector);
            analysis.panels.insert(key, Ok(panels));
            analysis.panels_requested.insert(key);
            analysis.by_hand.insert(page);
        }
        // What was wiped off belongs to panels that are gone.
        self.comic.picks.scratches.retain(|(p, _), _| *p != page);
        if self.guide.on && page == self.book.page {
            self.guide.place = guided::Place::Panel(0);
            self.guide.whole_page = true;
        }
    }

    /// The pages on screen: the guided view shows one, also of a spread.
    fn pages_to_cut(&self) -> Vec<usize> {
        if self.guide.on {
            vec![self.book.page]
        } else {
            self.visible_pages()
        }
    }

    fn cutting_hint(&self, pages: &[usize]) -> &'static str {
        if pages.iter().all(|page| self.quarters(*page) != 0) {
            "This page is turned. Its panels can be cut once it stands upright."
        } else if pages.iter().all(|page| self.panels_to_cut(*page).is_none()) {
            "Looking for the panels..."
        } else {
            "Click where one panel ends and the next begins. A right click turns the line."
        }
    }

    pub(super) fn draw_cutting_bar(&mut self, ui: &mut egui::Ui) {
        let now = Self::now(ui.ctx());
        let mut asked = None;
        let pages = self.pages_to_cut();
        let by_hand = |page: &&usize| self.comic.analysis.by_hand.contains(page);
        let cut: Vec<usize> = pages.iter().filter(by_hand).copied().collect();
        let as_found = match pages.len() {
            1 => "Forget the cuts on this page",
            _ => "Forget the cuts on these pages",
        };
        let hint = self.cutting_hint(&pages);
        ui.vertical_centered(|ui| {
            ui.label(tr(hint));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Previous page")).clicked() {
                    asked = Some(Asked::Turn(Action::PrevPage));
                }
                if ui.button(tr("Next page")).clicked() {
                    asked = Some(Asked::Turn(Action::NextPage));
                }
                ui.separator();
                let way = &mut self.pick.cut_way;
                ui.selectable_value(way, Way::Across, tr("One above the other"))
                    .on_hover_text(tr("The line goes from left to right"));
                ui.selectable_value(way, Way::Down, tr("Side by side"))
                    .on_hover_text(tr("The line goes from top to bottom"));
                ui.separator();
                let undo = !self.pick.cuts_before.is_empty();
                if ui
                    .add_enabled(undo, egui::Button::new(tr("Undo")))
                    .clicked()
                {
                    asked = Some(Asked::Undo);
                }
                let back = ui.add_enabled(!cut.is_empty(), egui::Button::new(tr("As found")));
                if back.on_hover_text(tr(as_found)).clicked() {
                    asked = Some(Asked::AsFound);
                }
                if ui.button(tr("Close")).on_hover_text(tr("Esc")).clicked() {
                    asked = Some(Asked::Close);
                }
            });
        });
        match asked {
            Some(Asked::Turn(action)) => self.do_action(&ui.ctx().clone(), action, now),
            Some(Asked::Undo) => {
                if let Some((page, before)) = self.pick.cuts_before.pop() {
                    self.keep_panels(page, before);
                    if !pages.contains(&page) {
                        self.go_to_page(self.normalize_page(page));
                    }
                }
            }
            Some(Asked::AsFound) => {
                for page in cut {
                    let before = self.panels_to_cut(page).map(|(panels, _)| panels);
                    self.pick.cuts_before.push((page, before));
                    self.keep_panels(page, None);
                }
            }
            Some(Asked::Close) => self.pick.tool = PickTool::None,
            None => {}
        }
    }
}
