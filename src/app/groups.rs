//! Small groups of the reader's state that belong together.

use super::arrival::Arrival;
use super::settings_models::{DownloadState, ModelLists};
use super::tool::PickTool;

use crate::analysis::Downloadable;
use crate::analysis::Generation;
use crate::cards;
use crate::comfort;
use crate::fog;
use crate::geometry::NormRect;
use crate::ghost;
use crate::guided;
use crate::options::Tab;
use crate::parallax;
use crate::pins;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

pub(super) use crate::history::SpreadMode;

/// Which stop to land on once a page's panels are known.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum StopTarget {
    First,
    Last,
    /// The first panel whose middle is further down the page than this, from 0 to 1.
    Below(f32),
    /// The panel that fills this area.
    At(NormRect),
    Panel(usize),
}

/// The settings window: open or not, its tab, what is typed into its search field, and where it is.
#[derive(Default)]
pub(super) struct SettingsWindow {
    pub(super) open: bool,
    pub(super) tab: Tab,
    /// What is typed into the search field.
    pub(super) search: String,
    /// Where the window is, while it is open.
    pub(super) place: Option<egui::Rect>,
    /// The action that the next key is for.
    pub(super) key_for: Option<crate::hotkeys::Action>,
    /// What is typed as the code of the lock, and whether it was a wrong one.
    pub(super) code: String,
    pub(super) wrong_code: bool,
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
    /// The page and the panel where the reader left the guided view.
    pub(super) left: Option<(usize, usize)>,
    /// Where the panel that is read is on screen, while the view stands still.
    pub(super) lit: Option<egui::Rect>,
}

impl GuidedView {
    /// Back to the first stop of the page, with the page zoomed in on the panels again.
    pub(super) fn restart_at_first_stop(&mut self) {
        self.place = guided::Place::Panel(0);
        self.whole_page = false;
        self.pending_stop = Some(StopTarget::First);
        self.left = None;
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
            left: Default::default(),
            lit: None,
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
    /// Which end of the page to show, once its size is known.
    pub(super) align: Option<Edge>,
    /// Where the pages of the last frame come to rest, if they are larger than the window.
    pub(super) beyond: Option<egui::Rect>,
    /// Zoomed in for a look at one spot, which ends with the page.
    pub(super) spot: bool,
    /// Zoomed out since the page was drawn last.
    pub(super) smaller: bool,
    /// The size of what was drawn last, and of the room for it.
    pub(super) laid: Option<(egui::Vec2, egui::Vec2)>,
}

/// The end of a page where reading starts, and where it stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edge {
    Start,
    End,
}

impl ZoomPan {
    /// Shows the end of the page that was asked for, if it is larger than the window.
    pub(super) fn settle_at_edge(&mut self, content: egui::Vec2, room: egui::Vec2, rtl: bool) {
        let Some(edge) = self.align.take() else {
            return;
        };
        self.laid = None;
        let mut pan = (content - room).max(egui::Vec2::ZERO) * 0.5;
        if rtl {
            pan.x = -pan.x;
        }
        self.pan = if edge == Edge::Start { pan } else { -pan };
        self.glide.jump(self.zoom, self.pan);
    }

    /// Keeps the page in reach. One that was zoomed out leaves no gap at its edges, and lies in
    /// the middle if all of it fits.
    pub(super) fn keep_in_view(&mut self, content: egui::Vec2, room: egui::Vec2) {
        self.follow_room(content, room);
        let most = if std::mem::take(&mut self.smaller) {
            (content - room) * 0.5
        } else {
            (content + room) * 0.5 - egui::Vec2::splat(60.0)
        };
        let most = most.max(egui::Vec2::ZERO);
        self.pan = self.pan.clamp(-most, most);
    }

    /// When the window changes, what is at its top stays there.
    fn follow_room(&mut self, content: egui::Vec2, room: egui::Vec2) {
        let Some((old, before)) = self.laid.replace((content, room)) else {
            return;
        };
        if before == room || old.min_elem() <= 0.0 {
            return;
        }
        self.pan.x *= content.x / old.x;
        self.pan.y = if old.y > before.y + 1.0 {
            let top = (before.y - old.y) * 0.5 + self.pan.y;
            top / old.y * content.y - (room.y - content.y) * 0.5
        } else {
            // All of it was seen: it is read from its beginning.
            ((content.y - room.y) * 0.5).max(0.0)
        };
        self.smaller = true;
        self.glide.jump(self.zoom, self.pan);
    }

