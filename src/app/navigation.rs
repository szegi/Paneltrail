// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Opening comics and moving through them: turning and jumping to pages, spreads, the scroll view, zoom and full screen.

use super::CbzApp;
use super::arrival::Start;
use super::groups::PinJump;
use super::groups::{Edge, SpreadMode, StopTarget};
use super::session::ComicSession;
use super::strip::{self, Place};
use crate::accordion::Accordion;
use crate::comfort;
use crate::fog;
use crate::guided;
use crate::loader::{Opened, PageId, Stamp};
use crate::pairs::{Pairs, is_wide};
use crate::patient;
use crate::series::order;
use crate::state::ResumeMode;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

pub(super) const MIN_ZOOM: f32 = 0.25;

impl CbzApp {
    /// Goes on with the comic of the last time if its file is there. A drive that takes long to
    /// tell does not hold up the window.
    pub(super) fn look_for_last(&mut self, ctx: &egui::Context, target: (PathBuf, usize)) {
        let (path, repaint) = (target.0.clone(), ctx.clone());
        let answer = patient::ask(move || path.is_file(), move || repaint.request_repaint());
        let soon = answer.recv_timeout(patient::MOMENT);
        let name = target.0.file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        self.book.away = Some(target);
        match soon {
            Ok(there) => self.resume_last(ctx, there),
            Err(_) => {
                self.chrome.status = Some(format!("Looking for {name}..."));
                self.book.looking = Some(answer);
            }
        }
    }

    /// Takes the answer of a slow drive.
    pub(super) fn hear_of_last(&mut self, ctx: &egui::Context) {
        if let Some(Ok(there)) = self.book.looking.as_ref().map(Receiver::try_recv) {
            self.book.looking = None;
            self.chrome.status = None;
            self.resume_last(ctx, there);
        }
    }

    fn resume_last(&mut self, ctx: &egui::Context, there: bool) {
        let Some((path, page)) = self.book.away.take_if(|_| there) else {
            if self.settings.resume_mode == ResumeMode::Auto && !self.library.is_open() {
                self.go_home(ctx);
            }
            return;
        };
        match self.settings.resume_mode {
            // Not while the reader is already choosing something else.
            ResumeMode::Auto if !self.library.is_open() && !self.dialog_open() => {
                self.approach(path, Start::Page(page), None);
            }
            ResumeMode::Auto | ResumeMode::Prompt => self.book.resume_target = Some((path, page)),
            ResumeMode::Off => {}
        }
    }

    /// Opens a comic that is known to be there, see [`Self::approach`].
    pub(super) fn open_file_at(&mut self, path: PathBuf, stamp: &Stamp, start_page: usize) {
        if self.book.path.is_some() {
            self.save_state();
        }
        self.stop_waiting();
        self.incognito.comic = self.incognito.on;
        self.library.close();
        self.book.generation = self.book.generation.next();
        // What is on screen now stays at hand for going back.
        let visible = self.visible_pages();
        let mut left = std::mem::take(&mut self.comic.textures);
        left.retain(|page, _| visible.contains(page));
        let left = self.book.path.as_deref().map(|path| {
            let comic = path.into();
            let page = self.book.page;
            (PageId { comic, page }, left)
        });
        let (textures, known) = self.shelf.open(&path, stamp, left);
        let mut progress = fog::Progress::new(self.history.reached_of(&path));
        if let Some((page, panels)) = self.history.uncovered_of(&path) {
            // Covered again from there, perhaps after it was once read further.
            progress = fog::Progress::new(page);
            progress.note(page, panels);
        }
        // Everything that belongs to the comic starts afresh.
        self.comic = ComicSession {
            textures,
            progress,
            ..ComicSession::default()
        };
        self.accordion = Accordion::default();
        self.pins.turn_to(&path);
        self.pin_jump = PinJump::default();
        self.aids.jumps = comfort::Jumps::default();
        self.slider.forget_comic();
        self.scroll.forget_comic();
        self.pick.forget_comic();
        self.aids.thumb_menu.close();
        self.overview.clear();
        self.book.path = None;
        self.book.failed = None;
        self.book.pages = 0;
        self.book.page = 0;
        self.chrome.status = Some(format!("Loading {}...", path.display()));
        self.guide.restart_at_first_stop();
        self.view.whole_page();
        self.analyzer.open(self.book.generation, path.clone());
        self.book.opening = Some((path, start_page));
        if let Some(comic) = known {
            self.show_opened(comic);
        }
    }

