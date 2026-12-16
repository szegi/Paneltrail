//! Small groups of the reader's state that belong together.

use super::settings_models::{DownloadState, ModelLists};
use super::tool::PickTool;
use super::{SpreadMode, StopTarget};
use crate::analysis::Downloadable;
use crate::analysis::Generation;
use crate::cards;
use crate::comfort;
use crate::fog;
use crate::ghost;
use crate::guided;
use crate::options::Tab;
use crate::parallax;
use std::collections::HashMap;
use std::path::PathBuf;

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

/// The guided view: on or not, where it is among the panels, and where it stops.
pub(super) struct GuidedView {
    pub(super) on: bool,
    pub(super) place: guided::Place,
    /// Since when an overview of the timed pacing has been fully on screen.
    pub(super) overview_since: Option<f64>,
    /// Guided view zoomed out to the whole page, keeping its place among the panels.
    pub(super) whole_page: bool,
    pub(super) pending_stop: Option<StopTarget>,
    pub(super) spread_before: Option<SpreadMode>,
}

impl GuidedView {
    /// Back to the first stop of the page, with the page zoomed in on the panels again.
    pub(super) fn restart_at_first_stop(&mut self) {
        self.place = guided::Place::Panel(0);
        self.whole_page = false;
        self.pending_stop = Some(StopTarget::First);
    }
}

impl Default for GuidedView {
    fn default() -> Self {
        Self {
            on: Default::default(),
            place: guided::Place::Panel(0),
            overview_since: Default::default(),
            whole_page: Default::default(),
            pending_stop: Default::default(),
            spread_before: Default::default(),
        }
    }
}

/// Zoom and pan of the page, and the glide towards them.
pub(super) struct ZoomPan {
    /// What the reader asked for; `glide` is on its way there.
    pub(super) zoom: f32,
    pub(super) pan: egui::Vec2,
    pub(super) glide: comfort::Glide,
    /// What was on screen when the page was drawn last: comic, page, two pages, and turned.
    pub(super) glide_on: Option<(Generation, usize, bool, u8)>,
    /// The page is being dragged along.
    pub(super) panning: bool,
}

impl Default for ZoomPan {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            glide: Default::default(),
            glide_on: Default::default(),
            panning: Default::default(),
        }
    }
}

/// What is drawn over or instead of the plain page: the ghost of the next page, color filters, the spoiler cover and depth.
#[derive(Default)]
pub(super) struct Effects {
    pub(super) ghost: ghost::Renderer,
    pub(super) color_filters: crate::colorfilter::Renderer,
    pub(super) fog: fog::Renderer,
    pub(super) parallax: parallax::Renderer,
    pub(super) sway: parallax::Sway,
    /// When the filter was last changed with the key; its name shows for a moment.
    pub(super) filter_changed: Option<f64>,
}

/// Cleaning up and coloring pages: the worker, the job it is on, and what went wrong.
#[derive(Default)]
pub(super) struct Retouching {
    pub(super) worker: Option<crate::retouch::Retoucher>,
    pub(super) job: crate::retouch::Job,
    pub(super) error: Option<String>,
}

/// Clicking on the page to pick something: the tool, an area being dragged, and the requests it made.
pub(super) struct Picking {
    /// The tool that clicks on the page go to, instead of turning pages.
    pub(super) tool: PickTool,
    /// Where an area selection for X-ray or a card started (screen position), while dragging.
    pub(super) area_start: Option<egui::Pos2>,
    pub(super) xray_requests: u64,
    pub(super) extract_error: Option<String>,
}

impl Picking {
    /// Another comic is opened: the tool stays on, but what it was doing on the last one goes.
    pub(super) fn forget_comic(&mut self) {
        self.area_start = None;
        self.extract_error = None;
    }
}

impl Default for Picking {
    fn default() -> Self {
        Self {
            tool: PickTool::None,
            area_start: Default::default(),
            xray_requests: Default::default(),
            extract_error: Default::default(),
        }
    }
}

/// The windows that make something to share: cut-outs, cards and clips.
#[derive(Default)]
pub(super) struct Studios {
    pub(super) cutouts: crate::cutouts::Board,
    pub(super) cards: cards::Studio,
    pub(super) clips: crate::clips::Studio,
}

/// Models: what is being downloaded, the list of those on disk, and what each service offers.
#[derive(Default)]
pub(super) struct Downloads {
    pub(super) states: HashMap<Downloadable, DownloadState>,
    pub(super) manager: crate::downloads::Manager,
    /// The models each service offers, as asked for with Refresh.
    pub(super) lists: ModelLists,
}

/// What is shown over the pages: the panel map and the translation, with the page to translate again.
pub(super) struct Overlays {
    pub(super) panel_map: bool,
    pub(super) translation: bool,
    /// Page number in the "Translate page again" field.
    pub(super) retranslate_page: usize,
}

impl Default for Overlays {
    fn default() -> Self {
        Self {
            panel_map: Default::default(),
            translation: Default::default(),
            retranslate_page: 1,
        }
    }
}

/// Which comic is open, how many pages it has, and where the reader is in it.
#[derive(Default)]
pub(super) struct Book {
    pub(super) generation: Generation,
    pub(super) path: Option<PathBuf>,
    pub(super) pages: usize,
    pub(super) page: usize,
    /// The comic being opened and the page to start at.
    pub(super) opening: Option<(PathBuf, usize)>,
    pub(super) resume_target: Option<(PathBuf, usize)>,
    /// The page last written to disk, and when the reader moved on from it.
    pub(super) saved_place: (usize, Option<f64>),
}

/// Help while reading: jumps back, reminders to rest, and the menu under the thumb.
pub(super) struct ReadingAids {
    pub(super) jumps: comfort::Jumps,
    pub(super) rest: comfort::Rest,
    pub(super) thumb_menu: comfort::ThumbMenu,
    pub(super) bar_height: f32,
}

impl Default for ReadingAids {
    fn default() -> Self {
        Self {
            jumps: Default::default(),
            rest: Default::default(),
            thumb_menu: Default::default(),
            bar_height: 30.0,
        }
    }
}

/// Around the pages: the toolbar, the about window, the status line and the window title.
pub(super) struct Chrome {
    pub(super) hud: bool,
    pub(super) about: bool,
    pub(super) status: Option<String>,
    pub(super) fullscreen_fallback: bool,
    /// The window title to set.
    pub(super) new_title: Option<String>,
}

impl Default for Chrome {
    fn default() -> Self {
        Self {
            hud: true,
            about: Default::default(),
            status: Default::default(),
            fullscreen_fallback: Default::default(),
            new_title: Default::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tool_stays_on_for_the_next_comic_but_its_error_goes() {
        let mut pick = Picking {
            tool: PickTool::Extract,
            area_start: Some(egui::pos2(1.0, 2.0)),
            extract_error: Some("No outline found".into()),
            ..Picking::default()
        };
        pick.forget_comic();
        assert_eq!(pick.tool, PickTool::Extract);
        assert!(pick.area_start.is_none() && pick.extract_error.is_none());
    }
}
