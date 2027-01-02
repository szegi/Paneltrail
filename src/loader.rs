// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

//! Decodes pages in the background, the most wanted ones first. The app keeps handing over the
//! list of all pages it would like to have, so a jump never waits behind older requests.

use crate::archive::{ComicArchive, ComicInfo};
use crate::identity;
use crate::scale::{Fit, Picture};
use crate::series::order::next_in_folder;
use std::collections::{HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

const MOST_THREADS: usize = 3;
/// Comics kept open besides those that pages are wanted from.
const COMICS_KEPT: usize = 1;
/// How often to look whether a page of a comic that is still arriving is there.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(100);
/// Memory a comic kept open besides them may hold.
const SPARE_HELD: u64 = 64 * 1024 * 1024;

/// A page of any comic, also of one that is not open.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PageId {
    pub comic: Arc<Path>,
    pub page: usize,
}

/// A page and the room it is to be drawn in.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    pub id: PageId,
    pub fit: Fit,
}

/// Tells whether a file was changed since.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stamp(Option<(u64, SystemTime)>);

impl Stamp {
    pub fn of(path: &Path) -> Self {
        let data = std::fs::metadata(path).ok();
        Self(data.and_then(|d| Some((d.len(), d.modified().ok()?))))
    }
}

/// What is known about a comic once its archive was opened.
#[derive(Clone)]
pub struct Opened {
    pub total_pages: usize,
    pub info: Option<Box<ComicInfo>>,
    pub stamp: Stamp,
}

pub enum Event {
    Opened(Arc<Path>, Opened),
    OpenError(Arc<Path>, String),
    /// The comic that comes after another one in its folder.
    Following(Arc<Path>, PathBuf),
    Page(PageId, Result<Picture, String>),
}

#[derive(Default)]
struct State {
    /// The most wanted page comes first.
    wanted: Vec<Wish>,
    /// So many at the start of `wanted` are on screen or about to be.
    urgent: usize,
    /// Being decoded, or finished but not yet picked up.
    busy: HashSet<PageId>,
    opening: HashSet<Arc<Path>>,
    /// Open archives, the last used one at the end.
    comics: Vec<(Arc<Path>, Arc<ComicArchive>)>,
    /// Threads at work on something that is not urgent.
    speculating: usize,
    /// Threads at work on something urgent.
    rushing: usize,
    finished: VecDeque<Event>,
    /// A wanted page is still on its way from a website.
    awaited: bool,
    closed: bool,
}

enum Job {
    Open(Arc<Path>),
    Page(Wish, Arc<ComicArchive>),
}

impl State {
    /// The next thing to do, and whether it is only done in advance.
    fn next_job(&mut self, threads: usize) -> Option<(Job, bool)> {
        self.awaited = false;
        for (i, wish) in self.wanted.iter().enumerate() {
            let id = &wish.id;
            let early = i >= self.urgent;
            // The page on screen gets the machine for itself, and one thread stays free for
            // whatever the reader does next.
            let full = threads > 1 && self.speculating >= threads - 1;
            if early && (self.rushing > 0 || full) {
                return None;
            }
            if self.busy.contains(id) || self.opening.contains(&id.comic) {
                continue;
            }
            let here = self.comics.iter().find(|(path, _)| *path == id.comic);
            if here.is_some_and(|(_, archive)| !archive.has_arrived(id.page)) {
                // No thread waits for it: other pages, and other comics, are there.
                self.awaited = true;
                continue;
            }
            let (id, wish) = (id.clone(), wish.clone());
            let job = match self.comics.iter().position(|(path, _)| *path == id.comic) {
                Some(at) => {
                    let comic = self.comics.remove(at);
                    let archive = comic.1.clone();
                    self.comics.push(comic);
                    self.busy.insert(id);
                    Job::Page(wish, archive)
                }
                None => {
                    self.opening.insert(id.comic.clone());
                    Job::Open(id.comic)
                }
            };
            self.speculating += usize::from(early);
            self.rushing += usize::from(!early);
            return Some((job, early));
        }
        None
    }

