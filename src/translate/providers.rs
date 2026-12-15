//! HTTP calls to the reader and translation providers.

use super::{ApiKeys, Engine, Reader, TranslatedBubble, TranslationSettings, deepl_code, iso_code};
use crate::geometry::NormRect;
use base64::Engine as _;
use image::RgbaImage;
use image::imageops::FilterType;
use serde_json::{Value, json};

pub const OLLAMA_BASE_URL: &str = "http://localhost:11434/v1";
pub const LIBRETRANSLATE_URL: &str = "http://localhost:5000";

/// Servers that speak OpenAI's chat-completions API, offered as one-click presets.
pub const OPENAI_COMPATIBLE_PRESETS: &[(&str, &str)] = &[
    ("Ollama", OLLAMA_BASE_URL),
    ("LM Studio", "http://localhost:1234/v1"),
    ("llama.cpp", "http://localhost:8080/v1"),
    ("OpenRouter", "https://openrouter.ai/api/v1"),
    ("OpenAI", "https://api.openai.com/v1"),
    ("Mistral", "https://api.mistral.ai/v1"),
    ("Groq", "https://api.groq.com/openai/v1"),
    ("DeepSeek", "https://api.deepseek.com/v1"),
    ("xAI", "https://api.x.ai/v1"),
    ("Together", "https://api.together.xyz/v1"),
];

const ANTHROPIC_MODELS_URL: &str = "https://api.anthropic.com/v1/models?limit=1000";
const GOOGLE_TRANSLATE_URL: &str = "https://translation.googleapis.com/language/translate/v2";

pub(crate) const ANTHROPIC_URL: &str = "https://api.anthropic.com/v1/messages";
pub(crate) const ANTHROPIC_VERSION: &str = "2026-10-21";
const ANTHROPIC_FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
pub(crate) const GEMINI_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";
const DEEPL_FREE_URL: &str = "https://api-free.deepl.com/v2/translate";
const DEEPL_PRO_URL: &str = "https://api.deepl.com/v2/translate";

const MAX_OUTPUT_TOKENS: u32 = 16_000;
const JPEG_QUALITY: u8 = 88;
/// Claude 4.7+ processes images up to this long edge / visual-token budget without resizing.
const CLAUDE_MAX_EDGE: u32 = 2576;
const CLAUDE_MAX_TOKENS: u32 = 4784;
const CLAUDE_PATCH: u32 = 28;
pub(crate) const OTHER_MAX_EDGE: u32 = 1600;
/// Gemini is trained to answer boxes as [ymin, xmin, ymax, xmax] scaled to 0..1000.
const GEMINI_BOX_SCALE: f32 = 1000.0;
const BUBBLE_MARGIN: f32 = 0.004;

/// How the model reports boxes.
#[derive(Clone, Copy)]
enum BoxFormat {
    /// `box: [x_min, y_min, x_max, y_max]` in pixels of the image we sent.
    Pixels { width: u32, height: u32 },
    /// `box_2d: [y_min, x_min, y_max, x_max]` on a 0..1000 grid.
    Gemini1000,
}

pub(crate) struct PreparedImage {
    pub base64_jpeg: String,
    pub width: u32,
    pub height: u32,
}

pub fn read_page(
    page: &RgbaImage,
    settings: &TranslationSettings,
    rtl: bool,
    translate_too: bool,
) -> Result<Vec<TranslatedBubble>, String> {
    let max = match settings.reader {
        Reader::Claude => claude_size(page.width(), page.height()),
        Reader::Gemini | Reader::OpenAiCompatible => long_edge_size(page, OTHER_MAX_EDGE),
        Reader::LocalManga => return Err("the offline reader runs locally".into()),
    };
    let image = prepare(page, max)?;
    let format = match settings.reader {
        Reader::Gemini => BoxFormat::Gemini1000,
        _ => BoxFormat::Pixels {
            width: image.width,
            height: image.height,
        },
    };
    let prompt = reader_prompt(
        format,
        rtl,
        translate_too.then_some(&settings.target_language),
    );
    let model = settings.reader_model.trim();
    let reply = match settings.reader {
        Reader::Claude => claude(&settings.keys, model, &prompt, Some(&image)),
        Reader::Gemini => gemini(&settings.keys, model, &prompt, Some(&image)),
        Reader::OpenAiCompatible => openai(settings, model, &prompt, Some(&image)),
        Reader::LocalManga => unreachable!("returned above"),
    }?;
    parse_bubbles(&reply, format)
}

