//! Pages as small pictures for other devices, in the size of their screens.

use super::panels::{Finder, Guiding};
use crate::archive::ComicArchive;
use crate::geometry::NormRect;
use crate::loader::guarded;
use crate::scale;
use image::DynamicImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Pictures kept, in bytes.
const MOST_KEPT: usize = 160 << 20;
/// Comics kept open.
const MOST_OPEN: usize = 3;
/// Unpacked pages kept: the panels of one are cut out of it one after another.
const MOST_DECODED: usize = 3;
/// Pages made at a time: the window on this computer needs the rest of it.
const AT_ONCE: usize = 2;
/// WebP has no larger pictures.
const LONGEST: u32 = 16_000;
const QUALITY: f32 = 82.0;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the screen is like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Look {
    Color,
    /// Gray with more contrast, for electronic paper.
    Paper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Format {
    WebP,
    /// For browsers that do not know WebP.
    Jpeg,
}

impl Format {
    pub(super) fn mime(self) -> &'static str {
        match self {
            Self::WebP => "image/webp",
            Self::Jpeg => "image/jpeg",
        }
    }
}

/// How a device wants its pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Wish {
    /// The room for the page in pixels.
    room: [u32; 2],
    pub(super) look: Look,
    pub(super) format: Format,
    /// The part of the page to cut out, in steps of a ten-thousandth of its sides.
    part: Option<[u16; 4]>,
}

impl Wish {
    /// `height` is 0 for a page that is as wide as the room and scrolls.
    pub(super) fn new(width: usize, height: usize, look: Look, format: Format) -> Self {
        /// Windows of nearly the same size share their pictures.
        const STEP: usize = 40;
        let side = |length: usize| length.clamp(200, 3840).next_multiple_of(STEP) as u32;
        let height = if height == 0 { LONGEST } else { side(height) };
        Self {
            room: [side(width), height],
            look,
            format,
            part: None,
        }
    }

    /// Only this part of the page, such as a panel.
    pub(super) fn cut_to(self, part: NormRect) -> Self {
        let part = part.clamped();
        let step = |v: f32| (v * STEPS).round() as u16;
        Self {
            part: Some([part.x0, part.y0, part.x1, part.y1].map(step)),
            ..self
        }
    }
}

const STEPS: f32 = 10_000.0;

/// A page as it is in the archive, after its borders were cut off.
type Decoded = (PathBuf, usize, u8, Arc<DynamicImage>);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    comic: PathBuf,
    page: usize,
    wish: Wish,
    /// How borders are cut off, which can change meanwhile.
    trim: u8,
}

#[derive(Default)]
struct Kept {
    /// With when each was last asked for.
    pictures: HashMap<Key, (Arc<Vec<u8>>, u64)>,
    bytes: usize,
    clock: u64,
    /// Being made right now.
    busy: Vec<Key>,
}

impl Kept {
    fn get(&mut self, key: &Key) -> Option<Arc<Vec<u8>>> {
        self.clock += 1;
        let (picture, used) = self.pictures.get_mut(key)?;
        *used = self.clock;
        Some(picture.clone())
    }

