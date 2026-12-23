//! A page turned as paper: it is rolled around a cylinder that goes from its outer edge to the
//! spine, starting at a corner: the lower one, unless it is pulled by the upper one. The picture is cut into strips along the cylinder, so
//! plain textured triangles are enough and nothing has to be asked of the graphics card.

use crate::guided::ease;
use eframe::egui;
use egui::{Color32, Mesh, Pos2, Rect, TextureHandle, Vec2, epaint::Vertex, pos2, vec2};
use std::f32::consts::{FRAC_PI_2, PI};

/// How long a page takes to turn.
pub const SECONDS: f32 = 0.6;

/// How far the cylinder leans at first, as a slope: the lower corner comes up before the rest.
const LEAN: f32 = 0.35;
/// Radius of the cylinder at first, as a share of the page.
const RADIUS: f32 = 0.15;
/// Strips on each half of the way around the cylinder.
const STRIPS: usize = 10;
/// The back of a page that has nothing printed on it.
const PAPER: Color32 = Color32::from_rgb(243, 239, 230);
/// How much of the front shows through the paper.
const SHOW_THROUGH: f32 = 0.12;
const SHADOW: f32 = 0.45;
/// Pieces that a shadow is made of along the fold.
const SHADOW_PIECES: usize = 12;

/// A page as it lies on the screen.
#[derive(Clone)]
pub struct Picture {
    pub page: usize,
    pub texture: TextureHandle,
    pub place: Rect,
    /// Clockwise quarter turns.
    pub quarters: u8,
}

impl Picture {
    pub fn draw(&self, painter: &egui::Painter) {
        crate::comfort::draw_page(painter, &self.texture, self.place, self.quarters);
    }
}

/// How much of the page is turned at `t`, both from 0 to 1. Back is the same film backwards.
pub fn lifted(t: f32, onwards: bool) -> f32 {
    if onwards { ease(t) } else { 1.0 - ease(t) }
}

/// How far the sheet in `area` has to be turned for its outer edge to be at `x`, looked at on
/// the height `y`.
pub fn lifted_to(area: Rect, hinge: f32, mirrored: bool, from_top: bool, x: f32, y: f32) -> f32 {
    let outer = if mirrored { area.left() } else { area.right() };
    let edge = pos2(outer, y.clamp(area.top(), area.bottom()));
    let goal = if mirrored { -x } else { x };
    let (mut less, mut more) = (0.0, 1.0);
    for _ in 0..20 {
        let middle = f32::midpoint(less, more);
        let fold = Fold::new(area, hinge, mirrored, from_top, middle);
        if fold.bend(fold.unmirrored(edge)).0.x > goal {
            less = middle;
        } else {
            more = middle;
        }
    }
    f32::midpoint(less, more)
}

/// What is turned: pages that lie next to each other and move as one sheet.
pub struct Sheet<'a> {
    pub front: &'a [Picture],
    /// What is printed on the back, if that is to be seen when it has come over.
    pub back: Option<&'a Picture>,
    /// Where the sheet is held, across the screen.
    pub hinge: f32,
    /// The sheet lies to the left of the hinge, as in comics read from right to left.
    pub mirrored: bool,
    /// The upper corner comes up first instead of the lower one.
    pub from_top: bool,
}

