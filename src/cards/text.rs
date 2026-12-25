//! Text on pictures: the line that says where a card is from, and words of the reader's own.
//! Letters come from the fonts of the window, as masks that are then painted on the picture.

use super::Format;
use image::RgbaImage;
use serde::{Deserialize, Serialize};

/// Height of the citation's letters, in pixels of a full-size card.
pub const LINE_SIZE: f32 = 30.0;
/// A long citation goes on in further rows, up to this many.
const LINE_ROWS: usize = 3;

/// Text as a mask, one byte per pixel.
pub struct Line {
    pub width: u32,
    pub height: u32,
    pub(super) cover: Vec<u8>,
}

/// Where the citation is written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Spot {
    /// Beside the picture where there is room, or else near the bottom.
    #[default]
    Auto,
    Top,
    Bottom,
}

impl Spot {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Auto, "Beside the picture"),
        (Self::Top, "At the top"),
        (Self::Bottom, "At the bottom"),
    ];
}

/// Puts the citation on a dark strip. `picture` are the upper and lower side of what is drawn on
/// the card, in its pixels: the strip keeps clear of it where it can.
pub fn write_line(
    card: &mut RgbaImage,
    line: &Line,
    format: Format,
    spot: Spot,
    scale: f32,
    picture: Option<[f32; 2]>,
) {
    let (w, h) = card.dimensions();
    let px = |v: f32| (v * scale).round() as i64;
    let (pad_x, pad_y) = (px(16.0), px(7.0));
    let (strip_w, strip_h) = (
        i64::from(line.width) + 2 * pad_x,
        i64::from(line.height) + 2 * pad_y,
    );
    let height = i64::from(h);
    let middle = (i64::from(w) - strip_w) / 2;
    let usual = match format {
        // Apps put their buttons and captions over the bottom of a tall picture.
        Format::Tall => (h as f32 * 0.86) as i64 - strip_h,
        _ => height - strip_h - px(28.0),
    };
    let (left, top) = match (spot, picture) {
        (Spot::Top, _) => (
            middle,
            if format == Format::Tall {
                px(150.0)
            } else {
                px(28.0)
            },
        ),
        (Spot::Bottom, _) if format == Format::Tall => (middle, height - strip_h - px(28.0)),
        (Spot::Auto, Some([above, below])) => {
            let (gap, rim) = (px(14.0), px(10.0));
            let under = below.ceil() as i64 + gap;
            let over = above.floor() as i64 - gap - strip_h;
            if usual >= under {
                (corner(format, w, strip_w, scale), usual)
            } else if under + strip_h + rim <= height {
                (corner(format, w, strip_w, scale), under)
            } else if over >= rim {
                (middle, over)
            } else {
                (corner(format, w, strip_w, scale), usual)
            }
        }
        _ => (corner(format, w, strip_w, scale), usual),
    };
    let radius = (strip_h as f32 * 0.3).min(16.0 * scale);
    for y in 0..strip_h {
        for x in 0..strip_w {
            let beyond = |v: i64, size: i64| {
                let v = v as f32 + 0.5;
                (radius - v).max(v - (size as f32 - radius)).max(0.0)
            };
            let away = beyond(x, strip_w).hypot(beyond(y, strip_h));
            let inside = (radius - away + 0.5).clamp(0.0, 1.0);
            mix(card, left + x, top + y, [0; 3], 0.55 * inside);
        }
    }
    paint(card, line, left + pad_x, top + pad_y, [255; 3], 0.92);
}

/// Wide cards have it on the right, the others in the middle.
fn corner(format: Format, w: u32, strip_w: i64, scale: f32) -> i64 {
    match format {
        Format::Wide => i64::from(w) - strip_w - (32.0 * scale).round() as i64,
        _ => (i64::from(w) - strip_w) / 2,
    }
}

fn mix(picture: &mut RgbaImage, x: i64, y: i64, color: [u8; 3], share: f32) {
    let (w, h) = picture.dimensions();
    if x < 0 || y < 0 || x >= i64::from(w) || y >= i64::from(h) || share <= 0.0 {
        return;
    }
    let p = picture.get_pixel_mut(x as u32, y as u32);
    for (value, new) in p.0.iter_mut().zip(color) {
        let old = f32::from(*value);
        *value = (old + (f32::from(new) - old) * share).round() as u8;
    }
}