pub fn translate_texts(
    texts: &[String],
    settings: &TranslationSettings,
    turn: &super::turns::Turn,
) -> Result<Vec<String>, String> {
    match settings.engine {
        Engine::DeepL => return deepl(&settings.keys, texts, &settings.target_language),
        Engine::GoogleCloud => {
            return google_cloud(&settings.keys, texts, &settings.target_language);
        }
        Engine::LibreTranslate => return libretranslate(settings, texts),
        engine if engine.is_free_web() => return super::web::translate(texts, settings, turn),
        engine if engine.is_offline() => return super::offline::translate(texts, settings, turn),
        _ => {}
    }
    let prompt = format!(
        "Translate each string of this JSON array into {target}. They are speech balloons from one comic page, \
         in reading order, so keep the tone, names and context consistent. Reply with only a JSON array of \
         {count} translated strings, in the same order.\n\n{input}",
        target = settings.target_language,
        count = texts.len(),
        input = serde_json::to_string(texts).map_err(|e| e.to_string())?,
    );
    let model = settings.engine_model.trim();
    let reply = match settings.engine {
        Engine::Claude => claude(&settings.keys, model, &prompt, None),
        Engine::Gemini => gemini(&settings.keys, model, &prompt, None),
        Engine::OpenAiCompatible => openai(settings, model, &prompt, None),
        _ => unreachable!("handled above"),
    }?;
    let json = extract_json(&reply, '[', ']').ok_or("The translation reply had no JSON array")?;
    let values: Vec<Value> =
        serde_json::from_str(json).map_err(|e| format!("Bad translation JSON: {e}"))?;
    Ok(values
        .into_iter()
        .map(|v| {
            v.as_str()
                .map(str::to_string)
                .unwrap_or_else(|| v.to_string())
        })
        .collect())
}

fn reader_prompt(format: BoxFormat, rtl: bool, target: Option<&String>) -> String {
    let order = if rtl {
        "right-to-left manga order: panels from the top right, balloons right to left"
    } else {
        "left-to-right order: panels from the top left, balloons left to right"
    };
    let box_rule = match format {
        BoxFormat::Pixels { width, height } => format!(
            "\"box\": [x_min, y_min, x_max, y_max], the balloon's tight bounding box in absolute pixels of this {width}x{height} image"
        ),
        BoxFormat::Gemini1000 => {
            "\"box_2d\": [y_min, x_min, y_max, x_max], the balloon's tight bounding box normalised to 0-1000".to_string()
        }
    };
    let translation_rule = match target {
        Some(language) => format!(
            "\n- \"translation\": a natural {language} translation that reads well in a comic balloon (keep names, \
             keep it about as short as the original)"
        ),
        None => String::new(),
    };
    format!(
        "This image is a comic or manga page. Find every speech balloon, thought bubble, caption and narration box \
         that contains text. Ignore sound effects drawn into the art, page numbers, signatures and credits. \
         List them in {order}. For each one give:\n- {box_rule}\n- \"text\": its exact original text, line breaks \
         joined with spaces{translation_rule}\n\nReply with only JSON, no commentary: {{\"bubbles\": [ ... ]}}. \
         If the page has no text, reply {{\"bubbles\": []}}."
    )
}

fn parse_bubbles(reply: &str, format: BoxFormat) -> Result<Vec<TranslatedBubble>, String> {
    let json = extract_json(reply, '{', '}').ok_or("The reader reply had no JSON object")?;
    let value: Value = serde_json::from_str(json).map_err(|e| format!("Bad reader JSON: {e}"))?;
    let bubbles = value
        .get("bubbles")
        .and_then(Value::as_array)
        .ok_or("The reader reply had no \"bubbles\" list")?;
    Ok(bubbles
        .iter()
        .filter_map(|b| {
            let rect = match format {
                BoxFormat::Pixels { width, height } => {
                    let [x0, y0, x1, y1] = numbers(b.get("box")?)?;
                    NormRect::new(
                        x0 / width as f32,
                        y0 / height as f32,
                        x1 / width as f32,
                        y1 / height as f32,
                    )
                }
                BoxFormat::Gemini1000 => {
                    let [y0, x0, y1, x1] = numbers(b.get("box_2d").or_else(|| b.get("box"))?)?;
                    let s = GEMINI_BOX_SCALE;
                    NormRect::new(x0 / s, y0 / s, x1 / s, y1 / s)
                }
            }
            .inflate(BUBBLE_MARGIN);
            let original = b.get("text")?.as_str()?.trim().to_string();
            let translation = b
                .get("translation")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string();
            (rect.area() > 0.0).then_some(TranslatedBubble {
                rect,
                original,
                translation,
            })
        })
        .collect())
}

