//! Holographic foil: the depth map of the parallax effect read as a relief, so a soft light that
//! follows the pointer glints over the shapes of a panel with a rainbow sheen, like the foil of a
//! variant cover. The normals come from the depth map on the graphics card, at no extra cost on
//! the CPU. With the pointer in the middle, or outside the window, pages are untouched.

use crate::gpu::Effect;
use crate::parallax::Sway;
use eframe::{egui, glow};

/// How far the light goes from the middle of the page with the pointer at the edge, as a share
/// of the page.
const LIGHT_REACH: f32 = 0.6;
/// How far from the pointer the glint is at its full strength, as a share of the way to the
/// edge; nearer the middle it fades out, so a resting pointer leaves the page as it is.
const FULL_AT: f32 = 0.25;

const FRAGMENT: &str = "
uniform sampler2D u_picture;
uniform sampler2D u_depth;
uniform vec2 u_origin;
uniform vec4 u_page;
// Where the light is, in pixels the way gl_FragCoord counts them, and its height.
uniform vec3 u_light;
uniform float u_amount;
// Moves the colours of the sheen along as the light moves.
uniform float u_phase;
out vec4 o_color;

vec2 depth_at(vec2 pixel) {
    vec2 at = (pixel - u_page.xy) / u_page.zw;
    return textureLod(u_depth, vec2(at.x, 1.0 - at.y), 0.0).rg;
}

vec3 rainbow(float t) {
    return 0.5 + 0.5 * cos(6.28318 * (t + vec3(0.0, 0.33, 0.67)));
}

void main() {
    vec2 pixel = gl_FragCoord.xy;
    vec3 color = texelFetch(u_picture, ivec2(pixel - u_origin), 0).rgb;
    vec2 here = depth_at(pixel);
    // Frames, gutters and tiny panels stay plain paper.
    float loose = here.g;
    if (loose <= 0.0) {
        o_color = vec4(color, 1.0);
        return;
    }
    // Height of the relief: near things stand out of the page.
    float side = min(u_page.z, u_page.w);
    float relief = 0.06 * side;
    // Steps of about one and a half pixels of the depth map, which also smooths it a little.
    vec2 step = max(1.5 * u_page.zw / vec2(textureSize(u_depth, 0)), vec2(1.0));
    float dx = depth_at(pixel + vec2(step.x, 0.0)).r - depth_at(pixel - vec2(step.x, 0.0)).r;
    float dy = depth_at(pixel + vec2(0.0, step.y)).r - depth_at(pixel - vec2(0.0, step.y)).r;
    vec2 slope = vec2(dx / (2.0 * step.x), dy / (2.0 * step.y)) * relief;
    vec3 normal = normalize(vec3(-slope, 1.0));

    vec3 surface = vec3(pixel, here.r * relief);
    vec3 light = normalize(u_light - surface);
    vec3 halfway = normalize(light + vec3(0.0, 0.0, 1.0));
    float facing = max(dot(normal, halfway), 0.0);
    // A broad soft shine and a narrow glint on the edges of shapes.
    float shine = pow(facing, 24.0);
    float glint = pow(facing, 160.0);
    // Edges catch the light the most, as on embossed foil.
    float edge = clamp(length(slope) * 1.5, 0.0, 1.0);
    vec2 at = (pixel - u_page.xy) / side;
    float hue = dot(normal.xy, vec2(1.6, 1.1)) + (at.x + at.y) * 0.8 + u_phase;
    vec3 sheen = rainbow(hue) * (0.35 * shine + 0.45 * edge * shine);
    vec3 light_added = sheen + vec3(0.9 * glint + 0.25 * shine);
    light_added *= u_amount * loose;
    // Screen blend, so black ink stays black under a faint light and paper does not clip.
    o_color = vec4(1.0 - (1.0 - color) * (1.0 - clamp(light_added, 0.0, 1.0)), 1.0);
}
";

/// How strong the foil is for the pointer at `sway`: nothing in the middle, full a little away.
fn amount(sway: egui::Vec2, strength: f32) -> f32 {
    let t = (sway.length() / FULL_AT).clamp(0.0, 1.0);
    strength * t * t * (3.0 - 2.0 * t)
}

/// Where the light is over the page, as a share of it from the top left: it follows the pointer.
fn light_at(sway: egui::Vec2) -> egui::Vec2 {
    egui::vec2(0.5, 0.5) + sway * LIGHT_REACH
}

/// Draws the foil on the graphics card.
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

    /// Lights what `painter` has drawn of the page at `page_rect`.
    pub fn apply(
        &self,
        painter: &egui::Painter,
        page_rect: egui::Rect,
        depth: &egui::TextureHandle,
        sway: &Sway,
        strength: f32,
    ) {
        let at = sway.at();
        let amount = amount(at, strength);
        if amount <= 0.0 {
            return;
        }
        let light = page_rect.min + light_at(at) * page_rect.size();
        let height = 0.6 * page_rect.width().min(page_rect.height());
        let phase = 0.35 * (at.x - at.y);
        let depth = depth.clone();
        self.0.add(painter, page_rect, move |pass| {
            pass.rect("u_page", page_rect);
            pass.texture("u_depth", depth.id());
            pass.circle("u_light", Some(light), height);
            pass.number("u_amount", amount);
            pass.number("u_phase", phase);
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
    fn a_resting_pointer_leaves_the_page_alone() {
        assert_eq!(amount(egui::Vec2::ZERO, 1.0), 0.0);
        assert!(amount(egui::vec2(0.05, 0.0), 1.0) < 0.2);
        assert_eq!(amount(egui::vec2(0.5, 0.5), 0.7), 0.7);
        assert_eq!(amount(egui::vec2(1.0, 0.0), 0.0), 0.0);
    }

    #[test]
    fn the_light_follows_the_pointer_over_the_page() {
        assert_eq!(light_at(egui::Vec2::ZERO), egui::vec2(0.5, 0.5));
        let corner = light_at(egui::vec2(1.0, 1.0));
        assert!(corner.x > 0.9 && corner.y > 0.9, "{corner:?}");
        let left = light_at(egui::vec2(-1.0, 0.0));
        assert!(left.x < 0.2 && left.y == 0.5, "{left:?}");
    }

    /// The shader is checked by `glslangValidator` when it is installed.
    #[test]
    fn the_shader_compiles() {
        let dir = std::env::temp_dir().join("paneltrail_foil_shader");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("foil.frag");
        std::fs::write(&file, format!("#version 330\n{FRAGMENT}")).unwrap();
        let Ok(output) = std::process::Command::new("glslangValidator")
            .arg(&file)
            .output()
        else {
            return;
        };
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
}
