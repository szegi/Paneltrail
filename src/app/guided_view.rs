// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The guided view: going from panel to panel, and the pacing of its stops.

use super::{CbzApp, SpreadMode, StopTarget};
use crate::geometry::NormRect;
use crate::guided;
use crate::pins;

impl CbzApp {
    // ---- Guided view -------------------------------------------------------------------

    pub(super) fn toggle_guided(&mut self) {
        if self.guided {
            self.exit_guided();
        } else {
            self.enter_guided();
        }
    }

    pub(super) fn enter_guided(&mut self) {
        if self.guided {
            return;
        }
        self.guided = true;
        if matches!(self.spread_mode, SpreadMode::Double | SpreadMode::Scroll) {
            self.spread_before_guided = Some(self.spread_mode);
            self.spread_mode = SpreadMode::Single;
        }
        self.guided_place = guided::Place::Panel(0);
        self.whole_page = false;
        self.pending_stop = Some(StopTarget::First);
        self.view_from = NormRect::FULL;
        self.view_to = NormRect::FULL;
        self.reset_view();
    }

    pub(super) fn exit_guided(&mut self) {
        self.guided = false;
        if let Some(mode) = self.spread_before_guided.take() {
            self.spread_mode = mode;
            self.current_page = self.normalize_page(self.current_page);
        }
        self.reset_view();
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
        let stops = guided::stops(panels, self.rtl_mode);
        if !self.settings.guided_pacing.has_overview() || !self.settings.regroup_panels {
            return Some(stops);
        }
        // Needs the page's shape, so it has to be loaded.
        let size = self.comic.textures.get(&page)?.size_vec2();
        Some(guided::regrouped(&stops, size.x / size.y.max(1.0)))
    }

    pub(super) fn animated_view(&self, now: f64) -> NormRect {
        let t = ((now - self.view_anim_start) as f32 / guided::TRANSITION_SECONDS).clamp(0.0, 1.0);
        self.view_from.lerp(&self.view_to, guided::ease(t))
    }

    pub(super) fn is_animating(&self, now: f64) -> bool {
        (now - self.view_anim_start) < f64::from(guided::TRANSITION_SECONDS)
            && self.view_from != self.view_to
    }

    fn move_view_to(&mut self, target: NormRect, now: f64) {
        self.view_from = self.animated_view(now);
        self.view_to = target;
        self.view_anim_start = now;
        self.reset_view();
    }

    fn set_stop(&mut self, index: usize, now: f64) {
        self.set_place(guided::Place::Panel(index), now);
    }

    fn set_place(&mut self, place: guided::Place, now: f64) {
        let Some(stops) = self.stops_for(self.current_page) else {
            return;
        };
        self.guided_place = match place {
            guided::Place::Panel(i) => guided::Place::Panel(i.min(stops.len() - 1)),
            overview => overview,
        };
        self.whole_page = false;
        self.pending_stop = None;
        self.overview_since = None;
        self.move_view_to(self.guided_place.view(&stops), now);
    }

    /// Lands on the first or last stop of a page once its panels arrive.
    pub(super) fn resolve_pending_stop(&mut self, now: f64) {
        let Some(target) = self.pending_stop else {
            return;
        };
        let Some(stops) = self.stops_for(self.current_page) else {
            return;
        };
        let pacing = self.settings.guided_pacing;
        let place = match target {
            StopTarget::At(area) => {
                let page = self.current_page;
                let area = self.part_on_page(&pins::Part { page, area });
                let fit = |i: &usize| pins::overlap(&guided::core(&stops[*i]), &area);
                let best = (0..stops.len()).max_by(|a, b| fit(a).total_cmp(&fit(b)));
                let best = best.unwrap_or(0);
                self.set_stop(best, now);
                if fit(&best) < 0.3 {
                    // What was pinned is not a panel.
                    self.show_whole_page(now);
                }
                return;
            }
            StopTarget::Panel(panel) => guided::Place::Panel(panel),
            StopTarget::First => guided::Place::first(pacing, &stops),
            StopTarget::Last => guided::Place::last(pacing, &stops),
        };
        self.set_place(place, now);
    }

    pub(super) fn guided_next(&mut self, now: f64) {
        let next = self
            .stops_for(self.current_page)
            .filter(|_| self.pending_stop.is_none())
            .and_then(|stops| self.guided_place.next(self.settings.guided_pacing, &stops));
        if let Some(place) = next {
            self.set_place(place, now);
        } else if self.current_page + 1 < self.total_pages {
            self.go_to_page(self.current_page + 1);
        }
    }

    pub(super) fn guided_prev(&mut self, now: f64) {
        let previous = self
            .stops_for(self.current_page)
            .filter(|_| self.pending_stop.is_none())
            .and_then(|stops| {
                self.guided_place
                    .previous(self.settings.guided_pacing, &stops)
            });
        if let Some(place) = previous {
            self.set_place(place, now);
        } else if self.current_page > 0 {
            self.go_to_page(self.current_page - 1);
            self.pending_stop = Some(StopTarget::Last);
        }
    }

    /// Moves on from an overview of the timed pacing once it has been seen for long enough.
    /// Looking closer, or doing something else with the page, keeps it there.
    pub(super) fn pace_overview(&mut self, ctx: &egui::Context, now: f64) {
        let Some(seconds) = self.guided_place.seconds_shown(self.settings.guided_pacing) else {
            return;
        };
        let last_page = self.current_page + 1 >= self.total_pages;
        if self.pending_stop.is_some() || (last_page && self.guided_place == guided::Place::Closing)
        {
            return;
        }
        let busy = self.whole_page
            || self.is_animating(now)
            || self.zoom != 1.0
            || self.pan != egui::Vec2::ZERO
            || self.dialog_open()
            || self.picking()
            || (self.comic.picks.xray_popup.is_some() && !self.settings.windows.xray.own);
        if busy {
            self.overview_since = None;
            return;
        }
        let left = *self.overview_since.get_or_insert(now) + seconds - now;
        if left <= 0.0 {
            self.overview_since = None;
            self.guided_next(now);
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
    }

    /// Jumps to a stop picked on the panel map, entering the guided view if needed.
    pub(super) fn pick_stop(&mut self, page: usize, index: usize, now: f64) {
        self.enter_guided();
        if page != self.current_page {
            self.jump_to_page(page);
        }
        self.set_stop(index, now);
    }

    /// Shows all of the current page. The guided view stays on: turning on from here
    /// continues with the panel after (or before) the last one read.
    pub(super) fn show_whole_page(&mut self, now: f64) {
        if self.guided {
            self.pending_stop = None;
            self.whole_page = true;
            self.move_view_to(NormRect::FULL, now);
        } else {
            self.reset_view();
        }
    }
}
