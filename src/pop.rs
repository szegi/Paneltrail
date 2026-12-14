//! Bubble pop: the speech balloon under the pointer comes forward enlarged, while the page stays
//! as it is.

use crate::geometry::NormRect;
use eframe::egui;
use egui::{Color32, Pos2, Rect, pos2, vec2};
use serde::{Deserialize, Serialize};

pub const ZOOM: std::ops::RangeInclusive<f32> = 1.3..=5.0;
/// How long the pointer rests on a balloon first, so that crossing the page stays calm.
const REST_SECONDS: f64 = 0.09;
const OPEN_SECONDS: f32 = 0.16;
/// Space kept to the edge of the window.
const MARGIN: f32 = 10.0;
/// Balloons that could not even grow this much are large enough to read.
const LEAST_GROWTH: f32 = 1.15;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Trigger {
    #[default]
    Hover,
    Click,
}

impl Trigger {
    pub const ALL: [Self; 2] = [Self::Hover, Self::Click];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hover => "When the pointer rests on it",
            Self::Click => "When it is clicked",
        }
    }
}

/// A balloon of a page: the page's and the balloon's number.
pub type Key = (usize, usize);

/// A balloon that can be enlarged.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub key: Key,
    /// Where it is on the page.
    pub area: NormRect,
    /// Where it is on screen, and where it goes.
    pub from: Rect,
    pub to: Rect,
}

impl Target {
    /// `None` when there is no need, or no room, to enlarge it.
    pub fn new(key: Key, area: NormRect, page: Rect, zoom: f32, canvas: Rect) -> Option<Self> {
        let from = area.on_screen(page);
        if !canvas.contains(from.center()) || !from.is_positive() {
            return None;
        }
        let room = canvas.shrink(MARGIN);
        let growth = zoom
            .min(room.width() / from.width())
            .min(room.height() / from.height());
        if growth < LEAST_GROWTH {
            return None;
        }
        let size = from.size() * growth;
        let half = size / 2.0;
        let center = from
            .center()
            .clamp(room.min + half, (room.max - half).max(room.min + half));
        Some(Self {
            key,
            area,
            from,
            to: Rect::from_center_size(center, size),
        })
    }
}

/// A balloon to draw, with the place of the whole page that puts it there.
pub struct Popped {
    pub key: Key,
    pub area: NormRect,
    pub rect: Rect,
    pub page: Rect,
    /// 0 still on the page, 1 all the way out.
    pub open: f32,
}

#[derive(Default)]
pub struct Pops {
    targets: Vec<Target>,
    /// The balloon that is wanted, and whether it stays until the next click.
    wanted: Option<(Key, bool)>,
    /// What the pointer is on and since when.
    over: Option<(Key, f64)>,
    /// Balloons on their way out or back, and how far they are.
    moving: Vec<(Key, f32)>,
}

impl Pops {
    /// The balloon whose place on the page is under `pos`, the smallest if there are several.
    fn at(&self, pos: Pos2) -> Option<Key> {
        self.targets
            .iter()
            .filter(|t| t.from.contains(pos))
            .min_by(|a, b| a.from.area().total_cmp(&b.from.area()))
            .map(|t| t.key)
    }

    /// Whether a click (or a finger's tap) is about a balloon instead of the page. Uses the
    /// places from the last frame.
    pub fn take_click(&mut self, pos: Pos2, touch: bool, trigger: Trigger) -> bool {
        if trigger == Trigger::Hover && !touch {
            return false;
        }
        let staying = self.wanted.filter(|(_, stays)| *stays).map(|(key, _)| key);
        let hit = self.at(pos);
        self.wanted = hit.filter(|key| Some(*key) != staying).map(|k| (k, true));
        hit.is_some() || staying.is_some()
    }

    /// Follows the pointer and moves the balloons on.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        targets: Vec<Target>,
        pointer: Option<Pos2>,
        trigger: Trigger,
    ) -> Vec<Popped> {
        let (now, seconds) = ctx.input(|i| (i.time, i.stable_dt.min(0.05)));
        self.targets = targets;
        let known = |key: &Key| self.targets.iter().any(|t| t.key == *key);
        self.moving.retain(|(key, _)| known(key));
        self.wanted = self.wanted.filter(|(key, _)| known(key));

        let over = pointer.and_then(|pos| self.at(pos));
        if over != self.over.map(|(key, _)| key) {
            self.over = over.map(|key| (key, now));
        }
        let stays = self.wanted.is_some_and(|(_, stays)| stays);
        if trigger == Trigger::Hover && !stays {
            match self.over {
                Some((key, since)) if now - since >= REST_SECONDS => {
                    self.wanted = Some((key, false));
                }
                Some(_) => {
                    self.wanted = None;
                    ctx.request_repaint();
                }
                None => self.wanted = None,
            }
        }

        let wanted = self.wanted.map(|(key, _)| key);
        if let Some(key) = wanted
            && !self.moving.iter().any(|(k, _)| *k == key)
        {
            self.moving.push((key, 0.0));
        }
        for (key, open) in &mut self.moving {
            let goal = f32::from(u8::from(Some(*key) == wanted));
            if *open != goal {
                let step = seconds / OPEN_SECONDS;
                *open = if goal > *open {
                    (*open + step).min(goal)
                } else {
                    (*open - step).max(goal)
                };
                ctx.request_repaint();
            }
        }
        self.moving
            .retain(|(key, open)| *open > 0.0 || Some(*key) == wanted);
        // The wanted one lies on top of those going back.
        self.moving.sort_by_key(|(key, _)| Some(*key) == wanted);
        self.moving
            .iter()
            .filter_map(|(key, open)| {
                let target = self.targets.iter().find(|t| t.key == *key)?;
                Some(popped(target, crate::guided::ease(*open)))
            })
            .collect()
    }

    /// Puts everything back at once.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Puts back a balloon that was clicked; false if there was none.
    pub fn close(&mut self) -> bool {
        self.wanted.take_if(|(_, stays)| *stays).is_some()
    }
}

