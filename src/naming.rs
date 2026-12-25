//! Names for files that are saved: the window that asks for one starts in the folder used last,
//! with a name that is not taken there.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

static LAST_FOLDER: Mutex<Option<PathBuf>> = Mutex::new(None);

fn last_folder() -> Option<PathBuf> {
    LAST_FOLDER.lock().ok()?.clone().filter(|f| f.is_dir())
}

/// Asks for a folder to save several files in.
pub fn ask_folder() -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(folder) = last_folder() {
        dialog = dialog.set_directory(folder);
    }
    let folder = dialog.pick_folder()?;
    if let Ok(mut last) = LAST_FOLDER.lock() {
        *last = Some(folder.clone());
    }
    Some(folder)
}

/// Asks where to save. `kinds` are the kinds of files, each with its endings.
pub fn ask(name: &str, ending: &str, kinds: &[(&str, &[&str])]) -> Option<PathBuf> {
    let folder = last_folder();
    let mut dialog = rfd::FileDialog::new();
    for (about, endings) in kinds {
        dialog = dialog.add_filter(*about, endings);
    }
    let mut proposed = format!("{name}.{ending}");
    if let Some(folder) = &folder {
        let free = free(folder, name, ending);
        proposed = free
            .file_name()
            .map_or(proposed, |n| n.to_string_lossy().into_owned());
        dialog = dialog.set_directory(folder);
    }
    let path = dialog.set_file_name(proposed).save_file()?;
    if let (Ok(mut last), Some(folder)) = (LAST_FOLDER.lock(), path.parent()) {
        *last = Some(folder.to_owned());
    }
    Some(path)
}

/// A file of this name in the folder, with a number after it if there is one already.
pub fn free(folder: &Path, name: &str, ending: &str) -> PathBuf {
    let plain = folder.join(format!("{name}.{ending}"));
    if !plain.exists() {
        return plain;
    }
    (2..10_000)
        .map(|n| folder.join(format!("{name} ({n}).{ending}")))
        .find(|path| !path.exists())
        .unwrap_or(plain)
}

/// Shows a file in the system's file manager.
pub fn show_in_folder(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let result = {
        use std::os::windows::process::CommandExt;
        // Its own way of quoting: only the path.
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path.display()))
            .spawn()
    };
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn();
    result
        .map(|_| ())
        .map_err(|e| format!("Could not show {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_are_taken_get_a_number() {
        let folder = std::env::temp_dir().join(format!("paneltrail-names-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = free(&folder, "a p1", "png");
        assert_eq!(first, folder.join("a p1.png"));
        std::fs::write(&first, "").unwrap();
        let second = free(&folder, "a p1", "png");
        assert_eq!(second, folder.join("a p1 (2).png"));
        std::fs::write(&second, "").unwrap();
        assert_eq!(free(&folder, "a p1", "png"), folder.join("a p1 (3).png"));
        let _ = std::fs::remove_dir_all(folder);
    }
}
