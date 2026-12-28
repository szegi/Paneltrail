// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The spoiler cover over panels not read yet, the ghost of the next panel and the depth effect.

use super::CbzApp;
use super::drawing::to_page;
use crate::analysis::{Downloadable, PageIndex};
use crate::comfort;
use crate::fog;
use crate::geometry::NormRect;
use crate::ghost;
use crate::guided;
use crate::parallax;
use crate::shelf;

/// A point on screen in coordinates of the page drawn at `page_rect`.
/// What a page was cut into regions for.
#[derive(PartialEq)]
pub(super) struct RegionsCut {
    panels: Vec<NormRect>,
    /// With the bleed guard, the balloons found on the page.
    balloons: Option<Vec<NormRect>>,
}

impl CbzApp {
    // ---- Spoiler cover and depth -------------------------------------------------------

    /// The visible pages with their number of panels, as far as that is known.
    pub(super) fn panels_on_screen(&self) -> Vec<(usize, Option<usize>)> {
        self.visible_pages()
            .into_iter()
            .map(|page| {
                let panels = if self.comic.page_errors.contains_key(&page) {
                    Some(0)
                } else {
                    self.stops_for(page).map(|stops| stops.len())
                };
                (page, panels)
            })
            .collect()
    }

    /// Keeps track of what has been read, also while nothing is covered.
    pub(super) fn watch_progress(&mut self) {
        if self.book.pages == 0 {
            return;
        }
        let page = self.book.page;
        if self.covering() && !self.cover_on {
            // Switched on just now: what comes next is to be hidden, even if it was opened
            // some time before.
            self.comic.progress = fog::Progress::new(page);
            self.comic.picks.scratches.clear();
        }
        self.cover_on = self.covering();
        self.comic.progress.visit(page, self.step_size());
        if !self.guide.on {
            // With the wiping, the first panel is a surprise as well.
            let free = !(self.covering() && self.settings.cover_scratch);
            self.comic.progress.note(page, usize::from(free));
        } else if self.guide.pending_stop.is_none() {
            match self.guide.place {
                guided::Place::Opening => {}
                guided::Place::Panel(i) => self.comic.progress.note(page, i + 1),
                guided::Place::Closing => self.comic.progress.note(page, usize::MAX),
            }
        }
    }

    /// Shows the next panel of the page faintly beside the one at `view`. Not the first one of
    /// the next page, which may be meant as a surprise.
    pub(super) fn draw_ghost(
        &self,
        painter: &egui::Painter,
        canvas: egui::Rect,
        page_rect: egui::Rect,
        view: egui::Rect,
        now: f64,
    ) {
        if !self.settings.ghost_panel || self.covering() || self.guide.whole_page {
            return;
        }
        let guided::Place::Panel(panel) = self.guide.place else {
            return;
        };
        let (Some(stops), Some(texture)) = (
            self.stops_for(self.book.page),
            self.comic.textures.get(&self.book.page),
        ) else {
            return;
        };
        let Some(&next) = stops.get(panel + 1) else {
            return;
        };
        let Some(spot) = ghost::spot(view, page_rect, next, canvas, self.direction.rtl()) else {
            return;
        };
        let since = now - self.view.start - f64::from(guided::TRANSITION_SECONDS);
        let shown = (since / ghost::FADE_SECONDS).clamp(0.0, 1.0) as f32;
        if shown < 1.0 {
            painter.ctx().request_repaint();
        }
        self.effects.ghost.apply(
            painter,
            spot,
            texture,
            self.settings.ghost_strength,
            guided::ease(shown),
        );
    }

    /// An arrow towards the next panel, where that is not the one beside or below.
    pub(super) fn draw_next_arrow(
        &self,
        painter: &egui::Painter,
        canvas: egui::Rect,
        page_rect: egui::Rect,
        view: egui::Rect,
        now: f64,
    ) {
        if !self.settings.comfort.next_arrow || self.guide.whole_page {
            return;
        }
        let (guided::Place::Panel(panel), Some(stops)) =
            (self.guide.place, self.stops_for(self.book.page))
        else {
            return;
        };
        if !comfort::is_unusual(&stops, panel, self.direction.rtl()) {
            return;
        }
        let next = guided::core(&stops[panel + 1]).on_screen(page_rect);
        let since = now - self.view.start - f64::from(guided::TRANSITION_SECONDS);
        let shown = (since / ghost::FADE_SECONDS).clamp(0.0, 1.0) as f32;
        if shown < 1.0 {
            painter.ctx().request_repaint();
        }
        comfort::draw_arrow(painter, canvas, view, next.center(), guided::ease(shown));
    }

