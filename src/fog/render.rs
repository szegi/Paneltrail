//! The shader that draws the cover, and what it is told about how the cover looks.

use super::{Cover, FLASHLIGHT, GLOW, MOST_PANELS, PULSE_SECONDS, Style};
use crate::geometry::NormRect;
use crate::gpu::Effect;
use eframe::{egui, glow};

const FRAGMENT: &str = "
uniform sampler2D u_picture;
uniform vec2 u_origin;
uniform vec4 u_page;
uniform vec4 u_panels[64];
uniform float u_cover[64];
uniform int u_count;
uniform float u_radius;
uniform float u_dark;
uniform sampler2D u_scratches;
uniform int u_scratched;
uniform sampler2D u_paper;
uniform int u_papered;
uniform int u_style;
uniform float u_cell;
uniform int u_dissolve;
uniform int u_next;
uniform float u_pulse;
uniform float u_glow;
uniform vec3 u_light;
out vec4 o_color;

const vec3 AMBER = vec3(1.0, 0.667, 0.157);

// Art between or beside the panels belongs to the panel next to it, and where panels overlap,
// to the smallest.
float cover_at(vec2 pixel) {
    vec2 p = vec2(pixel.x - u_page.x, u_page.y + u_page.w - pixel.y);
    float nearest = 1e9;
    float smallest = 1e9;
    float cover = 0.0;
    for (int i = 0; i < u_count; i++) {
        vec4 panel = u_panels[i] * vec4(u_page.zw, u_page.zw);
        vec2 outside = max(max(panel.xy - p, p - panel.zw), vec2(0.0));
        float away = outside.x + outside.y;
        float size = (panel.z - panel.x) * (panel.w - panel.y);
        if (away < nearest - 0.01 || (away < nearest + 0.01 && size < smallest)) {
            nearest = away;
            smallest = size;
            cover = u_cover[i];
        }
    }
    return cover;
}

// A texture laid over the page, at a point on screen.
float over_page(sampler2D map, vec2 pixel) {
    vec2 at = (pixel - u_page.xy) / u_page.zw;
    return textureLod(map, vec2(at.x, 1.0 - at.y), 0.0).r;
}

// The cell of the regions under a point on screen.
ivec2 region_cell(vec2 pixel) {
    vec2 at = (pixel - u_page.xy) / u_page.zw;
    ivec2 size = textureSize(u_paper, 0);
    return clamp(ivec2(vec2(at.x, 1.0 - at.y) * vec2(size)), ivec2(0), size - 1);
}

int region_of(ivec2 cell) {
    return int(texelFetch(u_paper, cell, 0).g * 255.0 + 0.5);
}

// The panel a point belongs to by its drawn shape: 0 for paper, 255 when up to the boxes,
// otherwise the panel's number from 1. Paper at the edge of a panel goes with the panel, so
// that its soft edge is covered as the panel is.
int region_at(vec2 pixel) {
    ivec2 cell = region_cell(pixel);
    int region = region_of(cell);
    if (region == 0) {
        ivec2 size = textureSize(u_paper, 0);
        for (int i = 0; i < 4; i++) {
            ivec2 step = i == 0 ? ivec2(1, 0) : i == 1 ? ivec2(-1, 0) : i == 2 ? ivec2(0, 1) : ivec2(0, -1);
            int beside = region_of(clamp(cell + step, ivec2(0), size - 1));
            if (beside != 0) {
                return beside;
            }
        }
    }
    return region;
}

float hash(vec2 p) {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}

float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x),
               mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}

float luma(vec3 color) {
    return dot(color, vec3(0.299, 0.587, 0.114));
}

// The picture around a point on screen, averaged over about `width` pixels.
vec3 around(vec2 pixel, float width) {
    vec2 size = vec2(textureSize(u_picture, 0));
    return textureLod(u_picture, (pixel - u_origin) / size, log2(max(width, 1.0))).rgb;
}

