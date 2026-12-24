//! The page slider as a deck of cards: pointing at the strip along the bottom of the window fans
//! the pages out above the pointer, tilted like the folds of an accordion. Letting go opens the
//! page in the middle.

use eframe::egui;
use egui::{Color32, Mesh, Pos2, Rect, Stroke, TextureId, Vec2, pos2, vec2};

/// Height of a card as a share of the window, and its limits.
const HEIGHT: f32 = 0.27;
const HEIGHTS: std::ops::RangeInclusive<f32> = 110.0..=270.0;
/// Cards drawn on each side.
const MOST_CARDS: usize = 14;
/// Tilt of the cards beside the middle one, and what each further one adds.
const TILT: f32 = 0.95;
const MORE_TILT: f32 = 0.02;
/// Distance of the eye in card heights; nearer makes the perspective stronger.
const EYE: f32 = 3.2;
/// Upright slices a card is drawn in. A card is turned around an upright axis, so each slice
/// has straight sides and the picture is not distorted.
const SLICES: usize = 10;
/// The spring that pulls the pages along: how hard, and how much it is slowed down. A little
/// less than it takes to stop dead, so they swing past and settle.
const PULL: f32 = 260.0;
const BRAKE: f32 = 25.0;
const OPEN_SECONDS: f32 = 0.16;
const CLOSE_SECONDS: f32 = 0.22;
const EMPTY_CARD: Color32 = Color32::from_gray(70);
const ACCENT: Color32 = Color32::from_rgb(255, 170, 40);

/// The face of a card.
pub enum Face {
    Picture(TextureId, Vec2),
    /// Not loaded yet.
    Empty,
    /// A page that was not read yet, while spoilers are covered.
    Back,
}

/// Where the pointer is on the strip.
#[derive(Clone, Copy)]
pub struct Aim {
    /// Place among the pages; 2.5 is between the third and the fourth.
    pub at: f32,
    pub x: f32,
    /// Top of the strip.
    pub top: f32,
}

#[derive(Default)]
pub struct Accordion {
    aim: Option<Aim>,
    /// The last aim, for folding up.
    last: Option<Aim>,
    /// The page in the middle and how fast it changes, in pages a second.
    at: f32,
    speed: f32,
    /// 0 folded, 1 fanned out.
    open: f32,
    rtl: bool,
    /// Where the cards of the last frame are, the one in front last.
    cards: Vec<(usize, Rect)>,
    /// A page was picked: the fan folds, wherever the pointer is.
    picked: bool,
}

impl Accordion {
    /// To be called in every frame in which the pointer is on the strip.
    pub fn point(&mut self, aim: Aim, rtl: bool) {
        self.aim = Some(aim);
        self.picked = false;
        self.rtl = rtl;
    }

    pub fn is_visible(&self) -> bool {
        self.open > 0.0 || self.aim.is_some()
    }

    /// The fan closes over the page that was picked.
    pub fn release(&mut self, page: usize) {
        self.aim = None;
        self.picked = true;
        if let Some(last) = &mut self.last {
            last.at = page as f32;
        }
    }

    /// Where the pointer can go from the strip without the fan folding: the cards in the middle
    /// and the way to them.
    pub fn reach(&self) -> Option<Rect> {
        let top = self.last.filter(|_| self.open > 0.5 && !self.picked)?.top;
        let front = self.cards.len().saturating_sub(3);
        let cards = self.cards[front..].iter().map(|(_, card)| *card);
        let all = cards.reduce(Rect::union)?;
        Some(all.with_max_y(top.max(all.top())))
    }

    /// Keeps the fan as it is while the pointer is on its cards.
    pub fn hold(&mut self) {
        self.aim = self.aim.or(self.last);
    }

    /// The page on the card at a point.
    pub fn card_at(&self, at: Pos2) -> Option<usize> {
        let mut cards = self.cards.iter().rev();
        cards
            .find(|(_, card)| card.contains(at))
            .map(|(page, _)| *page)
    }

