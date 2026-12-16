//! Offline neural machine translation with downloaded models: OPUS-MT (Marian),
//! NLLB-200 and M2M100, as Transformers.js ONNX exports (quantized encoder plus a merged decoder
//! with a KV cache). Beam search with four beams.

use crate::models::ModelPack;
use ort::session::{Session, SessionInputValue};
use ort::value::Tensor;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use tokenizers::Tokenizer;

const BEAMS: usize = 4;
const MAX_SOURCE_TOKENS: usize = 256;
const LONGEST_TRANSLATION_TOKENS: usize = 128;

pub use super::offline::Seq2SeqFamily as Family;

pub struct Model {
    family: Family,
    encoder: Session,
    decoder: Session,
    tokenizer: Tokenizer,
    eos: i64,
    pad: i64,
    decoder_start: i64,
}

fn number(config: &serde_json::Value, key: &str) -> Result<i64, String> {
    config[key]
        .as_i64()
        .ok_or_else(|| format!("config.json has no {key}"))
}

fn session(path: &Path) -> Result<Session, String> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(8));
    let error = |e: String| format!("Cannot load {}: {e}", path.display());
    let builder = Session::builder().map_err(|e| error(e.to_string()))?;
    let mut builder = builder
        .with_intra_threads(threads)
        .map_err(|e| error(e.to_string()))?
        // Otherwise the decoder unpacks its whole vocabulary table (over 250 million weights in
        // NLLB) again for every token; unpacked once at loading it is about 2.5 times faster.
        .with_quant_qdq(false)
        .map_err(|e| error(e.to_string()))?;
    builder
        .commit_from_file(path)
        .map_err(|e| error(e.to_string()))
}

/// The folder a seq2seq pack was downloaded into.
pub fn folder(pack: &[ModelPack; 4]) -> PathBuf {
    pack[0]
        .path()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

/// Loads a tokenizer.json, dropping the empty `Precompiled` normalizer that Marian exports carry
/// (the `tokenizers` crate cannot read a null charmap).
fn load_tokenizer(path: &Path) -> Result<Tokenizer, String> {
    fn drop_empty(normalizer: &mut serde_json::Value) {
        if normalizer["type"] == "Precompiled" && normalizer["precompiled_charsmap"].is_null() {
            *normalizer = serde_json::Value::Null;
        } else if let Some(list) = normalizer["normalizers"].as_array_mut() {
            list.retain(|n| !(n["type"] == "Precompiled" && n["precompiled_charsmap"].is_null()));
        }
    }
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("Cannot read tokenizer.json: {e}"))?;
    let mut json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("Bad tokenizer.json: {e}"))?;
    drop_empty(&mut json["normalizer"]);
    // M2M100's converted BPE lists merges whose pieces are missing from its vocabulary.
    let model = &mut json["model"];
    if model["type"] == "BPE"
        && let Some(vocab) = model["vocab"].as_object().cloned()
        && let Some(merges) = model["merges"].as_array_mut()
    {
        merges.retain(|merge| {
            let parts: Vec<String> = match merge {
                serde_json::Value::String(s) => s.split(' ').map(str::to_string).collect(),
                serde_json::Value::Array(a) => a
                    .iter()
                    .filter_map(|p| p.as_str().map(str::to_string))
                    .collect(),
                _ => return false,
            };
            parts.len() == 2
                && parts.iter().all(|p| vocab.contains_key(p))
                && vocab.contains_key(&parts.concat())
        });
    }
    let bytes = serde_json::to_vec(&json).map_err(|e| e.to_string())?;
    Tokenizer::from_bytes(bytes).map_err(|e| format!("Cannot load tokenizer.json: {e}"))
}

