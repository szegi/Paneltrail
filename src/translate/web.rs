//! Free translators that need no key or account. Google and Microsoft are the endpoints behind
//! their browser translation, which are unofficial: they can change or refuse requests at any
//! time. MyMemory has a public API with a small daily allowance. Requests are spaced out here,
//! and the app translates only the page being read and the next one with these engines.

use super::providers::{get_json, post_json, read_json};
use super::turns::Turn;
use super::{Engine, TranslationSettings, iso_code, offline};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const GOOGLE_URL: &str = "https://translate.googleapis.com/translate_a/t";
const MICROSOFT_URL: &str = "https://edge.microsoft.com/translate/translatetext";
const MYMEMORY_URL: &str = "https://api.mymemory.translated.net/get";

/// Google and Microsoft take a whole page at once; MyMemory one balloon.
const PAGE_GAP: Duration = Duration::from_secs(1);
const BALLOON_GAP: Duration = Duration::from_millis(250);
/// MyMemory takes 500 characters at a time; counted in bytes to be on the safe side.
const MYMEMORY_LONGEST: usize = 480;

impl Engine {
    /// The free web translators, which must not be sent whole comics.
    pub fn is_free_web(self) -> bool {
        matches!(self, Self::GoogleWeb | Self::MicrosoftWeb | Self::MyMemory)
    }
}

pub fn translate(
    texts: &[String],
    settings: &TranslationSettings,
    turn: &Turn,
) -> Result<Vec<String>, String> {
    let target = iso_code(&settings.target_language)
        .ok_or_else(|| format!("No language code for {}", settings.target_language))?;
    let source = iso_code(&settings.source_language);
    if source == Some(target) {
        return Ok(texts.to_vec());
    }
    let translated = match settings.engine {
        Engine::GoogleWeb => google(texts, source, target),
        Engine::MicrosoftWeb => microsoft(texts, source, target),
        Engine::MyMemory => {
            // A single balloon is often too short to tell the language from; the page is better.
            let source = offline::source_language(settings, texts).ok();
            if source.as_deref() == Some(target) {
                return Ok(texts.to_vec());
            }
            texts
                .iter()
                .map(|text| mymemory(text, source.as_deref(), target, turn))
                .collect()
        }
        other => Err(format!("{} is not a web translator", other.label())),
    };
    translated.map_err(|e| explain(settings.engine, e))
}

/// Says what to do when the service has had enough.
fn explain(engine: Engine, error: String) -> String {
    if error.contains("HTTP 429") || error.contains("HTTP 403") {
        format!(
            "{} refuses more requests for now. Wait a while, or choose another engine in Settings.",
            engine.label()
        )
    } else {
        error
    }
}

/// Holds a request back until `gap` has passed since the previous one.
fn space_out(gap: Duration) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(rest) = last.and_then(|last| gap.checked_sub(last.elapsed())) {
        std::thread::sleep(rest);
    }
    *last = Some(Instant::now());
}

fn google(texts: &[String], source: Option<&str>, target: &str) -> Result<Vec<String>, String> {
    const WHO: &str = "Google Translate";
    space_out(PAGE_GAP);
    let response = crate::http::agent()
        .post(GOOGLE_URL)
        .query("client", "gtx")
        .query("sl", source.unwrap_or("auto"))
        .query("tl", target)
        .query("format", "text")
        .send_form(texts.iter().map(|text| ("q", text.as_str())))
        .map_err(|e| format!("{WHO}: request failed: {e}"))?;
    parse_google(&read_json(response, WHO)?).ok_or_else(|| format!("{WHO}: unexpected reply"))
}

/// `["text", ...]`, or `[["text", "detected language"], ...]` when the language was left to Google.
fn parse_google(reply: &Value) -> Option<Vec<String>> {
    reply
        .as_array()?
        .iter()
        .map(|item| item.as_str().or_else(|| item.get(0)?.as_str()))
        .map(|text| text.map(str::to_string))
        .collect()
}

fn microsoft(texts: &[String], source: Option<&str>, target: &str) -> Result<Vec<String>, String> {
    const WHO: &str = "Microsoft Translator";
    let code = |iso: &str| if iso == "zh" { "zh-Hans" } else { iso }.to_string();
    space_out(PAGE_GAP);
    let mut request = crate::http::agent()
        .post(MICROSOFT_URL)
        .query("to", code(target));
    if let Some(source) = source {
        request = request.query("from", code(source));
    }
    let reply = post_json(request, &json!(texts), WHO)?;
    parse_microsoft(&reply).ok_or_else(|| format!("{WHO}: unexpected reply"))
}

fn parse_microsoft(reply: &Value) -> Option<Vec<String>> {
    reply
        .as_array()?
        .iter()
        .map(|item| Some(item.pointer("/translations/0/text")?.as_str()?.to_string()))
        .collect()
}

