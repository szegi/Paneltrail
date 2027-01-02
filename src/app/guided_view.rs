// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The guided view: going from panel to panel, and the pacing of its stops.

use super::CbzApp;
use super::canvas::{Canvas, Drawn, Pointer, draw_loading};
use super::drawing::dim_outside;
use super::groups::{SpreadMode, StopTarget};
use crate::comfort;
use crate::geometry::NormRect;
use crate::guided;
use crate::pins;

impl CbzApp {
    // ---- Guided view -------------------------------------------------------------------

    pub(super) fn toggle_guided(&mut self) {
        if self.guide.on {
            self.exit_guided();
        } else {
            self.enter_guided();
        }
    }

    pub(super) fn enter_guided(&mut self) {
        if self.guide.on {
            return;
        }
        // In a long strip the page is known, but not which panel of it is read.
        let read = self.in_strip().then(|| self.part_of_page());
        let seen = self.visible_pages();
        let left = self.guide.left.filter(|(page, panel)| match read {
            // The strip was not scrolled since.
            Some(part) => {
                let stop = self.stops_for(*page).and_then(|s| s.get(*panel).copied());
                *page == self.book.page && stop.is_some_and(|s| (s.y0 - part).abs() < 0.01)
            }
            // It may be the right one of two pages.
            None => seen.contains(page),
        });
        self.guide.on = true;
        if matches!(self.spread_mode, SpreadMode::Double | SpreadMode::Scroll) {
            self.guide.spread_before = Some(self.spread_mode);
            self.spread_mode = SpreadMode::Single;
        }
        self.guide.restart_at_first_stop();
        if let Some((page, panel)) = left {
            // After a look at the whole page the reader goes on where they were.
            self.book.page = page;
            self.guide.pending_stop = Some(StopTarget::Panel(panel));
        } else if let Some(part) = read {
            self.guide.pending_stop = Some(StopTarget::Below(part));
        }
        self.view.whole_page();
        self.reset_view();
    }

    pub(super) fn exit_guided(&mut self) {
        let panel = match (self.guide.place, self.stops_for(self.book.page)) {
            (guided::Place::Panel(i), Some(stops)) if self.guide.pending_stop.is_none() => {
                stops.get(i).map(|stop| stop.y0)
            }
            _ => None,
        };
        self.guide.left = match self.guide.place {
            guided::Place::Panel(panel) if self.guide.pending_stop.is_none() => {
                Some((self.book.page, panel))
            }
            _ => None,
        };
        self.guide.on = false;
        if let Some(mode) = self.guide.spread_before.take() {
            self.spread_mode = mode;
            self.book.page = self.normalize_page(self.book.page);
        }
        self.reset_view();
        if self.in_strip() && panel.is_some() {
            self.scroll.part = panel;
        }
    }

    /// Ordered guided stops for a page, or `None` while its panels are still being detected.
    /// A turned page is a single picture: its panels lie on their side.
    pub(super) fn stops_for(&self, page: usize) -> Option<Vec<NormRect>> {
        if self.quarters(page) != 0 {
            return Some(vec![NormRect::FULL]);
        }
        let Ok(panels) = self
            .comic
            .analysis
            .panels
            .get(&(page, self.settings.detector))?
        else {
            return Some(vec![NormRect::FULL]);
        };
        let stops = guided::stops(panels, self.direction.rtl());
        // What was cut by hand is not joined again.
        if !self.settings.guided_pacing.has_overview()
            || !self.settings.regroup_panels
            || self.comic.analysis.by_hand.contains(&page)
        {
            return Some(stops);
        }
        // Needs the page's shape, so it has to be loaded.
        let size = self.comic.textures.get(&page)?.size_vec2();
        Some(guided::regrouped(&stops, size.x / size.y.max(1.0)))
    }

    fn move_view_to(&mut self, target: NormRect, now: f64) {
        self.view.from = self.view.at(now);
        self.view.to = target;
        self.view.start = now;
        self.reset_view();
    }