impl Model {
    pub fn open(family: Family, folder: &Path) -> Result<Self, String> {
        let config: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(folder.join("config.json"))
                .map_err(|e| format!("Cannot read config.json: {e}"))?,
        )
        .map_err(|e| format!("Bad config.json: {e}"))?;
        let tokenizer = load_tokenizer(&folder.join("tokenizer.json"))?;
        Ok(Self {
            family,
            eos: number(&config, "eos_token_id")?,
            pad: number(&config, "pad_token_id")?,
            decoder_start: number(&config, "decoder_start_token_id")?,
            encoder: session(&folder.join("encoder.onnx"))?,
            decoder: session(&folder.join("decoder.onnx"))?,
            tokenizer,
        })
    }

    fn language_token(&self, iso: &str) -> Result<Option<i64>, String> {
        let token = match self.family {
            Family::Marian => return Ok(None),
            Family::Nllb => nllb_code(iso).map(str::to_string),
            Family::M2m100 => M2M100_LANGUAGES
                .contains(&iso)
                .then(|| format!("__{iso}__")),
        }
        .ok_or_else(|| format!("This model does not know the language '{iso}'"))?;
        self.tokenizer
            .token_to_id(&token)
            .map(|id| Some(id as i64))
            .ok_or_else(|| format!("The tokenizer has no {token} token"))
    }

    /// Translates each text from `source` to `target` (ISO 639-1 codes; ignored by Marian models).
    pub fn translate(
        &mut self,
        texts: &[String],
        source: &str,
        target: &str,
    ) -> Result<Vec<String>, String> {
        let source_token = self.language_token(source)?;
        let target_token = self.language_token(target)?;
        let mut prefix = vec![self.decoder_start];
        prefix.extend(target_token);
        texts
            .iter()
            .map(|text| {
                // Sentence-level models drop sentences when given several at once, so one at a time.
                let parts: Result<Vec<String>, String> = sentences(text)
                    .into_iter()
                    .map(|sentence| self.translate_sentence(sentence, source_token, &prefix))
                    .collect();
                Ok(parts?.join(" "))
            })
            .collect()
    }

    fn translate_sentence(
        &mut self,
        text: &str,
        source_token: Option<i64>,
        prefix: &[i64],
    ) -> Result<String, String> {
        {
            {
                if text.trim().is_empty() {
                    return Ok(String::new());
                }
                let encoding = self
                    .tokenizer
                    .encode(text, false)
                    .map_err(|e| format!("Cannot tokenize: {e}"))?;
                let mut ids: Vec<i64> = source_token.into_iter().collect();
                ids.extend(encoding.get_ids().iter().map(|&i| i as i64));
                ids.truncate(MAX_SOURCE_TOKENS - 1);
                ids.push(self.eos);
                let output = self.generate(&ids, prefix)?;
                let output: Vec<u32> = output.into_iter().map(|i| i as u32).collect();
                self.tokenizer
                    .decode(&output, true)
                    .map(|s| s.trim().to_string())
                    .map_err(|e| format!("Cannot decode: {e}"))
            }
        }
    }

    fn generate(&mut self, source: &[i64], prefix: &[i64]) -> Result<Vec<i64>, String> {
        let width = source.len();
        let (states, hidden) = self.encode(source)?;
        let pasts = self.pasts();

        let max_new = (2 * width + 8).min(LONGEST_TRANSLATION_TOKENS);
        let forbidden = if self.family == Family::Marian {
            vec![self.pad]
        } else {
            Vec::new()
        };
        let mut beams: Vec<Beam> = vec![(Vec::new(), 0.0)];
        let mut finished: Vec<Beam> = Vec::new();
        // Cache: name -> (shape, data) for every beam row.
        let mut encoder_cache: Cache = Vec::new();
        let mut decoder_cache: Cache = Vec::new();

        for step in 0..max_new {
            let rows = BEAMS;
            let first = step == 0;
            let tokens: Vec<i64> = if first {
                prefix.repeat(rows)
            } else {
                (0..rows)
                    .map(|r| {
                        beams
                            .get(r)
                            .and_then(|b| b.0.last().copied())
                            .unwrap_or(self.pad)
                    })
                    .collect()
            };
            let width_in = if first { prefix.len() } else { 1 };
            let shapes = Shapes {
                rows,
                width,
                width_in,
                hidden,
            };
            let inputs = decoder_inputs(
                shapes,
                tokens,
                &states,
                first,
                &pasts,
                encoder_cache.iter().chain(decoder_cache.iter()),
            )?;
            let outputs = self
                .decoder
                .run(inputs)
                .map_err(|e| format!("Decoder failed: {e}"))?;
            let (shape, logits) = outputs["logits"]
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?;
            let (positions, vocabulary) = (shape[1] as usize, shape[2] as usize);

            let candidates = score(&beams, logits, positions, vocabulary, &forbidden);
            let (next, parents) = pick(candidates, &beams, self.eos, &mut finished);

            // Keep the cache for the surviving beams.
            let mut new_decoder = Vec::new();
            for (name, _, _) in &pasts {
                let present = name.replacen("past_key_values", "present", 1);
                let (shape, data) = outputs[present.as_str()]
                    .try_extract_tensor::<f32>()
                    .map_err(|e| e.to_string())?;
                let shape: Vec<usize> = shape.iter().map(|&d| d as usize).collect();
                if name.contains(".encoder.") {
                    if first {
                        encoder_cache.push((name.clone(), shape, data.to_vec()));
                    }
                    continue;
                }
                let (shape, gathered) = gather(shape, data, &parents, rows);
                new_decoder.push((name.clone(), shape, gathered));
            }
            decoder_cache = new_decoder;
            drop(outputs);

            beams = next;
            // HF's heuristic: done once the best live beam cannot beat the worst kept hypothesis.
            let worst_kept = finished.last().map_or(f32::MIN, |f| f.1);
            let best_live = beams
                .first()
                .map_or(f32::MIN, |b| b.1 / b.0.len().max(1) as f32);
            if beams.is_empty() || (finished.len() == BEAMS && best_live <= worst_kept) {
                break;
            }
        }
        let best = finished
            .into_iter()
            .chain(beams.into_iter().map(|(t, s)| {
                let n = t.len().max(1) as f32;
                (t, s / n)
            }))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|b| b.0)
            .unwrap_or_default();
        Ok(best)
    }

    /// Runs the encoder once, and returns its states repeated for every beam, with their width.
    fn encode(&mut self, source: &[i64]) -> Result<(Vec<f32>, usize), String> {
        let width = source.len();
        let ids = Tensor::from_array(([1usize, width], source.to_vec().into_boxed_slice()))
            .map_err(|e| e.to_string())?;
        let mask = Tensor::from_array(([1usize, width], vec![1i64; width].into_boxed_slice()))
            .map_err(|e| e.to_string())?;
        let outputs = self
            .encoder
            .run(ort::inputs!["input_ids" => ids, "attention_mask" => mask])
            .map_err(|e| format!("Encoder failed: {e}"))?;
        let (shape, states) = outputs["last_hidden_state"]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        let hidden = shape[2] as usize;
        let states: Vec<f32> = states.repeat(BEAMS);
        drop(outputs);
        Ok((states, hidden))
    }

    /// The decoder's cache inputs: their names, heads and head sizes.
    fn pasts(&self) -> Vec<Past> {
        self.decoder
            .inputs()
            .iter()
            .filter(|i| i.name().starts_with("past_key_values"))
            .map(|i| {
                let shape = i
                    .dtype()
                    .tensor_shape()
                    .map(|s| s.to_vec())
                    .unwrap_or_default();
                (
                    i.name().to_string(),
                    shape.get(1).copied().unwrap_or(0),
                    shape.get(3).copied().unwrap_or(0),
                )
            })
            .collect()
    }
}

