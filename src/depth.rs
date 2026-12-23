//! Depth of the drawn scene, for the parallax effect: Depth Anything V2 Small guesses what is
//! near and what is far, panel by panel, because every panel is a scene of its own.
#![cfg_attr(not(feature = "onnx"), allow(dead_code))]

use crate::geometry::NormRect;
#[cfg(feature = "onnx")]
pub use model::Model;

/// Long side of the map; the model sees no finer detail than this anyway.
const MAP_SIDE: f32 = 1024.0;
/// Width of the strip along a panel's border where movement dies down, as a share of the page's
/// shorter side. Wider than any shift, so frames and gutters stay still and nothing folds over.
const BORDER: f32 = 0.025;
/// Panels are found with some gutter around them, so this much along the border does not move
/// at all; it keeps the drawn frame straight.
const FRAME: f32 = 0.012;

/// Half the width of a drawn outline, in pixels of the model's answer.
const OUTLINE: usize = 2;

/// What is near and what may move, for one page.
#[derive(Clone)]
pub struct DepthMap {
    pub width: usize,
    pub height: usize,
    /// 0 is far, 255 near.
    pub near: Vec<u8>,
    /// 0 stays where it is, 255 moves freely.
    pub loose: Vec<u8>,
}

impl DepthMap {
    /// A map for a page of this size where nothing moves.
    fn still(page: (u32, u32)) -> Self {
        let scale = (MAP_SIDE / page.0.max(page.1) as f32).min(1.0);
        let side = |v: u32| ((v as f32 * scale).round() as usize).max(1);
        let (width, height) = (side(page.0), side(page.1));
        Self {
            width,
            height,
            near: vec![128; width * height],
            loose: vec![0; width * height],
        }
    }

    /// The map as a texture: red is nearness, green is how freely things move.
    pub fn image(&self) -> egui::ColorImage {
        let pixels = self.near.iter().zip(&self.loose);
        egui::ColorImage::new(
            [self.width, self.height],
            pixels
                .map(|(&near, &loose)| egui::Color32::from_rgb(near, loose, 0))
                .collect(),
        )
    }

    /// Lets the inside of the panels move and holds everything near a border, also the border
    /// of a panel that lies on top of another.
    fn loosen(&mut self, panels: &[NormRect]) {
        let (w, h) = (self.width as f32, self.height as f32);
        let (frame, strip) = (FRAME * w.min(h), BORDER * w.min(h));
        for y in 0..self.height {
            for x in 0..self.width {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let mut room = f32::MAX;
                let mut inside_any = false;
                for panel in panels {
                    let left = px - panel.x0 * w;
                    let right = panel.x1 * w - px;
                    let top = py - panel.y0 * h;
                    let bottom = panel.y1 * h - py;
                    let inside = left.min(right).min(top).min(bottom);
                    if inside >= 0.0 {
                        inside_any = true;
                        room = room.min(inside);
                    } else {
                        let dx = (-left).max(-right).max(0.0);
                        let dy = (-top).max(-bottom).max(0.0);
                        room = room.min(dx.hypot(dy));
                    }
                }
                let t = if inside_any {
                    ((room - frame) / strip).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                self.loose[y * self.width + x] = (t * 255.0) as u8;
            }
        }
    }
}

/// Scales depths so that the nearest and the farthest part of a scene use the whole range,
/// leaving out stray values at both ends.
fn spread(depths: &[f32]) -> Vec<f32> {
    /// Scenes with less depth than this, compared with their distance, are kept flatter.
    const FLAT: f32 = 0.25;
    let mut sorted = depths.to_vec();
    sorted.sort_unstable_by(f32::total_cmp);
    let at = |share: f32| sorted[((sorted.len() - 1) as f32 * share).round() as usize];
    let (far, near) = (at(0.02), at(0.98));
    let range = (near - far).max(1e-6);
    let contrast = (range / (FLAT * near.abs().max(1e-6))).min(1.0);
    depths
        .iter()
        .map(|d| 0.5 + (((d - far) / range).clamp(0.0, 1.0) - 0.5) * contrast)
        .collect()
}

/// Grows near things a little, so that outlines move together with what they outline.
fn grown(depths: &[f32], width: usize) -> Vec<f32> {
    let height = depths.len() / width;
    let mut result = Vec::with_capacity(depths.len());
    for y in 0..height {
        for x in 0..width {
            let mut most = f32::MIN;
            for ny in y.saturating_sub(OUTLINE)..=(y + OUTLINE).min(height - 1) {
                for nx in x.saturating_sub(OUTLINE)..=(x + OUTLINE).min(width - 1) {
                    most = most.max(depths[ny * width + nx]);
                }
            }
            result.push(most);
        }
    }
    result
}

#[cfg(feature = "onnx")]
mod model {
    use super::{DepthMap, grown, spread};
    use crate::geometry::NormRect;
    use crate::models;
    use crate::panels::onnx::{IMAGENET_MEAN, IMAGENET_STD, channel_planes, load};
    use image::RgbaImage;
    use image::imageops::{self, FilterType};
    use ort::session::Session;
    use ort::value::Tensor;
    use std::collections::HashMap;
    use std::path::PathBuf;

