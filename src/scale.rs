//! Brings pages to the size they are drawn at. A page drawn pixel by pixel has cleaner lines than
//! one the graphics card makes smaller, and takes far less graphics memory. The idea is from Komaz 0.2.1
//! (https://github.com/foxdie987/komaz).

use fast_image_resize::images::ImageRef;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, ImageBuffer, Pixel, imageops};
use std::cell::RefCell;

/// The size a page is wanted in. Rooms are in pixels of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    /// Just as large as fits the room.
    Room([u32; 2]),
    /// In full size, for places that show it at several sizes. A page that can be drawn at any
    /// size, as those of a PDF, is to be sharp in this room too.
    Full(Option<[u32; 2]>),
}

impl Fit {
    pub const FULL: Self = Self::Full(None);

    /// The same room, but nothing of the page is given up for it.
    pub fn in_full(self) -> Self {
        match self {
            Self::Room(room) => Self::Full(Some(room)),
            full => full,
        }
    }

    /// How many times larger a picture of this size would have to be.
    pub fn enlargement(self, size: [usize; 2]) -> f32 {
        match self {
            Self::Room(room) => scale(size, room),
            Self::Full(Some(room)) => scale(size, room).max(1.0),
            Self::Full(None) => 1.0,
        }
    }
}

/// How many times larger the page could be than the picture made of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reserve {
    /// Up to its full size: 1 if the picture has it, less if it was drawn even larger.
    pub full: f32,
    /// Up to the largest size that shows more of it. More than `full` for a page of a PDF only.
    pub most: f32,
}

impl Reserve {
    /// All the detail there is.
    pub const NONE: Self = Self {
        full: 1.0,
        most: 1.0,
    };
}

/// Smaller pictures are not worth making again for every change of the window.
const LEAST: f32 = 256.0;
/// So far from the wanted size a picture still looks right.
const TOLERANCE: f32 = 0.02;

pub struct Picture {
    pub image: egui::ColorImage,
    pub reserve: Reserve,
}

/// Room for a page of any shape in an area of the window, `zoom` times enlarged.
pub fn room(area: egui::Vec2, zoom: f32, pixels_per_point: f32) -> Fit {
    let size = area * zoom * pixels_per_point;
    let side = |length: f32| length.round().max(LEAST) as u32;
    Fit::Room([side(size.x), side(size.y)])
}

/// How much smaller a picture has to become.
fn scale(size: [usize; 2], room: [u32; 2]) -> f32 {
    let by = |side: usize, room: u32| room as f32 / side.max(1) as f32;
    by(size[0], room[0]).min(by(size[1], room[1]))
}

/// Whether a picture this many times larger would look any better.
pub fn is_larger(scale: f32) -> bool {
    scale > 1.0 + TOLERANCE
}

/// Whether a picture of this size is the one to draw.
pub fn fits(size: [usize; 2], reserve: Reserve, fit: Fit) -> bool {
    let wanted = fit.enlargement(size).min(reserve.most);
    match fit {
        Fit::Room(_) => !is_larger(wanted) && wanted >= 1.0 - TOLERANCE,
        Fit::Full(_) => !is_larger(reserve.full) && !is_larger(wanted),
    }
}

/// `most` is the longest side the graphics card takes.
pub fn picture(image: DynamicImage, fit: Fit, most: usize) -> Picture {
    let size = [image.width() as usize, image.height() as usize];
    let limit = most.max(1) as u32;
    let limited = scale(size, [limit; 2]).min(1.0);
    let wanted = match fit {
        Fit::Room(room) => scale(size, room),
        Fit::Full(_) => 1.0,
    };
    let whole = wanted >= limited * (1.0 - TOLERANCE);
    let scale = if whole { limited } else { wanted };
    let image = if scale < 1.0 {
        smaller(image, scale, limit)
    } else {
        image
    };
    let left = limited / scale;
    Picture {
        image: to_color_image(image),
        reserve: Reserve {
            full: left,
            most: left,
        },
    }
}

thread_local! {
    // Keeps its working memory from page to page.
    static RESIZER: RefCell<Resizer> = RefCell::new(Resizer::new());
}

/// Does what `imageops::resize` does, several times faster.
pub fn resize<P: Pixel<Subpixel = u8> + 'static>(
    picture: &ImageBuffer<P, Vec<u8>>,
    width: u32,
    height: u32,
    filter: imageops::FilterType,
) -> ImageBuffer<P, Vec<u8>> {
    fast_resize(picture, width, height, filter)
        .unwrap_or_else(|| imageops::resize(picture, width, height, filter))
}

