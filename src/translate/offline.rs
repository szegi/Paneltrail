//! Standalone translators, run inside Paneltrail: OPUS-MT, NLLB-200 and M2M100 through ONNX,
//! and EuroLLM, Gemma 3 1B, Hy-MT2, LFM2, SmolLM2 and Phi-4-mini as GGUF files through a built-in
//! llama.cpp.

use super::turns::Turn;
use super::{Engine, TranslationSettings};
use crate::models::{self, ModelPack};

/// How a seq2seq model marks languages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
pub enum Seq2SeqFamily {
    /// One OPUS-MT model per language pair, no language tokens.
    Marian,
    /// `pol_Latn`-style language tokens before the source and after the decoder start.
    Nllb,
    /// `__pl__`-style language tokens.
    M2m100,
}

/// A downloadable set of files for one offline translator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OfflinePack {
    /// Index into `models::OPUS_MT`.
    Opus(u8),
    Nllb,
    M2m100,
    EuroLlm,
    Gemma3,
    HyMt,
    Lfm2Small,
    Lfm2,
    SmolLm2Small,
    SmolLm2,
    Phi4Mini,
}

impl OfflinePack {
    pub fn packs(self) -> Vec<ModelPack> {
        match self {
            Self::Opus(i) => models::OPUS_MT[i as usize].2.to_vec(),
            Self::Nllb => models::NLLB_200.to_vec(),
            Self::M2m100 => models::M2M100.to_vec(),
            Self::EuroLlm => vec![models::EUROLLM_GGUF],
            Self::Gemma3 => vec![models::GEMMA3_1B_GGUF],
            Self::HyMt => vec![models::HY_MT2_GGUF],
            Self::Lfm2Small => vec![models::LFM2_350M_GGUF],
            Self::Lfm2 => vec![models::LFM2_1B_GGUF],
            Self::SmolLm2Small => vec![models::SMOLLM2_360M_GGUF],
            Self::SmolLm2 => vec![models::SMOLLM2_1B_GGUF],
            Self::Phi4Mini => vec![models::PHI4_MINI_GGUF],
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Opus(i) => {
                let (source, target, _) = models::OPUS_MT[i as usize];
                format!("OPUS-MT {source}-{target}")
            }
            Self::Nllb => "NLLB-200".into(),
            Self::M2m100 => "M2M100".into(),
            Self::EuroLlm => "EuroLLM 1.7B".into(),
            Self::Gemma3 => "Gemma 3 1B".into(),
            Self::HyMt => "Hy-MT2 1.8B".into(),
            Self::Lfm2Small => "LFM2 350M".into(),
            Self::Lfm2 => "LFM2 1.2B".into(),
            Self::SmolLm2Small => "SmolLM2 360M".into(),
            Self::SmolLm2 => "SmolLM2 1.7B".into(),
            Self::Phi4Mini => "Phi-4-mini 3.8B".into(),
        }
    }

    #[cfg_attr(not(any(feature = "onnx", feature = "llama")), allow(dead_code))]
    pub fn is_installed(self) -> bool {
        self.packs().iter().all(ModelPack::is_installed)
    }

    pub fn all_opus() -> impl Iterator<Item = Self> {
        (0..models::OPUS_MT.len() as u8).map(Self::Opus)
    }

    fn opus(source: &str, target: &str) -> Option<Self> {
        models::OPUS_MT
            .iter()
            .position(|(s, t, _)| *s == source && *t == target)
            .map(|i| Self::Opus(i as u8))
    }
}

impl Engine {
    /// The offline translators, which need a source language and downloaded models.
    pub fn is_offline(self) -> bool {
        self.single_pack().is_some() || self == Self::OpusMt
    }

