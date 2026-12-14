//! The next panel as a faint grey picture beside the one being read in the guided view, so the
//! reader keeps a feeling for the page.

use crate::geometry::NormRect;
use crate::gpu::Effect;
use eframe::{egui, glow};
use egui::{Rect, Vec2, pos2, vec2};

pub const FADE_SECONDS: f64 = 0.3;
/// Space around the picture.
const GAP: f32 = 18.0;
/// Margins narrower than this stay empty.
const NARROWEST: f32 = 110.0;
/// Height of the picture at most, as a share of the window.
const TALLEST: f32 = 0.6;
/// With so much of it on screen anyway, the panel is shown where it is on the page.
const IN_PLACE: f32 = 0.45;
/// Without a margin, seeing this much of it still helps.
const IN_PLACE_AT_LEAST: f32 = 0.1;
/// The color around pages.
const EMPTY: egui::Color32 = egui::Color32::from_gray(20);
/// How faint the picture is at the lowest and at the highest strength.
const FAINTEST: f32 = 0.16;
const STRONGEST: f32 = 0.55;

/// Where the ghost goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The part of the screen it covers.
    area: Rect,
    /// Where the whole page would be for the panel to end up there.
    page: Rect,
    /// The margin it stands in, to be emptied first. `None` where it is part of the page.
    margin: Option<Rect>,
}

/// Finds room for the panel `next` beside the one at `view`. `page` is where the page is drawn
/// now, and `rtl` is for pages read from right to left.
pub fn spot(view: Rect, page: Rect, next: NormRect, canvas: Rect, rtl: bool) -> Option<Spot> {
    let next = next.clamped();
    let there = next.on_screen(page);
    if !there.is_positive() {
        return None;
    }
    let seen = beside(there.intersect(canvas), view);
    let in_place = |least: f32| {
        (seen.is_positive() && seen.area() >= least * there.area()).then_some(Spot {
            area: seen,
            page,
            margin: None,
        })
    };
    if let Some(spot) = in_place(IN_PLACE) {
        return Some(spot);
    }

    // On the side where it is on the page; straight below, on the side reading goes to.
    let off = there.center() - view.center();
    let right = if off.x.abs() > 0.15 * view.width() {
        off.x > 0.0
    } else {
        !rtl
    };
    let whole_margin = if right {
        Rect::from_min_max(pos2(view.right(), canvas.top()), canvas.max)
    } else {
        Rect::from_min_max(canvas.min, pos2(view.left(), canvas.bottom()))
    };
    let margin = whole_margin.shrink(GAP);
    if margin.width() < NARROWEST {
        return in_place(IN_PLACE_AT_LEAST);
    }
    let scale = (margin.width() / there.width())
        .min(canvas.height() * TALLEST / there.height())
        .min(1.0);
    let size = there.size() * scale;
    // Lower or higher, as on the page, as far as there is room.
    let room = ((margin.height() - size.y) / 4.0).max(0.0);
    let center = margin.center() + vec2(0.0, off.y.clamp(-room, room));
    let area = Rect::from_center_size(center, size);
    let whole: Vec2 = page.size() * scale;
    let corner = area.min - vec2(next.x0 * whole.x, next.y0 * whole.y);
    Some(Spot {
        area,
        page: Rect::from_min_size(corner, whole),
        margin: Some(whole_margin),
    })
}

/// `area` without the strip that lies over `view`: detected panels may overlap a little.
fn beside(area: Rect, view: Rect) -> Rect {
    let both = area.intersect(view);
    if !area.is_positive() || !both.is_positive() {
        return area;
    }
    let mut rest = area;
    if both.width() <= both.height() {
        if area.center().x > view.center().x {
            rest.min.x = both.right();
        } else {
            rest.max.x = both.left();
        }
    } else if area.center().y > view.center().y {
        rest.min.y = both.bottom();
    } else {
        rest.max.y = both.top();
    }
    rest
}

const FRAGMENT: &str = "
uniform sampler2D u_picture;
uniform sampler2D u_art;
uniform vec2 u_origin;
uniform vec4 u_page;
uniform vec4 u_area;
uniform float u_light;
uniform float u_shown;
uniform float u_soft;
out vec4 o_color;

