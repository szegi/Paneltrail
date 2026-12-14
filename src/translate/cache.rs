//! On-disk translation cache, one JSON file per comic under `config/translations/`,
//! so a page is only paid for once per reader/engine/language combination.

use super::PageTranslation;
use crate::identity;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub struct TranslationCache {
    file: PathBuf,
    entries: HashMap<String, PageTranslation>,
}

impl TranslationCache {
    pub fn for_comic(comic: &Path) -> Self {
        let folder = crate::state::AppState::path().with_file_name("translations");
        let file = folder.join(format!("{}.json", identity::comic_id(comic)));
        // Files from before comics were recognised by name and size.
        let by_path = identity::fnv1a(comic.to_string_lossy().as_bytes());
        let old_file = folder.join(format!("{by_path:016x}.json"));
        let entries = [&file, &old_file]
            .into_iter()
            .find_map(|file| serde_json::from_str(&fs::read_to_string(file).ok()?).ok())
            .unwrap_or_default();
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

    pub fn put(&mut self, page: usize, fingerprint: &str, translation: PageTranslation) {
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
