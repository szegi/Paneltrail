//! Object extraction: click an object and get it cut out with a transparent background.
//!
//! MobileSAM (`Acly/MobileSAM`, MIT) segments whatever the clicks point at. The image
//! encoder runs once per page (about a second on CPU); every click after that only
//! runs the small mask decoder, so refining an object with more clicks is instant.

use crate::geometry::NormRect;
use image::RgbaImage;

/// One click: where (normalised page coordinates) and whether it is part of the object.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Prompt {
    pub x: f32,
    pub y: f32,
    pub include: bool,
}

/// An object cut out of a page.
#[derive(Clone)]
pub struct Cutout {
    /// The object on a transparent background, cropped to its bounds.
    pub image: RgbaImage,
    /// Where it sits on the page.
    pub rect: NormRect,
    /// A small picture of the page around it, for the blurred background of a card.
    pub around: Option<RgbaImage>,
}

/// The surroundings of an object, in few pixels.
fn surroundings(page: &RgbaImage, rect: &NormRect) -> RgbaImage {
    const SIDE: u32 = 256;
    let (w, h) = (page.width() as f32, page.height() as f32);
    let (wide, tall) = (rect.x1 - rect.x0, rect.y1 - rect.y0);
    let area = rect.inflate(0.5 * wide.max(tall)).clamped();
    let (x, y) = ((area.x0 * w) as u32, (area.y0 * h) as u32);
    let width = (((area.x1 - area.x0) * w) as u32).max(1);
    let height = (((area.y1 - area.y0) * h) as u32).max(1);
    let part = image::imageops::crop_imm(page, x, y, width, height).to_image();
    let shrink = (SIDE as f32 / width.max(height) as f32).min(1.0);
    let side = |v: u32| ((v as f32 * shrink) as u32).max(1);
    image::imageops::thumbnail(&part, side(width), side(height))
}

/// Whether a mask is rather the paper between the panels, or the whole page, than an object.
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
fn is_background(mask: &[bool], width: usize) -> bool {
    /// An object does not reach from edge to edge both ways...
    const SPAN: f32 = 0.97;
    /// ...nor does it fill this much of the page.
    const MOST: f32 = 0.75;

    let height = mask.len() / width.max(1);
    let (mut x0, mut y0, mut x1, mut y1, mut count) = (width, height, 0, 0, 0usize);
    for (y, row) in mask.chunks_exact(width.max(1)).enumerate() {
        let Some(first) = row.iter().position(|m| *m) else {
            continue;
        };
        let last = row.iter().rposition(|m| *m).unwrap_or(first);
        (x0, x1) = (x0.min(first), x1.max(last + 1));
        (y0, y1) = (y0.min(y), y + 1);
        count += row.iter().filter(|m| **m).count();
    }
    if count == 0 {
        return false;
    }
    let share = |from: usize, to: usize, of: usize| (to - from) as f32 / of as f32;
    (share(x0, x1, width) >= SPAN && share(y0, y1, height) >= SPAN)
        || count as f32 > MOST * mask.len() as f32
}

/// Whether the mask for several clicks at once is much larger than what each click finds alone.
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
fn took_too_much(together: &[bool], each: &[bool]) -> bool {
    /// Filling a gap between two parts of one object may add this much.
    const MOST: f32 = 1.5;
    let count = |mask: &[bool]| mask.iter().filter(|m| **m).count() as f32;
    let alone = count(each);
    alone > 0.0 && count(together) > MOST * alone
}

/// Takes out the pieces of a mask that are smaller than `least` of the largest one. Says whether
/// there were any.
pub fn drop_islands(mask: &mut [bool], width: usize, least: f32) -> bool {
    let height = mask.len() / width.max(1);
    let mut piece = vec![0usize; mask.len()];
    // How large each piece is; 0 stands for what is not in the mask.
    let mut sizes = vec![0usize];
    let mut open = Vec::new();
    for start in 0..mask.len() {
        if !mask[start] || piece[start] != 0 {
            continue;
        }
        let number = sizes.len();
        sizes.push(0);
        piece[start] = number;
        open.push(start);
        while let Some(at) = open.pop() {
            sizes[number] += 1;
            let (x, y) = (at % width, at / width);
            for ny in y.saturating_sub(1)..(y + 2).min(height) {
                for nx in x.saturating_sub(1)..(x + 2).min(width) {
                    let next = ny * width + nx;
                    if mask[next] && piece[next] == 0 {
                        piece[next] = number;
                        open.push(next);
                    }
                }
            }
        }
    }
    let largest = sizes.iter().copied().max().unwrap_or(0) as f32;
    let small = |number: usize| (sizes[number] as f32) < least * largest;
    let mut any = false;
    for (kept, number) in mask.iter_mut().zip(piece) {
        if *kept && small(number) {
            *kept = false;
            any = true;
        }
    }
    any
}

