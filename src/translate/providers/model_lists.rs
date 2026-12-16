//! Asking a provider which models a key or a local server can use.

use super::{
    ANTHROPIC_MODELS_URL, ANTHROPIC_VERSION, GEMINI_URL, get_json, openai_compatible_key,
    require_key,
};
use crate::translate::{ApiKeys, TranslationSettings};
use serde_json::Value;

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
