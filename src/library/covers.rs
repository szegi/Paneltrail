//! Covers are made on a thread of their own, the visible ones first, and kept as small JPEG files.

use super::COVER_PIXELS;
use crate::archive::ComicArchive;
use crate::state::AppState;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

const THREADS: usize = 3;

#[derive(Clone)]
pub(super) struct Job {
    pub(super) id: String,
    pub(super) path: PathBuf,
    /// Its picture is needed now, not only its file for later.
    pub(super) show: bool,
}

#[derive(Default)]
pub(super) struct Queue {
    pub(super) visible: Vec<Job>,
    /// The covers of all others, made while there is nothing better to do.
    pub(super) rest: VecDeque<Job>,
    /// Being made, or finished but not yet picked up.
    pub(super) busy: HashSet<String>,
    /// Only what is on screen is made.
    pub(super) paused: bool,
    pub(super) closed: bool,
}

impl Queue {
    pub(super) fn next(&mut self) -> Option<Job> {
        let job = loop {
            let job = if self.visible.is_empty() {
                if self.paused {
                    return None;
                }
                self.rest.pop_front()?
            } else {
                self.visible.remove(0)
            };
            if !self.busy.contains(&job.id) {
                break job;
            }
        };
        self.busy.insert(job.id.clone());
        Some(job)
    }
}

type Shared = Arc<(Mutex<Queue>, Condvar)>;
type Made = (String, Result<Option<egui::ColorImage>, String>);

/// Makes covers in the background; dropping it stops the work.
pub(super) struct Covers {
    pub(super) shared: Shared,
    pub(super) ready: Receiver<Made>,
}

pub(super) fn lock(shared: &Shared) -> MutexGuard<'_, Queue> {
    shared.0.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Covers {
    pub(super) fn spawn(ctx: &egui::Context) -> Self {
        let shared = Shared::default();
        let (done, ready) = mpsc::channel();
        for _ in 0..THREADS {
            let (shared, done, ctx) = (shared.clone(), done.clone(), ctx.clone());
            std::thread::spawn(move || work(&shared, &done, &ctx));
        }
        Self { shared, ready }
    }

    pub(super) fn change(&self, change: impl FnOnce(&mut Queue)) {
        change(&mut lock(&self.shared));
        self.shared.1.notify_all();
    }
}

impl Drop for Covers {
    fn drop(&mut self) {
        self.change(|queue| queue.closed = true);
    }
}

fn work(shared: &Shared, done: &Sender<Made>, ctx: &egui::Context) {
    loop {
        let mut queue = lock(shared);
        let job = loop {
            if queue.closed {
                return;
            }
            match queue.next() {
                Some(job) => break job,
                None => {
                    let waiting = shared.1.wait(queue);
                    queue = waiting.unwrap_or_else(PoisonError::into_inner);
                }
            }
        };
        drop(queue);
        let file = cover_folder().join(format!("{}.jpg", job.id));
        let cover = crate::loader::guarded(|| cover(&job.path, &file, job.show));
        if done.send((job.id, cover)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

pub(super) fn cover_folder() -> PathBuf {
    AppState::path().with_file_name("covers")
}

/// The ids of all comics that have a cover.
pub(super) fn made(folder: &Path) -> HashSet<String> {
    let files = std::fs::read_dir(folder).into_iter().flatten();
    let names = files.flatten().map(|file| file.file_name());
    names
        .filter_map(|name| Some(name.to_str()?.strip_suffix(".jpg")?.to_owned()))
        .collect()
}

/// The small picture of a comic's first page, from `file` or else from the comic itself.
pub(super) fn cover(
    comic: &Path,
    file: &Path,
    show: bool,
) -> Result<Option<egui::ColorImage>, String> {
    if file.is_file() {
        if !show {
            return Ok(None);
        }
        if let Ok(cover) = image::open(file) {
            let cover = cover.into_rgba8();
            return Ok(Some(crate::cutouts::to_color_image(&cover)));
        }
    }
    let page = ComicArchive::cover_file(comic)?
        .decode()
        .map_err(|e| format!("The first page cannot be shown: {e}"))?;
    let cover = crate::scale::smaller_than(page, [COVER_PIXELS * 2, COVER_PIXELS]).into_rgb8();
    // Without the file it is made again next time.
    let _ = store(&cover, file);
    let cover = show.then(|| image::DynamicImage::from(cover).into_rgba8());
    Ok(cover.map(|cover| crate::cutouts::to_color_image(&cover)))
}

pub(super) fn store(cover: &image::RgbImage, file: &Path) -> Result<(), String> {
    crate::jpeg::keep(cover, file, 88)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    /// How fast covers are made of comics that were not read since the computer started:
    /// `PANELTRAIL_TEST_LIBRARY=path/to/comics cargo test --release cover_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cover_speed() {
        const EACH: usize = 60;
        const WAYS: [(usize, bool); 5] = [(3, false), (1, true), (2, true), (3, true), (6, true)];
        let Some(folder) = std::env::var_os("PANELTRAIL_TEST_LIBRARY") else {
            return;
        };
        let comics = super::super::scan::scan(&[folder.into()]).unwrap().comics;
        // Spread over the library, and none of them twice, as the system keeps what it read.
        let step = (comics.len() / (EACH * WAYS.len())).max(1);
        let paths: Vec<PathBuf> = comics.into_iter().step_by(step).map(|c| c.path).collect();
        for (at, (threads, alone)) in WAYS.into_iter().enumerate() {
            let paths: Vec<&PathBuf> = paths.iter().skip(at).step_by(WAYS.len()).collect();
            let (next, failed) = (AtomicUsize::new(0), AtomicUsize::new(0));
            let began = Instant::now();
            std::thread::scope(|scope| {
                for _ in 0..threads {
                    scope.spawn(|| {
                        while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed)) {
                            let file = if alone {
                                ComicArchive::cover_file(path)
                            } else {
                                ComicArchive::open(path).and_then(|comic| comic.page_file(0))
                            };
                            if file.is_err() {
                                failed.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    });
                }
            });
            let each = began.elapsed().as_secs_f64() * 1000.0 / paths.len().max(1) as f64;
            let way = if alone {
                "the cover alone"
            } else {
                "opening the comic"
            };
            println!(
                "{threads} at once, {way}: {each:.0} ms for each of {}, {} failed",
                paths.len(),
                failed.into_inner()
            );
        }
    }
}