/// Builds the cut-out from a mask (`true` = object) the size of the page. The page stays under
/// the transparent parts, so that they can be brought back.
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
pub fn cut_out(page: &RgbaImage, mask: &[bool]) -> Result<Cutout, String> {
    /// Loose dots are smaller than this share of the object.
    const DOTS: f32 = 0.004;
    let (w, h) = page.dimensions();
    let mut mask = mask.to_vec();
    drop_islands(&mut mask, w as usize, DOTS);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0u32, 0u32);
    for y in 0..h {
        for x in 0..w {
            if mask[(y * w + x) as usize] {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return Err("Nothing found there; try clicking the middle of the object.".into());
    }
    let mut image = RgbaImage::new(x1 - x0, y1 - y0);
    for y in y0..y1 {
        for x in x0..x1 {
            let mut p = *page.get_pixel(x, y);
            if !mask[(y * w + x) as usize] {
                p.0[3] = 0;
            } else {
                // Soften the edge by one pixel so the cut-out does not look jagged.
                let edge = [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)]
                    .iter()
                    .any(|(dx, dy)| {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        nx < 0
                            || ny < 0
                            || nx >= w as i32
                            || ny >= h as i32
                            || !mask[(ny as u32 * w + nx as u32) as usize]
                    });
                if edge {
                    p.0[3] /= 2;
                }
            }
            image.put_pixel(x - x0, y - y0, p);
        }
    }
    let (fw, fh) = (w as f32, h as f32);
    let rect = NormRect::new(
        x0 as f32 / fw,
        y0 as f32 / fh,
        x1 as f32 / fw,
        y1 as f32 / fh,
    );
    Ok(Cutout {
        image,
        around: Some(surroundings(page, &rect)),
        rect,
    })
}

#[cfg(feature = "onnx")]
pub use segmenter::Segmenter;

#[cfg(feature = "onnx")]
mod segmenter {
    use super::{Cutout, Prompt, cut_out, is_background, took_too_much};
    use crate::analysis::Generation;
    use crate::models;
    use crate::panels::onnx::load;
    use image::RgbaImage;
    use image::imageops::FilterType;
    use ort::session::Session;
    use ort::value::Tensor;
    use std::collections::HashMap;
    use std::path::PathBuf;

    /// SAM works on a 1024 px canvas (long side), padded to a square inside the encoder.
    const SAM_SIDE: u32 = 1024;
    const EMBEDDING_SHAPE: [usize; 4] = [1, 256, 64, 64];

    #[derive(Default)]
    pub struct Segmenter {
        sessions: HashMap<PathBuf, Session>,
        /// The last encoded page: (generation, page index) -> embedding and the resize scale.
        embedding: Option<((Generation, usize), Vec<f32>, f32)>,
    }

    impl Segmenter {
        pub fn is_installed() -> bool {
            models::SEGMENTER.iter().all(|p| p.is_installed())
        }

