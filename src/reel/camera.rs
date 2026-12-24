//! Where the camera of the reel looks at each moment: it rests on a shot while it comes a
//! little closer, glides to the next shot on the same page, and fades over to the next page.

use super::Shot;
use crate::geometry::NormRect;
use crate::guided::ease;

/// How long the camera takes from one shot to the next.
pub const MOVE_SECONDS: f32 = 0.8;
/// A shot is shown at least this long, so that its lettering can be read.
pub const SHORTEST_REST: f32 = 1.6;
/// With few shots the reel gets shorter rather than resting longer than this.
const LONGEST_REST: f32 = 5.0;
/// How much closer the camera comes while it rests.
const PUSH: f32 = 1.07;
/// Share of the frame a shot fills at most.
const FIT: f32 = 0.92;
/// A page pixel is enlarged to at most this many pixels of a full-size reel.
const MOST_ENLARGED: f32 = 2.4;
/// A shot that fills less of the frame than this share of its side is enlarged and travelled.
const TRAVEL: f32 = 1.3;
/// But it is enlarged at most this much beyond fitting.
const MOST_TRAVEL: f32 = 2.0;
/// How far the camera draws back to keep both shots in view on a long way.
const DRAW_BACK: f32 = 0.6;
/// How much the old page goes away and the new one comes in while one fades into the other.
const FADE_ZOOM: f32 = 0.08;

/// Where the camera looks: the point of the page in the middle of the frame (0..1 across the
/// page) and how many frame pixels one page pixel takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

/// The sizes the camera works with.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    /// Of the frame, in pixels.
    pub frame: [f32; 2],
    /// Frame pixels compared with a full-size reel.
    pub scale: f32,
    /// Panels are read from right to left.
    pub rtl: bool,
}

impl Lens {
    /// The view that shows `stop` of a page `page` pixels large, as big as it fits.
    pub fn view_of(&self, stop: &NormRect, page: [f32; 2]) -> View {
        let [w, h] = self.frame;
        let (sw, sh) = (stop.width() * page[0], stop.height() * page[1]);
        let fit = if *stop == NormRect::FULL { 1.0 } else { FIT };
        let zoom = (w * fit / sw.max(1.0))
            .min(h * fit / sh.max(1.0))
            .min(MOST_ENLARGED * self.scale);
        let (x, y) = stop.center();
        self.inside(View { x, y, zoom }, page)
    }

    /// Where the camera is when it starts to rest on `stop` and when it is done: closer or a
    /// little back for a shot that fits the frame, or from one end to the other of a shot that
    /// does not, in reading order. `closer` says which way a fitting shot goes.
    fn rest_of(&self, stop: &NormRect, page: [f32; 2], closer: bool) -> (View, View) {
        let fitted = self.view_of(stop, page);
        let [w, h] = self.frame;
        let (sw, sh) = (stop.width() * page[0], stop.height() * page[1]);
        let covered = (w / sw.max(1.0)).max(h / sh.max(1.0));
        let near = covered
            .min(fitted.zoom * MOST_TRAVEL)
            .min(MOST_ENLARGED * self.scale);
        if *stop == NormRect::FULL {
            // The whole page is to be seen, up to its edges.
            return (fitted, fitted);
        }
        if near < fitted.zoom * TRAVEL {
            let pushed = View {
                zoom: fitted.zoom * PUSH,
                ..fitted
            };
            let pushed = self.inside(pushed, page);
            return if closer {
                (fitted, pushed)
            } else {
                (pushed, fitted)
            };
        }
        // Half of what the frame shows, across the page and down it.
        let half_x = w / (2.0 * near * page[0]);
        let half_y = h / (2.0 * near * page[1]);
        let ends = |low: f32, high: f32, half: f32| {
            if high - low > 2.0 * half {
                (low + half, high - half)
            } else {
                let middle = (low + high) / 2.0;
                (middle, middle)
            }
        };
        let (left, right) = ends(stop.x0, stop.x1, half_x);
        let (top, bottom) = ends(stop.y0, stop.y1, half_y);
        let (first, last) = if self.rtl {
            (right, left)
        } else {
            (left, right)
        };
        let at = |x: f32, y: f32| self.inside(View { x, y, zoom: near }, page);
        (at(first, top), at(last, bottom))
    }

    /// Moves a view so that it shows nothing beside the page where the page is large enough.
    pub fn inside(&self, view: View, page: [f32; 2]) -> View {
        let keep = |at: f32, frame: f32, side: f32| {
            let half = frame / (2.0 * view.zoom * side.max(1.0));
            if half >= 0.5 {
                0.5
            } else {
                at.clamp(half, 1.0 - half)
            }
        };
        View {
            x: keep(view.x, self.frame[0], page[0]),
            y: keep(view.y, self.frame[1], page[1]),
            zoom: view.zoom,
        }
    }
}

