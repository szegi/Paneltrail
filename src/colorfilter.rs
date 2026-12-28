//! Colour filters for the pages, run on the graphics card: daltonization for the three kinds of
//! colour blindness, plus high contrast and low saturation (the same set of modes as Datadog's
//! visual accessibility options). The filter works on the finished picture: what is already on
//! screen in an area is copied into a texture and drawn back through a shader, so pages,
//! translations and guided view are all covered, at any zoom.

use crate::gpu::Effect;
use eframe::{egui, glow};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorFilter {
    #[default]
    Off,
    Protanopia,
    Deuteranopia,
    Tritanopia,
    HighContrast,
    LowSaturation,
    Vivid,
    BlackAndWhite,
}

type Matrix = [[f32; 3]; 3];

const IDENTITY: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

// What each kind of colour blindness sees, for linear RGB (Machado, Oliveira and Fernandes 2009,
// full severity).
const SEEN_PROTANOPIA: Matrix = [
    [0.152286, 1.052583, -0.204868],
    [0.114503, 0.786281, 0.099216],
    [-0.003882, -0.048116, 1.051998],
];
const SEEN_DEUTERANOPIA: Matrix = [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.011820, 0.042940, 0.968881],
];
const SEEN_TRITANOPIA: Matrix = [
    [1.255528, -0.076749, -0.178779],
    [-0.078411, 0.930809, 0.147602],
    [0.004733, 0.691367, 0.303900],
];

// Where the part of a colour that cannot be seen goes instead. The amounts were picked by
// comparing many colour pairs before and after, as the colour-blind reader sees them.
/// Lost red turns into lightness and blue.
const SPREAD_RED_GREEN: Matrix = [[0.0, 0.0, 0.0], [0.7, 1.0, 0.0], [1.0, 0.0, 1.0]];
/// Lost blue turns into red.
const SPREAD_BLUE: Matrix = [[1.0, 0.0, 1.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.0]];

const LUMINANCE: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// Share of the colour that low saturation takes away at full strength.
const MOST_DESATURATION: f32 = 0.6;

impl ColorFilter {
    pub const ALL: [Self; 8] = [
        Self::Off,
        Self::Protanopia,
        Self::Deuteranopia,
        Self::Tritanopia,
        Self::HighContrast,
        Self::LowSaturation,
        Self::Vivid,
        Self::BlackAndWhite,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Original colors",
            Self::Protanopia => "Protanopia",
            Self::Deuteranopia => "Deuteranopia",
            Self::Tritanopia => "Tritanopia",
            Self::HighContrast => "High contrast",
            Self::LowSaturation => "Low saturation",
            Self::Vivid => "Vivid colors",
            Self::BlackAndWhite => "Black and white",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Off => "Pages as they were drawn.",
            Self::Protanopia => {
                "Red-blind: reds that look like greens or browns shift toward blue."
            }
            Self::Deuteranopia => {
                "Green-blind, the most common kind: greens and reds move apart in blue and lightness."
            }
            Self::Tritanopia => "Blue-blind: blues and greens, yellows and pinks move apart.",
            Self::HighContrast => "Darker darks, lighter lights and stronger colors.",
            Self::LowSaturation => "Calmer colors, for eyes that tire of bright ones.",
            Self::Vivid => "Stronger colors, for faded prints.",
            Self::BlackAndWhite => "Without colors, as in a newspaper.",
        }
    }

    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|f| *f == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }

    /// The change to linear RGB. Greys stay as they are, so black-and-white pages do too.
    fn matrix(self, strength: f32) -> Matrix {
        let (seen, spread) = match self {
            Self::Off | Self::HighContrast => return IDENTITY,
            Self::LowSaturation | Self::Vivid | Self::BlackAndWhite => {
                let grey = strength
                    * match self {
                        Self::Vivid => -MOST_DESATURATION,
                        Self::BlackAndWhite => 1.0,
                        _ => MOST_DESATURATION,
                    };
                return build(|row, column| {
                    (1.0 - grey) * IDENTITY[row][column] + grey * LUMINANCE[column]
                });
            }
            Self::Protanopia => (SEEN_PROTANOPIA, SPREAD_RED_GREEN),
            Self::Deuteranopia => (SEEN_DEUTERANOPIA, SPREAD_RED_GREEN),
            Self::Tritanopia => (SEEN_TRITANOPIA, SPREAD_BLUE),
        };
        // colour + spread * (colour - seen)
        build(|row, column| {
            let moved: f32 = (0..3)
                .map(|k| spread[row][k] * (IDENTITY[k][column] - seen[k][column]))
                .sum();
            IDENTITY[row][column] + strength * moved
        })
    }

    fn contrast(self, strength: f32) -> f32 {
        if self == Self::HighContrast {
            strength
        } else {
            0.0
        }
    }
}

fn build(cell: impl Fn(usize, usize) -> f32) -> Matrix {
    std::array::from_fn(|row| std::array::from_fn(|column| cell(row, column)))
}

/// Takes blue and some green out, as a lamp in the evening does. What is black stays black.
fn warmed(matrix: &Matrix, warmth: f32) -> Matrix {
    /// Shares of red, green and blue that go at full warmth, in linear light.
    const TAKEN: [f32; 3] = [0.0, 0.42, 0.82];
    build(|row, column| matrix[row][column] * (1.0 - TAKEN[row] * warmth))
}

