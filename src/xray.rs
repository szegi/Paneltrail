//! X-ray view: click anything in a comic to learn what it is.
//!
//! A vision model (local through Ollama/LM Studio, or Claude/Gemini) looks at the
//! area around the click, marked with a red ring, and names and describes what is
//! there. Its search query then goes to a lookup: Wikipedia (free, no key), Google
//! Search through Gemini's grounding tool, Claude's web search, or the Brave Search
//! API. Google's own Custom Search JSON API is closed to new customers, which is why
//! Google results come through Gemini.

use crate::geometry::NormRect;
use crate::translate::providers::{
    self, ANTHROPIC_URL, ANTHROPIC_VERSION, GEMINI_URL, OTHER_MAX_EDGE,
};
use crate::translate::{ApiKeys, Reader, TranslationSettings, iso_code};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const RING: image::Rgba<u8> = image::Rgba([255, 0, 40, 255]);
/// Side of the square looked at when the click is not inside a detected panel.
const AREA_SIDE: f32 = 0.45;
/// Panels bigger than this share of the page are cropped to a square instead.
const MAX_PANEL_AREA: f32 = 0.55;
const CONTEXT_MARGIN: f32 = 0.02;
const BRAVE_URL: &str = "https://api.search.brave.com/res/v1/web/search";
const CLAUDE_WEB_SEARCH: &str = "web_search_20260318";
const MAX_SOURCES: usize = 5;

/// Where the description's search query is looked up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Lookup {
    /// Only the model's own description.
    None,
    /// Free, no key: the best-matching Wikipedia article's summary.
    Wikipedia,
    /// Gemini with the Google Search tool (needs a Gemini key).
    GoogleViaGemini,
    /// Claude with its web search tool (needs an Anthropic key).
    ClaudeWebSearch,
    /// Brave Search API (needs a Brave key; has a free tier).
    Brave,
}