/// What is on screen at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub page: usize,
    pub view: View,
    /// The next page while it fades in: the page, its view and how far the fade is.
    pub fading_in: Option<(usize, View, f32)>,
}

/// The way the camera takes through the shots.
pub struct Path {
    shots: Vec<Shot>,
    /// Where the camera starts and ends its rest on each shot.
    rests: Vec<(View, View)>,
    pages: Vec<[f32; 2]>,
    lens: Lens,
    rest: f32,
}

impl Path {
    /// The first shots that fit into about `seconds`; `pages` are the sizes of the pages.
    /// With `end` it goes to all of them that fit: the reader chose the last one.
    pub fn new(shots: &[Shot], pages: &[[f32; 2]], lens: Lens, seconds: f32, end: bool) -> Self {
        let mut count = shots.len().min(super::most_shots(seconds)).max(1);
        // A reel does not end on the whole of a page it does not go into.
        while !(end && count == shots.len()) && count > 1 && shots[count - 1].stop == NormRect::FULL
        {
            count -= 1;
        }
        let shots = shots[..count.min(shots.len())].to_vec();
        let n = shots.len().max(1) as f32;
        let rest = ((seconds - (n - 1.0) * MOVE_SECONDS) / n).clamp(SHORTEST_REST, LONGEST_REST);
        let rests = shots
            .iter()
            .enumerate()
            .map(|(i, shot)| lens.rest_of(&shot.stop, pages[shot.page], i.is_multiple_of(2)))
            .collect();
        Self {
            shots,
            rests,
            pages: pages.to_vec(),
            lens,
            rest,
        }
    }

    pub fn shots(&self) -> &[Shot] {
        &self.shots
    }

    /// How many shots the camera has got to.
    pub fn shots_until(&self, time: f32) -> usize {
        let begun = (time.max(0.0) / (self.rest + MOVE_SECONDS)) as usize;
        (begun + 1).min(self.shots.len())
    }

    pub fn seconds(&self) -> f32 {
        let n = self.shots.len() as f32;
        n * self.rest + (n - 1.0).max(0.0) * MOVE_SECONDS
    }

    /// The view of a shot after a share `at` of its rest.
    fn resting(&self, shot: usize, at: f32) -> View {
        let (from, to) = self.rests[shot];
        let at = at.clamp(0.0, 1.0);
        // Travelling starts and stops gently; coming closer goes on evenly.
        let along = if from.zoom == to.zoom { ease(at) } else { at };
        let zoom = from.zoom * (to.zoom / from.zoom).powf(at);
        View {
            x: from.x + (to.x - from.x) * along,
            y: from.y + (to.y - from.y) * along,
            zoom,
        }
    }