impl Sheet<'_> {
    pub fn draw(&self, painter: &egui::Painter, lifted: f32) {
        let Some(area) = self
            .front
            .iter()
            .map(|picture| picture.place)
            .reduce(|a, b| a.union(b))
        else {
            return;
        };
        let fold = Fold::new(area, self.hinge, self.mirrored, self.from_top, lifted);

        self.draw_shadow_ahead(painter, area, &fold);
        for picture in self.front {
            let bands = std::iter::once((f32::NEG_INFINITY, 0.0)).chain(fold.bands(0.0));
            let mut mesh = Mesh::with_texture(picture.texture.id());
            fold.cut(&mut mesh, picture.place, bands, |at, angle| {
                (on_picture(at, picture.quarters), grey(light(angle)))
            });
            painter.add(mesh);
        }
        self.draw_shadow_behind(painter, area, &fold);
        for picture in self.front {
            self.draw_back(painter, picture, &fold);
        }
    }

    fn draw_back(&self, painter: &egui::Painter, front: &Picture, fold: &Fold) {
        let bands = || {
            let flat = (PI * fold.radius, f32::INFINITY);
            fold.bands(FRAC_PI_2).chain(std::iter::once(flat))
        };
        if let Some(back) = self.back {
            let mut mesh = Mesh::with_texture(back.texture.id());
            fold.cut(&mut mesh, front.place, bands(), |at, angle| {
                // Seen from behind, left and right are swapped.
                let at = pos2(1.0 - at.x, at.y);
                (on_picture(at, back.quarters), grey(light(angle)))
            });
            painter.add(mesh);
            return;
        }
        let mut paper = Mesh::default();
        fold.cut(&mut paper, front.place, bands(), |_, angle| {
            let color = PAPER.gamma_multiply(light(angle)).to_opaque();
            (egui::epaint::WHITE_UV, color)
        });
        painter.add(paper);
        let mut ghost = Mesh::with_texture(front.texture.id());
        fold.cut(&mut ghost, front.place, bands(), |at, angle| {
            let color = grey(light(angle)).gamma_multiply(SHOW_THROUGH);
            (on_picture(at, front.quarters), color)
        });
        painter.add(ghost);
    }

    /// The shadow of the curl on what comes into view under it.
    fn draw_shadow_ahead(&self, painter: &egui::Painter, area: Rect, fold: &Fold) {
        let up = fold.across.rot90();
        let corners = corners(area).map(|p| fold.unmirrored(p));
        let bent = clip(&corners, |p| fold.past(p));
        let far = bent.iter().map(|p| fold.past(*p)).fold(0.0, f32::max);
        if far <= 0.0 {
            return;
        }
        let along = |p: &Pos2| p.to_vec2().dot(up);
        let from = bent.iter().map(along).fold(f32::INFINITY, f32::min);
        let to = bent.iter().map(along).fold(f32::NEG_INFINITY, f32::max);
        let reach = fold.radius * (far / fold.radius.max(0.01)).min(FRAC_PI_2).sin();
        let origin = (fold.across * fold.at).to_pos2();
        let mut band = ShadowBand::default();
        for i in 0..=SHADOW_PIECES {
            let part = i as f32 / SHADOW_PIECES as f32;
            let base = origin + up * egui::lerp(from..=to, part);
            // Soft at both ends, where there is no paper to throw it.
            let strength = (4.0 * part.min(1.0 - part)).min(1.0) * SHADOW;
            band.add(
                fold.mirrored(base),
                fold.mirrored(base + fold.across * (reach + 1.6 * fold.radius)),
                strength,
            );
        }
        painter.add(band.mesh);
    }

    /// The shadow of the edge that has come over on the side it is about to lie on.
    fn draw_shadow_behind(&self, painter: &egui::Painter, area: Rect, fold: &Fold) {
        let edge = if self.mirrored {
            area.left()
        } else {
            area.right()
        };
        let out = Vec2::X - 2.0 * fold.across.x * fold.across;
        let mut band = ShadowBand::default();
        for i in 0..=SHADOW_PIECES {
            let part = i as f32 / SHADOW_PIECES as f32;
            let y = egui::lerp(area.y_range().min..=area.y_range().max, part);
            let (at, angle) = fold.bend(fold.unmirrored(pos2(edge, y)));
            let height = if angle > FRAC_PI_2 { -angle.cos() } else { 0.0 };
            band.add(
                fold.mirrored(at),
                fold.mirrored(at + out * 1.6 * fold.radius),
                height * SHADOW,
            );
        }
        painter.add(band.mesh);
    }
}

/// A strip that is dark along one side and fades out towards the other.
#[derive(Default)]
struct ShadowBand {
    mesh: Mesh,
}

impl ShadowBand {
    fn add(&mut self, dark: Pos2, clear: Pos2, strength: f32) {
        let i = self.mesh.vertices.len() as u32;
        self.mesh
            .colored_vertex(dark, Color32::BLACK.gamma_multiply(strength));
        self.mesh.colored_vertex(clear, Color32::TRANSPARENT);
        if i >= 2 {
            self.mesh.add_triangle(i - 2, i - 1, i);
            self.mesh.add_triangle(i - 1, i + 1, i);
        }
    }
}

/// The cylinder at one moment. Everything is worked out for a sheet to the right of its hinge.
struct Fold {
    /// Across the fold, towards the outer edge.
    across: Vec2,
    /// Where the paper leaves the ground, along `across`.
    at: f32,
    radius: f32,
    mirrored: bool,
}

impl Fold {
    fn new(area: Rect, hinge: f32, mirrored: bool, from_top: bool, lifted: f32) -> Self {
        let (hinge, outer) = if mirrored {
            (-hinge, -area.left())
        } else {
            (hinge, area.right())
        };
        let (width, height) = ((outer - hinge).max(1.0), area.height().max(1.0));
        let left = 1.0 - lifted.clamp(0.0, 1.0);
        // It begins right at the corner and ends upright on the hinge.
        let from_hinge = (width + LEAN * height / 2.0) * left;
        // Never so slanted that the paper would come off the hinge.
        let slope = (LEAN * left).min(1.8 * from_hinge / height);
        let slope = if from_top { -slope } else { slope };
        let across = vec2(1.0, slope).normalized();
        Self {
            across,
            at: vec2(hinge + from_hinge, area.center().y).dot(across),
            radius: RADIUS * width.min(height) * (1.0 - lifted * lifted).max(0.0),
            mirrored,
        }
    }