/// Paints the text with its upper left corner at `left`, `top`.
pub fn paint(
    picture: &mut RgbaImage,
    line: &Line,
    left: i64,
    top: i64,
    color: [u8; 3],
    strength: f32,
) {
    for (i, &cover) in (0i64..).zip(&line.cover) {
        let (x, y) = (i % i64::from(line.width), i / i64::from(line.width));
        let share = f32::from(cover) / 255.0 * strength;
        mix(picture, left + x, top + y, color, share);
    }
}

impl Line {
    pub fn size(&self) -> [u32; 2] {
        [self.width, self.height]
    }

    /// Paints it in a gray, with its upper left corner at a place.
    pub fn write(&self, picture: &mut RgbaImage, [left, top]: [i64; 2], gray: u8) {
        paint(picture, self, left, top, [gray; 3], 1.0);
    }

    /// The same letters, thicker by `radius` pixels all around, for an outline. It is larger by
    /// that much on every side.
    pub(super) fn swollen(&self, radius: f32) -> Self {
        let reach = radius.ceil().max(1.0) as i64;
        let (w, h) = (i64::from(self.width), i64::from(self.height));
        let (wide, high) = (w + 2 * reach, h + 2 * reach);
        let mut cover = vec![0u8; (wide * high) as usize];
        // How much of a pixel at each distance belongs to the outline of one letter pixel.
        let brush: Vec<(i64, i64, f32)> = (-reach..=reach)
            .flat_map(|y| (-reach..=reach).map(move |x| (x, y)))
            .map(|(x, y)| (x, y, radius + 1.0 - (x as f32).hypot(y as f32)))
            .filter(|(_, _, share)| *share > 0.0)
            .map(|(x, y, share)| (x, y, share.min(1.0)))
            .collect();
        let at = |x: i64, y: i64| {
            if x < 0 || y < 0 || x >= w || y >= h {
                0
            } else {
                self.cover[(y * w + x) as usize]
            }
        };
        for y in 0..h {
            for x in 0..w {
                let ink = at(x, y);
                if ink == 0 {
                    continue;
                }
                let around = [at(x - 1, y), at(x + 1, y), at(x, y - 1), at(x, y + 1)];
                if around.iter().all(|v| *v == 255) {
                    // Its neighbours reach as far.
                    let cell = &mut cover[((y + reach) * wide + x + reach) as usize];
                    *cell = ink.max(*cell);
                    continue;
                }
                for (dx, dy, share) in &brush {
                    let cell = &mut cover[((y + reach + dy) * wide + x + reach + dx) as usize];
                    *cell = ((f32::from(ink) * share) as u8).max(*cell);
                }
            }
        }
        Self {
            width: wide as u32,
            height: high as u32,
            cover,
        }
    }
}

/// How text is laid out.
#[derive(Clone, Debug)]
pub struct Letters {
    pub font: egui::FontFamily,
    /// Height of a row, in pixels.
    pub size: f32,
    /// Rows are no wider than this.
    pub widest: f32,
    /// Text beyond this many rows ends in "…".
    pub rows: usize,
    pub align: egui::Align,
}

/// The citation: `size` pixels high and at most `widest` pixels wide, in several rows if need be.
pub fn draw_line(ctx: &egui::Context, text: &str, size: f32, widest: f32) -> Option<Line> {
    let letters = Letters {
        font: egui::FontFamily::Proportional,
        size,
        widest,
        rows: LINE_ROWS,
        align: egui::Align::Center,
    };
    draw_text(ctx, text, &letters)
}

/// Without the signs that only change the emoji before them: its color, or the tone of its skin.
/// The fonts have one look for each, and would draw these as empty boxes.
fn plain_emoji(text: &str) -> String {
    let changes = |c: &char| matches!(c, '\u{fe0e}' | '\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}');
    text.chars().filter(|c| !changes(c)).collect()
}