fn popped(target: &Target, open: f32) -> Popped {
    let (from, to) = (target.from, target.to);
    let rect = Rect::from_min_max(from.min.lerp(to.min, open), from.max.lerp(to.max, open));
    let area = target.area;
    let page = vec2(rect.width() / area.width(), rect.height() / area.height());
    let corner = rect.min - vec2(area.x0 * page.x, area.y0 * page.y);
    Popped {
        key: target.key,
        area,
        rect,
        page: Rect::from_min_size(corner, page),
        open,
    }
}

/// Draws one enlarged balloon: `cut` along its outline, or else as a piece of the page.
pub fn draw(
    painter: &egui::Painter,
    popped: &Popped,
    cut: Option<&egui::TextureHandle>,
    page: &egui::TextureHandle,
) {
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let Popped { rect, open, .. } = *popped;
    if let Some(cut) = cut {
        // The balloon's own shape in faint black, spread out, makes a soft shadow.
        let shade = Color32::from_black_alpha((20.0 * open) as u8);
        for (reach, turns) in [(4.0, 8), (9.0, 12)] {
            for i in 0..turns {
                let angle = i as f32 / turns as f32 * std::f32::consts::TAU;
                let off = egui::Vec2::angled(angle) * reach + vec2(0.0, 4.0);
                painter.image(cut.id(), rect.translate(off * open), whole, shade);
            }
        }
        painter.image(cut.id(), rect, whole, Color32::WHITE);
    } else {
        let corner = 0.12 * rect.width().min(rect.height());
        let shadow = egui::Shadow {
            offset: [0, 4],
            blur: 18,
            spread: 2,
            color: Color32::from_black_alpha((150.0 * open) as u8),
        };
        painter.add(shadow.as_shape(rect, corner));
        let area = popped.area;
        let uv = Rect::from_min_max(pos2(area.x0, area.y0), pos2(area.x1, area.y1));
        painter.add(
            egui::epaint::RectShape::filled(rect, corner, Color32::WHITE)
                .with_texture(page.id(), uv),
        );
        painter.rect_stroke(
            rect,
            corner,
            egui::Stroke::new(1.5, Color32::from_black_alpha((200.0 * open) as u8)),
            egui::StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANVAS: Rect = Rect {
        min: pos2(0.0, 0.0),
        max: pos2(1000.0, 800.0),
    };

    fn target(index: usize, area: NormRect) -> Option<Target> {
        let page = Rect::from_min_size(pos2(200.0, 0.0), vec2(600.0, 800.0));
        Target::new((0, index), area, page, 2.5, CANVAS)
    }

    fn pops() -> Pops {
        let areas = [
            NormRect::new(0.0, 0.0, 0.2, 0.1),
            NormRect::new(0.5, 0.5, 0.7, 0.6),
        ];
        let targets = areas.into_iter().enumerate();
        Pops {
            targets: targets.filter_map(|(i, a)| target(i, a)).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn enlarged_balloons_stay_in_the_window() {
        for area in [
            NormRect::new(0.0, 0.0, 0.2, 0.1),
            NormRect::new(0.8, 0.9, 1.0, 1.0),
            NormRect::new(0.1, 0.4, 0.9, 0.5),
        ] {
            let t = target(0, area).unwrap();
            assert!(CANVAS.contains_rect(t.to), "{:?}", t.to);
            let shape = |r: Rect| r.width() / r.height();
            assert!((shape(t.to) - shape(t.from)).abs() < 0.01);
        }
    }

    #[test]
    fn large_balloons_are_left_alone() {
        assert!(target(0, NormRect::new(0.0, 0.0, 1.0, 0.95)).is_none());
    }

    #[test]
    fn the_page_moves_along() {
        let t = target(0, NormRect::new(0.5, 0.5, 0.7, 0.6)).unwrap();
        let out = popped(&t, 1.0);
        let there = t.area.on_screen(out.page);
        assert!((there.min - t.to.min).length() < 0.1 && (there.max - t.to.max).length() < 0.1);
    }

    #[test]
    fn clicks_on_balloons_do_not_turn_the_page() {
        let mut pops = pops();
        let (first, second, beside) = (pos2(250.0, 40.0), pos2(560.0, 440.0), pos2(300.0, 700.0));
        let click = Trigger::Click;
        assert!(!pops.take_click(beside, false, click));
        assert!(pops.take_click(first, false, click));
        assert_eq!(pops.wanted, Some(((0, 0), true)));
        // Another one takes its place, and a second click on it puts it back.
        assert!(pops.take_click(second, false, click));
        assert_eq!(pops.wanted, Some(((0, 1), true)));
        assert!(pops.take_click(second, false, click));
        assert_eq!(pops.wanted, None);
        // Clicking elsewhere only puts it back too.
        pops.take_click(first, false, click);
        assert!(pops.take_click(beside, false, click));
        assert!(!pops.take_click(beside, false, click));
    }

    #[test]
    fn with_hovering_only_taps_count() {
        let mut pops = pops();
        assert!(!pops.take_click(pos2(250.0, 40.0), false, Trigger::Hover));
        assert!(pops.take_click(pos2(250.0, 40.0), true, Trigger::Hover));
    }
}
