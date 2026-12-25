//! What stays from one time to the next: how each series is shown, and the size of the window.

use super::CbzApp;
use super::groups::SpreadMode;
use crate::history::{View, same_series};
use crate::state::WindowPlace;
use std::path::Path;

impl CbzApp {
    /// Shows a comic the way it was read last, or else the way another one of its series was.
    /// A comic new here says itself how it is read, or it is shown as the reader usually does.
    pub(super) fn recall_view(&mut self, path: &Path, right_to_left: bool, long_strip: bool) {
        let known = self.history.view_of(path);
        let usual = self.settings.comfort.usual_view;
        let layout = match known {
            Some(view) => view.layout,
            None if long_strip => SpreadMode::Scroll,
            None => usual.layout,
        };
        self.scroll.checked = long_strip || known.is_some();
        self.direction
            .open(right_to_left, known.map(|view| view.rtl), usual.rtl);
        if self.guide.on {
            // The guided view goes from panel to panel in any layout, and gives it back later.
            self.guide.spread_before = (layout != SpreadMode::Single).then_some(layout);
            self.spread_mode = SpreadMode::Single;
        } else {
            self.spread_mode = layout;
        }
        // As close as the last comic was is only right for one like it.
        let last = self.history.entries.first();
        if last.is_none_or(|last| last.path != path && !same_series(&last.path, path)) {
            self.camera.zoom = 1.0;
        }
    }

    /// How the open comic is shown, for the next time.
    pub(super) fn view_now(&self) -> View {
        View {
            layout: self.guide.spread_before.unwrap_or(self.spread_mode),
            rtl: self.direction.rtl(),
        }
    }

    /// One page or two is what the reader is used to. The strip is for this series only.
    pub(super) fn keep_layout(&mut self) {
        if self.spread_mode != SpreadMode::Scroll {
            self.settings.comfort.usual_view.layout = self.spread_mode;
        }
    }

    pub(super) fn switch_direction(&mut self) {
        let panel = self.panel_being_read();
        if let Some(usual) = self.direction.toggle() {
            self.settings.comfort.usual_view.rtl = usual;
        }
        // The panels are counted the other way now: the reader stays at the one on screen.
        if let (Some(panel), Some(stops)) = (panel, self.stops_for(self.book.page)) {
            let shared = |i: &usize| crate::pins::overlap(&stops[*i], &panel);
            let same = (0..stops.len()).max_by(|a, b| shared(a).total_cmp(&shared(b)));
            if let Some(same) = same {
                self.guide.place = crate::guided::Place::Panel(same);
            }
        }
    }

    /// The panel the guided view is on.
    pub(super) fn panel_being_read(&self) -> Option<crate::geometry::NormRect> {
        let crate::guided::Place::Panel(at) = self.guide.place else {
            return None;
        };
        if !self.guide.on || self.guide.pending_stop.is_some() {
            return None;
        }
        self.stops_for(self.book.page)?.get(at).copied()
    }

    /// Notes how large the window is, for the next start.
    pub(super) fn watch_window(&mut self, ctx: &egui::Context) {
        let (minimized, maximized) = ctx.input(|i| {
            let window = i.viewport();
            (window.minimized, window.maximized)
        });
        if self.is_fullscreen(ctx) || minimized == Some(true) {
            return;
        }
        let place = &mut self.settings.window;
        place.maximized = maximized == Some(true);
        if !place.maximized {
            // In points of the screen, however large the interface is drawn.
            let size = ctx.content_rect().size() * ctx.zoom_factor();
            if size.min_elem() >= WindowPlace::LEAST {
                place.size = [size.x.round(), size.y.round()];
            }
        }
    }
}