/// Gives the very pixels `imageops::thumbnail` gives, several times faster: each is the mean of
/// those it stands for. Panels are looked for on such pictures, and would move with other ones.
pub fn shrink<P: Pixel<Subpixel = u8> + 'static>(
    picture: &ImageBuffer<P, Vec<u8>>,
    width: u32,
    height: u32,
) -> ImageBuffer<P, Vec<u8>> {
    let (w, h) = picture.dimensions();
    if width == 0 || height == 0 || width > w || height > h {
        return imageops::thumbnail(picture, width, height);
    }
    let (Some(columns), Some(rows)) = (shares(w, width), shares(h, height)) else {
        return imageops::thumbnail(picture, width, height);
    };
    let small = match P::CHANNEL_COUNT {
        1 => means::<1>(picture.as_raw(), w as usize, &columns, &rows),
        3 => means::<3>(picture.as_raw(), w as usize, &columns, &rows),
        4 => means::<4>(picture.as_raw(), w as usize, &columns, &rows),
        _ => None,
    };
    small
        .and_then(|small| ImageBuffer::from_raw(width, height, small))
        .unwrap_or_else(|| imageops::thumbnail(picture, width, height))
}

/// The mean of each part of a picture with `C` channels. Nothing if too many lines become one.
fn means<const C: usize>(
    picture: &[u8],
    width: usize,
    columns: &[(usize, usize)],
    rows: &[(usize, usize)],
) -> Option<Vec<u8>> {
    /// So many full bytes fit into the sums of a column.
    const MOST_LINES: usize = 257;
    let mut small = Vec::with_capacity(columns.len() * rows.len() * C);
    // The lines that become one, added up first: that goes many bytes at a time.
    let mut sums = vec![0u16; width * C];
    for &(top, bottom) in rows {
        if bottom - top > MOST_LINES {
            return None;
        }
        sums.fill(0);
        for line in picture[top * width * C..bottom * width * C].chunks_exact(width * C) {
            for (sum, &value) in sums.iter_mut().zip(line) {
                *sum += u16::from(value);
            }
        }
        let (pixels, _) = sums.as_chunks::<C>();
        for &(left, right) in columns {
            let count = ((right - left) * (bottom - top)) as u32;
            let mut whole = [count / 2; C];
            for pixel in &pixels[left..right] {
                for (whole, &part) in whole.iter_mut().zip(pixel) {
                    *whole += u32::from(part);
                }
            }
            small.extend(whole.map(|whole| (whole / count) as u8));
        }
    }
    Some(small)
}

/// Which pixels, of `from` in a line, each of `to` stands for, as `imageops::thumbnail` has it.
/// Nothing if there is not at least one for each.
fn shares(from: u32, to: u32) -> Option<Vec<(usize, usize)>> {
    let ratio = from as f32 / to as f32;
    let share = |at: u32| {
        let start = at as f32 * ratio;
        let first = (start.ceil() as u32).min(from - 1);
        let end = ((start + ratio).ceil() as u32).clamp(first, from);
        (first < end).then_some((first as usize, end as usize))
    };
    (0..to).map(share).collect()
}

/// Nothing when the fast way does not know the filter or the kind of picture.
fn fast_resize<P: Pixel<Subpixel = u8> + 'static>(
    picture: &ImageBuffer<P, Vec<u8>>,
    width: u32,
    height: u32,
    filter: imageops::FilterType,
) -> Option<ImageBuffer<P, Vec<u8>>> {
    let filter = match filter {
        imageops::FilterType::Triangle => FilterType::Bilinear,
        imageops::FilterType::CatmullRom => FilterType::CatmullRom,
        imageops::FilterType::Lanczos3 => FilterType::Lanczos3,
        _ => return None,
    };
    let pixels = match P::CHANNEL_COUNT {
        1 => PixelType::U8,
        3 => PixelType::U8x3,
        4 => PixelType::U8x4,
        _ => return None,
    };
    let (w, h) = picture.dimensions();
    let from = ImageRef::new(w, h, picture.as_raw(), pixels).ok()?;
    let mut to = fast_image_resize::images::Image::new(width, height, pixels);
    // Transparency is a channel like the others, as in `imageops`.
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(filter))
        .use_alpha(false);
    RESIZER
        .with_borrow_mut(|resizer| resizer.resize(&from, &mut to, &options))
        .ok()?;
    ImageBuffer::from_raw(width, height, to.into_vec())
}

