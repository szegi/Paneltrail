//! Keys for the settings window: `Ctrl` and `PageDown` or `PageUp` change the tab, `Ctrl` and
//! `F` go to the search field. `Tab` and the arrows move between the options as in any window.

use super::CbzApp;
use egui::{Key, Modifiers};

static SEARCH: std::sync::LazyLock<egui::Id> =
    std::sync::LazyLock::new(|| egui::Id::unique("settings_search"));

/// The search field, to give it the focus by a key.
pub(super) fn search_id() -> egui::Id {
    *SEARCH
}

impl CbzApp {
    pub(super) fn settings_keys(&mut self, ctx: &egui::Context) {
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        let by = match (pressed(Key::PageDown), pressed(Key::PageUp)) {
            (true, _) => 1,
            (_, true) => -1,
            _ => 0,
        };
        if by != 0 {
            self.settings_ui.tab = self.settings_ui.tab.step(by);
            self.settings_ui.search.clear();
        }
        if pressed(Key::F) {
            ctx.memory_mut(|m| m.request_focus(search_id()));
        }
    }
}
