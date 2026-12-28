//! Page translation with selectable providers.
//!
//! A page is first read: a vision model or the offline reader finds every balloon and
//! transcribes it. Then the text is translated, either by that same model (one call per page) or
//! by a separate text engine: DeepL, an offline translator, or any chat model, including local
//! ones served by Ollama or LM Studio.

pub mod ahead;
mod cache;
#[cfg(feature = "llama")]
pub(crate) mod llm;
#[cfg(feature = "onnx")]
mod local;
#[cfg(feature = "onnx")]
mod ocr;
pub mod offline;
pub(crate) mod providers;
#[cfg(feature = "onnx")]
mod seq2seq;
pub mod turns;
mod web;

pub use cache::TranslationCache;
#[cfg(feature = "onnx")]
pub use local::find_balloons;
pub use providers::{
    LIBRETRANSLATE_URL, ModelSource, OLLAMA_BASE_URL, OPENAI_COMPATIBLE_PRESETS, list_models,
};

use crate::geometry::NormRect;
use image::RgbaImage;
use serde::{Deserialize, Serialize};

/// Where a reader or translator works, and what it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    SameAsReader,
    Offline,
    FreeWeb,
    WithKey,
}

impl Kind {
    pub const ALL: [Self; 4] = [
        Self::SameAsReader,
        Self::Offline,
        Self::FreeWeb,
        Self::WithKey,
    ];

    /// Above the ones of this kind in a list.
    pub fn label(self) -> &'static str {
        match self {
            Self::SameAsReader => "With the reader",
            Self::Offline => "On this computer: nothing is sent, one download",
            Self::FreeWeb => "On the internet, free: the text is sent",
            Self::WithKey => "On the internet, with a key or your own server",
        }
    }
}

/// Vision models that can find and read the balloons on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Reader {
    Claude,
    Gemini,
    OpenAiCompatible,
    /// Offline, no network: balloon detector, then PaddleOCR, or Manga OCR for Japanese.
    /// (Saved settings know it by this name.)
    LocalManga,
}

impl Reader {
    pub const ALL: [Self; 4] = [
        Self::LocalManga,
        Self::Claude,
        Self::Gemini,
        Self::OpenAiCompatible,
    ];

    pub fn kind(self) -> Kind {
        match self {
            Self::LocalManga => Kind::Offline,
            _ => Kind::WithKey,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude (Anthropic)",
            Self::Gemini => "Gemini (Google)",
            Self::OpenAiCompatible => {
                "OpenAI-compatible (Ollama, LM Studio, OpenRouter, OpenAI...)"
            }
            Self::LocalManga => "Offline reader (Polish, English, Japanese, Arabic and more)",
        }
    }

    pub fn has_model(self) -> bool {
        self != Self::LocalManga
    }

    /// Models to pick from without typing; any other name the provider knows works too.
    pub fn model_source(self) -> Option<ModelSource> {
        match self {
            Self::Claude => Some(ModelSource::Claude),
            Self::Gemini => Some(ModelSource::Gemini),
            Self::OpenAiCompatible => Some(ModelSource::OpenAiCompatible),
            Self::LocalManga => None,
        }
    }

    pub fn suggested_models(self) -> &'static [&'static str] {
        match self {
            Self::Claude => CLAUDE_MODELS,
            Self::Gemini => GEMINI_MODELS,
            Self::OpenAiCompatible => &[
                "gemma3:4b",
                "gemma3:12b",
                "gemma3:27b",
                "qwen2.5vl:7b",
                "qwen2.5vl:32b",
                "mistral-small3.2",
                "llama4:scout",
                "minicpm-v",
                "gpt-5-mini",
                "google/gemini-flash-latest",
                "anthropic/claude-sonnet-5-5",
            ],
            Self::LocalManga => &[],
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::Claude => "claude-opus-5-5",
            Self::Gemini => "gemini-flash-latest",
            Self::OpenAiCompatible => "gemma3:4b",
            Self::LocalManga => "",
        }
    }
}

const CLAUDE_MODELS: &[&str] = &[
    "claude-opus-5-5",
    "claude-sonnet-5-5",
    "claude-haiku-5-5",
    "claude-fable-5-2",
];
const GEMINI_MODELS: &[&str] = &[
    "gemini-flash-latest",
    "gemini-flash-lite-latest",
    "gemini-pro-latest",
];

