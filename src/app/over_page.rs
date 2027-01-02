//! What fills the window and what lies over the page. Everything that comes up by itself, or takes
//! a click or a key, asks here instead of going through the windows one by one.

use super::CbzApp;
use super::losing::Quitting;

/// What fills the window, below all windows and menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ground {
    Library,
    /// No comic is open.
    Start,
    /// The bird's-eye view.
    Overview,
    Page,
}

/// The topmost thing over the ground. Menus are not among them: they may be open over any of
/// these, see [`CbzApp::is_menu_open`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Over {
    /// A question about unsaved work, which has all keys and clicks until it is answered.
    Question,
    /// A window that stops page turning.
    Dialog,
    /// They stand beside the page, which can be turned to see what they change.
    Settings,
    /// A click or a key only closes it.
    Introduction,
    Nothing,
}

impl Over {
    /// The slider is as wide as the window, so it would cover the lower part of the settings.
    fn leaves_room_for_slider(self) -> bool {
        self == Self::Nothing
    }

    /// The arrows are at the edges of the page, and the settings are beside it.
    fn leaves_room_for_arrows(self) -> bool {
        matches!(self, Self::Nothing | Self::Settings)
    }
}

impl CbzApp {
    pub(super) fn ground(&self) -> Ground {
        if self.library.is_open() {
            Ground::Library
        } else if self.book.pages == 0 {
            Ground::Start
        } else if self.overview.is_open() {
            Ground::Overview
        } else {
            Ground::Page
        }
    }

    /// Whether the window shows the pages being read, whatever lies over them.
    pub(super) fn is_page_shown(&self) -> bool {
        self.ground() == Ground::Page
    }

    pub(super) fn over(&self) -> Over {
        if self.is_asking() {
            Over::Question
        } else if self.dialog_open() {
            Over::Dialog
        } else if self.any_dialog_open() {
            Over::Settings
        } else if !self.settings.comfort.introduced
            && self.is_page_shown()
            && self.comic.textures.contains_key(&self.book.page)
        {
            Over::Introduction
        } else {
            Over::Nothing
        }
    }

    /// Whether the program asks if it may end. Questions in the other windows are only over those.
    pub(super) fn is_asking(&self) -> bool {
        self.chrome.quitting == Quitting::Asking
    }

    /// Whether a window or a question has the keys, also while the settings stand beside the page.
    pub(super) fn is_window_over(&self) -> bool {
        matches!(self.over(), Over::Question | Over::Dialog | Over::Settings)
    }

    /// Whether a menu is open, for which the next click is.
    pub(super) fn is_menu_open(&self, ctx: &egui::Context) -> bool {
        egui::Popup::is_any_open(ctx) || self.aids.thumb_menu.is_open()
    }

    /// Whether the slider may come up at `place` because the pointer is at `at`.
    pub(super) fn may_slider_come_up(
        &self,
        ctx: &egui::Context,
        at: egui::Pos2,
        place: egui::Rect,
    ) -> bool {
        self.over().leaves_room_for_slider() && self.is_free(ctx, at, place)
    }

    /// Whether an arrow may come up at `place`, at the edge of the page, because the pointer is
    /// at `at`.
    pub(super) fn may_arrow_come_up(
        &self,
        ctx: &egui::Context,
        at: egui::Pos2,
        place: egui::Rect,
    ) -> bool {
        self.over().leaves_room_for_arrows() && self.is_free(ctx, at, place)
    }

    /// Whether no menu is open, and no window is under the pointer or at `place`. This sees every
    /// window inside the main one, also that of the other devices.
    fn is_free(&self, ctx: &egui::Context, at: egui::Pos2, place: egui::Rect) -> bool {
        if self.is_menu_open(ctx) {
            return false;
        }
        // Not only the topmost layer: an arrow that is there already would hide the window.
        ctx.memory(|m| {
            let layers = m.areas().visible_layer_ids();
            let mut windows = layers.iter().filter(|l| l.order == egui::Order::Middle);
            let in_the_way = |rect: egui::Rect| rect.contains(at) || rect.intersects(place);
            !windows.any(|l| m.area_rect(l.id).is_some_and(in_the_way))
        })
    }
}