fn numbers(value: &Value) -> Option<[f32; 4]> {
    let list = value.as_array()?;
    if list.len() != 4 {
        return None;
    }
    let mut out = [0.0f32; 4];
    for (slot, v) in out.iter_mut().zip(list) {
        *slot = v.as_f64()? as f32;
    }
    Some(out)
}

/// The outermost `open..close` span of a reply, tolerating Markdown fences and chatter around it.
pub(crate) fn extract_json(reply: &str, open: char, close: char) -> Option<&str> {
    let start = reply.find(open)?;
    let end = reply.rfind(close)?;
    (end > start).then(|| &reply[start..=end])
}

pub(crate) fn prepare(
    page: &RgbaImage,
    (width, height): (u32, u32),
) -> Result<PreparedImage, String> {
    let resized = if (width, height) == page.dimensions() {
        page.clone()
    } else {
        image::imageops::resize(page, width, height, FilterType::Triangle)
    };
    let rgb = image::DynamicImage::ImageRgba8(resized).into_rgb8();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY)
        .encode_image(&rgb)
        .map_err(|e| format!("Cannot encode page: {e}"))?;
    Ok(PreparedImage {
        base64_jpeg: base64::engine::general_purpose::STANDARD.encode(bytes),
        width,
        height,
    })
}

pub(crate) fn long_edge_size(page: &RgbaImage, max_edge: u32) -> (u32, u32) {
    let (w, h) = page.dimensions();
    let scale = (max_edge as f32 / w.max(h) as f32).min(1.0);
    (
        ((w as f32 * scale).round() as u32).max(1),
        ((h as f32 * scale).round() as u32).max(1),
    )
}

/// The size Claude would resize an image to; sending exactly that keeps its pixel boxes aligned with ours.
pub(crate) fn claude_size(width: u32, height: u32) -> (u32, u32) {
    let fits = |w: u32, h: u32| {
        let pw = w.div_ceil(CLAUDE_PATCH);
        let ph = h.div_ceil(CLAUDE_PATCH);
        pw * CLAUDE_PATCH <= CLAUDE_MAX_EDGE
            && ph * CLAUDE_PATCH <= CLAUDE_MAX_EDGE
            && pw * ph <= CLAUDE_MAX_TOKENS
    };
    if fits(width, height) {
        return (width, height);
    }
    if height > width {
        let (h, w) = claude_size(height, width);
        return (w, h);
    }
    let aspect = width as f64 / height as f64;
    let (mut lo, mut hi) = (1u32, width);
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if fits(mid, ((mid as f64 / aspect).round_ties_even() as u32).max(1)) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo, ((lo as f64 / aspect).round_ties_even() as u32).max(1))
}

/// The key for an OpenAI-compatible server: the stored one, or `OPENAI_API_KEY` only when the
/// server is OpenAI itself, so that the key never goes to a local or someone else's server.
fn openai_compatible_key(stored: &str, base_url: &str) -> String {
    if stored.trim().is_empty() && !is_openai(base_url) {
        return String::new();
    }
    ApiKeys::resolve(stored, "OPENAI_API_KEY")
}

fn is_openai(base_url: &str) -> bool {
    let Some(rest) = base_url.trim().strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host.eq_ignore_ascii_case("api.openai.com")
}

pub(crate) fn post_json(
    request: ureq::RequestBuilder<ureq::typestate::WithBody>,
    body: &Value,
    who: &str,
) -> Result<Value, String> {
    let response = request
        .send_json(body)
        .map_err(|e| format!("{who}: request failed: {e}"))?;
    read_json(response, who)
}

