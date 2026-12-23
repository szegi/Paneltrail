//! Offline balloon reader for Japanese manga: an RT-DETRv2 balloon/text detector
//! (`ogkalu/comic-text-and-bubble-detector`) finds the text, and Manga OCR
//! (a ViT encoder + BERT-style decoder) transcribes each block. No network, no key;
//! the text then goes to whichever translation engine is selected.

use super::TranslatedBubble;
use crate::geometry::{self, NormRect};
use crate::models;
use crate::panels::onnx::{channel_planes, load};
use image::imageops::{self, FilterType};
use image::{DynamicImage, RgbaImage};
use ort::session::Session;
use ort::value::Tensor;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

const DETECTOR_SIDE: u32 = 640;
const DETECTOR_CONFIDENCE: f32 = 0.4;
const CLASS_BUBBLE: i64 = 0;
const CLASS_TEXT_IN_BUBBLE: i64 = 1;
const CLASS_TEXT_FREE: i64 = 2;

const OCR_SIDE: u32 = 224;
const OCR_START: i64 = 2;
const OCR_END: i64 = 3;
const OCR_SPECIAL_TOKENS: i64 = 5;
const OCR_MAX_TOKENS: usize = 300;
pub(super) const CROP_PADDING: f32 = 0.004;

struct Models {
    sessions: HashMap<PathBuf, Session>,
    vocab: Vec<String>,
}

fn models() -> &'static Mutex<Option<Models>> {
    static MODELS: OnceLock<Mutex<Option<Models>>> = OnceLock::new();
    MODELS.get_or_init(|| Mutex::new(None))
}

pub fn is_installed() -> bool {
    models::LOCAL_MANGA_READER.iter().all(|p| p.is_installed())
}

/// Finds and transcribes the text on a page; translations are left empty.
pub fn read_page(page: &RgbaImage, rtl: bool) -> Result<Vec<TranslatedBubble>, String> {
    if !is_installed() {
        return Err(format!(
            "The offline reader's Japanese model is not downloaded yet ({} MB). Download it in Settings.",
            models::total_megabytes(&models::LOCAL_MANGA_READER)
        ));
    }
    let mut guard = models()
        .lock()
        .map_err(|_| "offline reader crashed".to_string())?;
    if guard.is_none() {
        let vocab = std::fs::read_to_string(models::MANGA_OCR_VOCAB.path())
            .map_err(|e| format!("Cannot read the Manga OCR vocabulary: {e}"))?
            .lines()
            .map(str::to_string)
            .collect();
        *guard = Some(Models {
            sessions: HashMap::new(),
            vocab,
        });
    }
    let state = guard.as_mut().expect("initialised above");

    let detections = detect_text(
        load(&mut state.sessions, &models::COMIC_TEXT_DETECTOR.path())?,
        page,
    )?;
    let blocks = group_blocks(&detections, rtl);

    let mut bubbles = Vec::with_capacity(blocks.len());
    for block in blocks {
        let mut text = String::new();
        for region in &block.texts {
            let crop = crop(page, region.inflate(CROP_PADDING).clamped());
            let encoder = load(&mut state.sessions, &models::MANGA_OCR_ENCODER.path())?;
            let hidden = encode(encoder, &crop)?;
            let decoder = load(&mut state.sessions, &models::MANGA_OCR_DECODER.path())?;
            text.push_str(&decode(decoder, &hidden, &state.vocab)?);
        }
        if !text.is_empty() {
            bubbles.push(TranslatedBubble {
                rect: block.rect,
                original: text,
                translation: String::new(),
            });
        }
    }
    Ok(bubbles)
}

/// Where the speech balloons on a page are.
pub fn find_balloons(
    sessions: &mut HashMap<PathBuf, Session>,
    page: &RgbaImage,
) -> Result<Vec<NormRect>, String> {
    let session = load(sessions, &models::COMIC_TEXT_DETECTOR.path())?;
    let found: Vec<NormRect> = detect_text(session, page)?
        .into_iter()
        .filter(|d| d.class == CLASS_BUBBLE)
        .map(|d| d.rect)
        .collect();
    // Joined balloons are sometimes found both together and one by one.
    let whole = |part: &&NormRect| !found.iter().any(|other| mostly_inside(part, other));
    Ok(found.iter().filter(whole).copied().collect())
}

pub(super) struct Detection {
    rect: NormRect,
    class: i64,
}