/// Makes a picture small enough for the room, and leaves smaller ones alone.
pub fn smaller_than(image: DynamicImage, room: [u32; 2]) -> DynamicImage {
    let scale = scale([image.width() as usize, image.height() as usize], room);
    if scale < 1.0 {
        smaller(image, scale, u32::MAX)
    } else {
        image
    }
}

fn smaller(image: DynamicImage, scale: f32, limit: u32) -> DynamicImage {
    let image = match image {
        DynamicImage::ImageRgb8(_) | DynamicImage::ImageLuma8(_) => image,
        other => DynamicImage::ImageRgba8(other.into_rgba8()),
    };
    let side = |length: u32| ((length as f32 * scale).round() as u32).clamp(1, limit);
    let (width, height) = (side(image.width()), side(image.height()));
    let mut small = DynamicImage::new(width, height, image.color());
    let options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Lanczos3));
    let done = RESIZER.with_borrow_mut(|resizer| resizer.resize(&image, &mut small, &options));
    match done {
        Ok(()) => small,
        Err(_) => image.resize_exact(width, height, imageops::FilterType::Triangle),
    }
}

/// Pages without transparency, nearly all of them, go straight into egui's format.
fn to_color_image(image: DynamicImage) -> egui::ColorImage {
    let size = [image.width() as usize, image.height() as usize];
    match image {
        DynamicImage::ImageRgb8(rgb) => {
            let pixels = rgb.as_raw().chunks_exact(3);
            let pixels = pixels.map(|p| egui::Color32::from_rgb(p[0], p[1], p[2]));
            egui::ColorImage::new(size, pixels.collect())
        }
        DynamicImage::ImageLuma8(gray) => {
            let pixels = gray.as_raw().iter().map(|&v| egui::Color32::from_gray(v));
            egui::ColorImage::new(size, pixels.collect())
        }
        other => egui::ColorImage::from_rgba_unmultiplied(size, other.into_rgba8().as_raw()),
    }
}

