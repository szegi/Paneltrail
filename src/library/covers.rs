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
    pub(super) paused: bool,
    pub(super) closed: bool,
}

impl Queue {
    pub(super) fn next(&mut self) -> Option<Job> {
        if self.paused {
            return None;
        }
        let job = loop {
            let job = if self.visible.is_empty() {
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
    let page = image::load_from_memory(&ComicArchive::cover_file(comic)?)
        .map_err(|e| format!("The first page cannot be shown: {e}"))?;
    let cover = page.thumbnail(COVER_PIXELS * 2, COVER_PIXELS).into_rgb8();
    // Without the file it is made again next time.
    let _ = store(&cover, file);
    let cover = show.then(|| image::DynamicImage::from(cover).into_rgba8());
    Ok(cover.map(|cover| crate::cutouts::to_color_image(&cover)))
}

pub(super) fn store(
    cover: &image::RgbImage,
    file: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let draft = file.with_extension("tmp");
    let mut out = std::fs::File::create(&draft)?;
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(cover)?;
    drop(out);
    std::fs::rename(&draft, file)?;
    Ok(())
}
