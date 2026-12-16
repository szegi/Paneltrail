//! Object extraction: click an object and get it cut out with a transparent background.
//!
//! MobileSAM (`Acly/MobileSAM`, MIT) segments whatever the clicks point at. The image
//! encoder runs once per page (about a second on CPU); every click after that only
//! runs the small mask decoder, so refining an object with more clicks is instant.

use crate::geometry::NormRect;
use image::RgbaImage;

/// One click: where (normalised page coordinates) and whether it is part of the object.
#[derive(Clone, Copy, Debug, PartialEq)]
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

/// Builds the cut-out from a mask (`true` = object) the size of the page.
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
pub fn cut_out(page: &RgbaImage, mask: &[bool]) -> Result<Cutout, String> {
    let (w, h) = page.dimensions();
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
            if mask[(y * w + x) as usize] {
                let mut p = *page.get_pixel(x, y);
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
                image.put_pixel(x - x0, y - y0, p);
            }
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
    use super::{Cutout, Prompt, cut_out};
    use crate::analysis::Generation;
    use crate::models;
    use crate::panels::onnx::load;
    use image::RgbaImage;
    use image::imageops::{self, FilterType};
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
            let mask = self.decode(page, &embedding, scale, prompts)?;
            cut_out(page, &mask)
        }

        fn encode(&mut self, page: &RgbaImage) -> Result<(Vec<f32>, f32), String> {
            let (w, h) = page.dimensions();
            let scale = SAM_SIDE as f32 / w.max(h) as f32;
            let (sw, sh) = (
                ((w as f32 * scale).round() as u32).max(1),
                ((h as f32 * scale).round() as u32).max(1),
            );
            let resized = imageops::resize(page, sw, sh, FilterType::Triangle);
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