const FRAGMENT: &str = "
uniform sampler2D u_picture;
uniform vec2 u_origin;
uniform mat3 u_colors;
uniform float u_contrast;
out vec4 o_color;

vec3 to_linear(vec3 c) {
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), c));
}

vec3 from_linear(vec3 c) {
    return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), c));
}

void main() {
    vec3 color = texelFetch(u_picture, ivec2(gl_FragCoord.xy - u_origin), 0).rgb;
    color = from_linear(clamp(u_colors * to_linear(color), 0.0, 1.0));
    color = mix(color, color * color * (3.0 - 2.0 * color), u_contrast);
    o_color = vec4(color, 1.0);
}
";

/// Draws [`ColorFilter`]s.
pub struct Renderer(Effect);

impl Default for Renderer {
    fn default() -> Self {
        Self(Effect::new(FRAGMENT))
    }
}

impl Renderer {
    /// Why filters do not work on this computer, once that is known.
    pub fn error(&self) -> Option<String> {
        self.0.error()
    }

    /// Filters everything `painter` has drawn in `area` so far.
    pub fn apply(
        &self,
        painter: &egui::Painter,
        area: egui::Rect,
        filter: ColorFilter,
        strength: f32,
        warmth: f32,
    ) {
        let filters = filter != ColorFilter::Off && strength > 0.0;
        if !filters && warmth <= 0.0 {
            return;
        }
        let matrix = warmed(&filter.matrix(strength), warmth);
        let contrast = filter.contrast(strength);
        self.0.add(painter, area, move |pass| {
            pass.matrix("u_colors", &matrix);
            pass.number("u_contrast", contrast);
        });
    }

    pub fn destroy(&self, gl: &glow::Context) {
        self.0.destroy(gl);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Color = [f32; 3];

    fn times(matrix: &Matrix, c: Color) -> Color {
        std::array::from_fn(|row| (0..3).map(|k| matrix[row][k] * c[k]).sum::<f32>())
    }

    fn linear(hex: u32) -> Color {
        [16, 8, 0].map(|shift| {
            let c = ((hex >> shift) & 255) as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        })
    }

    #[test]
    fn warm_pages_lose_blue_and_keep_red() {
        let [red, green, blue] = times(&warmed(&IDENTITY, 1.0), [1.0; 3]);
        assert!(red == 1.0 && green < red && blue < green && blue > 0.0);
        assert_eq!(warmed(&IDENTITY, 0.0), IDENTITY);
    }

    /// How different two colours look (CIE 1976).
    fn difference(a: Color, b: Color) -> f32 {
        let lab = |c: Color| {
            let [r, g, b] = c.map(|v| v.clamp(0.0, 1.0));
            let f = |t: f32| {
                if t > 0.008856 {
                    t.cbrt()
                } else {
                    7.787 * t + 16.0 / 116.0
                }
            };
            let x = f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.9505);
            let y = f(0.2126 * r + 0.7152 * g + 0.0722 * b);
            let z = f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.089);
            [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
        };
        let (a, b) = (lab(a), lab(b));
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
    }

    #[test]
    fn colors_that_looked_alike_move_apart() {
        let red_green = [
            (0xc03030, 0x5a6a20),
            (0xe07020, 0x90a020),
            (0xd04040, 0x707040),
        ];
        let blue_yellow = [
            (0x3060d0, 0x208060),
            (0xf0e060, 0xf0c0e0),
            (0x60a0e0, 0x50b0a0),
        ];
        for (filter, seen, pairs) in [
            (ColorFilter::Protanopia, SEEN_PROTANOPIA, red_green),
            (ColorFilter::Deuteranopia, SEEN_DEUTERANOPIA, red_green),
            (ColorFilter::Tritanopia, SEEN_TRITANOPIA, blue_yellow),
        ] {
            let fixed = |c| times(&filter.matrix(1.0), c).map(|v| v.clamp(0.0, 1.0));
            for (a, b) in pairs {
                let (a, b) = (linear(a), linear(b));
                let before = difference(times(&seen, a), times(&seen, b));
                let after = difference(times(&seen, fixed(a)), times(&seen, fixed(b)));
                assert!(after > before * 2.0, "{filter:?}: {before} -> {after}");
            }
        }
    }

    #[test]
    fn greys_stay_grey() {
        for filter in ColorFilter::ALL {
            for strength in [0.0, 0.5, 1.0] {
                for grey in [0.0, 0.2, 1.0] {
                    for c in times(&filter.matrix(strength), [grey; 3]) {
                        assert!((c - grey).abs() < 1e-4, "{filter:?}");
                    }
                }
            }
            assert_eq!(filter.matrix(0.0), IDENTITY);
        }
    }

    #[test]
    fn the_key_goes_through_all_filters() {
        let mut filter = ColorFilter::Off;
        for expected in ColorFilter::ALL.into_iter().skip(1) {
            filter = filter.next();
            assert_eq!(filter, expected);
        }
        assert_eq!(filter.next(), ColorFilter::Off);
    }
}
