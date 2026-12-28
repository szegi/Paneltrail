//! Bubble pop: the speech balloon under the pointer comes forward enlarged, while the page stays
//! as it is.

use crate::geometry::{self, NormRect};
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
    /// Whether it is in the window, and not on a part of the page that is scrolled away.
    pub seen: bool,
}

impl Target {
    /// `None` when there is no need, or no room, to enlarge it.
    pub fn new(key: Key, area: NormRect, page: Rect, zoom: f32, canvas: Rect) -> Option<Self> {
        let from = area.on_screen(page);
        if !from.is_positive() {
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
            seen: canvas.contains(from.center()),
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

/// The places of `balloons` in reading order: panel by panel, and top to bottom in each.
pub fn reading_order(balloons: &[NormRect], panels: &[NormRect], rtl: bool) -> Vec<usize> {
    let panels = geometry::reading_order(panels, rtl);
    let panel_of = |balloon: &NormRect| {
        let (x, y) = balloon.center();
        let away = |p: &NormRect| {
            let (dx, dy) = (
                (p.x0 - x).max(x - p.x1).max(0.0),
                (p.y0 - y).max(y - p.y1).max(0.0),
            );
            dx * dx + dy * dy
        };
        // Many stick out of their panel, or lie between two. Of panels inside each other the
        // smaller one counts.
        let by_distance = |a: &&NormRect, b: &&NormRect| {
            let areas = (a.width() * a.height(), b.width() * b.height());
            away(a)
                .total_cmp(&away(b))
                .then(areas.0.total_cmp(&areas.1))
        };
        let nearest = panels.iter().min_by(by_distance);
        nearest.and_then(|near| panels.iter().position(|p| p == near))
    };
    let mut in_panels: Vec<(Option<usize>, Vec<usize>)> = Vec::new();
    for (i, balloon) in balloons.iter().enumerate() {
        let panel = panel_of(balloon);
        match in_panels.iter_mut().find(|(p, _)| *p == panel) {
            Some((_, inside)) => inside.push(i),
            None => in_panels.push((panel, vec![i])),
        }
    }
    in_panels.sort_by_key(|(panel, _)| *panel);
    let mut order = Vec::new();
    for (_, mut inside) in in_panels {
        let areas: Vec<NormRect> = inside.iter().map(|i| balloons[*i]).collect();
        for area in geometry::reading_order(&areas, rtl) {
            if let Some(at) = inside.iter().position(|i| balloons[*i] == area) {
                order.push(inside.remove(at));
            }
        }
    }
    order
}

/// A step to another balloon with the Tab key.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub back: bool,
    asked: f64,
    /// The page or panel was already turned for it.
    pub turned: bool,
}

/// A step that cannot be made this long, because balloons are still being looked for, is
/// given up.
const STEP_SECONDS: f64 = 6.0;

#[derive(Default)]
pub struct Pops {
    targets: Vec<Target>,
    /// The balloon that is wanted, and whether it stays until the next click.
    wanted: Option<(Key, bool)>,
    /// What the pointer is on and since when.
    over: Option<(Key, f64)>,
    /// Balloons on their way out or back, and how far they are.
    moving: Vec<(Key, f32)>,
    /// Whether the wanted one was picked with the keyboard.
    by_key: bool,
    /// The balloon to go on from with the keyboard.
    cursor: Option<Key>,
    /// The page is on its way to this one, which is not in the window yet.
    awaited: Option<Key>,
    step: Option<Step>,
}

impl Pops {
    /// Whether a balloon is enlarged, or on its way.
    pub fn is_out(&self) -> bool {
        !self.moving.is_empty()
    }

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
        self.by_key = false;
        hit.is_some() || staying.is_some()
    }

    /// Asks for the next balloon, or the one before.
    pub fn ask_step(&mut self, back: bool, now: f64) {
        self.step = Some(Step {
            back,
            asked: now,
            turned: false,
        });
    }

    /// The step that was asked for.
    pub fn step(&mut self, now: f64) -> Option<Step> {
        self.step = self.step.filter(|step| now - step.asked < STEP_SECONDS);
        self.step
    }

    /// Makes the step among `targets`, which are in reading order. Returns the balloon it
    /// leads to, or `None` when there is none left here.
    pub fn take_step(&mut self, targets: &[Target]) -> Option<Target> {
        let step = self.step.take()?;
        let from = self.wanted.map(|(key, _)| key).or(self.cursor);
        let from = from.and_then(|key| targets.iter().position(|t| t.key == key));
        let to = match (from, step.back) {
            (Some(at), false) => at + 1,
            (Some(at), true) => at.checked_sub(1)?,
            (None, false) => 0,
            (None, true) => targets.len().checked_sub(1)?,
        };
        let target = *targets.get(to)?;
        self.wanted = Some((target.key, true));
        self.cursor = Some(target.key);
        self.awaited = (!target.seen).then_some(target.key);
        self.by_key = true;
        Some(target)
    }

    /// The page or panel is being turned for a step: it ends there.
    pub fn step_on(&mut self, back: bool, now: f64) {
        self.step = Some(Step {
            back,
            asked: now,
            turned: true,
        });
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
        self.cursor = self.cursor.filter(known);
        let seen = |key: &Key| self.targets.iter().any(|t| t.key == *key && t.seen);
        self.awaited = self.awaited.filter(|key| known(key) && !seen(key));
        let awaited = self.awaited;
        self.wanted = self
            .wanted
            .filter(|(key, _)| seen(key) || awaited == Some(*key));

        let over = pointer.and_then(|pos| self.at(pos));
        if over != self.over.map(|(key, _)| key) {
            self.over = over.map(|key| (key, now));
        }
        // The mouse takes over again once it is moved to another balloon.
        if self.by_key
            && trigger == Trigger::Hover
            && over.is_some()
            && over != self.wanted.map(|(key, _)| key)
            && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
        {
            self.wanted = None;
        }
        self.by_key &= self.wanted.is_some();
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

    /// The same while the page moves to another panel: a step that led there goes on.
    pub fn pause(&mut self) {
        *self = Self {
            step: self.step,
            ..Self::default()
        };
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
    fn the_keyboard_goes_from_balloon_to_balloon() {
        let mut pops = pops();
        let targets = pops.targets.clone();
        let mut step = |back| {
            pops.ask_step(back, 1.0);
            assert!(pops.step(2.0).is_some());
            pops.take_step(&targets).map(|t| t.key.1)
        };
        assert_eq!(step(false), Some(0));
        assert_eq!(step(false), Some(1));
        // After the last one the page is turned.
        assert_eq!(step(false), None);
        assert_eq!(step(true), Some(0));
        assert_eq!(step(true), None);
        pops.ask_step(true, 1.0);
        pops.pause();
        // From a new page one goes back to its last balloon.
        assert_eq!(pops.take_step(&targets).map(|t| t.key.1), Some(1));
        pops.ask_step(false, 1.0);
        assert!(pops.step(9.0).is_none());
    }

    #[test]
    fn balloons_are_read_panel_by_panel() {
        let panels = [
            NormRect::new(0.0, 0.0, 0.48, 0.48),
            NormRect::new(0.52, 0.0, 1.0, 0.48),
            NormRect::new(0.0, 0.52, 1.0, 1.0),
        ];
        let balloons = [
            NormRect::new(0.6, 0.02, 0.8, 0.1),
            NormRect::new(0.1, 0.55, 0.3, 0.65),
            // Lower than the one beside it, but in the first panel.
            NormRect::new(0.1, 0.3, 0.3, 0.4),
            NormRect::new(0.1, 0.05, 0.3, 0.15),
        ];
        assert_eq!(reading_order(&balloons, &panels, false), [3, 2, 0, 1]);
        assert_eq!(reading_order(&balloons, &panels, true), [0, 3, 2, 1]);
        assert_eq!(reading_order(&balloons, &[], false).len(), 4);
        let twice = [balloons[0], balloons[0]];
        assert_eq!(reading_order(&twice, &panels, false), [0, 1]);
    }

    #[test]
    fn with_hovering_only_taps_count() {
        let mut pops = pops();
        assert!(!pops.take_click(pos2(250.0, 40.0), false, Trigger::Hover));
        assert!(pops.take_click(pos2(250.0, 40.0), true, Trigger::Hover));
    }
}