// Round dots on a grid of `cell` pixels turned by `angle`; `tone` from 0 to 1 sizes them.
// Gives how much of the pixel is dot and, in `ink`, the picture under the dot's middle.
float dots(vec2 pixel, float cell, float angle, float spread, out vec3 ink) {
    vec2 p = pixel - u_page.xy;
    mat2 turn = mat2(cos(angle), sin(angle), -sin(angle), cos(angle));
    vec2 q = turn * p / cell;
    vec2 middle = floor(q) + 0.5;
    ink = around(u_page.xy + (middle * cell) * turn, max(cell * 1.5, u_radius * 0.5));
    float tone = clamp(1.0 - luma(ink), 0.0, 1.0);
    float radius = spread + (0.74 - spread) * sqrt(tone);
    float soft = 1.0 / cell;
    return 1.0 - smoothstep(radius - soft, radius + soft, length(q - middle));
}

// The printed look of a covered pixel.
vec3 styled(vec3 covered, vec2 pixel) {
    vec2 p = pixel - u_page.xy;
    vec3 ink;
    if (u_style == 1) {
        // Ben-Day dots: coloured dots on yellowed newsprint.
        float spot = dots(pixel, u_cell, 0.2618, 0.22, ink);
        vec3 bright = clamp(mix(vec3(luma(ink)), ink, 1.6) * 0.9, 0.0, 1.0);
        vec3 paper = vec3(0.96, 0.93, 0.84) - 0.03 * noise(p * 0.35);
        return mix(paper, bright, spot);
    }
    if (u_style == 2) {
        // Screentone: black dots at 45 degrees that grow into each other in the dark.
        float spot = dots(pixel, u_cell * 0.8, 0.7854, 0.0, ink);
        return mix(vec3(0.97), vec3(0.07), spot);
    }
    if (u_style == 3) {
        // Frosted glass with the grain of paper.
        vec3 frost = mix(covered, vec3(0.93, 0.95, 0.97), 0.38);
        float grain = (noise(p * 0.8) - 0.5) * 0.08 + (hash(floor(p)) - 0.5) * 0.06;
        float fibres = (noise(vec2(p.x * 0.04, p.y * 0.5)) - 0.5) * 0.05;
        return clamp(frost + grain + fibres, 0.0, 1.0);
    }
    if (u_style == 4) {
        // Heavy ink: pooled black, hatching in the half-tones.
        ink = around(pixel, max(u_cell * 2.0, u_radius * 0.5));
        float level = luma(ink) + (noise(p / (u_cell * 1.5)) - 0.5) * 0.35;
        vec3 black = vec3(0.05, 0.05, 0.07);
        vec3 paper = vec3(0.95, 0.93, 0.88);
        float pooled = 1.0 - smoothstep(0.5, 0.56, level);
        float line = abs(fract((p.x + p.y) / (u_cell * 0.9)) - 0.5);
        float hatch = (1.0 - smoothstep(0.1, 0.16, line)) * (1.0 - smoothstep(0.74, 0.8, level));
        return mix(paper, black, max(pooled, hatch));
    }
    return covered;
}

// How much the edge of the next panel glows here.
float glow_at(vec2 pixel) {
    if (u_next < 0 || u_next >= u_count || u_pulse <= 0.0) {
        return 0.0;
    }
    vec4 panel = u_panels[u_next] * vec4(u_page.zw, u_page.zw);
    vec2 p = vec2(pixel.x - u_page.x, u_page.y + u_page.w - pixel.y);
    vec2 outside = max(panel.xy - p, p - panel.zw);
    float away = length(max(outside, 0.0)) + min(max(outside.x, outside.y), 0.0);
    float band = 1.0 - smoothstep(0.0, u_glow, abs(away + u_glow * 0.5));
    if (u_papered > 0) {
        // Along the panel's drawn edge, also where it is slanted or round.
        float near = 0.0;
        for (int i = 0; i < 9; i++) {
            float angle = float(i) * 0.785398;
            vec2 at = pixel + (i == 8 ? 0.0 : u_glow) * vec2(cos(angle), sin(angle));
            int region = region_of(region_cell(at));
            bool inside = region == u_next + 1;
            if (region == 255) {
                vec2 q = vec2(at.x - u_page.x, u_page.y + u_page.w - at.y);
                inside = all(greaterThanEqual(q, panel.xy)) && all(lessThanEqual(q, panel.zw));
            }
            near += inside ? 1.0 : 0.0;
        }
        band = 1.0 - abs(near / 9.0 * 2.0 - 1.0);
        band *= step(0.5, near) * step(near, 8.5);
    }
    return band * u_pulse * u_cover[u_next];
}

