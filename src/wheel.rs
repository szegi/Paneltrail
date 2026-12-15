//! Turns mouse wheel and touchpad scrolling into single page (or panel) turns.

/// After a turn, scrolling is ignored this long so one flick does not race through pages.
const PAUSE_SECONDS: f64 = 0.2;
/// At the edge of a zoomed-in page the wheel has to rest this long before it turns the page.
const BREAK_SECONDS: f64 = 0.2;
/// A scroll that stalls this long starts counting from zero again.
const IDLE_SECONDS: f64 = 0.5;
/// Touchpads that report points instead of lines: this many count as one wheel notch.
const POINTS_PER_LINE: f32 = 50.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Next,
    Previous,
}

pub struct Wheel {
    /// Part of a notch scrolled so far (fine-grained wheels and touchpads).
    travelled: f32,
    last_scroll: f64,
    paused_until: f64,
    /// When a zoomed-in page moved last, or was pushed on at its edge, without a rest since.
    pushing: Option<f64>,
    /// When scrolling was last stopped at an edge.
    stopped: Option<f64>,
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            travelled: 0.0,
            last_scroll: f64::NEG_INFINITY,
            paused_until: f64::NEG_INFINITY,
            pushing: None,
            stopped: None,
        }
    }
}

impl Wheel {
    /// Feeds one frame of scrolling, in lines; positive is up, as egui reports it.
    pub fn turn(&mut self, lines: f32, now: f64) -> Option<Turn> {
        if lines == 0.0 {
            return None;
        }
        if let Some(since) = self.pushing.take()
            && now - since < BREAK_SECONDS
        {
            self.pushing = Some(now);
            self.stopped = Some(now);
            return None;
        }
        if now < self.paused_until {
            return None;
        }
        if now - self.last_scroll > IDLE_SECONDS || self.travelled * lines < 0.0 {
            self.travelled = 0.0;
        }
        self.last_scroll = now;
        self.travelled += lines;
        if self.travelled.abs() < 0.99 {
            return None;
        }
        let turn = if self.travelled < 0.0 {
            Turn::Next
        } else {
            Turn::Previous
        };
        self.hold(now);
        Some(turn)
    }

    /// Ignores scrolling for a moment, e.g. while it still moves a zoomed-in page.
    pub fn hold(&mut self, now: f64) {
        self.travelled = 0.0;
        self.paused_until = now + PAUSE_SECONDS;
    }

    /// Like `hold`, but only a new push after a rest turns the page.
    pub fn hold_until_rest(&mut self, now: f64) {
        self.hold(now);
        self.pushing = Some(now);
    }

    /// When scrolling was last stopped at the edge of a page.
    pub fn stopped(&self) -> Option<f64> {
        self.stopped
    }
}

/// Vertical scrolling in this frame, in wheel notches. Ctrl+scroll is left out: it zooms.
pub fn lines(events: &[egui::Event]) -> f32 {
    events
        .iter()
        .map(|event| match event {
            egui::Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } if !modifiers.ctrl && !modifiers.command => match unit {
                egui::MouseWheelUnit::Point => delta.y / POINTS_PER_LINE,
                egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => delta.y,
            },
            _ => 0.0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_notch_is_one_turn() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.turn(-1.0, 1.0), Some(Turn::Next));
        assert_eq!(wheel.turn(-1.0, 1.05), None);
        assert_eq!(wheel.turn(-1.0, 1.3), Some(Turn::Next));
        assert_eq!(wheel.turn(1.0, 2.0), Some(Turn::Previous));
    }

    #[test]
    fn fine_scrolling_adds_up() {
        let mut wheel = Wheel::default();
        assert_eq!(wheel.turn(-0.5, 1.0), None);
        assert_eq!(wheel.turn(-0.5, 1.1), Some(Turn::Next));
        // Stalling or changing direction starts over.
        assert_eq!(wheel.turn(-0.6, 2.0), None);
        assert_eq!(wheel.turn(-0.6, 3.0), None);
        assert_eq!(wheel.turn(0.6, 3.1), None);
    }

    #[test]
    fn scrolling_on_stops_at_the_edge_until_it_rests() {
        let mut wheel = Wheel::default();
        wheel.hold_until_rest(1.0);
        // However long one scrolls on.
        for i in 1..20 {
            assert_eq!(wheel.turn(-1.0, 1.0 + f64::from(i) * 0.1), None);
        }
        assert!(wheel.stopped().is_some_and(|at| at > 2.8));
        assert_eq!(wheel.turn(-1.0, 3.15), Some(Turn::Next));
        // The next page is an ordinary one again.
        assert_eq!(wheel.turn(-1.0, 3.4), Some(Turn::Next));
    }

    #[test]
    fn reaching_the_edge_does_not_turn_at_once() {
        let mut wheel = Wheel::default();
        wheel.hold(1.0);
        assert_eq!(wheel.turn(-1.0, 1.1), None);
        assert_eq!(wheel.turn(-1.0, 1.4), Some(Turn::Next));
    }
}