impl Lookup {
    pub const ALL: [Self; 5] = [
        Self::Wikipedia,
        Self::GoogleViaGemini,
        Self::ClaudeWebSearch,
        Self::Brave,
        Self::None,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Nothing (model description only)",
            Self::Wikipedia => "Wikipedia (free, no key)",
            Self::GoogleViaGemini => "Google Search via Gemini",
            Self::ClaudeWebSearch => "Web search via Claude",
            Self::Brave => "Brave Search API",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct XraySettings {
    /// Vision model that names and describes the clicked thing.
    pub describer: Reader,
    pub model: String,
    pub lookup: Lookup,
    /// Kept in a file of their own; see [`crate::secrets`].
    #[serde(skip_serializing_if = "crate::secrets::kept_apart")]
    pub brave_key: String,
}

impl Default for XraySettings {
    fn default() -> Self {
        Self {
            describer: Reader::OpenAiCompatible,
            model: Reader::OpenAiCompatible.default_model().into(),
            lookup: Lookup::Wikipedia,
            brave_key: String::new(),
        }
    }
}

/// What the reader asked about: one clicked spot, or an area they dragged out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Point(f32, f32),
    Area(NormRect),
}

/// Selections smaller than this share of the page side get some surrounding context.
const MIN_AREA_SIDE: f32 = 0.06;

#[derive(Clone, Debug, Default)]
pub struct Source {
    pub title: String,
    pub url: String,
}

#[derive(Clone, Debug, Default)]
pub struct XrayResult {
    pub name: String,
    pub description: String,
    pub search_query: String,
    /// What the lookup found (article summary or search answer).
    pub details: String,
    pub sources: Vec<Source>,
    /// Lookup failures are shown under the description instead of hiding it.
    pub lookup_error: Option<String>,
}

/// Describes what is at `point` (normalised page coordinates). Blocking.
pub fn inspect(
    page: &RgbaImage,
    target: Target,
    panel: Option<NormRect>,
    xray: &XraySettings,
    translation: &TranslationSettings,
) -> Result<XrayResult, String> {
    let language = &translation.target_language;
    let rules = format!(
        "Describe only what you can actually see; do not guess a specific real place or person unless it is \
         clearly recognisable. If it is a well-known comic character (for example from Disney duck comics), \
         give their usual English name. Reply with only a JSON object: {{\"name\": \"short name in \
         {language}\", \"description\": \"one or two sentences in {language} on what it is and what it is \
         doing in this picture\", \"search_query\": \"a short ENGLISH web search query for it (the \
         character's English name, the kind of object, the landmark...), or an empty string if there is \
         nothing worth looking up\"}}."
    );
    let (crop, prompt) = match target {
        Target::Point(x, y) => {
            let (crop, ring_at) = marked_crop(page, (x, y), panel);
            let prompt = format!(
                "This is part of a comic page. A red ring marks the spot the reader clicked (around {x:.0}% \
                 from the left and {y:.0}% from the top of this image). Identify the thing inside the ring: a \
                 character, object, animal, vehicle, building, place, food, sign or text. {rules}",
                x = ring_at.0 * 100.0,
                y = ring_at.1 * 100.0,
            );
            (crop, prompt)
        }
        Target::Area(area) => {
            let prompt = format!(
                "This image is an area of a comic page that the reader selected because they want to know \
                 what it shows. Identify its main subject (a character, object, animal, vehicle, building, \
                 place, food, sign or text); if it shows several related things, name what ties them \
                 together (a scene, a group, an event). {rules}"
            );
            (area_crop(page, area), prompt)
        }
    };
    let image = providers::prepare(&crop, describer_size(xray.describer, &crop))?;
    let model = xray.model.trim();
    let reply = match xray.describer {
        Reader::Claude => providers::claude(&translation.keys, model, &prompt, Some(&image)),
        Reader::Gemini => providers::gemini(&translation.keys, model, &prompt, Some(&image)),
        Reader::OpenAiCompatible => providers::openai(translation, model, &prompt, Some(&image)),
        Reader::LocalManga => Err("Choose a vision model for the X-ray view in Settings.".into()),
    }?;
    let mut result = parse_description(&reply)?;
    let query = if result.search_query.trim().is_empty() {
        result.name.clone()
    } else {
        result.search_query.clone()
    };
    let lookup = match xray.lookup {
        Lookup::None => Ok((String::new(), Vec::new())),
        Lookup::Wikipedia => wikipedia(&query, iso_code(language).unwrap_or("en")),
        Lookup::GoogleViaGemini => {
            let model = if xray.describer == Reader::Gemini {
                model
            } else {
                "gemini-flash-latest"
            };
            gemini_search(
                &translation.keys,
                model,
                &lookup_prompt(&result, &query, language),
            )
        }
        Lookup::ClaudeWebSearch => {
            let model = if xray.describer == Reader::Claude {
                model
            } else {
                "claude-sonnet-5-5"
            };
            claude_search(
                &translation.keys,
                model,
                &lookup_prompt(&result, &query, language),
            )
        }
        Lookup::Brave => brave(&xray.brave_key, &query),
    };
    match lookup {
        Ok((details, sources)) => {
            result.details = details;
            result.sources = sources;
        }
        Err(e) => result.lookup_error = Some(e),
    }
    result.search_query = query;
    Ok(result)
}

/// The selected area, widened to a minimum size so tiny selections keep some context.
fn area_crop(page: &RgbaImage, area: NormRect) -> RgbaImage {
    let (pw, ph) = (page.width() as f32, page.height() as f32);
    let min_side = MIN_AREA_SIDE * pw.min(ph);
    let (cx, cy) = area.center();
    let half_w = (area.width() * pw).max(min_side) / pw / 2.0;
    let half_h = (area.height() * ph).max(min_side) / ph / 2.0;
    let area = NormRect::new(cx - half_w, cy - half_h, cx + half_w, cy + half_h).clamped();
    let x = ((area.x0 * pw).round() as u32).min(page.width() - 1);
    let y = ((area.y0 * ph).round() as u32).min(page.height() - 1);
    let w = ((area.width() * pw).round() as u32).clamp(1, page.width() - x);
    let h = ((area.height() * ph).round() as u32).clamp(1, page.height() - y);
    image::imageops::crop_imm(page, x, y, w, h).to_image()
}

/// The area to show the model, with a ring drawn around the click; also where the ring is (0..1 of the crop).
fn marked_crop(
    page: &RgbaImage,
    point: (f32, f32),
    panel: Option<NormRect>,
) -> (RgbaImage, (f32, f32)) {
    let (pw, ph) = (page.width() as f32, page.height() as f32);
    let area = match panel {
        Some(p) if p.area() <= MAX_PANEL_AREA && p.contains_point(point.0, point.1) => {
            p.inflate(CONTEXT_MARGIN).clamped()
        }
        _ => {
            // A square in pixels, AREA_SIDE of the shorter side, centred on the click.
            let side = AREA_SIDE * pw.min(ph);
            let (hw, hh) = (side / pw / 2.0, side / ph / 2.0);
            let (cx, cy) = (point.0.clamp(hw, 1.0 - hw), point.1.clamp(hh, 1.0 - hh));
            NormRect::new(cx - hw, cy - hh, cx + hw, cy + hh).clamped()
        }
    };
    let x = ((area.x0 * pw).round() as u32).min(page.width() - 1);
    let y = ((area.y0 * ph).round() as u32).min(page.height() - 1);
    let w = ((area.width() * pw).round() as u32).clamp(1, page.width() - x);
    let h = ((area.height() * ph).round() as u32).clamp(1, page.height() - y);
    let mut crop = image::imageops::crop_imm(page, x, y, w, h).to_image();
    let cx = point.0 * pw - x as f32;
    let cy = point.1 * ph - y as f32;
    let radius = (w.min(h) as f32 * 0.06).max(10.0);
    let thickness = (radius * 0.22).max(3.0);
    draw_ring(&mut crop, cx, cy, radius, thickness);
    (crop, (cx / w as f32, cy / h as f32))
}

fn draw_ring(image: &mut RgbaImage, cx: f32, cy: f32, radius: f32, thickness: f32) {
    let outer = radius + thickness;
    let x0 = (cx - outer).floor().max(0.0) as u32;
    let y0 = (cy - outer).floor().max(0.0) as u32;
    let x1 = ((cx + outer).ceil() as u32).min(image.width());
    let y1 = ((cy + outer).ceil() as u32).min(image.height());
    for y in y0..y1 {
        for x in x0..x1 {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            if d >= radius && d <= outer {
                image.put_pixel(x, y, RING);
            }
        }
    }
}

fn describer_size(reader: Reader, crop: &RgbaImage) -> (u32, u32) {
    match reader {
        Reader::Claude => providers::claude_size(crop.width(), crop.height()),
        _ => providers::long_edge_size(crop, OTHER_MAX_EDGE),
    }
}

fn parse_description(reply: &str) -> Result<XrayResult, String> {
    let json = providers::extract_json(reply, '{', '}')
        .ok_or_else(|| format!("The model did not answer in JSON: {}", reply.trim()))?;
    let value: Value =
        serde_json::from_str(json).map_err(|e| format!("Bad JSON from the model: {e}"))?;
    let field = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let result = XrayResult {
        name: field("name"),
        description: field("description"),
        search_query: field("search_query"),
        ..XrayResult::default()
    };
    if result.name.is_empty() && result.description.is_empty() {
        return Err("The model could not tell what is there".into());
    }
    Ok(result)
}

fn lookup_prompt(result: &XrayResult, query: &str, language: &str) -> String {
    format!(
        "Someone reading a comic clicked on something a vision model described as \"{name}\": {description} \
         Search the web for \"{query}\" and tell them, in {language}, the most interesting facts about it in \
         3 to 5 short sentences (what it is, where it comes from, why it is notable). If it is a fictional \
         comic character, say who created them and where they first appeared. Plain text, no markdown.",
        name = result.name,
        description = result.description,
    )
}

/// Finds the article on English Wikipedia (search queries are usually English), then
/// shows it in the reader's language when that edition has it; falls back to searching
/// the reader's edition directly.
fn wikipedia(query: &str, language: &str) -> Result<(String, Vec<Source>), String> {
    if let Some(key) = wiki_search("en", query)? {
        if language != "en"
            && let Some(local) = wiki_language_link(&key, language)?
            && let Some(found) = wiki_summary(language, &local)?
        {
            return Ok(found);
        }
        if let Some(found) = wiki_summary("en", &key)? {
            return Ok(found);
        }
    }
    if language != "en"
        && let Some(key) = wiki_search(language, query)?
        && let Some(found) = wiki_summary(language, &key)?
    {
        return Ok(found);
    }
    Err(format!("Wikipedia has no article for \"{query}\""))
}

fn wiki_search(language: &str, query: &str) -> Result<Option<String>, String> {
    let search = providers::get_json(
        crate::http::agent()
            .get(&format!(
                "https://{language}.wikipedia.org/w/rest.php/v1/search/page"
            ))
            .query("q", query)
            .query("limit", "1"),
        "Wikipedia",
    )?;
    Ok(search
        .pointer("/pages/0/key")
        .and_then(Value::as_str)
        .map(str::to_string))
}

/// The title of the same article in another language edition, if it exists.
fn wiki_language_link(key: &str, language: &str) -> Result<Option<String>, String> {
    let reply = providers::get_json(
        crate::http::agent()
            .get("https://en.wikipedia.org/w/api.php")
            .query("action", "query")
            .query("prop", "langlinks")
            .query("titles", &key.replace('_', " "))
            .query("lllang", language)
            .query("redirects", "1")
            .query("format", "json")
            .query("formatversion", "2"),
        "Wikipedia",
    )?;
    Ok(reply
        .pointer("/query/pages/0/langlinks/0/title")
        .and_then(Value::as_str)
        .map(|t| t.replace(' ', "_")))
}

fn wiki_summary(language: &str, key: &str) -> Result<Option<(String, Vec<Source>)>, String> {
    let base = format!("https://{language}.wikipedia.org");
    let summary = providers::get_json(
        crate::http::agent().get(&format!(
            "{base}/api/rest_v1/page/summary/{}",
            percent_encode(key)
        )),
        "Wikipedia",
    )?;
    let text = summary
        .get("extract")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if text.is_empty() {
        return Ok(None);
    }
    let title = summary.get("title").and_then(Value::as_str).unwrap_or(key);
    let url = summary
        .pointer("/content_urls/desktop/page")
        .and_then(Value::as_str)
        .map_or_else(
            || format!("{base}/wiki/{}", percent_encode(key)),
            str::to_string,
        );
    Ok(Some((
        text.to_string(),
        vec![Source {
            title: format!("Wikipedia: {title}"),
            url,
        }],
    )))
}

fn gemini_search(
    keys: &ApiKeys,
    model: &str,
    prompt: &str,
) -> Result<(String, Vec<Source>), String> {
    let key = providers::require_key(
        ApiKeys::resolve(&keys.gemini, "GEMINI_API_KEY"),
        "Google Search via Gemini",
        "GEMINI_API_KEY",
    )?;
    let body = json!({
        "contents": [{"role": "user", "parts": [{"text": prompt}]}],
        "tools": [{"google_search": {}}],
    });
    let reply = providers::post_json(
        crate::http::agent()
            .post(&format!("{GEMINI_URL}/{model}:generateContent"))
            .header("x-goog-api-key", &key),
        &body,
        "Google Search via Gemini",
    )?;
    let text: String = reply
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect();
    let sources = reply
        .pointer("/candidates/0/groundingMetadata/groundingChunks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|chunk| {
            let web = chunk.get("web")?;
            Some(Source {
                title: web
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("source")
                    .to_string(),
                url: web.get("uri").and_then(Value::as_str)?.to_string(),
            })
        })
        .take(MAX_SOURCES)
        .collect();
    Ok((text.trim().to_string(), sources))
}