void main() {
    vec2 pixel = gl_FragCoord.xy;
    vec3 color = texelFetch(u_picture, ivec2(pixel - u_origin), 0).rgb;
    float own = cover_at(pixel);
    float paper = 0.0;
    if (u_papered > 0) {
        int region = region_at(pixel);
        if (region > 0 && region <= u_count) {
            own = u_cover[region - 1];
        }
        paper = over_page(u_paper, pixel);
    }
    // Paper, wiping and the flashlight lift the cover softly, also while it dissolves.
    float lift = 1.0 - paper;
    if (u_scratched > 0) {
        lift *= 1.0 - over_page(u_scratches, pixel);
    }
    if (u_light.z > 0.0) {
        lift *= smoothstep(u_light.z * 0.45, u_light.z, distance(pixel, u_light.xy));
    }
    float cover = own * lift;
    vec3 result = color;
    if (cover > 0.0) {
        vec3 covered = color;
        if (u_radius > 0.0 && (u_style == 0 || u_style == 3)) {
            vec2 size = vec2(textureSize(u_picture, 0));
            // Nothing from outside the page may bleed in.
            vec2 low = max(u_page.xy - u_origin, vec2(0.0)) + 1.0;
            vec2 high = min(u_page.xy + u_page.zw - u_origin, size) - 1.0;
            float radius = max(u_radius * (u_dissolve > 0 ? 1.0 : cover), 1.0);
            float level = max(log2(radius * 0.45), 0.0);
            vec4 sum = vec4(0.0);
            for (int i = 0; i < 32; i++) {
                float ring = sqrt((float(i) + 0.5) / 32.0);
                float angle = float(i) * 2.39996;
                vec2 at = pixel - u_origin + radius * ring * vec2(cos(angle), sin(angle));
                float weight = exp(-2.0 * ring * ring);
                at = clamp(at, low, max(low, high));
                sum += weight * vec4(textureLod(u_picture, at / size, level).rgb, 1.0);
            }
            covered = sum.rgb / sum.a;
        }
        covered = styled(covered, pixel);
        covered = mix(covered, vec3(0.04), u_dark);
        if (u_dissolve > 0) {
            // Clears up grain by grain instead of fading.
            vec2 p = pixel - u_page.xy;
            float grain = 0.7 * noise(p / max(u_cell * 1.8, 4.0)) + 0.3 * hash(floor(p / 2.0));
            float left = own * 1.2 - 0.1;
            float shown = smoothstep(grain - 0.04, grain + 0.04, left) * smoothstep(0.0, 0.6, lift);
            result = mix(color, covered, shown);
            float moving = step(0.001, own) * step(own, 0.999) * lift;
            float rim = (1.0 - smoothstep(0.0, 0.07, abs(left - grain))) * moving;
            result = mix(result, AMBER, rim * 0.6);
        } else {
            result = mix(color, covered, smoothstep(0.0, 0.6, cover));
        }
    }
    result = mix(result, AMBER, glow_at(pixel) * 0.55);
    o_color = vec4(result, 1.0);
}
";