    fn mirrored(&self, p: Pos2) -> Pos2 {
        pos2(if self.mirrored { -p.x } else { p.x }, p.y)
    }

    /// The other way round, which is the same.
    fn unmirrored(&self, p: Pos2) -> Pos2 {
        self.mirrored(p)
    }

    /// How far a point of the flat sheet is past the fold.
    fn past(&self, p: Pos2) -> f32 {
        p.to_vec2().dot(self.across) - self.at
    }

    /// Where a point of the flat sheet comes to, and how far around the cylinder it is: 0 lies
    /// on the ground, half a turn is upside down.
    fn bend(&self, p: Pos2) -> (Pos2, f32) {
        let past = self.past(p);
        if past <= 0.0 {
            return (p, 0.0);
        }
        let around = PI * self.radius;
        if past >= around {
            return (p + self.across * (around - 2.0 * past), PI);
        }
        let angle = past / self.radius;
        (p + self.across * (self.radius * angle.sin() - past), angle)
    }

    /// Strips of a quarter turn from `angle` on, as distances past the fold.
    fn bands(&self, angle: f32) -> impl Iterator<Item = (f32, f32)> + use<> {
        let radius = self.radius;
        let edge = move |i: usize| radius * (angle + FRAC_PI_2 * i as f32 / STRIPS as f32);
        (0..STRIPS).map(move |i| (edge(i), edge(i + 1)))
    }

    /// Adds the parts of the picture at `place` between the distances of each band, bent.
    /// `look` gives the place in the texture and the color, from the place on the page (0 to 1).
    fn cut(
        &self,
        mesh: &mut Mesh,
        place: Rect,
        bands: impl Iterator<Item = (f32, f32)>,
        look: impl Fn(Pos2, f32) -> (Pos2, Color32),
    ) {
        let whole = corners(place).map(|p| self.unmirrored(p));
        for (from, to) in bands {
            if from >= to {
                continue;
            }
            let part = clip(&whole, |p| self.past(p) - from);
            let part = clip(&part, |p| to - self.past(p));
            let first = mesh.vertices.len() as u32;
            for p in &part {
                let (pos, angle) = self.bend(*p);
                let on_page = (self.mirrored(*p) - place.min) / place.size();
                let (uv, color) = look(on_page.to_pos2(), angle);
                mesh.vertices.push(Vertex {
                    pos: self.mirrored(pos),
                    uv,
                    color,
                });
            }
            for i in 2..part.len() as u32 {
                mesh.add_triangle(first, first + i - 1, first + i);
            }
        }
    }
}

fn corners(rect: Rect) -> [Pos2; 4] {
    [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ]
}

/// The part of a convex shape where `inside`, which has to be linear, is not negative.
fn clip(shape: &[Pos2], inside: impl Fn(Pos2) -> f32) -> Vec<Pos2> {
    let mut kept = Vec::with_capacity(shape.len() + 1);
    for (i, &a) in shape.iter().enumerate() {
        let b = shape[(i + 1) % shape.len()];
        let (in_a, in_b) = (inside(a), inside(b));
        if in_a >= 0.0 {
            kept.push(a);
        }
        if (in_a >= 0.0) != (in_b >= 0.0) {
            kept.push(if in_a.is_finite() && in_b.is_finite() {
                a + (b - a) * (in_a / (in_a - in_b))
            } else {
                a
            });
        }
    }
    kept
}

/// Where a point of a page (0 to 1) is in its picture, which is drawn turned by `quarters`.
fn on_picture(at: Pos2, quarters: u8) -> Pos2 {
    match quarters % 4 {
        0 => at,
        1 => pos2(at.y, 1.0 - at.x),
        2 => pos2(1.0 - at.x, 1.0 - at.y),
        _ => pos2(1.0 - at.y, at.x),
    }
}

/// How bright the paper is at this angle: full where it lies flat, either way up.
fn light(angle: f32) -> f32 {
    1.0 - 0.4 * angle.sin().max(0.0).powi(2)
}

