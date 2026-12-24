//! Riffling through a thick book with the thumb: while a key or the mouse button is held, the
//! pages go by, faster the longer it is held, and they slow down and stop for a moment where
//! something begins: a chapter, a pin, a spread.

use std::collections::BTreeSet;

/// Held this long, a press riffles instead of turning one page.
pub const HOLD: f64 = 0.3;
/// Pages a second at the start and over a brake.
const SLOWEST: f32 = 4.0;
const FASTEST: f32 = 18.0;
/// Seconds from the slowest to the fastest.
const SPEED_UP: f32 = 1.2;
/// Seconds a brake holds the pages.
const REST: f32 = 0.45;
/// A frame longer than this counts as this long, so that a stall does not skip pages.
const LONGEST_FRAME: f32 = 0.1;
/// Seconds the pages wait for one that is still loading, before they go on without it.
const WAIT: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Onwards,
    Back,
}

/// What held the button: a click of the mouse that ends a riffle must not turn a page too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hand {
    Key,
    Mouse,
}

/// How a press ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    /// Too short to riffle: one page, as a click or a key would turn.
    Tap(Hand, Way),
    /// After riffling.
    Riffled(Hand),
}

/// What one frame of riffling does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// The page to show.
    pub page: Option<usize>,
    /// The riffle began in this frame: the place it began at is worth a way back.
    pub began: bool,
}

struct Held {
    way: Way,
    hand: Hand,
    since: f64,
    last: f64,
    began: bool,
    /// Seconds of speeding up since the start or the last brake.
    run: f32,
    /// How far towards the next page.
    part: f32,
    /// Seconds a brake still holds the pages.
    rest: f32,
    /// Seconds waited for the page shown to be loaded.
    waited: f32,
}

#[derive(Default)]
pub struct Riffle {
    held: Option<Held>,
}

impl Riffle {
    /// A key or button is down. Holding on in the same way changes nothing.
    pub fn press(&mut self, way: Way, hand: Hand, now: f64) {
        if self
            .held
            .as_ref()
            .is_some_and(|held| held.way == way && held.hand == hand)
        {
            return;
        }
        self.held = Some(Held {
            way,
            hand,
            since: now,
            last: now,
            began: false,
            run: 0.0,
            part: 0.0,
            rest: 0.0,
            waited: 0.0,
        });
    }

    pub fn release(&mut self) -> Option<Release> {
        let held = self.held.take()?;
        Some(if held.began {
            Release::Riffled(held.hand)
        } else {
            Release::Tap(held.hand, held.way)
        })
    }

    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub fn hand(&self) -> Option<Hand> {
        self.held.as_ref().map(|held| held.hand)
    }

    /// Whether pages are going by.
    pub fn is_riffling(&self) -> bool {
        self.held.as_ref().is_some_and(|held| held.began)
    }

    /// Whether a brake is holding the pages now.
    pub fn is_resting(&self) -> bool {
        self.held.as_ref().is_some_and(|held| held.rest > 0.0)
    }

    /// The page shown is not loaded yet: says whether the pages wait for it. They wait a
    /// little only, so that a page that does not load is passed by.
    pub fn wait_for_page(&mut self, now: f64) -> bool {
        let Some(held) = &mut self.held else {
            return false;
        };
        if !held.began || held.waited >= WAIT {
            return false;
        }
        held.waited += ((now - held.last) as f32).clamp(0.0, LONGEST_FRAME);
        held.last = now;
        true
    }

