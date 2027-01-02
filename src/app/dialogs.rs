//! The windows over the pages, of which one is open at a time: Settings, About, the
//! shortcuts, the reading stats, the pinboard, the search and reading online. Opening one closes the others here, and nowhere else.

use super::CbzApp;

/// A window over the pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dialog {
    Settings,
    About,
    Shortcuts,
    /// The reading stats.
    Habits,
    /// The pinboard inside the main window; one in a window of its own stays open beside them.
    Pinboard,
    /// The field that finds everything.
    Find,
    #[cfg(feature = "online")]
    Online,
}

impl Dialog {
    pub(super) const ALL: &[Dialog] = &[
        Dialog::Settings,
        Dialog::About,
        Dialog::Shortcuts,
        Dialog::Habits,
        Dialog::Pinboard,
        Dialog::Find,
        #[cfg(feature = "online")]
        Dialog::Online,
    ];
}

impl CbzApp {
    pub(super) fn is_dialog_open(&self, dialog: Dialog) -> bool {
        match dialog {
            Dialog::Settings => self.settings_ui.open,
            Dialog::About => self.chrome.about,
            Dialog::Shortcuts => self.chrome.shortcuts.open,
            Dialog::Habits => self.habits.open,
            Dialog::Pinboard => self.pins.is_open(),
            Dialog::Find => self.finder.open,
            #[cfg(feature = "online")]
            Dialog::Online => self.online.open,
        }
    }

    /// Whether a window or a question that stops page turning is open. The settings do not: the page beside
    /// them shows what they change.
    pub(super) fn dialog_open(&self) -> bool {
        self.is_asking()
            || Dialog::ALL
                .iter()
                .any(|&dialog| dialog != Dialog::Settings && self.is_dialog_open(dialog))
    }

    pub(super) fn any_dialog_open(&self) -> bool {
        Dialog::ALL
            .iter()
            .any(|&dialog| self.is_dialog_open(dialog))
    }

    /// Opens `dialog` and closes the others.
    pub(super) fn open_dialog(&mut self, dialog: Dialog) {
        for &other in Dialog::ALL {
            if other != dialog {
                self.close_dialog(other);
            }
        }
        match dialog {
            Dialog::Settings => {
                // It stands where the looks are.
                self.looks.open = false;
                self.settings_ui.open = true;
            }
            Dialog::About => self.chrome.about = true,
            Dialog::Shortcuts => self.chrome.shortcuts.open = true,
            Dialog::Habits => {
                let bedtime = self.settings.bedtime_on.then_some(self.settings.bedtime);
                self.habits.news = self
                    .reading
                    .look_back(bedtime, chrono::Local::now().naive_local());
                self.habits.open = true;
            }
            Dialog::Pinboard => self.pins.open(),
            Dialog::Find => self.finder.open = true,
            #[cfg(feature = "online")]
            Dialog::Online => self.online.open = true,
        }
    }

    pub(super) fn close_dialog(&mut self, dialog: Dialog) {
        match dialog {
            Dialog::Settings => self.settings_ui.open = false,
            Dialog::About => self.chrome.about = false,
            Dialog::Shortcuts => self.chrome.shortcuts.open = false,
            Dialog::Habits => self.habits.open = false,
            Dialog::Pinboard => self.pins.close(),
            Dialog::Find => self.finder.open = false,
            #[cfg(feature = "online")]
            Dialog::Online => self.online.open = false,
        }
    }

    pub(super) fn close_dialogs(&mut self) {
        for &dialog in Dialog::ALL {
            self.close_dialog(dialog);
        }
    }

    /// What the dialog's key and toolbar button do: open it in place of any other, or close it.
    pub(super) fn toggle_dialog(&mut self, dialog: Dialog) {
        if self.is_dialog_open(dialog) {
            self.close_dialog(dialog);
        } else {
            self.open_dialog(dialog);
        }
    }
}
