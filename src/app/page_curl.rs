//! Turning a page as paper, outside the guided view: what lay there before goes over what is there now.
//! The page can also be pulled over with the mouse. It is turned in the book as soon as it is
//! taken hold of, and turned back if it is let go too early.

use super::CbzApp;
use super::canvas::{Canvas, Drawn};
use super::groups::SpreadMode;
use crate::analysis::Generation;
use crate::curl::{self, Picture, Sheet};
use egui::{Pos2, Rect};

/// How far the pointer goes sideways before it pulls a page, in points.
const PULL: f32 = 6.0;
/// Let go after this share of the way, the page goes on by itself; before, it falls back.
const ENOUGH: f32 = 0.4;
/// Let go faster than this, in points a second, the page goes where it was thrown.
const THROW: f32 = 300.0;
/// How far the paper lags behind the hand, in seconds.
const CATCH_UP: f32 = 0.04;
/// The shortest time a page let go takes to lie down.
const SHORTEST: f32 = 0.12;

/// The page being turned, and what it needs to know of the last frame.
#[derive(Default)]
pub(super) struct PageCurl {
    /// The pages drawn last, as they lie without zoom.
    shown: Vec<Picture>,
    turn: Option<Turn>,
    /// The mouse button that is held has pulled a page already, or riffled: it pulls no other.
    spent: bool,
}

impl PageCurl {
    /// Whether a page is in the reader's hand, so that it is not decided yet which one is read.
    pub(super) fn is_held(&self) -> bool {
        let turn = self.turn.as_ref();
        turn.is_some_and(|turn| matches!(turn.motion, Motion::Held(_)))
    }
}

struct Turn {
    from: Vec<Picture>,
    onwards: bool,
    /// The page turned to. Going anywhere else ends the turn.
    to: (Generation, usize),
    double: bool,
    /// Pulled by the upper half of the page.
    from_top: bool,
    /// How much of the leaf was turned when it was drawn last.
    lifted: f32,
    /// The window's part for pages when it was first drawn.
    canvas: Option<Rect>,
    motion: Motion,
}

impl Turn {
    /// How much of the leaf is turned in the end.
    fn goal(&self) -> f32 {
        if self.onwards { 1.0 } else { 0.0 }
    }
}

/// What moves the page.
#[derive(Clone, Copy)]
enum Motion {
    /// By itself, since it was first drawn.
    Whole(Option<f64>),
    /// In the reader's hand.
    Held(Hold),
    /// Let go when so much of it was turned.
    LetGo { from: f32, since: f64 },
}

#[derive(Clone, Copy)]
struct Hold {
    pressed: Pos2,
    at: Pos2,
}

impl Hold {
    /// Where the outer edge of the leaf is pulled to. It begins at `edge` and has caught up
    /// with the pointer by the time that is at the hinge.
    fn edge(&self, edge: f32, hinge: f32) -> f32 {
        let side = (edge - hinge).signum();
        let least = 0.3 * (edge - hinge).abs();
        let reach = ((self.pressed.x - hinge) * side).max(least).max(1.0);
        let pulled = ((self.pressed.x - self.at.x) * side / reach).clamp(0.0, 1.0);
        self.at.x + (edge - self.pressed.x) * (1.0 - pulled)
    }
}

impl CbzApp {
    /// A page was turned from `left`: it is drawn as a curl from now on. Pages under the spoiler
    /// cover just change, as a page on its way would show what is still covered.
    pub(super) fn curl_from(&mut self, left: usize) {
        self.effects.curl.turn = None;
        let shown = std::mem::take(&mut self.effects.curl.shown);
        let page = self.book.page;
        if !self.may_curl() || page == left || !shown.iter().any(|p| p.page == left) {
            return;
        }
        self.effects.curl.turn = Some(Turn {
            from: shown,
            onwards: page > left,
            to: (self.book.generation, page),
            double: self.spread_mode == SpreadMode::Double,
            from_top: false,
            lifted: if page > left { 0.0 } else { 1.0 },
            canvas: None,
            motion: Motion::Whole(None),
        });
    }

    /// Pulls a page over with the mouse or a finger. Says whether drags are for that now, so
    /// that they do not move the page around.
    pub(super) fn pull_page(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        let dragged = response.dragged_by(egui::PointerButton::Primary);
        let at = response.interact_pointer_pos();
        if let Some(turn) = &mut self.effects.curl.turn
            && let Motion::Held(hold) = &mut turn.motion
        {
            if dragged {
                hold.at = at.unwrap_or(hold.at);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            } else {
                self.let_go_of_page(ui);
            }
            return true;
        }
        if !dragged {
            self.effects.curl.spent = false;
        }
        let free = self.may_curl()
            && !self.pick.is_on()
            && !self.dialog_open()
            && !self.aids.thumb_menu.is_open()
            && !self.camera.panning
            && self.camera.zoom == 1.0
            && self.camera.pan == egui::Vec2::ZERO
            && !ui.input(|i| i.modifiers.command);
        if !free || !dragged {
            return free;
        }
        self.effects.curl.spent |= self.riffle.is_riffling();
        if !self.effects.curl.spent
            && let Some(at) = at
            && let Some(pressed) = ui.input(|i| i.pointer.press_origin())
            && (at.x - pressed.x).abs() >= PULL
        {
            let onwards = (at.x < pressed.x) != self.direction.rtl();
            let from_top = pressed.y < response.rect.center().y;
            self.take_page(onwards, from_top, Hold { pressed, at });
        }
        true
    }