/// How the cover looks, besides how much of each panel it covers.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub cover: Cover,
    pub strength: f32,
    pub style: Style,
    /// Panels clear up grain by grain.
    pub dissolve: bool,
    /// The panel whose edge glows, and how bright the glow is now, from 0 to 1.
    pub next: Option<(usize, f32)>,
    /// Where the flashlight shines on screen.
    pub light: Option<egui::Pos2>,
    /// Places that were wiped off.
    pub scratches: Option<egui::TextureId>,
    /// Which panel each place is by its drawn shape, from [`Regions::picture`]; the paper
    /// stays clear.
    pub paper: Option<egui::TextureId>,
}

impl Look {
    pub fn new(cover: Cover, strength: f32) -> Self {
        Self {
            cover,
            strength,
            style: Style::Plain,
            dissolve: false,
            next: None,
            light: None,
            scratches: None,
            paper: None,
        }
    }
}

/// How bright the glow around the next panel is `seconds` into its pulse.
pub fn pulse(seconds: f64) -> f32 {
    let beat = (seconds / PULSE_SECONDS).fract() as f32;
    0.35 + 0.65 * (0.5 - 0.5 * (beat * std::f32::consts::TAU).cos())
}

/// Covers unread panels on the graphics card.
pub struct Renderer(Effect);

impl Default for Renderer {
    fn default() -> Self {
        Self(Effect::with_smaller_copies(FRAGMENT))
    }
}

impl Renderer {
    /// Why the blur does not work on this computer, once that is known.
    pub fn error(&self) -> Option<String> {
        self.0.error()
    }

    /// Covers each panel of the page drawn at `page_rect` as much as it says (0 to 1), the way
    /// `look` says.
    pub fn apply(
        &self,
        painter: &egui::Painter,
        page_rect: egui::Rect,
        panels: &[(NormRect, f32)],
        look: Look,
    ) {
        let panels = &panels[..panels.len().min(MOST_PANELS)];
        if panels.iter().all(|(_, cover)| *cover <= 0.0) {
            return;
        }
        let rects: Vec<[f32; 4]> = panels
            .iter()
            .map(|(r, _)| [r.x0, r.y0, r.x1, r.y1])
            .collect();
        let covers: Vec<f32> = panels.iter().map(|(_, cover)| *cover).collect();
        let strength = look.strength;
        let (radius, dark) = match look.cover {
            Cover::Blur => (page_rect.width() * (0.01 + 0.04 * strength), 0.15),
            Cover::Dark => (0.0, 0.75 + 0.25 * strength),
        };
        // Printed patterns are bright already.
        let dark = match look.style {
            Style::Plain | Style::Frosted => dark,
            _ if look.cover == Cover::Blur => 0.0,
            _ => dark,
        };
        let (next, pulse) = look
            .next
            .filter(|(panel, _)| *panel < panels.len())
            .map_or((-1, 0.0), |(panel, pulse)| (panel as i32, pulse));
        self.0.add(painter, page_rect, move |pass| {
            pass.rect("u_page", page_rect);
            pass.vec4s("u_panels", &rects);
            pass.numbers("u_cover", &covers);
            pass.integer("u_count", rects.len() as i32);
            pass.number("u_radius", pass.pixels(radius));
            pass.number("u_dark", dark);
            pass.integer("u_style", look.style.number());
            pass.number("u_cell", pass.pixels(3.5 + 4.0 * strength));
            pass.integer("u_dissolve", i32::from(look.dissolve));
            pass.integer("u_next", next);
            pass.number("u_pulse", pulse);
            pass.number("u_glow", pass.pixels(GLOW));
            pass.circle("u_light", look.light, FLASHLIGHT);
            pass.integer("u_scratched", i32::from(look.scratches.is_some()));
            if let Some(scratches) = look.scratches {
                pass.texture("u_scratches", scratches);
            }
            pass.integer("u_papered", i32::from(look.paper.is_some()));
            if let Some(paper) = look.paper {
                pass.texture_in("u_paper", paper, 2);
            }
        });
    }

    pub fn destroy(&self, gl: &glow::Context) {
        self.0.destroy(gl);
    }
}
