// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Keeping the place in the comic and the reading log, and saving the state for the next start.

use super::CbzApp;
use crate::fog;
use crate::identity::comic_id;
use crate::state::{AppState, ResumeMode};
use std::path::PathBuf;
use std::time::Duration;

impl CbzApp {
    /// Counts the pages on screen and the time spent on them.
    pub(super) fn watch_reading(&mut self, ctx: &egui::Context) {
        if self.effects.curl.is_held() {
            return;
        }
        let pages = self.visible_pages();
        let (focused, input) = ctx.input(|i| (i.focused, !i.events.is_empty()));
        let readable = focused
            && !self.dialog_open()
            && !self.settings_ui.open
            && !self.overview.is_open()
            && !self.library.is_open()
            && pages.iter().all(|p| self.comic.textures.contains_key(p));
        let fingerprint = self.settings.translation.fingerprint();
        let translated = self.overlays.translation
            && pages.iter().any(|p| {
                let result = self
                    .comic
                    .analysis
                    .translations
                    .get(&(*p, fingerprint.clone()));
                matches!(result, Some(Ok(t)) if !t.bubbles.is_empty())
            });
        let shown = self
            .book
            .path
            .as_deref()
            .filter(|_| self.settings.track_reading && !self.incognito.comic && !pages.is_empty())
            .map(|path| crate::reading::Shown {
                path,
                pages,
                total: self.book.pages,
                readable,
                by_panel: self.guide.on || self.overlays.panel_map,
                translated,
            });
        let now = Self::now(ctx);
        let clock = chrono::Local::now().naive_local();
        if let Some(seconds) = self.reading.tick(now, clock, shown, input) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(seconds));
        }
    }

    /// Writes changed settings soon, so they survive a crash.
    pub(super) fn save_settings(&mut self, ctx: &egui::Context) {
        const EVERY: f64 = 2.0;
        let now = Self::now(ctx);
        // Not in the middle of a drag or a word.
        let busy = ctx.input(|i| i.pointer.any_down()) || ctx.text_edit_focused();
        if busy {
            return;
        }
        let wait = self.chrome.saved_settings.1 + EVERY - now;
        if wait > 0.0 {
            // The window may not be drawn again by itself, and then nothing would be saved.
            ctx.request_repaint_after(Duration::from_secs_f64(wait));
            return;
        }
        self.chrome.saved_settings.1 = now;
        let Ok(text) = serde_json::to_string(&self.settings) else {
            return;
        };
        let before = std::mem::replace(&mut self.chrome.saved_settings.0, text);
        if !before.is_empty() && before != self.chrome.saved_settings.0 {
            self.save_state();
        }
    }

    /// Writes the reading place a moment after a page turn, so it survives a crash.
    pub(super) fn save_place(&mut self, ctx: &egui::Context) {
        /// While a strip is scrolled the place changes all the time.
        const DELAY_IN_PAGE: f64 = 4.0;
        const DELAY: f64 = 1.5;
        if self.effects.curl.is_held() {
            return;
        }
        let same_page = self.book.page == self.book.saved_place.0;
        let moved = (self.part_of_page() - self.book.saved_part).abs() > 0.01;
        if self.book.path.is_none() || (same_page && !moved) {
            self.book.saved_place.1 = None;
            return;
        }
        let now = Self::now(ctx);
        let since = *self.book.saved_place.1.get_or_insert(now);
        let delay = if same_page { DELAY_IN_PAGE } else { DELAY };
        if now - since >= delay {
            self.save_state();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(delay));
        }
    }

    /// Forgets that comics were read and where reading stopped. The stats keep what they counted.
    /// The open comic goes back to its first page: its old place would be saved again otherwise.
    pub(super) fn mark_unread(&mut self, ctx: &egui::Context, ids: &[String]) {
        // The open comic has its place only here until the next save.
        self.note_place();
        let taken = self.history.entries_of(ids);
        if !taken.is_empty() {
            let text = match &taken[..] {
                [(_, one)] => format!("{} counts as unread.", one.name()),
                many => format!("{} comics count as unread.", many.len()),
            };
            self.offer_undo(ctx, text, super::losing::Lost::Comics(taken));
        }
        let paths = self.history.forget_comics(ids);
        let here = self.book.path.as_deref();
        if here.is_some_and(|here| ids.contains(&comic_id(here))) {
            self.go_to_page(0);
            self.comic.progress = fog::Progress::new(0);
            self.comic.picks.scratches.clear();
        }
        // Neither would be offered at the old page at the next start.
        for later in [&mut self.book.resume_target, &mut self.book.away] {
            later.take_if(|(path, _)| paths.contains(path));
        }
        // Its first page is worked out again.
        self.comic.next_comic = None;
        self.library.look_for_begun(ctx, &self.history);
        self.save_state();
    }

    /// Counts comics as read to the end. The open comic goes to its last page: its place would
    /// be saved again otherwise.
    pub(super) fn mark_read(&mut self, ctx: &egui::Context, comics: Vec<(String, PathBuf)>) {
        let here = self.book.path.as_deref().map(comic_id);
        if here.is_some_and(|here| comics.iter().any(|(id, _)| *id == here)) {
            self.jump_to_page(self.book.pages.saturating_sub(1));
        }
        self.history.mark_read(comics);
        self.comic.next_comic = None;
        self.library.look_for_begun(ctx, &self.history);
        self.save_state();
    }

    /// Saves in the background, so that writing the file does not hold up the window.
    pub(super) fn save_state(&mut self) {
        self.state_to_save().save_later();
    }

    /// Notes in the history where the reader is in the open comic.
    fn note_place(&mut self) {
        self.book.saved_part = self.part_of_page();
        if let Some(file) = &self.book.path {
            let hidden = self.incognito.comic;
            self.history
                .visit(file, self.book.page, self.book.pages, hidden);
            self.history
                .set_reached(file, self.comic.progress.reached());
            self.history.set_part(file, self.book.saved_part);
            let uncovered = self.comic.progress.uncovered(self.book.page);
            self.history.set_panels(file, uncovered);
            let view = self.view_now();
            self.history.set_view(file, view);
        }
    }

    pub(super) fn state_to_save(&mut self) -> AppState {
        self.note_place();
        self.settings.keep_worn();
        self.book.saved_place = (self.book.page, None);
        let (last_file, last_page) = if self.settings.resume_mode == ResumeMode::Off {
            (None, 0)
        } else if self.book.path.is_some() && self.incognito.comic {
            // The next start goes on with the comic read before it.
            let shown = self.history.recent().next();
            shown.map_or((None, 0), |(_, e)| (Some(e.path.clone()), e.page))
        } else if let Some(ref file) = self.book.path {
            (Some(crate::identity::lasting(file)), self.book.page)
        } else if let Some((file, page)) =
            self.book.resume_target.as_ref().or(self.book.away.as_ref())
        {
            (Some(file.clone()), *page)
        } else {
            (None, 0)
        };

        AppState {
            settings: self.settings.clone(),
            last_file,
            last_page,
            history: self.history.clone(),
        }
    }
}