    /// The one download a non-OPUS offline engine needs.
    pub fn single_pack(self) -> Option<OfflinePack> {
        Some(match self {
            Self::Nllb => OfflinePack::Nllb,
            Self::M2m100 => OfflinePack::M2m100,
            Self::EuroLlm => OfflinePack::EuroLlm,
            Self::Gemma3Local => OfflinePack::Gemma3,
            Self::HyMt => OfflinePack::HyMt,
            Self::Lfm2Small => OfflinePack::Lfm2Small,
            Self::Lfm2 => OfflinePack::Lfm2,
            Self::SmolLm2Small => OfflinePack::SmolLm2Small,
            Self::SmolLm2 => OfflinePack::SmolLm2,
            Self::Phi4Mini => OfflinePack::Phi4Mini,
            _ => return None,
        })
    }

    /// OPUS-MT models for `source` to `target`: direct, or through English.
    pub fn opus_route(source: &str, target: &str) -> Result<Vec<OfflinePack>, String> {
        if let Some(direct) = OfflinePack::opus(source, target) {
            return Ok(vec![direct]);
        }
        let missing = || {
            format!(
                "OPUS-MT has no model for {source}-{target}. It translates Polish, Spanish, German, French, \
                 Italian and Japanese to English, and English to Spanish, German, French and Italian; \
                 choose NLLB-200 or M2M100 for other pairs."
            )
        };
        match (
            OfflinePack::opus(source, "en"),
            OfflinePack::opus("en", target),
        ) {
            (Some(a), Some(b)) => Ok(vec![a, b]),
            _ => Err(missing()),
        }
    }
}

/// Comics are lettered in capitals, which these models translate badly; gives them ordinary
/// sentences instead. Text that is not all capitals is left alone.
pub(crate) fn sentence_case(text: &str) -> String {
    let (upper, lower) = text.chars().fold((0, 0), |(u, l), c| {
        (
            u + usize::from(c.is_uppercase()),
            l + usize::from(c.is_lowercase()),
        )
    });
    if upper < 2 || lower * 4 > upper {
        return text.to_string();
    }
    let mut start = true;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_alphabetic() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            start |= matches!(c, '.' | '!' | '?' | '…');
            out.push(c);
        }
    }
    out
}

/// Text read so far in the open comic, the latest at the end, to tell the language of pages
/// with too little text of their own.
static COMIC_TEXT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// How much of the comic's text is kept for that.
const COMIC_TEXT_KEPT: usize = 3000;

/// Forgets the text of the comic that was open before.
pub fn forget_comic_language() {
    COMIC_TEXT.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// ISO 639-1 code of the comic's language: the one chosen in Settings, or detected from the text.
///
/// A page with little text, such as "¡Cuidado!", is not enough to tell: it is told together
/// with what was read before in this comic. Only a page with nothing to go on counts as being
/// in the language to translate into.
pub fn source_language(settings: &TranslationSettings, texts: &[String]) -> Result<String, String> {
    if let Some(code) = super::iso_code(&settings.source_language) {
        return Ok(code.to_string());
    }
    let page = texts.join("\n");
    let found = {
        let mut comic = COMIC_TEXT.lock().unwrap_or_else(|e| e.into_inner());
        let found = detect_language(&page, &comic);
        remember_text(&mut comic, &page);
        found
    };
    found
        .or_else(|| super::iso_code(&settings.target_language))
        .map(str::to_string)
        .ok_or_else(|| {
            "Cannot tell which language the comic is in; choose the source language in Settings."
                .into()
        })
}

/// The language of one balloon to read aloud: the one chosen in Settings, or guessed from it
/// together with the text read earlier in the comic.
pub(crate) fn guess_language(text: &str) -> Option<&'static str> {
    let comic = COMIC_TEXT.lock().unwrap_or_else(|e| e.into_inner());
    detect_language(text, &comic)
}

/// The language of `page`, alone if it says enough, else together with `before`, the text
/// read earlier in the same comic.
fn detect_language(page: &str, before: &str) -> Option<&'static str> {
    // Only languages there is a code for: short English lines otherwise come out as Latin or
    // Esperanto.
    let known: Vec<whatlang::Lang> = whatlang::Lang::all()
        .iter()
        .copied()
        .filter(|lang| iso_639_1(lang.code()).is_some())
        .collect();
    let detector = whatlang::Detector::with_allowlist(known);
    let code = |info: &whatlang::Info| iso_639_1(info.lang().code());
    let alone = detector.detect(page)?;
    if alone.is_reliable() || before.trim().is_empty() {
        return code(&alone);
    }
    detector
        .detect(&format!("{before}\n{page}"))
        .and_then(|together| code(&together))
        .or_else(|| code(&alone))
}