/// A hypothesis: its tokens and its score.
type Beam = (Vec<i64>, f32);
/// Cached keys and values: name, shape, and data for every beam row.
type Cache = Vec<(String, Vec<usize>, Vec<f32>)>;
/// A cache input of the decoder: its name, heads and head size.
type Past = (String, i64, i64);
type Inputs = Vec<(Cow<'static, str>, SessionInputValue<'static>)>;

/// The sizes of one decoder step.
#[derive(Clone, Copy)]
struct Shapes {
    rows: usize,
    width: usize,
    width_in: usize,
    hidden: usize,
}

/// Everything the decoder takes for one step: the newest tokens, the encoder's states, and the
/// cache, which is empty on the first step.
fn decoder_inputs<'a>(
    shapes: Shapes,
    tokens: Vec<i64>,
    states: &[f32],
    first: bool,
    pasts: &[Past],
    cache: impl Iterator<Item = &'a (String, Vec<usize>, Vec<f32>)> + Clone,
) -> Result<Inputs, String> {
    let Shapes {
        rows,
        width,
        width_in,
        hidden,
    } = shapes;
    let mut inputs: Inputs = Vec::new();
    let tensor_i64 = |shape: Vec<usize>, data: Vec<i64>| {
        Tensor::from_array((shape, data.into_boxed_slice())).map_err(|e| e.to_string())
    };
    inputs.push((
        "input_ids".into(),
        tensor_i64(vec![rows, width_in], tokens)?.into(),
    ));
    inputs.push((
        "encoder_attention_mask".into(),
        tensor_i64(vec![rows, width], vec![1; rows * width])?.into(),
    ));
    inputs.push((
        "encoder_hidden_states".into(),
        Tensor::from_array((
            vec![rows, width, hidden],
            states.to_vec().into_boxed_slice(),
        ))
        .map_err(|e| e.to_string())?
        .into(),
    ));
    inputs.push((
        "use_cache_branch".into(),
        Tensor::from_array(([1usize], vec![!first].into_boxed_slice()))
            .map_err(|e| e.to_string())?
            .into(),
    ));
    for (name, heads, size) in pasts {
        let cached = cache.clone().find(|(n, _, _)| n == name);
        let tensor = match cached {
            Some((_, shape, data)) if !first => {
                Tensor::from_array((shape.clone(), data.clone().into_boxed_slice()))
            }
            _ => Tensor::<f32>::new(
                &ort::memory::Allocator::default(),
                [rows, *heads as usize, 0, *size as usize],
            ),
        }
        .map_err(|e| e.to_string())?;
        inputs.push((name.clone().into(), tensor.into()));
    }
    Ok(inputs)
}