    /// Zooms in or out, as far as the limits allow. What is at `at`, seen from the middle of the
    /// window, stays there.
    pub(super) fn zoom_at(&mut self, factor: f32, at: egui::Vec2) {
        let before = self.zoom;
        self.zoom = (before * factor).clamp(super::navigation::MIN_ZOOM, 5.0);
        self.pan = at - (at - self.pan) * (self.zoom / before);
        self.smaller |= factor < 1.0;
    }

    /// Moves the page so that what is drawn at `at` comes to the middle of `rect`, as far as
    /// the edges of the page allow.
    pub(super) fn bring_to_middle(&mut self, at: egui::Pos2, rect: egui::Rect) {
        let off = (at - rect.center() - self.glide.pan()) / self.glide.zoom();
        self.pan = -off * self.zoom;
    }
}

impl Default for ZoomPan {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            glide: Default::default(),
            glide_on: Default::default(),
            panning: Default::default(),
            align: Default::default(),
            beyond: Default::default(),
            spot: Default::default(),
            smaller: Default::default(),
            laid: Default::default(),
        }
    }
}

/// What is drawn over or instead of the plain page: the ghost of the next page, color filters, the spoiler cover, depth, foil and the page being turned.
#[derive(Default)]
pub(super) struct Effects {
    pub(super) ghost: ghost::Renderer,
    pub(super) color_filters: crate::colorfilter::Renderer,
    pub(super) fog: fog::Renderer,
    pub(super) parallax: parallax::Renderer,
    pub(super) sway: parallax::Sway,
    pub(super) foil: crate::foil::Renderer,
    pub(super) curl: super::page_curl::PageCurl,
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
    /// Which way the next panel is cut.
    pub(super) cut_way: crate::cuts::Way,
    /// The panels cut by hand on a page before each cut, if there were any.
    pub(super) cuts_before: Vec<(usize, Option<Vec<NormRect>>)>,
    pub(super) preview: super::objects::Preview,
    /// The panel chosen with Tab, on its page.
    pub(super) by_keys: Option<(usize, NormRect)>,
    /// Enter was pressed in this frame, for that panel.
    pub(super) entered: bool,
}

impl Picking {
    /// Whether clicks pick something in the picture instead of turning pages.
    pub(super) fn is_on(&self) -> bool {
        self.tool != PickTool::None
    }

    /// Turns `tool` on, which turns any other off, or turns it off if it was on. Returns
    /// whether it is on now.
    pub(super) fn switch(&mut self, tool: PickTool) -> bool {
        self.tool = self.tool.switched(tool);
        self.tool == tool
    }

    /// Another comic is opened: the tool stays on, but what it was doing on the last one goes.
    pub(super) fn forget_comic(&mut self) {
        self.area_start = None;
        self.extract_error = None;
        self.cuts_before.clear();
        self.by_keys = None;
        self.preview.clear();
    }
}

impl Default for Picking {
    fn default() -> Self {
        Self {
            tool: PickTool::None,
            area_start: Default::default(),
            xray_requests: Default::default(),
            extract_error: Default::default(),
            cut_way: Default::default(),
            cuts_before: Default::default(),
            by_keys: None,
            entered: false,
            preview: Default::default(),
        }
    }
}

/// The windows that make something to share: cut-outs, cards and clips, with the panels
/// collected for them.
#[derive(Default)]
pub(super) struct Studios {
    pub(super) cutouts: crate::cutouts::Board,
    pub(super) cards: cards::Studio,
    /// From all comics opened so far.
    pub(super) collected: crate::clips::Collection,
    /// What was written of them, and whether the open comic was incognito then.
    pub(super) kept: (crate::clips::Collection, bool),
    /// What was collected before everything was cleared.
    pub(super) cleared: crate::clips::Collection,
    pub(super) clips: crate::clips::Studio,
    pub(super) reel: crate::reel::Studio,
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
    /// The comic that did not open just now, to go on after it.
    pub(super) failed: Option<PathBuf>,
    pub(super) resume_target: Option<(PathBuf, usize)>,
    /// The next (`true`) or previous comic is looked for in the folder of this one.
    pub(super) beside: Option<(PathBuf, bool, Receiver<Option<PathBuf>>)>,
    /// What would be resumed, but is not there now, as when its drive is not connected. It is
    /// kept for the next start unless another comic is opened.
    pub(super) away: Option<(PathBuf, usize)>,
    /// Whether that comic is there, while its drive has not answered yet.
    pub(super) looking: Option<Receiver<bool>>,
    /// Where to go in the comic being opened, once it is there.
    pub(super) spot: Option<pins::Spot>,
    /// The comic and page that were left for that.
    pub(super) spot_from: Option<(PathBuf, usize)>,
    /// The comic to open as soon as its drive answers.
    pub(super) arrival: Option<Arrival>,
    /// The page last written to disk, and when the reader moved on from it.
    pub(super) saved_place: (usize, Option<f64>),
    /// How far down that page the window started, in the scroll view.
    pub(super) saved_part: f32,
}