    /// Moves on from `page` by `step` pages at a time (two for spreads). `brakes` are the
    /// pages to slow down for, as they are shown.
    pub fn step(
        &mut self,
        now: f64,
        page: usize,
        step: usize,
        total: usize,
        brakes: &BTreeSet<usize>,
    ) -> Step {
        let Some(held) = &mut self.held else {
            return Step::default();
        };
        let mut result = Step::default();
        if !held.began {
            if now - held.since < HOLD {
                return result;
            }
            held.began = true;
            held.last = now;
            result.began = true;
        }
        let seconds = ((now - held.last) as f32).clamp(0.0, LONGEST_FRAME);
        held.last = now;
        if held.rest > 0.0 {
            held.rest = (held.rest - seconds).max(0.0);
            return result;
        }
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let speed = egui::lerp(SLOWEST..=FASTEST, ease((held.run / SPEED_UP).min(1.0)));
        held.run += seconds;
        let next = |page: usize| match held.way {
            Way::Onwards => Some(page + step).filter(|next| *next < total),
            // The cover may stand alone before the first pair.
            Way::Back => (page > 0).then(|| page.saturating_sub(step)),
        };
        let mut at = page;
        let mut left = seconds;
        while left > 0.0 {
            let Some(coming) = next(at) else {
                break;
            };
            // A page that is coming up slows the thumb down before it gets there.
            let speed = if brakes.contains(&coming) {
                speed.min(SLOWEST)
            } else {
                speed
            };
            let needed = (1.0 - held.part) / speed;
            if needed > left {
                held.part += left * speed;
                break;
            }
            left -= needed;
            held.part = 0.0;
            at = coming;
            if brakes.contains(&at) {
                held.rest = REST;
                held.run = 0.0;
                break;
            }
        }
        if at != page {
            held.waited = 0.0;
        }
        result.page = (at != page).then_some(at);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f64 = 1.0 / 60.0;

    /// Holds on for `seconds` from `start`, and gives the pages shown in turn.
    fn run(
        riffle: &mut Riffle,
        start: f64,
        seconds: f64,
        page: &mut usize,
        total: usize,
        brakes: &[usize],
    ) -> Vec<usize> {
        let brakes: BTreeSet<usize> = brakes.iter().copied().collect();
        let mut seen = Vec::new();
        let mut now = start;
        while now < start + seconds {
            now += FRAME;
            if let Some(next) = riffle.step(now, *page, 1, total, &brakes).page {
                *page = next;
                seen.push(next);
            }
        }
        seen
    }

    #[test]
    fn a_short_press_turns_one_page() {
        let mut riffle = Riffle::default();
        riffle.press(Way::Onwards, Hand::Key, 0.0);
        let mut page = 5;
        assert!(run(&mut riffle, 0.0, 0.2, &mut page, 100, &[]).is_empty());
        assert_eq!(
            riffle.release(),
            Some(Release::Tap(Hand::Key, Way::Onwards))
        );
        assert_eq!(riffle.release(), None);
    }

    #[test]
    fn the_longer_it_is_held_the_faster_pages_go() {
        let mut riffle = Riffle::default();
        riffle.press(Way::Onwards, Hand::Key, 0.0);
        let mut page = 0;
        let first = run(&mut riffle, 0.0, HOLD + 0.5, &mut page, 1000, &[]).len();
        let later = run(&mut riffle, HOLD + 0.5, 0.5, &mut page, 1000, &[]).len();
        let fast = run(&mut riffle, HOLD + 1.0, 0.5, &mut page, 1000, &[]).len();
        assert!((1..=4).contains(&first), "{first}");
        assert!(later > first && fast > later, "{first} {later} {fast}");
        assert!(fast <= 10, "{fast}");
        assert_eq!(riffle.release(), Some(Release::Riffled(Hand::Key)));
    }

    #[test]
    fn pages_stop_for_a_moment_at_a_brake_and_go_on() {
        let mut riffle = Riffle::default();
        riffle.press(Way::Onwards, Hand::Mouse, 0.0);
        let mut page = 0;
        // Fast by now.
        run(&mut riffle, 0.0, HOLD + 2.0, &mut page, 1000, &[]);
        let brake = page + 6;
        let mut now = HOLD + 2.0;
        let brakes = BTreeSet::from([brake]);
        while page != brake {
            now += FRAME;
            let step = riffle.step(now, page, 1, 1000, &brakes);
            page = step.page.unwrap_or(page);
        }
        assert!(riffle.is_resting());
        let rest_begins = now;
        while riffle.is_resting() {
            now += FRAME;
            assert_eq!(riffle.step(now, page, 1, 1000, &brakes).page, None);
        }
        assert!((now - rest_begins - f64::from(REST)).abs() < 2.0 * FRAME);
        // Slowly again after it.
        let after = run(&mut riffle, now, 0.25, &mut page, 1000, &[]);
        assert!(after.len() <= 2, "{after:?}");
    }

    #[test]
    fn the_page_before_a_brake_is_passed_slowly() {
        let brakes = BTreeSet::from([50]);
        let mut riffle = Riffle::default();
        riffle.press(Way::Back, Hand::Key, 0.0);
        let mut page = 70;
        let mut now = 0.0;
        // Frames each page is shown on the way down to the brake.
        let mut frames = [0; 71];
        while page != 50 {
            now += FRAME;
            frames[page] += 1;
            page = riffle
                .step(now, page, 1, 1000, &brakes)
                .page
                .unwrap_or(page);
        }
        // Fast by page 55, slow on the last one before the brake.
        assert!(frames[51] >= 2 * frames[55], "{:?}", &frames[50..]);
    }

    #[test]
    fn riffling_stops_at_the_ends_and_goes_by_spreads() {
        let mut riffle = Riffle::default();
        riffle.press(Way::Back, Hand::Key, 0.0);
        let mut page = 3;
        let seen = run(&mut riffle, 0.0, 3.0, &mut page, 10, &[]);
        assert_eq!(seen, [2, 1, 0]);
        riffle.release();
        riffle.press(Way::Onwards, Hand::Key, 10.0);
        let brakes = BTreeSet::new();
        let (mut page, mut now, mut seen) = (0, 10.0, Vec::new());
        while now < 13.0 {
            now += FRAME;
            if let Some(next) = riffle.step(now, page, 2, 9, &brakes).page {
                page = next;
                seen.push(next);
            }
        }
        assert_eq!(seen, [2, 4, 6, 8]);
    }

    #[test]
    fn a_page_still_loading_is_waited_for_a_little() {
        let mut riffle = Riffle::default();
        riffle.press(Way::Onwards, Hand::Key, 0.0);
        let brakes = BTreeSet::new();
        assert!(!riffle.wait_for_page(0.1), "not before riffling");
        let mut now = HOLD + 0.01;
        riffle.step(now, 0, 1, 100, &brakes);
        let mut waited = 0.0;
        while riffle.wait_for_page(now + FRAME) {
            now += FRAME;
            waited += FRAME;
        }
        assert!((waited - f64::from(WAIT)).abs() < 2.0 * FRAME, "{waited}");
        // The time waited does not make the pages jump on.
        now += FRAME;
        let page = riffle.step(now, 0, 1, 100, &brakes).page;
        assert!(page.is_none_or(|page| page <= 1), "{page:?}");
    }

    #[test]
    fn the_first_frame_of_riffling_is_told() {
        let mut riffle = Riffle::default();
        riffle.press(Way::Onwards, Hand::Key, 0.0);
        let brakes = BTreeSet::new();
        assert!(!riffle.step(0.1, 0, 1, 10, &brakes).began);
        assert!(riffle.step(HOLD + 0.01, 0, 1, 10, &brakes).began);
        assert!(!riffle.step(HOLD + 0.02, 0, 1, 10, &brakes).began);
        // Pressing the other way starts again.
        riffle.press(Way::Back, Hand::Key, 1.0);
        assert_eq!(riffle.release(), Some(Release::Tap(Hand::Key, Way::Back)));
    }
}