/// Moves a picture that is drawn in its own size onto the pixels of the screen: half a pixel
/// beside them it would be blurred.
pub fn on_pixels(rect: egui::Rect, size: [usize; 2], pixels_per_point: f32) -> egui::Rect {
    let size = egui::vec2(size[0] as f32, size[1] as f32);
    let off = rect.size() * pixels_per_point - size;
    if off.x.abs() > 1.5 || off.y.abs() > 1.5 {
        return rect;
    }
    let corner = (rect.min.to_vec2() * pixels_per_point).round() / pixels_per_point;
    egui::Rect::from_min_size(corner.to_pos2(), size / pixels_per_point)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(width: u32, height: u32) -> DynamicImage {
        DynamicImage::ImageLuma8(image::GrayImage::from_pixel(
            width,
            height,
            image::Luma([90]),
        ))
    }

    #[test]
    fn pages_come_in_the_size_they_are_drawn_at() {
        let room = room(egui::vec2(800.0, 600.0), 1.0, 1.5);
        assert_eq!(room, Fit::Room([1200, 900]));
        let page = picture(gray(2000, 3000), room, 8192);
        assert_eq!(page.image.size, [600, 900]);
        assert!((page.reserve.full - 10.0 / 3.0).abs() < 0.01);
        assert_eq!(page.image.pixels[777], egui::Color32::from_gray(90));
        assert!(fits(page.image.size, page.reserve, room));
        assert!(!fits(page.image.size, page.reserve, Fit::FULL));
        assert!(!fits(page.image.size, page.reserve, room.in_full()));
        let larger = Fit::Room([1200, 1800]);
        assert!(!fits(page.image.size, page.reserve, larger));
        assert!(!fits([2000, 3000], Reserve::NONE, room));
        assert!(fits([2000, 3000], Reserve::NONE, room.in_full()));
        // Nothing is made larger.
        let page = picture(gray(400, 500), room, 8192);
        assert_eq!(page.image.size, [400, 500]);
        assert_eq!(page.reserve, Reserve::NONE);
        for fit in [room, room.in_full(), Fit::FULL] {
            assert!(fits([400, 500], Reserve::NONE, fit));
        }
    }

    #[test]
    fn a_page_that_can_be_drawn_larger_is_wanted_larger() {
        let reserve = Reserve {
            full: 1.0,
            most: 3.0,
        };
        let size = [1600, 2400];
        let (small, large) = ([1000, 1500], [3200, 4800]);
        assert!(fits(size, reserve, Fit::FULL));
        assert!(fits(size, reserve, Fit::Full(Some(small))));
        assert!(!fits(size, reserve, Fit::Room(small)));
        assert!(!fits(size, reserve, Fit::Room(large)));
        assert!(!fits(size, reserve, Fit::Full(Some(large))));
        // Drawn twice as large it stays where it is shown at several sizes, and only there.
        let reserve = Reserve {
            full: 0.5,
            most: 1.5,
        };
        for fit in [Fit::FULL, Fit::Full(Some(small)), Fit::Full(Some(large))] {
            assert!(fits(large.map(|side| side as usize), reserve, fit));
        }
        assert!(!fits([3200, 4800], reserve, Fit::Room(small)));
        // It cannot get any larger.
        assert!(fits([3200, 4800], Reserve::NONE, Fit::Room([9000, 9000])));
    }

    #[test]
    fn no_page_is_too_large_for_the_graphics_card() {
        for fit in [Fit::FULL, Fit::Room([4000, 90_000])] {
            let strip = picture(gray(80, 20_000), fit, 8192);
            assert_eq!(strip.image.size, [33, 8192]);
            assert_eq!(strip.reserve, Reserve::NONE);
            assert!(fits(strip.image.size, strip.reserve, fit));
        }
    }

    #[test]
    fn the_fast_way_gives_the_same_pictures() {
        use imageops::FilterType::{CatmullRom, Lanczos3, Triangle};
        let page = image::RgbaImage::from_fn(211, 307, |x, y| {
            let ink = if (x / 9 + y / 14) % 3 == 0 { 30 } else { 235 };
            image::Rgba([ink, (x + 20) as u8, (y / 2) as u8, 255 - (x / 2) as u8])
        });
        let gray = imageops::grayscale(&page);
        let alike = |a: &[u8], b: &[u8]| {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 4)
        };
        for filter in [Triangle, CatmullRom, Lanczos3] {
            for (w, h) in [(64, 64), (100, 146), (211, 307), (500, 731), (1, 1)] {
                let fast = fast_resize(&page, w, h, filter).unwrap();
                assert!(alike(&fast, &imageops::resize(&page, w, h, filter)));
                let fast = fast_resize(&gray, w, h, filter).unwrap();
                assert!(alike(&fast, &imageops::resize(&gray, w, h, filter)));
            }
        }
    }

    #[test]
    fn shrinking_fast_gives_the_very_same_pixels() {
        let mut seed = 7u32;
        let page = image::RgbaImage::from_fn(613, 907, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgba(seed.to_be_bytes())
        });
        let gray = imageops::grayscale(&page);
        let rgb = DynamicImage::from(page.clone()).into_rgb8();
        let sides = |full: u32| [1, 2, 7, full / 3, full / 2, full / 2 + 1, full - 1, full];
        for w in sides(613) {
            for h in sides(907) {
                assert_eq!(shrink(&page, w, h), imageops::thumbnail(&page, w, h));
                assert_eq!(shrink(&rgb, w, h), imageops::thumbnail(&rgb, w, h));
                assert_eq!(shrink(&gray, w, h), imageops::thumbnail(&gray, w, h));
            }
        }
    }

    /// Whatever the shape and the window, a picture made for a room has to count as right
    /// for it, or it would be made again and again.
    #[test]
    fn a_picture_made_is_the_right_one() {
        for (width, height) in [
            (2000, 3000),
            (1988, 3057),
            (3000, 900),
            (700, 9000),
            (300, 400),
        ] {
            for area in [
                [900.0, 1300.0],
                [2560.0, 1440.0],
                [20.0, 2000.0],
                [377.0, 401.0],
            ] {
                for zoom in [0.5, 1.0, 1.7, 5.0] {
                    let fit = room(area.into(), zoom, 1.25);
                    let made = picture(gray(width, height), fit, 4096);
                    let size = made.image.size;
                    assert!(
                        fits(size, made.reserve, fit),
                        "{width}x{height} {fit:?} {size:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn drawn_pixel_by_pixel() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.3, 0.2), egui::vec2(400.2, 600.1));
        let snapped = on_pixels(rect, [600, 900], 1.5);
        assert_eq!(snapped.size(), egui::vec2(400.0, 600.0));
        assert!((snapped.min.x * 1.5 - 15.0).abs() < 1e-3);
        assert_eq!(on_pixels(rect, [1200, 1800], 1.5), rect);
    }
}