    /// Starts or stops keeping what is read out of the history, the library and the stats.
    pub(super) fn toggle_incognito(&mut self, ctx: &egui::Context) {
        self.incognito.on = !self.incognito.on;
        if self.incognito.on && (self.book.path.is_some() || self.book.opening.is_some()) {
            self.incognito.comic = true;
            self.save_state();
        } else if !self.incognito.on && self.incognito.comic && self.book.path.is_some() {
            self.say_briefly(ctx, "This comic stays incognito until you open it again");
        }
        if self.library.is_open() {
            // Its row of begun comics is made when it opens.
            self.open_library(ctx);
        }
    }

    pub(super) fn pick_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Comics",
                &["cbz", "zip", "cb7", "7z", "cbr", "rar", "pdf", "epub"],
            )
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
        if self.book.pages == 0 {
            return 0;
        }
        let clamped = page.min(self.book.pages - 1);
        match self.spread_mode {
            SpreadMode::Single | SpreadMode::Scroll => clamped,
            SpreadMode::Double => self.comic.pairs.start_of(clamped),
        }
    }

    /// How many pages are on screen, outside the scroll view.
    fn pages_side_by_side(&self) -> usize {
        match self.spread_mode {
            SpreadMode::Single | SpreadMode::Scroll => 1,
            SpreadMode::Double => (self.comic.pairs).pages_at(self.book.page, self.book.pages),
        }
    }

    /// Works out which pages lie side by side as their shapes become known. The page on screen
    /// stays where it is.
    pub(super) fn pair_pages(&mut self) {
        if self.spread_mode != SpreadMode::Double {
            return;
        }
        let comic = &mut self.comic;
        for (page, texture) in &comic.textures {
            let size = texture.size_vec2();
            if is_wide(size.x, size.y) {
                comic.wide.insert(*page);
            }
        }
        if !comic.shapes_known
            && let Some(shapes) = self.overview.shapes(self.book.pages)
        {
            let wide = shapes.filter(|(_, shape)| is_wide(*shape, 1.0));
            comic.wide.extend(wide.map(|(page, _)| page));
            comic.shapes_known = true;
        }
        let none = BTreeSet::new();
        let path = self.book.path.as_ref();
        let moved = path.and_then(|path| self.pairs_moved.get(path));
        let cover_alone = self.settings.comfort.cover_alone;
        comic.pairs = Pairs::new(&comic.wide, moved.unwrap_or(&none), cover_alone);
    }

    /// Moves the pairs by one page from the page on screen on, or back if that was done here.
    pub(super) fn move_pairs(&mut self) {
        let Some(path) = &self.book.path else { return };
        if self.spread_mode != SpreadMode::Double || self.guide.on {
            return;
        }
        let page = self.book.page;
        let two = self.pages_side_by_side() == 2;
        let moved = self.pairs_moved.entry(path.clone()).or_default();
        if !moved.remove(&page) {
            if !two && page > 0 {
                // It stands alone for its width, or is the last one.
                return;
            }
            moved.insert(page);
        }
        self.pair_pages();
        self.reset_view();
    }

    /// Whether the pages are read as one strip to scroll: the scroll view, outside the guided
    /// view, which goes from panel to panel in any layout.
    pub(super) fn in_strip(&self) -> bool {
        self.spread_mode == SpreadMode::Scroll && !self.guide.on
    }

    pub(super) fn visible_pages(&self) -> Vec<usize> {
        if self.book.pages == 0 {
            return Vec::new();
        }
        if self.in_strip() {
            let mut pages = self.scroll.shown.clone();
            if !pages.contains(&self.book.page) {
                pages.insert(0, self.book.page);
            }
            return pages;
        }
        (self.book.page..self.book.page + self.pages_side_by_side()).collect()
    }

    pub(super) fn show_layout(&mut self, layout: SpreadMode) {
        if self.in_strip() {
            let (page, part) = (self.book.page, self.part_of_page());
            let shown = self.page_in_view();
            self.book.page = shown;
            self.scroll.left = Some((page, part, shown));
        }
        self.spread_mode = layout;
        self.keep_layout();
        self.scroll.shown.clear();
        self.pair_pages();
        self.book.page = self.normalize_page(self.book.page);
        self.see_new_page();
        self.camera.zoom = 1.0;
        if self.spread_mode == SpreadMode::Scroll
            && let Some((page, part, shown)) = self.scroll.left.take()
        {
            // With two pages side by side, it may be the right one of them.
            let here = self.book.page;
            if here == shown || self.comic.pairs.start_of(shown) == here {
                self.book.page = page;
                self.scroll.part = Some(part);
            }
        }
    }

    /// The page that takes up most of the window in the scroll view.
    fn page_in_view(&self) -> usize {
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, self.page_area);
        let width = self.scroll_width(area);
        let mut page = self.book.page;
        let mut top = -self.part_of_page() * self.scroll_height(page, width);
        let mut best = (0.0, page);
        while page < self.book.pages && top < area.height() {
            let bottom = top + self.scroll_height(page, width);
            let seen = bottom.min(area.height()) - top.max(0.0);
            if seen > best.0 + 1.0 {
                best = (seen, page);
            }
            top = bottom;
            page += 1;
        }
        best.1
    }

    pub(super) fn go_to_page(&mut self, page: usize) {
        if self.book.pages == 0 {
            return;
        }
        let target = self.normalize_page(page);
        self.comic.past_the_end = false;
        if target != self.book.page {
            // It asks about the page before.
            self.pins.close_popup();
            self.book.page = target;
            self.see_new_page();
            self.guide.restart_at_first_stop();
            self.view.whole_page();
        }
    }

    /// Goes to a page the reader picked, and remembers the way back.
    pub(super) fn jump_to_page(&mut self, page: usize) {
        if self.book.pages > 0 && self.normalize_page(page) != self.book.page {
            self.aids.jumps.leave(self.spot());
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
            page: self.book.page,
            panel,
            part: self.in_strip().then(|| self.part_of_page()),
        }
    }

    pub(super) fn jump_back(&mut self, onwards: bool) {
        let here = self.spot();
        let spot = if onwards {
            self.aids.jumps.onwards(here)
        } else {
            self.aids.jumps.back(here)
        };
        if spot.is_none() && !onwards && self.go_back_from_pin() {
            return;
        }
        let Some(spot) = spot else { return };
        self.go_to_page(spot.page);
        if let Some(panel) = spot.panel.filter(|_| self.guide.on) {
            self.guide.pending_stop = Some(StopTarget::Panel(panel));
        }
        if self.in_strip() {
            self.scroll.part = spot.part;
        }
    }

    pub(super) fn quarters(&self, page: usize) -> u8 {
        let comic = self.book.path.as_ref();
        let pages = comic.and_then(|comic| self.turned.get(comic));
        pages.and_then(|pages| pages.get(&page)).map_or(0, |q| *q)
    }

    /// Turns the page under the pointer, or else the current one.
    pub(super) fn turn_page(&mut self, ctx: &egui::Context) {
        if self.book.pages == 0 {
            return;
        }
        if self.in_strip() {
            self.say_briefly(ctx, "Pages lie straight in the scroll view");
            return;
        }
        let mut page = self.book.page;
        let pages = self.visible_pages();
        if let (&[first, second], Some(at)) = (&pages[..], ctx.input(|i| i.pointer.hover_pos())) {
            // Where the two pages meet: a sheet may stand beside them.
            let window = ctx.content_rect().center();
            let middle = self.page_middle.unwrap_or(window) + self.camera.pan;
            let right = at.x > middle.x;
            page = if right != self.direction.rtl() {
                second
            } else {
                first
            };
        }
        self.turn_this_page(page);
    }

    /// Turns a page of the open comic by 90 degrees.
    pub(super) fn turn_this_page(&mut self, page: usize) {
        let Some(comic) = self.book.path.clone() else {
            return;
        };
        let quarters = self
            .turned
            .entry(comic)
            .or_default()
            .entry(page)
            .or_default();
        *quarters = (*quarters + 1) % 4;
        self.reset_view();
        if self.guide.on {
            self.guide.restart_at_first_stop();
            self.view.whole_page();
        }
    }

    /// One frame of the way to the zoom and place asked for. Another page is there at once.
    pub(super) fn glide(&mut self, ctx: &egui::Context) {
        let pages = self.visible_pages();
        let turns = pages
            .iter()
            .fold(0, |all, page| all * 4 + self.quarters(*page));
        let double = self.spread_mode == SpreadMode::Double;
        let on = Some((self.book.generation, self.book.page, double, turns));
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
        let page = self.book.page;
        self.go_to_page(self.page_after());
        self.curl_from(page);
        self.comic.past_the_end = self.book.pages > 0 && self.book.page == page;
    }

    pub(super) fn prev_page(&mut self) {
        let page = self.book.page;
        self.go_to_page(self.page_before());
        if self.book.page != page && self.camera.align.is_some() {
            // Going back one comes to the end of the page before.
            self.camera.align = Some(Edge::End);
        }
        self.curl_from(page);
    }

    /// Where turning on and back leads.
    pub(super) fn page_after(&self) -> usize {
        self.normalize_page(self.book.page + self.pages_side_by_side())
    }

    pub(super) fn page_before(&self) -> usize {
        self.normalize_page(self.book.page.saturating_sub(1))
    }

    pub(super) fn can_navigate_sides(&self) -> (bool, bool) {
        let pacing = self.settings.guided_pacing;
        let stops = self
            .stops_for(self.book.page)
            .filter(|_| self.guide.on)
            .unwrap_or_default();
        let on_page = !stops.is_empty();
        let covered = !self.guide.on
            && self.covering()
            && self.comic.progress.clone().step(&self.panels_on_screen()) == fog::Step::Uncovered;
        let can_prev =
            self.book.page > 0 || (on_page && self.guide.place.previous(pacing, &stops).is_some());
        let can_next = covered
            || self.book.page + self.pages_side_by_side() < self.book.pages
            || (on_page && self.guide.place.next(pacing, &stops).is_some());
        if self.direction.rtl() {
            (can_next, can_prev)
        } else {
            (can_prev, can_next)
        }
    }

    pub(super) fn navigate_left(&mut self, now: f64) {
        if self.direction.rtl() {
            self.forward(now);
        } else {
            self.backward(now);
        }
    }

    pub(super) fn navigate_right(&mut self, now: f64) {
        if self.direction.rtl() {
            self.backward(now);
        } else {
            self.forward(now);
        }
    }

    /// Back to the usual zoom. A strip stays where it is.
    pub(super) fn reset_view(&mut self) {
        if self.in_strip() {
            self.scroll.part = Some(self.part_of_page());
        }
        self.camera.zoom = 1.0;
        self.camera.pan = egui::Vec2::ZERO;
        self.camera.spot = false;
        self.camera.align = Some(Edge::Start);
    }

    /// Another page is there: it is seen from its beginning, as close as the last one if the
    /// reader wants to keep that.
    fn see_new_page(&mut self) {
        let keep = self.settings.comfort.keep_zoom && !self.guide.on && !self.camera.spot;
        let zoom = self.camera.zoom;
        self.reset_view();
        self.scroll.offset = 0.0;
        self.scroll.part = None;
        if keep || self.spread_mode == SpreadMode::Scroll {
            self.camera.zoom = zoom;
        }
    }

    /// Fits the pages to the width of the window, or whole into it.
    pub(super) fn toggle_fit(&mut self) {
        // The place in a strip is told by its width, so it is noted before that changes.
        self.reset_view();
        self.settings.comfort.fit_width = !self.settings.comfort.fit_width;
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
        let page = self.book.page;
        let sizes: Vec<egui::Vec2> = (page..page + 3)
            .filter_map(|p| self.comic.textures.get(&p).map(|t| t.size_vec2()))
            .collect();
        if sizes.len() < 3.min(self.book.pages.saturating_sub(page)) || sizes.is_empty() {
            return;
        }
        self.scroll.checked = true;
        // Pictures may be scaled to the window here, so their shapes are compared, not sizes.
        let ratios: Vec<f32> = sizes.iter().map(|s| s.y / s.x.max(1.0)).collect();
        if strip::looks_like_slices(&ratios) {
            self.spread_mode = SpreadMode::Scroll;
            self.scroll.offset = 0.0;
            self.camera.zoom = 1.0;
        }
    }

    /// Scrolls the strip by `by` points, moving on to other pages at their edges.
    pub(super) fn scroll_by(&mut self, by: f32, width: f32) {
        let from = Place {
            page: self.book.page,
            offset: self.scroll.offset,
        };
        let moved = strip::scroll(from, by, self.book.pages, self.scroll.view_height, |page| {
            self.scroll_height(page, width)
        });
        // Pages scrolled up into before they came in have the height of their neighbours.
        for page in moved.entered {
            if !self.comic.textures.contains_key(&page) {
                let height = self.scroll_height(page, width);
                self.scroll.guesses.insert(page, height / width.max(1.0));
            }
        }
        self.book.page = moved.place.page;
        self.scroll.offset = moved.place.offset;
    }

    /// Width of the strip in the scroll view.
    pub(super) fn scroll_width(&self, area: egui::Rect) -> f32 {
        strip::width(area.width(), self.settings.comfort.fit_width) * self.camera.zoom
    }

    pub(super) fn apply_zoom(&mut self, zoom_delta: f32) {
        self.zoom_towards(zoom_delta, egui::Vec2::ZERO);
    }

    /// Zooms with the wheel or two fingers: what is under the pointer stays under it.
    pub(super) fn zoom_at_pointer(&mut self, ctx: &egui::Context, zoom_delta: f32) {
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let at = match (pointer, self.page_middle) {
            (Some(pointer), Some(middle)) if !self.in_strip() => pointer - middle,
            _ => egui::Vec2::ZERO,
        };
        self.zoom_towards(zoom_delta, at);
    }

    fn zoom_towards(&mut self, zoom_delta: f32, at: egui::Vec2) {
        let scaled = zoom_delta.powf(self.settings.zoom_sensitivity);
        if scaled < 1.0 && self.camera.zoom <= MIN_ZOOM {
            // Even further away there are the other pages.
            self.open_overview = true;
            return;
        }
        self.camera.zoom_at(scaled, at);
    }

    pub(super) fn is_fullscreen(&self, ctx: &egui::Context) -> bool {
        ctx.input(|i| i.viewport().fullscreen)
            .unwrap_or(self.chrome.fullscreen_fallback)
    }

    pub(super) fn set_fullscreen(&mut self, ctx: &egui::Context, fullscreen: bool) {
        self.chrome.fullscreen_fallback = fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
    }

    pub(super) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        let next = !self.is_fullscreen(ctx);
        self.set_fullscreen(ctx, next);
    }

    /// How far down the current page the window starts, from 0 to 1, in the scroll view.
    pub(super) fn part_of_page(&self) -> f32 {
        if let Some(part) = self.scroll.part {
            return part;
        }
        if !self.in_strip() {
            return 0.0;
        }
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, self.page_area);
        let height = self.scroll_height(self.book.page, self.scroll_width(area));
        (self.scroll.offset / height.max(1.0)).clamp(0.0, 1.0)
    }

    /// The archive of the comic in `opening` is open.
    pub(super) fn show_opened(&mut self, comic: Opened) {
        let Some((path, page)) = self.book.opening.take() else {
            return;
        };
        crate::translate::offline::forget_comic_language();
        self.comic.file_title = comic.info.as_ref().and_then(|info| info.header_label());
        self.name_comic(&path);
        let right_to_left = comic.info.as_ref().is_some_and(|info| info.right_to_left);
        let long_strip = comic.info.as_ref().is_some_and(|info| info.long_strip);
        self.recall_view(&path, right_to_left, long_strip);
        let places = Self::places_of(&path);
        self.settings.dress_for(&places);
        self.comic.bookmarks = comic.info.map_or_else(Vec::new, |info| info.bookmarks);
        self.comic
            .bookmarks
            .retain(|(page, _)| *page < comic.total_pages);
        self.chrome.new_title = self
            .comic
            .title
            .clone()
            .or_else(|| Some(path.file_name()?.to_string_lossy().into_owned()));
        let name = self.chrome.new_title.clone();
        // Back to the very place in a long page, if this is where reading stopped.
        let stopped_here = page == self.history.page_of(&path);
        let part = stopped_here.then(|| self.history.part_of(&path));
        self.studios.collected.moved(&path);
        self.book.path = Some(path);
        self.see_new_page();
        self.scroll.part = part;
        self.pair_pages();
        self.book.resume_target = None;
        self.book.away = None;
        self.book.pages = comic.total_pages;
        self.book.page = self.normalize_page(page);
        self.chrome.status = None;
        self.save_state();
        self.arrive_at_spot();
        self.announce_comic(name);
    }

    /// What the reader wrote about the comic goes before what its file says.
    pub(super) fn name_comic(&mut self, path: &std::path::Path) {
        let own = crate::own_details::of(&crate::identity::comic_id(path));
        let otherwise = crate::cards::comic_name(self.comic.file_title.as_deref(), path);
        self.comic.title = own.name(&otherwise).or(self.comic.file_title.clone());
    }

    pub(super) fn open_next_comic(&mut self) {
        if let Some((path, page)) = self.comic.next_comic.clone() {
            self.approach(path, Start::Page(page), None);
        } else {
            self.look_beside(true);
        }
    }

    /// Looks for the next or the previous comic in the folder, to open it.
    pub(super) fn look_beside(&mut self, onwards: bool) {
        let Some(path) = self.book.path.clone().or_else(|| self.book.failed.clone()) else {
            return;
        };
        let (from, ctx) = (path.clone(), self.waker.clone());
        let look = move || {
            if onwards {
                order::next_in_folder(&from)
            } else {
                order::previous_in_folder(&from)
            }
        };
        let answer = patient::ask(look, move || ctx.request_repaint());
        self.book.beside = Some((path, onwards, answer));
    }

    /// Opens the comic that was looked for, once its folder answered.
    pub(super) fn open_beside(&mut self) {
        let Some((from, onwards, answer)) = &self.book.beside else {
            return;
        };
        let found = match answer.try_recv() {
            Err(TryRecvError::Empty) => return,
            found => found.ok().flatten(),
        };
        // Another comic may have been opened meanwhile.
        let here = self.book.path.as_ref().or(self.book.failed.as_ref()) == Some(from);
        let onwards = *onwards;
        self.book.beside = None;
        match found {
            _ if !here => {}
            Some(path) => self.approach(path, Start::PlaceOrAgain, None),
            None => {
                let (place, side) = if onwards {
                    ("last", "after")
                } else {
                    ("first", "before")
                };
                self.chrome.notice = Some(format!(
                    "This is the {place} comic in its folder: there is none {side} it."
                ));
            }
        }
    }

    /// Goes down a page that is higher than the window before it turns it.
    pub(super) fn read_on(&mut self, now: f64) {
        /// How much of the window a press goes on.
        const PART: f32 = 0.85;
        let whole = !self.guide.on && !self.covering() && !self.in_strip();
        let below = self.camera.beyond.filter(|_| whole);
        let below = below.map_or(0.0, |content| content.bottom() - self.page_area.y);
        if below > 1.0 {
            self.camera.pan.y -= below.min(PART * self.page_area.y);
        } else {
            self.forward(now);
        }
    }

    pub(super) fn forward(&mut self, now: f64) {
        if self.in_strip() {
            let width =
                self.scroll_width(egui::Rect::from_min_size(egui::Pos2::ZERO, self.page_area));
            let before = (self.book.page, self.scroll.offset);
            self.scroll_by(self.scroll.view_height * 0.85, width);
            self.comic.past_the_end = before == (self.book.page, self.scroll.offset)
                && self.book.page + 1 >= self.book.pages;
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
        self.comic.past_the_end = false;
        if self.in_strip() {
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
