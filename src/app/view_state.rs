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

impl ScrollView {
    /// Another comic is opened: what the strip knew of the last one's pages goes. Whether the
    /// view was turned on by the comic stays, as the next comic decides that.
    pub(super) fn forget_comic(&mut self) {
        self.offset = 0.0;
        self.shown.clear();
        self.guesses.clear();
    }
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

impl SliderHold {
    /// Another comic is opened: where the slider was taken hold of means nothing for it.
    pub(super) fn forget_comic(&mut self) {
        self.slid_from = None;
        self.wheeled = None;
    }
}

/// Which way the pages are read, and who chose it.
#[derive(Default)]
pub(super) struct Direction {
    right_to_left: bool,
    /// Right to left was turned on because the comic says it is read so, and goes off again
    /// for one that does not.
    from_comic: bool,
}

impl Direction {
    pub(super) fn rtl(&self) -> bool {
        self.right_to_left
    }

    /// The reader switched it: it stays for the comics after this one.
    pub(super) fn toggle(&mut self) {
        self.right_to_left = !self.right_to_left;
        self.from_comic = false;
    }

    /// A comic was opened that says whether it is read right to left. Right to left that a
    /// comic turned on goes off for one that does not say so; what the reader chose stays.
    pub(super) fn follow_comic(&mut self, right_to_left: bool) {
        if right_to_left && !self.right_to_left {
            *self = Self {
                right_to_left: true,
                from_comic: true,
            };
        } else if !right_to_left && self.from_comic {
            *self = Self::default();
        }
    }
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

impl ViewMove {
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
    fn a_new_comic_starts_at_the_top_of_the_strip() {
        let mut scroll = ScrollView {
            offset: 120.0,
            shown: vec![4, 5],
            from_comic: true,
            ..ScrollView::default()
        };
        scroll.guesses.insert(4, 1.5);
        scroll.forget_comic();
        assert_eq!(scroll.offset, 0.0);
        assert!(scroll.shown.is_empty() && scroll.guesses.is_empty());
        assert!(scroll.from_comic, "the next comic decides that");
    }

    #[test]
    fn right_to_left_from_a_comic_goes_with_it_but_the_readers_choice_stays() {
        let mut direction = Direction::default();
        direction.follow_comic(true);
        assert!(direction.rtl());
        direction.follow_comic(false);
        assert!(!direction.rtl(), "the comic had turned it on");
        direction.toggle();
        direction.follow_comic(false);
        assert!(direction.rtl(), "the reader turned it on");
        direction.follow_comic(true);
        direction.follow_comic(false);
        assert!(direction.rtl());
    }
}