fn remember_text(comic: &mut String, page: &str) {
    if page.trim().is_empty() {
        return;
    }
    comic.push('\n');
    comic.push_str(page);
    if comic.len() > COMIC_TEXT_KEPT {
        let mut cut = comic.len() - COMIC_TEXT_KEPT;
        while !comic.is_char_boundary(cut) {
            cut += 1;
        }
        comic.drain(..cut);
    }
}

fn iso_639_1(code: &str) -> Option<&'static str> {
    Some(match code {
        "eng" => "en",
        "pol" => "pl",
        "spa" => "es",
        "deu" => "de",
        "fra" => "fr",
        "ita" => "it",
        "por" => "pt",
        "nld" => "nl",
        "ces" => "cs",
        "slk" => "sk",
        "ukr" => "uk",
        "rus" => "ru",
        "bel" => "be",
        "bul" => "bg",
        "srp" => "sr",
        "hrv" => "hr",
        "slv" => "sl",
        "tur" => "tr",
        "ind" => "id",
        "jpn" => "ja",
        "kor" => "ko",
        "cmn" => "zh",
        "swe" => "sv",
        "dan" => "da",
        "nob" => "no",
        "fin" => "fi",
        "est" => "et",
        "lav" => "lv",
        "lit" => "lt",
        "hun" => "hu",
        "ron" => "ro",
        "ell" => "el",
        "heb" => "he",
        "ara" => "ar",
        "hin" => "hi",
        "tha" => "th",
        "vie" => "vi",
        "cat" => "ca",
        _ => return None,
    })
}

pub fn translate(
    texts: &[String],
    settings: &TranslationSettings,
    turn: &Turn,
) -> Result<Vec<String>, String> {
    let source = source_language(settings, texts)?;
    let texts: Vec<String> = texts.iter().map(|t| sentence_case(t)).collect();
    let texts = texts.as_slice();
    let target = super::iso_code(&settings.target_language)
        .ok_or_else(|| format!("Unknown target language {}", settings.target_language))?;
    if source == target {
        return Ok(texts.to_vec());
    }
    match settings.engine {
        Engine::OpusMt => {
            let mut current = texts.to_vec();
            let route = Engine::opus_route(&source, target)?;
            let mut from = source.as_str();
            for pack in route {
                let OfflinePack::Opus(i) = pack else {
                    unreachable!()
                };
                let (_, to, files) = models::OPUS_MT[i as usize];
                current = seq2seq_translate(
                    pack,
                    Seq2SeqFamily::Marian,
                    &files,
                    &current,
                    from,
                    to,
                    turn,
                )?;
                from = to;
            }
            Ok(current)
        }
        Engine::Nllb => seq2seq_translate(
            OfflinePack::Nllb,
            Seq2SeqFamily::Nllb,
            &models::NLLB_200,
            texts,
            &source,
            target,
            turn,
        ),
        Engine::M2m100 => seq2seq_translate(
            OfflinePack::M2m100,
            Seq2SeqFamily::M2m100,
            &models::M2M100,
            texts,
            &source,
            target,
            turn,
        ),
        Engine::EuroLlm
        | Engine::Gemma3Local
        | Engine::HyMt
        | Engine::Lfm2Small
        | Engine::Lfm2
        | Engine::SmolLm2Small
        | Engine::SmolLm2
        | Engine::Phi4Mini => llm_translate(settings.engine, texts, &source, target, turn),
        other => Err(format!("{} is not an offline engine", other.label())),
    }
}

#[cfg_attr(not(any(feature = "onnx", feature = "llama")), allow(dead_code))]
fn not_installed(pack: OfflinePack) -> String {
    format!(
        "{} is not downloaded yet; download it in Settings > Translation and voice.",
        pack.label()
    )
}

