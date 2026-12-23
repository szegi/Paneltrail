//! Pages with frames that the collected panels are put into: the templates, and which panel is
//! in which frame.

use serde::{Deserialize, Serialize};

/// Left, top, width and height.
pub(super) type Frame = [f32; 4];

/// How tall a page is by its width.
pub(super) const PAGE_HEIGHT: f32 = 1.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Template {
    TwoRows,
    ThreeRows,
    FourRows,
    WideAndTwo,
    #[default]
    TwoByTwo,
    TallAndThree,
    LargeAndThree,
    TwoOneTwo,
    TwoByThree,
    ThreeByThree,
}

impl Template {
    pub(super) const ALL: [Self; 10] = [
        Self::TwoRows,
        Self::ThreeRows,
        Self::FourRows,
        Self::WideAndTwo,
        Self::TwoByTwo,
        Self::TallAndThree,
        Self::LargeAndThree,
        Self::TwoOneTwo,
        Self::TwoByThree,
        Self::ThreeByThree,
    ];

    /// The frames in reading order, in shares of the page and without gaps.
    pub(super) fn cells(self, rtl: bool) -> Vec<Frame> {
        /// Rows of the same height with so many frames each.
        fn rows(counts: &[usize]) -> Vec<Frame> {
            let high = 1.0 / counts.len() as f32;
            let row = |(y, &count): (usize, &usize)| {
                let wide = 1.0 / count as f32;
                (0..count).map(move |x| [x as f32 * wide, y as f32 * high, wide, high])
            };
            counts.iter().enumerate().flat_map(row).collect()
        }
        let third = 1.0 / 3.0;
        let mut cells = match self {
            Self::TwoRows => rows(&[1, 1]),
            Self::ThreeRows => rows(&[1, 1, 1]),
            Self::FourRows => rows(&[1, 1, 1, 1]),
            Self::WideAndTwo => rows(&[1, 2]),
            Self::TwoByTwo => rows(&[2, 2]),
            Self::TwoOneTwo => rows(&[2, 1, 2]),
            Self::TwoByThree => rows(&[2, 2, 2]),
            Self::ThreeByThree => rows(&[3, 3, 3]),
            Self::TallAndThree => vec![
                [0.0, 0.0, 0.5, 1.0],
                [0.5, 0.0, 0.5, third],
                [0.5, third, 0.5, third],
                [0.5, 2.0 * third, 0.5, third],
            ],
            Self::LargeAndThree => vec![
                [0.0, 0.0, 1.0, 0.65],
                [0.0, 0.65, third, 0.35],
                [third, 0.65, third, 0.35],
                [2.0 * third, 0.65, third, 0.35],
            ],
        };
        if rtl {
            for [x, _, w, _] in &mut cells {
                *x = 1.0 - *x - *w;
            }
        }
        cells
    }

    pub(super) fn count(self) -> usize {
        self.cells(false).len()
    }

    /// The frames on a page that is 1 wide, with `gap` around and between them.
    pub(super) fn frames(self, rtl: bool, gap: f32) -> Vec<Frame> {
        let (wide, high) = (1.0 - gap, PAGE_HEIGHT - gap);
        (self.cells(rtl).iter())
            .map(|[x, y, w, h]| {
                [
                    gap + x * wide,
                    gap + y * high,
                    w * wide - gap,
                    h * high - gap,
                ]
            })
            .collect()
    }
}

/// Which panel is in which frame, over all pages. Frames can stay empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Slots(Vec<Option<usize>>);

impl Slots {
    pub(super) fn in_order(panels: usize) -> Self {
        Self((0..panels).map(Some).collect())
    }

    pub(super) fn get(&self, slot: usize) -> Option<usize> {
        self.0.get(slot).copied().flatten()
    }

    /// How many pages of so many frames they take.
    pub(super) fn pages(&self, frames: usize) -> usize {
        self.0.len().div_ceil(frames)
    }

    /// Changes what is in two frames; one of them may be empty.
    pub(super) fn swap(&mut self, a: usize, b: usize) {
        let needed = a.max(b) + 1;
        if self.0.len() < needed {
            self.0.resize(needed, None);
        }
        self.0.swap(a, b);
        self.trim();
    }

    /// Puts a panel into a frame, and what was there where the panel comes from.
    pub(super) fn put(&mut self, panel: usize, slot: usize) {
        if let Some(from) = self.0.iter().position(|p| *p == Some(panel)) {
            self.swap(from, slot);
        }
    }

    /// The panel is not collected any more; its frame stays empty.
    pub(super) fn remove(&mut self, panel: usize) {
        for slot in &mut self.0 {
            *slot = match *slot {
                Some(p) if p == panel => None,
                Some(p) if p > panel => Some(p - 1),
                other => other,
            };
        }
        self.trim();
    }

    /// Without the empty frames, for a page with other frames.
    pub(super) fn close_up(&mut self) {
        self.0.retain(Option::is_some);
    }

    /// Other panels are used now: `moved` tells which one each panel is, or that it is left out,
    /// and `panels` how many there are. New ones go after the others.
    pub(super) fn follow(&mut self, moved: &[Option<usize>], panels: usize) {
        self.0.retain_mut(|slot| match *slot {
            Some(panel) => {
                *slot = moved.get(panel).copied().flatten();
                slot.is_some()
            }
            None => true,
        });
        self.trim();
        for panel in 0..panels {
            if !self.0.contains(&Some(panel)) {
                self.0.push(Some(panel));
            }
        }
    }

    fn trim(&mut self) {
        while self.0.last() == Some(&None) {
            self.0.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_fill_the_page_without_touching() {
        for template in Template::ALL {
            for rtl in [false, true] {
                let area: f32 = template.cells(rtl).iter().map(|[_, _, w, h]| w * h).sum();
                assert!((area - 1.0).abs() < 0.001, "{template:?}");
                let frames = template.frames(rtl, 0.02);
                for (i, [x, y, w, h]) in frames.iter().enumerate() {
                    assert!(*x > 0.019 && *y > 0.019 && *w > 0.1 && *h > 0.1);
                    assert!(x + w < 0.981 && y + h < PAGE_HEIGHT - 0.019);
                    let apart =
                        |[a, b, c, d]: &Frame| a + c < *x || x + w < *a || b + d < *y || y + h < *b;
                    assert!(frames[..i].iter().all(apart), "{template:?}");
                }
            }
        }
        // The first frame of a manga page is on the right.
        assert!(Template::TwoByTwo.cells(true)[0][0] > 0.4);
    }

    #[test]
    fn panels_move_between_frames() {
        let mut slots = Slots::in_order(3);
        slots.swap(0, 2);
        assert_eq!(slots.0, [Some(2), Some(1), Some(0)]);
        // Into an empty frame on the next page of four.
        slots.put(1, 5);
        assert_eq!(slots.0, [Some(2), None, Some(0), None, None, Some(1)]);
        assert_eq!(
            (slots.pages(4), slots.get(1), slots.get(9)),
            (2, None, None)
        );
        slots.remove(1);
        assert_eq!(slots.0, [Some(1), None, Some(0)]);
        slots.close_up();
        assert_eq!(slots.0, [Some(1), Some(0)]);
        // The first panel is left out, and then used again.
        slots.follow(&[None, Some(0)], 1);
        assert_eq!(slots.0, [Some(0)]);
        slots.follow(&[Some(1)], 2);
        assert_eq!(slots.0, [Some(1), Some(0)]);
    }
}
