//! Rectangles on a page, measured in shares of its width and height (0..1), and what the rest of
//! Paneltrail asks about them: what covers what, and in which order they are read.

use serde::{Deserialize, Serialize};

/// Share of a box that has to lie in a bigger one to belong to it.
const INSIDE: f32 = 0.75;
/// Two boxes stand side by side when their heights share at least this much of the lower one.
const SIDE_BY_SIDE: f32 = 0.5;
/// Points per axis that are looked at to measure how much of a box others cover.
const SAMPLES: usize = 40;
/// A guessed panel is news as long as less than this of it was found already.
const KNOWN: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct NormRect {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl NormRect {
    pub const FULL: Self = Self {
        x0: 0.0,
        y0: 0.0,
        x1: 1.0,
        y1: 1.0,
    };

    /// The rectangle between two opposite corners, in any order.
    pub fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        let sorted = |a: f32, b: f32| if b < a { (b, a) } else { (a, b) };
        let ((x0, x1), (y0, y1)) = (sorted(x0, x1), sorted(y0, y1));
        Self { x0, y0, x1, y1 }
    }

    pub fn clamped(self) -> Self {
        let [x0, y0, x1, y1] = [self.x0, self.y0, self.x1, self.y1].map(|v| v.clamp(0.0, 1.0));
        Self::new(x0, y0, x1, y1)
    }

    pub fn width(&self) -> f32 {
        (self.x1 - self.x0).max(0.0)
    }

    pub fn height(&self) -> f32 {
        (self.y1 - self.y0).max(0.0)
    }

    pub fn area(&self) -> f32 {
        self.width() * self.height()
    }

    pub fn center(&self) -> (f32, f32) {
        (
            self.x0 + (self.x1 - self.x0) / 2.0,
            self.y0 + (self.y1 - self.y0) / 2.0,
        )
    }

    pub fn contains_point(&self, x: f32, y: f32) -> bool {
        (self.x0..=self.x1).contains(&x) && (self.y0..=self.y1).contains(&y)
    }

    pub fn intersection_area(&self, other: &Self) -> f32 {
        shared((self.x0, self.x1), (other.x0, other.x1))
            * shared((self.y0, self.y1), (other.y0, other.y1))
    }

    /// Shared area as a share of everything the two cover: 1 for the same box, 0 for strangers.
    pub fn iou(&self, other: &Self) -> f32 {
        let both = self.intersection_area(other);
        let all = self.area() + other.area() - both;
        if all > 0.0 { both / all } else { 0.0 }
    }

    /// The smallest rectangle around both.
    pub fn union(&self, other: &Self) -> Self {
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    /// Moves every edge outwards (inwards when negative), up to the edge of the page.
    pub fn inflate(&self, by: f32) -> Self {
        Self::new(self.x0 - by, self.y0 - by, self.x1 + by, self.y1 + by).clamped()
    }

    /// True for a box that belongs to the bigger `whole`.
    pub fn is_part_of(&self, whole: &Self) -> bool {
        whole.area() > self.area() && self.intersection_area(whole) >= self.area() * INSIDE
    }

    /// How much of this box the `others` cover together, 0..1.
    pub fn covered_by(&self, others: &[Self]) -> f32 {
        let step =
            |from: f32, length: f32, i: usize| from + length * (i as f32 + 0.5) / SAMPLES as f32;
        let hits = (0..SAMPLES * SAMPLES)
            .filter(|i| {
                let x = step(self.x0, self.width(), i % SAMPLES);
                let y = step(self.y0, self.height(), i / SAMPLES);
                others.iter().any(|o| o.contains_point(x, y))
            })
            .count();
        hits as f32 / (SAMPLES * SAMPLES) as f32
    }

    pub fn lerp(&self, to: &Self, t: f32) -> Self {
        let between = |a: f32, b: f32| egui::lerp(a..=b, t);
        Self {
            x0: between(self.x0, to.x0),
            y0: between(self.y0, to.y0),
            x1: between(self.x1, to.x1),
            y1: between(self.y1, to.y1),
        }
    }

    /// Where this part of the page is on screen, when the whole page is drawn at `page`.
    pub fn on_screen(&self, page: egui::Rect) -> egui::Rect {
        let at = |x: f32, y: f32| page.min + egui::vec2(x, y) * page.size();
        egui::Rect {
            min: at(self.x0, self.y0),
            max: at(self.x1, self.y1),
        }
    }
}

/// Length that two stretches of a line have in common.
fn shared(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.1.min(b.1) - a.0.max(b.0)).max(0.0)
}

/// `found` panels together with those `guesses` that show a part of the page nothing was found in.
pub fn with_missed_panels(mut found: Vec<NormRect>, guesses: &[NormRect]) -> Vec<NormRect> {
    let known = found.len();
    for guess in guesses {
        let surrounds = found[..known].iter().any(|f| {
            let (x, y) = f.center();
            guess.contains_point(x, y)
        });
        if !surrounds && guess.covered_by(&found[..known]) < KNOWN {
            found.push(*guess);
        }
    }
    found
}

