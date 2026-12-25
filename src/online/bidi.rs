//! Text with Arabic or Hebrew in it, laid out in reading order. egui shapes the letters of a word
//! but puts runs left to right, so words of right-to-left text came out backwards. Here the text
//! is put in visual order first, each right-to-left word as a piece of its own.

use crate::lang::tr;
use egui::text::{LayoutJob, TextFormat};
use unicode_bidi::BidiInfo;

fn has_rtl(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(c as u32,
            0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
    })
}

/// The pieces of one line in the order they are drawn from left to right.
fn visual_pieces(line: &str) -> Vec<String> {
    let info = BidiInfo::new(line, None);
    let Some(paragraph) = info.paragraphs.first() else {
        return vec![line.to_string()];
    };
    let (levels, runs) = info.visual_runs(paragraph, paragraph.range.clone());
    let mut pieces = Vec::new();
    for run in runs {
        let text = &line[run.clone()];
        if levels[run.start].is_rtl() {
            let mut words = Vec::new();
            let mut word = String::new();
            for c in text.chars() {
                if c.is_whitespace() != word.chars().next().is_some_and(char::is_whitespace)
                    && !word.is_empty()
                {
                    words.push(std::mem::take(&mut word));
                }
                word.push(c);
            }
            if !word.is_empty() {
                words.push(word);
            }
            pieces.extend(words.into_iter().rev());
        } else {
            pieces.push(text.to_string());
        }
    }
    pieces
}

/// The text as egui is to draw it: as it is, or in pieces when it holds right-to-left words.
pub fn text(
    ui: &egui::Ui,
    text: &str,
    style: egui::TextStyle,
    color: egui::Color32,
) -> egui::WidgetText {
    let text = text.trim();
    if !has_rtl(text) {
        return egui::RichText::new(tr(text))
            .text_style(style)
            .color(color)
            .into();
    }
    let format = TextFormat {
        font_id: style.resolve(ui.style()),
        color,
        ..Default::default()
    };
    // Lines are broken here, in reading order, and each is then turned around on its own.
    // Turning the whole paragraph first would let egui break it from the wrong end.
    let width = ui.available_width().max(40.0);
    let fits = |candidate: &str| {
        ui.painter()
            .layout_no_wrap(candidate.to_string(), format.font_id.clone(), color)
            .size()
            .x
            <= width
    };
    let mut job = LayoutJob::default();
    let mut first = true;
    for paragraph in text.lines() {
        for line in break_lines(paragraph, &fits) {
            if !first {
                push(&mut job, "\n", &format);
            }
            first = false;
            for piece in visual_pieces(&line) {
                push(&mut job, &piece, &format);
            }
        }
    }
    job.into()
}

/// Breaks a paragraph into lines that `fits` accepts, at spaces, keeping reading order.
/// A single word too wide for a line gets a line of its own.
fn break_lines(paragraph: &str, fits: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in paragraph.split_whitespace() {
        if line.is_empty() {
            line.push_str(word);
            continue;
        }
        let candidate = format!("{line} {word}");
        if fits(&candidate) {
            line = candidate;
        } else {
            lines.push(std::mem::replace(&mut line, word.to_string()));
        }
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// Adds a piece as a section of its own. `LayoutJob::append` would join it to the one before,
/// and egui would then shape the words together again, in the wrong order.
fn push(job: &mut LayoutJob, piece: &str, format: &TextFormat) {
    use egui::epaint::text::{ByteIndex, LayoutSection};
    let start = job.text.len();
    job.text.push_str(piece);
    job.sections.push(LayoutSection {
        leading_space: 0.0,
        byte_range: ByteIndex(start)..ByteIndex(job.text.len()),
        format: format.clone(),
    });
}

/// Ordinary text in the colour of the theme.
pub fn plain(ui: &egui::Ui, value: &str) -> egui::WidgetText {
    text(ui, value, egui::TextStyle::Body, ui.visuals().text_color())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_to_left_words_turn_around() {
        // "A message from the future": the first word is drawn rightmost.
        assert_eq!(
            visual_pieces("رسالة من المستقبل"),
            vec!["المستقبل", " ", "من", " ", "رسالة"]
        );
        assert_eq!(visual_pieces("Tom & Jerry"), vec!["Tom & Jerry"]);
        assert!(!has_rtl("ワンピース"));
    }

    #[test]
    fn long_text_breaks_before_it_turns_around() {
        // Lines of at most 11 bytes: the first words of the sentence stay on the first line.
        let fits = |line: &str| line.len() <= 11;
        let lines = break_lines("واحد اثنان ثلاثة أربعة", &fits);
        assert_eq!(lines, vec!["واحد", "اثنان", "ثلاثة", "أربعة"]);
        let lines = break_lines("one two three four", &fits);
        assert_eq!(lines, vec!["one two", "three four"]);
        assert_eq!(break_lines("", &fits), vec![String::new()]);
    }

    #[test]
    fn numbers_and_latin_keep_their_order_inside() {
        let pieces = visual_pieces("الفصل 259 - النهاية");
        assert!(pieces.contains(&"259".to_string()));
        assert_eq!(pieces.first().map(String::as_str), Some("النهاية"));
    }
}