    /// The model works on patches of this size.
    const PATCH: f32 = 14.0;
    /// About how many pixels of a panel it gets to see (it was trained on 518 x 518).
    const PIXELS: f32 = 400.0 * 400.0;
    /// Panels smaller than this share of the page stay flat.
    const SMALLEST: f32 = 0.01;

    #[derive(Default)]
    pub struct Model {
        sessions: HashMap<PathBuf, Session>,
    }

    impl Model {
        pub fn measure(
            &mut self,
            page: &RgbaImage,
            panels: &[NormRect],
        ) -> Result<DepthMap, String> {
            let mut map = DepthMap::still(page.dimensions());
            let mut panels: Vec<NormRect> = panels
                .iter()
                .filter(|p| p.area() >= SMALLEST)
                .copied()
                .collect();
            // Small panels may lie on top of big ones.
            panels.sort_by(|a, b| b.area().total_cmp(&a.area()));
            for panel in &panels {
                self.add_panel(page, panel, &mut map)?;
            }
            map.loosen(&panels);
            Ok(map)
        }

        fn add_panel(
            &mut self,
            page: &RgbaImage,
            panel: &NormRect,
            map: &mut DepthMap,
        ) -> Result<(), String> {
            let (pw, ph) = (page.width() as f32, page.height() as f32);
            let x = ((panel.x0 * pw) as u32).min(page.width() - 1);
            let y = ((panel.y0 * ph) as u32).min(page.height() - 1);
            let w = ((panel.width() * pw) as u32).clamp(1, page.width() - x);
            let h = ((panel.height() * ph) as u32).clamp(1, page.height() - y);
            let scale = (PIXELS / (w as f32 * h as f32)).sqrt();
            let side =
                |v: u32| ((v as f32 * scale / PATCH).round().clamp(4.0, 74.0) * PATCH) as u32;
            let (iw, ih) = (side(w), side(h));
            let crop = imageops::crop_imm(page, x, y, w, h).to_image();
            let small = crate::scale::resize(&crop, iw, ih, FilterType::Triangle);
            let input = channel_planes(&small, IMAGENET_MEAN, IMAGENET_STD);
            let shape = [1, 3, ih as usize, iw as usize];
            let tensor =
                Tensor::from_array((shape, input.into_boxed_slice())).map_err(|e| e.to_string())?;
            let session = load(&mut self.sessions, &models::DEPTH_ANYTHING.path())?;
            let outputs = session
                .run(ort::inputs!["pixel_values" => tensor])
                .map_err(|e| format!("Depth Anything failed: {e}"))?;
            let (shape, depths) = outputs["predicted_depth"]
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?;
            let dims: Vec<usize> = shape.iter().map(|d| *d as usize).collect();
            let &[.., oh, ow] = dims.as_slice() else {
                return Err("Depth Anything gave an unexpected answer".into());
            };
            if ow == 0 || oh == 0 || depths.len() != ow * oh {
                return Err("Depth Anything gave an unexpected answer".into());
            }
            let depths = grown(&spread(depths), ow);
            let at = |x: usize, y: usize| depths[y.min(oh - 1) * ow + x.min(ow - 1)];

            let (mw, mh) = (map.width as f32, map.height as f32);
            let columns =
                (panel.x0 * mw) as usize..((panel.x1 * mw).ceil() as usize).min(map.width);
            let rows = (panel.y0 * mh) as usize..((panel.y1 * mh).ceil() as usize).min(map.height);
            let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
            for my in rows {
                let v = ((my as f32 + 0.5) / mh - panel.y0) / panel.height() * oh as f32 - 0.5;
                let v = v.max(0.0);
                let (row, fy) = (v as usize, v.fract());
                for mx in columns.clone() {
                    let u = ((mx as f32 + 0.5) / mw - panel.x0) / panel.width() * ow as f32 - 0.5;
                    let u = u.max(0.0);
                    let (column, fx) = (u as usize, u.fract());
                    let near = mix(
                        mix(at(column, row), at(column + 1, row), fx),
                        mix(at(column, row + 1), at(column + 1, row + 1), fx),
                        fy,
                    );
                    map.near[my * map.width + mx] = (near * 255.0) as u8;
                }
            }
            Ok(())
        }
    }

