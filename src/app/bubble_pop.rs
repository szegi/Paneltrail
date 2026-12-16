// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Bubble Pop: balloons that open one at a time.

use super::CbzApp;
use super::drawing::around;
use crate::fog;
use crate::geometry::NormRect;
use crate::guided;
use crate::pop;

impl CbzApp {
    /// Whether a place on a page lies under the spoiler cover.
    fn is_covered(&self, page: usize, place: &NormRect) -> bool {
        if !self.covering() {
            return false;
        }
        let Some(stops) = self.stops_for(page) else {
            return page >= self.comic.progress.reached();
        };
        let panels: Vec<NormRect> = stops.iter().map(guided::core).collect();
        let (x, y) = place.center();
        let scratches = self
            .comic
            .picks
            .scratches
            .get(&(page, self.settings.detector));
        fog::panel_at(&panels, x, y).is_some_and(|panel| {
            panel >= self.comic.progress.clear(page, panels.len())
                && !scratches.is_some_and(|s| s.is_open(panel))
        })
    }

    /// Whether a click on the page was about a balloon to enlarge.
    pub(super) fn pop_clicked(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        if !self.settings.bubble_pop || self.pick.is_on() || !response.clicked() {
            return false;
        }
        let touch = ui.input(|i| {
            let touches = |e: &egui::Event| matches!(e, egui::Event::Touch { .. });
            i.any_touches() || i.events.iter().any(touches)
        });
        let pos = response.interact_pointer_pos();
        pos.is_some_and(|pos| {
            self.comic
                .picks
                .pops
                .take_click(pos, touch, self.settings.pop_trigger)
        })
    }

    /// Draws the speech balloon the reader points at enlarged over the page.
    pub(super) fn draw_bubble_pop(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        now: f64,
    ) {
        if !self.settings.bubble_pop || self.pick.is_on() || self.dialog_open() {
            self.comic.picks.pops.clear();
            return;
        }
        if self.guide.on && self.view.is_moving(now) {
            self.comic.picks.pops.pause();
            return;
        }
        let canvas = response.rect;
        let mut targets = Vec::new();
        for &(page, page_rect) in drawn {
            let Some(Ok(balloons)) = self.comic.analysis.balloon_boxes.get(&page) else {
                continue;
            };
            let cut = self.comic.analysis.cut_balloons.get(&page);
            for (i, &found) in balloons.iter().enumerate() {
                let exact = cut.and_then(|c| c.get(i)?.as_ref());
                let area = exact.map_or(found, |(_, area)| *area);
                let mut so_far = targets.iter();
                if so_far.any(|t: &pop::Target| t.key.0 == page && t.area == area) {
                    continue; // Joined with one before it, and cut out together.
                }
                let (x, y) = area.center();
                // In the guided view only those of the panel being read.
                if (self.guide.on && !self.view.to.contains_point(x, y))
                    || self.is_covered(page, &area)
                {
                    continue;
                }
                let zoom = self.settings.pop_zoom;
                targets.extend(pop::Target::new((page, i), area, page_rect, zoom, canvas));
            }
        }
        if let Some(step) = self.comic.picks.pops.step(now) {
            self.step_to_balloon(ui.ctx(), step, &targets, drawn, canvas, now);
        }
        let pointer = response.hover_pos().filter(|_| !response.dragged());
        let trigger = self.settings.pop_trigger;
        let popped = self
            .comic
            .picks
            .pops
            .update(ui.ctx(), targets, pointer, trigger);
        let pages = drawn.iter().map(|&(_, r)| r).reduce(|a, b| a.union(b));
        for balloon in popped {
            let (page, i) = balloon.key;
            let Some(texture) = self.comic.textures.get(&page) else {
                continue;
            };
            let cut = self.comic.analysis.cut_balloons.get(&page);
            let cut = cut.and_then(|c| c.get(i)?.as_ref()).map(|(cut, _)| cut);
            pop::draw(painter, &balloon, cut, texture);
            if self.overlays.translation {
                let key = (page, self.settings.translation.fingerprint());
                self.write_translation(painter, &key, balloon.page, 6.0, Some(&balloon.area));
            }
            // The pages are filtered as a whole afterwards; this is for what sticks out.
            if let Some(pages) = pages {
                for part in around(balloon.rect, pages) {
                    self.filter_colors(painter, part);
                }
            }
        }
    }

    /// Goes on to the next balloon or the one before, over to another page (or panel) where
    /// this one has no more.
    fn step_to_balloon(
        &mut self,
        ctx: &egui::Context,
        step: pop::Step,
        targets: &[pop::Target],
        drawn: &[(usize, egui::Rect)],
        canvas: egui::Rect,
        now: f64,
    ) {
        ctx.request_repaint();
        let known =
            |(page, _): &(usize, egui::Rect)| self.comic.analysis.balloon_boxes.contains_key(page);
        if drawn.is_empty() || !drawn.iter().all(known) {
            return; // They are still being looked for.
        }
        let mut pages: Vec<usize> = drawn.iter().map(|(page, _)| *page).collect();
        pages.sort_unstable();
        let mut in_order = Vec::new();
        for page in pages {
            let here: Vec<&pop::Target> = targets.iter().filter(|t| t.key.0 == page).collect();
            let areas: Vec<NormRect> = here.iter().map(|t| t.area).collect();
            let panels = self
                .comic
                .analysis
                .panels
                .get(&(page, self.settings.detector));
            let panels = panels.and_then(|p| p.as_deref().ok()).unwrap_or_default();
            let order = pop::reading_order(&areas, panels, self.direction.rtl());
            in_order.extend(order.into_iter().map(|i| *here[i]));
        }
        match self.comic.picks.pops.take_step(&in_order) {
            Some(target) if !target.seen => {
                self.camera.bring_to_middle(target.from.center(), canvas)
            }
            Some(_) => {}
            None if step.turned => {}
            None => {
                if step.back {
                    self.backward(now);
                } else {
                    self.forward(now);
                }
                self.comic.picks.pops.step_on(step.back, now);
            }
        }
    }
}
