//! What Aidoku sources and Paneltrail send each other, packed with postcard. The fields and their
//! order follow aidoku-rs (https://github.com/Aidoku/aidoku-rs, MIT License, Copyright (c)
//! 2022-2025 Skittyblock), because postcard keeps no names: a field out of place garbles the rest.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The id of a source, such as `en.mangadex`. Written as a plain string.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SourceId(String);

impl SourceId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for SourceId {
    fn from(id: String) -> Self {
        Self(id)
    }
}

impl From<&str> for SourceId {
    fn from(id: &str) -> Self {
        Self(id.to_owned())
    }
}

impl std::fmt::Display for SourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::borrow::Borrow<str> for SourceId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for SourceId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl std::ops::Deref for SourceId {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl PartialEq<&str> for SourceId {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl PartialEq<String> for SourceId {
    fn eq(&self, other: &String) -> bool {
        &self.0 == other
    }
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum MangaStatus {
    #[default]
    Unknown,
    Ongoing,
    Completed,
    Cancelled,
    Hiatus,
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ContentRating {
    #[default]
    Unknown,
    Safe,
    Suggestive,
    Nsfw,
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Viewer {
    #[default]
    Unknown,
    LeftToRight,
    RightToLeft,
    Vertical,
    Webtoon,
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum UpdateStrategy {
    #[default]
    Always,
    Never,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manga {
    pub key: String,
    pub title: String,
    pub cover: Option<String>,
    pub artists: Option<Vec<String>>,
    pub authors: Option<Vec<String>>,
    pub description: Option<String>,
    pub url: Option<String>,
    pub tags: Option<Vec<String>>,
    pub status: MangaStatus,
    pub content_rating: ContentRating,
    pub viewer: Viewer,
    pub update_strategy: UpdateStrategy,
    pub next_update_time: Option<i64>,
    pub chapters: Option<Vec<Chapter>>,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MangaPageResult {
    pub entries: Vec<Manga>,
    pub has_next_page: bool,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    pub key: String,
    pub title: Option<String>,
    pub chapter_number: Option<f32>,
    pub volume_number: Option<f32>,
    pub date_uploaded: Option<i64>,
    pub scanlators: Option<Vec<String>>,
    pub url: Option<String>,
    pub language: Option<String>,
    pub thumbnail: Option<String>,
    pub locked: bool,
}

impl Chapter {
    /// A name for the chapter such as "Vol. 2 Ch. 11 - The Storm".
    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if let Some(volume) = self.volume_number {
            parts.push(format!("Vol. {}", number(volume)));
        }
        if let Some(chapter) = self.chapter_number {
            parts.push(format!("Ch. {}", number(chapter)));
        }
        let mut label = parts.join(" ");
        if let Some(title) = self.title.as_deref().filter(|t| !t.trim().is_empty()) {
            if !label.is_empty() {
                label.push_str(" - ");
            }
            label.push_str(title.trim());
        }
        if label.is_empty() {
            label = self.key.clone();
        }
        label
    }
}

/// 11 for 11.0, 10.5 for 10.5.
pub fn number(value: f32) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

pub type PageContext = HashMap<String, String>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PageContent {
    Url(String, Option<PageContext>),
    Text(String),
    /// A picture the source made itself, kept in its store.
    Image(i32),
    /// The address of a zip archive and the path of the picture in it.
    Zip(String, String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    pub content: PageContent,
    pub thumbnail: Option<String>,
    pub has_description: bool,
    pub description: Option<String>,
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ListingKind {
    #[default]
    Default,
    List,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub kind: ListingKind,
}

/// A filter as set, as it is sent to the source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FilterValue {
    Text {
        id: String,
        value: String,
    },
    Sort {
        id: String,
        index: i32,
        ascending: bool,
    },
    Check {
        id: String,
        value: i32,
    },
    Select {
        id: String,
        value: String,
    },
    MultiSelect {
        id: String,
        included: Vec<String>,
        excluded: Vec<String>,
    },
    Range {
        id: String,
        from: Option<f32>,
        to: Option<f32>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_ids_are_written_as_plain_strings() {
        let mut settings = std::collections::BTreeMap::new();
        settings.insert(SourceId::from("en.mock"), 1);
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(text, r#"{"en.mock":1}"#);
        let back: std::collections::BTreeMap<SourceId, i32> = serde_json::from_str(&text).unwrap();
        assert_eq!(back, settings);
        assert_eq!(
            serde_json::to_string(&SourceId::from("a.b")).unwrap(),
            r#""a.b""#
        );
    }

    #[test]
    fn chapter_labels() {
        let chapter = Chapter {
            key: "x".into(),
            title: Some("The Storm".into()),
            chapter_number: Some(11.0),
            volume_number: Some(2.0),
            ..Default::default()
        };
        assert_eq!(chapter.label(), "Vol. 2 Ch. 11 - The Storm");
        let bare = Chapter {
            key: "abc".into(),
            chapter_number: Some(10.5),
            ..Default::default()
        };
        assert_eq!(bare.label(), "Ch. 10.5");
    }

    #[test]
    fn pages_keep_their_variant_numbers() {
        // Zip is the fourth variant in aidoku-rs; a picture made by the source comes before it.
        let page = Page {
            content: PageContent::Zip("a".into(), "b".into()),
            thumbnail: None,
            has_description: false,
            description: None,
        };
        assert_eq!(postcard::to_allocvec(&page).unwrap()[0], 3);
    }
}