    /// Takes hold of the page before or after this one, if there is one and it is loaded.
    fn take_page(&mut self, onwards: bool, from_top: bool, hold: Hold) {
        let left = self.book.page;
        let page = if onwards {
            self.page_after()
        } else {
            self.page_before()
        };
        let count = match self.spread_mode {
            SpreadMode::Double => self.comic.pairs.pages_at(page, self.book.pages),
            _ => 1,
        };
        let end = (page + count).min(self.book.pages);
        let loaded = (page..end).all(|page| self.comic.textures.contains_key(&page));
        let shown = self.effects.curl.shown.iter().any(|p| p.page == left);
        if page == left || !loaded || !shown {
            return;
        }
        self.effects.curl.spent = true;
        self.go_to_page(page);
        self.curl_from(left);
        if let Some(turn) = &mut self.effects.curl.turn {
            turn.from_top = from_top;
            turn.motion = Motion::Held(hold);
        }
    }

    /// The page goes the rest of the way, or falls back to where it was.
    fn let_go_of_page(&mut self, ui: &egui::Ui) {
        let Some(mut turn) = self.effects.curl.turn.take() else {
            return;
        };
        if turn.to != (self.book.generation, self.book.page) {
            return;
        }
        // Onwards goes to the left, unless the comic is read from right to left.
        let speed = ui.input(|i| i.pointer.velocity().x);
        let speed = if turn.onwards == self.direction.rtl() {
            speed
        } else {
            -speed
        };
        let done = 1.0 - (turn.goal() - turn.lifted).abs();
        if !goes_on(done, speed)
            && let Some(left) = turn.from.first().map(|picture| picture.page)
        {
            let shown = std::mem::take(&mut self.effects.curl.shown);
            if shown.iter().any(|p| p.page == self.book.page) {
                turn.from = shown;
            }
            self.go_to_page(left);
            turn.onwards = !turn.onwards;
            turn.to.1 = self.book.page;
        }
        turn.motion = Motion::LetGo {
            from: turn.lifted,
            since: Self::now(ui.ctx()),
        };
        self.effects.curl.turn = Some(turn);
    }

    fn may_curl(&self) -> bool {
        self.settings.comfort.page_curl && !self.guide.on && !self.in_strip() && !self.covering()
    }

    /// Draws the page on its way over the pages in `drawn`. Returns the area it changed.
    pub(super) fn draw_curl(&mut self, canvas: &Canvas, drawn: &Drawn) -> Option<Rect> {
        if !self.may_curl() {
            self.effects.curl = PageCurl::default();
            return None;
        }
        let now_shown = self.pictures(canvas, drawn);
        if now_shown.is_empty() {
            // Still loading: it comes in as it is.
            self.effects.curl = PageCurl::default();
            return None;
        }
        if !now_shown.iter().any(|p| p.page == self.book.page) {
            // Turned by a click in this very frame, after the pages were drawn.
            canvas.painter.ctx().request_repaint();
            return None;
        }
        let turn = self.effects.curl.turn.take();
        let area = turn.and_then(|turn| self.draw_turn(canvas, turn, &now_shown));
        self.effects.curl.shown = now_shown;
        area
    }