    /// Moves the cards and draws them on `painter`. `face` gives the pages' pictures, and
    /// `aspect` is the usual width of a page divided by its height.
    pub fn draw(
        &mut self,
        painter: &egui::Painter,
        window: Rect,
        total: usize,
        aspect: f32,
        opaque: bool,
        face: impl Fn(usize) -> Face,
    ) -> Option<Rect> {
        let aim = self.aim.take();
        let aimed = aim.is_some();
        if aim.is_some() {
            if self.open <= 0.0 {
                // The deck opens right where the pointer is.
                (self.at, self.speed) = (aim.map_or(0.0, |a| a.at), 0.0);
            }
            self.last = aim;
        }
        let aim = self.last.filter(|_| total > 0)?;
        let seconds = painter.ctx().input(|i| i.stable_dt).min(0.05);
        let before = (self.at, self.open);
        self.open = if aimed {
            (self.open + seconds / OPEN_SECONDS).min(1.0)
        } else {
            (self.open - seconds / CLOSE_SECONDS).max(0.0)
        };
        if self.open <= 0.0 {
            self.last = None;
            self.cards.clear();
            return None;
        }
        let goal = if aimed { detent(aim.at) } else { aim.at };
        (self.at, self.speed) = spring(self.at, self.speed, goal, seconds, PULL, BRAKE);
        self.at = self.at.clamp(-0.4, total as f32 - 0.6);
        if before != (self.at, self.open) {
            painter.ctx().request_repaint();
        }

        let spread = crate::guided::ease(self.open);
        let height = (window.height() * HEIGHT).clamp(*HEIGHTS.start(), *HEIGHTS.end());
        let half = height * aspect.clamp(0.4, 1.8) / 2.0;
        let middle = pos2(
            aim.x
                .max(window.left() + half + 8.0)
                .min(window.right() - half - 8.0),
            aim.top - 34.0 - height / 2.0 + (1.0 - spread) * height * 0.35,
        );
        let backdrop = Rect::from_min_max(
            pos2(window.left(), middle.y - height * 0.75),
            pos2(window.right(), aim.top),
        );
        shade(painter, backdrop, if opaque { 255 } else { 215 }, spread);

        let nearest = self.at.round().max(0.0) as usize;
        let nearest = nearest.min(total - 1);
        let first = nearest.saturating_sub(MOST_CARDS);
        let last = (nearest + MOST_CARDS).min(total - 1);
        let mut pages: Vec<usize> = (first..=last).collect();
        // The ones further away lie under the others.
        pages.sort_by(|a, b| {
            let away = |p: usize| (p as f32 - self.at).abs();
            away(*b).total_cmp(&away(*a))
        });
        self.cards.clear();
        for page in pages {
            let mut off = page as f32 - self.at;
            if self.rtl {
                off = -off;
            }
            let near = (1.0 - off.abs()).clamp(0.0, 1.0);
            let fade = (MOST_CARDS as f32 - off.abs()).clamp(0.0, 1.0) * spread;
            let face = face(page);
            let aspect = match &face {
                Face::Picture(_, size) => (size.x / size.y.max(1.0)).clamp(0.4, 1.8),
                _ => aspect.clamp(0.4, 1.8),
            };
            let card = Card::new(middle, vec2(height * aspect, height), off, spread);
            self.cards.push((page, card.bounds()));
            card.draw(painter, &face, page, near, fade);
        }
        Some(backdrop)
    }

    /// The page that letting go would open, and where to write its number.
    pub fn label(&self) -> Option<(usize, Pos2)> {
        let aim = self.last?;
        Some((
            aim.at.round().max(0.0) as usize,
            pos2(aim.x, aim.top - 17.0),
        ))
    }

    pub fn opening(&self) -> f32 {
        self.open
    }
}

/// Holds the pages back a little at each one, so they click into place under the pointer.
fn detent(at: f32) -> f32 {
    let page = at.round();
    let off = at - page;
    page + 4.0 * off * off * off
}

/// One step of a spring from `at` to `goal`: how hard it pulls, and how much it is slowed down.
pub fn spring(
    mut at: f32,
    mut speed: f32,
    goal: f32,
    seconds: f32,
    pull: f32,
    brake: f32,
) -> (f32, f32) {
    // Small steps keep it calm on slow screens.
    const STEPS: usize = 8;
    let step = seconds / STEPS as f32;
    for _ in 0..STEPS {
        speed += ((goal - at) * pull - speed * brake) * step;
        at += speed * step;
    }
    if (goal - at).abs() < 0.002 && speed.abs() < 0.02 {
        (goal, 0.0)
    } else {
        (at, speed)
    }
}

/// A card in space, ready to draw.
struct Card {
    /// Top and bottom of each upright line between the slices, from left to right.
    lines: [[Pos2; 2]; SLICES + 1],
}

impl Card {
    /// `off` is the distance from the middle in pages, negative to the left.
    fn new(middle: Pos2, size: Vec2, off: f32, spread: f32) -> Self {
        let (side, away) = (off.signum(), off.abs());
        let near = crate::guided::ease(away.min(1.0));
        let beyond = (away - 1.0).max(0.0);
        // Close together beside the middle one, and closer still further out.
        let width = size.y * 0.7;
        let x = side * spread * width * (0.78 * near + 0.30 * (1.0 - 0.87f32.powf(beyond)) / 0.13);
        let depth = spread * size.y * (0.35 * near + 0.07 * beyond);
        let turn = side * spread * (TILT * near + MORE_TILT * beyond);
        let eye = EYE * size.y;
        let lines = std::array::from_fn(|i| {
            let along = (i as f32 / SLICES as f32 - 0.5) * size.x;
            // The outer edge comes towards the reader, as in an open accordion.
            let z = depth - along * turn.sin() * 0.9;
            let scale = eye / (eye + z);
            let x = middle.x + (x + along * turn.cos()) * scale;
            let half = size.y / 2.0 * scale;
            // All cards stand on the same ground.
            let ground = middle.y + size.y / 2.0 - (1.0 - scale) * size.y * 0.35;
            [pos2(x, ground - 2.0 * half), pos2(x, ground)]
        });
        Self { lines }
    }

    fn bounds(&self) -> Rect {
        let points: Vec<Pos2> = self.lines.iter().flatten().copied().collect();
        Rect::from_points(&points)
    }

