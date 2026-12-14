//! Remembers which comics were read and where reading stopped.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Older comics drop off the end of the list.
const MOST_COMICS: usize = 200;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub path: PathBuf,
    /// Recognises the comic after its file moves; see [`comic_id`].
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

/// Identifies a comic by its file name and size, so moving it to another folder keeps its
/// place and its translations.
pub fn comic_id(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    id_of(&name.to_string_lossy(), size)
}

/// The same for a file whose name and size are known.
pub fn id_of(name: &str, size: u64) -> String {
    format!("{:016x}", fnv1a(format!("{name}|{size}").as_bytes()))
}

pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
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
}