    pub fn moment(&self, time: f32) -> Moment {
        let Some(last) = self.shots.len().checked_sub(1) else {
            return Moment {
                page: 0,
                view: View {
                    x: 0.5,
                    y: 0.5,
                    zoom: 1.0,
                },
                fading_in: None,
            };
        };
        let time = time.max(0.0);
        let shot = ((time / (self.rest + MOVE_SECONDS)) as usize).min(last);
        let into = time - shot as f32 * (self.rest + MOVE_SECONDS);
        let page = self.shots[shot].page;
        if shot == last || into <= self.rest {
            return Moment {
                page,
                view: self.resting(shot, into / self.rest),
                fading_in: None,
            };
        }
        let share = ((into - self.rest) / MOVE_SECONDS).clamp(0.0, 1.0);
        let (from, to) = (self.resting(shot, 1.0), self.resting(shot + 1, 0.0));
        let next = self.shots[shot + 1];
        if next.page != page {
            let away = View {
                zoom: from.zoom * (1.0 - FADE_ZOOM * share),
                ..from
            };
            let coming = View {
                zoom: to.zoom * (1.0 + FADE_ZOOM * (1.0 - share)),
                ..to
            };
            let size = |page: usize| self.pages[page];
            return Moment {
                page,
                view: self.lens.inside(away, size(page)),
                fading_in: Some((
                    next.page,
                    self.lens.inside(coming, size(next.page)),
                    ease(share),
                )),
            };
        }
        let size = self.pages[page];
        let both = self.shots[shot].stop.union(&next.stop);
        let back = self.lens.view_of(&both, size).zoom;
        let t = ease(share);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        // Zoom changes evenly to the eye when its logarithm does.
        let (near_a, near_b) = (from.zoom.ln(), to.zoom.ln());
        let dip = (near_a.min(near_b) - back.ln()).max(0.0) * DRAW_BACK;
        let zoom = (mix(near_a, near_b) - dip * 4.0 * t * (1.0 - t)).exp();
        let view = View {
            x: mix(from.x, to.x),
            y: mix(from.y, to.y),
            zoom,
        };
        Moment {
            page,
            view: self.lens.inside(view, size),
            fading_in: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reel::shots;

    const LENS: Lens = Lens {
        frame: [1080.0, 1920.0],
        scale: 1.0,
        rtl: false,
    };
    const PAGE: [f32; 2] = [2000.0, 3000.0];

    fn two_pages() -> Vec<Shot> {
        let top = NormRect::new(0.05, 0.05, 0.95, 0.45);
        let bottom = NormRect::new(0.05, 0.55, 0.95, 0.95);
        shots(&[vec![top, bottom], vec![top, bottom]], true)
    }

    #[test]
    fn a_reel_takes_as_long_as_asked_for() {
        let shots = two_pages();
        assert_eq!(shots.len(), 6);
        let path = Path::new(&shots, &[PAGE, PAGE], LENS, 15.0, false);
        assert!((path.seconds() - 15.0).abs() < 0.01, "{}", path.seconds());
        // Too few shots for a long reel make a shorter one, not endless rests.
        let long = Path::new(&shots, &[PAGE, PAGE], LENS, 60.0, false);
        assert!(long.seconds() < 60.0 && long.rest <= LONGEST_REST);
        // Too many are left out.
        let many: Vec<Shot> = (0..10).flat_map(|_| two_pages()).collect();
        let short = Path::new(&many, &[PAGE, PAGE], LENS, 15.0, false);
        assert!(short.rest >= SHORTEST_REST && (short.seconds() - 15.0).abs() < 0.01);
    }

    #[test]
    fn it_does_not_end_on_a_page_it_does_not_go_into() {
        let shots = two_pages();
        // Room for four shots: the fourth would be the second page, whole.
        let seconds = 4.0 * 1.8 + 3.0 * MOVE_SECONDS;
        let path = Path::new(&shots, &[PAGE, PAGE], LENS, seconds, false);
        assert_eq!(path.shots().len(), 3);
    }

    #[test]
    fn the_camera_glides_within_a_page_and_fades_to_the_next() {
        let shots = two_pages();
        let path = Path::new(&shots, &[PAGE, PAGE], LENS, 15.0, false);
        let slot = path.rest + MOVE_SECONDS;
        let whole = path.moment(0.0);
        assert!(whole.fading_in.is_none() && (whole.view.y - 0.5).abs() < 0.01);
        // Halfway to the first panel, it is between the page's middle and the panel's.
        let gliding = path.moment(path.rest + MOVE_SECONDS / 2.0);
        assert!(gliding.fading_in.is_none());
        assert!(gliding.view.y < 0.5 && gliding.view.y > path.rests[1].0.y);
        // The rest goes on where the movement ended.
        let arrived = path.moment(slot);
        let before = path.moment(slot - 0.001);
        assert!((arrived.view.zoom - before.view.zoom).abs() < 0.01);
        assert!((arrived.view.y - before.view.y).abs() < 0.001);
        // From the last panel of the first page, the second page fades in.
        let fading = path.moment(2.0 * slot + path.rest + MOVE_SECONDS / 2.0);
        let (page, _, share) = fading.fading_in.unwrap();
        assert!(fading.page == 0 && page == 1 && (share - 0.5).abs() < 0.01);
        assert_eq!(path.moment(path.seconds()).page, 1);
    }

    #[test]
    fn the_view_stays_on_the_page() {
        // A panel in the corner: the frame is wider than the panel, but not than the page.
        let corner = NormRect::new(0.0, 0.0, 0.2, 0.1);
        let view = LENS.view_of(&corner, PAGE);
        let half = LENS.frame[0] / (2.0 * view.zoom * PAGE[0]);
        assert!(half < 0.5 && (view.x - half).abs() < 1e-4);
        // A small page is never enlarged beyond the limit, and stays in the middle.
        let small = LENS.view_of(&NormRect::FULL, [200.0, 300.0]);
        assert!(small.zoom <= MOST_ENLARGED && small.x == 0.5 && small.y == 0.5);
    }

    #[test]
    fn a_wide_panel_in_a_tall_reel_is_travelled_in_reading_order() {
        let wide = NormRect::new(0.05, 0.4, 0.95, 0.6);
        let (from, to) = LENS.rest_of(&wide, PAGE, true);
        assert!(from.zoom == to.zoom && from.zoom > LENS.view_of(&wide, PAGE).zoom);
        assert!(from.x < to.x);
        let manga = Lens { rtl: true, ..LENS };
        let (from, to) = manga.rest_of(&wide, PAGE, true);
        assert!(from.x > to.x);
        // A panel that fits only comes closer, or goes back.
        let fits = NormRect::new(0.1, 0.1, 0.5, 0.6);
        let (from, to) = LENS.rest_of(&fits, PAGE, true);
        assert!(from.x == to.x && to.zoom > from.zoom);
        let (from, to) = LENS.rest_of(&fits, PAGE, false);
        assert!(to.zoom < from.zoom);
    }
}
