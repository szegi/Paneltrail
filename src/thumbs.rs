//! Makes small pictures of all pages of a comic in the background, and notes what the overview
//! tells about each: its color, its edges and how many panels it has.

use crate::archive::{ComicArchive, PageFile};
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

/// All pictures together have about this many pixels (160 MB of graphics memory).
const ALL_PIXELS: f32 = 40.0e6;
const MAX_HEIGHT: f32 = 400.0;
const MIN_HEIGHT: f32 = 90.0;
const MAX_THREADS: usize = 6;

// The frame of a page that is looked at to tell black from white edges, as shares of its size.
const EDGE_SKIPPED: f32 = 0.005;
const EDGE_WIDTH: f32 = 0.02;
const DARK_LEVEL: u32 = 55;
const LIGHT_LEVEL: u32 = 200;
/// Share of each of the four sides that has to be dark (or light).
const EDGE_SHARE: f32 = 0.85;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edges {
    Dark,
    Light,
    /// The picture goes up to the edge of the page.
    Mixed,
}

pub struct Thumb {
    pub image: egui::ColorImage,
    /// The color of the page seen from far away.
    pub color: egui::Color32,
    pub edges: Edges,
    /// 1 for a single picture, or when no panels could be told apart.
    pub panels: usize,
}

/// Pictures being made; dropping it stops the work.
pub struct Thumbs {
    ready: Receiver<(usize, Option<Thumb>)>,
    stop: Arc<AtomicBool>,
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Thumbs {
    /// Starts with the pages around `first`, where the archive allows reading in any order.
    pub fn spawn(ctx: egui::Context, path: PathBuf, total: usize, first: usize) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let threads = thread::available_parallelism()
            .map_or(2, |n| n.get() / 2)
            .clamp(1, MAX_THREADS);
        let (packed_tx, packed_rx) = mpsc::sync_channel::<(usize, PageFile)>(threads * 2);
        let packed_rx = Arc::new(Mutex::new(packed_rx));
        let (ready_tx, ready) = mpsc::channel();

        for _ in 0..threads {
            let (packed, ready, stop) = (packed_rx.clone(), ready_tx.clone(), stop.clone());
            let (ctx, comic) = (ctx.clone(), path.clone());
            thread::spawn(move || {
                loop {
                    let next = packed.lock().ok().and_then(|rx| rx.recv().ok());
                    let Some((index, bytes)) = next else { break };
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let thumb = crate::loader::guarded(|| {
                        let page = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
                        let page = crate::trim::apply(&comic, index, page);
                        Ok(make(&page.to_rgba8(), total))
                    });
                    let thumb = thumb.ok();
                    if ready.send((index, thumb)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
        }
        let stopped = stop.clone();
        thread::spawn(move || {
            // An archive that cannot be read is reported by the page loader.
            let _ = ComicArchive::read_all(&path, first, &mut |index, bytes| {
                !stopped.load(Ordering::Relaxed) && packed_tx.send((index, bytes)).is_ok()
            });
        });
        Self { ready, stop }
    }

    /// The next finished page; without a picture if it could not be decoded.
    pub fn next(&self) -> Option<(usize, Option<Thumb>)> {
        self.ready.try_recv().ok()
    }
}

/// A few pages from inside a comic, small, for a look at its drawings without opening it.
pub struct Leaves {
    ready: Receiver<(usize, egui::ColorImage)>,
    stop: Arc<AtomicBool>,
    /// Page numbers and pictures, as far as they are there.
    pub pages: Vec<(usize, egui::TextureHandle)>,
}

impl Drop for Leaves {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Spread over the comic, but not up to its end, which may give it away.
const LEAVES: [f32; 5] = [0.12, 0.28, 0.44, 0.6, 0.76];

/// The pages to show of a comic with `total` pages; never the cover.
fn leaves(total: usize) -> Vec<usize> {
    let mut pages: Vec<usize> = LEAVES
        .iter()
        .map(|share| ((total as f32 * share).round() as usize).max(1))
        .filter(|page| *page < total)
        .collect();
    pages.dedup();
    pages
}

impl Leaves {
    /// Starts loading; nothing is stored, and dropping it stops the work.
    pub fn spawn(ctx: &egui::Context, path: PathBuf, height: u32) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, ready) = mpsc::channel();
        let (stopped, ctx) = (stop.clone(), ctx.clone());
        thread::spawn(move || {
            let Ok(archive) = crate::loader::guarded(|| ComicArchive::open(&path)) else {
                return;
            };
            for index in leaves(archive.page_count()) {
                if stopped.load(Ordering::Relaxed) {
                    return;
                }
                let page = crate::loader::guarded(|| archive.decode_page(index));
                let Ok(page) = page else { continue };
                let page = page.thumbnail(height * 2, height).into_rgba8();
                let page = crate::cutouts::to_color_image(&page);
                if tx.send((index, page)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self {
            ready,
            stop,
            pages: Vec::new(),
        }
    }

    pub fn take(&mut self, ctx: &egui::Context) {
        while let Ok((page, picture)) = self.ready.try_recv() {
            let options =
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            let texture = ctx.load_texture(format!("leaf_{page}"), picture, options);
            self.pages.push((page, texture));
        }
    }
}

pub(crate) fn make(page: &RgbaImage, total: usize) -> Thumb {
    let (width, height) = (page.width().max(1) as f32, page.height().max(1) as f32);
    let share = ALL_PIXELS / total.max(1) as f32;
    let wanted = (share * height / width)
        .sqrt()
        .clamp(MIN_HEIGHT, MAX_HEIGHT);
    let scale = (wanted / height).min(1.0);
    let small = image::imageops::thumbnail(
        page,
        ((width * scale) as u32).max(1),
        ((height * scale) as u32).max(1),
    );
    let panels = crate::panels::heuristic::detect(page);
    let size = [small.width() as usize, small.height() as usize];
    Thumb {
        color: mean_color(&small),
        edges: edges(&small),
        panels: crate::guided::stops(&panels, false).len(),
        image: egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw()),
    }
}

fn mean_color(image: &RgbaImage) -> egui::Color32 {
    let mut sum = [0u64; 3];
    for pixel in image.pixels() {
        for (total, channel) in sum.iter_mut().zip(pixel.0) {
            *total += u64::from(channel);
        }
    }
    let count = (u64::from(image.width()) * u64::from(image.height())).max(1);
    let [r, g, b] = sum.map(|total| (total / count) as u8);
    egui::Color32::from_rgb(r, g, b)
}

fn edges(image: &RgbaImage) -> Edges {
    let (width, height) = image.dimensions();
    let part = |length: u32, share: f32| (length as f32 * share).round() as u32;
    let (skip_x, skip_y) = (part(width, EDGE_SKIPPED), part(height, EDGE_SKIPPED));
    let band_x = part(width, EDGE_WIDTH).max(1);
    let band_y = part(height, EDGE_WIDTH).max(1);
    if width <= 2 * (skip_x + band_x) || height <= 2 * (skip_y + band_y) {
        return Edges::Mixed;
    }
    let (right, bottom) = (width - skip_x, height - skip_y);
    let sides = [
        (skip_x..right, skip_y..skip_y + band_y),
        (skip_x..right, bottom - band_y..bottom),
        (skip_x..skip_x + band_x, skip_y..bottom),
        (right - band_x..right, skip_y..bottom),
    ];
    let (mut dark, mut light) = (true, true);
    for (xs, ys) in sides {
        let (mut count, mut darks, mut lights) = (0, 0, 0);
        for y in ys {
            for x in xs.clone() {
                let [r, g, b, _] = image.get_pixel(x, y).0;
                let level = (u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114) / 1000;
                count += 1;
                darks += u32::from(level <= DARK_LEVEL);
                lights += u32::from(level >= LIGHT_LEVEL);
            }
        }
        dark &= darks as f32 >= EDGE_SHARE * count as f32;
        light &= lights as f32 >= EDGE_SHARE * count as f32;
    }
    match (dark, light) {
        (true, _) => Edges::Dark,
        (_, true) => Edges::Light,
        _ => Edges::Mixed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn framed(frame: u8, inside: u8) -> RgbaImage {
        RgbaImage::from_fn(200, 300, |x, y| {
            let edge = x < 12 || y < 12 || x >= 188 || y >= 288;
            let level = if edge { frame } else { inside };
            Rgba([level, level, level, 255])
        })
    }

    #[test]
    fn leaves_come_from_inside_the_comic() {
        assert_eq!(leaves(100), [12, 28, 44, 60, 76]);
        assert_eq!(leaves(4), [1, 2, 3]);
        assert!(leaves(1).is_empty());
        assert!(leaves(0).is_empty());
    }

    #[test]
    fn edges_are_told_apart() {
        assert_eq!(edges(&framed(10, 230)), Edges::Dark);
        assert_eq!(edges(&framed(250, 20)), Edges::Light);
        assert_eq!(edges(&framed(120, 20)), Edges::Mixed);
        // One side bleeds off the page.
        let mut page = framed(10, 230);
        for y in 0..300 {
            for x in 0..12 {
                page.put_pixel(x, y, Rgba([200, 60, 60, 255]));
            }
        }
        assert_eq!(edges(&page), Edges::Mixed);
    }

    #[test]
    fn long_comics_get_smaller_pictures() {
        let page = RgbaImage::from_pixel(1000, 1500, Rgba([90, 90, 90, 255]));
        let height = |total: usize| make(&page, total).image.size[1];
        assert_eq!(height(20), 400);
        assert!(height(2000) < 200);
        assert_eq!(make(&page, 20).color, egui::Color32::from_rgb(90, 90, 90));
    }
}
