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

/// Views that can move to windows of their own.
pub(super) struct SideWindows {
    pub(super) overview: crate::side::Window,
    pub(super) pins: crate::side::Window,
    pub(super) xray: crate::side::Window,
}

impl Default for SideWindows {
    fn default() -> Self {
        Self {
            overview: crate::side::Window::new(
                "overview",
                "Paneltrail: all pages",
                [1100.0, 800.0],
            ),
            pins: crate::side::Window::new("pins", "Paneltrail: pinboard", [900.0, 700.0]),
            xray: crate::side::Window::new("xray", "Paneltrail: X-ray", [420.0, 520.0]),
        }
    }
}
