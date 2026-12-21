//! The 2.5D effect: near things shift a little against far ones as the pointer moves or the
//! tablet tilts. With the pointer in the middle, or outside the window, pages are untouched.

use crate::gpu::Effect;
use crate::tilt::Tilt;
use eframe::{egui, glow};

/// Distance between the nearest and the farthest layer at full strength and with the pointer at
/// the edge, as a share of the page's shorter side.
const MOST_SHIFT: f32 = 0.02;
/// How quickly the picture follows the pointer: the larger, the softer, in seconds.
const FOLLOW_SECONDS: f32 = 0.12;
/// A page whose depth has just been found starts to move over this time.
pub const START_SECONDS: f64 = 0.6;

const FRAGMENT: &str = "
uniform sampler2D u_picture;
uniform sampler2D u_depth;
uniform vec2 u_origin;
uniform vec4 u_page;
uniform vec2 u_shift;
out vec4 o_color;

vec2 depth_at(vec2 pixel) {
    vec2 at = (pixel - u_page.xy) / u_page.zw;
    return textureLod(u_depth, vec2(at.x, 1.0 - at.y), 0.0).rg;
}

// Catmull-Rom: plain interpolation would soften the lettering.
vec3 picture(vec2 at) {
    vec2 size = vec2(textureSize(u_picture, 0));
    vec2 base = floor(at - 0.5) + 0.5;
    vec2 f = at - base;
    vec2 w0 = f * (-0.5 + f * (1.0 - 0.5 * f));
    vec2 w1 = 1.0 + f * f * (-2.5 + 1.5 * f);
    vec2 w2 = f * (0.5 + f * (2.0 - 1.5 * f));
    vec2 w3 = f * f * (-0.5 + 0.5 * f);
    vec2 middle = w1 + w2;
    vec2 p0 = (base - 1.0) / size;
    vec2 p1 = (base + w2 / middle) / size;
    vec2 p2 = (base + 2.0) / size;
    vec4 sum = vec4(0.0);
    sum += vec4(textureLod(u_picture, vec2(p1.x, p1.y), 0.0).rgb, 1.0) * middle.x * middle.y;
    sum += vec4(textureLod(u_picture, vec2(p0.x, p1.y), 0.0).rgb, 1.0) * w0.x * middle.y;
    sum += vec4(textureLod(u_picture, vec2(p2.x, p1.y), 0.0).rgb, 1.0) * w3.x * middle.y;
    sum += vec4(textureLod(u_picture, vec2(p1.x, p0.y), 0.0).rgb, 1.0) * middle.x * w0.y;
    sum += vec4(textureLod(u_picture, vec2(p1.x, p2.y), 0.0).rgb, 1.0) * middle.x * w3.y;
    return clamp(sum.rgb / sum.a, 0.0, 1.0);
}

void main() {
    vec2 pixel = gl_FragCoord.xy;
    vec2 shift = u_shift * depth_at(pixel).g;
    if (dot(shift, shift) < 0.0004) {
        o_color = vec4(texelFetch(u_picture, ivec2(pixel - u_origin), 0).rgb, 1.0);
        return;
    }
    // Looks through the layers from the nearest to the farthest: the first one with something
    // in it at its shifted place is what the reader sees.
    const int LAYERS = 24;
    float before = 1.0;
    float above = depth_at(pixel - shift * 0.5).r - 1.0;
    float layer = 1.0;
    for (int i = 1; i <= LAYERS && above < 0.0; i++) {
        layer = 1.0 - float(i) / float(LAYERS);
        float here = depth_at(pixel - shift * (layer - 0.5)).r - layer;
        if (here >= 0.0) {
            layer = mix(before, layer, above / min(above - here, -0.00001));
            break;
        }
        before = layer;
        above = here;
    }
    o_color = vec4(picture(pixel - u_origin - shift * (layer - 0.5)), 1.0);
}
";

/// Where the reader looks from: (0, 0) is straight ahead, 1 the far right and bottom.
#[derive(Default)]
pub struct Sway {
    at: egui::Vec2,
    tilt: Tilt,
}

impl Sway {
    /// Where the reader looks from now.
    pub fn at(&self) -> egui::Vec2 {
        self.at
    }

    pub fn has_tilt_sensor(&mut self) -> bool {
        self.tilt.available()
    }

    /// Follows the pointer over `area` and the tilt of the device; `hold` brings the picture
    /// to rest. Asks for another frame while it moves.
    pub fn follow(&mut self, ctx: &egui::Context, area: egui::Rect, hold: bool) {
        let (pointer, seconds) = ctx.input(|i| (i.pointer.latest_pos(), i.stable_dt.min(0.1)));
        let mut target = egui::Vec2::ZERO;
        if !hold {
            if let Some(pointer) = pointer.filter(|p| area.contains(*p)) {
                target = (pointer - area.center()) / (area.size() * 0.5);
            }
            if let Some(tilt) = self.tilt.read(seconds) {
                target += tilt;
                // The sensor does not wake the window up by itself.
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
            }
        }
        let target = target.clamp(egui::Vec2::splat(-1.0), egui::Vec2::splat(1.0));
        if self.at != target {
            self.at = approach(self.at, target, seconds);
            ctx.request_repaint();
        }
    }
}

fn approach(from: egui::Vec2, to: egui::Vec2, seconds: f32) -> egui::Vec2 {
    let next = from + (to - from) * (1.0 - (-seconds / FOLLOW_SECONDS).exp());
    if (to - next).length() < 0.003 {
        to
    } else {
        next
    }
}

/// Shifts the layers of a page on the graphics card.
pub struct Renderer(Effect);

impl Default for Renderer {
    fn default() -> Self {
        Self(Effect::new(FRAGMENT))
    }
}

impl Renderer {
    /// Why the effect does not work on this computer, once that is known.
    pub fn error(&self) -> Option<String> {
        self.0.error()
    }

    /// Shifts what `painter` has drawn of the page at `page_rect`.
    pub fn apply(
        &self,
        painter: &egui::Painter,
        page_rect: egui::Rect,
        depth: &egui::TextureHandle,
        sway: &Sway,
        strength: f32,
    ) {
        let most = MOST_SHIFT * page_rect.width().min(page_rect.height()) * strength;
        // Near things move against the reader, as they do through a window. Upwards is positive
        // in the shader.
        let shift = [-sway.at.x * most, sway.at.y * most];
        if shift == [0.0, 0.0] {
            return;
        }
        let depth = depth.clone();
        self.0.add(painter, page_rect, move |pass| {
            pass.rect("u_page", page_rect);
            pass.texture("u_depth", depth.id());
            pass.vec2("u_shift", shift.map(|v| pass.pixels(v)));
        });
    }

    pub fn destroy(&self, gl: &glow::Context) {
        self.0.destroy(gl);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_comes_to_rest() {
        let mut at = egui::vec2(1.0, -1.0);
        let mut frames = 0;
        while at != egui::Vec2::ZERO {
            let next = approach(at, egui::Vec2::ZERO, 1.0 / 60.0);
            assert!(next.length() < at.length());
            at = next;
            frames += 1;
        }
        assert!(frames < 60, "{frames}");
    }
}
