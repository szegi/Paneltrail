//! Makes pages better to look at in the background: removes noise, enlarges small pages with
//! Real-ESRGAN and colors black-and-white ones. The page is shown as it is until that is done.
//! Finished pages are kept on disk, so nothing is worked out twice.

use crate::analysis::Downloadable;
use crate::archive::ComicArchive;
use crate::loader::{PageId, guarded};
use crate::scale::{self, Picture};
use crate::{identity, trim};
use image::{RgbImage, imageops};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::SystemTime;

/// Pages whose shorter side has fewer pixels are enlarged.
const LOW_RES: u32 = 1100;
/// These are enlarged four times instead of twice.
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
const VERY_LOW_RES: u32 = 500;
/// Finished pages on disk.
const MOST_KEPT: u64 = 1024 * 1024 * 1024;
/// To be raised when the results change.
const VERSION: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cleanup {
    /// Cut the empty borders off.
    pub crop: bool,
    /// Turn crooked scans straight.
    pub straighten: bool,
    pub denoise: bool,
    /// Enlarge pages with few pixels.
    pub upscale: bool,
    /// Color black-and-white pages.
    pub colorize: bool,
}

/// What is done to the pixels of a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Job {
    denoise: bool,
    upscale: bool,
    colorize: bool,
}

impl Cleanup {
    /// What can be done of it: some needs a model that has to be there.
    pub fn job(&self) -> Job {
        Job {
            denoise: self.denoise,
            upscale: self.upscale && Downloadable::Upscaler.is_installed(),
            colorize: self.colorize && Downloadable::Colorizer.is_installed(),
        }
    }
}

impl Job {
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    fn code(self) -> u8 {
        u8::from(self.denoise) | u8::from(self.upscale) << 1 | u8::from(self.colorize) << 2
    }

    fn from_code(code: u8) -> Self {
        Self {
            denoise: code & 1 != 0,
            upscale: code & 2 != 0,
            colorize: code & 4 != 0,
        }
    }

    /// What of it this page needs.
    fn for_page(self, page: &RgbImage) -> Self {
        let upscale = self.upscale && page.width().min(page.height()) < LOW_RES;
        Self {
            // Enlarging removes noise by itself.
            denoise: self.denoise && !upscale,
            upscale,
            colorize: self.colorize && is_gray(page),
        }
    }
}

/// What is done to the pages on screen now.
static CURRENT: AtomicU8 = AtomicU8::new(0);

fn folder() -> PathBuf {
    crate::state::AppState::path().with_file_name("retouched")
}

/// Where a finished page is kept.
fn file_of(comic: &Path, page: usize, job: Job) -> PathBuf {
    let name = format!("{page}-{}-{}-v{VERSION}.jpg", trim::code(), job.code());
    folder().join(identity::comic_id(comic)).join(name)
}

/// The page as it is on screen, if it was changed and is finished.
pub fn finished(comic: &Path, page: usize) -> Option<RgbImage> {
    let job = Job::from_code(CURRENT.load(Ordering::Relaxed));
    if job.is_empty() {
        return None;
    }
    let data = std::fs::read(file_of(comic, page, job)).ok()?;
    Some(image::load_from_memory(&data).ok()?.into_rgb8())
}

/// A page and its new picture, or `None` if there was nothing to do.
type Done = (PageId, Job, Result<Option<Picture>, String>);

#[derive(Default)]
struct Queue {
    job: Job,
    /// The most wanted page comes first.
    pages: Vec<PageId>,
    closed: bool,
}

pub struct Retoucher {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    done: Receiver<Done>,
}

