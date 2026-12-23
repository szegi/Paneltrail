//! Pages decoded lately, shared by all that want the same page at about the same time: the
//! reader, the analysis for the guided view and the cleanup, each with a comic of its own, and
//! the reader again when the page is drawn in another size. A page that is being decoded is
//! waited for rather than decoded twice.

use super::ComicArchive;
use crate::loader::Stamp;
use image::DynamicImage;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Bytes of decoded pages kept; the last one is kept whatever its size.
const MOST_BYTES: usize = 128 << 20;
/// Pages kept: those on screen and the next ones are what is asked for again.
const MOST_PAGES: usize = 8;

#[derive(Clone, Debug, PartialEq)]
struct Key {
    comic: PathBuf,
    /// A comic copied over by another one is not the same.
    stamp: Stamp,
    page: usize,
    /// How borders are cut off, which can change meanwhile.
    trim: u8,
}

enum Slot {
    /// Being decoded by some thread.
    Busy,
    Done(Arc<DynamicImage>),
}

#[derive(Default)]
struct Kept {
    /// The last used one at the end.
    pages: Vec<(Key, Slot)>,
}

impl Kept {
    fn take_in(&mut self, key: Key, image: Arc<DynamicImage>) {
        self.pages.push((key, Slot::Done(image)));
        let bytes = |slot: &Slot| match slot {
            Slot::Done(image) => image.as_bytes().len(),
            Slot::Busy => 0,
        };
        loop {
            let done = self
                .pages
                .iter()
                .filter(|(_, s)| matches!(s, Slot::Done(_)));
            let (count, all) = done.fold((0, 0), |(n, b), (_, s)| (n + 1, b + bytes(s)));
            if count <= 1 || (count <= MOST_PAGES && all <= MOST_BYTES) {
                break;
            }
            let oldest = self
                .pages
                .iter()
                .position(|(_, s)| matches!(s, Slot::Done(_)));
            if let Some(at) = oldest {
                self.pages.remove(at);
            }
        }
    }
}

static KEPT: Mutex<Kept> = Mutex::new(Kept { pages: Vec::new() });
/// A page was decoded, or failed to be.
static DONE: Condvar = Condvar::new();

fn lock() -> MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ComicArchive {
    /// The page as [`decode_page`](Self::decode_page) gives it, decoded once for all that ask
    /// for it around the same time.
    pub fn shared_page(&self, index: usize) -> Result<Arc<DynamicImage>, String> {
        let key = Key {
            comic: self.path.clone(),
            stamp: self.stamp,
            page: index,
            trim: crate::trim::code(),
        };
        let mut kept = lock();
        loop {
            let at = kept.pages.iter().position(|(k, _)| *k == key);
            match at.map(|at| &kept.pages[at].1) {
                Some(Slot::Done(image)) => {
                    let image = image.clone();
                    let entry = kept.pages.remove(at.unwrap_or_default());
                    kept.pages.push(entry);
                    return Ok(image);
                }
                Some(Slot::Busy) => {
                    kept = DONE.wait(kept).unwrap_or_else(PoisonError::into_inner);
                }
                None => break,
            }
        }
        kept.pages.push((key.clone(), Slot::Busy));
        drop(kept);
        // Whatever happens, those waiting for it must not wait forever.
        let decoded = catch_unwind(AssertUnwindSafe(|| self.decode_page(index)));
        let mut kept = lock();
        kept.pages
            .retain(|(k, slot)| !(*k == key && matches!(slot, Slot::Busy)));
        let decoded = decoded.map(|result| result.map(Arc::new));
        if let Ok(Ok(image)) = &decoded {
            kept.take_in(key, image.clone());
        }
        drop(kept);
        DONE.notify_all();
        // A failed page is not kept: the next one to ask tries again.
        decoded.unwrap_or_else(|panic| resume_unwind(panic))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Folder, pack, png};
    use super::*;
    use zip::CompressionMethod::Stored;

    fn comic(folder: &Folder, name: &str, pages: u8) -> PathBuf {
        let path = folder.0.join(name);
        let files: Vec<_> = (1..=pages)
            .map(|page| (format!("{page}.png"), png(page * 20)))
            .collect();
        pack(&path, Stored, &files);
        path
    }

    #[test]
    fn a_page_is_decoded_once_for_all_that_want_it() {
        let folder = Folder::new("shared-once");
        let path = comic(&folder, "a.cbz", 3);
        // Each with a comic of its own, as the reader and the analysis have.
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let comic = ComicArchive::open(&path).unwrap();
                    comic.shared_page(1).unwrap()
                })
            })
            .collect();
        let pages: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        assert!(pages.iter().all(|page| Arc::ptr_eq(page, &pages[0])));
        let alone = ComicArchive::open(&path).unwrap().decode_page(1).unwrap();
        assert_eq!(*pages[0], alone, "the same as without sharing");
    }

    #[test]
    fn a_comic_copied_over_is_decoded_again() {
        let folder = Folder::new("shared-copied");
        let path = comic(&folder, "b.cbz", 2);
        let before = ComicArchive::open(&path).unwrap().shared_page(0).unwrap();
        // Other pages, so another length.
        let other = comic(&folder, "other.cbz", 5);
        std::fs::copy(&other, &path).unwrap();
        let after = ComicArchive::open(&path).unwrap().shared_page(0).unwrap();
        assert!(!Arc::ptr_eq(&before, &after));
    }

    /// The analysis may still have the old comic open when the reader has the new one.
    #[cfg(unix)]
    #[test]
    fn pages_of_a_replaced_comic_are_not_taken_for_those_of_the_new_one() {
        let folder = Folder::new("shared-replaced");
        let path = comic(&folder, "d.cbz", 2);
        let old = ComicArchive::open(&path).unwrap();
        let other = folder.0.join("new.cbz");
        let files: Vec<_> = (1..=5)
            .map(|n| (format!("{n}.png"), png(n + 100)))
            .collect();
        pack(&other, Stored, &files);
        std::fs::rename(&other, &path).unwrap();
        let _ = old.shared_page(0);
        let new = ComicArchive::open(&path).unwrap();
        assert_eq!(*new.shared_page(0).unwrap(), new.decode_page(0).unwrap());
    }

    #[test]
    fn a_page_that_fails_is_tried_again_and_nobody_waits_forever() {
        let folder = Folder::new("shared-fails");
        let path = comic(&folder, "c.cbz", 1);
        let comic = ComicArchive::open(&path).unwrap();
        assert!(comic.shared_page(7).is_err());
        assert!(comic.shared_page(7).is_err());
        assert!(comic.shared_page(0).is_ok());
    }

    #[test]
    fn only_the_last_pages_are_kept() {
        let mut kept = Kept::default();
        let key = |page| Key {
            comic: "k.cbz".into(),
            stamp: Stamp::of("nothing here".as_ref()),
            page,
            trim: 0,
        };
        for page in 0..MOST_PAGES + 3 {
            kept.take_in(key(page), Arc::new(DynamicImage::new_rgb8(4, 4)));
        }
        assert_eq!(kept.pages.len(), MOST_PAGES);
        assert_eq!(kept.pages[0].0, key(3), "the oldest went first");
        // One very large page stays alone.
        let large = Arc::new(DynamicImage::new_rgb8(7_000, 7_000));
        kept.take_in(key(99), large);
        assert_eq!(kept.pages.len(), 1);
    }
}