    fn set_stop(&mut self, index: usize, now: f64) {
        self.set_place(guided::Place::Panel(index), now);
    }

    fn set_place(&mut self, place: guided::Place, now: f64) {
        let Some(stops) = self.stops_for(self.book.page) else {
            return;
        };
        self.guide.place = match place {
            guided::Place::Panel(i) => guided::Place::Panel(i.min(stops.len() - 1)),
            overview => overview,
        };
        self.guide.whole_page = false;
        self.guide.pending_stop = None;
        self.guide.overview_since = None;
        self.move_view_to(self.guide.place.view(&stops), now);
    }

    /// Lands on the first or last stop of a page once its panels arrive.
    pub(super) fn resolve_pending_stop(&mut self, now: f64) {
        let Some(target) = self.guide.pending_stop else {
            return;
        };
        let Some(stops) = self.stops_for(self.book.page) else {
            return;
        };
        let pacing = self.settings.guided_pacing;
        let place = match target {
            StopTarget::At(area) => {
                let page = self.book.page;
                let area = self.part_on_page(&pins::Part { page, area });
                let fit = |i: &usize| pins::overlap(&guided::core(&stops[*i]), &area);
                let best = (0..stops.len()).max_by(|a, b| fit(a).total_cmp(&fit(b)));
                let mut best = best.unwrap_or(0);
                // A close-up is a small part of its panel.
                let holds = |i: &usize| {
                    guided::core(&stops[*i]).intersection_area(&area) >= 0.8 * area.area()
                };
                let mut found = fit(&best) >= 0.3;
                if !found && let Some(around) = (0..stops.len()).find(holds) {
                    best = around;
                    found = true;
                }
                self.set_stop(best, now);
                if !found {
                    // What was pinned is not a panel.
                    self.show_whole_page(now);
                }
                return;
            }
            StopTarget::Panel(panel) => guided::Place::Panel(panel),
            StopTarget::Below(part) => {
                let below = |stop: &NormRect| (stop.y0 + stop.y1) * 0.5 > part;
                guided::Place::Panel(stops.iter().position(below).unwrap_or(stops.len() - 1))
            }
            StopTarget::First => guided::Place::first(pacing, &stops),
            StopTarget::Last => guided::Place::last(pacing, &stops),
        };
        self.set_place(place, now);
    }

    /// Whether the page is there, but not where its panels are. Going on would pass over all
    /// of them.
    fn is_finding_panels(&mut self, now: f64) -> bool {
        self.resolve_pending_stop(now);
        self.guide.pending_stop.is_some() && self.comic.textures.contains_key(&self.book.page)
    }

    pub(super) fn guided_next(&mut self, now: f64) {
        if self.is_finding_panels(now) {
            return;
        }
        let next = self
            .stops_for(self.book.page)
            .filter(|_| self.guide.pending_stop.is_none())
            .and_then(|stops| self.guide.place.next(self.settings.guided_pacing, &stops));
        if let Some(place) = next {
            self.set_place(place, now);
        } else if self.book.page + 1 < self.book.pages {
            self.go_to_page(self.book.page + 1);
        } else {
            self.comic.past_the_end = self.guide.pending_stop.is_none();
        }
    }

    pub(super) fn guided_prev(&mut self, now: f64) {
        if self.is_finding_panels(now) {
            return;
        }
        let previous = self
            .stops_for(self.book.page)
            .filter(|_| self.guide.pending_stop.is_none())
            .and_then(|stops| {
                self.guide
                    .place
                    .previous(self.settings.guided_pacing, &stops)
            });
        if let Some(place) = previous {
            self.set_place(place, now);
        } else if self.book.page > 0 {
            self.go_to_page(self.book.page - 1);
            self.guide.pending_stop = Some(StopTarget::Last);
        }
    }

