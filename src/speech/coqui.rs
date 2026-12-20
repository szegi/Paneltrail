//! Coqui VITS (Coqui, BSD-3-Clause): one model per language that reads letters directly, as
//! exported to ONNX by the sherpa-onnx project. The export notes in the model how its letters
//! are spaced out (`add_blank`, `blank_id`, `use_eos_bos`) and its sample rate.

use crate::models::ModelPack;
use ort::session::{Session, SessionInputValue};
use ort::value::Tensor;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;

/// Coqui's defaults for VITS: how varied the voice and the durations come out.
const NOISE: f32 = 0.667;
const DURATION_NOISE: f32 = 0.8;
/// The model's longest input in letters (with blanks), split at sentences before that.
const LONGEST_SENTENCE: usize = 250;
const PAUSE: f32 = 0.25;

pub struct Model {
    session: Session,
    letters: HashMap<char, i64>,
    blank: Option<i64>,
    ends: Option<(i64, i64)>,
    sample_rate: u32,
    /// `sid` and `langid`, when the model has them.
    extra_inputs: Vec<String>,
}

fn number(session: &Session, key: &str) -> Option<i64> {
    session.metadata().ok()?.custom(key)?.trim().parse().ok()
}

impl Model {
    pub fn open(packs: &[ModelPack]) -> Result<Self, String> {
        let folder = packs[0]
            .path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let path = folder.join("model.onnx");
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
        let error = |e: String| format!("Cannot load {}: {e}", path.display());
        let session = Session::builder()
            .map_err(|e| error(e.to_string()))?
            .with_intra_threads(threads)
            .map_err(|e| error(e.to_string()))?
            .commit_from_file(&path)
            .map_err(|e| error(e.to_string()))?;
        let tokens = folder.join("tokens.txt");
        let tokens = std::fs::read_to_string(&tokens)
            .map_err(|e| format!("Cannot read {}: {e}", tokens.display()))?;
        let letters = read_tokens(&tokens);
        let blank = (number(&session, "add_blank") == Some(1))
            .then(|| number(&session, "blank_id"))
            .flatten();
        let ends = (number(&session, "use_eos_bos") == Some(1))
            .then(|| Some((number(&session, "bos_id")?, number(&session, "eos_id")?)))
            .flatten();
        let sample_rate = number(&session, "sample_rate").map_or(22_050, |r| r as u32);
        let extra_inputs = session
            .inputs()
            .iter()
            .map(|i| i.name().to_string())
            .filter(|name| name == "sid" || name == "langid")
            .collect();
        Ok(Self {
            session,
            letters,
            blank,
            ends,
            sample_rate,
            extra_inputs,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn ids(&self, sentence: &str) -> Vec<i64> {
        let known: Vec<i64> = clean(sentence)
            .chars()
            .filter_map(|c| self.letters.get(&c).copied())
            .collect();
        let mut ids = match self.blank {
            Some(blank) => {
                let mut ids = vec![blank; known.len() * 2 + 1];
                for (i, id) in known.into_iter().enumerate() {
                    ids[i * 2 + 1] = id;
                }
                ids
            }
            None => known,
        };
        if let Some((bos, eos)) = self.ends {
            ids.insert(0, bos);
            ids.push(eos);
        }
        ids
    }

    pub fn speak(&mut self, text: &str, speed: f32) -> Result<Vec<f32>, String> {
        let mut sound = Vec::new();
        for sentence in sentences(text) {
            let sayable = |c: char| c.is_alphanumeric() && self.letters.contains_key(&c);
            if !clean(&sentence).chars().any(sayable) {
                continue;
            }
            let ids = self.ids(&sentence);
            if !sound.is_empty() {
                let pause = (PAUSE * self.sample_rate as f32) as usize;
                sound.extend(std::iter::repeat_n(0.0, pause));
            }
            sound.extend(self.infer(ids, speed)?);
        }
        if sound.is_empty() {
            return Err("The balloon has no letters this voice can read.".into());
        }
        Ok(sound)
    }

    fn infer(&mut self, ids: Vec<i64>, speed: f32) -> Result<Vec<f32>, String> {
        let length = ids.len();
        let e = |e: ort::Error| e.to_string();
        let input = Tensor::from_array(([1usize, length], ids.into_boxed_slice())).map_err(e)?;
        let lengths =
            Tensor::from_array(([1usize], vec![length as i64].into_boxed_slice())).map_err(e)?;
        let scales = vec![NOISE, 1.0 / speed.clamp(0.3, 3.0), DURATION_NOISE];
        let scales = Tensor::from_array(([3usize], scales.into_boxed_slice())).map_err(e)?;
        let failed = |e: ort::Error| format!("Coqui VITS failed: {e}");
        let mut inputs: Vec<(Cow<'static, str>, SessionInputValue<'static>)> = vec![
            ("input".into(), input.into()),
            ("input_lengths".into(), lengths.into()),
            ("scales".into(), scales.into()),
        ];
        // One speaker and one language: number 0 where the model asks for them.
        for name in &self.extra_inputs {
            let zero = Tensor::from_array(([1usize], vec![0i64].into_boxed_slice())).map_err(e)?;
            inputs.push((name.clone().into(), zero.into()));
        }
        let outputs = self.session.run(inputs).map_err(failed)?;
        let (_, wave) = outputs[0].try_extract_tensor::<f32>().map_err(e)?;
        Ok(wave.to_vec())
    }
}

/// `tokens.txt`: a letter and its number on each line; the space is a letter too.
fn read_tokens(text: &str) -> HashMap<char, i64> {
    text.lines()
        .filter_map(|line| {
            let (token, id) = line.rsplit_once(' ')?;
            let mut chars = token.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Some((c, id.trim().parse().ok()?)),
                (None, _) => None,
                _ => None, // <PAD>, <BLNK> and the like
            }
        })
        .collect()
}

/// Coqui's `multilingual_cleaners`: small letters, a few symbols replaced or dropped, single spaces.
fn clean(text: &str) -> String {
    let text: String = text
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ';' | ':' => Some(','),
            '-' | '–' | '—' => Some(' '),
            '<' | '>' | '(' | ')' | '[' | ']' | '"' | '„' | '”' | '“' => None,
            '’' => Some('\''),
            c => Some(c),
        })
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Sentences, the long ones in pieces between words.
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for c in text.chars() {
        current.push(c);
        if matches!(c, '.' | '!' | '?' | '…') {
            out.push(std::mem::take(&mut current));
        }
    }
    out.push(current);
    let mut pieces = Vec::new();
    for sentence in out
        .iter()
        .map(|s| s.trim())
        .filter(|s| s.chars().any(char::is_alphanumeric))
    {
        let mut piece = String::new();
        for word in sentence.split_whitespace() {
            // Blanks double the length.
            if !piece.is_empty() && (piece.len() + word.len()) * 2 > LONGEST_SENTENCE {
                pieces.push(std::mem::take(&mut piece));
            }
            if !piece.is_empty() {
                piece.push(' ');
            }
            piece.push_str(word);
        }
        if !piece.is_empty() {
            pieces.push(piece);
        }
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_space_and_skips_markers() {
        let letters = read_tokens("<PAD> 0\n<BLNK> 3\na 4\nA 4\n  31\nł 50\n");
        assert_eq!(letters.get(&' '), Some(&31));
        assert_eq!(letters.get(&'ł'), Some(&50));
        assert_eq!(letters.get(&'A'), Some(&4));
        assert_eq!(letters.len(), 4);
    }

    #[test]
    fn cleans_like_coqui() {
        assert_eq!(clean("„Hej”;  TY - (tak)!"), "hej, ty tak!");
    }

    #[test]
    fn long_sentences_are_cut() {
        let long = "słowo ".repeat(80);
        assert!(
            sentences(&long)
                .iter()
                .all(|p| p.len() * 2 <= LONGEST_SENTENCE + 20)
        );
        assert_eq!(sentences("Hej! Co tu robisz?"), ["Hej!", "Co tu robisz?"]);
    }
}
