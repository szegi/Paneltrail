//! What the reader wrote about a comic: its title, number, publisher and year, for the captions
//! of cards, pins, clips and cut-outs. It is kept beside the settings; the comic's file stays as
//! it is.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnDetails {
    pub title: String,
    pub number: String,
    pub publisher: String,
    pub year: String,
}

impl OwnDetails {
    pub fn is_empty(&self) -> bool {
        let all = [&self.title, &self.number, &self.publisher, &self.year];
        all.iter().all(|text| text.trim().is_empty())
    }

    /// "Title #3 (Publisher, 1998)", or `None` if nothing was written. `otherwise` stands in for
    /// a title that was left out.
    pub fn name(&self, otherwise: &str) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let own = self.title.trim();
        let mut name = if own.is_empty() { otherwise } else { own }.to_owned();
        let number = self.number.trim().trim_start_matches('#');
        if !number.is_empty() {
            name += &format!(" #{number}");
        }
        let from = [self.publisher.trim(), self.year.trim()];
        let from: Vec<&str> = from.into_iter().filter(|text| !text.is_empty()).collect();
        if !from.is_empty() {
            name += &format!(" ({})", from.join(", "));
        }
        Some(name)
    }
}

/// By the ids of the comics, so that they are known under another name too.
type All = BTreeMap<String, OwnDetails>;

static ALL: LazyLock<Mutex<All>> = LazyLock::new(|| Mutex::new(crate::state::read_json(&file())));

fn file() -> PathBuf {
    let folder = crate::state::data_dir().join("config");
    folder.join("comic_details.json")
}

fn all() -> MutexGuard<'static, All> {
    ALL.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn of(id: &str) -> OwnDetails {
    all().get(id).cloned().unwrap_or_default()
}

/// Says whether they are on the disk. Starts from the file: another window may have written to it.
pub fn keep(id: &str, details: OwnDetails) -> bool {
    let mut all = all();
    let file = file();
    if file.exists() {
        let known = std::mem::replace(&mut *all, crate::state::read_json(&file));
        if !file.exists() {
            // It could not be read and was put aside.
            *all = known;
        }
    }
    if details.is_empty() {
        all.remove(id);
    } else {
        all.insert(id.to_owned(), details);
    }
    let text = serde_json::to_string_pretty(&*all).unwrap_or_default();
    crate::state::write_file(&file, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caption_names_what_was_written() {
        let mut own = OwnDetails::default();
        assert_eq!(own.name("scan_03"), None);
        own.year = " 1998 ".into();
        assert_eq!(own.name("scan_03").as_deref(), Some("scan_03 (1998)"));
        own.title = "Night".into();
        own.number = "#3".into();
        own.publisher = "Moon Press".into();
        let name = own.name("scan_03");
        assert_eq!(name.as_deref(), Some("Night #3 (Moon Press, 1998)"));
    }
}
