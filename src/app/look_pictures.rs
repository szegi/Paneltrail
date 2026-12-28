//! The pictures of the looks: a piece of the page being read as it is on the left, and with the
//! look on the right. What is not a matter of color gets a drawing of its own.

use super::CbzApp;
use super::look::Tile;
use crate::colorfilter::ColorFilter;
use crate::comfort;
use crate::find::Look;
use crate::fog;
use crate::geometry::NormRect;
use crate::theme;
use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, TextureHandle, Vec2, pos2, vec2};

const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// How much of the width of a page a picture shows: enough for a face or a balloon.
const PIECE: f32 = 0.45;

/// Draws a part of a page much smaller than it is, turned by `angle` around its middle. The
/// graphics card looks at four points of a picture only, so it is drawn several times, each a
/// little moved, and all are mixed.
fn draw_turned(painter: &Painter, texture: &TextureHandle, place: Rect, part: Rect, angle: f32) {
    const STEPS: usize = 4;
    let shift = part.size() / STEPS as f32 / place.size() / painter.pixels_per_point();
    let middle = (STEPS as f32 - 1.0) / 2.0;
    for i in 0..STEPS * STEPS {
        let (x, y) = ((i % STEPS) as f32 - middle, (i / STEPS) as f32 - middle);
        let part = part.translate(vec2(x * shift.x, y * shift.y));
        let tint = Color32::from_white_alpha((255.0 / (i + 1) as f32).round() as u8);
        let mut mesh = Mesh::with_texture(texture.id());
        mesh.add_rect_with_uv(place, part, tint);
        mesh.rotate(egui::emath::Rot2::from_angle(angle), place.center());
        painter.add(Shape::mesh(mesh));
    }
}

fn draw_small(painter: &Painter, texture: &TextureHandle, place: Rect, part: Rect) {
    draw_turned(painter, texture, place, part, 0.0);
}

/// Where a page of this shape lies, whole, in the middle of `place`.
fn whole_in(place: Rect, size: Vec2) -> Rect {
    let by = (place.width() / size.x.max(1.0)).min(place.height() / size.y.max(1.0));
    Rect::from_center_size(place.center(), size * by)
}

/// The upper part of a page as wide as `place`.
fn wide_in(place: Rect, size: Vec2) -> Rect {
    let height = place.width() * size.y / size.x.max(1.0);
    Rect::from_min_size(place.min, vec2(place.width(), height))
}

/// The piece of a page of this shape that fills `place`, around `middle` where it can.
fn piece(place: Rect, size: Vec2, middle: Pos2) -> Rect {
    let tall = place.height() / place.width().max(1.0) * size.x / size.y.max(1.0);
    let by = (1.0 / (PIECE * tall)).min(1.0);
    let half = vec2(PIECE, PIECE * tall) * by / 2.0;
    let middle = middle.clamp(half.to_pos2(), pos2(1.0, 1.0) - half);
    Rect::from_center_size(middle, half * 2.0)
}

/// Where the whole page is when `part` of it fills `place`.
fn page_around(place: Rect, part: Rect) -> Rect {
    let size = place.size() / part.size();
    Rect::from_min_size(place.min - part.min.to_vec2() * size, size)
}

fn to_part(part: &NormRect) -> Rect {
    Rect::from_min_max(pos2(part.x0, part.y0), pos2(part.x1, part.y1))
}

