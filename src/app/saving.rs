// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Keeping the place in the comic and the reading log, and saving the state for the next start.

use super::CbzApp;
use crate::state::{AppState, ResumeMode};

impl CbzApp {
    /// Counts the pages on screen and the time spent on them.
    pub(super) fn watch_reading(&mut self, ctx: &egui::Context) {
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
            .current_file
            .as_deref()
            .filter(|_| self.settings.track_reading && !pages.is_empty())
            .map(|path| crate::reading::Shown {
                path,
                pages,
                total: self.total_pages,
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

    /// Writes the reading place a moment after a page turn, so it survives a crash.
    pub(super) fn save_place(&mut self, ctx: &egui::Context) {
        const DELAY: f64 = 1.5;
        if self.current_file.is_none() || self.current_page == self.saved_place.0 {
            self.saved_place.1 = None;
            return;
        }
        let now = Self::now(ctx);
        let since = *self.saved_place.1.get_or_insert(now);
        if now - since >= DELAY {
            self.save_state();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(DELAY));
        }
    }

    /// Saves in the background, so that writing the file does not hold up the window.
    pub(super) fn save_state(&mut self) {
        self.state_to_save().save_later();
    }

    pub(super) fn state_to_save(&mut self) -> AppState {
        if let Some(file) = &self.current_file {
            self.history
                .visit(file, self.current_page, self.total_pages);
            self.history
                .set_reached(file, self.comic.progress.reached());
        }
        self.saved_place = (self.current_page, None);
        let (last_file, last_page) = if self.settings.resume_mode == ResumeMode::Off {
            (None, 0)
        } else if let Some(ref file) = self.current_file {
            (Some(file.clone()), self.current_page)
        } else if let Some((ref file, page)) = self.resume_target {
            (Some(file.clone()), page)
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
