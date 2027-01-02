//! Series the reader follows: which chapters they have seen, and how many have come out since.
//! Kept in `config/paneltrail_following.json`.

use super::error::OnlineError;
use super::types::{Chapter, Manga, SourceId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

/// New chapters over all followed series, for the library to show without asking the window.
static NEW_CHAPTERS: AtomicUsize = AtomicUsize::new(0);

pub fn new_chapters() -> usize {
    NEW_CHAPTERS.load(Ordering::Relaxed)
}

/// How long to wait between checks for new chapters.
pub const CHECK_EVERY_SECONDS: i64 = 6 * 60 * 60;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Followed {
    pub source: SourceId,
    pub source_name: String,
    /// The series, without its chapters.
    pub manga: Manga,
    /// The chapters seen so far.
    pub known: BTreeSet<String>,
    /// The highest chapter number seen so far.
    pub latest: Option<f32>,
    pub new: usize,
    pub checked: i64,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Following {
    pub items: Vec<Followed>,
    pub last_check: i64,
    /// The series that were in the file when this window read or wrote it last.
    #[serde(skip)]
    in_file: BTreeSet<(SourceId, String)>,
}

impl Followed {
    fn id(&self) -> (SourceId, String) {
        (self.source.clone(), self.manga.key.clone())
    }
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default()
}

fn highest(chapters: &[Chapter]) -> Option<f32> {
    chapters
        .iter()
        .filter_map(|c| c.chapter_number)
        .fold(None, |best, n| Some(best.map_or(n, |b: f32| b.max(n))))
}

/// The chapters that came out since: not seen before, and not numbered at or below the highest
/// seen, so that a source that renames its chapters does not make old ones look new.
/// The higher of two chapter numbers, either of which may be missing.
fn higher(a: Option<f32>, b: Option<f32>) -> Option<f32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

fn count_new(known: &BTreeSet<String>, latest: Option<f32>, chapters: &[Chapter]) -> usize {
    chapters
        .iter()
        .filter(|c| !known.contains(&c.key))
        .filter(|c| match (c.chapter_number, latest) {
            (Some(n), Some(l)) => n > l,
            _ => true,
        })
        .count()
}

fn slim(manga: &Manga) -> Manga {
    Manga {
        title: manga.title.split_whitespace().collect::<Vec<_>>().join(" "),
        chapters: None,
        description: None,
        ..manga.clone()
    }
}

/// A title as compared between sources: letters and digits only, in lower case.
pub fn same_title(a: &str, b: &str) -> bool {
    let plain = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let (a, b) = (plain(a), plain(b));
    !a.is_empty() && a == b
}

impl Following {
    fn path() -> PathBuf {
        crate::state::data_dir()
            .join("config")
            .join("paneltrail_following.json")
    }

    pub fn load() -> Self {
        let mut following: Self = crate::state::read_json(&Self::path());
        following.note_file();
        following.publish();
        following
    }

    fn note_file(&mut self) {
        self.in_file = self.items.iter().map(Followed::id).collect();
    }

    /// Takes over what another window followed or stopped following since this one looked.
    fn take_in(&mut self, file: Self) {
        let there: BTreeSet<_> = file.items.iter().map(Followed::id).collect();
        self.items
            .retain(|f| there.contains(&f.id()) || !self.in_file.contains(&f.id()));
        let here: BTreeSet<_> = self.items.iter().map(Followed::id).collect();
        let new = |f: &Followed| !here.contains(&f.id()) && !self.in_file.contains(&f.id());
        self.items.extend(file.items.into_iter().filter(new));
    }

    pub fn save(&mut self) {
        if cfg!(test) {
            // Tests work on the list alone, never on the reader's file.
            self.publish();
            return;
        }
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if path.exists() {
            let file = crate::state::read_json(&path);
            // Not if it could not be read and was put aside.
            if path.exists() {
                self.take_in(file);
            }
        }
        if let Ok(json) = serde_json::to_string_pretty(self)
            && crate::state::write_file(&path, &json)
        {
            self.note_file();
        }
        self.publish();
    }

    fn publish(&self) {
        let total = self.items.iter().map(|f| f.new).sum();
        NEW_CHAPTERS.store(total, Ordering::Relaxed);
    }

    pub fn find(&self, source: &str, key: &str) -> Option<usize> {
        self.items
            .iter()
            .position(|f| f.source == source && f.manga.key == key)
    }

    /// Follows a series as it is now: every chapter it has counts as seen.
    pub fn follow(&mut self, source: &str, source_name: &str, manga: &Manga) {
        let chapters = manga.chapters.clone().unwrap_or_default();
        let followed = Followed {
            source: source.into(),
            source_name: source_name.to_string(),
            manga: slim(manga),
            known: chapters.iter().map(|c| c.key.clone()).collect(),
            latest: highest(&chapters),
            new: 0,
            checked: now(),
            error: None,
        };
        match self.find(source, &manga.key) {
            Some(index) => self.items[index] = followed,
            None => self.items.push(followed),
        }
        self.save();
    }

    pub fn unfollow(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
            self.save();
        }
    }

    /// The reader looked at the series: what it has now counts as seen.
    pub fn seen(&mut self, source: &str, manga: &Manga) {
        let Some(index) = self.find(source, &manga.key) else {
            return;
        };
        let chapters = manga.chapters.clone().unwrap_or_default();
        let followed = &mut self.items[index];
        followed
            .known
            .extend(chapters.iter().map(|c| c.key.clone()));
        followed.latest = higher(followed.latest, highest(&chapters));
        followed.new = 0;
        followed.manga = slim(manga);
        self.save();
    }

    /// What a check found for one series.
    pub fn checked(&mut self, source: &str, key: &str, result: Result<Vec<Chapter>, OnlineError>) {
        let Some(index) = self.find(source, key) else {
            return;
        };
        let followed = &mut self.items[index];
        followed.checked = now();
        match result {
            Ok(chapters) => {
                followed.error = None;
                followed.new = count_new(&followed.known, followed.latest, &chapters);
            }
            // Kept as text: it is saved with the list.
            Err(e) => followed.error = Some(e.to_string()),
        }
        self.save();
    }

    /// Follows the series in another source instead, carrying over how far the reader got:
    /// chapters there numbered up to the highest seen count as seen.
    pub fn migrate(&mut self, from: usize, source: &str, source_name: &str, manga: &Manga) {
        let Some(old) = self.items.get(from).cloned() else {
            return;
        };
        let chapters = manga.chapters.clone().unwrap_or_default();
        let known: BTreeSet<String> = chapters
            .iter()
            .filter(|c| match (c.chapter_number, old.latest) {
                (Some(n), Some(l)) => n <= l,
                (_, None) => true,
                (None, Some(_)) => false,
            })
            .map(|c| c.key.clone())
            .collect();
        let latest = old.latest.or_else(|| highest(&chapters));
        let followed = Followed {
            source: source.into(),
            source_name: source_name.to_string(),
            manga: slim(manga),
            new: count_new(&known, latest, &chapters),
            known,
            latest,
            checked: now(),
            error: None,
        };
        self.items.remove(from);
        match self.find(source, &manga.key) {
            Some(index) => self.items[index] = followed,
            None => self.items.push(followed),
        }
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chapter(key: &str, number: f32) -> Chapter {
        Chapter {
            key: key.into(),
            chapter_number: Some(number),
            ..Default::default()
        }
    }

    fn manga(key: &str, chapters: Vec<Chapter>) -> Manga {
        Manga {
            key: key.into(),
            title: "One Piece".into(),
            chapters: Some(chapters),
            ..Default::default()
        }
    }

    #[test]
    fn new_chapters_are_counted_and_then_seen() {
        let mut following = Following::default();
        let first = manga("op", vec![chapter("a", 1.0), chapter("b", 2.0)]);
        following.items.push(Followed {
            source: "en.one".into(),
            manga: first.clone(),
            known: ["a", "b"].iter().map(|s| s.to_string()).collect(),
            latest: Some(2.0),
            ..Default::default()
        });
        let later = vec![chapter("a", 1.0), chapter("b2", 2.0), chapter("c", 3.0)];
        // "b2" is chapter 2 renamed, not a new one.
        assert_eq!(count_new(&following.items[0].known, Some(2.0), &later), 1);
        let item = &mut following.items[0];
        item.new = count_new(&item.known, item.latest, &later);
        assert_eq!(item.new, 1);
        item.known.extend(later.iter().map(|c| c.key.clone()));
        item.latest = higher(item.latest, highest(&later));
        assert_eq!(item.latest, Some(3.0));
        assert_eq!(count_new(&item.known, item.latest, &later), 0);
    }

    #[test]
    fn moving_to_another_source_keeps_how_far_the_reader_got() {
        let mut following = Following {
            items: vec![Followed {
                source: "en.old".into(),
                manga: manga("op", vec![]),
                latest: Some(2.0),
                ..Default::default()
            }],
            ..Default::default()
        };
        let there = manga(
            "one-piece",
            vec![chapter("x1", 1.0), chapter("x2", 2.0), chapter("x3", 3.0)],
        );
        following.migrate(0, "en.new", "New", &there);
        assert_eq!(following.items.len(), 1);
        let moved = &following.items[0];
        assert_eq!(moved.source, "en.new");
        assert_eq!(moved.new, 1);
        assert!(moved.known.contains("x2") && !moved.known.contains("x3"));
        assert!(same_title("One Piece!", "one piece"));
        assert!(!same_title("", ""));
    }
}
