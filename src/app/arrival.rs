//! What comes before a comic is opened: finding its file and recognising it. Both read from its
//! drive, which may be slow or gone, so the window does not wait for them.

use super::CbzApp;
use crate::loader::Stamp;
use crate::{identity, patient, streamed};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

/// The page to start a comic at. The place reading stopped at is only known once the comic is
/// recognised.
#[derive(Clone, Copy)]
pub(super) enum Start {
    Page(usize),
    /// Where reading stopped, but at the first page again if it was read to the end.
    PlaceOrAgain,
}

/// A comic's file, and by what to tell whether it changed since it was open.
struct Found {
    path: PathBuf,
    stamp: Stamp,
}

/// A comic whose drive has not answered yet.
pub(super) struct Arrival {
    path: PathBuf,
    start: Start,
    /// Where its file is, if it is anywhere.
    answer: Receiver<Option<Found>>,
}

impl CbzApp {
    pub(super) fn open_file(&mut self, path: PathBuf) {
        self.approach(path, Start::PlaceOrAgain, None);
    }

    /// Opens a comic as soon as its file is found. One that was renamed is looked for by its
    /// `id`, if that is given. The comic open now stays until then.
    pub(super) fn approach(&mut self, path: PathBuf, start: Start, id: Option<String>) {
        if self.book.arrival.as_ref().is_some_and(|a| a.path == path) {
            return;
        }
        self.stop_waiting();
        self.library.close();
        let (wanted, ctx) = (path.clone(), self.waker.clone());
        let question = move || find(&wanted, id.as_deref());
        let answer = patient::ask(question, move || ctx.request_repaint());
        match answer.recv_timeout(patient::MOMENT) {
            Ok(found) => self.arrive(&path, start, found),
            Err(_) => {
                self.say(looking_for(&path));
                self.book.arrival = Some(Arrival {
                    path,
                    start,
                    answer,
                });
            }
        }
    }

    /// Takes the answer of a slow drive.
    pub(super) fn hear_of_arrival(&mut self) {
        let Some(arrival) = &self.book.arrival else {
            return;
        };
        let found = match arrival.answer.try_recv() {
            Ok(found) => found,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
        };
        let (path, start) = (arrival.path.clone(), arrival.start);
        self.stop_waiting();
        self.arrive(&path, start, found);
    }

    /// The reader has chosen something else, or the wait is over.
    pub(super) fn stop_waiting(&mut self) {
        // The comic of the last time is not wanted any more either.
        self.book.looking = None;
        if let Some(arrival) = self.book.arrival.take() {
            let said = Some(looking_for(&arrival.path));
            self.chrome.notice.take_if(|n| Some(&*n) == said.as_ref());
            self.chrome.status.take_if(|s| Some(&*s) == said.as_ref());
        }
    }

    fn arrive(&mut self, path: &Path, start: Start, found: Option<Found>) {
        let Some(Found { path, stamp }) = found else {
            self.book.spot = None;
            self.say(format!("Cannot find {}", path.display()));
            return;
        };
        let page = match start {
            Start::Page(page) => page,
            Start::PlaceOrAgain => self.history.start_of(&path),
        };
        self.open_file_at(path, &stamp, page);
    }

    /// Tells something where it is seen: over the open comic, or in place of one.
    fn say(&mut self, text: String) {
        if self.book.path.is_some() {
            self.chrome.notice = Some(text);
        } else {
            self.chrome.status = Some(text);
        }
    }
}

fn looking_for(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    format!("Looking for {}...", name.to_string_lossy())
}

/// Finds and recognises a comic. May take as long as its drive likes.
fn find(path: &Path, id: Option<&str>) -> Option<Found> {
    let path = if path.is_file() || streamed::is_streamed(path) {
        path.to_owned()
    } else {
        identity::renamed_to(path, id?)?
    };
    identity::meet(&path);
    let stamp = Stamp::of(&path);
    Some(Found { path, stamp })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comic_is_found_under_its_new_name_or_not_at_all() {
        let name = format!("paneltrail-arrival-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let (old, new) = (folder.join("old.cbr"), folder.join("new.cbr"));
        std::fs::write(&old, b"a comic that gets another name").unwrap();
        let find = |path: &Path, id| find(path, id).map(|found| found.path);
        assert_eq!(find(&old, None), Some(old.clone()));
        let id = identity::comic_id(&old);

        std::fs::rename(&old, &new).unwrap();
        assert_eq!(find(&old, Some(&id)), Some(new));
        assert_eq!(find(&old, None), None);
        assert_eq!(find(&old, Some("another")), None);

        // Moved to another folder, where the library has met it.
        let (elsewhere, moved) = (folder.join("b"), folder.join("b/new.cbr"));
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::rename(folder.join("new.cbr"), &moved).unwrap();
        assert_eq!(identity::comic_id(&moved), id);
        assert_eq!(find(&old, Some(&id)), Some(moved));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
