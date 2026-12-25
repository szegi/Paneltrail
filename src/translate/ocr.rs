//! Offline balloon reader for every language but Japanese: the same balloon detector as the
//! manga reader, then PaddleOCR v5 (a line detector plus one small recogniser per script).

use super::TranslatedBubble;
use super::local::{CROP_PADDING, crop, detect_text, group_blocks};
use crate::geometry::NormRect;
use crate::models::{self, ModelPack};
use crate::panels::onnx::{channel_planes, load};
use image::RgbaImage;
use image::imageops::{self, FilterType};
use ort::session::Session;
use ort::value::Tensor;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

const MASK_THRESHOLD: f32 = 0.3;
const BOX_THRESHOLD: f32 = 0.6;
const UNCLIP_RATIO: f32 = 1.5;
const LINE_HEIGHT: u32 = 48;
const LINE_MAX_WIDTH: u32 = 3200;
/// Lines recognised less surely than this are drawings or noise.
const LINE_CONFIDENCE: f32 = 0.5;
/// Lines each recogniser reads when the comic's script is not known yet.
const PROBE_LINES: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Script {
    Latin,
    Cyrillic,
    Korean,
    /// Chinese, which also knows Japanese: used to notice a Japanese page.
    Chinese,
    /// Arabic, Persian and Urdu.
    Arabic,
}

impl Script {
    const ALL: [Self; 5] = [
        Self::Latin,
        Self::Cyrillic,
        Self::Korean,
        Self::Chinese,
        Self::Arabic,
    ];

    fn of(iso: &str) -> Self {
        match iso {
            "ru" | "uk" | "be" | "bg" | "sr" | "mk" => Self::Cyrillic,
            "ko" => Self::Korean,
            "zh" | "ja" => Self::Chinese,
            "ar" | "fa" | "ur" | "ps" | "ug" => Self::Arabic,
            _ => Self::Latin,
        }
    }

    fn is_installed(self) -> bool {
        let (model, config) = self.packs();
        model.is_installed() && config.is_installed()
    }

    fn packs(self) -> (ModelPack, ModelPack) {
        match self {
            Self::Latin => (models::PADDLE_LATIN, models::PADDLE_LATIN_CONFIG),
            Self::Cyrillic => (models::PADDLE_CYRILLIC, models::PADDLE_CYRILLIC_CONFIG),
            Self::Korean => (models::PADDLE_KOREAN, models::PADDLE_KOREAN_CONFIG),
            Self::Chinese => (models::PADDLE_CHINESE, models::PADDLE_CHINESE_CONFIG),
            Self::Arabic => (models::PADDLE_ARABIC, models::PADDLE_ARABIC_CONFIG),
        }
    }
}

#[derive(Default)]
struct Models {
    sessions: HashMap<PathBuf, Session>,
    characters: HashMap<Script, Vec<String>>,
}

pub struct Reading {
    pub bubbles: Vec<TranslatedBubble>,
    /// The text has kana or runs in vertical columns, so Manga OCR would read it better.
    pub japanese: bool,
}

