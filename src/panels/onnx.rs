//! Runs the downloadable panel detectors with ONNX Runtime. The models differ in how the page goes
//! in (kept in shape with bars around it, or stretched) and in how the boxes come out; both follow
//! from the [`Architecture`].

use super::{Architecture, DetectorKind};
use crate::geometry::{self, NormRect};
use image::RgbaImage;
use image::imageops::{self, FilterType};
use ort::session::{Session, SessionOutputs};
use ort::value::Tensor;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The grey that YOLO models are trained to see around a page.
const BARS: f32 = 114.0 / 255.0;
/// Boxes that share this much are the same panel.
const SAME_PANEL: f32 = 0.5;

const CUSTOM_DEFAULT_SIDE: u32 = 640;
const CUSTOM_CONFIDENCE: f32 = 0.35;

pub const IMAGENET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];
pub const IMAGENET_STD: [f32; 3] = [0.229, 0.224, 0.225];

#[derive(Default)]
pub struct Sessions {
    loaded: HashMap<PathBuf, Session>,
}

impl Sessions {
    /// Runs a detector; `architecture` is `None` for a custom model, which is inspected instead.
    pub fn detect(
        &mut self,
        page: &RgbaImage,
        kind: DetectorKind,
        architecture: Option<Architecture>,
        path: &Path,
    ) -> Result<Vec<NormRect>, String> {
        let session = load(&mut self.loaded, path)?;
        let architecture = match architecture {
            Some(a) => a,
            None => custom_architecture(session),
        };
        run(session, page, architecture).map_err(|e| format!("{} failed: {e}", kind.label()))
    }
}

pub fn load<'a>(
    loaded: &'a mut HashMap<PathBuf, Session>,
    path: &Path,
) -> Result<&'a mut Session, String> {
    if !loaded.contains_key(path) {
        let session = Session::builder()
            .and_then(|mut b| b.commit_from_file(path))
            .map_err(|e| format!("Cannot load {}: {e}", path.display()))?;
        loaded.insert(path.to_path_buf(), session);
    }
    Ok(loaded.get_mut(path).expect("session just inserted"))
}

/// A custom YOLO: fixed input size if the graph declares one, and the output layout from its shape.
fn custom_architecture(session: &Session) -> Architecture {
    let dims = |shape: Option<Vec<i64>>| shape.unwrap_or_default();
    let input = dims(
        session
            .inputs()
            .first()
            .and_then(|i| i.dtype().tensor_shape().map(|s| s.to_vec())),
    );
    let side = input
        .get(2)
        .copied()
        .filter(|d| *d > 0)
        .map_or(CUSTOM_DEFAULT_SIDE, |d| d as u32);
    let output = dims(
        session
            .outputs()
            .first()
            .and_then(|o| o.dtype().tensor_shape().map(|s| s.to_vec())),
    );
    if output.last() == Some(&6) {
        Architecture::YoloEndToEnd {
            side,
            class: 0.0,
            confidence: CUSTOM_CONFIDENCE,
        }
    } else {
        Architecture::YoloAnchors {
            side,
            class: 0,
            confidence: CUSTOM_CONFIDENCE,
        }
    }
}

/// A page as a model wants it: square, colour by colour.
struct Input {
    side: u32,
    pixels: Vec<f32>,
    /// Width and height of the page in the square, as shares of it. The rest are bars.
    used: (f32, f32),
}

impl Input {
    fn stretched(page: &RgbaImage, side: u32, mean: [f32; 3], std: [f32; 3]) -> Self {
        let square = imageops::resize(page, side, side, FilterType::Triangle);
        Self {
            side,
            pixels: channel_planes(&square, mean, std),
            used: (1.0, 1.0),
        }
    }

    /// Keeps the page's shape and centres it between grey bars.
    fn with_bars(page: &RgbaImage, side: u32) -> Self {
        let (w, h) = (page.width() as f32, page.height() as f32);
        let long = w.max(h).max(1.0);
        let pixels_for =
            |length: f32| ((side as f32 * length / long).round() as u32).clamp(1, side);
        let (width, height) = (pixels_for(w), pixels_for(h));
        let small = imageops::resize(page, width, height, FilterType::Triangle);
        let (left, top) = ((side - width) / 2, (side - height) / 2);
        let plane = (side * side) as usize;
        let mut pixels = vec![BARS; 3 * plane];
        for (x, y, color) in small.enumerate_pixels() {
            let at = ((top + y) * side + left + x) as usize;
            for (channel, value) in color.0[..3].iter().enumerate() {
                pixels[channel * plane + at] = f32::from(*value) / 255.0;
            }
        }
        Self {
            side,
            pixels,
            used: (width as f32 / side as f32, height as f32 / side as f32),
        }
    }

    /// A box in shares of the square, given by its middle and size, on the page.
    fn on_page(&self, [x, y, w, h]: [f32; 4]) -> NormRect {
        // Measured from the middle, where square and page meet.
        let (x, w) = ((x - 0.5) / self.used.0 + 0.5, w / self.used.0);
        let (y, h) = ((y - 0.5) / self.used.1 + 0.5, h / self.used.1);
        NormRect::new(x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0).clamped()
    }
}