/// The moon, for the night.
fn draw_moon(painter: &Painter, middle: Pos2, radius: f32, color: Color32) {
    const STEPS: u32 = 14;
    let mut mesh = Mesh::default();
    for i in 0..=STEPS {
        // Down the left side, once along the edge and once along the bite.
        let turn = std::f32::consts::PI * (0.3 + 1.4 * i as f32 / STEPS as f32);
        let edge = middle + radius * vec2(turn.cos(), turn.sin());
        let along = i as f32 / STEPS as f32 * 2.0 - 1.0;
        let bite = 0.75 * (1.0 - along * along) * radius;
        mesh.colored_vertex(edge, color);
        mesh.colored_vertex(edge + vec2(bite, 0.0), color);
        if i > 0 {
            let at = 2 * i;
            mesh.add_triangle(at - 2, at - 1, at);
            mesh.add_triangle(at - 1, at, at + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

fn draw_balloon(painter: &Painter, balloon: Rect, text: Option<String>) {
    let ink = Stroke::new(2.0, Color32::BLACK);
    let round = balloon.height() / 2.0;
    painter.rect(
        balloon,
        round,
        Color32::WHITE,
        ink,
        egui::StrokeKind::Inside,
    );
    let middle = balloon.center();
    if let Some(text) = text {
        let font = egui::FontId::new(balloon.height() * 0.55, theme::semibold());
        let align = egui::Align2::CENTER_CENTER;
        painter.text(middle, align, text, font, Color32::BLACK);
        return;
    }
    for (y, half) in [(-0.22, 0.26), (0.0, 0.34), (0.22, 0.2)] {
        let at = middle.y + y * balloon.height();
        let line = middle.x - half * balloon.width()..=middle.x + half * balloon.width();
        painter.hline(line, at, Stroke::new(2.0, Color32::BLACK));
    }
}

/// Slanted bands of all colors, as light on foil.
fn draw_sheen(painter: &Painter, place: Rect, strength: f32) {
    const BANDS: u32 = 14;
    let slant = place.height() * 0.6;
    let mut mesh = Mesh::default();
    for i in 0..=BANDS {
        let along = i as f32 / BANDS as f32;
        let x = place.left() + along * (place.width() + slant);
        // Brightest in the middle, where the light is.
        let light = (std::f32::consts::PI * along).sin();
        let color = egui::ecolor::Hsva::new(
            along * 1.4 % 1.0,
            0.75,
            1.0,
            (0.25 + 0.35 * light) * strength,
        );
        mesh.colored_vertex(pos2(x, place.top()), color.into());
        mesh.colored_vertex(pos2(x - slant, place.bottom()), color.into());
        if i > 0 {
            let at = 2 * i;
            mesh.add_triangle(at - 2, at - 1, at);
            mesh.add_triangle(at - 1, at, at + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

impl CbzApp {
    /// The middle of the largest panel, where most of the drawing is.
    fn main_spot(&self, stops: &[Rect]) -> Pos2 {
        let largest = stops.iter().max_by(|a, b| a.area().total_cmp(&b.area()));
        largest.map_or(pos2(0.5, 0.25), Rect::center)
    }

    /// The first balloon that is known, or where it usually is: at the top of a panel.
    fn balloon_spot(&self, page: usize, stops: &[Rect]) -> Pos2 {
        let key = (page, self.settings.translation.fingerprint());
        if let Some(Ok(read)) = self.comic.analysis.translations.get(&key)
            && let Some(first) = read.bubbles.first()
        {
            let (x, y) = first.rect.center();
            return pos2(x, y);
        }
        let top = |panel: &Rect| pos2(panel.center().x, panel.top() + 0.06);
        stops.first().map_or(pos2(0.3, 0.12), top)
    }

    /// The page being read as it would look.
    pub(super) fn draw_look(&self, painter: &Painter, place: Rect, look: Look) {
        let painter = &painter.with_clip_rect(place.intersect(painter.clip_rect()));
        painter.rect_filled(place, 0.0, self.settings.comfort.background());
        let page = self.book.page;
        let Some(texture) = self.comic.textures.get(&page) else {
            return;
        };
        let size = texture.size_vec2();
        let stops = self.stops_for(page).unwrap_or_default();
        let stops: Vec<Rect> = stops
            .iter()
            .map(to_part)
            .filter(|p| p.area() < 0.9)
            .collect();
        if look.is_layout() {
            self.draw_layout(painter, place, look, texture, &stops);
            return;
        }
        let words = matches!(look, Look::Translated | Look::BigBalloons | Look::ReadAloud);
        let spot = if words {
            self.balloon_spot(page, &stops)
        } else {
            self.main_spot(&stops)
        };
        let part = piece(place, size, spot);
        // Once it is on, all of the picture shows how strong it is.
        let whole = self.share_of(Tile::Look(look)).is_some() && self.is_look_on(look);
        let (before, after) = place.split_left_right_at_fraction(if whole { 0.0 } else { 0.5 });
        let right = &painter.with_clip_rect(after.intersect(painter.clip_rect()));
        let filter = |painter: &Painter, area, filter, strength, warmth| {
            let filters = &self.effects.color_filters;
            filters.apply(painter, area, filter, strength, warmth);
        };
        let mut split = !whole;
        match look {
            Look::Night => {
                draw_small(painter, texture, place, part);
                if !whole {
                    filter(right, after, ColorFilter::Off, 0.0, 0.6);
                }
                let dim = if whole {
                    self.settings.comfort.dim
                } else {
                    comfort::NIGHT_DIM
                };
                let dark = Color32::from_black_alpha((dim * 255.0) as u8);
                right.rect_filled(after, 0.0, dark);
                draw_moon(
                    right,
                    after.right_top() + vec2(-14.0, 15.0),
                    9.0,
                    theme::GLOW,
                );
            }
            Look::Warm => {
                draw_small(painter, texture, place, part);
                let warmth = if whole {
                    self.settings.comfort.warmth
                } else {
                    comfort::NIGHT_WARMTH
                };
                filter(right, after, ColorFilter::Off, 0.0, warmth);
            }
            Look::Filter(kind) => {
                draw_small(painter, texture, place, part);
                // Two colors that the filter pulls apart, before and after.
                let dots = match kind {
                    ColorFilter::Protanopia => Some([0x00C8_3232, 0x0046_8C3C]),
                    ColorFilter::Deuteranopia => Some([0x0050_A046, 0x00A0_6E32]),
                    ColorFilter::Tritanopia => Some([0x0032_64C8, 0x0028_966E]),
                    _ => None,
                };
                let halves = [before, after].map(|side| (side.width() > 0.0).then_some(side));
                for (half, side) in halves.into_iter().enumerate() {
                    let Some(side) = side else { continue };
                    for (i, color) in dots.into_iter().flatten().enumerate() {
                        let [_, r, g, b] = u32::to_be_bytes(color);
                        let x = side.center().x + (i as f32 - 0.5) * 18.0;
                        let at = pos2(x, side.bottom() - 13.0);
                        let painter = if half == 0 { painter } else { right };
                        painter.circle_filled(at, 9.0, Color32::WHITE);
                        painter.circle_filled(at, 7.0, Color32::from_rgb(r, g, b));
                    }
                }
                let mut strength = self.settings.color_filter_strength;
                if !whole {
                    strength = strength.max(0.5);
                }
                filter(right, after, kind, strength, 0.0);
            }
            Look::Translated => {
                draw_small(painter, texture, place, part);
                let key = (page, self.settings.translation.fingerprint());
                if self.comic.analysis.translations.contains_key(&key) {
                    self.draw_page_translation(right, page, page_around(place, part), 3.0);
                } else {
                    let target = &self.settings.translation.target_language;
                    let code = crate::translate::iso_code(target).unwrap_or("?");
                    let balloon = Rect::from_center_size(after.center(), after.size() * 0.56);
                    draw_balloon(right, balloon, Some(code.to_uppercase()));
                }
            }
            Look::BigBalloons => {
                split = false;
                draw_small(painter, texture, place, part);
                painter.rect_filled(place, 0.0, Color32::from_black_alpha(130));
                let balloon = Rect::from_center_size(place.center(), place.size() * 0.66);
                draw_balloon(painter, balloon, None);
            }
            Look::ReadAloud => {
                split = false;
                draw_small(painter, texture, place, part);
                let from = place.center() - vec2(place.width() * 0.16, 0.0);
                let size = vec2(place.width() * 0.36, place.height() * 0.5);
                let balloon = Rect::from_center_size(from, size);
                draw_balloon(painter, balloon, None);
                let ear = balloon.right_center() - vec2(4.0, 0.0);
                for radius in [14.0, 22.0, 30.0] {
                    let arc = (-6..=6).map(|i| {
                        let turn = i as f32 * 0.12;
                        ear + radius * vec2(turn.cos(), turn.sin())
                    });
                    let arc: Vec<Pos2> = arc.collect();
                    painter.line(arc.clone(), Stroke::new(6.0, Color32::BLACK));
                    painter.line(arc, Stroke::new(3.0, theme::GLOW));
                }
            }
            Look::CleanScan => self.draw_clean_scan(painter, place, texture),
            Look::Sharper => {
                draw_small(painter, texture, place, part);
                painter.rect_filled(place, 0.0, Color32::from_black_alpha(150));
                // The same curve out of large pixels and as a clean line.
                let radius = place.height() * 0.34;
                const PIXEL: f32 = 7.0;
                for i in 0..=40 {
                    let turn = std::f32::consts::FRAC_PI_2 * (1.0 + i as f32 / 20.0);
                    let at = radius * vec2(turn.cos(), turn.sin());
                    let at = vec2((at.x / PIXEL).floor(), (at.y / PIXEL).round()) * PIXEL;
                    let pixel = Rect::from_min_size(place.center() + at, Vec2::splat(PIXEL));
                    painter.rect_filled(pixel, 0.0, Color32::WHITE);
                }
                right.circle_stroke(place.center(), radius, Stroke::new(4.0, Color32::WHITE));
            }
            Look::Colored => {
                draw_small(painter, texture, place, part);
                let left = &painter.with_clip_rect(before.intersect(painter.clip_rect()));
                for _ in 0..3 {
                    filter(left, before, ColorFilter::LowSaturation, 1.0, 0.0);
                }
                for (i, color) in [0xDC, 0xF0, 0x32].into_iter().enumerate() {
                    let color = match i {
                        0 => Color32::from_rgb(color, 60, 50),
                        1 => Color32::from_rgb(color, 200, 40),
                        _ => Color32::from_rgb(color, 110, 210),
                    };
                    let at = after.right_bottom() - vec2(13.0 + 17.0 * i as f32, 13.0);
                    painter.circle_filled(at, 9.0, Color32::WHITE);
                    painter.circle_filled(at, 7.0, color);
                }
            }
            Look::Depth => {
                split = false;
                let strength = if whole {
                    self.settings.depth_strength
                } else {
                    0.5
                };
                let step = part.width() * 0.1 * strength;
                draw_small(painter, texture, place, part.translate(vec2(step, 0.0)));
                let radius = vec2(place.width() * 0.2, place.height() * 0.44);
                let middle = place.center();
                painter.add(Shape::ellipse_filled(
                    middle + vec2(-5.0, 5.0),
                    radius,
                    Color32::from_black_alpha(130),
                ));
                // The front comes out, and moves the other way.
                let front = part.translate(vec2(-step, 0.0)).scale_from_center(0.85);
                let mut mesh = Mesh::with_texture(texture.id());
                let mut point = |at: Pos2| {
                    let from = (at - place.min) / place.size();
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: at,
                        uv: front.lerp_inside(from),
                        color: Color32::WHITE,
                    });
                };
                const SIDES: u32 = 36;
                point(middle);
                for i in 0..SIDES {
                    let turn = std::f32::consts::TAU * i as f32 / SIDES as f32;
                    point(middle + vec2(turn.cos(), turn.sin()) * radius);
                }
                for i in 0..SIDES {
                    mesh.add_triangle(0, 1 + i, 1 + (i + 1) % SIDES);
                }
                painter.add(Shape::mesh(mesh));
                let edge = Stroke::new(1.5, Color32::WHITE);
                painter.add(Shape::ellipse_stroke(middle, radius, edge));
            }
            Look::Foil => {
                draw_small(painter, texture, place, part);
                let strength = if whole {
                    self.settings.foil_strength
                } else {
                    0.6
                };
                draw_sheen(right, after, strength / 0.6);
            }
            Look::PaperPages => {
                split = false;
                self.draw_paper(painter, place, texture);
            }
            _ => {}
        }
        if split {
            let line = Stroke::new(2.0, Color32::WHITE);
            painter.vline(place.center().x, place.y_range(), line);
        }
    }

    /// A piece of the page, and beside it the same under this very cover.
    pub(super) fn draw_cover_look(
        &self,
        painter: &Painter,
        place: Rect,
        cover: fog::Cover,
        style: fog::Style,
    ) {
        let painter = &painter.with_clip_rect(place.intersect(painter.clip_rect()));
        painter.rect_filled(place, 0.0, self.settings.comfort.background());
        let page = self.book.page;
        let Some(texture) = self.comic.textures.get(&page) else {
            return;
        };
        let stops = self.stops_for(page).unwrap_or_default();
        let stops: Vec<Rect> = stops.iter().map(to_part).collect();
        let part = piece(place, texture.size_vec2(), self.main_spot(&stops));
        draw_small(painter, texture, place, part);
        let whole = self.is_tile_on(match (style, cover) {
            (fog::Style::Plain, fog::Cover::Blur) => Tile::Blur,
            (fog::Style::Plain, _) => Tile::Dark,
            _ => Tile::Print(style),
        });
        let middle = if whole { 0.0 } else { 0.5 };
        let after = place.split_left_right_at_fraction(middle).1;
        let right = &painter.with_clip_rect(after.intersect(painter.clip_rect()));
        let look = fog::Look {
            style,
            ..fog::Look::new(cover, self.settings.cover_strength)
        };
        let panels = [(NormRect::FULL, 1.0)];
        let around = page_around(place, part);
        self.effects.fog.apply(right, around, &panels, look);
        if !whole {
            let line = Stroke::new(2.0, Color32::WHITE);
            painter.vline(place.center().x, place.y_range(), line);
        }
    }

    /// A piece of the page in a style. What has to be worked out first is only in its name.
    pub(super) fn draw_style(&self, painter: &Painter, place: Rect, style: usize) {
        let painter = &painter.with_clip_rect(place.intersect(painter.clip_rect()));
        painter.rect_filled(place, 0.0, self.settings.comfort.background());
        let page = self.book.page;
        let (Some(texture), Some(parts)) = (self.comic.textures.get(&page), self.parts_of(style))
        else {
            return;
        };
        let stops = self.stops_for(page).unwrap_or_default();
        let stops: Vec<Rect> = stops.iter().map(to_part).collect();
        let part = piece(place, texture.size_vec2(), self.main_spot(&stops));
        draw_small(painter, texture, place, part);
        if let Some(strength) = parts.foil {
            draw_sheen(painter, place, strength / 0.6);
        }
        if let Some(covering) = parts.covering {
            let look = fog::Look {
                style: covering.style,
                ..fog::Look::new(covering.cover, covering.strength)
            };
            let around = page_around(place, part);
            let panels = [(NormRect::FULL, 1.0)];
            self.effects.fog.apply(painter, around, &panels, look);
        }
        let (filter, strength) = parts.filter.unwrap_or((ColorFilter::Off, 0.0));
        let filters = &self.effects.color_filters;
        filters.apply(painter, place, filter, strength, parts.warmth);
        let dark = Color32::from_black_alpha((parts.dim * 255.0) as u8);
        painter.rect_filled(place, 0.0, dark);
    }

    /// Here it matters where the pages lie and not what is on them.
    fn draw_layout(
        &self,
        painter: &Painter,
        place: Rect,
        look: Look,
        texture: &TextureHandle,
        stops: &[Rect],
    ) {
        let page = self.book.page;
        let size = texture.size_vec2();
        let next = self.comic.textures.get(&(page + 1)).unwrap_or(texture);
        match look {
            Look::TwoPages => {
                let both = whole_in(place.shrink(4.0), vec2(size.x * 2.0, size.y));
                let (left, right) = both.split_left_right_at_fraction(0.5);
                let (first, second) = if self.direction.rtl() {
                    (right, left)
                } else {
                    (left, right)
                };
                draw_small(painter, texture, first.shrink2(vec2(0.5, 0.0)), WHOLE);
                draw_small(painter, next, second.shrink2(vec2(0.5, 0.0)), WHOLE);
            }
            Look::Strip => {
                let width = place.width() * 0.32;
                let height = width * size.y / size.x.max(1.0);
                let top = pos2(place.center().x - width / 2.0, place.top() - height * 0.65);
                for (i, texture) in [texture, next, texture].into_iter().enumerate() {
                    let corner = top + vec2(0.0, (height + 2.0) * i as f32);
                    let part = Rect::from_min_size(corner, vec2(width, height));
                    draw_small(painter, texture, part, WHOLE);
                }
                let thumb = place.right_center() - vec2(6.0, 4.0);
                let thumb = Rect::from_center_size(thumb, vec2(4.0, 18.0));
                painter.rect_filled(thumb, 2.0, Color32::from_gray(150));
            }
            Look::Panels => {
                let rtl = self.direction.rtl();
                // Not looked for yet: about where the first one usually is.
                let start = if rtl { 0.5 } else { 0.05 };
                let usual = Rect::from_min_size(pos2(start, 0.05), vec2(0.45, 0.3));
                let part = stops.first().copied().unwrap_or(usual);
                let panel = whole_in(place.shrink(6.0), part.size() * size);
                let around = page_around(panel, part);
                draw_small(painter, texture, around, WHOLE);
                painter.rect_filled(place, 0.0, Color32::from_black_alpha(190));
                draw_small(painter, texture, panel, part);
                let edge = Stroke::new(1.0, Color32::WHITE);
                painter.rect_stroke(panel, 0.0, edge, egui::StrokeKind::Outside);
            }
            Look::Wide => {
                draw_small(painter, texture, wide_in(place, size), WHOLE);
                let tip = place.center_bottom() - vec2(0.0, 5.0);
                painter.circle_filled(tip - vec2(0.0, 5.0), 9.0, Color32::from_black_alpha(170));
                let down = vec![tip, tip - vec2(6.0, 8.0), tip + vec2(6.0, -8.0)];
                painter.add(Shape::convex_polygon(down, Color32::WHITE, Stroke::NONE));
            }
            _ => draw_small(painter, texture, whole_in(place.shrink(4.0), size), WHOLE),
        }
    }

    /// A page that lay crooked and dirty on the glass, and the same page as it should be.
    fn draw_clean_scan(&self, painter: &Painter, place: Rect, texture: &TextureHandle) {
        let size = texture.size_vec2();
        let (before, after) = place.split_left_right_at_fraction(0.5);
        let corner = piece(before, size, pos2(0.0, 0.0));
        let left = painter.with_clip_rect(before.intersect(painter.clip_rect()));
        left.rect_filled(before, 0.0, Color32::from_gray(150));
        let crooked = before.translate(vec2(14.0, 12.0));
        draw_turned(&left, texture, crooked, corner, 0.09);
        let specks = [
            (0.35, 0.4, 2.0),
            (0.7, 0.3, 1.5),
            (0.55, 0.65, 2.5),
            (0.85, 0.8, 1.5),
            (0.3, 0.85, 2.0),
            (0.12, 0.3, 1.5),
            (0.75, 0.55, 1.5),
        ];
        for (x, y, radius) in specks {
            let at = before.lerp_inside(vec2(x, y));
            left.circle_filled(at, radius, Color32::from_rgb(70, 50, 30));
        }
        let right = painter.with_clip_rect(after.intersect(painter.clip_rect()));
        draw_small(&right, texture, after, corner.translate(vec2(0.04, 0.03)));
    }

    /// The lower corner of the page turned over, and the next page under it.
    fn draw_paper(&self, painter: &Painter, place: Rect, texture: &TextureHandle) {
        let size = texture.size_vec2();
        let part = piece(place, size, pos2(1.0, 1.0));
        draw_small(painter, texture, place, part);
        let next = self.comic.textures.get(&(self.book.page + 1));
        let next = next.unwrap_or(texture);
        let corner = place.right_bottom();
        let (a, b) = (
            corner - vec2(place.width() * 0.42, 0.0),
            corner - vec2(0.0, place.height() * 0.85),
        );
        let mut under = Mesh::with_texture(next.id());
        for at in [a, b, corner] {
            under.vertices.push(egui::epaint::Vertex {
                pos: at,
                uv: part.lerp_inside((at - place.min) / place.size()),
                color: Color32::from_gray(200),
            });
        }
        under.add_triangle(0, 1, 2);
        painter.add(Shape::mesh(under));
        // Where the corner comes to lie when it is folded along that line.
        let along = (b - a).normalized();
        let foot = a + along * (corner - a).dot(along);
        let over = foot + (foot - corner) * 0.92;
        let paper = Color32::from_rgb(240, 232, 214);
        let edge = Stroke::new(1.0, Color32::from_gray(90));
        painter.add(Shape::convex_polygon(vec![a, b, over], paper, edge));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: Rect = Rect::from_min_max(pos2(10.0, 10.0), pos2(186.0, 84.0));

    #[test]
    fn a_small_page_keeps_its_shape() {
        let page = vec2(1000.0, 1500.0);
        let whole = whole_in(PLACE, page);
        assert!(PLACE.contains_rect(whole));
        assert!((whole.height() / whole.width() - 1.5).abs() < 0.01);
        let wide = wide_in(PLACE, page);
        assert_eq!((wide.width(), wide.height()), (176.0, 264.0));
    }

    #[test]
    fn a_piece_keeps_its_shape_and_stays_on_the_page() {
        for page in [vec2(1000.0, 1500.0), vec2(3000.0, 900.0)] {
            for spot in [pos2(0.0, 0.0), pos2(0.5, 0.4), pos2(1.0, 1.0)] {
                let part = piece(PLACE, page, spot);
                assert!(WHOLE.expand(1e-4).contains_rect(part), "{part:?}");
                let shape = (part.width() * page.x) / (part.height() * page.y);
                assert!((shape - PLACE.aspect_ratio()).abs() < 0.02);
                let around = page_around(PLACE, part);
                let corner = around.lerp_inside(part.min.to_vec2());
                assert!(corner.distance(PLACE.min) < 0.1);
            }
        }
    }
}
