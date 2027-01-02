//! Remembers which comics were read and where reading stopped.

use crate::identity::comic_id;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Older comics drop off the end of the list. It is far more than anyone reads: a comic that
/// drops off counts as unread, and its place is lost.
const MOST_COMICS: usize = 50_000;
/// How far a comic marked as read counts as opened when its number of pages is not known.
const ALL_PAGES: usize = u32::MAX as usize;

/// How many pages are seen at once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpreadMode {
    #[default]
    Single,
    Double,
    /// The pages one under another in a strip to scroll through, as webtoons are read.
    Scroll,
}

impl SpreadMode {
    /// The one that the key for it goes to.
    pub fn next(self) -> Self {
        match self {
            Self::Single => Self::Double,
            Self::Double => Self::Scroll,
            Self::Scroll => Self::Single,
        }
    }
}

/// How a comic is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub layout: SpreadMode,
    /// Read from right to left.
    pub rtl: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(with = "crate::any_path")]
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
    /// Marked as read in the library instead of opened here, so it is no part of what was read
    /// lately.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub marked: bool,
    /// How far down the page reading stopped, from 0 to 1: pages of webtoons may be many
    /// windows high.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub part: f32,
    /// How it was shown when it was read last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<View>,
    /// How many panels of that page were uncovered under the spoiler cover.
    #[serde(default, skip_serializing_if = "is_none")]
    pub panels: usize,
    /// When its place changed last, in milliseconds since 1970: of two windows that know the
    /// comic, the later one is right. 0 in the lists of older versions.
    #[serde(default, skip_serializing_if = "is_never")]
    pub at: u64,
}

fn is_never(at: &u64) -> bool {
    *at == 0
}

fn now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as u64)
}

fn is_none(panels: &usize) -> bool {
    *panels == 0
}