/// RT-DETRv2 deploy export: stretched RGB/255 plus the original size; boxes come back in page pixels.
pub(super) fn detect_text(
    session: &mut Session,
    page: &RgbaImage,
) -> Result<Vec<Detection>, String> {
    let (w, h) = page.dimensions();
    let stretched = crate::scale::resize(page, DETECTOR_SIDE, DETECTOR_SIDE, FilterType::Triangle);
    let side = DETECTOR_SIDE as usize;
    let images = Tensor::from_array((
        [1usize, 3, side, side],
        channel_planes(&stretched, [0.0; 3], [1.0; 3]).into_boxed_slice(),
    ))
    .map_err(|e| e.to_string())?;
    let sizes = Tensor::from_array((
        [1usize, 2],
        vec![i64::from(w), i64::from(h)].into_boxed_slice(),
    ))
    .map_err(|e| e.to_string())?;
    let outputs = session
        .run(ort::inputs!["images" => images, "orig_target_sizes" => sizes])
        .map_err(|e| format!("balloon detector failed: {e}"))?;
    let (_, labels) = outputs["labels"]
        .try_extract_tensor::<i64>()
        .map_err(|e| e.to_string())?;
    let (_, boxes) = outputs["boxes"]
        .try_extract_tensor::<f32>()
        .map_err(|e| e.to_string())?;
    let (_, scores) = outputs["scores"]
        .try_extract_tensor::<f32>()
        .map_err(|e| e.to_string())?;
    let (w, h) = (w as f32, h as f32);
    let mut by_class: HashMap<i64, Vec<(NormRect, f32)>> = HashMap::new();
    for (i, (&class, &score)) in labels.iter().zip(scores.iter()).enumerate() {
        if score < DETECTOR_CONFIDENCE {
            continue;
        }
        let b = &boxes[i * 4..i * 4 + 4];
        let rect = NormRect::new(b[0] / w, b[1] / h, b[2] / w, b[3] / h).clamped();
        by_class.entry(class).or_default().push((rect, score));
    }
    Ok(by_class
        .into_iter()
        .flat_map(|(class, scored)| {
            geometry::non_max_suppression(scored, 0.5)
                .into_iter()
                .map(move |rect| Detection { rect, class })
        })
        .collect())
}

/// A balloon (or free-standing caption) and the text regions to read inside it, in reading order.
pub(super) struct Block {
    pub rect: NormRect,
    pub texts: Vec<NormRect>,
}

/// Whether most of `part` lies within the larger `whole`.
fn mostly_inside(part: &NormRect, whole: &NormRect) -> bool {
    part.area() < whole.area() && part.intersection_area(whole) > part.area() * 0.7
}

pub(super) fn group_blocks(detections: &[Detection], rtl: bool) -> Vec<Block> {
    let bubbles: Vec<NormRect> = detections
        .iter()
        .filter(|d| d.class == CLASS_BUBBLE)
        .map(|d| d.rect)
        .collect();
    let mut blocks: Vec<Block> = bubbles
        .iter()
        .map(|&rect| Block {
            rect,
            texts: Vec::new(),
        })
        .collect();
    let texts: Vec<&Detection> = detections
        .iter()
        .filter(|d| d.class == CLASS_TEXT_IN_BUBBLE || d.class == CLASS_TEXT_FREE)
        .collect();
    for text in &texts {
        if texts.iter().any(|t| mostly_inside(&text.rect, &t.rect)) {
            continue; // Read as part of the larger one.
        }
        let (cx, cy) = text.rect.center();
        let host = blocks
            .iter_mut()
            .filter(|b| b.rect.contains_point(cx, cy))
            .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()));
        match host {
            Some(block) => block.texts.push(text.rect),
            None => blocks.push(Block {
                rect: text.rect,
                texts: vec![text.rect],
            }),
        }
    }
    // Joined balloons are found both whole and in part; keep the one with the text.
    let read: Vec<NormRect> = blocks
        .iter()
        .filter(|b| !b.texts.is_empty())
        .map(|b| b.rect)
        .collect();
    blocks.retain(|b| !b.texts.is_empty() || !read.iter().any(|r| mostly_inside(&b.rect, r)));
    for block in &mut blocks {
        if block.texts.is_empty() {
            // A balloon whose text the detector missed: read the balloon itself.
            block.texts.push(block.rect);
        }
        // Vertical Japanese columns run right to left; horizontal lines top to bottom.
        block.texts.sort_by(|a, b| {
            if rtl {
                b.center().0.total_cmp(&a.center().0)
            } else {
                a.center().1.total_cmp(&b.center().1)
            }
        });
    }
    let order = geometry::reading_order(&blocks.iter().map(|b| b.rect).collect::<Vec<_>>(), rtl);
    let mut ordered = Vec::with_capacity(blocks.len());
    for rect in order {
        if let Some(i) = blocks.iter().position(|b| b.rect == rect) {
            ordered.push(blocks.swap_remove(i));
        }
    }
    ordered.extend(blocks);
    ordered
}

pub(super) fn crop(page: &RgbaImage, rect: NormRect) -> RgbaImage {
    let (w, h) = (page.width() as f32, page.height() as f32);
    let x = (rect.x0 * w) as u32;
    let y = (rect.y0 * h) as u32;
    let cw = ((rect.width() * w) as u32)
        .max(1)
        .min(page.width() - x.min(page.width() - 1));
    let ch = ((rect.height() * h) as u32)
        .max(1)
        .min(page.height() - y.min(page.height() - 1));
    imageops::crop_imm(page, x, y, cw, ch).to_image()
}