    /// Whether the spoiler cover is at work. In the scroll view nothing comes into sight
    /// before you scroll to it, so there is nothing to hide there.
    pub(super) fn covering(&self) -> bool {
        self.settings.cover_unread && !self.in_strip()
    }

    /// Covers the panels of a page that were not read yet.
    pub(super) fn cover_unread(
        &self,
        painter: &egui::Painter,
        page: usize,
        page_rect: egui::Rect,
        light: Option<egui::Pos2>,
    ) {
        if !self.covering() {
            return;
        }
        let ctx = painter.ctx();
        let scratches = self
            .comic
            .picks
            .scratches
            .get(&(page, self.settings.detector));
        let seconds = if self.settings.cover_dissolve {
            fog::DISSOLVE_SECONDS
        } else {
            fog::FADE_SECONDS
        };
        let fade = |panel: usize, covered: bool| {
            let id = egui::Id::unique(("cover", self.book.generation, page, panel));
            ctx.animate_bool_with_time(id, covered, seconds)
        };
        let panels: Vec<(NormRect, f32)> = match self.stops_for(page) {
            Some(stops) => {
                let clear = self.comic.progress.clear(page, stops.len());
                let wiped = |i: usize| scratches.is_some_and(|s| s.is_open(i));
                // Without their padding, so that no edge of a covered panel stays clear.
                let panels = stops.iter().map(guided::core).enumerate();
                let covered = |i: usize| i >= clear && !wiped(i);
                panels.map(|(i, r)| (r, fade(i, covered(i)))).collect()
            }
            // Until the panels are found, any of the page may be a spoiler.
            None if self.comic.progress.clear(page, 1) == 0
                || page >= self.comic.progress.reached() =>
            {
                for panel in 0..fog::MOST_PANELS {
                    fade(panel, true);
                }
                vec![(NormRect::FULL, 1.0)]
            }
            None => return,
        };
        let plain = self.quarters(page) == 0;
        let next = self
            .settings
            .cover_pulse
            .then(|| self.comic.progress.next(&self.panels_on_screen()))
            .flatten()
            .filter(|(at, _)| *at == page && plain)
            .map(|(_, panel)| {
                // A slow pulse needs no more than a few frames a second.
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
                (panel, fog::pulse(ctx.input(|i| i.time)))
            });
        let paper = self
            .comic
            .analysis
            .regions
            .get(&page)
            .filter(|_| self.settings.cover_fit_shape && plain)
            .map(|(.., texture)| texture.id());
        let look = fog::Look {
            style: self.settings.cover_style,
            dissolve: self.settings.cover_dissolve,
            next,
            light: light.filter(|_| plain),
            scratches: scratches
                .filter(|_| plain)
                .and_then(fog::Scratches::texture),
            paper,
            ..fog::Look::new(self.settings.cover, self.settings.cover_strength)
        };
        self.effects.fog.apply(painter, page_rect, &panels, look);
    }

    /// Whether dragging over the pages wipes the cover off.
    pub(super) fn can_wipe(&self) -> bool {
        self.covering()
            && self.settings.cover_scratch
            && !self.guide.on
            && !self.pick.is_on()
            && !self.overview.is_open()
            && self.book.pages > 0
            && self.visible_pages().into_iter().any(|page| {
                // The wiping does not know about turned pages.
                self.quarters(page) == 0
                    && self.stops_for(page).is_none_or(|stops| {
                        let scratches = self
                            .comic
                            .picks
                            .scratches
                            .get(&(page, self.settings.detector));
                        let open = |i: usize| scratches.is_some_and(|s| s.is_open(i));
                        (self.comic.progress.clear(page, stops.len())..stops.len())
                            .any(|i| !open(i))
                    })
            })
    }