    fn add(&mut self, key: Key, picture: Arc<Vec<u8>>, most: usize) {
        self.clock += 1;
        self.bytes += picture.len();
        if let Some((old, _)) = self.pictures.insert(key, (picture, self.clock)) {
            self.bytes -= old.len();
        }
        while self.bytes > most && self.pictures.len() > 1 {
            let oldest = self.pictures.iter().min_by_key(|(_, (_, used))| *used);
            let Some(oldest) = oldest.map(|(key, _)| key.clone()) else {
                break;
            };
            if let Some((old, _)) = self.pictures.remove(&oldest) {
                self.bytes -= old.len();
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Pages {
    /// The last used one at the end.
    open: Mutex<Vec<(PathBuf, Arc<ComicArchive>)>>,
    kept: Mutex<Kept>,
    /// The last used one at the end.
    decoded: Mutex<Vec<Decoded>>,
    finder: Finder,
    /// A page was finished.
    done: Condvar,
}

impl Pages {
    pub(super) fn open(&self, path: &Path) -> Result<Arc<ComicArchive>, String> {
        let mut open = lock(&self.open);
        if let Some(at) = open.iter().position(|(p, _)| p == path) {
            let comic = open.remove(at);
            let archive = comic.1.clone();
            open.push(comic);
            return Ok(archive);
        }
        // Held while it opens, so that no comic is opened twice at once.
        let archive = Arc::new(guarded(|| ComicArchive::open(path))?);
        open.push((path.to_owned(), archive.clone()));
        if open.len() > MOST_OPEN {
            open.remove(0);
        }
        Ok(archive)
    }

    fn decoded(&self, path: &Path, page: usize) -> Result<Arc<DynamicImage>, String> {
        let trim = crate::trim::code();
        let mut decoded = lock(&self.decoded);
        let same = |(p, n, t, _): &Decoded| p == path && *n == page && *t == trim;
        if let Some(at) = decoded.iter().position(same) {
            let known = decoded.remove(at);
            let image = known.3.clone();
            decoded.push(known);
            return Ok(image);
        }
        drop(decoded);
        let image = Arc::new(self.open(path)?.decode_page(page)?);
        let mut decoded = lock(&self.decoded);
        decoded.push((path.to_owned(), page, trim, image.clone()));
        if decoded.len() > MOST_DECODED {
            decoded.remove(0);
        }
        Ok(image)
    }

    /// Where the guided view stops on a page, in reading order, and what went wrong with the
    /// chosen way to find panels.
    pub(super) fn stops(
        &self,
        path: &Path,
        page: usize,
        guiding: &Guiding,
        rtl: bool,
    ) -> Result<(Vec<NormRect>, Option<String>), String> {
        guarded(|| {
            let read = || self.decoded(path, page);
            self.finder.stops(path, page, guiding, rtl, read)
        })
    }

    /// The picture of a page, made now if it is not kept.
    pub(super) fn picture(
        &self,
        path: &Path,
        page: usize,
        wish: Wish,
    ) -> Result<Arc<Vec<u8>>, String> {
        let key = Key {
            comic: path.to_owned(),
            page,
            wish,
            trim: crate::trim::code(),
        };
        let mut kept = lock(&self.kept);
        loop {
            if let Some(picture) = kept.get(&key) {
                return Ok(picture);
            }
            if kept.busy.len() < AT_ONCE && !kept.busy.contains(&key) {
                break;
            }
            let waiting = self.done.wait(kept);
            kept = waiting.unwrap_or_else(PoisonError::into_inner);
        }
        kept.busy.push(key.clone());
        drop(kept);
        let made = guarded(|| {
            let image = self.decoded(path, page)?;
            encoded(&fitted(&image, wish), wish.format)
        });
        let made = made.map(Arc::new);
        let mut kept = lock(&self.kept);
        kept.busy.retain(|busy| *busy != key);
        if let Ok(picture) = &made {
            kept.add(key, picture.clone(), MOST_KEPT);
        }
        drop(kept);
        self.done.notify_all();
        made
    }
}

/// The page in the size and look that a device wants. It is never enlarged: the device can do
/// that itself.
fn fitted(page: &DynamicImage, wish: Wish) -> DynamicImage {
    let page = match wish.part {
        Some(part) => cut(page, part.map(|v| f32::from(v) / STEPS)),
        None => page.clone(),
    };
    let page = scale::smaller_than(page, wish.room);
    match wish.look {
        Look::Color => page,
        Look::Paper => DynamicImage::ImageLuma8(for_paper(page.into_luma8())),
    }
}

fn cut(page: &DynamicImage, [x0, y0, x1, y1]: [f32; 4]) -> DynamicImage {
    let (w, h) = (page.width() as f32, page.height() as f32);
    // At least a pixel, also when the part is at the very edge.
    let (x, y) = ((x0 * w).floor().min(w - 1.0), (y0 * h).floor().min(h - 1.0));
    let (right, bottom) = ((x1 * w).ceil().min(w), (y1 * h).ceil().min(h));
    let side = |from: f32, to: f32| (to - from).max(1.0) as u32;
    page.crop_imm(x as u32, y as u32, side(x, right), side(y, bottom))
}

/// Electronic paper shows few grays and no real black: what is nearly white or nearly black in
/// the scan becomes just that.
fn for_paper(mut page: image::GrayImage) -> image::GrayImage {
    /// Shares of the page that may become black or white all over.
    const DARKEST: f32 = 0.03;
    const LIGHTEST: f32 = 0.10;
    let mut counts = [0u32; 256];
    for pixel in page.as_raw() {
        counts[usize::from(*pixel)] += 1;
    }
    let total = page.as_raw().len().max(1) as f32;
    let reach = |mut values: Box<dyn Iterator<Item = usize>>, share: f32| {
        let mut seen = 0.0;
        let found = values.find(|&value| {
            seen += counts[value] as f32 / total;
            seen >= share
        });
        found.unwrap_or(0) as f32
    };
    // A page that is dark or light as a whole is meant to be so.
    let black = reach(Box::new(0..256), DARKEST).min(70.0);
    let white = reach(Box::new((0..256).rev()), LIGHTEST).max(180.0);
    let mut table = [0u8; 256];
    for (value, to) in table.iter_mut().enumerate() {
        let level = ((value as f32 - black) / (white - black)).clamp(0.0, 1.0);
        // Middle grays come out darker on paper than on a screen.
        *to = (level.powf(0.85) * 255.0).round() as u8;
    }
    for pixel in page.iter_mut() {
        *pixel = table[usize::from(*pixel)];
    }
    page
}

fn encoded(page: &DynamicImage, format: Format) -> Result<Vec<u8>, String> {
    // Transparent places would come out black.
    let page = match page {
        DynamicImage::ImageRgb8(_) | DynamicImage::ImageLuma8(_) => page.to_rgb8(),
        other => on_white(&other.to_rgba8()),
    };
    match format {
        Format::WebP => {
            let encoder = webp::Encoder::from_rgb(page.as_raw(), page.width(), page.height());
            let picture = encoder.encode_simple(false, QUALITY);
            let picture = picture.map_err(|e| format!("The page cannot be packed: {e:?}"))?;
            Ok(picture.to_vec())
        }
        Format::Jpeg => {
            let mut out = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY as u8)
                .encode_image(&page)
                .map_err(|e| e.to_string())?;
            Ok(out)
        }
    }
}

fn on_white(page: &image::RgbaImage) -> image::RgbImage {
    image::RgbImage::from_fn(page.width(), page.height(), |x, y| {
        let [r, g, b, a] = page.get_pixel(x, y).0;
        let over = |v: u8| ((u32::from(v) * u32::from(a) + 255 * (255 - u32::from(a))) / 255) as u8;
        image::Rgb([over(r), over(g), over(b)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(width: usize, height: usize, look: Look, format: Format) -> Wish {
        Wish::new(width, height, look, format)
    }

    #[test]
    fn pictures_fit_the_screen() {
        let page = DynamicImage::new_rgb8(1000, 1500);
        let size = |wish| {
            let page = fitted(&page, wish);
            (page.width(), page.height())
        };
        let color = |w, h| wish(w, h, Look::Color, Format::WebP);
        assert_eq!(size(color(1920, 1080)), (720, 1080));
        assert_eq!(size(color(600, 0)), (600, 900));
        // Not enlarged.
        assert_eq!(size(color(3840, 0)), (1000, 1500));
        assert_eq!(color(1901, 1050), color(1920, 1080));
        let panel = color(400, 400).cut_to(NormRect::new(0.5, 0.0, 1.0, 0.2));
        assert_eq!(size(panel), (400, 240));
        // A part at the very edge still gives a picture.
        let edge = color(3840, 0).cut_to(NormRect::new(1.0, 1.0, 1.0, 7.0));
        assert!(size(edge).0 >= 1 && size(edge).1 >= 1);
        // Too long for WebP.
        let strip = fitted(&DynamicImage::new_rgb8(800, 30_000), color(800, 0));
        assert!(strip.height() <= LONGEST && strip.width() > 400);
    }

    #[test]
    fn both_formats_can_be_read_again() {
        let page = image::RgbImage::from_fn(120, 90, |x, _| image::Rgb([x as u8 * 2, 40, 200]));
        for format in [Format::WebP, Format::Jpeg] {
            let bytes = encoded(&page.clone().into(), format).unwrap();
            let back = image::load_from_memory(&bytes).unwrap().into_rgb8();
            assert_eq!(back.dimensions(), page.dimensions());
            let (new, old) = (back.get_pixel(60, 45), page.get_pixel(60, 45));
            for (a, b) in new.0.iter().zip(old.0) {
                assert!(a.abs_diff(b) < 20, "{format:?}: {new:?} for {old:?}");
            }
        }
        let clear = DynamicImage::new_rgba8(50, 50);
        let bytes = encoded(&clear, Format::Jpeg).unwrap();
        let back = image::load_from_memory(&bytes).unwrap().into_rgb8();
        assert_eq!(back.get_pixel(9, 9).0, [255; 3]);
    }

    #[test]
    fn faded_scans_get_black_ink_and_white_paper() {
        let faded = image::GrayImage::from_fn(100, 100, |x, _| {
            image::Luma([if x < 20 { 60 } else { 215 }])
        });
        let page = for_paper(faded);
        assert_eq!(page.get_pixel(5, 5).0, [0]);
        assert_eq!(page.get_pixel(50, 5).0, [255]);
        let night = image::GrayImage::from_pixel(100, 100, image::Luma([90]));
        assert!(for_paper(night).get_pixel(5, 5).0[0] < 130);
    }

    #[test]
    fn the_oldest_pictures_go_first() {
        let key = |page| Key {
            comic: "a.cbz".into(),
            page,
            wish: wish(800, 0, Look::Color, Format::WebP),
            trim: 0,
        };
        let mut kept = Kept::default();
        for page in 0..3 {
            kept.add(key(page), Arc::new(vec![0; 40]), 100);
            // The first one is looked at again and again.
            kept.get(&key(0));
        }
        assert!(kept.get(&key(0)).is_some() && kept.get(&key(2)).is_some());
        assert!(kept.get(&key(1)).is_none());
        assert_eq!(kept.bytes, 80);
    }
}
