//! MMS-TTS Polish (Meta's Massively Multilingual Speech, CC-BY-NC-4.0): a small VITS model that
//! reads letters directly, as a Transformers.js ONNX export. 16 kHz sound.

use crate::models::ModelPack;
use ort::session::Session;
use ort::value::Tensor;
use std::collections::HashMap;
use std::path::Path;

pub const SAMPLE_RATE: u32 = 16_000;
/// The model knows no punctuation: sentences are made one by one, with this much silence
/// between them, in seconds.
const PAUSE: f32 = 0.25;

pub struct Model {
    session: Session,
    letters: HashMap<char, i64>,
    with_mask: bool,
}

impl Model {
    pub fn open(packs: &[ModelPack]) -> Result<Self, String> {
        let folder = packs[0]
            .path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let vocab = folder.join("vocab.json");
        let vocab =
            std::fs::read(&vocab).map_err(|e| format!("Cannot read {}: {e}", vocab.display()))?;
        let letters: HashMap<String, i64> =
            serde_json::from_slice(&vocab).map_err(|e| format!("Cannot read vocab.json: {e}"))?;
        let letters = letters
            .into_iter()
            .filter_map(|(text, id)| {
                let mut chars = text.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Some((c, id)),
                    _ => None,
                }
            })
            .collect();
        let path = folder.join("model.onnx");
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
        let error = |e: String| format!("Cannot load {}: {e}", path.display());
        let session = Session::builder()
            .map_err(|e| error(e.to_string()))?
            .with_intra_threads(threads)
            .map_err(|e| error(e.to_string()))?
            .commit_from_file(&path)
            .map_err(|e| error(e.to_string()))?;
        let with_mask = session
            .inputs()
            .iter()
            .any(|i| i.name() == "attention_mask");
        Ok(Self {
            session,
            letters,
            with_mask,
        })
    }

    /// The letters the model knows, each after a blank, and a blank at the end.
    fn ids(&self, sentence: &str) -> Vec<i64> {
        let known: Vec<i64> = sentence
            .to_lowercase()
            .chars()
            .filter_map(|c| self.letters.get(&c).copied())
            .collect();
        let mut ids = vec![0; known.len() * 2 + 1];
        for (i, id) in known.into_iter().enumerate() {
            ids[i * 2 + 1] = id;
        }
        ids
    }

    pub fn speak(&mut self, text: &str) -> Result<Vec<f32>, String> {
        let mut sound = Vec::new();
        for sentence in sentences(text) {
            let ids = self.ids(&sentence);
            if ids.len() < 3 {
                continue; // Nothing the model can say.
            }
            if !sound.is_empty() {
                sound.extend(std::iter::repeat_n(
                    0.0,
                    (PAUSE * SAMPLE_RATE as f32) as usize,
                ));
            }
            sound.extend(self.infer(ids)?);
        }
        if sound.is_empty() {
            return Err("The balloon has no letters this voice can read.".into());
        }
        Ok(sound)
    }

    fn infer(&mut self, ids: Vec<i64>) -> Result<Vec<f32>, String> {
        let length = ids.len();
        let tensor = |data: Vec<i64>| {
            Tensor::from_array(([1usize, length], data.into_boxed_slice()))
                .map_err(|e| e.to_string())
        };
        let failed = |e: ort::Error| format!("MMS-TTS failed: {e}");
        let outputs = if self.with_mask {
            self.session.run(ort::inputs![
                "input_ids" => tensor(ids)?,
                "attention_mask" => tensor(vec![1; length])?,
            ])
        } else {
            self.session.run(ort::inputs!["input_ids" => tensor(ids)?])
        }
        .map_err(failed)?;
        let (_, wave) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        Ok(wave.to_vec())
    }
}

fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        current.push(c);
        if matches!(c, '.' | '!' | '?' | '…' | ';') {
            out.push(std::mem::take(&mut current));
        }
    }
    out.push(current);
    out.retain(|s| s.chars().any(char::is_alphanumeric));
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn splits_sentences() {
        assert_eq!(
            super::sentences("Hej! Co tu... robisz?"),
            ["Hej!", " Co tu.", " robisz?"]
        );
    }
}