impl Retoucher {
    pub fn spawn(ctx: egui::Context) -> Self {
        let queue = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let (tx, done) = mpsc::channel();
        let theirs = queue.clone();
        std::thread::spawn(move || {
            let mut models = Models::default();
            let mut archive: Option<(Arc<Path>, ComicArchive)> = None;
            let mut tidied = false;
            loop {
                let (id, job) = {
                    let (queue, wake) = &*theirs;
                    let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
                    loop {
                        if queue.closed {
                            return;
                        }
                        if !queue.pages.is_empty() {
                            break (queue.pages.remove(0), queue.job);
                        }
                        queue = wake.wait(queue).unwrap_or_else(PoisonError::into_inner);
                    }
                };
                if !std::mem::replace(&mut tidied, true) {
                    tidy(&folder(), MOST_KEPT);
                }
                if archive.as_ref().is_none_or(|(path, _)| *path != id.comic) {
                    let opened = guarded(|| ComicArchive::open(&id.comic));
                    archive = opened.ok().map(|archive| (id.comic.clone(), archive));
                }
                let result = match &archive {
                    Some((_, archive)) => {
                        let most = ctx.input(|i| i.max_texture_side);
                        guarded(|| {
                            let page = retouched(archive, &id, job, &mut models)?;
                            Ok(page.map(|page| scale::picture(page.into(), None, most)))
                        })
                    }
                    None => Err("The comic could not be opened again".into()),
                };
                if tx.send((id, job, result)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        Self { queue, done }
    }

    /// Replaces the list of wanted pages, the most wanted one first.
    pub fn want(&self, job: Job, pages: Vec<PageId>) {
        CURRENT.store(job.code(), Ordering::Relaxed);
        let (queue, wake) = &*self.queue;
        let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
        queue.job = job;
        queue.pages = pages;
        wake.notify_one();
    }

    pub fn next(&self) -> Option<Done> {
        self.done.try_recv().ok()
    }
}

impl Drop for Retoucher {
    fn drop(&mut self) {
        let (queue, wake) = &*self.queue;
        queue.lock().unwrap_or_else(PoisonError::into_inner).closed = true;
        wake.notify_one();
    }
}

fn retouched(
    archive: &ComicArchive,
    id: &PageId,
    job: Job,
    models: &mut Models,
) -> Result<Option<RgbImage>, String> {
    let file = file_of(&id.comic, id.page, job);
    if let Ok(data) = std::fs::read(&file)
        && let Ok(page) = image::load_from_memory(&data)
    {
        return Ok(Some(page.into_rgb8()));
    }
    let page = archive.decode_page(id.page)?.into_rgb8();
    let Some(page) = work_on(page, job, models)? else {
        return Ok(None);
    };
    keep(&file, &page);
    Ok(Some(page))
}

fn work_on(page: RgbImage, job: Job, models: &mut Models) -> Result<Option<RgbImage>, String> {
    let job = job.for_page(&page);
    if job.is_empty() {
        return Ok(None);
    }
    let mut page = page;
    if job.denoise {
        page = without_noise(&page);
    }
    if job.upscale {
        page = models.enlarge(&page)?;
    }
    if job.colorize {
        page = models.color(&page)?;
    }
    Ok(Some(page))
}

/// Without the file the page is worked out again next time.
fn keep(file: &Path, page: &RgbImage) {
    let save = || -> Option<()> {
        std::fs::create_dir_all(file.parent()?).ok()?;
        let draft = file.with_extension("tmp");
        let mut out = std::io::BufWriter::new(std::fs::File::create(&draft).ok()?);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92)
            .encode_image(page)
            .ok()?;
        drop(out);
        std::fs::rename(&draft, file).ok()
    };
    let _ = save();
}

/// Deletes the oldest pages if there are too many.
fn tidy(folder: &Path, most: u64) {
    let list = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut files: Vec<(SystemTime, u64, PathBuf)> = list(folder)
        .flat_map(|comic| list(&comic.path()))
        .filter_map(|file| {
            let data = file.metadata().ok()?;
            Some((data.modified().ok()?, data.len(), file.path()))
        })
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.0));
    let mut sum = 0;
    for (_, bytes, path) in files {
        sum += bytes;
        if sum > most {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Whether a page has no colors. Yellowed paper does not count.
fn is_gray(page: &RgbImage) -> bool {
    let scale = (240.0 / page.width().max(page.height()) as f32).min(1.0);
    let side = |v: u32| ((v as f32 * scale) as u32).max(1);
    let small = imageops::thumbnail(page, side(page.width()), side(page.height()));
    let values: Vec<[f32; 3]> = small
        .pixels()
        .map(|p| {
            let [r, g, b] = p.0.map(f32::from);
            let light = 0.299 * r + 0.587 * g + 0.114 * b;
            [light, r - light, b - light]
        })
        .collect();
    // The tint of the paper: as strong as the spot is light.
    let squares: f32 = values.iter().map(|v| v[0] * v[0]).sum::<f32>().max(1.0);
    let tint = [1, 2].map(|c| values.iter().map(|v| v[0] * v[c]).sum::<f32>() / squares);
    let colored = values.iter().filter(|v| {
        let off = |c: usize| (v[c] - tint[c - 1] * v[0]).abs();
        off(1).max(off(2)) > 22.0
    });
    (colored.count() as f32) < values.len() as f32 * 0.02
}

/// Evens out grain and compression around every pixel, but not across edges.
fn without_noise(page: &RgbImage) -> RgbImage {
    const REACH: i64 = 2;
    /// Difference in brightness at which a neighbour counts for little.
    const RANGE: f32 = 16.0;
    let (w, h) = (page.width() as usize, page.height() as usize);
    let data = page.as_raw();
    let light: Vec<i16> = data
        .chunks_exact(3)
        .map(|p| {
            ((i32::from(p[0]) * 77 + i32::from(p[1]) * 150 + i32::from(p[2]) * 29) >> 8) as i16
        })
        .collect();
    let alike: Vec<f32> = (0..256)
        .map(|d| (-(d as f32 / RANGE).powi(2) / 2.0).exp())
        .collect();
    let near: Vec<(i64, i64, f32)> = (-REACH..=REACH)
        .flat_map(|y| (-REACH..=REACH).map(move |x| (x, y)))
        .map(|(x, y)| (x, y, (-((x * x + y * y) as f32) / 4.5).exp()))
        .collect();
    let mut result = vec![0u8; data.len()];
    by_rows(&mut result, w * 3, |y, row| {
        for (x, pixel) in row.chunks_exact_mut(3).enumerate() {
            let own = light[y * w + x];
            let (mut sums, mut all) = ([0.0f32; 3], 0.0);
            for (dx, dy, weight) in &near {
                let nx = (x as i64 + dx).clamp(0, w as i64 - 1) as usize;
                let ny = (y as i64 + dy).clamp(0, h as i64 - 1) as usize;
                let at = ny * w + nx;
                let weight = weight * alike[usize::from(light[at].abs_diff(own)).min(255)];
                all += weight;
                for (c, sum) in sums.iter_mut().enumerate() {
                    *sum += weight * f32::from(data[at * 3 + c]);
                }
            }
            for (value, sum) in pixel.iter_mut().zip(sums) {
                *value = (sum / all + 0.5) as u8;
            }
        }
    });
    RgbImage::from_raw(page.width(), page.height(), result).unwrap_or_else(|| page.clone())
}

/// Fills the rows of a picture on several threads.
pub fn by_rows(data: &mut [u8], row: usize, fill: impl Fn(usize, &mut [u8]) + Sync) {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    let rows = (data.len() / row.max(1)).div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (part, data) in data.chunks_mut(rows * row).enumerate() {
            let fill = &fill;
            scope.spawn(move || {
                for (i, line) in data.chunks_mut(row).enumerate() {
                    fill(part * rows + i, line);
                }
            });
        }
    });
}

#[cfg(not(feature = "onnx"))]
#[derive(Default)]
struct Models {}

#[cfg(not(feature = "onnx"))]
impl Models {
    fn enlarge(&mut self, _: &RgbImage) -> Result<RgbImage, String> {
        Err("This build has no support for ONNX models".into())
    }

    fn color(&mut self, _: &RgbImage) -> Result<RgbImage, String> {
        Err("This build has no support for ONNX models".into())
    }
}

#[cfg(feature = "onnx")]
use onnx::Models;

#[cfg(feature = "onnx")]
mod onnx {
    use super::{VERY_LOW_RES, by_rows};
    use crate::models::{self, ModelPack};
    use image::imageops::{self, FilterType};
    use image::{GrayImage, RgbImage};
    use ort::session::Session;
    use ort::session::builder::SessionBuilder;
    use ort::value::Tensor;

    /// The page is enlarged in squares of this size.
    const TILE: u32 = 256;
    /// So much of a square is only there for what is next to it.
    const RIM: u32 = 12;
    /// The shorter side of the page the colors are found on.
    const COLOR_SIDE: f32 = 576.0;

    #[derive(Default)]
    pub struct Models {
        upscaler: Option<Net>,
        colorizer: Option<Net>,
    }

    struct Net {
        session: Session,
        pack: ModelPack,
        on_gpu: bool,
    }

    fn failed(e: impl std::fmt::Display) -> String {
        format!("The model for pictures failed: {e}")
    }

    fn builder() -> Result<SessionBuilder, String> {
        Session::builder().map_err(failed)
    }

    /// With DirectML, which runs on any graphics card.
    #[cfg(windows)]
    fn on_gpu(pack: ModelPack) -> Option<Session> {
        let card = ort::ep::DirectML::default().build().error_on_failure();
        let builder = builder().ok()?.with_memory_pattern(false).ok()?;
        let builder = builder.with_parallel_execution(false).ok()?;
        let mut builder = builder.with_execution_providers([card]).ok()?;
        builder.commit_from_file(pack.path()).ok()
    }

    #[cfg(not(windows))]
    fn on_gpu(_: ModelPack) -> Option<Session> {
        None
    }

    fn on_cpu(pack: ModelPack) -> Result<Session, String> {
        let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).max(1));
        let mut builder = builder()?.with_intra_threads(threads).map_err(failed)?;
        builder.commit_from_file(pack.path()).map_err(failed)
    }