fn claude_search(
    keys: &ApiKeys,
    model: &str,
    prompt: &str,
) -> Result<(String, Vec<Source>), String> {
    let key = providers::require_key(
        ApiKeys::resolve(&keys.claude, "ANTHROPIC_API_KEY"),
        "Claude web search",
        "ANTHROPIC_API_KEY",
    )?;
    let body = json!({
        "model": model,
        "max_tokens": 4000,
        "messages": [{"role": "user", "content": prompt}],
        "tools": [{"type": CLAUDE_WEB_SEARCH, "name": "web_search", "max_uses": 3}],
    });
    let reply = providers::post_json(
        crate::http::agent()
            .post(ANTHROPIC_URL)
            .header("x-api-key", &key)
            .header("anthropic-version", ANTHROPIC_VERSION),
        &body,
        "Claude web search",
    )?;
    if reply.get("stop_reason").and_then(Value::as_str) == Some("refusal") {
        return Err("Claude declined to look this up".into());
    }
    let blocks = reply
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let text: String = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    let mut sources: Vec<Source> = Vec::new();
    for citation in blocks
        .iter()
        .filter_map(|b| b.get("citations").and_then(Value::as_array))
        .flatten()
    {
        if let Some(url) = citation.get("url").and_then(Value::as_str)
            && !sources.iter().any(|s| s.url == url)
        {
            sources.push(Source {
                title: citation
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or(url)
                    .to_string(),
                url: url.to_string(),
            });
        }
    }
    sources.truncate(MAX_SOURCES);
    Ok((text.trim().to_string(), sources))
}

