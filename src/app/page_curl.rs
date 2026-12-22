//! Turning a page as paper, outside the guided view: what lay there before goes over what is there now.

use super::CbzApp;
use super::canvas::{Canvas, Drawn};
use super::drawing::CANVAS_COLOR;
use super::groups::SpreadMode;
use crate::analysis::Generation;
use crate::curl::{self, Picture, Sheet};
use egui::Rect;

/// The page being turned, and what it needs to know of the last frame.
#[derive(Default)]
pub(super) struct PageCurl {
    /// The pages drawn last, as they lie without zoom.
    shown: Vec<Picture>,
    turn: Option<Turn>,
}

struct Turn {
    from: Vec<Picture>,
    onwards: bool,
    /// The page turned to. Going anywhere else ends the turn.
    to: (Generation, usize),
    double: bool,
    /// When it was first drawn, and where.
    started: Option<(f64, Rect)>,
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
            started: None,
        });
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
        let (start, at) = *turn.started.get_or_insert((now, rect));
        let t = (now - start) as f32 / curl::SECONDS;
        let still = self.camera.zoom == 1.0 && self.camera.pan == egui::Vec2::ZERO;
        let double = self.spread_mode == SpreadMode::Double;
        let here = (self.book.generation, self.book.page);
        if t >= 1.0 || at != rect || !still || turn.double != double || turn.to != here {
            return None;
        }
        let lifted = curl::lifted(t, turn.onwards);
        // Going back is the way onwards played backwards.
        let (early, late) = if turn.onwards {
            (&turn.from[..], to)
        } else {
            (to, &turn.from[..])
        };
        let rtl = self.direction.rtl();
        match (early, late) {
            ([near, leaf], [back, far]) => {
                let pages = Spread {
                    near,
                    leaf,
                    back,
                    far,
                };
                pages.draw(canvas, turn.onwards, lifted, rtl);
            }
            _ => draw_loose(canvas, early, late, turn.onwards, lifted, rtl),
        }
        canvas.painter.ctx().request_repaint();
        let pages = turn.from.iter().chain(to).map(|p| p.place);
        let area = pages.reduce(|a, b| a.union(b));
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

/// Two pages before and two after, with one leaf between them.
struct Spread<'a> {
    near: &'a Picture,
    leaf: &'a Picture,
    /// Printed on the back of the leaf.
    back: &'a Picture,
    far: &'a Picture,
}

impl Spread<'_> {
    fn draw(&self, canvas: &Canvas, onwards: bool, lifted: f32, rtl: bool) {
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
        canvas.painter.rect_filled(side, 0.0, CANVAS_COLOR);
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
        };
        sheet.draw(canvas.painter, lifted);
    }
}

/// A single page, or the pages before or after a last one that stands alone: they go over the
/// edge and out of sight.
fn draw_loose(
    canvas: &Canvas,
    early: &[Picture],
    late: &[Picture],
    onwards: bool,
    lifted: f32,
    rtl: bool,
) {
    if !onwards {
        canvas.painter.rect_filled(canvas.rect, 0.0, CANVAS_COLOR);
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
    fn the_leaf_of_a_spread_comes_to_lie_on_the_other_side() {
        let left = Rect::from_x_y_ranges(100.0..=397.0, 0.0..=400.0);
        let right = Rect::from_x_y_ranges(403.0..=700.0, 0.0..=400.0);
        assert_eq!(spine(left, right, false), 400.0);
        assert_eq!(spine(right, left, true), 400.0);
        assert_eq!(mirrored(left, 400.0), right);
        assert_eq!(mirrored(right, 400.0), left);
    }
}