/// Scores every (beam, token) continuation, best first.
fn score(
    beams: &[Beam],
    logits: &[f32],
    positions: usize,
    vocabulary: usize,
    forbidden: &[i64],
) -> Vec<(usize, i64, f32)> {
    let mut candidates: Vec<(usize, i64, f32)> = Vec::new();
    for (row, (_, score)) in beams.iter().enumerate() {
        let offset = (row * positions + positions - 1) * vocabulary;
        let row_logits = &logits[offset..offset + vocabulary];
        let max = row_logits.iter().copied().fold(f32::MIN, f32::max);
        let log_sum = row_logits.iter().map(|l| (l - max).exp()).sum::<f32>().ln() + max;
        let mut top: Vec<(i64, f32)> = Vec::with_capacity(2 * BEAMS + 1);
        for (token, &logit) in row_logits.iter().enumerate() {
            let token = token as i64;
            if forbidden.contains(&token) {
                continue;
            }
            if top.len() < 2 * BEAMS || logit > top[top.len() - 1].1 {
                let at = top.partition_point(|(_, l)| *l >= logit);
                top.insert(at, (token, logit));
                top.truncate(2 * BEAMS);
            }
        }
        candidates.extend(
            top.into_iter()
                .map(|(token, logit)| (row, token, score + logit - log_sum)),
        );
    }
    candidates.sort_by(|a, b| b.2.total_cmp(&a.2));
    candidates
}

/// The next beams from the best candidates, with the beam each one grew from. Endings go to
/// `finished` instead.
fn pick(
    candidates: Vec<(usize, i64, f32)>,
    beams: &[Beam],
    eos: i64,
    finished: &mut Vec<Beam>,
) -> (Vec<Beam>, Vec<usize>) {
    let mut next: Vec<Beam> = Vec::new();
    let mut parents: Vec<usize> = Vec::new();
    for (rank, (row, token, score)) in candidates.into_iter().enumerate() {
        let mut tokens = beams[row].0.clone();
        if token == eos {
            // Like HF, an ending only counts when it ranks among the top BEAMS candidates.
            if rank >= BEAMS {
                continue;
            }
            // Keep the best BEAMS finished hypotheses by length-normalised score.
            let normalised = score / (tokens.len() + 1) as f32;
            finished.push((tokens.clone(), normalised));
            finished.sort_by(|a, b| b.1.total_cmp(&a.1));
            finished.truncate(BEAMS);
            continue;
        }
        tokens.push(token);
        next.push((tokens, score));
        parents.push(row);
        if next.len() == BEAMS {
            break;
        }
    }
    (next, parents)
}

/// The cache rows of the beams that live on, each copied from its parent's row.
fn gather(
    shape: Vec<usize>,
    data: &[f32],
    parents: &[usize],
    rows: usize,
) -> (Vec<usize>, Vec<f32>) {
    let row_size: usize = shape[1..].iter().product();
    let mut gathered = vec![0f32; rows * row_size];
    for row in 0..rows {
        let parent = parents.get(row).copied().unwrap_or(0);
        gathered[row * row_size..(row + 1) * row_size]
            .copy_from_slice(&data[parent * row_size..(parent + 1) * row_size]);
    }
    (shape, gathered)
}

/// Splits a balloon into sentences after `.`, `!`, `?`, `…` (and their full-width forms),
/// keeping runs like `?!` or `...` with the sentence they end.
fn sentences(text: &str) -> Vec<&str> {
    let ends = |c: char| matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？');
    let mut parts = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if !ends(c) {
            continue;
        }
        let mut end = i + c.len_utf8();
        while let Some(&(j, next)) = chars.peek() {
            if ends(next) || matches!(next, '"' | '\'' | '”' | '’' | ')' | '」') {
                end = j + next.len_utf8();
                chars.next();
            } else {
                break;
            }
        }
        let full_width = matches!(c, '。' | '！' | '？');
        if full_width || chars.peek().is_none_or(|(_, n)| n.is_whitespace()) {
            let sentence = text[start..end].trim();
            if !sentence.is_empty() {
                parts.push(sentence);
            }
            start = end;
        }
    }
    let rest = text[start..].trim();
    if !rest.is_empty() {
        parts.push(rest);
    }
    parts
}