/// Finds and transcribes the text on a page. `language` is an ISO code, or `None` to pick the
/// script whose recogniser is surest about the page.
pub fn read_page(page: &RgbaImage, rtl: bool, language: Option<&str>) -> Result<Reading, String> {
    static MODELS: Mutex<Option<Models>> = Mutex::new(None);
    // Arabic came later: a reader downloaded before it works on without it.
    let arabic = [models::PADDLE_ARABIC, models::PADDLE_ARABIC_CONFIG];
    let needed = models::OFFLINE_READER
        .iter()
        .filter(|p| !arabic.iter().any(|a| a.local_name == p.local_name));
    if !needed.clone().all(ModelPack::is_installed) {
        return Err(format!(
            "The offline reader is not downloaded yet ({} MB). Download it in Settings.",
            crate::analysis::Downloadable::OfflineReader.megabytes()
        ));
    }
    let mut guard = MODELS.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_with(Models::default);

    let detections = detect_text(
        load(&mut state.sessions, &models::COMIC_TEXT_DETECTOR.path())?,
        page,
    )?;
    // Each line with the row it is in, as one row can be found in several pieces.
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut blocks: Vec<(NormRect, Vec<RgbaImage>)> = Vec::new();
    let mut next_row = 0;
    for block in group_blocks(&detections, rtl) {
        let (mut lines, mut row_of) = (Vec::new(), Vec::new());
        for region in &block.texts {
            let region = crop(page, region.inflate(CROP_PADDING).clamped());
            let detector = load(&mut state.sessions, &models::PADDLE_LINES.path())?;
            let found = find_lines(detector, &region)?;
            let last = found.iter().map(|(row, _)| *row).max().unwrap_or(0);
            for (row, line) in found {
                row_of.push(next_row + row);
                lines.push(line);
            }
            next_row += last + 1;
        }
        if !lines.is_empty() {
            blocks.push((block.rect, lines));
            rows.push(row_of);
        }
    }

    let script = match language {
        Some(iso) => Script::of(iso),
        None => surest_script(state, &blocks)?,
    };
    if script == Script::Arabic {
        // The pieces of a row were put left to right; Arabic reads them right to left.
        for ((_, lines), row_of) in blocks.iter_mut().zip(&rows) {
            right_to_left_rows(lines, row_of);
        }
    }
    if !script.is_installed() {
        return Err(format!(
            "The offline reader needs its Arabic part for this comic ({} MB). Download the \
             offline reader again in Settings.",
            models::total_megabytes(&arabic)
        ));
    }
    let (mut upright, mut total) = (0usize, 0usize);
    for line in blocks.iter().flat_map(|(_, lines)| lines) {
        total += 1;
        upright += usize::from(line.height() * 2 > line.width() * 3);
    }
    let vertical = upright * 2 > total;
    let mut bubbles = Vec::with_capacity(blocks.len());
    for (rect, lines) in &blocks {
        let mut texts = Vec::with_capacity(lines.len());
        for line in lines {
            let (text, confidence) = read_line(state, script, line)?;
            if confidence >= LINE_CONFIDENCE && !text.trim().is_empty() {
                texts.push(text.trim().to_string());
            }
        }
        let original = join_lines(&texts, script != Script::Chinese);
        // A lone letter is nearly always a bit of drawing.
        let letters = original.chars().filter(|c| c.is_alphabetic()).count();
        if letters >= 2 || (letters == 1 && script == Script::Chinese) {
            bubbles.push(TranslatedBubble {
                rect: *rect,
                original,
                translation: String::new(),
            });
        }
    }
    let kana = bubbles
        .iter()
        .flat_map(|b| b.original.chars())
        .filter(|c| ('\u{3041}'..='\u{30fa}').contains(c))
        .count();
    Ok(Reading {
        bubbles,
        japanese: vertical || kana >= 3,
    })
}

fn surest_script(
    state: &mut Models,
    blocks: &[(NormRect, Vec<RgbaImage>)],
) -> Result<Script, String> {
    let mut probes: Vec<&RgbaImage> = blocks.iter().flat_map(|(_, lines)| lines).collect();
    probes.sort_by_key(|l| std::cmp::Reverse(l.width() * 100 / l.height().max(1)));
    probes.truncate(PROBE_LINES);
    let mut best = (Script::Latin, f32::MIN);
    for script in Script::ALL.into_iter().filter(|s| s.is_installed()) {
        let mut total = 0.0;
        for line in &probes {
            total += read_line(state, script, line)?.1;
        }
        if total > best.1 {
            best = (script, total);
        }
    }
    Ok(best.0)
}

/// PaddleOCR works on BGR.
fn bgr(image: &RgbaImage) -> RgbaImage {
    let mut out = image.clone();
    for p in out.pixels_mut() {
        p.0.swap(0, 2);
    }
    out
}

