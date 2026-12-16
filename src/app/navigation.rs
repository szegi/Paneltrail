// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Opening comics and moving through them: turning and jumping to pages, spreads, the scroll view, zoom and full screen.

use super::session::ComicSession;
use super::{CbzApp, MIN_ZOOM, SCROLL_WIDTH, SpreadMode, StopTarget};
use crate::accordion::Accordion;
use crate::comfort;
use crate::fog;
use crate::geometry::NormRect;
use crate::guided;
use crate::identity;
use crate::loader::{Opened, PageId};
use std::path::PathBuf;

impl CbzApp {
    pub(super) fn open_file(&mut self, path: PathBuf) {
        identity::meet(&path);
        let page = self.history.page_of(&path);
        self.open_file_at(path, page);
    }

    pub(super) fn open_file_at(&mut self, path: PathBuf, start_page: usize) {
        if self.current_file.is_some() {
            self.save_state();
        }
        identity::meet(&path);
        self.library.close();
        self.generation = self.generation.wrapping_add(1);
        // What is on screen now stays at hand for going back.
        let visible = self.visible_pages();
        let mut left = std::mem::take(&mut self.comic.textures);
        left.retain(|page, _| visible.contains(page));
        let left = self.current_file.as_deref().map(|path| {
            let comic = path.into();
            let page = self.current_page;
            (PageId { comic, page }, left)
        });
        let (textures, known) = self.shelf.open(&path, left);
        // Everything that belongs to the comic starts afresh.
        self.comic = ComicSession {
            textures,
            progress: fog::Progress::new(self.history.reached_of(&path)),
            ..ComicSession::default()
        };
        self.accordion = Accordion::default();
        self.pins.turn_to(&path);
        self.pin_jump.asked = None;
        self.pin_jump.shown = None;
        self.pin_jump.left_for = None;
        self.jumps = comfort::Jumps::default();
        self.slider.slid_from = None;
        self.slider.wheeled = None;
        self.thumb_menu.close();
        self.overview.clear();
        self.current_file = None;
        self.total_pages = 0;
        self.current_page = 0;
        self.status_msg = Some(format!("Loading {}...", path.display()));
        self.guide.place = guided::Place::Panel(0);
        self.guide.whole_page = false;
        self.guide.pending_stop = Some(StopTarget::First);
        self.view.from = NormRect::FULL;
        self.view.to = NormRect::FULL;
        self.analyzer.open(self.generation, path.clone());
        self.opening = Some((path, start_page));
        if let Some(comic) = known {
            self.show_opened(comic);
        }
    }