        pub fn segment(
            &mut self,
            key: (Generation, usize),
            page: &RgbaImage,
            prompts: &[Prompt],
        ) -> Result<Cutout, String> {
            if !Self::is_installed() {
                return Err(format!(
                    "The object extractor (MobileSAM, {} MB) is not downloaded yet. Download it in Settings.",
                    models::total_megabytes(&models::SEGMENTER)
                ));
            }
            if self.embedding.as_ref().map(|(k, _, _)| *k) != Some(key) {
                let (embedding, scale) = self.encode(page)?;
                self.embedding = Some((key, embedding, scale));
            }
            let (_, embedding, scale) = self.embedding.as_ref().expect("encoded above");
            let (embedding, scale) = (embedding.clone(), *scale);
            let mut mask = self.decode(page, &embedding, scale, prompts)?;
            let wanted = prompts.iter().filter(|p| p.include);
            if wanted.clone().count() > 1 {
                // Clicks on things that lie apart make the model take in all that is between.
                let mut each = vec![false; mask.len()];
                for one in wanted {
                    let alone: Vec<Prompt> = std::iter::once(one)
                        .chain(prompts.iter().filter(|p| !p.include))
                        .copied()
                        .collect();
                    let part = self.decode(page, &embedding, scale, &alone)?;
                    each.iter_mut().zip(part).for_each(|(all, one)| *all |= one);
                }
                if took_too_much(&mask, &each) {
                    mask = each;
                }
            }
            // With more clicks the reader knows what they want.
            if prompts.len() == 1 && is_background(&mask, page.width() as usize) {
                return Err(
                    "There is only background here. Click on a character or an object.".into(),
                );
            }
            cut_out(page, &mask)
        }

        fn encode(&mut self, page: &RgbaImage) -> Result<(Vec<f32>, f32), String> {
            let (w, h) = page.dimensions();
            let scale = SAM_SIDE as f32 / w.max(h) as f32;
            let (sw, sh) = (
                ((w as f32 * scale).round() as u32).max(1),
                ((h as f32 * scale).round() as u32).max(1),
            );
            let resized = crate::scale::resize(page, sw, sh, FilterType::Triangle);
            // The encoder normalises and pads itself; it takes HWC RGB in 0..255.
            let mut input = Vec::with_capacity((sw * sh * 3) as usize);
            for p in resized.pixels() {
                input.extend([f32::from(p.0[0]), f32::from(p.0[1]), f32::from(p.0[2])]);
            }
            let tensor =
                Tensor::from_array(([sh as usize, sw as usize, 3], input.into_boxed_slice()))
                    .map_err(|e| e.to_string())?;
            let session = load(&mut self.sessions, &models::MOBILE_SAM_ENCODER.path())?;
            let outputs = session
                .run(ort::inputs!["input_image" => tensor])
                .map_err(|e| format!("MobileSAM encoder failed: {e}"))?;
            let (_, embedding) = outputs["image_embeddings"]
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?;
            Ok((embedding.to_vec(), scale))
        }