fn is_zero(part: &f32) -> bool {
    *part == 0.0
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
        let before = self.entries.iter().find(|e| e.id == id);
        let view = before.and_then(|e| e.view);
        // The open comic is noted at every save, also when nobody has turned a page.
        let at = before.filter(|e| e.at > 0 && (e.page, e.hidden) == (page, hidden));
        let at = at.map_or_else(now, |e| e.at);
        self.entries.retain(|e| e.id != id && e.path != path);
        self.visited.insert(id.clone());
        self.entries.insert(
            0,
            Entry {
                path: crate::identity::lasting(path),
                id,
                page,
                total_pages,
                reached,
                hidden,
                marked: false,
                part: 0.0,
                view,
                panels: 0,
                at,
            },
        );
        self.entries.truncate(MOST_COMICS);
    }

    /// The comics to show as read, with their places in `entries`. Those read incognito are
    /// left out.
    pub fn listed(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.entries.iter().enumerate().filter(|(_, e)| !e.hidden)
    }

    /// The comics opened here, the last one first, with their places in `entries`.
    pub fn recent(&self) -> impl Iterator<Item = (usize, &Entry)> {
        self.listed().filter(|(_, e)| !e.marked)
    }

    /// Counts comics as read to the end, given by their ids and files. One read before keeps
    /// its place in the list; the others are added at its end.
    pub fn mark_read(&mut self, comics: Vec<(String, PathBuf)>) {
        let mut comics: HashMap<String, PathBuf> = comics.into_iter().collect();
        for entry in &mut self.entries {
            if comics.remove(&entry.id).is_none() {
                continue;
            }
            self.visited.insert(entry.id.clone());
            entry.at = now();
            // What was read incognito still does not show as read lately.
            entry.marked |= entry.hidden;
            entry.hidden = false;
            if entry.total_pages > 0 {
                entry.page = entry.total_pages - 1;
                entry.reached = entry.reached.max(entry.page);
            }
        }
        for (id, path) in comics {
            self.visited.insert(id.clone());
            self.entries.push(Entry {
                path,
                id,
                // As if at the end of the shortest comic: its pages were never counted.
                page: 0,
                total_pages: 1,
                reached: ALL_PAGES,
                hidden: false,
                marked: true,
                part: 0.0,
                view: None,
                panels: 0,
                at: now(),
            });
        }
        self.entries.truncate(MOST_COMICS);
    }

    /// Takes a comic off the list. Gives it back for [`History::remember`].
    pub fn forget(&mut self, index: usize) -> Option<(usize, Entry)> {
        if index >= self.entries.len() {
            return None;
        }
        let entry = self.entries.remove(index);
        self.forgotten.push(entry.id.clone());
        Some((index, entry))
    }

    /// Puts comics taken off the list back where they were, from the top down. One that was
    /// opened again since then stays as it is.
    pub fn remember(&mut self, forgotten: Vec<(usize, Entry)>) {
        for (index, entry) in forgotten {
            // No other window may have it any more.
            self.visited.insert(entry.id.clone());
            self.forgotten.retain(|id| *id != entry.id);
            if self.entries.iter().all(|e| e.id != entry.id) {
                self.entries.insert(index.min(self.entries.len()), entry);
            }
        }
    }

    /// The entries of these comics and where they are in the list, for [`History::remember`].
    pub fn entries_of(&self, ids: &[String]) -> Vec<(usize, Entry)> {
        let all = self.entries.iter().enumerate();
        all.filter(|(_, entry)| ids.contains(&entry.id))
            .map(|(index, entry)| (index, entry.clone()))
            .collect()
    }

    /// Takes comics off the list by their ids. Returns where their
    /// files were.
    pub fn forget_comics(&mut self, ids: &[String]) -> Vec<PathBuf> {
        let ids: HashSet<&String> = ids.iter().collect();
        let gone = self.entries.extract_if(.., |e| ids.contains(&e.id));
        let (ids, paths): (Vec<_>, Vec<_>) = gone.map(|e| (e.id, e.path)).unzip();
        self.forgotten.extend(ids);
        paths
    }

    /// Adds what another window of Paneltrail saved meanwhile. Of a comic that both know, the
    /// place that was read last counts, and the furthest page reached is kept. One that was not
    /// read in this window is hidden or shown as the other one left it, and goes if it is not
    /// in the other list any more. `whole` is false if that list could not be read completely.
    pub fn merge(&mut self, other: History, whole: bool) {
        if whole {
            let there: HashSet<&String> = other.entries.iter().map(|e| &e.id).collect();
            let visited = &self.visited;
            self.entries
                .retain(|e| visited.contains(&e.id) || there.contains(&e.id));
        }
        let own = self.entries.iter().enumerate();
        let places: HashMap<String, usize> = own.map(|(i, e)| (e.id.clone(), i)).collect();
        let mut later = Vec::new();
        for entry in other.entries {
            if self.forgotten.contains(&entry.id) {
                continue;
            }
            match places.get(&entry.id) {
                Some(&place) => {
                    let own = &mut self.entries[place];
                    let reached = own.reached.max(entry.reached);
                    let here = self.visited.contains(&entry.id);
                    let hidden = if here { own.hidden } else { entry.hidden };
                    if entry.at > own.at {
                        later.push(entry.clone());
                    }
                    if entry.at > own.at || (entry.at == own.at && !here) {
                        *own = entry;
                    }
                    (own.reached, own.hidden) = (reached, hidden);
                }
                None if entry.at > 0 => later.push(entry),
                None => self.entries.push(entry),
            }
        }
        self.move_up(later);
        self.entries.truncate(MOST_COMICS);
    }

    /// Puts comics that were read in another window where they belong by the time of that.
    fn move_up(&mut self, later: Vec<Entry>) {
        for entry in later.into_iter().rev() {
            let known = self.entries.iter().position(|e| e.id == entry.id);
            if known.is_some() && entry.marked {
                continue;
            }
            let entry = known.map_or(entry, |at| self.entries.remove(at));
            let place = self.entries.iter().position(|e| e.at < entry.at);
            let place = place.filter(|_| !entry.marked);
            self.entries
                .insert(place.unwrap_or(self.entries.len()), entry);
        }
    }

    /// Changes what is known of a comic, and notes when.
    fn change(&mut self, path: &Path, change: impl FnOnce(&mut Entry)) {
        let id = comic_id(path);
        if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
            let before = entry.clone();
            change(entry);
            if *entry != before {
                entry.at = now();
            }
        }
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
        self.change(path, |entry| entry.reached = page);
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

    pub fn set_panels(&mut self, path: &Path, panels: usize) {
        self.change(path, |entry| entry.panels = panels);
    }

    /// The page a comic was left at, and how many of its panels were uncovered.
    pub fn uncovered_of(&self, path: &Path) -> Option<(usize, usize)> {
        let id = comic_id(path);
        let entry = self.entries.iter().find(|e| e.id == id)?;
        (entry.panels > 0).then_some((entry.page, entry.panels))
    }

    pub fn set_view(&mut self, path: &Path, view: View) {
        self.change(path, |entry| entry.view = Some(view));
    }

    /// How a comic was shown last, or else the comic of its series that was read last.
    pub fn view_of(&self, path: &Path) -> Option<View> {
        let id = comic_id(path);
        let own = self.entries.iter().find(|e| e.id == id);
        own.and_then(|e| e.view).or_else(|| {
            let shown = self.entries.iter().filter(|e| e.view.is_some());
            shown
                .into_iter()
                .find(|e| same_series(&e.path, path))
                .and_then(|e| e.view)
        })
    }

    pub fn set_part(&mut self, path: &Path, part: f32) {
        self.change(path, |entry| entry.part = part);
    }

    /// How far down its page reading stopped, from 0 to 1.
    pub fn part_of(&self, path: &Path) -> f32 {
        let id = comic_id(path);
        let entry = self.entries.iter().find(|e| e.id == id);
        let part = entry.map_or(0.0, |e| e.part);
        // The file may have been changed by hand.
        if part.is_finite() {
            part.clamp(0.0, 1.0)
        } else {
            0.0
        }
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

/// Whether two comics lie in the same folder and are of the same series by their names.
pub fn same_series(one: &Path, other: &Path) -> bool {
    one.parent() == other.parent()
        && series_of(one).is_some_and(|key| series_of(other) == Some(key))
}

/// What the comics of one series in a folder have in common, by the name of one of them.
pub fn series_of(path: &Path) -> Option<String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let title = crate::library::title_of(&name);
    let series = crate::series::names_of(&[title.as_str()]).pop().flatten();
    series.map(|name| crate::series::key_of(&name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_keeps_the_way_it_is_shown() {
        let mut history = History::default();
        let manga = View {
            layout: SpreadMode::Double,
            rtl: true,
        };
        let first = Path::new("a/Ronin Ch.001.cbz");
        history.visit(first, 3, 20, false);
        history.set_view(first, manga);
        history.visit(Path::new("a/Saga 1.cbz"), 3, 20, false);
        history.set_view(Path::new("a/Saga 1.cbz"), View::default());
        assert_eq!(
            history.view_of(Path::new("a/Ronin Ch.002.cbz")),
            Some(manga)
        );
        assert_eq!(history.view_of(Path::new("b/Ronin Ch.002.cbz")), None);
        assert_eq!(history.view_of(Path::new("a/Other 1.cbz")), None);
        // Another page of it does not change that.
        history.visit(first, 4, 20, false);
        assert_eq!(history.view_of(first), Some(manga));
    }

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
    fn a_comic_taken_off_by_mistake_comes_back_to_its_place() {
        let mut history = History::default();
        for name in ["a/one.cbz", "a/two.cbz", "a/three.cbz"] {
            history.visit(Path::new(name), 4, 20, false);
        }
        let before = history.entries.clone();
        let taken = history.forget(1).unwrap();
        assert!(history.forget(2).is_none());
        history.remember(vec![taken]);
        assert_eq!(history.entries, before);
        let ids = [comic_id(Path::new("a/one.cbz")), before[1].id.clone()];
        let taken = history.entries_of(&ids);
        history.forget_comics(&ids);
        // Opened again before the way back was taken: that place counts.
        history.visit(Path::new("a/one.cbz"), 9, 20, false);
        history.remember(taken);
        assert_eq!(history.entries.len(), 3);
        assert_eq!(history.page_of(Path::new("a/one.cbz")), 9);
    }

    #[test]
    fn a_long_history_keeps_every_place() {
        let mut history = History::default();
        for n in 0..1000 {
            history.visit(Path::new(&format!("a/{n}.cbz")), 7, 20, false);
        }
        let on_disk = history.clone();
        history.merge(on_disk, true);
        assert_eq!(history.entries.len(), 1000);
        assert_eq!(history.page_of(Path::new("a/0.cbz")), 7);
    }

    #[test]
    fn comics_marked_as_read_are_finished_but_not_read_lately() {
        let (one, two) = (Path::new("a/one.cbz"), Path::new("a/two.cbz"));
        let mut history = History::default();
        history.visit(one, 4, 20, false);
        let read = [one, two].map(|path| (comic_id(path), path.to_owned()));
        history.mark_read(read.to_vec());
        assert_eq!(history.page_of(one), 19);
        assert_eq!((history.start_of(one), history.start_of(two)), (0, 0));
        assert_eq!(history.listed().count(), 2);
        let recent: Vec<String> = history.recent().map(|(_, e)| e.name()).collect();
        assert_eq!(recent, ["one.cbz"]);
        // Its pages are no spoilers any more.
        assert!(history.reached_of(two) > 1000);
        // Opened after all.
        history.visit(two, 3, 30, false);
        assert_eq!(history.recent().count(), 2);
        assert_eq!(history.page_of(two), 3);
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
        own.merge(other, true);
        let names: Vec<String> = own.entries.iter().map(Entry::name).collect();
        assert_eq!(names, ["one.cbz", "two.cbz"]);
        assert_eq!(own.page_of(Path::new("a/one.cbz")), 2);
        assert_eq!(own.reached_of(Path::new("a/one.cbz")), 9);
    }

    #[test]
    fn the_window_that_read_a_comic_last_knows_its_place() {
        let (one, two) = (Path::new("a/one.cbz"), Path::new("a/two.cbz"));
        let mut before = History::default();
        before.visit(one, 3, 60, false);
        before.visit(two, 3, 60, false);
        for entry in &mut before.entries {
            entry.at = 1000;
        }
        let saved = serde_json::to_string(&before).unwrap();
        let window = || serde_json::from_str::<History>(&saved).unwrap();
        let (mut reader, mut idle) = (window(), window());
        reader.visit(one, 50, 60, false);
        idle.merge(reader.clone(), true);
        assert_eq!(idle.page_of(one), 50);
        assert_eq!(idle.entries[0].name(), "one.cbz", "read last");
        // Also if this window had it open before.
        let mut earlier = window();
        earlier.visit(one, 3, 60, false);
        earlier.merge(reader.clone(), true);
        assert_eq!(earlier.page_of(one), 50);
        // Marked as unread in the other window.
        reader.forget_comics(&[comic_id(two)]);
        idle.merge(reader.clone(), true);
        assert_eq!(idle.entries.len(), 1);
        // That list could not be read, which says nothing about its comics.
        idle.merge(History::default(), false);
        assert_eq!(idle.entries.len(), 1);
    }

    #[test]
    fn the_place_in_a_long_page_is_kept() {
        let path = Path::new("a/strip.cbz");
        let mut history = History::default();
        history.visit(path, 2, 5, false);
        history.set_part(path, 0.625);
        let saved = serde_json::to_string(&history).unwrap();
        let mut history: History = serde_json::from_str(&saved).unwrap();
        assert_eq!(history.part_of(path), 0.625);
        history.set_part(path, f32::NAN);
        assert_eq!(history.part_of(path), 0.0);
        assert_eq!(history.part_of(Path::new("a/other.cbz")), 0.0);
    }

    #[test]
    fn comics_marked_as_unread_stay_unread_after_saving() {
        let (one, two) = (Path::new("a/one.cbz"), Path::new("a/two.cbz"));
        let mut history = History::default();
        history.visit(one, 9, 20, false);
        history.visit(two, 29, 30, false);
        let on_disk = history.clone();
        assert_eq!(history.forget_comics(&[comic_id(one)]), [one]);
        history.merge(on_disk, true);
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
        bystander.merge(incognito.clone(), true);
        assert_eq!(bystander.listed().count(), 0);
        shown.merge(incognito, true);
        assert_eq!(shown.listed().count(), 1);
    }
}