/// Languages M2M100 knows.
const M2M100_LANGUAGES: &[&str] = &[
    "af", "am", "ar", "ast", "az", "ba", "be", "bg", "bn", "br", "bs", "ca", "ceb", "cs", "cy",
    "da", "de", "el", "en", "es", "et", "fa", "ff", "fi", "fr", "fy", "ga", "gd", "gl", "gu", "ha",
    "he", "hi", "hr", "ht", "hu", "hy", "id", "ig", "ilo", "is", "it", "ja", "jv", "ka", "kk",
    "km", "kn", "ko", "lb", "lg", "ln", "lo", "lt", "lv", "mg", "mk", "ml", "mn", "mr", "ms", "my",
    "ne", "nl", "no", "ns", "oc", "or", "pa", "pl", "ps", "pt", "ro", "ru", "sd", "si", "sk", "sl",
    "so", "sq", "sr", "ss", "su", "sv", "sw", "ta", "th", "tl", "tn", "tr", "uk", "ur", "uz", "vi",
    "wo", "xh", "yi", "yo", "zh", "zu",
];

/// NLLB's FLORES-200 code for an ISO 639-1 language.
pub fn nllb_code(iso: &str) -> Option<&'static str> {
    Some(match iso {
        "af" => "afr_Latn",
        "ar" => "arb_Arab",
        "be" => "bel_Cyrl",
        "bg" => "bul_Cyrl",
        "bn" => "ben_Beng",
        "ca" => "cat_Latn",
        "cs" => "ces_Latn",
        "cy" => "cym_Latn",
        "da" => "dan_Latn",
        "de" => "deu_Latn",
        "el" => "ell_Grek",
        "en" => "eng_Latn",
        "eo" => "epo_Latn",
        "es" => "spa_Latn",
        "et" => "est_Latn",
        "fa" => "pes_Arab",
        "fi" => "fin_Latn",
        "fr" => "fra_Latn",
        "ga" => "gle_Latn",
        "gl" => "glg_Latn",
        "gu" => "guj_Gujr",
        "he" => "heb_Hebr",
        "hi" => "hin_Deva",
        "hr" => "hrv_Latn",
        "ht" => "hat_Latn",
        "hu" => "hun_Latn",
        "id" => "ind_Latn",
        "is" => "isl_Latn",
        "it" => "ita_Latn",
        "ja" => "jpn_Jpan",
        "ka" => "kat_Geor",
        "kn" => "kan_Knda",
        "ko" => "kor_Hang",
        "lt" => "lit_Latn",
        "lv" => "lvs_Latn",
        "mk" => "mkd_Cyrl",
        "mr" => "mar_Deva",
        "ms" => "zsm_Latn",
        "mt" => "mlt_Latn",
        "nl" => "nld_Latn",
        "no" => "nob_Latn",
        "pl" => "pol_Latn",
        "pt" => "por_Latn",
        "ro" => "ron_Latn",
        "ru" => "rus_Cyrl",
        "sk" => "slk_Latn",
        "sl" => "slv_Latn",
        "sq" => "als_Latn",
        "sv" => "swe_Latn",
        "sw" => "swh_Latn",
        "ta" => "tam_Taml",
        "te" => "tel_Telu",
        "th" => "tha_Thai",
        "tl" => "tgl_Latn",
        "tr" => "tur_Latn",
        "uk" => "ukr_Cyrl",
        "ur" => "urd_Arab",
        "vi" => "vie_Latn",
        "zh" => "zho_Hans",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::sentences;

    #[test]
    fn splits_sentences() {
        assert_eq!(
            sentences("Nie wierzę! Ten park jest... ogromny?! Tak."),
            vec!["Nie wierzę!", "Ten park jest...", "ogromny?!", "Tak."]
        );
        assert_eq!(sentences("Dr. Who"), vec!["Dr.", "Who"]);
        assert_eq!(sentences("3.5 km"), vec!["3.5 km"]);
        assert_eq!(sentences("なに！？本当？"), vec!["なに！？", "本当？"]);
    }
}