#[cfg(feature = "onnx")]
fn seq2seq_translate(
    pack: OfflinePack,
    family: Seq2SeqFamily,
    files: &[ModelPack; 4],
    texts: &[String],
    source: &str,
    target: &str,
    turn: &Turn,
) -> Result<Vec<String>, String> {
    use std::sync::Mutex;
    // One model in memory at a time: NLLB alone is close to 1 GB.
    static LOADED: Mutex<Option<(OfflinePack, super::seq2seq::Model)>> = Mutex::new(None);
    if !pack.is_installed() {
        return Err(not_installed(pack));
    }
    let mut translated = Vec::with_capacity(texts.len());
    while translated.len() < texts.len() {
        turn.wait();
        let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        if loaded.as_ref().is_none_or(|(p, _)| *p != pack) {
            *loaded = None;
            let model = super::seq2seq::Model::open(family, &super::seq2seq::folder(files))?;
            *loaded = Some((pack, model));
        }
        let (_, model) = loaded.as_mut().expect("just loaded");
        // Keep the model until a page on screen needs it: another page may swap in a different one.
        for text in &texts[translated.len()..] {
            translated.extend(model.translate(std::slice::from_ref(text), source, target)?);
            if turn.must_wait() {
                break;
            }
        }
    }
    Ok(translated)
}

#[cfg(not(feature = "onnx"))]
fn seq2seq_translate(
    _pack: OfflinePack,
    _family: Seq2SeqFamily,
    _files: &[ModelPack; 4],
    _texts: &[String],
    _source: &str,
    _target: &str,
    _turn: &Turn,
) -> Result<Vec<String>, String> {
    Err("Offline translation needs Paneltrail built with the `onnx` feature.".into())
}

#[cfg(feature = "llama")]
fn llm_translate(
    engine: Engine,
    texts: &[String],
    source: &str,
    target: &str,
    turn: &Turn,
) -> Result<Vec<String>, String> {
    let pack = engine.single_pack().expect("LLM engines have one pack");
    if !pack.is_installed() {
        return Err(not_installed(pack));
    }
    let family = match engine {
        Engine::EuroLlm => Family::EuroLlm,
        Engine::Gemma3Local
        | Engine::Lfm2Small
        | Engine::Lfm2
        | Engine::SmolLm2Small
        | Engine::SmolLm2
        | Engine::Phi4Mini => Family::Instruct,
        _ => Family::HyMt,
    };
    texts
        .iter()
        .map(|text| {
            if text.trim().is_empty() {
                return Ok(String::new());
            }
            turn.wait();
            let prompt = prompt(family, text, source, target)?;
            let raw = super::llm::generate(&pack.packs()[0].path(), &prompt, text.chars().count())?;
            Ok(clean(&raw, text))
        })
        .collect()
}

#[cfg(not(feature = "llama"))]
fn llm_translate(
    _engine: Engine,
    _texts: &[String],
    _source: &str,
    _target: &str,
    _turn: &Turn,
) -> Result<Vec<String>, String> {
    Err("The built-in language models (EuroLLM, Gemma 3, Hy-MT2, LFM2, SmolLM2, Phi-4-mini) need Paneltrail built with the `llama` feature.".into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "llama"), allow(dead_code))]
pub enum Family {
    EuroLlm,
    /// Any chat model that follows a plain instruction: Gemma 3, LFM2, SmolLM2, Phi-4-mini.
    Instruct,
    HyMt,
}

/// A chat prompt: optional system message and the user message.
#[cfg_attr(not(feature = "llama"), allow(dead_code))]
pub struct Prompt {
    pub system: Option<String>,
    pub user: String,
}

