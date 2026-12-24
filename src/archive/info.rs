// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! ComicInfo.xml: the series, number, title, bookmarks and reading direction a comic carries.

use quick_xml::Reader;
use quick_xml::events::Event;

#[derive(Debug, Clone, Default)]
pub struct ComicInfo {
    pub series: Option<String>,
    pub number: Option<String>,
    pub title: Option<String>,
    pub volume: Option<String>,
    pub year: Option<String>,
    pub writer: Option<String>,
    pub penciller: Option<String>,
    pub publisher: Option<String>,
    pub genre: Option<String>,
    /// What it is about.
    pub summary: Option<String>,
    /// Chapters and other marked pages: the page, counted from 0, and what it is called.
    pub bookmarks: Vec<(usize, String)>,
    /// Marked as a manga read from right to left (`<Manga>YesAndRightToLeft</Manga>`).
    pub right_to_left: bool,
    /// Marked as one long strip to scroll through (`<Format>Webtoon</Format>`).
    pub long_strip: bool,
}

impl ComicInfo {
    /// Formats a concise header label: "Series #Number", "Series — Title", "Series", or "Title".
    pub fn header_label(&self) -> Option<String> {
        match (&self.series, &self.number, &self.title) {
            (Some(series), Some(num), _) => Some(format!("{series} #{num}")),
            (Some(series), None, Some(title)) if title != series => {
                Some(format!("{series} — {title}"))
            }
            (Some(series), None, _) => Some(series.clone()),
            (None, _, Some(title)) => Some(title.clone()),
            _ => None,
        }
    }
}

pub(super) fn parse_comic_info(bytes: &[u8]) -> Option<ComicInfo> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(true);

    let mut info = ComicInfo::default();
    let mut current_tag: Option<String> = None;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Empty(e)) if e.local_name().as_ref() == b"Page" => {
                info.bookmarks.extend(bookmark(&e));
            }
            Ok(Event::Start(e)) => {
                if e.local_name().as_ref() == b"Page" {
                    info.bookmarks.extend(bookmark(&e));
                }
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                current_tag = Some(name);
            }
            Ok(Event::Text(e)) => {
                if let Some(tag) = current_tag.as_deref()
                    && let Ok(text) = e.unescape()
                {
                    let value = text.trim();
                    if !value.is_empty() {
                        match tag {
                            "Series" => info.series = Some(value.to_string()),
                            "Number" => info.number = Some(value.to_string()),
                            "Title" => info.title = Some(value.to_string()),
                            "Volume" => info.volume = Some(value.to_string()),
                            "Year" => info.year = Some(value.to_string()),
                            "Writer" => info.writer = Some(value.to_string()),
                            "Penciller" => info.penciller = Some(value.to_string()),
                            "Publisher" => info.publisher = Some(value.to_string()),
                            "Genre" => info.genre = Some(value.to_string()),
                            "Summary" => info.summary = Some(value.to_string()),
                            "Manga" => info.right_to_left = value == "YesAndRightToLeft",
                            "Format" => info.long_strip = value.eq_ignore_ascii_case("webtoon"),
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::End(_)) => current_tag = None,
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }

    info.bookmarks.sort();
    if info.series.is_some()
        || info.number.is_some()
        || info.title.is_some()
        || info.writer.is_some()
        || info.summary.is_some()
        || info.right_to_left
        || info.long_strip
        || !info.bookmarks.is_empty()
    {
        Some(info)
    } else {
        None
    }
}

/// `<Page Image="12" Bookmark="Chapter 2" />`
fn bookmark(tag: &quick_xml::events::BytesStart) -> Option<(usize, String)> {
    let value = |name: &str| {
        let attribute = tag.try_get_attribute(name).ok()??;
        Some(attribute.unescape_value().ok()?.trim().to_owned())
    };
    let name = value("Bookmark").filter(|name| !name.is_empty())?;
    Some((value("Image")?.parse().ok()?, name))
}