    /// Moves on from an overview of the timed pacing once it has been seen for long enough.
    /// Looking closer, or doing something else with the page, keeps it there.
    pub(super) fn pace_overview(&mut self, ctx: &egui::Context, now: f64) {
        let Some(seconds) = self.guide.place.seconds_shown(self.settings.guided_pacing) else {
            return;
        };
        let last_page = self.book.page + 1 >= self.book.pages;
        if self.guide.pending_stop.is_some()
            || (last_page && self.guide.place == guided::Place::Closing)
        {
            return;
        }
        let busy = self.guide.whole_page
            || self.view.is_moving(now)
            || self.camera.zoom != 1.0
            || self.camera.pan != egui::Vec2::ZERO
            || self.dialog_open()
            || self.pick.is_on()
            || (self.comic.picks.xray_popup.is_some() && !self.settings.windows.xray.own);
        if busy {
            self.guide.overview_since = None;
            return;
        }
        let left = *self.guide.overview_since.get_or_insert(now) + seconds - now;
        if left <= 0.0 {
            self.guide.overview_since = None;
            self.guided_next(now);
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
    }

    /// Jumps to a stop picked on the panel map, entering the guided view if needed.
    pub(super) fn pick_stop(&mut self, page: usize, index: usize, now: f64) {
        self.enter_guided();
        if page != self.book.page {
            self.jump_to_page(page);
        }
        self.set_stop(index, now);
    }

    /// Shows all of the current page. The guided view stays on: turning on from here
    /// continues with the panel after (or before) the last one read.
    pub(super) fn show_whole_page(&mut self, now: f64) {
        if self.guide.on {
            self.guide.pending_stop = None;
            self.guide.whole_page = true;
            self.move_view_to(NormRect::FULL, now);
        } else {
            self.reset_view();
        }
    }

    /// The guided view: the current panel, the rest of the page dimmed, and clicks that go
    /// from panel to panel.
    pub(super) fn draw_guided_page(
        &mut self,
        ui: &egui::Ui,
        canvas: &Canvas,
        response: &egui::Response,
        pointer: &Pointer,
        pop_clicked: bool,
        drawn: &mut Drawn,
    ) {
        let Canvas {
            painter,
            rect,
            now,
            zoom,
            pan,
            ..
        } = *canvas;
        self.resolve_pending_stop(now);
        self.watch_progress();
        if let Some(tex) = self.comic.textures.get(&self.book.page) {
            let view = self.view.at(now);
            let quarters = self.quarters(self.book.page);
            let size = comfort::turned_size(tex.size_vec2(), quarters);
            let fitted = guided::page_rect_for_view(view, size, rect);
            let page_rect = egui::Rect::from_center_size(
                rect.center() + (fitted.center() - rect.center()) * zoom + pan,
                fitted.size() * zoom,
            );
            comfort::draw_page(painter, tex, page_rect, quarters);
            let plain = quarters == 0;
            if self.overlays.translation && plain {
                // Before the dimming, so balloons of other panels fade with them.
                self.draw_translation_overlay(ui, painter, &[(self.book.page, page_rect)]);
            }
            if plain {
                self.shift_layers(painter, self.book.page, page_rect, now);
            }
            self.cover_unread(painter, self.book.page, page_rect, None);
            if self.view.is_moving(now) {
                ui.ctx().request_repaint();
            } else {
                let lit = match (self.guide.place, self.stops_for(self.book.page)) {
                    (guided::Place::Panel(i), Some(stops)) if stops.get(i) == Some(&view) => {
                        guided::lit(&stops, i)
                    }
                    _ => view,
                };
                let place = lit.on_screen(page_rect);
                dim_outside(painter, rect, place);
                self.guide.lit = Some(place);
                self.draw_ghost(painter, rect, page_rect, place, now);
                self.draw_next_arrow(painter, rect, page_rect, place, now);
            }
            drawn.push(self.book.page, page_rect, quarters);
            if self.pick.is_on() || pop_clicked {
                // Clicks ask about (or cut out) the picture instead of turning panels.
            } else if response.clicked() {
                self.guided_next(now);
            } else if pointer.back_clicked {
                self.guided_prev(now);
            }
            self.pace_overview(ui.ctx(), now);
        } else {
            draw_loading(painter, rect);
        }
    }
}