    impl Net {
        fn load(pack: ModelPack) -> Result<Self, String> {
            let (session, on_gpu) = match on_gpu(pack) {
                Some(session) => (session, true),
                None => (on_cpu(pack)?, false),
            };
            Ok(Self {
                session,
                pack,
                on_gpu,
            })
        }

        /// Numbers in, numbers and their shape out.
        fn run(
            &mut self,
            shape: [usize; 4],
            values: &[f32],
        ) -> Result<([usize; 4], Vec<f32>), String> {
            match self.try_run(shape, values) {
                // The graphics card may be busy or too small.
                Err(_) if self.on_gpu => {
                    self.session = on_cpu(self.pack)?;
                    self.on_gpu = false;
                    self.try_run(shape, values)
                }
                result => result,
            }
        }

        fn try_run(
            &mut self,
            shape: [usize; 4],
            values: &[f32],
        ) -> Result<([usize; 4], Vec<f32>), String> {
            let tensor = Tensor::from_array((shape, values.to_vec())).map_err(failed)?;
            let output = self.session.run(ort::inputs![tensor]).map_err(failed)?;
            let (shape, values) = output[0].try_extract_tensor::<f32>().map_err(failed)?;
            let shape: Vec<usize> = shape.iter().map(|v| *v as usize).collect();
            let shape = <[usize; 4]>::try_from(shape).map_err(|_| failed("another shape"))?;
            if shape[1] != 3 || shape.iter().product::<usize>() != values.len() {
                return Err(failed("another shape"));
            }
            Ok((shape, values.to_vec()))
        }
    }