void main() {
    vec2 size = vec2(textureSize(u_picture, 0));
    vec3 behind = texture(u_picture, (gl_FragCoord.xy - u_origin) / size).rgb;
    vec2 at = (gl_FragCoord.xy - u_page.xy) / u_page.zw;
    vec3 art = texture(u_art, vec2(at.x, 1.0 - at.y)).rgb;
    float grey = dot(art, vec3(0.299, 0.587, 0.114));
    vec2 low = gl_FragCoord.xy - u_area.xy;
    vec2 inner = min(low, u_area.zw - low);
    float edge = smoothstep(0.0, u_soft, min(inner.x, inner.y));
    o_color = vec4(mix(behind, vec3(grey * u_light), edge * u_shown), 1.0);
}
";

pub struct Renderer(Effect);

impl Default for Renderer {
    fn default() -> Self {
        Self(Effect::new(FRAGMENT))
    }
}

impl Renderer {
    /// `shown` goes from 0 to 1 while the picture appears.
    pub fn apply(
        &self,
        painter: &egui::Painter,
        spot: Spot,
        art: &egui::TextureHandle,
        strength: f32,
        shown: f32,
    ) {
        if let Some(margin) = spot.margin {
            painter.rect_filled(margin, 0.0, EMPTY.gamma_multiply(shown));
        }
        let art = art.clone();
        let light = FAINTEST + (STRONGEST - FAINTEST) * strength;
        self.0.add(painter, spot.area, move |pass| {
            pass.rect("u_page", spot.page);
            pass.rect("u_area", spot.area);
            pass.texture("u_art", art.id());
            pass.number("u_light", light);
            pass.number("u_shown", shown);
            pass.number("u_soft", pass.pixels(14.0));
        });
    }

    pub fn destroy(&self, gl: &glow::Context) {
        self.0.destroy(gl);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANVAS: Rect = Rect {
        min: pos2(0.0, 0.0),
        max: pos2(1600.0, 900.0),
    };

    /// The page drawn so that `view` fills the window.
    fn shown(view: NormRect, next: NormRect, rtl: bool) -> (Rect, Option<Spot>) {
        let page = crate::guided::page_rect_for_view(view, vec2(1000.0, 1400.0), CANVAS);
        let on_screen = view.on_screen(page);
        (on_screen, spot(on_screen, page, next, CANVAS, rtl))
    }

    #[test]
    fn it_keeps_to_the_margin_on_the_right_side() {
        let left = NormRect::new(0.05, 0.05, 0.48, 0.48);
        let right = NormRect::new(0.52, 0.05, 0.95, 0.48);
        let below = NormRect::new(0.05, 0.52, 0.48, 0.95);
        for (view, next, rtl, goes_right) in [
            (left, right, false, true),
            (right, left, true, false),
            // A new row starts on the other side.
            (right, below, false, false),
            (left, below, false, true),
            (left, below, true, false),
        ] {
            let (view, spot) = shown(view, next, rtl);
            let spot = spot.expect("room");
            assert!(CANVAS.contains_rect(spot.area));
            assert!(!spot.area.intersect(view).is_positive());
            assert_eq!(spot.area.center().x > view.center().x, goes_right);
            // The panel itself is what shows there.
            let drawn = next.on_screen(spot.page);
            if spot.margin.is_some() {
                assert!((drawn.center() - spot.area.center()).length() < 1.0);
            } else {
                // In its place on the page, cut off by the window.
                assert!(drawn.contains_rect(spot.area));
                assert!(spot.area.area() >= IN_PLACE * drawn.area());
            }
        }
    }

    #[test]
    fn the_next_row_is_lower() {
        let view = NormRect::new(0.05, 0.05, 0.48, 0.48);
        let spot = shown(view, NormRect::new(0.05, 0.7, 0.48, 0.95), false).1;
        assert!(spot.unwrap().area.center().y > CANVAS.center().y);
    }

    #[test]
    fn without_a_margin_there_is_no_ghost() {
        let wide = NormRect::new(0.0, 0.0, 1.0, 0.35);
        assert_eq!(
            shown(wide, NormRect::new(0.0, 0.4, 1.0, 0.9), false).1,
            None
        );
    }

    #[test]
    fn a_panel_already_in_view_stays_in_its_place() {
        let view = NormRect::new(0.4, 0.05, 0.6, 0.95);
        let next = NormRect::new(0.59, 0.05, 0.9, 0.5);
        let (view, spot) = shown(view, next, false);
        let spot = spot.unwrap();
        assert_eq!(spot.area.left(), view.right());
        assert!((next.on_screen(spot.page).right() - spot.area.right()).abs() < 0.1);
    }
}
