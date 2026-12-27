//! Reading on other devices: the window for it, and the places reached there.

use super::CbzApp;
use crate::identity::comic_id;
use crate::lan::Guiding;

impl CbzApp {
    /// One window at a time: this one takes the place of the others too. When one of them
    /// opens while comics are shared it only stands aside, as closing it would end the reading elsewhere.
    pub(super) fn toggle_devices(&mut self) {
        if self.lan.is_open() && !self.any_dialog_open() {
            self.lan.close();
        } else {
            self.close_dialogs();
            self.lan.open();
        }
    }

    /// Esc closes the window as long as nothing is shared.
    pub(super) fn close_idle_devices(&mut self) -> bool {
        let idle = self.lan.is_open() && !self.lan.is_sharing();
        if idle {
            self.lan.close();
        }
        idle
    }

    pub(super) fn show_devices(&mut self, ctx: &egui::Context) {
        let aside = self.any_dialog_open();
        if aside && !self.lan.is_sharing() {
            self.lan.close();
        }
        if !self.lan.is_open() {
            return;
        }
        if self.take_places() {
            self.save_state();
        }
        let guiding = Guiding::of(&self.settings);
        self.lan.follow(&self.history, self.incognito.on, &guiding);
        let library = &mut self.settings.library;
        self.lan.show(ctx, library, &self.history, &guiding, aside);
    }

    /// Notes how far comics were read on other devices. One that is open here as well goes to
    /// the same page: otherwise its old place would be saved over the new one.
    pub(super) fn take_places(&mut self) -> bool {
        let places = self.lan.places();
        for place in &places {
            self.history
                .visit(&place.path, place.page, place.pages, place.hidden);
            if self.settings.track_reading {
                let today = chrono::Local::now().date_naive();
                self.reading.read_elsewhere(place, today);
            }
            let here = self.book.path.as_deref();
            if here.is_some_and(|here| comic_id(here) == comic_id(&place.path)) {
                self.go_to_page(place.page);
            }
        }
        if self.library.is_open() && !places.is_empty() {
            let ctx = self.waker.clone();
            self.library.look_for_begun(&ctx, &self.history);
        }
        !places.is_empty()
    }
}