pub(crate) fn get_json(
    request: ureq::RequestBuilder<ureq::typestate::WithoutBody>,
    who: &str,
) -> Result<Value, String> {
    let response = request
        .call()
        .map_err(|e| format!("{who}: request failed: {e}"))?;
    read_json(response, who)
}

pub(super) fn read_json(
    mut response: ureq::http::Response<ureq::Body>,
    who: &str,
) -> Result<Value, String> {
    let status = response.status();
    let text = response
        .body_mut()
        .with_config()
        .limit(32 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("{who}: cannot read reply: {e}"))?;
    if !status.is_success() {
        let detail = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| {
                v.pointer("/error/message")
                    .or_else(|| v.get("message"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or(text);
        return Err(format!("{who}: HTTP {status}: {detail}"));
    }
    serde_json::from_str(&text).map_err(|e| format!("{who}: bad reply: {e}"))
}

pub(crate) fn require_key(key: String, who: &str, env: &str) -> Result<String, String> {
    if key.is_empty() {
        Err(format!(
            "{who} needs an API key (Settings > Translation, or set {env}). Without one, \
             choose the offline reader under \"Read balloons with\" and a free translator."
        ))
    } else {
        Ok(key)
    }
}

/// Opus/Sonnet/Haiku 5.x and Fable take `effort`; the 5.x Opus/Sonnet and Fable models also take server-side refusal fallbacks.
pub(crate) fn claude(
    keys: &ApiKeys,
    model: &str,
    prompt: &str,
    image: Option<&PreparedImage>,
) -> Result<String, String> {
    let key = require_key(
        ApiKeys::resolve(&keys.claude, "ANTHROPIC_API_KEY"),
        "Claude",
        "ANTHROPIC_API_KEY",
    )?;
    let mut content = Vec::new();
    if let Some(image) = image {
        content.push(json!({
            "type": "image",
            "source": {"type": "base64", "media_type": "image/jpeg", "data": image.base64_jpeg}
        }));
    }
    content.push(json!({"type": "text", "text": prompt}));
    let mut body = json!({
        "model": model,
        "max_tokens": MAX_OUTPUT_TOKENS,
        "messages": [{"role": "user", "content": content}],
    });
    let current_generation = [
        "claude-opus-5",
        "claude-sonnet-5",
        "claude-haiku-5",
        "claude-fable",
        "claude-mythos",
    ]
    .iter()
    .any(|p| model.starts_with(p));
    let has_fallbacks = !model.starts_with("claude-haiku") && current_generation;
    if current_generation {
        body["output_config"] = json!({"effort": "low"});
    }
    let mut request = crate::http::agent()
        .post(ANTHROPIC_URL)
        .header("x-api-key", &key)
        .header("anthropic-version", ANTHROPIC_VERSION);
    if has_fallbacks {
        body["fallbacks"] = json!("default");
        request = request.header("anthropic-beta", ANTHROPIC_FALLBACK_BETA);
    }
    let reply = post_json(request, &body, "Claude")?;
    match reply.get("stop_reason").and_then(Value::as_str) {
        Some("refusal") => return Err("Claude declined to read this page".into()),
        Some("max_tokens") => return Err("Claude's reply was cut off (page too dense)".into()),
        _ => {}
    }
    let text: String = reply
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect();
    Ok(text)
}

pub(crate) fn gemini(
    keys: &ApiKeys,
    model: &str,
    prompt: &str,
    image: Option<&PreparedImage>,
) -> Result<String, String> {
    let key = require_key(
        ApiKeys::resolve(&keys.gemini, "GEMINI_API_KEY"),
        "Gemini",
        "GEMINI_API_KEY",
    )?;
    let mut parts = Vec::new();
    if let Some(image) = image {
        parts.push(json!({"inlineData": {"mimeType": "image/jpeg", "data": image.base64_jpeg}}));
    }
    parts.push(json!({"text": prompt}));
    let body = json!({
        "contents": [{"role": "user", "parts": parts}],
        "generationConfig": {"responseMimeType": "application/json"},
    });
    let request = crate::http::agent()
        .post(&format!("{GEMINI_URL}/{model}:generateContent"))
        .header("x-goog-api-key", &key);
    let reply = post_json(request, &body, "Gemini")?;
    let text: String = reply
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect();
    if text.is_empty() {
        let reason = reply
            .pointer("/promptFeedback/blockReason")
            .or_else(|| reply.pointer("/candidates/0/finishReason"))
            .and_then(Value::as_str)
            .unwrap_or("empty reply");
        return Err(format!("Gemini returned no text ({reason})"));
    }
    Ok(text)
}

pub(crate) fn openai(
    settings: &TranslationSettings,
    model: &str,
    prompt: &str,
    image: Option<&PreparedImage>,
) -> Result<String, String> {
    let key = openai_compatible_key(&settings.keys.openai, &settings.openai_base_url);
    let mut content = vec![json!({"type": "text", "text": prompt})];
    if let Some(image) = image {
        content.push(json!({
            "type": "image_url",
            "image_url": {"url": format!("data:image/jpeg;base64,{}", image.base64_jpeg)}
        }));
    }
    let body = json!({
        "model": model,
        "messages": [{"role": "user", "content": content}],
    });
    let base = settings.openai_base_url.trim().trim_end_matches('/');
    let mut request = crate::http::agent().post(&format!("{base}/chat/completions"));
    if !key.is_empty() {
        request = request.header("Authorization", &format!("Bearer {key}"));
    }
    let reply = post_json(request, &body, "OpenAI-compatible server")?;
    reply
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "OpenAI-compatible server returned no message".into())
}

fn deepl(keys: &ApiKeys, texts: &[String], target: &str) -> Result<Vec<String>, String> {
    let key = require_key(
        ApiKeys::resolve(&keys.deepl, "DEEPL_API_KEY"),
        "DeepL",
        "DEEPL_API_KEY",
    )?;
    let code = deepl_code(target).ok_or_else(|| format!("DeepL does not support {target}"))?;
    let url = if key.ends_with(":fx") {
        DEEPL_FREE_URL
    } else {
        DEEPL_PRO_URL
    };
    let request = crate::http::agent()
        .post(url)
        .header("Authorization", &format!("DeepL-Auth-Key {key}"));
    let reply = post_json(
        request,
        &json!({"text": texts, "target_lang": code}),
        "DeepL",
    )?;
    Ok(reply
        .get("translations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| t.get("text").and_then(Value::as_str).map(str::to_string))
        .collect())
}

fn google_cloud(keys: &ApiKeys, texts: &[String], target: &str) -> Result<Vec<String>, String> {
    let key = require_key(
        ApiKeys::resolve(&keys.google, "GOOGLE_TRANSLATE_API_KEY"),
        "Google Cloud Translation",
        "GOOGLE_TRANSLATE_API_KEY",
    )?;
    let code = iso_code(target).ok_or_else(|| format!("No language code for {target}"))?;
    let request = crate::http::agent()
        .post(GOOGLE_TRANSLATE_URL)
        .header("x-goog-api-key", &key);
    let reply = post_json(
        request,
        &json!({"q": texts, "target": code, "format": "text"}),
        "Google Cloud Translation",
    )?;
    Ok(reply
        .pointer("/data/translations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| {
            t.get("translatedText")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect())
}

fn libretranslate(settings: &TranslationSettings, texts: &[String]) -> Result<Vec<String>, String> {
    let target = &settings.target_language;
    let code = iso_code(target).ok_or_else(|| format!("No language code for {target}"))?;
    let mut body = json!({"q": texts, "source": "auto", "target": code, "format": "text"});
    let key = ApiKeys::resolve(&settings.keys.libretranslate, "LIBRETRANSLATE_API_KEY");
    if !key.is_empty() {
        body["api_key"] = json!(key);
    }
    let base = settings.libretranslate_url.trim().trim_end_matches('/');
    let reply = post_json(
        crate::http::agent().post(&format!("{base}/translate")),
        &body,
        "LibreTranslate",
    )?;
    match reply.get("translatedText") {
        Some(Value::Array(items)) => Ok(items
            .iter()
            .map(|v| v.as_str().unwrap_or_default().to_string())
            .collect()),
        Some(Value::String(one)) if texts.len() == 1 => Ok(vec![one.clone()]),
        _ => Err("LibreTranslate returned no translations".into()),
    }
}

/// Which service a model list is fetched from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelSource {
    Claude,
    Gemini,
    OpenAiCompatible,
}

/// Asks the provider which models this key (or local server) can use. Blocking.
pub fn list_models(
    source: ModelSource,
    settings: &TranslationSettings,
) -> Result<Vec<String>, String> {
    let keys = &settings.keys;
    let mut names: Vec<String> = match source {
        ModelSource::Claude => {
            let key = require_key(
                ApiKeys::resolve(&keys.claude, "ANTHROPIC_API_KEY"),
                "Claude",
                "ANTHROPIC_API_KEY",
            )?;
            let reply = get_json(
                crate::http::agent()
                    .get(ANTHROPIC_MODELS_URL)
                    .header("x-api-key", &key)
                    .header("anthropic-version", ANTHROPIC_VERSION),
                "Claude",
            )?;
            ids(&reply, "/data", "id")
        }
        ModelSource::Gemini => {
            let key = require_key(
                ApiKeys::resolve(&keys.gemini, "GEMINI_API_KEY"),
                "Gemini",
                "GEMINI_API_KEY",
            )?;
            let reply = get_json(
                crate::http::agent()
                    .get(&format!("{GEMINI_URL}?pageSize=1000"))
                    .header("x-goog-api-key", &key),
                "Gemini",
            )?;
            reply
                .get("models")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|m| {
                    m.get("supportedGenerationMethods")
                        .and_then(Value::as_array)
                        .is_some_and(|methods| methods.iter().any(|x| x == "generateContent"))
                })
                .filter_map(|m| m.get("name").and_then(Value::as_str))
                .map(|name| name.trim_start_matches("models/").to_string())
                .collect()
        }
        ModelSource::OpenAiCompatible => {
            let base = settings.openai_base_url.trim().trim_end_matches('/');
            let mut request = crate::http::agent().get(&format!("{base}/models"));
            let key = openai_compatible_key(&keys.openai, &settings.openai_base_url);
            if !key.is_empty() {
                request = request.header("Authorization", &format!("Bearer {key}"));
            }
            ids(
                &get_json(request, "OpenAI-compatible server")?,
                "/data",
                "id",
            )
        }
    };
    names.sort();
    names.dedup();
    if names.is_empty() {
        return Err("The server listed no models".into());
    }
    Ok(names)
}

fn ids(reply: &Value, pointer: &str, field: &str) -> Vec<String> {
    reply
        .pointer(pointer)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.get(field).and_then(Value::as_str).map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_size_matches_reference_examples() {
        assert_eq!(claude_size(1000, 1400), (1000, 1400));
        let (w, h) = claude_size(3000, 4500);
        assert!(w.div_ceil(28) * h.div_ceil(28) <= CLAUDE_MAX_TOKENS);
        assert!(h <= CLAUDE_MAX_EDGE);
    }

    #[test]
    fn parses_pixel_boxes_inside_fences() {
        let reply = "```json\n{\"bubbles\":[{\"box\":[10,20,110,220],\"text\":\"Hi\",\"translation\":\"Cześć\"}]}\n```";
        let bubbles = parse_bubbles(
            reply,
            BoxFormat::Pixels {
                width: 1000,
                height: 1000,
            },
        )
        .unwrap();
        assert_eq!(bubbles.len(), 1);
        assert!((bubbles[0].rect.x0 - 0.006).abs() < 1e-4);
        assert_eq!(bubbles[0].translation, "Cześć");
    }

    #[test]
    fn parses_gemini_boxes() {
        let reply = "{\"bubbles\":[{\"box_2d\":[100,200,300,400],\"text\":\"Yo\"}]}";
        let bubbles = parse_bubbles(reply, BoxFormat::Gemini1000).unwrap();
        assert!((bubbles[0].rect.center().0 - 0.3).abs() < 1e-4);
        assert!((bubbles[0].rect.center().1 - 0.2).abs() < 1e-4);
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn the_openai_key_of_the_system_goes_only_to_openai() {
        assert!(is_openai("https://api.openai.com/v1"));
        assert!(is_openai(" https://API.openai.com/v1/ "));
        assert!(!is_openai("http://api.openai.com/v1"));
        assert!(!is_openai("https://api.openai.com.example.org/v1"));
        assert!(!is_openai("http://localhost:11434/v1"));
        assert_eq!(openai_compatible_key("", "http://localhost:11434/v1"), "");
        assert_eq!(
            openai_compatible_key(" own ", "http://localhost:11434/v1"),
            "own"
        );
    }
}
