//! Words of the reader's own on a card: large, in any color, with an outline that keeps them
//! readable on any picture.

use super::text::{Letters, Line, draw_text, paint};
use super::{Format, Layout};
use image::RgbaImage;

/// Sizes in pixels of a full-size card.
pub(super) const SIZES: std::ops::RangeInclusive<f32> = 24.0..=360.0;
const FIRST_SIZE: f32 = 110.0;
/// Rows end before the sides of the card.
const WIDEST: f32 = 0.92;
const MOST_ROWS: usize = 8;
/// Width of the outline by the size of the letters.
const OUTLINE: f32 = 0.07;

pub(super) const COLORS: [([u8; 3], &str); 5] = [
    ([255, 255, 255], "White"),
    ([20, 20, 20], "Black"),
    ([255, 220, 40], "Yellow"),
    ([240, 50, 50], "Red"),
    ([70, 170, 255], "Blue"),
];

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Words {
    pub(super) id: u64,
    pub(super) text: String,
    pub(super) size: f32,
    pub(super) color: [u8; 3],
    pub(super) outline: bool,
    /// The letters of speech balloons.
    pub(super) comic: bool,
    /// Distance of their middle from the card's, as a share of the card.
    pub(super) offset: [f32; 2],
}

/// Where words are on the card, as shares of it.
pub(super) struct Reach {
    pub(super) id: u64,
    pub(super) middle: [f32; 2],
    /// Half their width and height.
    pub(super) half: [f32; 2],
}

/// Words are not taller than this share of the card.
const TALLEST: f32 = 0.94;

impl Words {
    /// New words go to the upper part of the card, clear of its middle.
    pub(super) fn new(id: u64) -> Self {
        Self {
            id,
            text: crate::lang::tr("Your text"),
            size: FIRST_SIZE,
            color: COLORS[0].0,
            outline: true,
            comic: true,
            offset: [Layout::START.offset[0], -0.3],
        }
    }

    /// Paints them on a card drawn at `scale`. Says how far they reach.
    pub(super) fn draw(
        &self,
        ctx: &egui::Context,
        card: &mut RgbaImage,
        format: Format,
        scale: f32,
    ) -> Option<Reach> {
        let [w, h] = [card.width() as f32, card.height() as f32];
        let font = if self.comic {
            egui::FontFamily::Name(crate::fonts::LETTERING.into())
        } else {
            egui::FontFamily::Proportional
        };
        let mut letters = Letters {
            font,
            size: self.size * scale,
            widest: format.size()[0] as f32 * WIDEST * scale,
            rows: MOST_ROWS,
            align: egui::Align::Center,
        };
        let mut line = draw_text(ctx, self.text.trim(), &letters)?;
        // Many rows get smaller, so that all of them are on the card.
        while line.height as f32 > h * TALLEST && letters.size > SIZES.start() * scale {
            letters.size *= 0.9;
            line = draw_text(ctx, self.text.trim(), &letters)?;
        }
        let half = [line.width as f32 / w / 2.0, line.height as f32 / h / 2.0];
        let middle = [0, 1].map(|i| {
            let least = half[i].min(0.5);
            (0.5 + self.offset[i]).clamp(least, 1.0 - least)
        });
        let place = |line: &Line| {
            let left = w * middle[0] - line.width as f32 / 2.0;
            let top = h * middle[1] - line.height as f32 / 2.0;
            (left.round() as i64, top.round() as i64)
        };
        if self.outline {
            let thick = line.swollen((letters.size * OUTLINE).max(1.0));
            let (left, top) = place(&thick);
            paint(card, &thick, left, top, self.outline_color(), 1.0);
        }
        let (left, top) = place(&line);
        paint(card, &line, left, top, self.color, 1.0);
        Some(Reach {
            id: self.id,
            middle,
            half,
        })
    }

    /// Dark around light letters and the other way round.
    fn outline_color(&self) -> [u8; 3] {
        let [r, g, b] = self.color.map(u32::from);
        if r * 3 + g * 6 + b > 900 {
            [10; 3]
        } else {
            [250; 3]
        }
    }
}