/// Engines that turn the transcribed text into the target language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Engine {
    /// The reader model translates while it reads: one request per page.
    SameAsReader,
    DeepL,
    Claude,
    Gemini,
    OpenAiCompatible,
    GoogleCloud,
    /// Self-hosted (or libretranslate.com) open-source machine translation.
    LibreTranslate,
    /// Google Translate's web endpoint: no key, unofficial.
    GoogleWeb,
    /// The endpoint behind Edge's page translation: no key, unofficial.
    MicrosoftWeb,
    /// MyMemory's public API: no key, a small daily allowance.
    MyMemory,
    /// Offline translators, run inside Paneltrail.
    OpusMt,
    Nllb,
    M2m100,
    EuroLlm,
    Gemma3Local,
    HyMt,
    Lfm2Small,
    Lfm2,
    SmolLm2Small,
    SmolLm2,
    Phi4Mini,
}

impl Engine {
    pub const ALL: [Self; 21] = [
        Self::SameAsReader,
        Self::GoogleWeb,
        Self::MicrosoftWeb,
        Self::MyMemory,
        Self::DeepL,
        Self::GoogleCloud,
        Self::LibreTranslate,
        Self::Claude,
        Self::Gemini,
        Self::OpenAiCompatible,
        Self::OpusMt,
        Self::Nllb,
        Self::M2m100,
        Self::EuroLlm,
        Self::Gemma3Local,
        Self::HyMt,
        Self::Lfm2Small,
        Self::Lfm2,
        Self::SmolLm2Small,
        Self::SmolLm2,
        Self::Phi4Mini,
    ];

    pub fn kind(self) -> Kind {
        match self {
            Self::SameAsReader => Kind::SameAsReader,
            _ if self.is_offline() => Kind::Offline,
            _ if self.is_free_web() => Kind::FreeWeb,
            _ => Kind::WithKey,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SameAsReader => "Same model as the reader (one request)",
            Self::DeepL => "DeepL",
            Self::Claude => "Claude (Anthropic)",
            Self::Gemini => "Gemini (Google)",
            Self::OpenAiCompatible => "OpenAI-compatible (local or hosted LLM)",
            Self::GoogleCloud => "Google Cloud Translation",
            Self::LibreTranslate => "LibreTranslate (self-hosted, free)",
            Self::GoogleWeb => "Google Translate (free, no key)",
            Self::MicrosoftWeb => "Microsoft Translator (free, no key)",
            Self::MyMemory => "MyMemory (free, no key, small daily limit)",
            Self::OpusMt => "Offline: OPUS-MT (Polish, English, German, French... 110 MB per pair)",
            Self::Nllb => "Offline: NLLB-200 (910 MB, 200 languages)",
            Self::M2m100 => "Offline: M2M100 (640 MB, 100 languages)",
            Self::EuroLlm => "Offline: EuroLLM 1.7B (1.0 GB, European languages and more)",
            Self::Gemma3Local => "Offline: Gemma 3 1B (810 MB, multilingual)",
            Self::HyMt => "Offline: Hy-MT2 1.8B (1.1 GB, 33 languages)",
            Self::Lfm2Small => "Offline: LFM2 350M (230 MB, ultra-light)",
            Self::Lfm2 => "Offline: LFM2 1.2B (730 MB, light)",
            Self::SmolLm2Small => "Offline: SmolLM2 360M (390 MB, ultra-light, weak)",
            Self::SmolLm2 => "Offline: SmolLM2 1.7B (1.1 GB, mostly English)",
            Self::Phi4Mini => "Offline: Phi-4-mini 3.8B (2.5 GB, slow, multilingual)",
        }
    }

    pub fn model_source(self) -> Option<ModelSource> {
        match self {
            Self::Claude => Some(ModelSource::Claude),
            Self::Gemini => Some(ModelSource::Gemini),
            Self::OpenAiCompatible => Some(ModelSource::OpenAiCompatible),
            _ => None,
        }
    }

