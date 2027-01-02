//! Which comic of a series to go on with, and which come before one.

use super::{Begun, Item, Library, LibrarySettings, MOST_BEGUN, progress, title_of};
use crate::history::{Entry, History, same_series};
use crate::identity::comic_id;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The comics for the row at the top, wherever they are: those that were begun, and what `next`
/// finds after the ones finished last, if it was not read either. `place_of` is asked about few
/// files: it says where a comic is now, if it still is.
pub(super) fn begun(
    history: &History,
    place_of: impl Fn(&Entry) -> Option<PathBuf>,
    next: impl Fn(&Path) -> Option<PathBuf>,
) -> Vec<Begun> {
    let read = |e: &Entry| progress(e.page, e.reached, e.total_pages);
    let mut seen: HashSet<String> = history
        .listed()
        .map(|(_, e)| e)
        .filter(|e| read(e).is_some())
        .map(|e| e.id.clone())
        .collect();
    let mut row = Vec::new();
    let mut looked_after = 0;
    for (_, entry) in history.listed() {
        if row.len() == MOST_BEGUN {
            break;
        }
        match read(entry) {
            Some(part) if part < 1.0 => {
                if let Some(path) = place_of(entry) {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    row.push(Begun {
                        id: entry.id.clone(),
                        title: title_of(&name),
                        path: path.clone(),
                        page: entry.page,
                        total: entry.total_pages,
                    });
                }
            }
            // A whole folder is read for each of these.
            Some(_) if looked_after < MOST_BEGUN => {
                looked_after += 1;
                let found = next(&entry.path).filter(|path| same_series(path, &entry.path));
                let Some(path) = found else { continue };
                let id = comic_id(&path);
                if seen.insert(id.clone()) {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    row.push(Begun {
                        title: title_of(&name),
                        id,
                        path,
                        page: 0,
                        total: 0,
                    });
                }
            }
            _ => {}
        }
    }
    row
}

impl Library {
    /// The comic of a series to go on with: the last one begun, or the one after the last that
    /// was finished. `None` if none was read yet or all were.
    pub(super) fn go_on_with(&self, comics: &[usize]) -> Option<usize> {
        let mut comics = comics.to_vec();
        comics.sort_by_cached_key(|index| self.issue_of(*index));
        let read = |index: &usize| self.read.contains(&self.comics[*index].id);
        let unfinished = |index: &usize| !self.finished.contains(&self.comics[*index].id);
        let last = comics.iter().rposition(read)?;
        let mut after = comics[last..].iter().chain(&comics[..last]);
        after.find(|index| unfinished(index)).copied()
    }

    /// Lets the comic to go on with be selected in the stack that is opened from `items`.
    pub(super) fn find_in_stack(&mut self, key: &str, items: &[Item]) {
        let comics = items.iter().find_map(|item| match item {
            Item::Stack(stack) if stack.key == key => Some(&stack.comics),
            _ => None,
        });
        let Some(index) = comics.and_then(|comics| self.go_on_with(comics)) else {
            return;
        };
        let comic = &self.comics[index];
        // Of several copies the one in the folder that is shown.
        let here = comic.places().find(|(_, folder)| *folder == self.at);
        let path = here.map_or(comic.path.as_path(), |(path, _)| path);
        self.find = Some(path.to_owned());
    }

    /// The comics up to this one in its series and folder that were not read to the end.
    pub(super) fn up_to(&self, index: usize, settings: &LibrarySettings) -> Vec<(String, PathBuf)> {
        let comic = &self.comics[index];
        let (key, Some(_)) = self.series_of(comic, settings) else {
            return Vec::new();
        };
        let here = self.issue_of(index);
        let folder = comic.path.parent();
        let earlier = self.comics.iter().enumerate().filter(|(at, other)| {
            other.path.parent() == folder
                && self.series_of(other, settings).0 == key
                && (*at == index || self.issue_of(*at) < here)
                && !self.finished.contains(&other.id)
        });
        earlier
            .map(|(_, other)| (other.id.clone(), other.path.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::scan;
    use super::*;

    #[test]
    fn the_next_issue_follows_a_finished_one_in_the_row() {
        let mut history = History::default();
        history.visit(Path::new("a/Saga 1.cbz"), 19, 20, false);
        history.visit(Path::new("a/Saga 2.cbz"), 19, 20, false);
        history.visit(Path::new("a/Other.cbz"), 4, 20, false);
        history.visit(Path::new("a/Thorgal 7.cbz"), 19, 20, false);
        let next = |path: &Path| {
            Some(PathBuf::from(match path.to_str()? {
                "a/Saga 1.cbz" => "a/Saga 2.cbz",
                "a/Saga 2.cbz" => "a/Saga 3.cbz",
                // The last of its series: the next one by name is another.
                _ => "a/Zorro 1.cbz",
            }))
        };
        let row = begun(&history, |e| Some(e.path.clone()), next);
        let row: Vec<(&str, usize)> = row.iter().map(|b| (b.title.as_str(), b.total)).collect();
        assert_eq!(row, [("Other", 20), ("Saga 3", 0)]);
    }

    #[test]
    fn a_series_goes_on_after_what_was_read_last() {
        let root = std::env::temp_dir().join(format!("paneltrail-onwards-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for i in 1..=4 {
            std::fs::write(root.join(format!("Saga {i}.cbz")), [i; 5]).unwrap();
        }
        let mut library = Library {
            comics: scan(std::slice::from_ref(&root)).unwrap().comics,
            ..Library::default()
        };
        let all: Vec<usize> = (0..4).collect();
        let id = |library: &Library, issue: usize| {
            let name = format!("Saga {issue}");
            let mut comics = library.comics.iter();
            comics.find(|c| c.title == name).unwrap().id.clone()
        };
        let title = |library: &Library| {
            let index = library.go_on_with(&all);
            index.map(|index| library.comics[index].title.clone())
        };
        assert_eq!(title(&library), None);
        let second = id(&library, 2);
        library.read.insert(second.clone());
        assert_eq!(title(&library).as_deref(), Some("Saga 2"));
        library.finished.insert(second);
        assert_eq!(title(&library).as_deref(), Some("Saga 3"));

        let third = library.comics.iter().position(|c| c.title == "Saga 3");
        let mut marked = library.up_to(third.unwrap(), &LibrarySettings::default());
        marked.sort_by(|a, b| a.1.cmp(&b.1));
        let marked: Vec<PathBuf> = marked.into_iter().map(|(_, path)| path).collect();
        assert_eq!(marked, [root.join("Saga 1.cbz"), root.join("Saga 3.cbz")]);

        for issue in 1..=4 {
            let id = id(&library, issue);
            library.read.insert(id.clone());
            library.finished.insert(id);
        }
        assert_eq!(title(&library), None);
        let _ = std::fs::remove_dir_all(root);
    }
}