#[cfg_attr(not(feature = "llama"), allow(dead_code))]
pub fn prompt(family: Family, text: &str, source: &str, target: &str) -> Result<Prompt, String> {
    let name = |iso: &str| {
        super::LANGUAGES
            .iter()
            .find(|(_, _, code)| *code == iso)
            .map(|(name, _, _)| name.trim_end_matches(" (Simplified)").to_string())
            .ok_or_else(|| format!("No language name for {iso}"))
    };
    let (source_name, target_name) = (name(source)?, name(target)?);
    Ok(match family {
        Family::EuroLlm => Prompt {
            system: Some(String::new()),
            user: format!(
                "Translate the following {source_name} source text to {target_name}:\n\
                 {source_name}: {text}\n{target_name}: "
            ),
        },
        Family::Instruct => Prompt {
            system: None,
            user: format!(
                "Translate the following {source_name} text to {target_name}. Output only the translation.\n\n{text}"
            ),
        },
        Family::HyMt => {
            let chinese = |iso: &str| {
                Some(match iso {
                    "de" => "德语",
                    "en" => "英语",
                    "es" => "西班牙语",
                    "fr" => "法语",
                    "id" => "印尼语",
                    "it" => "意大利语",
                    "ja" => "日语",
                    "ko" => "韩语",
                    "nl" => "荷兰语",
                    "pl" => "波兰语",
                    "pt" => "葡萄牙语",
                    "ru" => "俄语",
                    "tr" => "土耳其语",
                    "uk" => "乌克兰语",
                    "cs" => "捷克语",
                    "zh" => "中文",
                    _ => return None,
                })
            };
            let user = match chinese(target) {
                Some(target_cn) if source == "zh" || target == "zh" => {
                    format!(
                        "将以下文本翻译为{target_cn}，注意只需要输出翻译后的结果，不要额外解释：\n\n{text}"
                    )
                }
                _ => format!(
                    "Translate the following text into {target_name}. Note that you should only output the \
                     translated result without any additional explanation:\n\n{text}"
                ),
            };
            Prompt { system: None, user }
        }
    })
}