    /// Wipes the cover off along the way of the pointer. A panel opens once most of it is clear.
    pub(super) fn wipe(
        &mut self,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
    ) {
        let kind = self.settings.detector;
        // Two fingers zoom.
        let fingers = response.ctx.multi_touch().is_some();
        if let (Some(from), Some(to)) = (self.comic.picks.wiping, response.interact_pointer_pos())
            && !fingers
        {
            self.comic.picks.wiping = Some(to);
            for &(page, rect) in drawn {
                if !rect.expand(fog::FINGER).contains(to) && !rect.contains(from) {
                    continue;
                }
                let panels: Option<Vec<NormRect>> = self
                    .stops_for(page)
                    .map(|stops| stops.iter().map(guided::core).collect());
                let scratches = self
                    .comic
                    .picks
                    .scratches
                    .entry((page, kind))
                    .or_insert_with(|| fog::Scratches::new(rect.aspect_ratio()));
                let radius = fog::FINGER / rect.width().max(1.0);
                scratches.rub(to_page(from, rect), to_page(to, rect), radius);
                if let Some(panels) = panels {
                    scratches.open_wiped(&panels);
                }
                scratches.upload(&response.ctx, page);
            }
        } else if self.comic.picks.wiping.is_some() {
            self.comic.picks.wiping = None;
        }
        // Panels opened this way count as read once all before them are.
        for &(page, _) in drawn {
            let (Some(stops), Some(scratches)) = (
                self.stops_for(page),
                self.comic.picks.scratches.get(&(page, kind)),
            ) else {
                continue;
            };
            let mut clear = self.comic.progress.clear(page, stops.len());
            while clear < stops.len() && scratches.is_open(clear) {
                clear += 1;
                self.comic.progress.note(page, clear);
            }
        }
        if let Some(pointer) = response.hover_pos().or(self.comic.picks.wiping)
            && self.can_wipe()
            && drawn.iter().any(|(_, rect)| rect.contains(pointer))
        {
            let ring = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(150));
            painter.circle_stroke(pointer, fog::FINGER, ring);
        }
    }

    /// Asks for the paper around the panels of the pages in view and the next one.
    pub(super) fn request_paper(&mut self, wanted: &[usize]) {
        let near = self.book.page.saturating_sub(shelf::PAGES_BEHIND)
            ..=self.book.page + shelf::PAGES_AHEAD;
        self.comic
            .analysis
            .paper
            .retain(|page, _| near.contains(page));
        self.comic
            .analysis
            .paper_requested
            .retain(|page| near.contains(page));
        self.comic
            .analysis
            .regions
            .retain(|page, _| near.contains(page));
        for &page in wanted {
            if self.comic.analysis.paper_requested.insert(page) {
                self.analyzer
                    .paper(self.book.generation, PageIndex::new(page));
            }
        }
    }

    /// Cuts the visible pages along their paper, for the panels found on them.
    pub(super) fn cut_along_paper(&mut self, ctx: &egui::Context) {
        if !self.covering() || !self.settings.cover_fit_shape {
            return;
        }
        for page in self.visible_pages() {
            let (Some(Some(map)), Some(stops)) =
                (self.comic.analysis.paper.get(&page), self.stops_for(page))
            else {
                continue;
            };
            let panels: Vec<NormRect> = stops.iter().map(guided::core).collect();
            let balloons = self.settings.cover_bleed_guard.then(|| {
                match self.comic.analysis.balloon_boxes.get(&page) {
                    Some(Ok(balloons)) => balloons.clone(),
                    _ => Vec::new(),
                }
            });
            let cut = RegionsCut { panels, balloons };
            if self.quarters(page) != 0
                || self
                    .comic
                    .analysis
                    .regions
                    .get(&page)
                    .is_some_and(|(was, ..)| *was == cut)
            {
                continue;
            }
            let regions = map.regions(&cut.panels, cut.balloons.as_deref());
            let name = format!("regions_{page}");
            let texture = ctx.load_texture(name, regions.picture(), egui::TextureOptions::LINEAR);
            self.comic
                .analysis
                .regions
                .insert(page, (cut, regions, texture));
        }
    }

    /// The panel at a point of a page, by its drawn shape where that is known; `None` on the
    /// paper between panels.
    pub(super) fn panel_at(
        &self,
        page: usize,
        panels: &[NormRect],
        x: f32,
        y: f32,
    ) -> Option<usize> {
        let regions = self
            .comic
            .analysis
            .regions
            .get(&page)
            .filter(|(cut, ..)| self.settings.cover_fit_shape && cut.panels == panels);
        match regions.map(|(_, regions, _)| regions.at(x, y)) {
            Some(fog::Region::Paper) => None,
            Some(fog::Region::Panel(panel)) => Some(panel),
            _ => fog::panel_at(panels, x, y),
        }
    }

    /// Where the flashlight shines: the pointer, while it is over a page whose cover it can
    /// lift.
    pub(super) fn flashlight(&self, ctx: &egui::Context, over: egui::Rect) -> Option<egui::Pos2> {
        if !self.covering()
            || !self.settings.cover_flashlight
            || self.guide.on
            || self.pick.is_on()
            || self.overview.is_open()
            || self.dialog_open()
        {
            return None;
        }
        ctx.pointer_hover_pos().filter(|at| over.contains(*at))
    }

    /// With the flashlight, a click on a covered panel opens the whole panel. Whether it did.
    pub(super) fn reveal_clicked(
        &mut self,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
    ) -> bool {
        if !self.settings.cover_flashlight || !response.clicked() {
            return false;
        }
        let Some(at) = response.interact_pointer_pos() else {
            return false;
        };
        let Some(&(page, rect)) = drawn.iter().find(|(_, rect)| rect.contains(at)) else {
            return false;
        };
        let (x, y) = to_page(at, rect);
        let Some(stops) = self.stops_for(page) else {
            return false;
        };
        let panels: Vec<NormRect> = stops.iter().map(guided::core).collect();
        let Some(panel) = self.panel_at(page, &panels, x, y) else {
            return false;
        };
        let wiped = self
            .comic
            .picks
            .scratches
            .get(&(page, self.settings.detector))
            .is_some_and(|s| s.is_open(panel));
        if panel < self.comic.progress.clear(page, panels.len()) || wiped {
            return false;
        }
        self.comic
            .picks
            .scratches
            .entry((page, self.settings.detector))
            .or_insert_with(|| fog::Scratches::new(rect.aspect_ratio()))
            .open(panel);
        // Counts as read once all before it are.
        let mut clear = self.comic.progress.clear(page, panels.len());
        let scratches = &self.comic.picks.scratches[&(page, self.settings.detector)];
        while clear < panels.len() && scratches.is_open(clear) {
            clear += 1;
            self.comic.progress.note(page, clear);
        }
        true
    }

    /// Asks for the depth of one page at a time: the visible ones, then the next.
    pub(super) fn request_depth(&mut self, wanted: &[usize]) {
        let kind = self.settings.detector;
        let near = self.book.page.saturating_sub(shelf::PAGES_BEHIND)
            ..=self.book.page + shelf::PAGES_AHEAD;
        self.comic
            .analysis
            .depths
            .retain(|(page, k), _| *k == kind && near.contains(page));
        if self.comic.analysis.depth_pending.is_some() || !Downloadable::DepthModel.is_installed() {
            return;
        }
        for &page in wanted {
            if self.comic.analysis.depths.contains_key(&(page, kind)) {
                continue;
            }
            let Some(found) = self.comic.analysis.panels.get(&(page, kind)) else {
                return;
            };
            let panels = found.as_deref().unwrap_or_default();
            let panels = guided::stops(panels, self.direction.rtl());
            self.comic.analysis.depth_pending = Some((page, kind));
            self.analyzer
                .depth(self.book.generation, PageIndex::new(page), kind, panels);
            return;
        }
    }

    /// Shifts the layers of a page that has just been drawn, and lays the foil over it.
    pub(super) fn shift_layers(
        &self,
        painter: &egui::Painter,
        page: usize,
        page_rect: egui::Rect,
        now: f64,
    ) {
        if !self.settings.depth_effect {
            return;
        }
        let key = (page, self.settings.detector);
        let Some(Ok((depth, since))) = self.comic.analysis.depths.get(&key) else {
            return;
        };
        let started = ((now - since) / parallax::START_SECONDS).clamp(0.0, 1.0) as f32;
        if started < 1.0 {
            painter.ctx().request_repaint();
        }
        let strength = self.settings.depth_strength * guided::ease(started);
        if self.settings.is_shifted() {
            self.effects
                .parallax
                .apply(painter, page_rect, depth, &self.effects.sway, strength);
        }
        if self.settings.depth_foil {
            let strength = self.settings.foil_strength * guided::ease(started);
            self.effects
                .foil
                .apply(painter, page_rect, depth, &self.effects.sway, strength);
        }
    }
}