    pub fn suggested_models(self) -> &'static [&'static str] {
        match self {
            Self::Claude => CLAUDE_MODELS,
            Self::Gemini => GEMINI_MODELS,
            Self::OpenAiCompatible => &[
                "hf.co/tencent/Hy-MT2-1.8B-GGUF:Q4_K_M",
                "hf.co/42ailab/TranslateGemma-12B-GGUF:Q4_K_M",
                "MedAIBase/TranslateGemma:4b",
                "hf.co/utter-project/EuroLLM-9B-Instruct-GGUF:Q4_K_M",
                "aya-expanse:8b",
                "gemma3:12b",
                "qwen3:8b",
                "mistral-small3.2",
                "gpt-5-mini",
                "deepseek-chat",
            ],
            _ => &[],
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::SameAsReader
            | Self::DeepL
            | Self::GoogleCloud
            | Self::LibreTranslate
            | Self::GoogleWeb
            | Self::MicrosoftWeb
            | Self::MyMemory
            | Self::OpusMt
            | Self::Nllb
            | Self::M2m100
            | Self::EuroLlm
            | Self::Gemma3Local
            | Self::HyMt
            | Self::Lfm2Small
            | Self::Lfm2
            | Self::SmolLm2Small
            | Self::SmolLm2
            | Self::Phi4Mini => "",
            Self::Claude => "claude-opus-5-5",
            Self::Gemini => "gemini-flash-latest",
            Self::OpenAiCompatible => "hf.co/tencent/Hy-MT2-1.8B-GGUF:Q4_K_M",
        }
    }

    pub fn has_model(self) -> bool {
        matches!(self, Self::Claude | Self::Gemini | Self::OpenAiCompatible)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct ApiKeys {
    pub claude: String,
    pub gemini: String,
    pub openai: String,
    pub deepl: String,
    pub google: String,
    pub libretranslate: String,
}

impl ApiKeys {
    /// The stored key, or the usual environment variable when none is stored.
    pub fn resolve(stored: &str, env: &str) -> String {
        if stored.trim().is_empty() {
            std::env::var(env).unwrap_or_default()
        } else {
            stored.trim().to_string()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct TranslationSettings {
    pub reader: Reader,
    pub reader_model: String,
    pub engine: Engine,
    pub engine_model: String,
    pub openai_base_url: String,
    pub libretranslate_url: String,
    /// The comic's language for the offline engines; empty (or unknown) means detect it.
    pub source_language: String,
    pub target_language: String,
    /// Kept in a file of their own; see [`crate::secrets`].
    #[serde(skip_serializing_if = "crate::secrets::kept_apart")]
    pub keys: ApiKeys,
}

/// Who reads and who translates, to come back to after another way was tried.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetUp {
    reader: Reader,
    reader_model: String,
    engine: Engine,
    engine_model: String,
}

impl SetUp {
    pub fn of(t: &TranslationSettings) -> Self {
        Self {
            reader: t.reader,
            reader_model: t.reader_model.clone(),
            engine: t.engine,
            engine_model: t.engine_model.clone(),
        }
    }

    pub fn put(self, t: &mut TranslationSettings) {
        t.reader = self.reader;
        t.reader_model = self.reader_model;
        t.engine = self.engine;
        t.engine_model = self.engine_model;
    }
}

/// The language of the system, if comics can be translated into it.
fn usual_target() -> String {
    let code = crate::lang::of_system();
    let known = LANGUAGES
        .iter()
        .find(|(name, _, iso)| *iso == code && !READ_ONLY_LANGUAGES.contains(name));
    known.map_or("English", |(name, ..)| name).to_owned()
}

impl Default for TranslationSettings {
    fn default() -> Self {
        Self {
            // Works without an account, and nothing leaves the computer: the offline reader
            // and NLLB-200, which reads 200 languages.
            reader: Reader::LocalManga,
            reader_model: String::new(),
            engine: Engine::Nllb,
            engine_model: String::new(),
            openai_base_url: OLLAMA_BASE_URL.into(),
            libretranslate_url: LIBRETRANSLATE_URL.into(),
            source_language: String::new(),
            // What the reader speaks, not what most comics are in.
            target_language: usual_target(),
            keys: ApiKeys::default(),
        }
    }
}

impl TranslationSettings {
    /// Offline readers and translators work from the comic's language, and the free web
    /// translators do better with it; other online ones find it out.
    pub fn needs_source_language(&self) -> bool {
        self.reader == Reader::LocalManga || self.engine.is_offline() || self.engine.is_free_web()
    }

    /// Identifies the output a given configuration produces (keys excluded), for caching.
    pub fn fingerprint(&self) -> String {
        let reader_model = if self.reader.has_model() {
            self.reader_model.as_str()
        } else {
            // Changes whenever the offline reader does, so pages it read before are read again.
            "ocr3"
        };
        let engine_model = if self.engine.has_model() {
            self.engine_model.as_str()
        } else {
            ""
        };
        format!(
            "{:?}:{}|{:?}:{}|{}|{}",
            self.reader,
            reader_model,
            self.engine,
            engine_model,
            if self.needs_source_language() {
                self.source_language.as_str()
            } else {
                ""
            },
            self.target_language
        )
    }
}

/// Target languages offered in Settings.
/// Name (used in prompts), DeepL target code, ISO 639-1 code (Google, LibreTranslate).
pub const LANGUAGES: &[(&str, &str, &str)] = &[
    ("English", "EN-US", "en"),
    ("Polish", "PL", "pl"),
    ("Spanish", "ES", "es"),
    ("German", "DE", "de"),
    ("French", "FR", "fr"),
    ("Italian", "IT", "it"),
    ("Portuguese", "PT-BR", "pt"),
    ("Dutch", "NL", "nl"),
    ("Czech", "CS", "cs"),
    ("Ukrainian", "UK", "uk"),
    ("Russian", "RU", "ru"),
    ("Turkish", "TR", "tr"),
    ("Indonesian", "ID", "id"),
    ("Japanese", "JA", "ja"),
    ("Korean", "KO", "ko"),
    ("Chinese (Simplified)", "ZH-HANS", "zh"),
    ("Arabic", "AR", "ar"),
];

/// Languages a comic can be in but not translated into: their lettering is not drawn yet.
pub const READ_ONLY_LANGUAGES: &[&str] = &["Arabic"];

pub fn deepl_code(language: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(name, _, _)| name.eq_ignore_ascii_case(language))
        .map(|(_, code, _)| *code)
}

pub fn iso_code(language: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(name, _, _)| name.eq_ignore_ascii_case(language))
        .map(|(_, _, code)| *code)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TranslatedBubble {
    pub rect: NormRect,
    pub original: String,
    pub translation: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PageTranslation {
    pub bubbles: Vec<TranslatedBubble>,
    /// The page was already in the language to translate into, and was left as it is.
    #[serde(default)]
    pub untouched: bool,
}

/// Reads and translates every balloon on a page. Blocking; run it off the UI thread.
/// The offline models let pages on screen go before this one, as `turn` tells.
pub fn translate_page(
    page: &RgbaImage,
    settings: &TranslationSettings,
    rtl: bool,
    turn: &turns::Turn,
) -> Result<PageTranslation, String> {
    let one_shot = settings.engine == Engine::SameAsReader;
    let read = if settings.reader == Reader::LocalManga {
        if one_shot {
            return Err(
                "The offline reader only reads; choose a translation engine in Settings.".into(),
            );
        }
        turn.wait();
        read_offline(page, rtl, iso_code(&settings.source_language))?
    } else {
        providers::read_page(page, settings, rtl, one_shot)?
    };
    let read: Vec<_> = read
        .into_iter()
        .filter(|b| is_speech(&b.original))
        .collect();
    if one_shot || read.is_empty() {
        return Ok(PageTranslation {
            bubbles: read,
            untouched: false,
        });
    }
    let originals: Vec<String> = read.iter().map(|b| b.original.clone()).collect();
    if settings.engine.is_offline() || settings.engine.is_free_web() {
        // A page already in the language to translate into is left as it is.
        let source = offline::source_language(settings, &originals).ok();
        if source.is_some() && source.as_deref() == iso_code(&settings.target_language) {
            return Ok(PageTranslation {
                bubbles: Vec::new(),
                untouched: true,
            });
        }
    }
    let translated = providers::translate_texts(&originals, settings, turn)?;
    if translated.len() != originals.len() {
        return Err(format!(
            "{} returned {} translations for {} balloons",
            settings.engine.label(),
            translated.len(),
            originals.len()
        ));
    }
    Ok(PageTranslation {
        bubbles: read
            .into_iter()
            .zip(translated)
            .map(|(b, translation)| TranslatedBubble { translation, ..b })
            .collect(),
        untouched: false,
    })
}

/// Manga OCR for Japanese (chosen in Settings or noticed on the page), PaddleOCR for the rest.
#[cfg(feature = "onnx")]
pub(crate) fn read_offline(
    page: &RgbaImage,
    rtl: bool,
    language: Option<&str>,
) -> Result<Vec<TranslatedBubble>, String> {
    if language == Some("ja") {
        return local::read_page(page, rtl);
    }
    let reading = ocr::read_page(page, rtl, language)?;
    if reading.japanese && language.is_none() {
        if local::is_installed() {
            return local::read_page(page, rtl);
        }
        if reading.bubbles.is_empty() {
            return Err(
                "This looks like Japanese: download the Japanese add-on in Settings > Translation and voice, or \
                 choose the comic language there."
                    .into(),
            );
        }
    }
    Ok(reading.bubbles)
}

#[cfg(not(feature = "onnx"))]
pub(crate) fn read_offline(
    _page: &RgbaImage,
    _rtl: bool,
    _language: Option<&str>,
) -> Result<Vec<TranslatedBubble>, String> {
    Err("The offline reader needs Paneltrail built with the `onnx` feature.".into())
}

/// Mostly letters, not punctuation or digits.
fn is_speech(text: &str) -> bool {
    let visible: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    !visible.is_empty() && visible.iter().filter(|c| c.is_alphabetic()).count() * 2 >= visible.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_needs_letters() {
        assert!(is_speech("Hello there!"));
        assert!(is_speech("なに！？"));
        assert!(!is_speech("!!! ..."));
        assert!(!is_speech("   "));
    }

    #[test]
    fn deepl_codes() {
        assert_eq!(deepl_code("english"), Some("EN-US"));
        assert_eq!(deepl_code("Klingon"), None);
    }
}