/// Cuts a text region into its lines, top to bottom, with the DB line detector.
fn find_lines(
    session: &mut Session,
    region: &RgbaImage,
) -> Result<Vec<(usize, RgbaImage)>, String> {
    let (w, h) = region.dimensions();
    let long = w.max(h) as f32;
    let scale = (long * 2.0).clamp(320.0, 960.0) / long;
    let side = |v: u32| (((v as f32 * scale) / 32.0).round() as u32).max(1) * 32;
    let (dw, dh) = (side(w), side(h));
    let resized = crate::scale::resize(&bgr(region), dw, dh, FilterType::Triangle);
    let input = Tensor::from_array((
        [1usize, 3, dh as usize, dw as usize],
        channel_planes(&resized, [0.485, 0.456, 0.406], [0.229, 0.224, 0.225]).into_boxed_slice(),
    ))
    .map_err(|e| e.to_string())?;
    let outputs = session
        .run(ort::inputs![input])
        .map_err(|e| format!("line detector failed: {e}"))?;
    let (_, map) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|e| e.to_string())?;
    let (sx, sy) = (w as f32 / dw as f32, h as f32 / dh as f32);
    Ok(order_boxes(text_boxes(map, dw as usize, dh as usize))
        .into_iter()
        .map(|(row, [x0, y0, x1, y1])| {
            let x0 = ((x0 * sx).max(0.0) as u32).min(w - 1);
            let y0 = ((y0 * sy).max(0.0) as u32).min(h - 1);
            let x1 = ((x1 * sx).ceil() as u32).clamp(x0 + 1, w);
            let y1 = ((y1 * sy).ceil() as u32).clamp(y0 + 1, h);
            (
                row,
                imageops::crop_imm(region, x0, y0, x1 - x0, y1 - y0).to_image(),
            )
        })
        .collect())
}

/// DB post-processing with upright boxes: connected areas of the text map, grown back to full size.
fn text_boxes(map: &[f32], width: usize, height: usize) -> Vec<[f32; 4]> {
    let mut seen = vec![false; width * height];
    let mut boxes = Vec::new();
    let mut stack = Vec::new();
    for start in 0..width * height {
        if seen[start] || map[start] <= MASK_THRESHOLD {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut x0, mut y0, mut x1, mut y1) = (width, height, 0, 0);
        let (mut sum, mut count) = (0.0f32, 0usize);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % width, i / width);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            sum += map[i];
            count += 1;
            let mut visit = |j: usize| {
                if !seen[j] && map[j] > MASK_THRESHOLD {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < width {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - width);
            }
            if y + 1 < height {
                visit(i + width);
            }
        }
        let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
        if sum / (count as f32) < BOX_THRESHOLD || bw < 3.0 || bh < 3.0 {
            continue;
        }
        let grow = bw * bh * UNCLIP_RATIO / (2.0 * (bw + bh));
        boxes.push([
            x0 as f32 - grow,
            y0 as f32 - grow,
            x1 as f32 + 1.0 + grow,
            y1 as f32 + 1.0 + grow,
        ]);
    }
    boxes
}

/// Turns the pieces of each row around, keeping the rows in their order.
fn right_to_left_rows<T>(lines: &mut [T], row_of: &[usize]) {
    let mut start = 0;
    while start < lines.len() {
        let end = (start..lines.len())
            .find(|&i| row_of[i] != row_of[start])
            .unwrap_or(lines.len());
        lines[start..end].reverse();
        start = end;
    }
}