    fn draw(&self, painter: &egui::Painter, face: &Face, page: usize, near: f32, fade: f32) {
        let light = 0.5 + 0.5 * near;
        let shaded = |color: Color32| {
            let part = |v: u8| (f32::from(v) * light) as u8;
            let dark = Color32::from_rgb(part(color.r()), part(color.g()), part(color.b()));
            dark.gamma_multiply(fade)
        };
        let (texture, color) = match face {
            Face::Picture(texture, _) => (*texture, shaded(Color32::WHITE)),
            Face::Empty => (TextureId::default(), shaded(EMPTY_CARD)),
            Face::Back => (TextureId::default(), shaded(Color32::from_rgb(58, 66, 92))),
        };
        let plain = !matches!(face, Face::Picture(..));
        let mut mesh = Mesh::with_texture(texture);
        for (i, line) in self.lines.iter().enumerate() {
            for (end, &pos) in line.iter().enumerate() {
                let uv = if plain {
                    egui::epaint::WHITE_UV
                } else {
                    pos2(i as f32 / SLICES as f32, end as f32)
                };
                mesh.vertices.push(egui::epaint::Vertex { pos, uv, color });
            }
            if i > 0 {
                let at = 2 * i as u32;
                mesh.add_triangle(at - 2, at - 1, at);
                mesh.add_triangle(at - 1, at, at + 1);
            }
        }
        painter.add(mesh);
        // Also smooths the slanted edges.
        let [first, last] = [self.lines[0], self.lines[SLICES]];
        let outline = vec![first[0], last[0], last[1], first[1]];
        let stroke = if near > 0.5 {
            Stroke::new(2.0, ACCENT.gamma_multiply(fade))
        } else {
            Stroke::new(1.0, Color32::from_gray(25).gamma_multiply(fade))
        };
        painter.add(egui::Shape::closed_line(outline, stroke));
        if plain {
            let center = first[0] + (last[1] - first[0]) / 2.0;
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                page + 1,
                egui::FontId::proportional(18.0),
                shaded(Color32::WHITE),
            );
        }
    }
}

/// Darkens the picture behind the cards, more towards the strip.
fn shade(painter: &egui::Painter, area: Rect, most: u8, shown: f32) {
    let dark = |alpha: u8| Color32::from_black_alpha((f32::from(alpha) * shown) as u8);
    let solid = area.top() + area.height() * 0.25;
    let mut mesh = Mesh::default();
    for (y, alpha) in [(area.top(), 0), (solid, most), (area.bottom(), most)] {
        mesh.colored_vertex(pos2(area.left(), y), dark(alpha));
        mesh.colored_vertex(pos2(area.right(), y), dark(alpha));
    }
    for row in [0, 2] {
        mesh.add_triangle(row, row + 1, row + 2);
        mesh.add_triangle(row + 1, row + 2, row + 3);
    }
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(off: f32) -> Card {
        Card::new(pos2(500.0, 300.0), vec2(140.0, 200.0), off, 1.0)
    }

    fn middle(card: &Card) -> f32 {
        card.lines[SLICES / 2][0].x
    }

    fn heights(card: &Card) -> [f32; 2] {
        [card.lines[0], card.lines[SLICES]].map(|[top, bottom]| bottom.y - top.y)
    }

    #[test]
    fn the_middle_card_faces_the_reader() {
        let card = card(0.0);
        assert_eq!(heights(&card), [200.0, 200.0]);
        let width = card.lines[SLICES][0].x - card.lines[0][0].x;
        assert!((width - 140.0).abs() < 0.01);
    }

    #[test]
    fn the_others_turn_away_to_both_sides() {
        let (left, right) = (heights(&card(-2.0)), heights(&card(2.0)));
        assert!(left[0] > left[1] + 10.0, "{left:?}");
        assert!(right[1] > right[0] + 10.0, "{right:?}");
        assert!((left[0] - right[1]).abs() < 0.01);
    }

    #[test]
    fn cards_stay_in_order() {
        let mut last = f32::MIN;
        for i in -56..=56 {
            let x = middle(&card(i as f32 / 4.0));
            assert!(x > last, "{i}");
            last = x;
        }
    }

    #[test]
    fn pages_click_into_place() {
        assert_eq!(detent(7.0), 7.0);
        assert!((detent(7.2) - 7.0).abs() < 0.05);
        assert!((detent(7.5) - 7.5).abs() < 0.001);
        assert!((detent(7.51) - detent(7.49)).abs() < 0.1);
    }

    #[test]
    fn the_spring_swings_and_settles() {
        for seconds in [1.0 / 144.0, 1.0 / 60.0, 0.05] {
            let (mut at, mut speed, mut most, mut time) = (0.0, 0.0, 0.0f32, 0.0);
            while (at, speed) != (10.0, 0.0) {
                (at, speed) = spring(at, speed, 10.0, seconds, PULL, BRAKE);
                most = most.max(at);
                time += seconds;
                assert!(time < 1.2);
            }
            assert!(most > 10.0 && most < 10.6, "{most}");
        }
    }
}