fn brave(stored_key: &str, query: &str) -> Result<(String, Vec<Source>), String> {
    let key = providers::require_key(
        ApiKeys::resolve(stored_key, "BRAVE_SEARCH_API_KEY"),
        "Brave Search",
        "BRAVE_SEARCH_API_KEY",
    )?;
    let reply = providers::get_json(
        crate::http::agent()
            .get(BRAVE_URL)
            .query("q", query)
            .query("count", "5")
            .header("X-Subscription-Token", &key)
            .header("Accept", "application/json"),
        "Brave Search",
    )?;
    let results: Vec<&Value> = reply
        .pointer("/web/results")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_SOURCES)
        .collect();
    let details = results
        .first()
        .and_then(|r| r.get("description").and_then(Value::as_str))
        .map(strip_tags)
        .unwrap_or_default();
    let sources = results
        .iter()
        .filter_map(|r| {
            Some(Source {
                title: strip_tags(r.get("title").and_then(Value::as_str)?),
                url: r.get("url").and_then(Value::as_str)?.to_string(),
            })
        })
        .collect();
    Ok((details, sources))
}

fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

/// Percent-encodes everything outside the URL-safe set (for paths and query values).
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub fn google_search_url(query: &str) -> String {
    format!("https://www.google.com/search?q={}", percent_encode(query))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_is_drawn_around_the_click() {
        let page = RgbaImage::from_pixel(1000, 1400, image::Rgba([255, 255, 255, 255]));
        let (crop, at) = marked_crop(&page, (0.5, 0.5), None);
        assert_eq!(crop.width(), 450);
        assert!((at.0 - 0.5).abs() < 0.01 && (at.1 - 0.5).abs() < 0.01);
        let red = crop.pixels().filter(|p| **p == RING).count();
        assert!(red > 100);
        // The clicked point itself stays visible.
        assert_ne!(*crop.get_pixel(225, 225), RING);
    }

    #[test]
    fn click_near_the_edge_keeps_the_crop_inside_the_page() {
        let page = RgbaImage::new(800, 1200);
        let (crop, at) = marked_crop(&page, (0.02, 0.98), None);
        assert_eq!((crop.width(), crop.height()), (360, 360));
        assert!(at.0 < 0.2 && at.1 > 0.8);
    }

    #[test]
    fn panel_is_used_when_it_holds_the_click() {
        let page = RgbaImage::new(1000, 1000);
        let panel = NormRect::new(0.1, 0.1, 0.5, 0.4);
        let (crop, _) = marked_crop(&page, (0.3, 0.2), Some(panel));
        assert_eq!((crop.width(), crop.height()), (440, 340));
    }

    #[test]
    fn area_selection_is_cropped_and_widened_when_tiny() {
        let page = RgbaImage::new(1000, 2000);
        let crop = area_crop(&page, NormRect::new(0.1, 0.1, 0.5, 0.3));
        assert_eq!(crop.dimensions(), (400, 400));
        let tiny = area_crop(&page, NormRect::new(0.5, 0.5, 0.51, 0.505));
        assert_eq!(tiny.dimensions(), (60, 60));
    }

    #[test]
    fn parses_fenced_description() {
        let r = parse_description(
            "```json\n{\"name\": \"Empire State Building\", \"description\": \"A skyscraper.\", \"search_query\": \"Empire State Building\"}\n```",
        )
        .unwrap();
        assert_eq!(r.name, "Empire State Building");
        assert_eq!(r.search_query, "Empire State Building");
    }

    #[test]
    fn encodes_queries() {
        assert_eq!(
            percent_encode("Kaczor Donald & co"),
            "Kaczor%20Donald%20%26%20co"
        );
        assert_eq!(strip_tags("<strong>Duck</strong> &amp; co"), "Duck & co");
    }

    /// Live call to Wikipedia: `cargo test wikipedia_lookup -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn wikipedia_lookup() {
        for (query, language) in [
            ("Manhattan Municipal Building", "pl"),
            ("Scrooge McDuck", "pl"),
        ] {
            let (text, sources) = wikipedia(query, language).unwrap();
            println!(
                "{query}: {} | {}",
                sources[0].title,
                &text.chars().take(160).collect::<String>()
            );
        }
    }

    /// Live run against a local Ollama: `PANELTRAIL_TEST_COMIC=... cargo test xray_on_real_comic -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn xray_on_real_comic() {
        let Ok(comic) = std::env::var("PANELTRAIL_TEST_COMIC") else {
            return;
        };
        let archive = crate::archive::ComicArchive::open(std::path::Path::new(&comic)).unwrap();
        let page = archive.load_page(0).unwrap();
        let xray = XraySettings::default();
        let translation = TranslationSettings {
            target_language: "Polish".into(),
            ..TranslationSettings::default()
        };
        for point in [
            Target::Point(0.5, 0.35),
            Target::Area(NormRect::new(0.03, 0.66, 0.97, 0.97)),
        ] {
            let started = std::time::Instant::now();
            match inspect(&page, point, None, &xray, &translation) {
                Ok(r) => println!(
                    "{point:?} in {:?}\n  name: {}\n  description: {}\n  query: {}\n  details: {}\n  sources: {:?}\n  lookup error: {:?}",
                    started.elapsed(),
                    r.name,
                    r.description,
                    r.search_query,
                    r.details.chars().take(200).collect::<String>(),
                    r.sources.iter().map(|s| &s.url).collect::<Vec<_>>(),
                    r.lookup_error
                ),
                Err(e) => println!("{point:?}: error {e}"),
            }
        }
    }
}
