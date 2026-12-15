//! Remembers which comics were read and where reading stopped.

use crate::identity::comic_id;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Older comics drop off the end of the list.
const MOST_COMICS: usize = 200;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    /// Recognises the comic after its file is moved or renamed; see [`comic_id`].
    pub id: String,
    pub page: usize,
    pub total_pages: usize,
    /// The furthest page ever opened; pages before it hold no spoilers.
    #[serde(default)]
    pub reached: usize,
}

impl Entry {
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    }
}

/// Comics from the most to the least recently read.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct History {
    pub entries: Vec<Entry>,
    /// Comics taken off the list in this window, so that merging does not bring them back.
    #[serde(skip)]
    forgotten: Vec<String>,
}

impl History {
    /// Notes the page a comic is open at and moves it to the top of the list.
    pub fn visit(&mut self, path: &Path, page: usize, total_pages: usize) {
        let id = comic_id(path);
        let reached = self.reached_of(path).max(page);
        self.entries.retain(|e| e.id != id && e.path != path);
        self.entries.insert(
            0,
            Entry {
                path: path.to_owned(),
                id,
                page,
                total_pages,
                reached,
            },
        );
        self.entries.truncate(MOST_COMICS);
    }

    /// Takes a comic off the list.
    pub fn forget(&mut self, index: usize) {
        if index < self.entries.len() {
            let entry = self.entries.remove(index);
            self.forgotten.push(entry.id);
        }
    }

    /// Adds what another window of Paneltrail saved meanwhile: comics this one does not know
    /// go below its own, and the furthest page reached is kept.
    pub fn merge(&mut self, other: History) {
        for entry in other.entries {
            if self.forgotten.contains(&entry.id) {
                continue;
            }
            match self.entries.iter_mut().find(|e| e.id == entry.id) {
                Some(own) => own.reached = own.reached.max(entry.reached),
                None => self.entries.push(entry),
            }
        }
        self.entries.truncate(MOST_COMICS);
    }

    /// The furthest page a comic was ever opened at.
    pub fn reached_of(&self, path: &Path) -> usize {
        let id = comic_id(path);
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map_or(0, |e| e.reached.max(e.page))
    }

    pub fn set_reached(&mut self, path: &Path, page: usize) {
        let id = comic_id(path);
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            entry.reached = page;
        }
    }

    /// Where to start a comic that the reader goes on to: at its first page again if it was
    /// read to the end.
    pub fn start_of(&self, path: &Path) -> usize {
        let id = comic_id(path);
        let entry = self.entries.iter().find(|e| e.id == id);
        // Two pages may be open side by side.
        entry
            .filter(|e| e.page + 2 < e.total_pages)
            .map_or(0, |e| e.page)
    }

    /// The page reading stopped at; the first one for a comic not read before.
    pub fn page_of(&self, path: &Path) -> usize {
        let id = comic_id(path);
        self.entries
            .iter()
            .find(|e| e.id == id)
            .map_or(0, |e| e.page)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_comic_keeps_its_own_page() {
        let mut history = History::default();
        history.visit(Path::new("a/one.cbz"), 4, 20);
        history.visit(Path::new("a/two.cbz"), 7, 30);
        history.visit(Path::new("a/one.cbz"), 5, 20);
        assert_eq!(history.entries.len(), 2);
        assert_eq!(history.entries[0].name(), "one.cbz");
        assert_eq!(history.page_of(Path::new("a/one.cbz")), 5);
        assert_eq!(history.page_of(Path::new("a/two.cbz")), 7);
        assert_eq!(history.page_of(Path::new("a/three.cbz")), 0);
        history.visit(Path::new("a/two.cbz"), 29, 30);
        assert_eq!(history.start_of(Path::new("a/one.cbz")), 5);
        assert_eq!(history.start_of(Path::new("a/two.cbz")), 0);
        history.visit(Path::new("a/two.cbz"), 7, 30);
        // Moved to another folder.
        assert_eq!(history.page_of(Path::new("b/two.cbz")), 7);
    }

    #[test]
    fn another_window_adds_its_comics_without_bringing_back_forgotten_ones() {
        let mut other = History::default();
        other.visit(Path::new("a/one.cbz"), 9, 20);
        other.visit(Path::new("a/two.cbz"), 3, 30);
        other.visit(Path::new("a/three.cbz"), 1, 10);
        let mut own = History::default();
        own.visit(Path::new("a/one.cbz"), 2, 20);
        own.visit(Path::new("a/three.cbz"), 1, 10);
        own.forget(0);
        own.merge(other);
        let names: Vec<String> = own.entries.iter().map(Entry::name).collect();
        assert_eq!(names, ["one.cbz", "two.cbz"]);
        assert_eq!(own.page_of(Path::new("a/one.cbz")), 2);
        assert_eq!(own.reached_of(Path::new("a/one.cbz")), 9);
    }
}