    /// One frame of the turn, which is kept as long as it goes on.
    fn draw_turn(&mut self, canvas: &Canvas, mut turn: Turn, to: &[Picture]) -> Option<Rect> {
        let Canvas { rect, now, .. } = *canvas;
        let at = *turn.canvas.get_or_insert(rect);
        let still = self.camera.zoom == 1.0 && self.camera.pan == egui::Vec2::ZERO;
        let double = self.spread_mode == SpreadMode::Double;
        let here = (self.book.generation, self.book.page);
        if at != rect || !still || turn.double != double || turn.to != here {
            return None;
        }
        // Going back is the way onwards played backwards.
        let (early, late) = if turn.onwards {
            (&turn.from[..], to)
        } else {
            (to, &turn.from[..])
        };
        let rtl = self.direction.rtl();
        let lifted = match &mut turn.motion {
            Motion::Whole(started) => {
                let t = (now - *started.get_or_insert(now)) as f32 / curl::SECONDS;
                (t < 1.0).then(|| curl::lifted(t, turn.onwards))
            }
            Motion::Held(hold) => {
                let (area, hinge) = leaf(early, late, rtl)?;
                let outer = if rtl { area.left() } else { area.right() };
                let edge = if turn.onwards {
                    outer
                } else {
                    2.0 * hinge - outer
                };
                let (x, y) = (hold.edge(edge, hinge), hold.pressed.y);
                let goal = curl::lifted_to(area, hinge, rtl, turn.from_top, x, y);
                // The edge hardly moves while the paper only begins to rise, so the first
                // points of the pull would make it jump up.
                let seconds = canvas.painter.ctx().input(|i| i.stable_dt).min(0.05);
                let near = 1.0 - (-seconds / CATCH_UP).exp();
                Some(egui::lerp(turn.lifted..=goal, near))
            }
            Motion::LetGo { from, since } => {
                let goal = if turn.onwards { 1.0 } else { 0.0 };
                settle(*from, goal, (now - *since) as f32)
            }
        }?;
        let bend = Bend {
            lifted,
            onwards: turn.onwards,
            rtl,
            from_top: turn.from_top,
        };
        match (early, late) {
            ([near, leaf], [back, far]) => {
                let pages = Spread {
                    near,
                    leaf,
                    back,
                    far,
                };
                pages.draw(canvas, bend);
            }
            _ => draw_loose(canvas, early, late, bend),
        }
        canvas.painter.ctx().request_repaint();
        let pages = turn.from.iter().chain(to).map(|p| p.place);
        let area = pages.reduce(|a, b| a.union(b));
        turn.lifted = lifted;
        self.effects.curl.turn = Some(turn);
        area
    }

    /// The pages that were drawn, in reading order, as they lie without zoom.
    fn pictures(&self, canvas: &Canvas, drawn: &Drawn) -> Vec<Picture> {
        let center = canvas.rect.center();
        let unzoomed = |p: egui::Pos2| center + (p - center - canvas.pan) / canvas.zoom;
        let mut pictures: Vec<Picture> = (drawn.plain.iter().chain(&drawn.turned))
            .filter_map(|&(page, place)| {
                Some(Picture {
                    page,
                    texture: self.comic.textures.get(&page)?.clone(),
                    place: Rect::from_min_max(unzoomed(place.min), unzoomed(place.max)),
                    quarters: self.quarters(page),
                })
            })
            .collect();
        pictures.sort_by_key(|picture| picture.page);
        pictures
    }
}

/// How the leaf lies in this frame.
#[derive(Clone, Copy)]
struct Bend {
    lifted: f32,
    onwards: bool,
    rtl: bool,
    from_top: bool,
}

/// Whether a page let go lies down on the other side: it was thrown there, or `done` is enough
/// of the way. `speed` is towards the other side.
fn goes_on(done: f32, speed: f32) -> bool {
    if speed.abs() > THROW {
        speed > 0.0
    } else {
        done >= ENOUGH
    }
}

/// How much of a leaf is turned so long after it was let go, until it lies down.
fn settle(from: f32, goal: f32, seconds: f32) -> Option<f32> {
    let whole = (curl::SECONDS * (goal - from).abs()).max(SHORTEST);
    let left = 1.0 - seconds / whole;
    // Fast at first, as it comes out of a moving hand.
    (left > 0.0).then_some(goal + (from - goal) * left * left)
}

/// Where the leaf between these pages lies before it is turned, and its hinge.
fn leaf(early: &[Picture], late: &[Picture], rtl: bool) -> Option<(Rect, f32)> {
    if let ([near, leaf], [_, _]) = (early, late) {
        return Some((leaf.place, spine(near.place, leaf.place, rtl)));
    }
    let area = (early.iter().map(|p| p.place)).reduce(|a, b| a.union(b))?;
    Some((area, if rtl { area.right() } else { area.left() }))
}

/// Two pages before and two after, with one leaf between them.
struct Spread<'a> {
    near: &'a Picture,
    leaf: &'a Picture,
    /// Printed on the back of the leaf.
    back: &'a Picture,
    far: &'a Picture,
}

impl Spread<'_> {
    fn draw(&self, canvas: &Canvas, bend: Bend) {
        let Bend {
            lifted,
            onwards,
            rtl,
            from_top,
        } = bend;
        let before = spine(self.near.place, self.leaf.place, rtl);
        let after = spine(self.back.place, self.far.place, rtl);
        let hinge = egui::lerp(before..=after, lifted);
        // The pages turned to are there already. On the side that the leaf comes to or leaves
        // last, the page turned from is still to be seen.
        let (old, on_right) = if onwards {
            (self.near, rtl)
        } else {
            (self.far, !rtl)
        };
        let mut side = canvas.rect;
        if on_right {
            side.min.x = hinge;
        } else {
            side.max.x = hinge;
        }
        canvas.painter.rect_filled(side, 0.0, canvas.background);
        old.draw(canvas.painter);

        // Two pages of different size: the leaf becomes the other one on its way.
        let mut leaf = self.leaf.clone();
        leaf.place = leaf
            .place
            .lerp_towards(&mirrored(self.back.place, after), lifted);
        let sheet = Sheet {
            front: &[leaf],
            back: Some(self.back),
            hinge,
            mirrored: rtl,
            from_top,
        };
        sheet.draw(canvas.painter, lifted);
    }
}