    /// Closes archives that nothing is wanted from, apart from the last few.
    fn close_unused(&mut self) {
        let wanted = &self.wanted;
        let unused = |path: &Arc<Path>| !wanted.iter().any(|wish| wish.id.comic == *path);
        let mut spare = self.comics.iter().filter(|c| unused(&c.0)).count();
        self.comics.retain(|(path, archive)| {
            // A whole small 7z file is held unpacked; that is too much to keep just in case.
            let heavy = archive.held_bytes() > SPARE_HELD;
            let close = (spare > COMICS_KEPT || heavy) && unused(path);
            spare -= usize::from(close);
            !close
        });
    }
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct PageLoader {
    shared: Arc<Shared>,
}

impl PageLoader {
    pub fn spawn(ctx: egui::Context) -> Self {
        let threads = std::thread::available_parallelism()
            .map_or(2, |n| n.get() / 2)
            .clamp(1, MOST_THREADS);
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            wake: Condvar::new(),
        });
        for _ in 0..threads {
            let (shared, ctx) = (shared.clone(), ctx.clone());
            std::thread::spawn(move || work(&shared, threads, &ctx));
        }
        Self { shared }
    }

    /// Replaces the list of wanted pages, the most wanted ones first. Those already being
    /// worked on are finished in any case.
    pub fn want(&self, pages: Vec<Wish>, urgent: usize) {
        let mut state = self.shared.lock();
        if state.wanted == pages && state.urgent == urgent {
            return;
        }
        state.wanted = pages;
        state.urgent = urgent;
        state.close_unused();
        drop(state);
        self.shared.wake.notify_all();
    }

    /// Closes a comic whose file was changed.
    pub fn forget(&self, comic: &Path) {
        self.shared
            .lock()
            .comics
            .retain(|(path, _)| **path != *comic);
    }

    /// What was finished since the last call; also says whether there is more. Handing a page
    /// to the graphics card takes a moment, so pages made in advance come one at a time.
    pub fn poll(&self, on_screen: impl Fn(&PageId) -> bool) -> (Vec<Event>, bool) {
        let mut state = self.shared.lock();
        let (mut events, mut later) = (Vec::new(), VecDeque::new());
        let mut early = 0;
        while let Some(event) = state.finished.pop_front() {
            if let Event::Page(id, _) = &event {
                if !on_screen(id) {
                    early += 1;
                    if early > 1 {
                        later.push_back(event);
                        continue;
                    }
                }
                state.busy.remove(id);
                // The app has it now, whatever its last list says.
                if let Some(at) = state.wanted.iter().position(|w| w.id == *id) {
                    state.wanted.remove(at);
                    state.urgent -= usize::from(at < state.urgent);
                }
            }
            events.push(event);
        }
        let more = !later.is_empty();
        state.finished = later;
        (events, more)
    }
}

impl Drop for PageLoader {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.wake.notify_all();
    }
}

fn work(shared: &Shared, threads: usize, ctx: &egui::Context) {
    loop {
        let (job, early) = {
            let mut state = shared.lock();
            loop {
                if state.closed {
                    return;
                }
                if let Some(job) = state.next_job(threads) {
                    break job;
                }
                state = if state.awaited {
                    let wait = shared.wake.wait_timeout(state, LOOK_AGAIN);
                    wait.unwrap_or_else(PoisonError::into_inner).0
                } else {
                    let wait = shared.wake.wait(state);
                    wait.unwrap_or_else(PoisonError::into_inner)
                };
            }
        };
        let event = match job {
            Job::Open(path) => {
                let stamp = Stamp::of(&path);
                let result = guarded(|| ComicArchive::open(&path));
                let mut state = shared.lock();
                state.opening.remove(&path);
                match result {
                    Ok(archive) => {
                        let archive = Arc::new(archive);
                        state.comics.push((path.clone(), archive.clone()));
                        drop(state);
                        // Its pages can be decoded by now.
                        shared.wake.notify_all();
                        let opened = Opened {
                            total_pages: archive.page_count(),
                            info: archive.comic_info().cloned().map(Box::new),
                            stamp,
                        };
                        // Listing a large folder can take longer than opening the comic.
                        shared
                            .lock()
                            .finished
                            .push_back(Event::Opened(path.clone(), opened));
                        ctx.request_repaint();
                        next_in_folder(&path).map(|next| {
                            identity::prepare(&next);
                            Event::Following(path, next)
                        })
                    }
                    Err(message) => {
                        // Not tried again until the app asks for it.
                        state.wanted.retain(|wish| wish.id.comic != path);
                        state.urgent = state.urgent.min(state.wanted.len());
                        drop(state);
                        let failed = Event::OpenError(path.clone(), message);
                        shared.lock().finished.push_back(failed);
                        ctx.request_repaint();
                        // The reader may want to pass it over.
                        next_in_folder(&path).map(|next| Event::Following(path, next))
                    }
                }
            }
            Job::Page(Wish { id, fit }, archive) => {
                let most = ctx.input(|i| i.max_texture_side);
                let picture = guarded(|| archive.picture(id.page, fit, most));
                Some(Event::Page(id, picture))
            }
        };
        let mut state = shared.lock();
        state.speculating -= usize::from(early);
        state.rushing -= usize::from(!early);
        state.finished.extend(event);
        drop(state);
        // Others may have held back because of this one.
        shared.wake.notify_all();
        ctx.request_repaint();
    }
}