/// Reading without showing it in the history, the library or the stats. It ends with the
/// program, as in a web browser.
#[derive(Default)]
pub(super) struct Incognito {
    pub(super) on: bool,
    /// The open comic was opened, or read on, while it was on. It stays so until the comic is
    /// opened again, so that turning it off does not show what was just read.
    pub(super) comic: bool,
}

/// Help while reading: jumps back, reminders to rest, and the menu under the thumb.
pub(super) struct ReadingAids {
    pub(super) jumps: comfort::Jumps,
    pub(super) rest: comfort::Rest,
    pub(super) thumb_menu: comfort::ThumbMenu,
    pub(super) bar_height: f32,
    /// The introduction was closed in this frame: the click for it turns no page.
    pub(super) just_introduced: bool,
    /// When the introduction came up.
    pub(super) introducing_since: Option<f64>,
    /// Where the reader was when the better model was offered, and when that was.
    pub(super) offered_at: Option<(usize, crate::guided::Place, f64)>,
    /// Since when a picture tool has been on.
    pub(super) tool_since: Option<(PickTool, f64)>,
    /// That model is being downloaded, to be used at once.
    pub(super) detector_coming: bool,
    pub(super) badges: super::badges::Badges,
}

impl Default for ReadingAids {
    fn default() -> Self {
        Self {
            jumps: Default::default(),
            rest: Default::default(),
            thumb_menu: Default::default(),
            bar_height: 30.0,
            just_introduced: false,
            introducing_since: None,
            offered_at: None,
            detector_coming: false,
            tool_since: None,
            badges: Default::default(),
        }
    }
}

/// Around the pages: the toolbar, the about window, the status line and the window title.
pub(super) struct Chrome {
    pub(super) hud: bool,
    pub(super) about: bool,
    pub(super) shortcuts: super::shortcuts::Shortcuts,
    pub(super) status: Option<String>,
    /// Something the user has to know, as that settings cannot be saved; shown until it is closed.
    pub(super) notice: Option<String>,
    /// Said for a moment, and until when: that something was done which does not show.
    pub(super) toast: Option<(String, std::time::Instant)>,
    /// The way back from what was just taken away or put back to the start.
    pub(super) undo: Option<super::losing::Undo>,
    /// The comic and page that were left for the next one of the folder.
    pub(super) came_from: Option<(PathBuf, usize)>,
    pub(super) quitting: super::losing::Quitting,
    /// Since when something is being worked on that the reader waits for.
    pub(super) busy_since: Option<f64>,
    /// The reader does not want the model that finds balloons now.
    pub(super) no_finder_wanted: bool,
    /// The settings as they were written last, and when that was looked at.
    pub(super) saved_settings: (String, f64),
    pub(super) fullscreen_fallback: bool,
    /// The window title to set.
    pub(super) new_title: Option<String>,
    /// The list of chapters was scrolled to the current one since it was opened.
    pub(super) contents_placed: bool,
    /// The size and theme of the interface now on screen.
    pub(super) look: crate::appearance::Appearance,
}

impl Default for Chrome {
    fn default() -> Self {
        Self {
            hud: true,
            toast: Default::default(),
            undo: Default::default(),
            came_from: Default::default(),
            quitting: Default::default(),
            busy_since: None,
            no_finder_wanted: Default::default(),
            saved_settings: Default::default(),
            about: Default::default(),
            shortcuts: Default::default(),
            status: Default::default(),
            notice: Default::default(),
            fullscreen_fallback: Default::default(),
            new_title: Default::default(),
            contents_placed: Default::default(),
            look: Default::default(),
        }
    }
}

/// Where the scroll view is, and what it knows of the pages.
pub(super) struct ScrollView {
    /// In the scroll view: how far below the top of the current page the window starts, in
    /// points as drawn.
    pub(super) offset: f32,
    /// How far down the page to go, from 0 to 1, once its height is known.
    pub(super) part: Option<f32>,
    /// Where the strip was when another layout was chosen, and the page shown then: back in the
    /// scroll view, reading goes on there unless a page was turned meanwhile.
    pub(super) left: Option<(usize, f32, usize)>,
    /// Pages the scroll view drew last.
    pub(super) shown: Vec<usize>,
    /// Height of the reading area at the last frame, for scrolling by keys.
    pub(super) view_height: f32,
    /// The shape of this comic's pages has been looked at for being a long strip.
    pub(super) checked: bool,
    /// Pages scrolled up into before they were loaded, with the height taken for them, so the
    /// view can be set right when they come.
    pub(super) guesses: HashMap<usize, f32>,
}