/// Rows top to bottom, and left to right inside a row, each box with the number of its row.
fn order_boxes(mut boxes: Vec<[f32; 4]>) -> Vec<(usize, [f32; 4])> {
    let middle = |b: &[f32; 4]| (b[1] + b[3]) / 2.0;
    boxes.sort_by(|a, b| middle(a).total_cmp(&middle(b)));
    let mut rows: Vec<Vec<[f32; 4]>> = Vec::new();
    for b in boxes {
        match rows.last_mut() {
            Some(row) if middle(&b) - middle(&row[0]) < (row[0][3] - row[0][1]) * 0.35 => {
                row.push(b)
            }
            _ => rows.push(vec![b]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| a[0].total_cmp(&b[0]));
    }
    rows.into_iter()
        .enumerate()
        .flat_map(|(row, boxes)| boxes.into_iter().map(move |b| (row, b)))
        .collect()
}

/// The text of one line and the recogniser's mean confidence.
fn read_line(
    state: &mut Models,
    script: Script,
    line: &RgbaImage,
) -> Result<(String, f32), String> {
    let (model, config) = script.packs();
    if let std::collections::hash_map::Entry::Vacant(e) = state.characters.entry(script) {
        let yaml = std::fs::read_to_string(config.path())
            .map_err(|e| format!("Cannot read {}: {e}", config.local_name))?;
        e.insert(characters(&yaml));
    }
    let width = (line.width() as f32 * LINE_HEIGHT as f32 / line.height() as f32).ceil() as u32;
    let width = width.clamp(16, LINE_MAX_WIDTH);
    let resized = crate::scale::resize(&bgr(line), width, LINE_HEIGHT, FilterType::Triangle);
    let input = Tensor::from_array((
        [1usize, 3, LINE_HEIGHT as usize, width as usize],
        channel_planes(&resized, [0.5; 3], [0.5; 3]).into_boxed_slice(),
    ))
    .map_err(|e| e.to_string())?;
    let session = load(&mut state.sessions, &model.path())?;
    let outputs = session
        .run(ort::inputs![input])
        .map_err(|e| format!("text recogniser failed: {e}"))?;
    let (shape, scores) = outputs[0]
        .try_extract_tensor::<f32>()
        .map_err(|e| e.to_string())?;
    let (text, confidence) = ctc_decode(scores, shape[2] as usize, &state.characters[&script]);
    let text = if script == Script::Arabic {
        reading_order(&text)
    } else {
        text
    };
    Ok((text, confidence))
}

/// The recogniser reads a line from left to right, so Arabic comes out backwards. As PaddleOCR
/// does, each Arabic letter is turned around, while runs of digits and Latin letters keep their
/// own order.
fn reading_order(text: &str) -> String {
    let kept = |c: char| c.is_ascii_alphanumeric() || " :*./%+-".contains(c);
    let mut units: Vec<String> = Vec::new();
    // Spaces around a run of digits or Latin letters part it from the Arabic beside it, so
    // they turn around with the letters instead of staying stuck to the run.
    let flush = |run: &mut String, units: &mut Vec<String>| {
        let core = run.trim_matches(' ');
        let before = run.len() - run.trim_start_matches(' ').len();
        let after = run.len() - run.trim_end_matches(' ').len();
        units.extend(std::iter::repeat_n(" ".to_string(), before));
        if !core.is_empty() {
            units.push(core.to_string());
            units.extend(std::iter::repeat_n(" ".to_string(), after));
        }
        run.clear();
    };
    let mut run = String::new();
    for c in text.chars() {
        if kept(c) {
            run.push(c);
        } else {
            flush(&mut run, &mut units);
            units.push(c.to_string());
        }
    }
    flush(&mut run, &mut units);
    units.into_iter().rev().collect()
}

/// Greedy CTC: class 0 is blank, then the dictionary, then a space.
fn ctc_decode(scores: &[f32], classes: usize, characters: &[String]) -> (String, f32) {
    let mut text = String::new();
    let (mut sum, mut count, mut previous) = (0.0, 0usize, 0);
    for step in scores.chunks_exact(classes) {
        let (class, score) = step
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map_or((0, 0.0), |(i, s)| (i, *s));
        if class != 0 && class != previous {
            text.push_str(characters.get(class - 1).map_or(" ", String::as_str));
            sum += score;
            count += 1;
        }
        previous = class;
    }
    (text, if count == 0 { 0.0 } else { sum / count as f32 })
}

/// The `character_dict` list of a PaddleOCR `inference.yml`.
fn characters(yaml: &str) -> Vec<String> {
    yaml.lines()
        .skip_while(|l| l.trim() != "character_dict:")
        .skip(1)
        .map_while(|l| l.strip_prefix("  - "))
        .map(|entry| {
            match entry
                .strip_prefix('\'')
                .and_then(|e| e.strip_suffix('\''))
                .filter(|e| !e.is_empty())
            {
                Some(quoted) => quoted.replace("''", "'"),
                None => entry.to_string(),
            }
        })
        .collect()
}

/// Joins a balloon's lines, healing words hyphenated across them.
fn join_lines(lines: &[String], spaced: bool) -> String {
    let mut text = String::new();
    for line in lines {
        let hyphenated = text
            .strip_suffix('-')
            .is_some_and(|t| t.ends_with(char::is_alphabetic))
            && line.starts_with(char::is_alphabetic);
        if hyphenated {
            text.pop();
        } else if spaced && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(line);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_dictionary() {
        let yaml = "PostProcess:\n  character_dict:\n  - '0'\n  - A\n  - ''''\n  - \u{3000}\n";
        assert_eq!(characters(yaml), vec!["0", "A", "'", "\u{3000}"]);
    }

    #[test]
    fn arabic_comes_out_in_reading_order() {
        // As read off the picture, left to right: "مرحبا 25" backwards, with the number whole.
        assert_eq!(reading_order("25 ابحرم"), "مرحبا 25");
        assert_eq!(Script::of("ar"), Script::Arabic);
    }

    #[test]
    fn ctc_collapses_repeats_and_adds_spaces() {
        let chars = vec!["A".to_string(), "B".to_string()];
        let classes = [1usize, 1, 0, 1, 3, 2];
        let mut scores = vec![0.0; classes.len() * 4];
        for (step, class) in classes.iter().enumerate() {
            scores[step * 4 + class] = 1.0;
        }
        assert_eq!(ctc_decode(&scores, 4, &chars), ("AA B".into(), 1.0));
    }

    #[test]
    fn joins_hyphenated_lines() {
        let lines = ["NIE WIE-", "RZĘ", "W TO!"].map(String::from);
        assert_eq!(join_lines(&lines, true), "NIE WIERZĘ W TO!");
    }

    #[test]
    fn orders_words_in_rows() {
        let boxes = vec![
            [50.0, 2.0, 90.0, 12.0],
            [0.0, 20.0, 40.0, 30.0],
            [0.0, 0.0, 40.0, 10.0],
        ];
        let ordered = order_boxes(boxes);
        assert_eq!(ordered[0], (0, [0.0, 0.0, 40.0, 10.0]));
        assert_eq!(ordered[1].1[0], 50.0);
        assert_eq!(ordered[2], (1, [0.0, 20.0, 40.0, 30.0]));
        let mut words = vec!["a", "b", "c", "d"];
        right_to_left_rows(&mut words, &[0, 0, 1, 2]);
        assert_eq!(words, vec!["b", "a", "c", "d"]);
    }

    /// `PANELTRAIL_TEST_COMIC=... cargo test offline_reader_on_comic -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn offline_reader_on_comic() {
        use crate::translate::{Engine, Reader, TranslationSettings, translate_page};
        let Ok(comic) = std::env::var("PANELTRAIL_TEST_COMIC") else {
            return;
        };
        let archive = crate::archive::ComicArchive::open(std::path::Path::new(&comic)).unwrap();
        for source in ["", "Polish"] {
            let settings = TranslationSettings {
                reader: Reader::LocalManga,
                engine: Engine::Nllb,
                source_language: source.into(),
                target_language: "English".into(),
                ..TranslationSettings::default()
            };
            for index in 0..if source.is_empty() { 1 } else { 4 } {
                let page = archive.load_page(index).unwrap();
                let started = std::time::Instant::now();
                let read = read_page(&page, false, (!source.is_empty()).then_some("pl")).unwrap();
                println!(
                    "== page {} source '{source}' {} balloons read in {:?}",
                    index + 1,
                    read.bubbles.len(),
                    started.elapsed()
                );
                let started = std::time::Instant::now();
                match translate_page(&page, &settings, false, &Default::default()) {
                    Ok(t) => {
                        for b in t.bubbles {
                            println!("  {}\n    -> {}", b.original, b.translation);
                        }
                    }
                    Err(e) => println!("  error: {e}"),
                }
                println!("  read and translated in {:?}", started.elapsed());
            }
        }
    }
}