/// Sorts boxes the way a comic is read. Every two boxes are compared on their own: side by side,
/// the reading direction decides, otherwise the higher one goes first. Then the box that nothing
/// left over has to precede is taken, again and again.
pub fn reading_order(boxes: &[NormRect], rtl: bool) -> Vec<NormRect> {
    let mut left: Vec<NormRect> = boxes.to_vec();
    let mut order = Vec::with_capacity(left.len());
    while !left.is_empty() {
        let waits_for = |i: usize| {
            let others = left.iter().enumerate().filter(|(j, _)| *j != i);
            others
                .filter(|(_, other)| goes_before(other, &left[i], rtl))
                .count()
        };
        // Nothing to wait for; in a circle, the one that waits for the fewest.
        let next = (0..left.len()).min_by(|&a, &b| {
            let high = left[a].y0.total_cmp(&left[b].y0);
            waits_for(a).cmp(&waits_for(b)).then(high)
        });
        order.push(left.remove(next.unwrap_or(0)));
    }
    order
}

fn goes_before(a: &NormRect, b: &NormRect, rtl: bool) -> bool {
    // An inset is read after the picture it lies on.
    if b.is_part_of(a) || a.is_part_of(b) {
        return b.is_part_of(a);
    }
    let ((ax, ay), (bx, by)) = (a.center(), b.center());
    let beside = shared((a.y0, a.y1), (b.y0, b.y1)) / a.height().min(b.height()).max(1e-6);
    let stacked = shared((a.x0, a.x1), (b.x0, b.x1)) / a.width().min(b.width()).max(1e-6);
    if beside >= SIDE_BY_SIDE && beside > stacked && ax != bx {
        (ax < bx) != rtl
    } else {
        ay < by
    }
}

/// Drops every box that a surer one already stands for.
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
pub fn non_max_suppression(mut scored: Vec<(NormRect, f32)>, overlap: f32) -> Vec<NormRect> {
    let mut sure = Vec::new();
    while let Some(best) = (0..scored.len()).max_by(|&a, &b| scored[a].1.total_cmp(&scored[b].1)) {
        let (kept, _) = scored.swap_remove(best);
        scored.retain(|(other, _)| other.iou(&kept) < overlap);
        sure.push(kept);
    }
    sure
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> NormRect {
        NormRect::new(x0, y0, x1, y1)
    }

    #[test]
    fn rows_are_read_in_the_reading_direction() {
        let (left, right) = (rect(0.0, 0.0, 0.49, 0.5), rect(0.51, 0.02, 1.0, 0.5));
        let below = rect(0.0, 0.52, 1.0, 1.0);
        let boxes = [below, right, left];
        assert_eq!(reading_order(&boxes, false), [left, right, below]);
        assert_eq!(reading_order(&boxes, true), [right, left, below]);
    }

    #[test]
    fn a_tall_panel_is_read_before_or_after_the_stack_beside_it() {
        let tall = rect(0.0, 0.0, 0.3, 1.0);
        let stack = [rect(0.32, 0.0, 1.0, 0.48), rect(0.32, 0.5, 1.0, 1.0)];
        let boxes = [stack[1], tall, stack[0]];
        assert_eq!(reading_order(&boxes, false), [tall, stack[0], stack[1]]);
        assert_eq!(reading_order(&boxes, true), [stack[0], stack[1], tall]);
    }

    #[test]
    fn insets_follow_their_picture() {
        let picture = rect(0.0, 0.0, 1.0, 0.6);
        let inset = rect(0.0, 0.0, 0.2, 0.2);
        let below = rect(0.0, 0.62, 1.0, 1.0);
        let order = reading_order(&[inset, below, picture], false);
        assert_eq!(order, [picture, inset, below]);
    }

    #[test]
    fn only_new_panels_are_added() {
        let found = vec![rect(0.0, 0.0, 0.5, 0.5)];
        let again = rect(0.0, 0.0, 0.5, 0.52);
        let around = rect(0.0, 0.0, 1.0, 0.9);
        let new = rect(0.5, 0.5, 1.0, 1.0);
        let all = with_missed_panels(found.clone(), &[again, around, new]);
        assert_eq!(all, [found[0], new]);
    }

    #[test]
    fn the_surest_of_similar_boxes_stays() {
        let (a, b) = (rect(0.0, 0.0, 0.5, 0.5), rect(0.01, 0.0, 0.5, 0.5));
        let other = rect(0.6, 0.6, 1.0, 1.0);
        let kept = non_max_suppression(vec![(a, 0.5), (other, 0.4), (b, 0.9)], 0.5);
        assert_eq!(kept, [b, other]);
    }

    #[test]
    fn coverage_counts_shared_parts_once() {
        let halves = [rect(0.0, 0.0, 0.5, 1.0), rect(0.0, 0.0, 0.5, 0.5)];
        assert!((NormRect::FULL.covered_by(&halves) - 0.5).abs() < 0.02);
    }
}