fn mymemory(text: &str, source: Option<&str>, target: &str, turn: &Turn) -> Result<String, String> {
    let code = |iso: &str| if iso == "zh" { "zh-CN" } else { iso }.to_string();
    let pair = format!(
        "{}|{}",
        source.map_or("autodetect".into(), code),
        code(target)
    );
    let mut translated = Vec::new();
    for piece in pieces(text, MYMEMORY_LONGEST) {
        turn.wait();
        space_out(BALLOON_GAP);
        let reply = get_json(
            crate::http::agent()
                .get(MYMEMORY_URL)
                .query("q", piece)
                .query("langpair", &pair),
            "MyMemory",
        )?;
        translated.push(parse_mymemory(&reply)?);
    }
    Ok(translated.join(" "))
}

/// MyMemory reports its errors as translations, so the status has to be looked at first.
fn parse_mymemory(reply: &Value) -> Result<String, String> {
    let text = reply
        .pointer("/responseData/translatedText")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let status = &reply["responseStatus"];
    let status = status
        .as_u64()
        .or_else(|| status.as_str()?.parse().ok())
        .unwrap_or_default();
    if reply["quotaFinished"] == true || status == 429 || text.starts_with("MYMEMORY WARNING") {
        return Err(
            "MyMemory's free allowance for today is used up. Go on tomorrow, or choose another engine in Settings."
                .into(),
        );
    }
    if status != 200 {
        let details = reply["responseDetails"].as_str().unwrap_or("no details");
        return Err(format!("MyMemory: {details}"));
    }
    Ok(unescape(text))
}

/// Translation memories come from web pages now and then, entities included.
fn unescape(text: &str) -> String {
    text.replace("&#39;", "'")
        .replace("&#10;", " ")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Cuts a text into pieces of at most `longest` bytes, between words where it can.
fn pieces(text: &str, longest: usize) -> Vec<&str> {
    let mut rest = text.trim();
    let mut pieces = Vec::new();
    while rest.len() > longest {
        let limit = rest.floor_char_boundary(longest);
        let at = rest[..limit]
            .rfind(char::is_whitespace)
            .filter(|&at| at > 0)
            .unwrap_or(limit);
        pieces.push(rest[..at].trim_end());
        rest = rest[at..].trim_start();
    }
    if !rest.is_empty() {
        pieces.push(rest);
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_google_replies() {
        let auto = json!([["Good morning!", "pl"], ["Quick!", "pl"]]);
        let fixed = json!(["Good morning!", "Quick!"]);
        let expected = Some(vec!["Good morning!".to_string(), "Quick!".to_string()]);
        assert_eq!(parse_google(&auto), expected);
        assert_eq!(parse_google(&fixed), expected);
        assert_eq!(parse_google(&json!({"error": 1})), None);
    }

    #[test]
    fn reads_microsoft_replies() {
        let reply = json!([{"translations": [{"text": "Hi", "to": "en"}]}]);
        assert_eq!(parse_microsoft(&reply), Some(vec!["Hi".to_string()]));
        assert_eq!(parse_microsoft(&json!([{"translations": []}])), None);
    }

    #[test]
    fn mymemory_errors_are_not_translations() {
        let reply = |status: Value, text: &str, finished: bool| {
            json!({"responseData": {"translatedText": text}, "responseStatus": status,
                   "responseDetails": text, "quotaFinished": finished})
        };
        assert_eq!(
            parse_mymemory(&reply(json!(200), "Don&#39;t!", false)).unwrap(),
            "Don't!"
        );
        assert!(
            parse_mymemory(&reply(json!("403"), "QUERY LENGTH LIMIT EXCEEDED", false)).is_err()
        );
        assert!(parse_mymemory(&reply(json!(200), "x", true)).is_err());
        let warning = "MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS FOR TODAY";
        assert!(parse_mymemory(&reply(json!(429), warning, false)).is_err());
    }

    #[test]
    fn cuts_long_balloons_between_words() {
        assert_eq!(pieces("one two three", 8), vec!["one two", "three"]);
        assert_eq!(pieces("żółć", 3), vec!["ż", "ó", "ł", "ć"]);
        assert_eq!(pieces("  short ", 500), vec!["short"]);
        assert!(pieces(" ", 5).is_empty());
    }

    /// Uses the real services: `cargo test free_web_translators -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn free_web_translators() {
        let texts = [
            "NIE WIERZĘ! TEN PARK JEST NAPRAWDĘ OGROMNY!",
            "SZYBKO, ZANIM NAS ZOBACZĄ.",
            "CO?",
        ]
        .map(String::from);
        for engine in [Engine::GoogleWeb, Engine::MicrosoftWeb, Engine::MyMemory] {
            for (source, target) in [("", "English"), ("Polish", "Chinese (Simplified)")] {
                let settings = TranslationSettings {
                    engine,
                    source_language: source.into(),
                    target_language: target.into(),
                    ..TranslationSettings::default()
                };
                let started = Instant::now();
                let translated = translate(&texts, &settings, &Turn::default()).unwrap();
                println!(
                    "{engine:?} → {target}: {translated:?} in {:?}",
                    started.elapsed()
                );
                assert_eq!(translated.len(), texts.len());
            }
        }
    }
}
