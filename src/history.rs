//! Remembers which comics were read and where reading stopped.

use crate::identity::comic_id;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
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
    /// Last read incognito: the place is kept, but the comic is not shown as read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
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
    /// Comics read in this window, which decides whether they are hidden.
    #[serde(skip)]
    visited: HashSet<String>,
}

impl History {
    /// Notes the page a comic is open at and moves it to the top of the list, or takes it out
    /// of sight if it is read incognito.
    pub fn visit(&mut self, path: &Path, page: usize, total_pages: usize, hidden: bool) {
        let id = comic_id(path);
        let reached = self.reached_of(path).max(page);
        self.entries.retain(|e| e.id != id && e.path != path);
        self.visited.insert(id.clone());
        self.entries.insert(
            0,
            Entry {
                path: path.to_owned(),
                id,
                page,
                total_pages,
                reached,
                hidden,
            },
        );
        self.entries.truncate(MOST_COMICS);
    }

    /// The comics to show as read, with their places in `entries`. Those read incognito are
    /// left out.
    pub fn listed(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.entries.iter().enumerate().filter(|(_, e)| !e.hidden)
    }

    /// Takes a comic off the list.
    pub fn forget(&mut self, index: usize) {
        if index < self.entries.len() {
            let entry = self.entries.remove(index);
            self.forgotten.push(entry.id);
        }
    }

    /// Takes comics off the list by their ids. Returns where their
    /// files were.
    pub fn forget_comics(&mut self, ids: &[String]) -> Vec<PathBuf> {
        let gone = self.entries.extract_if(.., |e| ids.contains(&e.id));
        let (ids, paths): (Vec<_>, Vec<_>) = gone.map(|e| (e.id, e.path)).unzip();
        self.forgotten.extend(ids);
        paths
    }

    /// Adds what another window of Paneltrail saved meanwhile: comics this one does not know
    /// go below its own, and the furthest page reached is kept. A comic not read in this window
    /// is hidden or shown as the other one left it.
    pub fn merge(&mut self, other: History) {
        for entry in other.entries {
            if self.forgotten.contains(&entry.id) {
                continue;
            }
            match self.entries.iter_mut().find(|e| e.id == entry.id) {
                Some(own) => {
                    own.reached = own.reached.max(entry.reached);
                    if !self.visited.contains(&entry.id) {
                        own.hidden = entry.hidden;
                    }
                }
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
            .filter(|e| e.page.saturating_add(2) < e.total_pages)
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
    fn a_place_past_any_comic_does_not_overflow() {
        let path = Path::new("far.cbz");
        let mut history = History::default();
        history.visit(path, usize::MAX, 30, false);
        assert_eq!(history.start_of(path), 0, "as if read to the end");
        assert_eq!(history.reached_of(path), usize::MAX);
        let mut progress = crate::fog::Progress::new(history.reached_of(path));
        progress.visit(3, 2);
        assert!(progress.opened(3));
    }

    #[test]
    fn each_comic_keeps_its_own_page() {
        let mut history = History::default();
        history.visit(Path::new("a/one.cbz"), 4, 20, false);
        history.visit(Path::new("a/two.cbz"), 7, 30, false);
        history.visit(Path::new("a/one.cbz"), 5, 20, false);
        assert_eq!(history.entries.len(), 2);
        assert_eq!(history.entries[0].name(), "one.cbz");
        assert_eq!(history.page_of(Path::new("a/one.cbz")), 5);
        assert_eq!(history.page_of(Path::new("a/two.cbz")), 7);
        assert_eq!(history.page_of(Path::new("a/three.cbz")), 0);
        history.visit(Path::new("a/two.cbz"), 29, 30, false);
        assert_eq!(history.start_of(Path::new("a/one.cbz")), 5);
        assert_eq!(history.start_of(Path::new("a/two.cbz")), 0);
        history.visit(Path::new("a/two.cbz"), 7, 30, false);
        // Moved to another folder.
        assert_eq!(history.page_of(Path::new("b/two.cbz")), 7);
    }

    #[test]
    fn another_window_adds_its_comics_without_bringing_back_forgotten_ones() {
        let mut other = History::default();
        other.visit(Path::new("a/one.cbz"), 9, 20, false);
        other.visit(Path::new("a/two.cbz"), 3, 30, false);
        other.visit(Path::new("a/three.cbz"), 1, 10, false);
        let mut own = History::default();
        own.visit(Path::new("a/one.cbz"), 2, 20, false);
        own.visit(Path::new("a/three.cbz"), 1, 10, false);
        own.forget(0);
        own.merge(other);
        let names: Vec<String> = own.entries.iter().map(Entry::name).collect();
        assert_eq!(names, ["one.cbz", "two.cbz"]);
        assert_eq!(own.page_of(Path::new("a/one.cbz")), 2);
        assert_eq!(own.reached_of(Path::new("a/one.cbz")), 9);
    }

    #[test]
    fn comics_marked_as_unread_stay_unread_after_saving() {
        let (one, two) = (Path::new("a/one.cbz"), Path::new("a/two.cbz"));
        let mut history = History::default();
        history.visit(one, 9, 20, false);
        history.visit(two, 29, 30, false);
        let on_disk = history.clone();
        assert_eq!(history.forget_comics(&[comic_id(one)]), [one]);
        history.merge(on_disk);
        assert_eq!((history.page_of(one), history.reached_of(one)), (0, 0));
        assert_eq!(history.page_of(two), 29);
        // Read again from the start.
        history.visit(one, 2, 20, false);
        assert_eq!((history.page_of(one), history.reached_of(one)), (2, 2));
    }

    #[test]
    fn a_comic_read_incognito_keeps_its_place_out_of_sight() {
        let names = |h: &History| h.listed().map(|(_, e)| e.name()).collect::<Vec<_>>();
        let mut history = History::default();
        history.visit(Path::new("a/one.cbz"), 4, 20, false);
        history.visit(Path::new("a/two.cbz"), 7, 30, true);
        assert_eq!(names(&history), ["one.cbz"]);
        assert_eq!(history.listed().next().map(|(place, _)| place), Some(1));
        let saved = serde_json::to_string(&history).unwrap();
        let mut history: History = serde_json::from_str(&saved).unwrap();
        assert_eq!(names(&history), ["one.cbz"]);
        assert_eq!(history.page_of(Path::new("a/two.cbz")), 7);
        assert_eq!(history.start_of(Path::new("a/two.cbz")), 7);
        assert_eq!(history.reached_of(Path::new("a/two.cbz")), 7);
        // Opened again without it.
        history.visit(Path::new("a/two.cbz"), 8, 30, false);
        assert_eq!(names(&history), ["two.cbz", "one.cbz"]);
    }

    #[test]
    fn the_window_that_read_a_comic_decides_whether_it_is_hidden() {
        let path = Path::new("a/one.cbz");
        let mut shown = History::default();
        shown.visit(path, 4, 20, false);
        let saved = serde_json::to_string(&shown).unwrap();
        let mut bystander: History = serde_json::from_str(&saved).unwrap();
        let mut incognito = History::default();
        incognito.visit(path, 5, 20, true);
        bystander.merge(incognito.clone());
        assert_eq!(bystander.listed().count(), 0);
        shown.merge(incognito);
        assert_eq!(shown.listed().count(), 1);
    }
}