        fn decode(
            &mut self,
            page: &RgbaImage,
            embedding: &[f32],
            scale: f32,
            prompts: &[Prompt],
        ) -> Result<Vec<bool>, String> {
            let (w, h) = page.dimensions();
            // SAM's ONNX decoder expects a padding point labelled -1 after the real points.
            let mut coords = Vec::with_capacity((prompts.len() + 1) * 2);
            let mut labels = Vec::with_capacity(prompts.len() + 1);
            for p in prompts {
                coords.extend([p.x * w as f32 * scale, p.y * h as f32 * scale]);
                labels.push(if p.include { 1.0f32 } else { 0.0 });
            }
            coords.extend([0.0, 0.0]);
            labels.push(-1.0);
            let n = labels.len();
            let tensor = |shape: Vec<usize>, data: Vec<f32>| {
                Tensor::from_array((shape, data.into_boxed_slice())).map_err(|e| e.to_string())
            };
            let inputs = ort::inputs![
                "image_embeddings" => tensor(EMBEDDING_SHAPE.to_vec(), embedding.to_vec())?,
                "point_coords" => tensor(vec![1, n, 2], coords)?,
                "point_labels" => tensor(vec![1, n], labels)?,
                "mask_input" => tensor(vec![1, 1, 256, 256], vec![0.0; 256 * 256])?,
                "has_mask_input" => tensor(vec![1], vec![0.0])?,
                "orig_im_size" => tensor(vec![2], vec![h as f32, w as f32])?,
            ];
            let session = load(&mut self.sessions, &models::MOBILE_SAM_DECODER.path())?;
            let outputs = session
                .run(inputs)
                .map_err(|e| format!("MobileSAM decoder failed: {e}"))?;
            let (_, masks) = outputs["masks"]
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?;
            let plane = (w * h) as usize;
            if masks.len() < plane {
                return Err("MobileSAM returned a mask of the wrong size".into());
            }
            Ok(masks[..plane].iter().map(|&logit| logit > 0.0).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_out_crops_to_the_mask() {
        let page = RgbaImage::from_pixel(10, 8, image::Rgba([10, 20, 30, 255]));
        let mut mask = vec![false; 80];
        for y in 2..5 {
            for x in 3..7 {
                mask[y * 10 + x] = true;
            }
        }
        let cut = cut_out(&page, &mask).unwrap();
        assert_eq!(cut.image.dimensions(), (4, 3));
        assert!((cut.rect.x0 - 0.3).abs() < 1e-6 && (cut.rect.y1 - 5.0 / 8.0).abs() < 1e-6);
        // Inside stays opaque, the rim is softened.
        assert_eq!(cut.image.get_pixel(1, 1).0[3], 255);
        assert_eq!(cut.image.get_pixel(0, 0).0[3], 127);
    }

    #[test]
    fn paper_and_whole_pages_are_no_objects() {
        let page = |object: &dyn Fn(usize, usize) -> bool| -> Vec<bool> {
            (0..100 * 150).map(|i| object(i % 100, i / 100)).collect()
        };
        // The gutter around four panels.
        let near = |v: usize, side: usize| v < 4 || v + 4 >= side || v.abs_diff(side / 2) < 3;
        let gutter = page(&|x, y| near(x, 100) || near(y, 150));
        assert!(is_background(&gutter, 100));
        assert!(is_background(&page(&|_, _| true), 100));
        // A tall figure and a wide balloon are objects.
        assert!(!is_background(&page(&|x, _| (30..60).contains(&x)), 100));
        assert!(!is_background(&page(&|_, y| y < 40), 100));
        assert!(!is_background(&page(&|_, _| false), 100));
    }

    #[test]
    fn clicks_on_things_apart_do_not_take_what_is_between() {
        let mask = |n: usize| (0..100).map(|i| i < n).collect::<Vec<_>>();
        assert!(took_too_much(&mask(80), &mask(20)));
        assert!(!took_too_much(&mask(25), &mask(20)));
        assert!(!took_too_much(&mask(80), &mask(0)));
    }

    #[test]
    fn loose_dots_are_left_out_and_parts_stay() {
        let mut mask = vec![false; 100 * 100];
        let mut fill = |from: usize, to: usize, rows: std::ops::Range<usize>| {
            rows.for_each(|y| mask[y * 100 + from..y * 100 + to].fill(true));
        };
        fill(0, 50, 0..50);
        fill(60, 75, 60..70);
        fill(90, 92, 90..92);
        assert!(drop_islands(&mut mask, 100, 0.004));
        assert!(mask[0] && mask[65 * 100 + 65] && !mask[90 * 100 + 90]);
        assert!(!drop_islands(&mut mask, 100, 0.004));
        assert!(drop_islands(&mut mask, 100, 1.0) && !mask[65 * 100 + 65]);
    }

    #[test]
    fn empty_mask_is_an_error() {
        let page = RgbaImage::new(4, 4);
        assert!(cut_out(&page, &[false; 16]).is_err());
    }

    /// `PANELTRAIL_TEST_COMIC=... cargo test extract_on_real_comic -- --ignored --nocapture`
    #[cfg(feature = "onnx")]
    #[test]
    #[ignore]
    fn extract_on_real_comic() {
        let Ok(comic) = std::env::var("PANELTRAIL_TEST_COMIC") else {
            return;
        };
        let archive = crate::archive::ComicArchive::open(std::path::Path::new(&comic)).unwrap();
        let page = archive.load_page(0).unwrap();
        let mut segmenter = Segmenter::default();
        let out = std::env::temp_dir().join("paneltrail_cutouts");
        std::fs::create_dir_all(&out).unwrap();
        for (i, (x, y)) in [(0.5f32, 0.35f32), (0.12, 0.2), (0.75, 0.25)]
            .into_iter()
            .enumerate()
        {
            let started = std::time::Instant::now();
            let cut = segmenter
                .segment(
                    (crate::analysis::Generation::default(), 0),
                    &page,
                    &[Prompt {
                        x,
                        y,
                        include: true,
                    }],
                )
                .unwrap();
            let path = out.join(format!("cutout_{i}.png"));
            cut.image.save(&path).unwrap();
            println!(
                "{:?} -> {:?} {:?} in {:?}",
                (x, y),
                cut.image.dimensions(),
                path,
                started.elapsed()
            );
        }
    }
}
