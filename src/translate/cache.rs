//! On-disk translation cache, one JSON file per comic under `config/translations/`,
//! so a page is only paid for once per reader/engine/language combination.

use super::PageTranslation;
use crate::identity;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

type Entries = HashMap<String, PageTranslation>;

pub struct TranslationCache {
    file: PathBuf,
    entries: Entries,
}

impl TranslationCache {
    pub fn for_comic(comic: &Path) -> Self {
        let folder = crate::state::AppState::path().with_file_name("translations");
        Self::in_folder(comic, &folder)
    }

    fn in_folder(comic: &Path, folder: &Path) -> Self {
        let file = folder.join(format!("{}.json", identity::comic_id(comic)));
        // Files from before comics were recognised by name and size.
        let by_path = identity::fnv1a(comic.to_string_lossy().as_bytes());
        let old_file = folder.join(format!("{by_path:016x}.json"));
        let entries = crate::state::read_json(if file.exists() { &file } else { &old_file });
        Self { file, entries }
    }

    /// Every page and fingerprint that has a translation.
    pub fn pages(&self) -> Vec<(usize, String)> {
        self.entries
            .keys()
            .filter_map(|key| {
                let (page, fingerprint) = key.split_once('|')?;
                Some((page.parse().ok()?, fingerprint.to_owned()))
            })
            .collect()
    }

    pub fn get(&self, page: usize, fingerprint: &str) -> Option<PageTranslation> {
        self.entries.get(&key(page, fingerprint)).cloned()
    }

    /// Adds to what is in the file: another window, or a translation that was on its way when the
    /// comic was opened again, may have written pages since it was read.
    pub fn put(&mut self, page: usize, fingerprint: &str, translation: PageTranslation) {
        static WRITING: Mutex<()> = Mutex::new(());
        let _held = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        let in_file: Entries = crate::state::read_json(&self.file);
        self.entries.extend(in_file);
        self.entries.insert(key(page, fingerprint), translation);
        if let Some(parent) = self.file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&self.entries) {
            crate::state::write_file(&self.file, &json);
        }
    }
}

fn key(page: usize, fingerprint: &str) -> String {
    format!("{page}|{fingerprint}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("paneltrail-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    fn pages(folder: &Path) -> usize {
        TranslationCache::in_folder(Path::new("a.cbz"), folder)
            .pages()
            .len()
    }

    #[test]
    fn a_late_translation_does_not_cost_newer_ones() {
        let folder = folder("late-translation");
        let open = || TranslationCache::in_folder(Path::new("a.cbz"), &folder);
        let (mut before, mut after) = (open(), open());
        after.put(1, "x", PageTranslation::default());
        before.put(2, "x", PageTranslation::default());
        assert_eq!(pages(&folder), 2);
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn a_damaged_file_is_kept() {
        let folder = folder("damaged-translation");
        let mut cache = TranslationCache::in_folder(Path::new("a.cbz"), &folder);
        cache.put(1, "x", PageTranslation::default());
        fs::write(&cache.file, "{ half").unwrap();
        // What this window still knows is written again.
        cache.put(2, "x", PageTranslation::default());
        assert_eq!(pages(&folder), 2);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        let _ = fs::remove_dir_all(folder);
    }
}