    fn byte(value: f32) -> u8 {
        (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
    }

    impl Models {
        pub fn enlarge(&mut self, page: &RgbImage) -> Result<RgbImage, String> {
            let net = match &mut self.upscaler {
                Some(net) => net,
                none => none.insert(Net::load(models::UPSCALER)?),
            };
            let (w, h) = page.dimensions();
            // The model gives four times the size, of which two are enough for most pages.
            let step = if w.min(h) < VERY_LOW_RES { 1 } else { 2 };
            let times = 4 / step;
            let mut large = RgbImage::new(w * times, h * times);
            let inner = TILE - 2 * RIM;
            let side = TILE as usize;
            let mut values = vec![0.0f32; 3 * side * side];
            for top in (0..h).step_by(inner as usize) {
                for left in (0..w).step_by(inner as usize) {
                    for y in 0..TILE {
                        for x in 0..TILE {
                            // Beyond the edge the outermost pixels go on.
                            let from_x = (left + x).saturating_sub(RIM).min(w - 1);
                            let from_y = (top + y).saturating_sub(RIM).min(h - 1);
                            let pixel = page.get_pixel(from_x, from_y);
                            for c in 0..3 {
                                let at = (c * side + y as usize) * side + x as usize;
                                values[at] = f32::from(pixel.0[c]) / 255.0;
                            }
                        }
                    }
                    let (shape, result) = net.run([1, 3, side, side], &values)?;
                    if shape[2] != side * 4 || shape[3] != side * 4 {
                        return Err(failed("another size"));
                    }
                    let (wide, high) = (inner.min(w - left), inner.min(h - top));
                    for y in 0..high * times {
                        for x in 0..wide * times {
                            let mut pixel = [0u8; 3];
                            for (c, value) in pixel.iter_mut().enumerate() {
                                let mut sum = 0.0;
                                for dy in 0..step {
                                    for dx in 0..step {
                                        let at_x = (RIM * 4 + x * step + dx) as usize;
                                        let at_y = (RIM * 4 + y * step + dy) as usize;
                                        sum += result[(c * side * 4 + at_y) * side * 4 + at_x];
                                    }
                                }
                                *value = byte(sum / (step * step) as f32);
                            }
                            let to = (left * times + x, top * times + y);
                            large.put_pixel(to.0, to.1, image::Rgb(pixel));
                        }
                    }
                }
            }
            Ok(large)
        }

        /// The colors come from a small copy of the page, the lines from the page itself.
        pub fn color(&mut self, page: &RgbImage) -> Result<RgbImage, String> {
            let net = match &mut self.colorizer {
                Some(net) => net,
                none => none.insert(Net::load(models::COLORIZER)?),
            };
            let gray = imageops::grayscale(page);
            let (w, h) = page.dimensions();
            let scale = COLOR_SIDE / w.min(h) as f32;
            let side = |v: u32| ((v as f32 * scale / 32.0).round().clamp(4.0, 60.0) * 32.0) as u32;
            let (sw, sh) = (side(w), side(h));
            let small = crate::scale::resize(&gray, sw, sh, FilterType::Triangle);
            // The gray page, and four empty planes for hints.
            let mut values: Vec<f32> = small.iter().map(|v| f32::from(*v) / 255.0).collect();
            values.resize(values.len() * 5, 0.0);
            let (shape, colors) = net.run([1, 5, sh as usize, sw as usize], &values)?;
            if shape[2] != sh as usize || shape[3] != sw as usize {
                return Err(failed("another size"));
            }
            let plane = (sw * sh) as usize;
            let colors = RgbImage::from_fn(sw, sh, |x, y| {
                let at = (y * sw + x) as usize;
                image::Rgb([0, 1, 2].map(|c| byte(colors[c * plane + at])))
            });
            Ok(with_lines(&gray, &small, &colors))
        }
    }

    /// Enlarges `colors` to the size of `gray` and adds what got lost on the `small` page.
    fn with_lines(gray: &GrayImage, small: &GrayImage, colors: &RgbImage) -> RgbImage {
        let (w, h) = gray.dimensions();
        let (sw, sh) = (small.width() as usize, small.height() as usize);
        let place = |v: usize, of: u32, to: usize| {
            let at = ((v as f32 + 0.5) / of as f32 * to as f32 - 0.5).clamp(0.0, to as f32 - 1.0);
            let first = (at as usize).min(to - 2);
            (first, at - first as f32)
        };
        let columns: Vec<_> = (0..w as usize).map(|x| place(x, w, sw)).collect();
        let (sharp, small, colors) = (gray.as_raw(), small.as_raw(), colors.as_raw());
        let mut page = RgbImage::new(w, h);
        by_rows(&mut page, w as usize * 3, |y, row| {
            let (sy, fy) = place(y, h, sh);
            for (x, pixel) in row.chunks_exact_mut(3).enumerate() {
                let (sx, fx) = columns[x];
                let mix = |data: &[u8], channels: usize, c: usize| {
                    let at = |x: usize, y: usize| f32::from(data[(y * sw + x) * channels + c]);
                    let upper = at(sx, sy) * (1.0 - fx) + at(sx + 1, sy) * fx;
                    let lower = at(sx, sy + 1) * (1.0 - fx) + at(sx + 1, sy + 1) * fx;
                    upper * (1.0 - fy) + lower * fy
                };
                let lost = f32::from(sharp[y * w as usize + x]) - mix(small, 1, 0);
                for (c, value) in pixel.iter_mut().enumerate() {
                    *value = (mix(colors, 3, c) + lost).clamp(0.0, 255.0) as u8;
                }
            }
        });
        page
    }

    #[cfg(test)]
    #[test]
    fn colors_get_the_lines_of_the_page() {
        // A black line of one pixel on white paper, of which the small copy has little left.
        let line = |x, _| image::Luma([if x == 201 { 0 } else { 255 }]);
        let gray = GrayImage::from_fn(400, 400, line);
        let small = crate::scale::resize(&gray, 100, 100, FilterType::Triangle);
        let colors = RgbImage::from_fn(100, 100, |x, y| {
            let light = small.get_pixel(x, y).0[0];
            image::Rgb([light, light / 2, light / 4])
        });
        let page = with_lines(&gray, &small, &colors);
        assert_eq!(page.get_pixel(50, 300).0, [255, 127, 63]);
        assert!(page.get_pixel(201, 300).0[0] < 5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yellowed_paper_is_not_color() {
        let drawing = |paper: [u8; 3]| {
            RgbImage::from_fn(300, 400, |x, y| {
                let light = if (x / 7 + y / 9) % 3 == 0 { 0.15 } else { 1.0 };
                image::Rgb(paper.map(|v| (f32::from(v) * light) as u8))
            })
        };
        assert!(is_gray(&drawing([255, 255, 255])));
        assert!(is_gray(&drawing([245, 215, 170])));
        let mut colored = drawing([245, 215, 170]);
        for y in 0..100 {
            for x in 0..100 {
                colored.put_pixel(x, y, image::Rgb([60, 90, 200]));
            }
        }
        assert!(!is_gray(&colored));
    }

    #[test]
    fn noise_goes_and_edges_stay() {
        let page = RgbImage::from_fn(60, 40, |x, y| {
            let grain = ((x * 7 + y * 13) % 5) as u8 * 3;
            image::Rgb([if x < 30 { 20 + grain } else { 220 + grain }; 3])
        });
        let clean = without_noise(&page);
        let spread = |page: &RgbImage| {
            let part = (5..25).flat_map(|x| (5..35).map(move |y| page.get_pixel(x, y).0[0]));
            part.clone().max().unwrap() - part.min().unwrap()
        };
        assert!(spread(&clean) * 2 < spread(&page));
        assert!(clean.get_pixel(29, 20).0[0] < 40 && clean.get_pixel(30, 20).0[0] > 210);
    }

    #[test]
    fn a_page_gets_only_what_it_needs() {
        let all = Job::from_code(7);
        assert_eq!(all.code(), 7);
        let gray = |w, h| RgbImage::from_pixel(w, h, image::Rgb([200; 3]));
        let small = all.for_page(&gray(700, 1000));
        assert!(small.upscale && small.colorize && !small.denoise);
        let large = all.for_page(&gray(2000, 3000));
        assert!(!large.upscale && large.denoise);
        let blue = RgbImage::from_fn(2000, 3000, |x, _| {
            image::Rgb(if x < 900 { [30, 60, 200] } else { [240; 3] })
        });
        assert!(Job::from_code(4).for_page(&blue).is_empty());
    }

    #[test]
    fn the_oldest_pages_go_first() {
        let folder = std::env::temp_dir().join(format!("paneltrail-pages-{}", std::process::id()));
        let comic = folder.join("one");
        std::fs::create_dir_all(&comic).unwrap();
        for (i, name) in ["old", "middle", "new"].iter().enumerate() {
            let path = comic.join(name);
            std::fs::write(&path, [0; 100]).unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 * i as u64);
            file.set_modified(time).unwrap();
        }
        tidy(&folder, 250);
        let left = |name: &str| comic.join(name).exists();
        assert!(!left("old") && left("middle") && left("new"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// `PANELTRAIL_TEST_PAGES="comic.cbz|3;other.cbz|5" PANELTRAIL_MODELS_DIR=... cargo test
    /// pages_of_real_comics -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn pages_of_real_comics() {
        let Ok(pages) = std::env::var("PANELTRAIL_TEST_PAGES") else {
            return;
        };
        let out = std::env::temp_dir().join("paneltrail_pages");
        std::fs::create_dir_all(&out).unwrap();
        let mut models = Models::default();
        for (i, page) in pages.split(';').enumerate() {
            let (comic, number) = page.split_once('|').unwrap();
            let number: usize = number.trim().parse().unwrap();
            let comic = Path::new(comic.trim());
            let start = std::time::Instant::now();
            let archive = ComicArchive::open(comic).unwrap();
            let page = archive.decode_page(number).unwrap();
            let decoded = start.elapsed();
            page.save(out.join(format!("{i:02}_a.png"))).unwrap();
            let start = std::time::Instant::now();
            let (page, trimmed) = trim::trimmed(page);
            let trimming = start.elapsed();
            page.save(out.join(format!("{i:02}_b.png"))).unwrap();
            let page = page.into_rgb8();
            let (size, gray) = (page.dimensions(), is_gray(&page));
            let start = std::time::Instant::now();
            let done = work_on(page, Job::from_code(7), &mut models).unwrap();
            let name = comic.file_stem().unwrap().to_string_lossy();
            println!(
                "{i:02} {name:.30} {number}: decoded {decoded:?}, {trimmed} in {trimming:?}, \
                 {size:?} gray {gray}, finished in {:?}",
                start.elapsed()
            );
            if let Some(done) = done {
                done.save(out.join(format!("{i:02}_c.png"))).unwrap();
            }
        }
    }
}
