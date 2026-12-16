//! Small groups of the reader's state that belong together.

use crate::comfort;
use crate::geometry::NormRect;
use crate::pins;
use std::collections::HashMap;

/// Where the scroll view is, and what it knows of the pages.
pub(super) struct ScrollView {
    /// In the scroll view: how far below the top of the current page the window starts, in
    /// points as drawn.
    pub(super) offset: f32,
    /// Pages the scroll view drew last.
    pub(super) shown: Vec<usize>,
    /// Height of the reading area at the last frame, for scrolling by keys.
    pub(super) view_height: f32,
    /// The scroll view was turned on because the comic is a long strip, and goes off again for
    /// one that is not.
    pub(super) from_comic: bool,
    /// The shape of this comic's pages has been looked at for being a long strip.
    pub(super) checked: bool,
    /// Pages scrolled up into before they were loaded, with the height taken for them, so the
    /// view can be set right when they come.
    pub(super) guesses: HashMap<usize, f32>,
}

impl Default for ScrollView {
    fn default() -> Self {
        Self {
            offset: Default::default(),
            shown: Default::default(),
            view_height: 600.0,
            from_comic: Default::default(),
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
}

/// Jumping to a pin and back.
#[derive(Default)]
pub(super) struct PinJump {
    /// The page to pin as soon as it is known what is on screen.
    pub(super) asked: Option<usize>,
    /// The pin just jumped to, framed on the page for a moment, and since when it shows.
    pub(super) shown: Option<(Vec<pins::Part>, Option<f64>)>,
    /// The page the reader left for a pin.
    pub(super) left_for: Option<usize>,
}

/// The guided view moving from one part of the page to the next.
pub(super) struct ViewMove {
    pub(super) from: NormRect,
    pub(super) to: NormRect,
    pub(super) start: f64,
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
