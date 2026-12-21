//! Supertonic 3 (Supertone, OpenRAIL-M): text to speech in 31 languages with four ONNX models,
//! no phonemes needed. After the MIT-licensed Rust example of the Supertonic repository: the
//! text becomes Unicode indices, a duration is predicted, noise is denoised in a few
//! flow-matching steps and a vocoder turns the result into 44.1 kHz sound.

use crate::models::ModelPack;
use ort::session::Session;
use ort::value::Tensor;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// Denoising steps: 8 in the example; fewer is faster and rougher.
const STEPS: usize = 8;
/// The example's pace, a little quicker than the model's own.
const BASE_SPEED: f32 = 1.05;
/// Silence between the parts of a long text, in seconds.
const PAUSE: f32 = 0.3;
const LONGEST_PART: usize = 300;

#[derive(Deserialize)]
struct Config {
    ae: AutoEncoder,
    ttl: TextToLatent,
}

#[derive(Deserialize)]
struct AutoEncoder {
    sample_rate: u32,
    base_chunk_size: usize,
}

#[derive(Deserialize)]
struct TextToLatent {
    chunk_compress_factor: usize,
    latent_dim: usize,
}

#[derive(Deserialize)]
struct StyleFile {
    style_ttl: StylePart,
    style_dp: StylePart,
}

#[derive(Deserialize)]
struct StylePart {
    data: Vec<Vec<Vec<f32>>>,
    dims: Vec<usize>,
}

struct Style {
    ttl: (Vec<usize>, Vec<f32>),
    dp: (Vec<usize>, Vec<f32>),
}

pub struct Model {
    config: Config,
    indexer: Vec<i64>,
    duration: Session,
    text_encoder: Session,
    estimator: Session,
    vocoder: Session,
    folder: PathBuf,
    /// The speaker whose style is loaded.
    style: Option<(String, Style)>,
    noise: Noise,
}

fn session(path: &Path) -> Result<Session, String> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let error = |e: String| format!("Cannot load {}: {e}", path.display());
    Session::builder()
        .map_err(|e| error(e.to_string()))?
        .with_intra_threads(threads)
        .map_err(|e| error(e.to_string()))?
        .commit_from_file(path)
        .map_err(|e| error(e.to_string()))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let text = std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    serde_json::from_slice(&text).map_err(|e| format!("Cannot read {}: {e}", path.display()))
}

fn tensor<T: ort::value::PrimitiveTensorElementType + std::fmt::Debug + Clone + 'static>(
    shape: &[usize],
    data: Vec<T>,
) -> Result<Tensor<T>, String> {
    Tensor::from_array((shape.to_vec(), data.into_boxed_slice())).map_err(|e| e.to_string())
}

