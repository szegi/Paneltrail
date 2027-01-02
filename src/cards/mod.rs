//! Social-media cards: a panel or a speech balloon, cleanly cropped, on a blurred copy of its
//! surroundings, in a shape for posts or stories and with an optional line saying where it is
//! from. Cut-out objects and words can stand in front of it, or on a card of their own.

use crate::cutouts::Item;
use crate::geometry::NormRect;
use crate::lang::tr;
use cut::{crop, cut_balloon, tidy};
pub use cut::{cut_balloons, cut_panel};
use image::RgbaImage;
use image::imageops::{self, FilterType};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub use studio::{Studio, write_card};
pub use text::{LINE_SIZE, Letters, Line, Spot, draw_line, draw_text, paint, write_line};

mod caption;
mod cut;
mod studio;
mod text;
mod words;

pub use caption::{Origin, cited, wording};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    #[default]
    Wide,
    Square,
    Tall,
    Portrait,
}

impl Format {
    const ALL: [Self; 4] = [Self::Wide, Self::Square, Self::Tall, Self::Portrait];

    pub fn size(self) -> [u32; 2] {
        match self {
            Self::Wide => [1920, 1080],
            Self::Square => [1080, 1080],
            Self::Tall => [1080, 1920],
            Self::Portrait => [1080, 1350],
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Wide => "16:9",
            Self::Square => "1:1",
            Self::Tall => "9:16",
            Self::Portrait => "4:5",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Wide => "1920 × 1080, for thumbnails and posts",
            Self::Square => "1080 × 1080, for posts, chats and profile pictures",
            Self::Tall => "1080 × 1920, for stories, reels and shorts",
            Self::Portrait => "1080 × 1350, for posts that fill more of a phone",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CardSettings {
    pub format: Format,
    /// Write the comic and the page on the card.
    pub citation: bool,
    /// Where the citation goes.
    pub spot: Spot,
    /// How large it is; 1 is the usual size.
    pub size: f32,
    /// The reader's own wording, with `{comic}`, `{page}` and `{note}` in it.
    pub wording: Option<String>,
}

impl Default for CardSettings {
    fn default() -> Self {
        Self {
            format: Format::Wide,
            citation: true,
            spot: Spot::Auto,
            size: 1.0,
            wording: None,
        }
    }
}

/// What the reader picked on a page.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pick {
    Balloon {
        balloon: NormRect,
        panel: NormRect,
    },
    Panel(NormRect),
    /// Drawn by hand, so it is taken exactly as it is.
    Area(NormRect),
}

impl Pick {
    /// The balloon or else the panel at a point of the page; the whole page outside both.
    pub fn at(balloons: &[NormRect], panels: &[NormRect], x: f32, y: f32) -> Self {
        let smallest = |rects: &[NormRect], x: f32, y: f32| {
            rects
                .iter()
                .filter(|r| r.contains_point(x, y))
                .min_by(|a, b| a.area().total_cmp(&b.area()))
                .copied()
        };
        match smallest(balloons, x, y) {
            Some(balloon) => {
                let (cx, cy) = balloon.center();
                let panel = smallest(panels, cx, cy).or_else(|| smallest(panels, x, y));
                Self::Balloon {
                    balloon,
                    panel: panel.unwrap_or(NormRect::FULL),
                }
            }
            None => Self::Panel(smallest(panels, x, y).unwrap_or(NormRect::FULL)),
        }
    }

    pub fn rect(&self) -> NormRect {
        match *self {
            Self::Balloon { balloon, .. } => balloon,
            Self::Panel(rect) | Self::Area(rect) => rect,
        }
    }

    pub fn map(self, place: impl Fn(NormRect) -> NormRect) -> Self {
        match self {
            Self::Balloon { balloon, panel } => Self::Balloon {
                balloon: place(balloon),
                panel: place(panel),
            },
            Self::Panel(rect) => Self::Panel(place(rect)),
            Self::Area(rect) => Self::Area(place(rect)),
        }
    }

    /// From the page in the file to the page as it is shown; see [`crate::trim`].
    pub fn shown(self, comic: &Path, page: usize) -> Self {
        self.map(|rect| crate::trim::shown(comic, page, rect))
    }

    /// The other way round.
    pub fn in_file(self, comic: &Path, page: usize) -> Self {
        self.map(|rect| crate::trim::in_file(comic, page, rect))
    }

    /// The same but for what is lost by measuring it on the page as it is shown and back.
    pub fn is_same(&self, other: &Self) -> bool {
        let (a, b) = (self.rect(), other.rect());
        let apart = [a.x0 - b.x0, a.y0 - b.y0, a.x1 - b.x1, a.y1 - b.y1];
        std::mem::discriminant(self) == std::mem::discriminant(other)
            && apart.iter().all(|by| by.abs() < 1e-4)
    }
}

/// The pictures a card is made of.
pub struct Source {
    page: Option<usize>,
    /// Cut out along its outline where possible.
    balloon: Option<RgbaImage>,
    panel: RgbaImage,
    /// The panel is only there for the background.
    bare: bool,
    /// What was picked, for the name of the file.
    what: &'static str,
}

impl Source {
    pub fn cut(page: &RgbaImage, index: usize, pick: &Pick) -> Self {
        let (balloon, panel) = match pick {
            Pick::Balloon { balloon, panel } => (
                Some(cut_balloon(page, balloon).unwrap_or_else(|| crop(page, balloon))),
                crop(page, &tidy(page, panel)),
            ),
            Pick::Panel(panel) => (None, crop(page, &tidy(page, panel))),
            Pick::Area(area) => (None, crop(page, area)),
        };
        Self {
            page: Some(index),
            balloon,
            panel,
            bare: false,
            what: match pick {
                Pick::Balloon { .. } => "balloon",
                Pick::Panel(rect) if *rect == NormRect::FULL => "page",
                Pick::Panel(_) => "panel",
                Pick::Area(_) => "area",
            },
        }
    }

    /// Nothing but the background for a cut-out object.
    fn behind(item: &Item) -> Self {
        let panel = item.cutout.around.clone().unwrap_or_else(|| {
            let mut own = item.cutout.image.clone();
            for p in own.pixels_mut() {
                let cover = f32::from(p.0[3]) / 255.0;
                let on_gray = |v: u8| (f32::from(v) * cover + 110.0 * (1.0 - cover)) as u8;
                p.0 = [on_gray(p.0[0]), on_gray(p.0[1]), on_gray(p.0[2]), 255];
            }
            own
        });
        Self {
            page: item.page,
            balloon: None,
            panel,
            bare: true,
            what: "cut-out",
        }
    }
}

/// How a picture sits on the card.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    /// 1 fits it into the card with a margin around it.
    zoom: f32,
    /// Distance of its middle from the card's, as a share of the card.
    offset: [f32; 2],
}

impl Layout {
    const START: Self = Self {
        zoom: 1.0,
        offset: [0.0; 2],
    };