impl ScrollView {
    /// Another comic is opened: what the strip knew of the last one's pages goes.
    pub(super) fn forget_comic(&mut self) {
        self.offset = 0.0;
        self.part = None;
        self.left = None;
        self.shown.clear();
        self.guesses.clear();
    }
}

impl Default for ScrollView {
    fn default() -> Self {
        Self {
            offset: Default::default(),
            part: Default::default(),
            left: Default::default(),
            shown: Default::default(),
            view_height: 600.0,
            checked: Default::default(),
            guesses: Default::default(),
        }
    }
}

/// What the page slider is doing: dragged, scrubbed, or moved with the wheel.
#[derive(Default)]
pub(super) struct SliderHold {
    pub(super) dragging: bool,
    /// Escape was pressed while dragging along the strip.
    pub(super) scrub_cancelled: bool,
    /// Where the plain slider was taken hold of.
    pub(super) slid_from: Option<comfort::Spot>,
    /// The page chosen with the wheel over the slider, and where the pointer was.
    pub(super) wheeled: Option<(f32, egui::Pos2)>,
    pub(super) wheeled_part: f32,
    /// The number of a page to go to, as far as it is typed.
    pub(super) typed: Option<String>,
    /// The toolbar is on screen and has the field for it.
    pub(super) in_bar: bool,
}

impl SliderHold {
    /// Another comic is opened: where the slider was taken hold of means nothing for it.
    pub(super) fn forget_comic(&mut self) {
        self.slid_from = None;
        self.typed = None;
        self.wheeled = None;
    }
}

/// Which way the pages are read.
#[derive(Default)]
pub(super) struct Direction {
    right_to_left: bool,
    /// The open comic says itself that it is read from right to left.
    marked: bool,
}

impl Direction {
    pub(super) fn rtl(&self) -> bool {
        self.right_to_left
    }

    /// The reader switched it. Returns what is usual from now on, unless that was only about a
    /// comic that says itself how it is read.
    pub(super) fn toggle(&mut self) -> Option<bool> {
        self.right_to_left = !self.right_to_left;
        (!self.marked).then_some(self.right_to_left)
    }

    /// Another comic is opened. `known` is how it was read before.
    pub(super) fn open(&mut self, marked: bool, known: Option<bool>, usual: bool) {
        self.marked = marked;
        self.right_to_left = known.unwrap_or(marked || usual);
    }
}

/// Jumping to a pin and back.
#[derive(Default)]
pub(super) struct PinJump {
    /// The page to pin as soon as it is known what is on screen.
    pub(super) asked: Option<usize>,
    /// Where the pointer was, if the panel under it is to be pinned.
    pub(super) under: Option<egui::Pos2>,
    /// The pin just jumped to, framed on the page for a moment, and since when it shows.
    pub(super) shown: Option<(Vec<pins::Part>, Option<f64>)>,
    /// The page the reader left for a pin.
    pub(super) left_for: Option<usize>,
    /// The comic the reader left for a pin in this one, and the page there.
    pub(super) left_comic: Option<(PathBuf, usize)>,
}

/// The guided view moving from one part of the page to the next.
pub(super) struct ViewMove {
    pub(super) from: NormRect,
    pub(super) to: NormRect,
    pub(super) start: f64,
}

impl ViewMove {
    /// Where the move is at `now`.
    pub(super) fn at(&self, now: f64) -> NormRect {
        let t = ((now - self.start) as f32 / guided::TRANSITION_SECONDS).clamp(0.0, 1.0);
        self.from.lerp(&self.to, guided::ease(t))
    }

    pub(super) fn is_moving(&self, now: f64) -> bool {
        (now - self.start) < f64::from(guided::TRANSITION_SECONDS) && self.from != self.to
    }

    /// Stands still on the whole page.
    pub(super) fn whole_page(&mut self) {
        self.from = NormRect::FULL;
        self.to = NormRect::FULL;
    }
}