/// A damaged file may make a decoder panic; that must not cost us the thread.
pub fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err("The file is damaged.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(comic: &str, page: usize) -> PageId {
        PageId {
            comic: Path::new(comic).into(),
            page,
        }
    }

    fn wish(comic: &str, page: usize) -> Wish {
        let id = id(comic, page);
        Wish { id, fit: Fit::FULL }
    }

    /// Two small comics in a folder of their own.
    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("paneltrail-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for comic in ["1.cbz", "2.cbz"] {
            let file = std::fs::File::create(folder.join(comic)).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            for page in 0..6 {
                let options = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored);
                zip.start_file(format!("{page}.png"), options).unwrap();
                let picture = image::RgbImage::from_pixel(30, 40, image::Rgb([page as u8; 3]));
                let mut bytes = std::io::Cursor::new(Vec::new());
                picture
                    .write_to(&mut bytes, image::ImageFormat::Png)
                    .unwrap();
                std::io::Write::write_all(&mut zip, bytes.get_ref()).unwrap();
            }
            zip.finish().unwrap();
        }
        folder
    }

    #[test]
    fn the_newest_wishes_come_first() {
        let mut state = State {
            wanted: vec![wish("a", 7), wish("a", 8), wish("a", 9), wish("b", 0)],
            urgent: 1,
            ..State::default()
        };
        assert!(matches!(state.next_job(3), Some((Job::Open(p), false)) if *p == *Path::new("a")));
        // Nothing in advance before the page on screen is there.
        assert!(state.next_job(3).is_none());
        state.rushing = 0;
        // Nothing from `a` while it is being opened.
        assert!(matches!(state.next_job(3), Some((Job::Open(p), true)) if *p == *Path::new("b")));
        assert_eq!(state.speculating, 1);
        assert!(state.next_job(3).is_none());
        // Two at work in advance: the third thread waits for something urgent.
        state.speculating = 2;
        state.opening.clear();
        state.urgent = 0;
        assert!(state.next_job(3).is_none());
        state.urgent = 1;
        assert!(state.next_job(3).is_some());
    }

    #[test]
    fn pages_of_several_comics_arrive_once_each() {
        let folder = folder("loader");
        let path = |name: &str| folder.join(name).to_string_lossy().into_owned();
        let (one, two) = (path("1.cbz"), path("2.cbz"));
        let loader = PageLoader::spawn(egui::Context::default());
        let mut wanted: Vec<_> = (0..6).map(|page| wish(&one, page)).collect();
        wanted.push(wish(&two, 0));
        wanted.push(wish(&path("missing.cbz"), 0));
        loader.want(wanted.clone(), 1);

        let (mut pages, mut opened, mut failed) = (Vec::new(), Vec::new(), 0);
        let mut following = Vec::new();
        let start = std::time::Instant::now();
        while pages.len() < 7 || failed == 0 {
            assert!(start.elapsed().as_secs() < 20, "{pages:?}");
            let (events, _) = loader.poll(|id| id.page == 0);
            let early = events.iter();
            let early = early.filter(|e| matches!(e, Event::Page(id, _) if id.page > 0));
            assert!(early.count() <= 1);
            for event in events {
                match event {
                    Event::Opened(_, comic) => opened.push(comic),
                    Event::OpenError(..) => failed += 1,
                    Event::Following(_, next) => following.push(next),
                    Event::Page(id, image) => {
                        let level = id.page as u8;
                        let gray = egui::Color32::from_gray(level);
                        assert_eq!(image.unwrap().image.pixels[0], gray);
                        pages.push(id);
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(loader.poll(|_| true).0.is_empty());
        let unique: HashSet<_> = pages.iter().cloned().collect();
        assert_eq!(unique.len(), 7);
        assert_eq!(opened.len(), 2);
        assert!(opened.iter().all(|c| c.total_pages == 6));
        assert_eq!(following, [PathBuf::from(&two)]);
        drop(loader);
        let _ = std::fs::remove_dir_all(folder);
    }
}