    pub(super) fn pick_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Comic Archives", &["cbz", "zip", "cb7", "7z", "cbr", "rar"])
            .pick_file()
        {
            self.open_file(path);
        }
    }

    pub(super) fn step_size(&self) -> usize {
        match self.spread_mode {
            SpreadMode::Single | SpreadMode::Scroll => 1,
            SpreadMode::Double => 2,
        }
    }

    pub(super) fn normalize_page(&self, page: usize) -> usize {
        if self.total_pages == 0 {
            return 0;
        }
        let clamped = page.min(self.total_pages - 1);
        match self.spread_mode {
            SpreadMode::Single | SpreadMode::Scroll => clamped,
            SpreadMode::Double => (clamped / 2) * 2,
        }
    }

    pub(super) fn visible_pages(&self) -> Vec<usize> {
        if self.total_pages == 0 {
            return Vec::new();
        }
        if self.spread_mode == SpreadMode::Scroll && !self.guide.on {
            let mut pages = self.scroll.shown.clone();
            if !pages.contains(&self.current_page) {
                pages.insert(0, self.current_page);
            }
            return pages;
        }
        let mut pages = vec![self.current_page];
        if self.spread_mode == SpreadMode::Double && self.current_page + 1 < self.total_pages {
            pages.push(self.current_page + 1);
        }
        pages
    }

    pub(super) fn toggle_spread_mode(&mut self) {
        self.spread_mode = match self.spread_mode {
            SpreadMode::Single => SpreadMode::Double,
            SpreadMode::Double => SpreadMode::Scroll,
            SpreadMode::Scroll => SpreadMode::Single,
        };
        // Chosen by the reader: it stays for the comics after this one too.
        self.scroll.from_comic = false;
        self.scroll.shown.clear();
        self.current_page = self.normalize_page(self.current_page);
        self.reset_view();
    }

    pub(super) fn go_to_page(&mut self, page: usize) {
        if self.total_pages == 0 {
            return;
        }
        let target = self.normalize_page(page);
        self.comic.past_the_end = false;
        if target != self.current_page {
            self.current_page = target;
            self.reset_view();
            self.guide.place = guided::Place::Panel(0);
            self.guide.whole_page = false;
            self.guide.pending_stop = Some(StopTarget::First);
            self.view.from = NormRect::FULL;
            self.view.to = NormRect::FULL;
        }
    }

    /// Goes to a page the reader picked, and remembers the way back.
    pub(super) fn jump_to_page(&mut self, page: usize) {
        if self.total_pages > 0 && self.normalize_page(page) != self.current_page {
            self.jumps.leave(self.spot());
        }
        self.go_to_page(page);
    }

    /// Where the reader is.
    pub(super) fn spot(&self) -> comfort::Spot {
        let panel = match self.guide.place {
            guided::Place::Panel(i) if self.guide.on && self.guide.pending_stop.is_none() => {
                Some(i)
            }
            _ => None,
        };
        comfort::Spot {
            page: self.current_page,
            panel,
        }
    }

    pub(super) fn jump_back(&mut self, onwards: bool) {
        let here = self.spot();
        let spot = if onwards {
            self.jumps.onwards(here)
        } else {
            self.jumps.back(here)
        };
        let Some(spot) = spot else { return };
        self.go_to_page(spot.page);
        if let Some(panel) = spot.panel.filter(|_| self.guide.on) {
            self.guide.pending_stop = Some(StopTarget::Panel(panel));
        }
    }

    pub(super) fn quarters(&self, page: usize) -> u8 {
        let comic = self.current_file.as_ref();
        let pages = comic.and_then(|comic| self.turned.get(comic));
        pages.and_then(|pages| pages.get(&page)).map_or(0, |q| *q)
    }

    /// Turns the page under the pointer, or else the current one.
    pub(super) fn turn_page(&mut self, ctx: &egui::Context) {
        let Some(comic) = self.current_file.clone().filter(|_| self.total_pages > 0) else {
            return;
        };
        let mut page = self.current_page;
        let pages = self.visible_pages();
        if let (&[first, second], Some(at)) = (&pages[..], ctx.input(|i| i.pointer.hover_pos())) {
            let right = at.x > ctx.content_rect().center().x;
            page = if right != self.rtl_mode {
                second
            } else {
                first
            };
        }
        let quarters = self
            .turned
            .entry(comic)
            .or_default()
            .entry(page)
            .or_default();
        *quarters = (*quarters + 1) % 4;
        self.reset_view();
        if self.guide.on {
            self.guide.place = guided::Place::Panel(0);
            self.guide.whole_page = false;
            self.guide.pending_stop = Some(StopTarget::First);
            self.view.from = NormRect::FULL;
            self.view.to = NormRect::FULL;
        }
    }

    /// One frame of the way to the zoom and place asked for. Another page is there at once.
    pub(super) fn glide(&mut self, ctx: &egui::Context) {
        let pages = self.visible_pages();
        let turns = pages
            .iter()
            .fold(0, |all, page| all * 4 + self.quarters(*page));
        let double = self.spread_mode == SpreadMode::Double;
        let on = Some((self.generation, self.current_page, double, turns));
        if self.camera.glide_on != on || !self.settings.comfort.smooth {
            self.camera.glide_on = on;
            self.camera.glide.jump(self.camera.zoom, self.camera.pan);
            return;
        }
        let seconds = ctx.input(|i| i.stable_dt).min(0.05);
        if self
            .camera
            .glide
            .step(self.camera.zoom, self.camera.pan, seconds)
        {
            ctx.request_repaint();
        }
    }

    pub(super) fn next_page(&mut self) {
        let page = self.current_page;
        self.go_to_page(page.saturating_add(self.step_size()));
        self.comic.past_the_end = self.total_pages > 0 && self.current_page == page;
    }

    fn prev_page(&mut self) {
        self.go_to_page(self.current_page.saturating_sub(self.step_size()));
    }

    pub(super) fn can_navigate_sides(&self) -> (bool, bool) {
        let pacing = self.settings.guided_pacing;
        let stops = self
            .stops_for(self.current_page)
            .filter(|_| self.guide.on)
            .unwrap_or_default();
        let on_page = !stops.is_empty();
        let covered = !self.guide.on
            && self.covering()
            && self.comic.progress.clone().step(&self.panels_on_screen()) == fog::Step::Uncovered;
        let can_prev = self.current_page > 0
            || (on_page && self.guide.place.previous(pacing, &stops).is_some());
        let can_next = covered
            || self.current_page + self.step_size() < self.total_pages
            || (on_page && self.guide.place.next(pacing, &stops).is_some());
        if self.rtl_mode {
            (can_next, can_prev)
        } else {
            (can_prev, can_next)
        }
    }

    pub(super) fn navigate_left(&mut self, now: f64) {
        if self.rtl_mode {
            self.forward(now);
        } else {
            self.backward(now);
        }
    }

    pub(super) fn navigate_right(&mut self, now: f64) {
        if self.rtl_mode {
            self.backward(now);
        } else {
            self.forward(now);
        }
    }

    pub(super) fn reset_view(&mut self) {
        self.camera.zoom = 1.0;
        self.camera.pan = egui::Vec2::ZERO;
        self.scroll.offset = 0.0;
    }

    /// The height a page takes in the scroll view at this width. A page not loaded yet is
    /// taken to be shaped like the nearest one that is.
    pub(super) fn scroll_height(&self, page: usize, width: f32) -> f32 {
        let ratio = |p: usize| {
            self.comic.textures.get(&p).map(|t| {
                let size = t.size_vec2();
                size.y / size.x.max(1.0)
            })
        };
        let guess = (1..8)
            .flat_map(|d| [page.checked_sub(d), Some(page + d)])
            .flatten()
            .find_map(ratio)
            .unwrap_or(1.45);
        width * ratio(page).unwrap_or(guess)
    }

    /// Turns the scroll view on once for a comic whose pages look like slices of one long
    /// strip: tall ones of different heights, or all much taller than wide.
    pub(super) fn look_for_long_strip(&mut self) {
        if self.scroll.checked || self.spread_mode != SpreadMode::Single {
            return;
        }
        let page = self.current_page;
        let sizes: Vec<egui::Vec2> = (page..page + 3)
            .filter_map(|p| self.comic.textures.get(&p).map(|t| t.size_vec2()))
            .collect();
        if sizes.len() < 3.min(self.total_pages.saturating_sub(page)) || sizes.is_empty() {
            return;
        }
        self.scroll.checked = true;
        // Pictures may be scaled to the window here, so their shapes are compared, not sizes.
        let ratios: Vec<f32> = sizes.iter().map(|s| s.y / s.x.max(1.0)).collect();
        let (low, high) = ratios
            .iter()
            .fold((f32::MAX, 0.0f32), |(l, h), r| (l.min(*r), h.max(*r)));
        let uneven = ratios.len() > 1 && high > low * 1.05 && high > 1.5;
        // Manga pages are about 1.4 times as tall as wide; webtoon slices are taller.
        let tall = low > 1.7;
        if uneven || tall {
            self.spread_mode = SpreadMode::Scroll;
            self.scroll.from_comic = true;
            self.scroll.offset = 0.0;
        }
    }

    /// Scrolls the strip by `by` points, moving on to other pages at their edges.
    pub(super) fn scroll_by(&mut self, by: f32, width: f32) {
        self.scroll.offset += by;
        while self.scroll.offset < 0.0 && self.current_page > 0 {
            self.current_page -= 1;
            let height = self.scroll_height(self.current_page, width);
            if !self.comic.textures.contains_key(&self.current_page) {
                self.scroll
                    .guesses
                    .insert(self.current_page, height / width.max(1.0));
            }
            self.scroll.offset += height;
        }
        if self.scroll.offset < 0.0 {
            self.scroll.offset = 0.0;
        }
        loop {
            let height = self.scroll_height(self.current_page, width);
            if self.scroll.offset < height || self.current_page + 1 >= self.total_pages {
                break;
            }
            self.scroll.offset -= height;
            self.current_page += 1;
        }
        // The end of the strip stays at the bottom of the window at most, even when the
        // last pages together are shorter than the window.
        let wanted = self.scroll.offset + self.scroll.view_height;
        let mut rest = 0.0;
        for page in self.current_page..self.total_pages {
            rest += self.scroll_height(page, width);
            if rest >= wanted {
                return;
            }
        }
        self.scroll.offset = rest - self.scroll.view_height;
        while self.scroll.offset < 0.0 && self.current_page > 0 {
            self.current_page -= 1;
            self.scroll.offset += self.scroll_height(self.current_page, width);
        }
        self.scroll.offset = self.scroll.offset.max(0.0);
    }

    /// Width of the strip in the scroll view.
    pub(super) fn scroll_width(&self, area: egui::Rect) -> f32 {
        area.width().min(SCROLL_WIDTH) * self.camera.zoom
    }

    /// Moves the page so that what is drawn at `at` comes to the middle of `rect`, as far as
    /// the edges of the page allow.
    pub(super) fn bring_to_middle(&mut self, at: egui::Pos2, rect: egui::Rect) {
        let off = (at - rect.center() - self.camera.glide.pan()) / self.camera.glide.zoom();
        self.camera.pan = -off * self.camera.zoom;
    }

    pub(super) fn apply_zoom(&mut self, zoom_delta: f32) {
        let scaled = zoom_delta.powf(self.settings.zoom_sensitivity);
        if scaled < 1.0 && self.camera.zoom <= MIN_ZOOM {
            // Even further away there are the other pages.
            self.open_overview = true;
            return;
        }
        self.camera.zoom = (self.camera.zoom * scaled).clamp(MIN_ZOOM, 5.0);
    }

    pub(super) fn is_fullscreen(&self, ctx: &egui::Context) -> bool {
        ctx.input(|i| i.viewport().fullscreen)
            .unwrap_or(self.fullscreen_fallback)
    }

    pub(super) fn set_fullscreen(&mut self, ctx: &egui::Context, fullscreen: bool) {
        self.fullscreen_fallback = fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        let next = !self.is_fullscreen(ctx);
        self.set_fullscreen(ctx, next);
    }

    /// The archive of the comic in `opening` is open.
    pub(super) fn show_opened(&mut self, comic: Opened) {
        let Some((path, page)) = self.opening.take() else {
            return;
        };
        crate::translate::offline::forget_comic_language();
        self.comic.title = comic.info.as_ref().and_then(|info| info.header_label());
        let right_to_left = comic.info.as_ref().is_some_and(|info| info.right_to_left);
        if right_to_left && !self.rtl_mode {
            self.rtl_mode = true;
            self.rtl_from_comic = true;
        } else if !right_to_left && self.rtl_from_comic {
            self.rtl_mode = false;
            self.rtl_from_comic = false;
        }
        let long_strip = comic.info.as_ref().is_some_and(|info| info.long_strip);
        self.scroll.checked = long_strip;
        if long_strip && self.spread_mode != SpreadMode::Scroll {
            self.spread_mode = SpreadMode::Scroll;
            self.scroll.from_comic = true;
        } else if !long_strip && self.scroll.from_comic {
            self.spread_mode = SpreadMode::Single;
            self.scroll.from_comic = false;
        }
        self.scroll.shown.clear();
        self.scroll.guesses.clear();
        self.comic.bookmarks = comic.info.map_or_else(Vec::new, |info| info.bookmarks);
        self.comic
            .bookmarks
            .retain(|(page, _)| *page < comic.total_pages);
        self.new_title = self
            .comic
            .title
            .clone()
            .or_else(|| Some(path.file_name()?.to_string_lossy().into_owned()));
        self.current_file = Some(path);
        self.resume_target = None;
        self.total_pages = comic.total_pages;
        self.current_page = self.normalize_page(page);
        self.status_msg = None;
        self.save_state();
    }

    pub(super) fn open_next_comic(&mut self) {
        if let Some((path, page)) = self.comic.next_comic.clone() {
            self.open_file_at(path, page);
        }
    }

    pub(super) fn forward(&mut self, now: f64) {
        if self.spread_mode == SpreadMode::Scroll && !self.guide.on {
            let width =
                self.scroll_width(egui::Rect::from_min_size(egui::Pos2::ZERO, self.page_area));
            let before = (self.current_page, self.scroll.offset);
            self.scroll_by(self.scroll.view_height * 0.85, width);
            self.comic.past_the_end = before == (self.current_page, self.scroll.offset)
                && self.current_page + 1 >= self.total_pages;
            return;
        }
        if self.guide.on {
            self.guided_next(now);
        } else if !self.covering()
            || self.comic.progress.step(&self.panels_on_screen()) == fog::Step::Turn
        {
            self.next_page();
        }
    }

    pub(super) fn backward(&mut self, now: f64) {
        if self.spread_mode == SpreadMode::Scroll && !self.guide.on {
            let width =
                self.scroll_width(egui::Rect::from_min_size(egui::Pos2::ZERO, self.page_area));
            self.scroll_by(-self.scroll.view_height * 0.85, width);
            return;
        }
        if self.guide.on {
            self.guided_prev(now);
        } else {
            self.prev_page();
        }
    }

    /// Turns to a page, also from the bird's-eye view.
    pub(super) fn turn_to_page(&mut self, page: usize) {
        if self.overview.is_open() {
            self.leave_overview(page);
        } else {
            self.jump_to_page(page);
        }
    }
}