/// Finds the panels, with how sure the model is of each, and keeps one box per panel.
fn run(
    session: &mut Session,
    page: &RgbaImage,
    architecture: Architecture,
) -> Result<Vec<NormRect>, String> {
    let (input, confidence) = match architecture {
        Architecture::YoloAnchors {
            side, confidence, ..
        }
        | Architecture::YoloEndToEnd {
            side, confidence, ..
        } => (Input::with_bars(page, side), confidence),
        Architecture::HfRtDetr {
            side, confidence, ..
        } => (Input::stretched(page, side, [0.0; 3], [1.0; 3]), confidence),
        Architecture::RfDetr {
            side, confidence, ..
        } => (
            Input::stretched(page, side, IMAGENET_MEAN, IMAGENET_STD),
            confidence,
        ),
    };
    let side = input.side as usize;
    let tensor = Tensor::from_array(([1, 3, side, side], input.pixels.clone()))
        .map_err(|e| e.to_string())?;
    let outputs = session
        .run(ort::inputs![tensor])
        .map_err(|e| e.to_string())?;
    let panels = match architecture {
        Architecture::YoloAnchors { class, .. } => anchor_boxes(&outputs, side as f32, class),
        Architecture::YoloEndToEnd { class, .. } => finished_boxes(&outputs, side as f32, class),
        Architecture::HfRtDetr { class, .. } => {
            query_boxes(&outputs, "pred_boxes", "logits", class)
        }
        Architecture::RfDetr { logit, .. } => query_boxes(&outputs, "dets", "labels", logit),
    }?;
    let sure = panels
        .into_iter()
        .filter(|(_, score)| *score >= confidence)
        .map(|(place, score)| (input.on_page(place), score))
        .collect();
    Ok(geometry::non_max_suppression(sure, SAME_PANEL))
}

/// Middle and size of a box in shares of the model's square, and how sure the model is.
type Scored = ([f32; 4], f32);

fn floats<'a>(
    outputs: &'a SessionOutputs<'_>,
    name: Option<&str>,
) -> Result<(Vec<usize>, &'a [f32]), String> {
    let value = match name {
        Some(name) => outputs.get(name).ok_or(format!("no output {name}"))?,
        None => &outputs[0],
    };
    let (shape, data) = value
        .try_extract_tensor::<f32>()
        .map_err(|e| e.to_string())?;
    Ok((shape.iter().map(|d| *d as usize).collect(), data))
}

/// YOLOv8 to v13: a table with a column per candidate; its rows are x, y, width and height in
/// pixels, then a score per class.
fn anchor_boxes(
    outputs: &SessionOutputs<'_>,
    side: f32,
    class: usize,
) -> Result<Vec<Scored>, String> {
    let (shape, data) = floats(outputs, None)?;
    let [.., rows, columns] = shape[..] else {
        return Err("unexpected output".into());
    };
    if rows <= 4 + class || data.len() < rows * columns {
        return Err("the model has no such class".into());
    }
    let table: Vec<&[f32]> = data.chunks_exact(columns.max(1)).collect();
    Ok((0..columns)
        .map(|c| {
            let place = [0, 1, 2, 3].map(|row| table[row][c] / side);
            (place, table[4 + class][c])
        })
        .collect())
}

/// YOLOv10 and YOLO26: a row per box with two corners in pixels, the score and the class.
fn finished_boxes(
    outputs: &SessionOutputs<'_>,
    side: f32,
    class: f32,
) -> Result<Vec<Scored>, String> {
    let (_, data) = floats(outputs, None)?;
    let (rows, _) = data.as_chunks::<6>();
    Ok(rows
        .iter()
        .filter(|row| row[5] == class)
        .map(|&[left, top, right, bottom, score, _]| {
            let [l, t, r, b] = [left, top, right, bottom].map(|v| v / side);
            ([(l + r) / 2.0, (t + b) / 2.0, r - l, b - t], score)
        })
        .collect())
}

/// The DETR family: one output with a box per query, already in shares, and one with a raw score
/// per query and class.
fn query_boxes(
    outputs: &SessionOutputs<'_>,
    boxes: &str,
    scores: &str,
    class: usize,
) -> Result<Vec<Scored>, String> {
    let (_, boxes) = floats(outputs, Some(boxes))?;
    let (shape, scores) = floats(outputs, Some(scores))?;
    let classes = shape.last().copied().unwrap_or(0);
    if class >= classes {
        return Err("the model has no such class".into());
    }
    let (boxes, _) = boxes.as_chunks::<4>();
    Ok(boxes
        .iter()
        .zip(scores.chunks_exact(classes))
        .map(|(place, raw)| (*place, 1.0 / (1.0 + (-raw[class]).exp())))
        .collect())
}

/// An image colour by colour instead of pixel by pixel, each colour shifted and scaled.
pub fn channel_planes(image: &RgbaImage, mean: [f32; 3], std: [f32; 3]) -> Vec<f32> {
    (0..3)
        .flat_map(|c| {
            image
                .pixels()
                .map(move |p| (f32::from(p.0[c]) / 255.0 - mean[c]) / std[c])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_come_back_from_between_the_bars() {
        // Twice as high as wide: the page fills the middle half of the square.
        let page = RgbaImage::from_pixel(100, 200, image::Rgba([255, 0, 0, 255]));
        let input = Input::with_bars(&page, 64);
        assert_eq!(input.used, (0.5, 1.0));
        let row = 32 * 64;
        assert_eq!(input.pixels[row + 10], BARS);
        assert_eq!(input.pixels[row + 20], 1.0);
        let panel = input.on_page([0.375, 0.25, 0.25, 0.5]);
        assert_eq!(panel, NormRect::new(0.0, 0.0, 0.5, 0.5));
    }
}