/// A single page, or the pages before or after a last one that stands alone: they go over the
/// edge and out of sight.
fn draw_loose(canvas: &Canvas, early: &[Picture], late: &[Picture], bend: Bend) {
    let Bend {
        lifted,
        onwards,
        rtl,
        from_top,
    } = bend;
    if !onwards {
        canvas
            .painter
            .rect_filled(canvas.rect, 0.0, canvas.background);
        for picture in late {
            picture.draw(canvas.painter);
        }
    }
    let mut early = early.to_vec();
    if let [first, second] = &mut early[..] {
        // One sheet without the gap, which would show what lies under it.
        let middle = spine(first.place, second.place, rtl);
        let (left, right) = if rtl {
            (second, first)
        } else {
            (first, second)
        };
        left.place.max.x = middle;
        right.place.min.x = middle;
    }
    let places = early.iter().map(|p| p.place);
    let Some(area) = places.reduce(|a, b| a.union(b)) else {
        return;
    };
    let mut clip = canvas.painter.clip_rect();
    let hinge = if rtl { area.right() } else { area.left() };
    if rtl {
        clip.max.x = clip.max.x.min(hinge);
    } else {
        clip.min.x = clip.min.x.max(hinge);
    }
    let sheet = Sheet {
        front: &early,
        back: None,
        hinge,
        mirrored: rtl,
        from_top,
    };
    sheet.draw(&canvas.painter.with_clip_rect(clip), lifted);
}

/// The middle between two pages next to each other, the first one of which is read first.
fn spine(first: Rect, second: Rect, rtl: bool) -> f32 {
    if rtl {
        f32::midpoint(second.right(), first.left())
    } else {
        f32::midpoint(first.right(), second.left())
    }
}

fn mirrored(rect: Rect, spine: f32) -> Rect {
    let x = |x: f32| 2.0 * spine - x;
    Rect::from_x_y_ranges(x(rect.right())..=x(rect.left()), rect.y_range())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_catches_up_with_the_pointer() {
        let hold = |pressed: f32, at: f32| Hold {
            pressed: egui::pos2(pressed, 0.0),
            at: egui::pos2(at, 0.0),
        };
        // A page from 100 to 500, taken in its middle and pulled over to the left.
        assert_eq!(hold(300.0, 300.0).edge(500.0, 100.0), 500.0);
        assert_eq!(hold(300.0, 200.0).edge(500.0, 100.0), 300.0);
        assert_eq!(hold(300.0, 100.0).edge(500.0, 100.0), 100.0);
        assert_eq!(hold(300.0, 40.0).edge(500.0, 100.0), 40.0);
        // Pushed outwards it stays where it is, or beyond.
        assert!(hold(300.0, 350.0).edge(500.0, 100.0) >= 500.0);
        // The page before, out of sight at first, is pulled in from the left.
        assert_eq!(hold(150.0, 150.0).edge(-300.0, 100.0), -300.0);
        assert_eq!(hold(150.0, 300.0).edge(-300.0, 100.0), 300.0);
    }

    #[test]
    fn a_page_let_go_falls_to_one_side() {
        assert!(!goes_on(0.2, 0.0) && goes_on(0.6, 0.0));
        assert!(goes_on(0.1, 900.0), "thrown over");
        assert!(!goes_on(0.9, -900.0), "thrown back");
        assert_eq!(settle(0.3, 1.0, 0.0), Some(0.3));
        let later = settle(0.3, 1.0, 0.1).unwrap();
        assert!(later > 0.3 && later < 1.0);
        assert_eq!(settle(0.3, 1.0, 1.0), None);
        assert!(settle(0.7, 0.0, 0.1).unwrap() < 0.7);
    }

    #[test]
    fn the_leaf_of_a_spread_comes_to_lie_on_the_other_side() {
        let left = Rect::from_x_y_ranges(100.0..=397.0, 0.0..=400.0);
        let right = Rect::from_x_y_ranges(403.0..=700.0, 0.0..=400.0);
        assert_eq!(spine(left, right, false), 400.0);
        assert_eq!(spine(right, left, true), 400.0);
        assert_eq!(mirrored(left, 400.0), right);
        assert_eq!(mirrored(right, 400.0), left);
    }
}