    /// The sides of the picture on a card of `w` by `h` pixels: left, top, right and bottom.
    fn place(&self, picture: &RgbaImage, format: Format, w: f32, h: f32) -> [f32; 4] {
        let enlarged = fitted(picture, format) * self.zoom * w / format.size()[0] as f32;
        let (dw, dh) = (
            picture.width() as f32 * enlarged,
            picture.height() as f32 * enlarged,
        );
        let left = w * (0.5 + self.offset[0]) - dw / 2.0;
        let top = h * (0.5 + self.offset[1]) - dh / 2.0;
        [left, top, left + dw, top + dh]
    }
}

/// Share of the card the picture fills at most before the reader zooms.
const FIT: [f32; 2] = [0.88, 0.80];
/// Scans get blurry beyond this, so small balloons do not fill the card by themselves.
const MOST_ENLARGED: f32 = 2.6;
const ZOOM: std::ops::RangeInclusive<f32> = 0.3..=4.0;

/// Pixels of a full-size card for each pixel of the picture at zoom 1.
fn fitted(picture: &RgbaImage, format: Format) -> f32 {
    let [w, h] = format.size().map(|v| v as f32);
    let (pw, ph) = (picture.width() as f32, picture.height() as f32);
    (w * FIT[0] / pw).min(h * FIT[1] / ph).min(MOST_ENLARGED)
}

/// The zoom at which the picture covers all of the card.
fn filling(picture: &RgbaImage, format: Format) -> f32 {
    let [w, h] = format.size().map(|v| v as f32);
    let (pw, ph) = (picture.width() as f32, picture.height() as f32);
    ((w / pw).max(h / ph) / fitted(picture, format)).clamp(*ZOOM.start(), *ZOOM.end())
}

/// Draws the card at `scale` of its full size, the last picture in front.
fn compose(
    pictures: &[(&RgbaImage, Layout)],
    surroundings: &RgbaImage,
    format: Format,
    scale: f32,
    line: Option<(&Line, Spot)>,
) -> RgbaImage {
    let [w, h] = format
        .size()
        .map(|v| ((v as f32 * scale).round() as u32).max(1));
    let mut card = backdrop(surroundings, w, h);
    let mut drawn: Option<[f32; 2]> = None;
    for (picture, layout) in pictures {
        let [left, top, right, bottom] = layout.place(picture, format, w as f32, h as f32);
        let (dw, dh) = (right - left, bottom - top);
        // Only the part that is on the card is enlarged.
        let (x0, x1) = (left.max(0.0).round(), right.min(w as f32).round());
        let (y0, y1) = (top.max(0.0).round(), bottom.min(h as f32).round());
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let [above, below] = drawn.unwrap_or([y0, y1]);
        drawn = Some([above.min(y0), below.max(y1)]);
        let part = NormRect::new(
            (x0 - left) / dw,
            (y0 - top) / dh,
            (x1 - left) / dw,
            (y1 - top) / dh,
        );
        let shown = crop(picture, &part.clamped());
        let shown = resize(shown, (x1 - x0) as u32, (y1 - y0) as u32);
        cast_shadow(&mut card, &shown, x0 as u32, y0 as u32);
        imageops::overlay(&mut card, &shown, x0 as i64, y0 as i64);
    }
    if let Some((line, spot)) = line {
        write_line(&mut card, line, format, spot, scale, drawn);
    }
    card
}

/// Resizes a picture without the colors of transparent pixels getting into its edges.
pub fn resize(mut picture: RgbaImage, w: u32, h: u32) -> RgbaImage {
    let clear = picture.pixels().any(|p| p.0[3] < 255);
    if clear {
        for p in picture.pixels_mut() {
            let alpha = u32::from(p.0[3]);
            for c in 0..3 {
                p.0[c] = ((u32::from(p.0[c]) * alpha + 127) / 255) as u8;
            }
        }
    }
    let mut resized = crate::scale::resize(&picture, w, h, FilterType::CatmullRom);
    if clear {
        for p in resized.pixels_mut() {
            let alpha = u32::from(p.0[3]).max(1);
            for c in 0..3 {
                p.0[c] = ((u32::from(p.0[c]) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    resized
}

/// A blurred, slightly darkened copy of `picture` that covers the card.
pub fn backdrop(picture: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    /// Pixels along the card's longer side that are left of the picture.
    const COARSE: f32 = 96.0;
    const BRIGHTNESS: f32 = 0.72;

    let aspect = w as f32 / h as f32;
    let (pw, ph) = (picture.width() as f32, picture.height() as f32);
    let (cw, ch) = if pw / ph > aspect {
        (ph * aspect / pw, 1.0)
    } else {
        (1.0, pw / aspect / ph)
    };
    let part = crop(
        picture,
        &NormRect::new(
            0.5 - cw / 2.0,
            0.5 - ch / 2.0,
            0.5 + cw / 2.0,
            0.5 + ch / 2.0,
        ),
    );
    let shrink = COARSE / w.max(h) as f32;
    let side = |v: u32| ((v as f32 * shrink).round() as u32).max(2);
    let small = crate::scale::resize(&part, side(w), side(h), FilterType::Triangle);
    let mut small = imageops::blur(&small, 2.2);
    for p in small.pixels_mut() {
        for c in 0..3 {
            p.0[c] = (f32::from(p.0[c]) * BRIGHTNESS) as u8;
        }
        p.0[3] = 255;
    }
    crate::scale::resize(&small, w, h, FilterType::CatmullRom)
}

/// Darkens the card softly around `picture`, which will be drawn at `left`, `top`.
fn cast_shadow(card: &mut RgbaImage, picture: &RgbaImage, left: u32, top: u32) {
    const DARKEST: f32 = 0.5;
    let (w, h) = card.dimensions();
    let shrink = 120.0 / w.max(h) as f32;
    let (sw, sh) = (
        ((w as f32 * shrink).round() as u32).max(1),
        ((h as f32 * shrink).round() as u32).max(1),
    );
    let mut cover = image::GrayImage::new(w, h);
    for (x, y, p) in picture.enumerate_pixels() {
        cover.put_pixel(left + x, top + y, image::Luma([p.0[3]]));
    }
    let small = crate::scale::resize(&cover, sw, sh, FilterType::Triangle);
    let soft = crate::scale::resize(&imageops::blur(&small, 1.6), w, h, FilterType::Triangle);
    for (p, s) in card.pixels_mut().zip(soft.pixels()) {
        let keep = 1.0 - DARKEST * f32::from(s.0[0]) / 255.0;
        for c in 0..3 {
            p.0[c] = (f32::from(p.0[c]) * keep) as u8;
        }
    }
}

/// "Series #3 · p. 12", from the comic's own title or else its file name.
pub fn citation(title: Option<&str>, path: &Path, page: usize) -> String {
    caption::cited(&comic_name(title, path), page + 1)
}

/// The title of a comic, or else what its file is called.
pub fn comic_name(title: Option<&str>, path: &Path) -> String {
    title.map(str::to_owned).unwrap_or_else(|| {
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        crate::library::shown_name(&name.replace('_', " "))
    })
}

/// The file to save to, with an ending if the reader typed none that fits. The dialog asked only
/// about the name as it was typed, so another file that is there already is left alone.
pub fn with_ending(mut path: PathBuf, endings: &[&str]) -> Result<PathBuf, String> {
    let fits = path.extension().is_some_and(|typed| {
        let fits = |ending: &&str| typed.eq_ignore_ascii_case(ending);
        endings.iter().any(fits)
    });
    if !fits && let Some(ending) = endings.first() {
        path.as_mut_os_string().push(format!(".{ending}"));
        if path.exists() {
            return Err(format!("{} is already there.", path.display()));
        }
    }
    Ok(path)
}

/// A message under the options of a window. What went wrong stands out.
pub fn message_text(ui: &egui::Ui, text: &str) -> egui::RichText {
    let failed = text.starts_with("Could not") || text.ends_with("is already there.");
    if failed {
        egui::RichText::new(tr(text)).color(ui.visuals().error_fg_color)
    } else {
        egui::RichText::new(tr(text)).small().weak()
    }
}

/// Turns a citation into something a file can be called.
pub fn plain_name(citation: &str) -> String {
    let name: String = numbered(citation)
        .chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .take(100)
        .collect();
    name.trim().to_owned()
}

/// Writes the page with three digits, so that files lie in the order of the pages.
fn numbered(citation: &str) -> String {
    let Some((comic, page)) = caption::split_citation(citation) else {
        return citation.to_owned();
    };
    let digits = page.chars().take_while(char::is_ascii_digit).count();
    let (page, rest) = page.split_at(digits);
    format!("{comic} p{page:0>3}{rest}")
}

/// What a card is called as a file, without the ending.
fn file_name(citation: &str, format: Format) -> String {
    let shape = format.label().replace(':', "x");
    format!("{} {shape}", plain_name(citation))
}

/// A card of a picture alone, in the shape and with the caption of the last card.
pub fn plain_card(picture: &RgbaImage, line: Option<&Line>, settings: &CardSettings) -> RgbaImage {
    let pictures = [(picture, Layout::START)];
    let line = line.map(|line| (line, settings.spot));
    compose(&pictures, picture, settings.format, 1.0, line)
}

impl CardSettings {
    /// A menu for the place and the size of captions, which cards, clips and reels share. Says
    /// whether something was changed.
    pub fn draw_place_menu(&mut self, ui: &mut egui::Ui) -> bool {
        let before = (self.spot, self.size);
        let menu = egui::containers::menu::MenuButton::new(crate::app::menu_name("Place and size"))
            .config(
                egui::containers::menu::MenuConfig::new()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
            );
        menu.ui(ui, |ui| self.draw_place(ui)).0.on_hover_text(tr(
            "Its place and size, the same for cards, clips and reels",
        ));
        before != (self.spot, self.size)
    }

    fn draw_place(&mut self, ui: &mut egui::Ui) {
        ui.label(tr("Place"));
        for (spot, label) in Spot::ALL {
            crate::theme::outlined(ui, |ui| {
                ui.radio_value(&mut self.spot, spot, tr(label));
            });
        }
        ui.add(
            egui::Slider::new(&mut self.size, 0.6..=2.5)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                .text(tr("Size")),
        );
    }

    /// The caption of a full-size card, drawn with the fonts of the window.
    pub fn draw_caption(&self, ctx: &egui::Context, origin: &Origin) -> Option<Line> {
        let text = wording(origin, self.wording.as_deref());
        let text = Some(text).filter(|text| self.citation && !text.trim().is_empty())?;
        let widest = self.format.size()[0] as f32 * 0.8;
        draw_line(ctx, text.trim(), LINE_SIZE * self.size, widest)
    }
}

#[cfg(test)]
mod tests {
    use super::cut::pixels;
    use super::*;
    use crate::cutouts::Board;
    use image::Rgba;

    const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
    const BLACK: Rgba<u8> = Rgba([0, 0, 0, 255]);
    const RED: Rgba<u8> = Rgba([200, 30, 30, 255]);

    #[test]
    fn a_name_without_an_ending_gets_one_and_replaces_nothing() {
        let folder = std::env::temp_dir().join(format!("paneltrail_ending_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let endings = ["png", "jpg"];
        let named = |name: &str| with_ending(folder.join(name), &endings);
        assert_eq!(named("a.JPG"), Ok(folder.join("a.JPG")));
        assert_eq!(named("Vol. 2"), Ok(folder.join("Vol. 2.png")));
        std::fs::write(folder.join("b.png"), "kept").unwrap();
        assert!(named("b").is_err());
        assert!(named("b.png").is_ok(), "the dialog asked about this one");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn fill(page: &mut RgbaImage, [x0, y0, x1, y1]: [u32; 4], color: Rgba<u8>) {
        for y in y0..y1 {
            for x in x0..x1 {
                page.put_pixel(x, y, color);
            }
        }
    }

    /// Two framed panels side by side, with a gutter of 12 pixels.
    fn page() -> RgbaImage {
        let mut page = RgbaImage::from_pixel(600, 600, WHITE);
        for x in [40, 306] {
            fill(&mut page, [x, 40, x + 254, 300], BLACK);
            fill(&mut page, [x + 3, 43, x + 251, 297], RED);
        }
        page
    }

    #[test]
    fn panels_are_cropped_at_their_frame() {
        let page = page();
        let exact = [40, 40, 254, 260];
        for (dx0, dy0, dx1, dy1) in [(0, 0, 0, 0), (-6, -5, 6, 5), (5, 4, -5, -4)] {
            let rect = NormRect::new(
                (40 + dx0) as f32 / 600.0,
                (40 + dy0) as f32 / 600.0,
                (294 + dx1) as f32 / 600.0,
                (300 + dy1) as f32 / 600.0,
            );
            assert_eq!(pixels(&page, &tidy(&page, &rect)), exact);
        }
    }

    #[test]
    fn balloons_lose_what_is_around_them() {
        let mut page = RgbaImage::from_pixel(600, 600, RED);
        for (x, y, p) in page.enumerate_pixels_mut() {
            let away = (x as f32 - 300.0).hypot(y as f32 - 300.0);
            if away < 80.0 {
                *p = if away > 76.0 { BLACK } else { WHITE };
            }
        }
        // Lettering.
        fill(&mut page, [260, 290, 270, 310], BLACK);
        let rect = NormRect::new(0.37, 0.37, 0.63, 0.63);
        let cut = cut_balloon(&page, &rect).expect("a closed balloon");
        let (_, area) = cut_balloons(&page, &[rect])
            .remove(0)
            .expect("a whole balloon");
        assert_eq!(pixels(&page, &area)[2..], [cut.width(), cut.height()]);
        assert!((area.center().0 - 0.5).abs() < 0.005 && (area.center().1 - 0.5).abs() < 0.005);
        let (w, h) = cut.dimensions();
        assert!(w.abs_diff(159) <= 3 && h.abs_diff(159) <= 3, "{w} x {h}");
        assert_eq!(cut.get_pixel(2, 2).0[3], 0);
        assert_eq!(cut.get_pixel(w / 2, h / 2).0, WHITE.0);
        assert!(cut.pixels().any(|p| *p == BLACK));
        let red = cut.pixels().filter(|p| p.0[3] > 0 && p.0[0] == RED.0[0]);
        assert!(red.count() * 50 < (w * h) as usize);
    }

    #[test]
    fn letters_that_touch_the_outline_stay_whole() {
        let mut page = RgbaImage::from_pixel(600, 600, RED);
        fill(&mut page, [200, 240, 400, 360], BLACK);
        fill(&mut page, [204, 244, 396, 356], WHITE);
        // An open letter from the outline to the middle, with paper inside it.
        fill(&mut page, [200, 270, 260, 276], BLACK);
        fill(&mut page, [200, 320, 260, 326], BLACK);
        fill(&mut page, [254, 270, 260, 326], BLACK);
        let rect = NormRect::new(200.0 / 600.0, 240.0 / 600.0, 400.0 / 600.0, 360.0 / 600.0);
        let cut = cut_balloon(&page, &rect).expect("a closed balloon");
        let (w, h) = cut.dimensions();
        assert!(w.abs_diff(200) <= 3 && h.abs_diff(120) <= 3, "{w} x {h}");
        for (x, y) in [(20, 58), (56, 58), (40, 33), (40, 83)] {
            assert_eq!(cut.get_pixel(x, y).0[3], 255, "at {x}, {y}");
        }
        assert!(
            cut.pixels()
                .all(|p| p.0[3] == 0 || p.0[0] != RED.0[0] || p.0[1] != RED.0[1])
        );
    }

    #[test]
    fn narration_without_a_frame_does_not_take_its_neighbour_along() {
        // Two boxes of the same paper that touch; only the upper one was detected.
        let mut page = RgbaImage::from_pixel(600, 600, RED);
        fill(&mut page, [200, 200, 400, 260], WHITE);
        fill(&mut page, [200, 260, 280, 330], WHITE);
        fill(&mut page, [220, 220, 380, 226], BLACK);
        let rect = |y1: f32| NormRect::new(200.0 / 600.0, 200.0 / 600.0, 400.0 / 600.0, y1 / 600.0);
        assert!(cut_balloon(&page, &rect(260.0)).is_none());
        // A box on its own is still cut out.
        fill(&mut page, [200, 260, 280, 330], RED);
        assert!(cut_balloon(&page, &rect(260.0)).is_some());
    }

    #[test]
    fn joined_balloons_stay_together() {
        // Three in a chain, longer than the room that is searched around one of them.
        let mut page = RgbaImage::from_pixel(600, 1000, RED);
        for radius in [(104.0, BLACK), (100.0, WHITE)] {
            for (x, y, p) in page.enumerate_pixels_mut() {
                let inside = |cy: f32| (x as f32 - 300.0).hypot(y as f32 - cy) < radius.0;
                if [250.0, 430.0, 610.0].into_iter().any(inside) {
                    *p = radius.1;
                }
            }
        }
        let rects = [250.0, 430.0, 610.0]
            .map(|y: f32| NormRect::new(0.34, (y - 90.0) / 1000.0, 0.66, (y + 90.0) / 1000.0));
        for cut in cut_balloons(&page, &rects) {
            let (_, area) = cut.expect("a whole chain");
            assert!((area.y0 - 0.147).abs() < 0.005, "{area:?}");
            assert!((area.y1 - 0.713).abs() < 0.005, "{area:?}");
        }
    }

    #[test]
    fn the_pointer_takes_balloons_before_panels() {
        let panels = [NormRect::new(0.0, 0.0, 0.5, 0.5)];
        let balloons = [NormRect::new(0.1, 0.1, 0.2, 0.2)];
        let at = |x, y| Pick::at(&balloons, &panels, x, y);
        let (balloon, panel) = (balloons[0], panels[0]);
        assert_eq!(at(0.15, 0.15), Pick::Balloon { balloon, panel });
        assert_eq!(at(0.3, 0.3), Pick::Panel(panel));
        assert_eq!(at(0.8, 0.8), Pick::Panel(NormRect::FULL));
    }

    #[test]
    fn cards_have_the_right_size_and_show_all_of_the_picture() {
        let picture = RgbaImage::from_pixel(300, 200, RED);
        for format in Format::ALL {
            let mut layout = Layout::START;
            let card = compose(&[(&picture, layout)], &picture, format, 1.0, None);
            let [w, h] = format.size();
            assert_eq!(card.dimensions(), (w, h));
            assert_eq!(*card.get_pixel(w / 2, h / 2), RED);
            // The blurred copy around it is darker.
            assert!(card.get_pixel(3, 3).0[0] < 180);
            assert!(card.pixels().all(|p| p.0[3] == 255));

            layout.zoom = filling(&picture, format);
            let card = compose(&[(&picture, layout)], &picture, format, 0.25, None);
            assert_eq!(*card.get_pixel(0, 0), RED);
        }
    }

    #[test]
    fn a_picture_can_hang_over_the_edge() {
        let picture = RgbaImage::from_pixel(300, 200, RED);
        for offset in [[0.5, 0.5], [-0.5, -0.5]] {
            let layout = Layout { zoom: 4.0, offset };
            compose(&[(&picture, layout)], &picture, Format::Wide, 0.3, None);
        }
    }

    #[test]
    fn cut_outs_stand_in_front_of_the_panel() {
        let mut board = Board::default();
        // A white bar on a transparent background whose hidden color is black.
        let mut image = RgbaImage::new(90, 90);
        fill(&mut image, [30, 0, 60, 90], WHITE);
        let cutout = crate::extract::Cutout {
            image,
            rect: NormRect::FULL,
            around: None,
        };
        let source = crate::pins::Spot::shown(Path::new("a.cbz"), "a", 4, cutout.rect);
        board.put(source, Vec::new(), cutout, None, "Comic · p. 5".into());
        let ctx = egui::Context::default();
        let format = Format::Wide;
        let render = |studio: &Studio| {
            let source = studio.source.as_ref().unwrap();
            compose(&studio.pictures(), &source.panel, format, 0.5, None)
        };

        // In front of a panel.
        let mut studio = Studio::default();
        let area = Pick::Area(NormRect::new(0.1, 0.1, 0.4, 0.4));
        let source = Source::cut(&page(), 0, &area);
        let origin = Origin::new("Other".into(), 0, String::new());
        let settings = CardSettings::default();
        studio.start(&ctx, source, origin, &settings);
        studio.add_cutout(&ctx, &board.items[0], &settings);
        assert_eq!((studio.pictures().len(), studio.active), (2, Some(1)));
        assert_eq!(studio.citation, "Other · p. 1");
        let card = render(&studio);
        assert_eq!(*card.get_pixel(480, 270), WHITE);
        // Beside the bar the panel shows through.
        let figure = &studio.figures[0];
        let [x0, _, x1, _] = figure.layout.place(&figure.image, format, 960.0, 540.0);
        let beside = (x0 + (x1 - x0) * 0.2) as u32;
        let through = card.get_pixel(beside, 270).0;
        assert!(through[0] > through[1], "{through:?}");
        assert_eq!(studio.figure_at(format, 0.5, 0.5), Some(1));
        assert_eq!(studio.figure_at(format, beside as f32 / 960.0, 0.5), None);

        // On a card of its own.
        let mut studio = Studio::default();
        studio.add_cutout(&ctx, &board.items[0], &settings);
        assert_eq!(studio.pictures().len(), 1);
        assert_eq!(studio.citation, "Comic · p. 5");
        assert_eq!(*render(&studio).get_pixel(480, 270), WHITE);
        studio.remove_figure(1);
        assert!(studio.pictures().is_empty() && studio.open);
    }

    #[test]
    fn edges_keep_their_color_when_resized() {
        let mut picture = RgbaImage::new(40, 40);
        fill(&mut picture, [10, 10, 30, 30], WHITE);
        let resized = resize(picture, 133, 133);
        let edge: Vec<_> = resized.pixels().filter(|p| p.0[3] > 8).collect();
        assert!(edge.len() > 60 * 60);
        assert!(edge.iter().all(|p| p.0[0] >= 235), "a dark rim");
    }

    #[test]
    fn citations_make_good_file_names() {
        let path = Path::new("x/Some_Comic__03.cbz");
        let plain = citation(None, path, 11);
        assert_eq!(plain, "Some Comic 03 · p. 12");
        assert_eq!(file_name(&plain, Format::Tall), "Some Comic 03 p012 9x16");
        let titled = citation(Some("Who? #3"), path, 0);
        assert_eq!(titled, "Who? #3 · p. 1");
        assert_eq!(file_name(&titled, Format::Wide), "Who  #3 p001 16x9");
    }

    #[test]
    fn the_citation_is_drawn_with_the_fonts_of_the_app() {
        let ctx = egui::Context::default();
        let mut drawn = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            drawn = draw_line(ui.ctx(), "Zażółć #3 · p. 12", 30.0, 1000.0);
        });
        // Nothing paints here, which egui checks in debug builds.
        output.textures_delta.clear();
        let line = drawn.expect("text");
        assert!(line.width > 150 && line.height >= 30);
        assert!(line.cover.iter().filter(|c| **c > 200).count() > 300);
    }
}