fn grey(light: f32) -> Color32 {
    Color32::from_gray((light * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: Rect = Rect {
        min: pos2(500.0, 20.0),
        max: pos2(900.0, 620.0),
    };

    fn near(a: Pos2, b: Pos2) -> bool {
        a.distance(b) < 0.1
    }

    #[test]
    fn a_page_lies_flat_before_and_is_turned_over_after() {
        for (mirrored, from_top) in [(false, false), (true, false), (false, true), (true, true)] {
            let hinge = if mirrored { 900.0 } else { 500.0 };
            let bend = |lifted, p| {
                let fold = Fold::new(PAGE, hinge, mirrored, from_top, lifted);
                fold.mirrored(fold.bend(fold.unmirrored(p)).0)
            };
            for p in corners(PAGE) {
                assert!(near(bend(0.0, p), p), "{p:?} moved before the start");
                let over = pos2(2.0 * hinge - p.x, p.y);
                assert!(near(bend(1.0, p), over), "{p:?} is not turned over");
            }
        }
    }

    #[test]
    fn the_lower_corner_comes_up_first_and_the_hinge_holds() {
        let fold = Fold::new(PAGE, 500.0, false, false, 0.1);
        assert!(fold.past(PAGE.right_bottom()) > 0.0);
        assert!(fold.past(PAGE.right_top()) < 0.0);
        let fold = Fold::new(PAGE, 500.0, false, true, 0.1);
        assert!(fold.past(PAGE.right_bottom()) < 0.0);
        assert!(fold.past(PAGE.right_top()) > 0.0);
        for i in 0..=200 {
            let fold = Fold::new(PAGE, 500.0, false, i % 2 == 0, (i / 2) as f32 / 100.0);
            for p in [PAGE.left_top(), PAGE.left_bottom()] {
                assert!(near(fold.bend(p).0, p), "off the hinge at step {i}");
            }
        }
    }

    #[test]
    fn the_edge_follows_the_pointer() {
        for (mirrored, from_top) in [(false, false), (true, false), (false, true), (true, true)] {
            let hinge = if mirrored { 900.0 } else { 500.0 };
            // Pulled by the half that the corner is in.
            for y in [320.0, if from_top { 30.0 } else { 610.0 }] {
                let mut last = 0.0;
                for i in 1..40 {
                    // From the outer edge to where it lies when the page is turned over.
                    let way = 800.0 * i as f32 / 40.0;
                    let x = if mirrored { 500.0 + way } else { 900.0 - way };
                    let lifted = lifted_to(PAGE, hinge, mirrored, from_top, x, y);
                    let fold = Fold::new(PAGE, hinge, mirrored, from_top, lifted);
                    let outer = if mirrored { 500.0 } else { 900.0 };
                    let edge = fold.mirrored(fold.bend(fold.unmirrored(pos2(outer, y))).0);
                    assert!((edge.x - x).abs() < 1.0, "{edge:?} instead of {x}");
                    assert!(lifted >= last, "backwards at {x}");
                    last = lifted;
                }
            }
        }
    }

    #[test]
    fn the_strips_make_up_the_whole_page() {
        for lifted in [0.0, 0.3, 0.7, 1.0] {
            let fold = Fold::new(PAGE, 500.0, false, false, lifted);
            let bands = [(f32::NEG_INFINITY, 0.0)]
                .into_iter()
                .chain(fold.bands(0.0))
                .chain(fold.bands(FRAC_PI_2))
                .chain([(PI * fold.radius, f32::INFINITY)]);
            let mut mesh = Mesh::default();
            fold.cut(&mut mesh, PAGE, bands, |at, _| (at, Color32::WHITE));
            // The places in the picture are not bent, so their area can be added up.
            let area: f32 = (mesh.indices.chunks(3))
                .map(|t| {
                    let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.vertices[i as usize].uv);
                    let (u, v) = (b - a, c - a);
                    (u.x * v.y - u.y * v.x).abs() / 2.0
                })
                .sum();
            assert!((area - 1.0).abs() < 1e-3, "{area} at {lifted}");
            assert!(mesh.vertices.iter().all(|v| v.pos.is_finite()));
        }
    }

    #[test]
    fn a_turned_picture_is_read_from_the_right_corner() {
        // A quarter clockwise: the lower left corner of the picture is at the upper left.
        assert_eq!(on_picture(pos2(0.0, 0.0), 1), pos2(0.0, 1.0));
        assert_eq!(on_picture(pos2(0.0, 0.0), 2), pos2(1.0, 1.0));
        assert_eq!(on_picture(pos2(0.0, 0.0), 3), pos2(1.0, 0.0));
        assert_eq!(on_picture(pos2(1.0, 0.0), 1), pos2(0.0, 0.0));
    }

    #[test]
    fn going_back_is_the_same_backwards() {
        assert_eq!(lifted(0.0, true), 0.0);
        assert!((lifted(1.0, true) - 1.0).abs() < 1e-6);
        assert!((lifted(0.3, false) - lifted(0.7, true)).abs() < 1e-6);
    }
}