/// Manga OCR preprocessing: grayscale, back to RGB, 224x224, normalised to [-1, 1].
fn encode(session: &mut Session, crop: &RgbaImage) -> Result<(Vec<usize>, Vec<f32>), String> {
    let gray = DynamicImage::ImageRgba8(crop.clone())
        .grayscale()
        .to_rgba8();
    let resized = crate::scale::resize(&gray, OCR_SIDE, OCR_SIDE, FilterType::Triangle);
    let side = OCR_SIDE as usize;
    let input = Tensor::from_array((
        [1usize, 3, side, side],
        channel_planes(&resized, [0.5; 3], [0.5; 3]).into_boxed_slice(),
    ))
    .map_err(|e| e.to_string())?;
    let outputs = session
        .run(ort::inputs!["pixel_values" => input])
        .map_err(|e| format!("Manga OCR encoder failed: {e}"))?;
    let (shape, hidden) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|e| e.to_string())?;
    Ok((shape.iter().map(|&d| d as usize).collect(), hidden.to_vec()))
}

/// Greedy decoding (what Manga OCR does by default).
fn decode(
    session: &mut Session,
    (shape, hidden): &(Vec<usize>, Vec<f32>),
    vocab: &[String],
) -> Result<String, String> {
    let mut ids = vec![OCR_START];
    while ids.len() < OCR_MAX_TOKENS {
        let input_ids = Tensor::from_array(([1usize, ids.len()], ids.clone().into_boxed_slice()))
            .map_err(|e| e.to_string())?;
        let states = Tensor::from_array((shape.clone(), hidden.clone().into_boxed_slice()))
            .map_err(|e| e.to_string())?;
        let outputs = session
            .run(ort::inputs!["input_ids" => input_ids, "encoder_hidden_states" => states])
            .map_err(|e| format!("Manga OCR decoder failed: {e}"))?;
        let (logit_shape, logits) = outputs["logits"]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        let vocab_size = *logit_shape.last().unwrap_or(&1) as usize;
        let last = &logits[logits.len() - vocab_size..];
        let next = last
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map_or(OCR_END, |(i, _)| i as i64);
        if next == OCR_END {
            break;
        }
        ids.push(next);
    }
    Ok(detokenize(&ids, vocab))
}

/// Joins the characters like Manga OCR's post-processing: no spaces, ellipses as dots.
fn detokenize(ids: &[i64], vocab: &[String]) -> String {
    let text: String = ids
        .iter()
        .filter(|&&id| id >= OCR_SPECIAL_TOKENS)
        .filter_map(|&id| vocab.get(id as usize))
        .map(|token| token.trim_start_matches("##"))
        .collect();
    text.split_whitespace()
        .collect::<String>()
        .replace('…', "...")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detokenize_skips_special_tokens() {
        let vocab: Vec<String> = [
            "[PAD]", "[UNK]", "[CLS]", "[SEP]", "[MASK]", "な", "##に", "…",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(detokenize(&[2, 5, 6, 7, 3], &vocab), "なに...");
    }

    #[test]
    fn rtl_blocks_read_right_column_first() {
        let detections = vec![
            Detection {
                rect: NormRect::new(0.5, 0.1, 0.9, 0.5),
                class: CLASS_BUBBLE,
            },
            Detection {
                rect: NormRect::new(0.55, 0.15, 0.65, 0.45),
                class: CLASS_TEXT_IN_BUBBLE,
            },
            Detection {
                rect: NormRect::new(0.7, 0.15, 0.8, 0.45),
                class: CLASS_TEXT_IN_BUBBLE,
            },
            Detection {
                rect: NormRect::new(0.05, 0.6, 0.2, 0.8),
                class: CLASS_TEXT_FREE,
            },
        ];
        let blocks = group_blocks(&detections, true);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].texts.len(), 2);
        assert!(blocks[0].texts[0].x0 > blocks[0].texts[1].x0);
    }

    /// `PANELTRAIL_TEST_JP_PAGE=page.png cargo test offline_reader_on_page -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn offline_reader_on_page() {
        let Ok(path) = std::env::var("PANELTRAIL_TEST_JP_PAGE") else {
            return;
        };
        let page = image::open(path).unwrap().to_rgba8();
        let started = std::time::Instant::now();
        for bubble in read_page(&page, true).unwrap() {
            println!("{:?} {}", bubble.rect, bubble.original);
        }
        println!("read in {:?}", started.elapsed());
        let detected = crate::translate::read_offline(&page, true, None).unwrap();
        for bubble in detected {
            println!("language detected: {}", bubble.original);
        }
    }
}