/// Draws text with the fonts of the window.
pub fn draw_text(ctx: &egui::Context, text: &str, letters: &Letters) -> Option<Line> {
    let density = ctx.pixels_per_point();
    let font = egui::FontId::new(letters.size / density, letters.font.clone());
    let mut job = egui::text::LayoutJob::simple(
        plain_emoji(text),
        font,
        egui::Color32::WHITE,
        letters.widest / density,
    );
    job.wrap.max_rows = letters.rows;
    job.halign = letters.align;
    ctx.fonts_mut(|fonts| {
        let galley = fonts.layout_job(job);
        let width = (galley.size().x * density).ceil() as u32;
        let height = (galley.size().y * density).ceil() as u32;
        if width == 0 || height == 0 {
            return None;
        }
        // Rows in the middle are placed around 0.
        let origin = galley.rect.min.to_vec2();
        let atlas = fonts.image();
        let mut cover = vec![0u8; (width * height) as usize];
        for row in &galley.rows {
            for glyph in &row.row.glyphs {
                let uv = glyph.uv_rect;
                let corner =
                    (row.pos.to_vec2() + glyph.pos.to_vec2() + uv.offset - origin) * density;
                let (left, top) = (corner.x.round() as i64, corner.y.round() as i64);
                for v in uv.min[1]..uv.max[1] {
                    for u in uv.min[0]..uv.max[0] {
                        let x = left + i64::from(u - uv.min[0]);
                        let y = top + i64::from(v - uv.min[1]);
                        if x < 0 || y < 0 || x >= i64::from(width) || y >= i64::from(height) {
                            continue;
                        }
                        let ink = atlas.pixels[usize::from(v) * atlas.size[0] + usize::from(u)];
                        let cell = &mut cover[(y * i64::from(width) + x) as usize];
                        *cell = ink.a().max(*cell);
                    }
                }
            }
        }
        Some(Line {
            width,
            height,
            cover,
        })
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn emoji_lose_what_only_colors_them() {
        assert_eq!(
            super::plain_emoji("Hej ❤\u{fe0f} 👍\u{1f3fd}!"),
            "Hej ❤ 👍!"
        );
    }

    use super::*;

    fn block(width: u32, height: u32) -> Line {
        Line {
            width,
            height,
            cover: vec![255; (width * height) as usize],
        }
    }

    /// The rows of a gray card that the strip darkened.
    fn strip(format: Format, spot: Spot, picture: Option<[f32; 2]>) -> [u32; 2] {
        let [w, h] = format.size();
        let gray = image::Rgba([100, 100, 100, 255]);
        let mut card = RgbaImage::from_pixel(w, h, gray);
        write_line(&mut card, &block(300, 36), format, spot, 1.0, picture);
        let changed: Vec<u32> = card
            .enumerate_pixels()
            .filter(|(_, _, p)| **p != gray)
            .map(|(_, y, _)| y)
            .collect();
        [
            *changed.iter().min().unwrap(),
            *changed.iter().max().unwrap(),
        ]
    }

    #[test]
    fn the_citation_keeps_clear_of_the_picture() {
        // A picture that ends low leaves room only below it.
        let low = strip(Format::Tall, Spot::Auto, Some([192.0, 1728.0]));
        assert!(low[0] > 1728 && low[1] < 1920, "{low:?}");
        // One that ends higher does not pull it up from its usual place.
        let usual = strip(Format::Tall, Spot::Auto, Some([600.0, 1300.0]));
        assert_eq!(usual, strip(Format::Tall, Spot::Auto, None));
        // Room is only left above.
        let above = strip(Format::Tall, Spot::Auto, Some([192.0, 1920.0]));
        assert!(above[1] < 192, "{above:?}");
        // The reader's own choice goes first.
        assert!(strip(Format::Wide, Spot::Top, Some([0.0, 1080.0]))[1] < 200);
        assert!(strip(Format::Square, Spot::Bottom, None)[0] > 900);
    }

    #[test]
    fn long_citations_go_on_in_the_next_row() {
        let ctx = egui::Context::default();
        let (mut short, mut long) = (None, None);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let words = "A comic with a very long name that does not fit into one row · p. 12";
            short = draw_line(ui.ctx(), "p. 12", 30.0, 400.0);
            long = draw_line(ui.ctx(), words, 30.0, 400.0);
        });
        // Nothing paints here, which egui checks in debug builds.
        output.textures_delta.clear();
        let (short, long) = (short.unwrap(), long.unwrap());
        assert!(long.width <= 401 && long.height >= 2 * short.height);
        // Nothing is cut off at the sides.
        let inked =
            |x: u32| (0..long.height).any(|y| long.cover[(y * long.width + x) as usize] > 0);
        assert!((0..long.width / 4).any(inked) && (long.width * 3 / 4..long.width).any(inked));
    }

    #[test]
    fn an_outline_reaches_around_the_letters() {
        let thick = block(10, 4).swollen(3.0);
        assert_eq!((thick.width, thick.height), (16, 10));
        let at = |x: u32, y: u32| thick.cover[(y * 16 + x) as usize];
        assert_eq!((at(8, 0), at(0, 5), at(8, 5)), (255, 255, 255));
        // Round corners.
        assert_eq!(at(0, 0), 0);
    }
}
