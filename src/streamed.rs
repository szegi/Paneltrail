#![cfg_attr(not(feature = "online"), allow(dead_code))]
//! A comic whose pages are still arriving, such as a chapter read online. It is a folder with a
//! `<name>.cbstream` file that says how many pages there are, and a file for each page as it
//! comes. Asking for a page that is not there yet waits for it, and tells whoever fills the
//! folder which page is wanted, so that it comes next.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const EXTENSION: &str = "cbstream";

/// How long a page is waited for before the reader is told it did not come.
const LONGEST_WAIT: Duration = Duration::from_secs(90);

const AGAIN: &str = "Open the chapter again in Read online to go on.";

/// Folders that pages are arriving in now.
static FILLING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn filling() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    FILLING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Kept by whoever brings the pages of a folder. Once it is dropped, nobody waits for those
/// that are missing.
pub struct Filling(PathBuf);

impl Filling {
    pub fn start(folder: &Path) -> Self {
        filling().push(folder.to_owned());
        Self(folder.to_owned())
    }
}

impl Drop for Filling {
    fn drop(&mut self) {
        let mut all = filling();
        if let Some(at) = all.iter().position(|folder| *folder == self.0) {
            all.swap_remove(at);
        }
    }
}

/// Whether a page is there, or is known not to come. If not, it is asked for.
pub fn is_settled(folder: &Path, index: usize) -> bool {
    let settled = page_path(folder, index).is_file()
        || failed_path(folder, index).is_file()
        || !filling().iter().any(|filled| filled == folder);
    if !settled {
        wish(folder, index);
    }
    settled
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub pages: usize,
    /// The ComicInfo.xml of the comic, if it has one.
    pub comic_info: Option<String>,
}

pub fn is_streamed(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

pub fn read_manifest(path: &Path) -> Result<Manifest, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Failed to open file: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("Not a page list: {e}"))
}

pub fn write_manifest(path: &Path, manifest: &Manifest) -> Result<(), String> {
    let json = serde_json::to_vec(manifest).map_err(|e| e.to_string())?;
    write_whole(path, &json)
}

pub fn page_path(folder: &Path, index: usize) -> PathBuf {
    folder.join(format!("{:04}.page", index + 1))
}

pub fn failed_path(folder: &Path, index: usize) -> PathBuf {
    folder.join(format!("{:04}.failed", index + 1))
}

/// Writes a file so that a reader never sees half of it.
pub fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let part = path.with_extension("part");
    std::fs::write(&part, bytes).map_err(|e| format!("Cannot write {}: {e}", part.display()))?;
    std::fs::rename(&part, path).map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

/// Pages asked for and not there yet, oldest first, with the folder they belong to.
static WISHES: Mutex<Vec<(PathBuf, usize)>> = Mutex::new(Vec::new());

fn wish(folder: &Path, index: usize) {
    let mut wishes = WISHES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !wishes.iter().any(|(f, i)| f == folder && *i == index) {
        wishes.push((folder.to_path_buf(), index));
    }
}

/// The pages asked for in this folder, oldest wish first. They are handed over only once.
pub fn take_wishes(folder: &Path) -> Vec<usize> {
    let mut wishes = WISHES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut taken = Vec::new();
    wishes.retain(|(f, i)| {
        let mine = f == folder;
        if mine {
            taken.push(*i);
        }
        !mine
    });
    taken
}

/// The file of a page, once it has arrived.
pub fn page(folder: &Path, index: usize) -> Result<Vec<u8>, String> {
    let started = Instant::now();
    let mut asked = false;
    loop {
        if let Ok(bytes) = std::fs::read(page_path(folder, index)) {
            return Ok(bytes);
        }
        if let Ok(why) = std::fs::read_to_string(failed_path(folder, index)) {
            return Err(format!("Page {} could not be fetched: {why}", index + 1));
        }
        if !filling().iter().any(|filled| filled == folder) {
            // The last one may have come just before.
            return std::fs::read(page_path(folder, index))
                .map_err(|_| format!("Page {} was not fetched. {AGAIN}", index + 1));
        }
        if !asked {
            wish(folder, index);
            asked = true;
        }
        if started.elapsed() > LONGEST_WAIT {
            return Err(format!("Page {} has not arrived yet", index + 1));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_waited_for_and_wished() {
        let folder = std::env::temp_dir().join(format!("pt-stream-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // While nobody brings pages, a missing one is not waited for.
        assert!(is_settled(&folder, 2));
        assert!(page(&folder, 2).unwrap_err().contains("not fetched"));
        let filling = Filling::start(&folder);
        assert!(!is_settled(&folder, 2));
        let filler = {
            let folder = folder.clone();
            std::thread::spawn(move || {
                // Waits until the reader has asked for page 3, then brings it.
                loop {
                    let wishes = take_wishes(&folder);
                    if wishes.contains(&2) {
                        write_whole(&page_path(&folder, 2), b"picture").unwrap();
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            })
        };
        assert_eq!(page(&folder, 2).unwrap(), b"picture");
        filler.join().unwrap();
        assert!(is_settled(&folder, 2));
        drop(filling);
        std::fs::write(failed_path(&folder, 0), "HTTP 404").unwrap();
        assert!(page(&folder, 0).unwrap_err().contains("HTTP 404"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