    /// `PANELTRAIL_TEST_COMIC=... PANELTRAIL_MODELS_DIR=... cargo test depth_of_real_comic -- --ignored --nocapture`
    #[cfg(test)]
    #[test]
    #[ignore]
    fn depth_of_real_comic() {
        let Ok(comic) = std::env::var("PANELTRAIL_TEST_COMIC") else {
            return;
        };
        let archive = crate::archive::ComicArchive::open(std::path::Path::new(&comic)).unwrap();
        let mut detectors = crate::panels::PanelDetectors::new();
        let mut model = Model::default();
        let out = std::env::temp_dir().join("paneltrail_depth");
        std::fs::create_dir_all(&out).unwrap();
        for index in 0..6 {
            let Ok(page) = archive.load_page(index) else {
                break;
            };
            let kind = crate::panels::DetectorKind::Heuristic;
            let panels = detectors.detect(&page, kind, None).unwrap();
            let panels = crate::guided::stops(&panels, false);
            let started = std::time::Instant::now();
            let map = model.measure(&page, &panels).unwrap();
            println!(
                "page {index}: {} panels in {:?}",
                panels.len(),
                started.elapsed()
            );
            for (name, values) in [("near", &map.near), ("loose", &map.loose)] {
                image::GrayImage::from_raw(map.width as u32, map.height as u32, values.clone())
                    .unwrap()
                    .save(out.join(format!("{index}_{name}.png")))
                    .unwrap();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borders_and_gutters_stay_still() {
        let mut map = DepthMap::still((1000, 1000));
        let big = NormRect::new(0.1, 0.1, 0.9, 0.9);
        let inset = NormRect::new(0.5, 0.5, 0.8, 0.8);
        map.loosen(&[big, inset]);
        let at = |x: f32, y: f32| {
            map.loose
                [(y * map.height as f32) as usize * map.width + (x * map.width as f32) as usize]
        };
        assert_eq!(at(0.05, 0.5), 0);
        assert!(at(0.11, 0.3) == 0);
        assert_eq!(at(0.3, 0.3), 255);
        // Around the inset's border the big panel holds still too.
        assert!(at(0.495, 0.6) == 0 && at(0.505, 0.6) == 0);
        assert_eq!(at(0.65, 0.65), 255);
    }

    #[test]
    fn depth_uses_the_whole_range_unless_the_scene_is_flat() {
        let deep = spread(&[1.0, 2.0, 3.0, 4.0]);
        assert!(deep[0] < 0.01 && deep[3] > 0.99);
        let flat = spread(&[4.0, 4.01, 4.02, 4.03]);
        assert!(flat.iter().all(|d| (d - 0.5).abs() < 0.05));
    }

    #[test]
    fn near_things_grow_over_their_outline() {
        let grown = grown(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0], 8);
        assert_eq!(grown, [0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0]);
    }
}