impl Model {
    pub fn open(packs: &[ModelPack]) -> Result<Self, String> {
        let folder = packs[0]
            .path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        Ok(Self {
            config: read_json(&folder.join("tts.json"))?,
            indexer: read_json(&folder.join("unicode_indexer.json"))?,
            duration: session(&folder.join("duration_predictor.onnx"))?,
            text_encoder: session(&folder.join("text_encoder.onnx"))?,
            estimator: session(&folder.join("vector_estimator.onnx"))?,
            vocoder: session(&folder.join("vocoder.onnx"))?,
            folder,
            style: None,
            noise: Noise::new(),
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.config.ae.sample_rate
    }

    fn load_style(&mut self, speaker: &str) -> Result<(), String> {
        if self.style.as_ref().is_some_and(|(s, _)| s == speaker) {
            return Ok(());
        }
        let speaker = if super::SUPERTONIC_SPEAKERS.contains(&speaker) {
            speaker
        } else {
            "F1"
        };
        let file: StyleFile = read_json(&self.folder.join(format!("{speaker}.json")))?;
        let flat = |part: StylePart| {
            let data: Vec<f32> = part.data.into_iter().flatten().flatten().collect();
            (part.dims, data)
        };
        let style = Style {
            ttl: flat(file.style_ttl),
            dp: flat(file.style_dp),
        };
        self.style = Some((speaker.to_string(), style));
        Ok(())
    }

    /// The sound of `text` in `language`, by `speaker`.
    pub fn speak(
        &mut self,
        text: &str,
        language: &str,
        speaker: &str,
        speed: f32,
    ) -> Result<Vec<f32>, String> {
        self.load_style(speaker)?;
        let longest = if matches!(language, "ko" | "ja") {
            120
        } else {
            LONGEST_PART
        };
        let rate = self.sample_rate() as f32;
        let mut sound = Vec::new();
        for (i, part) in parts(text, longest).iter().enumerate() {
            if i > 0 {
                sound.extend(std::iter::repeat_n(0.0, (PAUSE * rate) as usize));
            }
            sound.extend(self.infer(part, language, speed * BASE_SPEED)?);
        }
        Ok(sound)
    }

    fn infer(&mut self, text: &str, language: &str, speed: f32) -> Result<Vec<f32>, String> {
        let ids: Vec<i64> = prepare(text, language)
            .chars()
            .map(|c| self.indexer.get(c as usize).copied().unwrap_or(-1))
            .collect();
        let length = ids.len();
        let (_, style) = self.style.as_ref().expect("loaded above");
        let failed = |what: &str, e: ort::Error| format!("Supertonic {what} failed: {e}");

        let outputs = self
            .duration
            .run(ort::inputs![
                "text_ids" => tensor(&[1, length], ids.clone())?,
                "style_dp" => tensor(&style.dp.0, style.dp.1.clone())?,
                "text_mask" => tensor(&[1, 1, length], vec![1f32; length])?,
            ])
            .map_err(|e| failed("duration", e))?;
        let (_, seconds) = outputs["duration"]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        let seconds = seconds[0] / speed;
        drop(outputs);

        let outputs = self
            .text_encoder
            .run(ort::inputs![
                "text_ids" => tensor(&[1, length], ids)?,
                "style_ttl" => tensor(&style.ttl.0, style.ttl.1.clone())?,
                "text_mask" => tensor(&[1, 1, length], vec![1f32; length])?,
            ])
            .map_err(|e| failed("text encoder", e))?;
        let (shape, embedding) = outputs["text_emb"]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        let embedding_shape: Vec<usize> = shape.iter().map(|&d| d as usize).collect();
        let embedding = embedding.to_vec();
        drop(outputs);

        let rate = self.config.ae.sample_rate as f32;
        let chunk = self.config.ae.base_chunk_size * self.config.ttl.chunk_compress_factor;
        let samples = (seconds * rate) as usize;
        let frames = samples.div_ceil(chunk).max(1);
        let depth = self.config.ttl.latent_dim * self.config.ttl.chunk_compress_factor;
        let mut latent: Vec<f32> = (0..depth * frames).map(|_| self.noise.normal()).collect();

        for step in 0..STEPS {
            let outputs = self
                .estimator
                .run(ort::inputs![
                    "noisy_latent" => tensor(&[1, depth, frames], latent)?,
                    "text_emb" => tensor(&embedding_shape, embedding.clone())?,
                    "style_ttl" => tensor(&style.ttl.0, style.ttl.1.clone())?,
                    "latent_mask" => tensor(&[1, 1, frames], vec![1f32; frames])?,
                    "text_mask" => tensor(&[1, 1, length], vec![1f32; length])?,
                    "current_step" => tensor(&[1], vec![step as f32])?,
                    "total_step" => tensor(&[1], vec![STEPS as f32])?,
                ])
                .map_err(|e| failed("denoising", e))?;
            let (_, denoised) = outputs["denoised_latent"]
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?;
            latent = denoised.to_vec();
        }

        let outputs = self
            .vocoder
            .run(ort::inputs!["latent" => tensor(&[1, depth, frames], latent)?])
            .map_err(|e| failed("vocoder", e))?;
        let (_, wave) = outputs["wav_tts"]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        Ok(wave[..samples.min(wave.len())].to_vec())
    }
}

/// Normal noise for the start of the denoising (xorshift and Box-Muller: no need for more).
struct Noise {
    state: u64,
    spare: Option<f32>,
}

impl Noise {
    fn new() -> Self {
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        Self {
            state: time | 1,
            spare: None,
        }
    }

    fn uniform(&mut self) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        ((self.state >> 40) as f32 + 0.5) / (1u64 << 24) as f32
    }

    fn normal(&mut self) -> f32 {
        if let Some(spare) = self.spare.take() {
            return spare;
        }
        let (u, v) = (self.uniform(), self.uniform());
        let radius = (-2.0 * u.ln()).sqrt();
        let angle = std::f32::consts::TAU * v;
        self.spare = Some(radius * angle.sin());
        radius * angle.cos()
    }
}

/// The text as the model was trained on it, wrapped in its language tags.
fn prepare(text: &str, language: &str) -> String {
    let text: String = text.nfkd().collect();
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '–' | '‑' | '—' => out.push('-'),
            '_' | '[' | ']' | '|' | '/' | '#' | '→' | '←' => out.push(' '),
            '\u{201C}' | '\u{201D}' | '„' => out.push('"'),
            '\u{2018}' | '\u{2019}' | '´' | '`' => out.push('\''),
            '♥' | '☆' | '♡' | '©' | '\\' => {}
            '@' => out.push_str(" at "),
            c if is_emoji(c) => {}
            c => out.push(c),
        }
    }
    let mut text = out.split_whitespace().collect::<Vec<_>>().join(" ");
    for mark in [",", ".", "!", "?", ";", ":", "'"] {
        text = text.replace(&format!(" {mark}"), mark);
    }
    while text.contains("\"\"") {
        text = text.replace("\"\"", "\"");
    }
    while text.contains("''") {
        text = text.replace("''", "'");
    }
    let ends = ".!?;:,'\"\u{201C}\u{201D}\u{2018}\u{2019})]}…。」』】〉》›»";
    if text.chars().last().is_some_and(|c| !ends.contains(c)) {
        text.push('.');
    }
    format!("<{language}>{text}</{language}>")
}

fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F600..=0x1F64F | 0x1F300..=0x1F5FF | 0x1F680..=0x1F6FF
        | 0x1F700..=0x1FAFF | 0x2600..=0x27BF | 0x1F1E6..=0x1F1FF)
}

/// A long text in parts of at most `longest` bytes, between sentences where it can be.
fn parts(text: &str, longest: usize) -> Vec<String> {
    let mut sentences = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        current.push(c);
        if matches!(c, '.' | '!' | '?' | '…') {
            sentences.push(std::mem::take(&mut current));
        }
    }
    sentences.push(current);
    let mut out = Vec::new();
    let mut part = String::new();
    let mut add = |piece: &str, part: &mut String| {
        if !part.is_empty() && part.len() + 1 + piece.len() > longest {
            out.push(std::mem::take(part));
        }
        if !part.is_empty() {
            part.push(' ');
        }
        part.push_str(piece);
    };
    for sentence in sentences.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if sentence.len() <= longest {
            add(sentence, &mut part);
        } else {
            // Too long for one part: by words.
            for word in sentence.split_whitespace() {
                add(word, &mut part);
            }
        }
    }
    if !part.is_empty() {
        out.push(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_tagged_and_ends_with_a_stop() {
        let expected: String = "Cześć, świecie.".nfkd().collect();
        assert_eq!(
            prepare("Cześć  , świecie", "pl"),
            format!("<pl>{expected}</pl>")
        );
        assert_eq!(prepare("„Hej!”", "pl"), "<pl>\"Hej!\"</pl>");
    }

    #[test]
    fn long_text_breaks_between_sentences() {
        let text = "Pierwsze zdanie. Drugie zdanie! Trzecie?";
        assert_eq!(
            parts(text, 300),
            ["Pierwsze zdanie. Drugie zdanie! Trzecie?"]
        );
        assert_eq!(
            parts(text, 20),
            ["Pierwsze zdanie.", "Drugie zdanie!", "Trzecie?"]
        );
        let words = "słowo ".repeat(100);
        assert!(parts(&words, 50).iter().all(|p| p.len() <= 50));
    }

    #[test]
    fn noise_is_about_normal() {
        let mut noise = Noise::new();
        let values: Vec<f32> = (0..20000).map(|_| noise.normal()).collect();
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        let var = values.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / values.len() as f32;
        assert!(mean.abs() < 0.05 && (var - 1.0).abs() < 0.1, "{mean} {var}");
    }
}
