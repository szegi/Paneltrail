//! Small groups of the reader's state that belong together.

use crate::options::Tab;

/// The settings window: open or not, its tab, what is typed into its search field, and where it is.
#[derive(Default)]
pub(super) struct SettingsWindow {
    pub(super) open: bool,
    pub(super) tab: Tab,
    /// What is typed into the search field.
    pub(super) search: String,
    /// Where the window is, while it is open.
    pub(super) place: Option<egui::Rect>,
}