/// Strips what small models add around a translation.
#[cfg_attr(not(feature = "llama"), allow(dead_code))]
pub fn clean(raw: &str, original: &str) -> String {
    let mut text = raw.trim();
    for preamble in [
        "translation",
        "translated text",
        "tłumaczenie",
        "traducción",
        "traduccion",
    ] {
        if text.len() > preamble.len()
            && text.is_char_boundary(preamble.len())
            && text[..preamble.len()].eq_ignore_ascii_case(preamble)
        {
            let rest = text[preamble.len()..].trim_start();
            if let Some(rest) = rest.strip_prefix([':', '：']) {
                text = rest.trim_start();
            }
        }
    }
    let paragraphs: Vec<&str> = text
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    let answer = paragraphs
        .iter()
        .find(|p| !p.ends_with([':', '：']))
        .or(paragraphs.first())
        .copied()
        .unwrap_or("");
    let quotes = [
        ('"', '"'),
        ('“', '”'),
        ('„', '”'),
        ('«', '»'),
        ('\'', '\''),
        ('‘', '’'),
        ('「', '」'),
    ];
    let quoted = |s: &str| {
        let mut chars = s.chars();
        let (Some(first), Some(last)) = (chars.next(), s.chars().last()) else {
            return None;
        };
        quotes
            .iter()
            .find(|(open, close)| *open == first && *close == last && s.chars().count() > 1)
            .copied()
    };
    let answer = match quoted(answer) {
        Some((open, close)) if quoted(original.trim()).is_none() => {
            let inner: String = {
                let mut c: Vec<char> = answer.chars().collect();
                c.pop();
                c.remove(0);
                c.into_iter().collect()
            };
            if inner.contains(open) || inner.contains(close) {
                answer.to_string()
            } else {
                inner
            }
        }
        _ => answer.to_string(),
    };
    let answer = answer.trim();
    if answer.is_empty() {
        original.to_string()
    } else {
        answer.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opus_routes_through_english() {
        assert_eq!(
            Engine::opus_route("pl", "en").unwrap(),
            vec![OfflinePack::opus("pl", "en").unwrap()]
        );
        assert_eq!(Engine::opus_route("pl", "de").unwrap().len(), 2);
        assert!(Engine::opus_route("en", "pl").is_err());
    }

    #[test]
    fn detects_the_source_language() {
        let settings = TranslationSettings::default();
        let texts =
            vec!["Dzień dobry, co tu się dzieje? Nie wiem, ale musimy uciekać!".to_string()];
        assert_eq!(source_language(&settings, &texts).unwrap(), "pl");
    }

    #[test]
    fn short_lines_take_the_language_of_the_comic() {
        let spanish = "Tenemos que salir de aquí antes de que vuelva.\n¿Qué haces aquí?\n\
                       No lo sé, pero no hay tiempo que perder. Vámonos ahora mismo.";
        let polish = "Musimy stąd uciekać, zanim on wróci. Nie ma czasu do stracenia!";
        let english = "We have to get out of here before he comes back.";
        let cases = [
            ("", "¡Cuidado!", "es"),
            ("", "Aku tidak tahu.", "id"),
            ("", "Що ти тут робиш?", "uk"),
            (spanish, "No lo sé.", "es"),
            (spanish, "¿Qué haces aquí?", "es"),
            (spanish, "¡Cuidado!", "es"),
            (polish, "Co ty tu robisz?", "pl"),
            (polish, "Nie wiem.", "pl"),
            (english, "HUH?!", "en"),
            (english, "Watch out!", "en"),
            (english, "I don't know.", "en"),
            (english, "Okay.", "en"),
            (polish, english, "en"),
        ];
        for (before, page, language) in cases {
            assert_eq!(detect_language(page, before), Some(language), "{page}");
        }
    }

    #[test]
    fn nothing_to_go_on_counts_as_the_target_language() {
        let settings = TranslationSettings {
            target_language: "English".into(),
            ..TranslationSettings::default()
        };
        assert_eq!(source_language(&settings, &["".into()]).unwrap(), "en");
    }

    #[test]
    fn only_the_latest_text_is_kept() {
        let mut comic = String::new();
        for _ in 0..1000 {
            remember_text(&mut comic, "Że ąę");
        }
        assert!(comic.len() <= COMIC_TEXT_KEPT);
    }

    #[test]
    fn capitals_become_sentences() {
        assert_eq!(
            sentence_case("DZIEŃ DOBRY! ŚWIETNIE, CO?"),
            "Dzień dobry! Świetnie, co?"
        );
        assert_eq!(sentence_case("Witaj w NASA"), "Witaj w NASA");
        assert_eq!(sentence_case("なに！"), "なに！");
    }

    #[test]
    fn cleans_llm_output() {
        assert_eq!(clean("Translation: \"Hello!\"", "Cześć!"), "Hello!");
        assert_eq!(clean("Here it is:\n\nHello there", "x"), "Hello there");
        assert_eq!(clean("   ", "Cześć"), "Cześć");
    }

    /// `PANELTRAIL_MODELS_DIR=... cargo test offline_translators -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn offline_translators() {
        let texts = |lines: &[&str]| {
            lines
                .iter()
                .map(|line| line.to_string())
                .collect::<Vec<_>>()
        };
        let english = texts(&[
            "They wanted another child so badly! And then one day... a baby! Abandoned here!",
            "Erik, dear, what's the matter? You know we all love you!",
            "That boy of yours stole my money! I saw him just now, sneaking out of my room!",
            "Yah! You lemme alone!",
            "Quick, before they see us.",
        ]);
        let polish = texts(&[
            "Nie wierzę! Ten park jest naprawdę ogromny!",
            "Szybko, zanim nas zobaczą.",
        ]);
        for engine in Engine::ALL.into_iter().filter(|e| e.is_offline()) {
            for (texts, target) in [
                (&english, "Polish"),
                (&english, "German"),
                (&polish, "English"),
            ] {
                let settings = TranslationSettings {
                    engine,
                    target_language: target.into(),
                    ..TranslationSettings::default()
                };
                // The first time counts loading the model too.
                let _loaded = translate(&texts[..1], &settings, &Turn::default());
                let started = std::time::Instant::now();
                let translated = translate(texts, &settings, &Turn::default());
                let took = started.elapsed();
                println!("{engine:?} to {target}, {took:?}: {translated:#?}");
            }
        }
    }
}
