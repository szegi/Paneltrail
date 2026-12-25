//! Files that were being written when the program was stopped by force. They are noted while they
//! are written, and what is left of them is removed at the next start.

use crate::state::{self, AppState};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Nobody writes to a file that did not change for this long.
const QUIET: Duration = Duration::from_secs(600);

static WRITING: Mutex<()> = Mutex::new(());

fn list() -> PathBuf {
    AppState::path().with_file_name("paneltrail_unfinished.json")
}

fn change(change: impl FnOnce(&mut Vec<PathBuf>)) {
    if cfg!(test) {
        return;
    }
    let _one = WRITING.lock();
    let mut files: Vec<PathBuf> = state::read_json(&list());
    let before = files.clone();
    change(&mut files);
    if files != before
        && let Ok(text) = serde_json::to_string(&files)
    {
        state::write_file(&list(), &text);
    }
}

/// Notes a draft for as long as this is there.
pub(super) struct Note(PathBuf);

impl Note {
    pub(super) fn new(draft: &Path) -> Self {
        change(|files| files.push(draft.to_owned()));
        Self(draft.to_owned())
    }
}

impl Drop for Note {
    fn drop(&mut self) {
        change(|files| files.retain(|file| *file != self.0));
    }
}

/// Removes what an earlier run left behind. Another window may be writing right now.
pub fn clean_up() {
    if !list().exists() {
        return;
    }
    change(|files| files.retain(|file| !remove(file)));
}

/// Says whether there is nothing left to remove.
fn remove(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    if !name.contains(".unfinished.") {
        return true;
    }
    let Ok(data) = file.metadata() else {
        // A drive that is not there now may come back.
        return file.parent().is_some_and(Path::is_dir);
    };
    let quiet = data.modified().ok().and_then(|then| then.elapsed().ok());
    quiet.is_some_and(|quiet| quiet > QUIET) && std::fs::remove_file(file).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_drafts_are_removed() {
        let name = format!("paneltrail-draft-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let draft = folder.join("a.unfinished.mp4");
        let other = folder.join("a.mp4");
        for file in [&draft, &other] {
            std::fs::write(file, "x").unwrap();
        }
        assert!(!remove(&draft), "it may still be written");
        let old = std::time::SystemTime::now() - 2 * QUIET;
        let file = std::fs::File::options().write(true).open(&draft).unwrap();
        file.set_modified(old).unwrap();
        drop(file);
        assert!(remove(&draft) && !draft.exists());
        assert!(remove(&other) && other.exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