impl Default for ViewMove {
    fn default() -> Self {
        Self {
            from: NormRect::FULL,
            to: NormRect::FULL,
            start: Default::default(),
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

    #[test]
    fn zooming_out_leaves_no_gap_beside_the_page() {
        let room = egui::vec2(1000.0, 700.0);
        let mut camera = ZoomPan {
            pan: egui::vec2(900.0, -600.0),
            ..ZoomPan::default()
        };
        camera.keep_in_view(egui::vec2(1200.0, 800.0), room);
        assert_eq!(camera.pan, egui::vec2(900.0, -600.0), "moved there by hand");
        camera.smaller = true;
        camera.keep_in_view(egui::vec2(1200.0, 800.0), room);
        assert_eq!(camera.pan, egui::vec2(100.0, -50.0));
        camera.smaller = true;
        camera.keep_in_view(egui::vec2(500.0, 600.0), room);
        assert_eq!(camera.pan, egui::Vec2::ZERO);
    }

    #[test]
    fn zooming_keeps_what_is_under_the_pointer() {
        for at in [egui::Vec2::ZERO, egui::vec2(200.0, -150.0)] {
            // Fitted to the width, with the top of the page in the window.
            let mut camera = ZoomPan {
                zoom: 2.0,
                pan: egui::vec2(-30.0, 400.0),
                ..ZoomPan::default()
            };
            let there = |camera: &ZoomPan| (at - camera.pan) / camera.zoom;
            let before = there(&camera);
            for factor in [1.25, 1.25, 0.8, 100.0] {
                camera.zoom_at(factor, at);
                let moved = (there(&camera) - before).length();
                assert!(moved < 0.01, "moved by {moved} at {}", camera.zoom);
            }
            assert_eq!(camera.zoom, 5.0, "stopped at the limit");
        }
    }

    #[test]
    fn a_page_larger_than_the_window_is_seen_from_its_start() {
        let mut camera = ZoomPan {
            align: Some(Edge::Start),
            ..ZoomPan::default()
        };
        let (content, room) = (egui::vec2(1200.0, 1500.0), egui::vec2(1000.0, 700.0));
        camera.settle_at_edge(content, room, false);
        // Moved right and down, so that the left upper corner shows.
        assert_eq!(camera.pan, egui::vec2(100.0, 400.0));
        assert_eq!(camera.glide.pan(), camera.pan);
        camera.pan = egui::vec2(3.0, 4.0);
        camera.settle_at_edge(content, room, false);
        assert_eq!(camera.pan, egui::vec2(3.0, 4.0), "only once");
        camera.align = Some(Edge::Start);
        camera.settle_at_edge(content, room, true);
        assert_eq!(camera.pan, egui::vec2(-100.0, 400.0));
        camera.align = Some(Edge::End);
        camera.settle_at_edge(egui::vec2(500.0, 1500.0), room, false);
        assert_eq!(camera.pan, egui::vec2(0.0, -400.0));
    }

    #[test]
    fn a_new_comic_starts_at_the_top_of_the_strip() {
        let mut scroll = ScrollView {
            offset: 120.0,
            shown: vec![4, 5],
            ..ScrollView::default()
        };
        scroll.guesses.insert(4, 1.5);
        scroll.forget_comic();
        assert_eq!(scroll.offset, 0.0);
        assert!(scroll.shown.is_empty() && scroll.guesses.is_empty());
    }

    #[test]
    fn right_to_left_from_a_comic_goes_with_it_but_the_readers_choice_stays() {
        let mut direction = Direction::default();
        direction.open(true, None, false);
        assert!(direction.rtl());
        assert_eq!(direction.toggle(), None, "only this comic is read so");
        direction.open(false, None, false);
        assert!(!direction.rtl(), "the comic had turned it on");
        assert_eq!(direction.toggle(), Some(true));
        direction.open(false, None, true);
        assert!(direction.rtl(), "the reader turned it on");
        direction.open(false, Some(false), true);
        assert!(!direction.rtl(), "this one was read the other way");
    }

    #[test]
    fn the_top_of_a_wide_page_stays_when_the_window_changes() {
        let mut camera = ZoomPan {
            align: Some(Edge::Start),
            ..ZoomPan::default()
        };
        let (content, room) = (egui::vec2(1000.0, 1500.0), egui::vec2(1000.0, 700.0));
        camera.settle_at_edge(content, room, false);
        camera.keep_in_view(content, room);
        assert_eq!(camera.pan.y, 400.0);
        let (content, room) = (egui::vec2(600.0, 900.0), egui::vec2(600.0, 500.0));
        camera.keep_in_view(content, room);
        assert_eq!(camera.pan.y, 200.0, "still at the top");
        // A third down the page, it stays there.
        camera.pan.y = 200.0 - 300.0;
        camera.keep_in_view(content, room);
        camera.keep_in_view(egui::vec2(1200.0, 1800.0), egui::vec2(1200.0, 700.0));
        assert_eq!(camera.pan.y, 550.0 - 600.0);
    }
}
