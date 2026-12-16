//! Services that translate text only: DeepL, Google Cloud Translation and LibreTranslate.

use super::{DEEPL_FREE_URL, DEEPL_PRO_URL, GOOGLE_TRANSLATE_URL, post_json, require_key};
use crate::translate::{ApiKeys, TranslationSettings, deepl_code, iso_code};
use serde_json::{Value, json};

pub(super) fn deepl(keys: &ApiKeys, texts: &[String], target: &str) -> Result<Vec<String>, String> {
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

pub(super) fn google_cloud(
    keys: &ApiKeys,
    texts: &[String],
    target: &str,
) -> Result<Vec<String>, String> {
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

pub(super) fn libretranslate(
    settings: &TranslationSettings,
    texts: &[String],
) -> Result<Vec<String>, String> {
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
