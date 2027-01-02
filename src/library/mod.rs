//! The library: the covers of all comics in the chosen folders and the folders inside them, as one
//! sheet that can be filtered, or folder by folder.

use crate::history::History;
use crate::identity;
use crate::lang::tr;
use crate::patient;
use crate::series::order::next_in_folder;
use crate::series::{Asking, Named, Names};
use covers::{Covers, Job, lock};
use egui::{Color32, Rect, TextureHandle, Vec2, vec2};
use listing::Listing;
use ready::Ready;
use scan::scan;
pub use scan::{shown_name, title_of};
use settings::names_of;
pub use settings::{LibrarySettings, Order};
use shelf::printable;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime};

pub mod catalog;
mod covers;
mod details;
mod keys;
mod listing;
mod menu;
mod onwards;
mod pictures;
mod ready;
mod rows;
mod scan;
mod settings;
mod shelf;
/// For tests on real comics.
#[cfg(test)]
pub fn comics_in(folder: PathBuf) -> Vec<PathBuf> {
    let found = scan(&[folder]).map(|found| found.comics);
    let comics = found.unwrap_or_default().into_iter();
    comics.map(|comic| comic.path).collect()
}

#[cfg(test)]
mod speed;
mod stacks;
mod view;

/// Height of a stored cover in pixels.
const COVER_PIXELS: u32 = 420;
/// Width of a place for a cover by its height.
const SHAPE: f32 = 0.66;
pub const HEIGHTS: std::ops::RangeInclusive<f32> = 90.0..=420.0;
/// Between the covers, and at the sides of the window.
const GAP: f32 = 16.0;
const SIDE: f32 = 24.0;
/// The name in two lines and how far it was read.
const CAPTION: f32 = 64.0;
/// How much larger than asked for covers get to fill a row.
const MOST_GROWN: f32 = 1.6;
/// Covers shown smaller than this have no name below them.
const CAPTION_FROM: f32 = 130.0;
/// Covers kept in graphics memory beyond those on screen.
const MOST_TEXTURES: usize = 400;
const UPLOADS_PER_FRAME: usize = 6;
/// How often comics just proven to be some are added to the list.
const PROVEN_EVERY: Duration = Duration::from_secs(1);
/// The pointer has to rest on a cover for a moment before its comic is opened for a look inside.
const LEAF_AFTER: f64 = 0.12;
/// Comics whose inside pages are kept.
const MOST_LEAVES: usize = 12;
const LEAF_SECONDS: f32 = 0.1;
/// The row of comics that are being read.
const MOST_BEGUN: usize = 5;
const BEGUN_HEIGHTS: std::ops::RangeInclusive<f32> = 84.0..=116.0;
const BEGUN_WIDTHS: std::ops::RangeInclusive<f32> = 190.0..=330.0;

const FOLDER: Color32 = Color32::from_rgb(112, 101, 80);
const ACCENT: Color32 = crate::theme::GLOW;

/// Which comics are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Shown {
    #[default]
    All,
    Unread,
    Started,
    Finished,
}

impl Shown {
    const ALL: [(Self, &'static str); 4] = [
        (Self::All, "All"),
        (Self::Unread, "Unread"),
        (Self::Started, "Started"),
        (Self::Finished, "Finished"),
    ];
}

#[derive(Clone, Debug)]
struct Comic {
    path: PathBuf,
    /// The same as in the history.
    id: String,
    title: String,
    /// The title and folder as the filter sees them.
    key: String,
    /// The series by the file name, if there is a number in it.
    series: Option<String>,
    /// What is the same for all comics of the series, or else made from the title.
    stem: String,
    /// The folder within the library. It begins with the name of the library's folder if there
    /// are several, and is empty for the only one.
    folder: PathBuf,
    size: u64,
    added: Option<SystemTime>,
    changed: Option<SystemTime>,
    /// An ordinary zip, rar or 7z file, which may hold anything.
    unsure: bool,
    /// Where else the same file is, also with the folder within the library.
    copies: Vec<(PathBuf, PathBuf)>,
}

impl Comic {
    /// Every file with this comic, and its folder within the library.
    fn places(&self) -> impl Iterator<Item = (&Path, &Path)> {
        let copies = self.copies.iter();
        let copies = copies.map(|(path, folder)| (path.as_path(), folder.as_path()));
        std::iter::once((self.path.as_path(), self.folder.as_path())).chain(copies)
    }
}

/// What lies on the sheet.
#[derive(Clone, Debug)]
enum Item {
    Folder(Folder),
    Stack(Stack),
    Comic {
        index: usize,
        progress: Option<f32>,
        /// Which of its copies this is.
        path: PathBuf,
    },
}

#[derive(Clone, Debug)]
struct Folder {
    /// Within the library.
    path: PathBuf,
    name: String,
    /// The listed comics in it and in the folders inside it.
    comics: Vec<usize>,
    finished: usize,
}

/// The comics of a series.
#[derive(Clone, Debug)]
struct Stack {
    key: String,
    name: String,
    comics: Vec<usize>,
    finished: usize,
    started: usize,
    /// How much of it was read, from 0 to 1.
    read: f32,
}

/// How far a comic was read, from 0 to 1; `None` if it was not.
fn progress(page: usize, reached: usize, total: usize) -> Option<f32> {
    if total == 0 || (page == 0 && reached == 0) {
        return None;
    }
    // Two pages may be open side by side. Leafing back a little from the end does not make it
    // unfinished again.
    let at_end = |page: usize| page.saturating_add(2) >= total;
    if at_end(page) || (at_end(reached) && page >= total - total / 4) {
        return Some(1.0);
    }
    Some((page + 1) as f32 / total as f32)
}

/// Lower case without accents, and with single spaces for everything that is not a letter or
/// digit: so "lek" finds "Lęk", and "red skull" finds "Red.Skull".
pub fn fold(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'ą' | 'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'ć' | 'ç' | 'č' => 'c',
            'ę' | 'è' | 'é' | 'ê' | 'ë' | 'ě' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ł' => 'l',
            'ń' | 'ñ' | 'ň' => 'n',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
            'ř' => 'r',
            'ś' | 'š' => 's',
            'ù' | 'ú' | 'û' | 'ü' | 'ů' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            // Marks of letters that are written in two parts.
            '\u{300}'..='\u{36f}' => continue,
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if c != ' ' || !folded.ends_with(' ') {
            folded.push(c);
        }
    }
    folded.trim().to_owned()
}

// ---- The sheet ---------------------------------------------------------------------------

/// Where each cover lies on the sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sheet {
    columns: usize,
    cover: Vec2,
    cell: Vec2,
    left: f32,
    top: f32,
}

impl Sheet {
    fn new(width: f32, height: f32) -> Self {
        let caption = if height >= CAPTION_FROM { CAPTION } else { 0.0 };
        let least = height * SHAPE;
        let room = (width - 2.0 * SIDE).max(1.0);
        let columns = (((room + GAP) / (least + GAP)) as usize).max(1);
        // They grow until the row is full.
        let wide = (room + GAP) / columns as f32 - GAP;
        let grown = wide.clamp(least, least * MOST_GROWN);
        let cover = vec2(grown, grown / SHAPE);
        Self {
            columns,
            cover,
            cell: cover + vec2(GAP, GAP + caption),
            left: SIDE,
            top: GAP,
        }
    }

    /// One row below the other instead of covers.
    fn list(width: f32) -> Self {
        let row = vec2((width - 2.0 * SIDE).max(1.0), rows::ROW);
        Self {
            columns: 1,
            cover: row,
            cell: row,
            left: SIDE,
            top: 4.0,
        }
    }

    fn place(&self, index: usize) -> Rect {
        let (row, column) = (index / self.columns, index % self.columns);
        let corner = self.cell * vec2(column as f32, row as f32) + vec2(self.left, self.top);
        Rect::from_min_size(corner.to_pos2(), self.cover)
    }

    fn height(&self, comics: usize) -> f32 {
        comics.div_ceil(self.columns) as f32 * self.cell.y + GAP
    }
}

/// A comic in the row at the top.
struct Begun {
    path: PathBuf,
    id: String,
    title: String,
    page: usize,
    /// None are known of the next issue of a series, which was not opened yet.
    total: usize,
}

/// What the reader asked for in this frame.
#[derive(Default)]
pub struct Outcome {
    pub open: Option<PathBuf>,
    pub close: bool,
    /// Asks for the window that tells about the program.
    pub about: bool,
    /// Asks for the window to add folders to the library.
    pub add_folders: bool,
    /// Comics to show as unread again, by their ids.
    pub unread: Vec<String>,
    /// Comics to show as read to the end, by their ids and files.
    pub read: Vec<(String, PathBuf)>,
    /// A file to show in the folder it lies in.
    pub show_file: Option<PathBuf>,
    /// The comic to tell about; see [`details`].
    details: Option<(String, PathBuf)>,
    /// A comic to open at its first page.
    pub restart: Option<PathBuf>,
    /// A folder to go to, or the series whose stack to open.
    enter: (Option<PathBuf>, Option<String>),
    /// Lets the filter go.
    show_all: bool,
    /// Look for comics in the folders again.
    pub refresh: bool,
    /// Takes this folder out of the library; its files stay.
    pub remove_folder: Option<PathBuf>,
    /// Asks for the window for reading online.
    #[cfg_attr(not(feature = "online"), allow(dead_code))]
    pub online: bool,
    /// The comic under the pointer.
    pub pointed: Option<PathBuf>,
    /// Where the covers are.
    pub area: Option<Rect>,
    /// Where the sheet is, below the row of begun comics.
    #[cfg_attr(not(test), allow(dead_code))]
    sheet: Option<Rect>,
    /// Asks for what a key does: opening a file, the settings and such.
    pub key: Option<crate::hotkeys::Action>,
}

#[derive(Default)]
pub struct Library {
    /// The filter from last time is picked, so that typing starts a new one.
    select_filter: bool,
    open: bool,
    /// A comic is open below, to go back to.
    pub over_comic: bool,
    /// What is read now is kept out of the history.
    pub incognito: bool,
    /// The folders `comics` are from.
    folders: Vec<PathBuf>,
    comics: Vec<Comic>,
    scanning: Option<Receiver<Result<Ready, String>>>,
    /// Something to know about the folders, such as one that cannot be read.
    pub note: Option<String>,
    error: Option<String>,
    covers: Option<Covers>,
    /// With the frame each was last drawn in.
    textures: HashMap<String, (TextureHandle, u64)>,
    failed: HashMap<String, String>,
    /// The page each begun comic is on, counted from 0, and how many it has.
    pages: HashMap<String, (usize, usize)>,
    /// Ordinary archives that turned out to be comics.
    proven: HashSet<String>,
    /// All of `comics` that have to be proven.
    unsure: HashSet<String>,
    /// How often something changed that decides what is listed, but for the settings and the
    /// history.
    changes: u64,
    /// When comics that are proven by now were last added to the list, and whether there are
    /// more of them.
    proven_shown: Option<Instant>,
    proven_since: bool,
    /// What was listed last.
    listing: Option<Listing>,
    /// Ids of the comics that were read, as of that listing.
    read: HashSet<String>,
    /// Those of them that were read to the end.
    finished: HashSet<String>,
    /// The window about a comic, while it is open.
    details: Option<details::Details>,
    details_changed: bool,
    /// Whether a menu was open when this frame began: a click then only closes it.
    menu_open: bool,
    /// Whether pages from inside a comic may be shown.
    may_leaf: bool,
    filter: String,
    shown: Shown,
    selected: usize,
    /// The folder that is shown when going folder by folder, within the library.
    at: PathBuf,
    /// The folder that was left for the one above it.
    left: Option<PathBuf>,
    /// The series that is shown, and the one that was left.
    stack: Option<String>,
    left_stack: Option<String>,
    /// The comic that was selected when the library was drawn last.
    picked: Option<PathBuf>,
    /// The series of `comics` whose names are written in different ways.
    joined: HashMap<String, Named>,
    /// Series that a small model found to be another one, by their keys.
    alike: HashMap<String, Named>,
    comparing: Option<Receiver<Result<Alike, String>>>,
    /// The comics changed since the names were compared.
    compare: bool,
    comparing_failed: Option<String>,
    /// Series names from a language model; read from disk when they are needed.
    names: Option<Names>,
    asking: Option<Asking>,
    asking_failed: Option<String>,
    /// The comic to show once the list is there.
    find: Option<PathBuf>,
    scroll_to_selected: bool,
    frame: u64,
    /// Pages from inside the comics pointed at last, the latest at the end.
    leaves: VecDeque<(String, crate::thumbs::Leaves)>,
    /// The cover under the pointer, since when, and whether it was there in this frame.
    leafing: Option<(String, f64, bool)>,
    /// Comics that were begun but not finished, the last read first.
    begun: Vec<Begun>,
    /// The same, while their files are being looked for.
    looking: Option<Receiver<Vec<Begun>>>,
    /// Covers needed in this frame that are not there yet.
    wanted: Vec<Job>,
    /// Whether covers were missing in the last frame.
    covers_due: bool,
}

type Alike = Vec<(String, String)>;

impl Library {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the library at the comic that is being read. Its folders are looked through again
    /// each time; until that is done the old list is shown.
    pub fn enter(
        &mut self,
        ctx: &egui::Context,
        folders: &[PathBuf],
        current: Option<&Path>,
        history: &History,
    ) {
        self.select_filter = !self.open;
        self.open = true;
        self.look_for_begun(ctx, history);
        self.find = current.map(Path::to_owned);
        if let Some(covers) = &self.covers {
            covers.change(|queue| queue.paused = false);
        }
        self.failed.clear();
        self.error = None;
        if self.folders != folders {
            self.folders = folders.to_owned();
            self.comics.clear();
            self.changes += 1;
            self.selected = 0;
            self.at = PathBuf::new();
            self.stack = None;
        }
        if folders.is_empty() {
            self.scanning = None;
            return;
        }
        let (done, scanning) = mpsc::channel();
        let (folders, ctx) = (folders.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let found = crate::loader::guarded(|| {
                let found = scan(&folders)?;
                let sized = |comic: &Comic| (comic.path.clone(), comic.size);
                identity::learn(found.comics.iter().map(sized));
                Ok(Ready::new(found, &covers::made(&covers::cover_folder())))
            });
            let _ = done.send(found);
            ctx.request_repaint();
        });
        self.scanning = Some(scanning);
    }

    /// Finds the comics for the row at the top. Those on a drive that does not answer come later.
    pub fn look_for_begun(&mut self, ctx: &egui::Context, history: &History) {
        let (history, ctx) = (history.clone(), ctx.clone());
        // Looking for a renamed file means reading its folder.
        let searches = std::cell::Cell::new(MOST_BEGUN);
        let place_of = move |entry: &crate::history::Entry| {
            if entry.path.is_file() {
                return Some(entry.path.clone());
            }
            searches.set(searches.get().checked_sub(1)?);
            identity::renamed_to(&entry.path, &entry.id)
        };
        let find = move || onwards::begun(&history, place_of, next_in_folder);
        let found = patient::ask(find, move || ctx.request_repaint());
        // Not even for a moment those of before: they may have been read incognito since.
        let soon = found.recv_timeout(patient::MOMENT);
        self.looking = soon.is_err().then_some(found);
        self.begun = soon.unwrap_or_default();
    }

    pub fn close(&mut self) {
        self.open = false;
        self.note = None;
        self.leaves.clear();
        self.leafing = None;
        if let Some(covers) = &self.covers {
            covers.change(|queue| {
                queue.paused = true;
                queue.visible.clear();
            });
        }
    }

    /// A cover for a list outside the library. [`Self::make_small_covers`] gets those missing.
    pub fn draw_small_cover(
        &mut self,
        painter: &egui::Painter,
        id: &str,
        path: &Path,
        place: egui::Rect,
    ) {
        self.draw_cover(painter, id, path, place);
    }

    pub fn make_small_covers(&mut self, ctx: &egui::Context) {
        if self.open {
            // It does so itself.
            return;
        }
        if self.covers.is_none() {
            let covers = Covers::spawn(ctx);
            covers.change(|queue| queue.paused = true);
            self.covers = Some(covers);
        }
        self.frame += 1;
        self.take_results(ctx);
        self.ask_for_covers();
    }

    fn take_results(&mut self, ctx: &egui::Context) {
        if let Some(Ok(begun)) = self.looking.as_ref().map(Receiver::try_recv) {
            self.looking = None;
            self.begun = begun;
        }
        if let Some(Ok(result)) = self.scanning.as_ref().map(Receiver::try_recv) {
            self.scanning = None;
            match result {
                Ok(ready) => {
                    if !ready.problems.is_empty() {
                        self.note = Some(ready.problems.join("\n"));
                    }
                    let covers = self.covers.get_or_insert_with(|| Covers::spawn(ctx));
                    covers.change(|queue| queue.rest = ready.covers);
                    self.comics = ready.comics;
                    self.unsure = ready.unsure;
                    self.proven.extend(ready.proven);
                    self.take_joined(ready.joined);
                }
                Err(message) => {
                    self.comics.clear();
                    self.changes += 1;
                    self.error = Some(message);
                }
            }
        }
        self.list_proven(ctx);
        let Some(covers) = &self.covers else { return };
        let mut uploads = 0;
        while uploads < UPLOADS_PER_FRAME {
            let Ok((id, cover)) = covers.ready.try_recv() else {
                return;
            };
            lock(&covers.shared).busy.remove(&id);
            match cover {
                Ok(cover) => {
                    if let Some(cover) = cover {
                        uploads += 1;
                        let options = egui::TextureOptions::LINEAR
                            .with_mipmap_mode(Some(egui::TextureFilter::Linear));
                        let texture = ctx.load_texture(format!("cover_{id}"), cover, options);
                        self.textures.insert(id.clone(), (texture, self.frame));
                    }
                    // The others are listed either way.
                    let counts = self.unsure.contains(&id);
                    self.proven_since |= self.proven.insert(id) && counts;
                }
                Err(message) => {
                    self.failed.insert(id, message);
                }
            }
        }
        ctx.request_repaint();
    }

    /// Lists the comics proven lately. Not each at once: in a large library putting the list
    /// together takes longer than a frame, and there may be thousands of them.
    fn list_proven(&mut self, ctx: &egui::Context) {
        if !self.proven_since {
            return;
        }
        let waited = self.proven_shown.map_or(PROVEN_EVERY, |t| t.elapsed());
        if let Some(left) = PROVEN_EVERY.checked_sub(waited).filter(|t| !t.is_zero()) {
            ctx.request_repaint_after(left);
            return;
        }
        self.proven_shown = Some(Instant::now());
        self.proven_since = false;
        self.changes += 1;
    }

    /// The comics to list, as places in `comics`, and how far each was read.
    fn listed(&self, history: &History, order: Order) -> Vec<(usize, Option<f32>)> {
        let read: HashMap<&str, (usize, Option<f32>)> = history
            .listed()
            .map(|(i, e)| {
                (
                    e.id.as_str(),
                    (i, progress(e.page, e.reached, e.total_pages)),
                )
            })
            .collect();
        let filter = fold(&self.filter);
        let words: Vec<&str> = filter.split(' ').collect();
        let mut listed: Vec<(usize, Option<f32>)> = self
            .comics
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.unsure || self.proven.contains(&c.id))
            .filter(|(_, c)| words.iter().all(|word| c.key.contains(word)))
            .map(|(i, c)| (i, read.get(c.id.as_str()).and_then(|r| r.1)))
            .filter(|(_, progress)| match self.shown {
                Shown::All => true,
                Shown::Unread => progress.is_none(),
                Shown::Started => progress.is_some_and(|p| p < 1.0),
                Shown::Finished => progress.is_some_and(|p| p >= 1.0),
            })
            .collect();
        match order {
            Order::Name => {}
            Order::NameBack => listed.reverse(),
            Order::Newest => {
                listed.sort_by_key(|(i, _)| Reverse(self.comics[*i].added));
            }
            Order::LastRead => listed.sort_by_key(|(i, _)| {
                let read = read.get(self.comics[*i].id.as_str());
                read.map_or(usize::MAX, |r| r.0)
            }),
            Order::Kind => listed.sort_by_cached_key(|(i, _)| self.comics[*i].kind()),
            Order::KindBack => listed.sort_by_cached_key(|(i, _)| Reverse(self.comics[*i].kind())),
            Order::Largest => listed.sort_by_key(|(i, _)| Reverse(self.comics[*i].size)),
            Order::Smallest => listed.sort_by_key(|(i, _)| self.comics[*i].size),
            Order::Changed => listed.sort_by_key(|(i, _)| Reverse(self.comics[*i].changed)),
            Order::ChangedBack => listed.sort_by_key(|(i, _)| self.comics[*i].changed),
        }
        listed
    }

    /// The listed comics as they lie on the sheet. Going folder by folder, the folders come
    /// first; what is typed into the filter is looked for in all folders below.
    fn items(&self, listed: &[(usize, Option<f32>)], settings: &LibrarySettings) -> Vec<Item> {
        let comic = |index: usize, progress, path: &Path| Item::Comic {
            index,
            progress,
            path: path.to_owned(),
        };
        let searching = !fold(&self.filter).is_empty();
        if !settings.by_folder {
            let flat = |&(index, progress): &(usize, _)| {
                let path = &self.comics[index].path;
                comic(index, progress, path)
            };
            return self.stacked(listed.iter().map(flat).collect(), settings, searching);
        }
        let mut folders: Vec<Folder> = Vec::new();
        let mut known: HashMap<std::ffi::OsString, usize> = HashMap::new();
        let mut comics = Vec::new();
        for &(index, progress) in listed {
            for (path, folder) in self.comics[index].places() {
                let Ok(below) = folder.strip_prefix(&self.at) else {
                    continue;
                };
                let Some(next) = below.components().next().filter(|_| !searching) else {
                    comics.push(comic(index, progress, path));
                    if searching {
                        break;
                    }
                    continue;
                };
                let next = next.as_os_str();
                let at = *known.entry(next.to_owned()).or_insert_with(|| {
                    folders.push(Folder {
                        path: self.at.join(next),
                        name: next.to_string_lossy().into_owned(),
                        comics: Vec::new(),
                        finished: 0,
                    });
                    folders.len() - 1
                });
                let folder = &mut folders[at];
                // The same comic may be in it twice.
                if folder.comics.last() != Some(&index) {
                    folder.comics.push(index);
                    folder.finished += usize::from(progress.is_some_and(|p| p >= 1.0));
                }
            }
        }
        // In the other orders the folder with the newest or last read comic already leads.
        match settings.order {
            Order::Name | Order::NameBack => {
                folders.sort_by(|a, b| settings.order.compare(&a.name, &b.name));
            }
            // They have no type.
            Order::Kind | Order::KindBack => {
                folders.sort_by(|a, b| Order::Name.compare(&a.name, &b.name));
            }
            Order::Largest => folders.sort_by_key(|f| Reverse(self.size_together(&f.comics))),
            Order::Smallest => folders.sort_by_key(|f| self.size_together(&f.comics)),
            Order::ChangedBack => folders.sort_by_key(|f| self.last_change(&f.comics)),
            Order::Newest | Order::LastRead | Order::Changed => {}
        }
        // A folder with nothing but one series is that series already.
        let alone = folders.is_empty() && self.stack.is_none() && !self.at.as_os_str().is_empty();
        let whole = alone.then(|| comics.clone());
        let comics = self.stacked(comics, settings, searching);
        if self.stack.is_some() {
            return comics;
        }
        if let (Some(mut whole), [Item::Stack(stack)]) = (whole, &comics[..]) {
            whole.sort_by_cached_key(|item| match item {
                Item::Comic { index, .. } => stack.comics.iter().position(|i| i == index),
                _ => None,
            });
            return whole;
        }
        folders
            .into_iter()
            .map(Item::Folder)
            .chain(comics)
            .collect()
    }

    /// Shows another folder of the library.
    fn go_to(&mut self, folder: PathBuf) {
        self.left = self.at.starts_with(&folder).then(|| self.at.clone());
        self.left_stack = self.stack.take();
        self.at = folder;
        self.filter.clear();
        self.selected = 0;
        self.scroll_to_selected = true;
    }

    /// Finds the folder of the comic that is being read, once the list is there.
    fn look_for_folder(&mut self) {
        if self.scanning.is_some() {
            return;
        }
        if let Some(path) = &self.find {
            let mut places = self.comics.iter().flat_map(Comic::places);
            if let Some((_, folder)) = places.find(|(place, _)| place == path) {
                self.at = folder.to_owned();
            }
        }
        // The folder may be gone by now.
        let mut places = self.comics.iter().flat_map(Comic::places);
        if !places.any(|(_, folder)| folder.starts_with(&self.at)) {
            self.at = PathBuf::new();
        }
    }
}

/// The folders of the library with a way to take each out, and to add more.
pub fn draw_folders(ui: &mut egui::Ui, folders: &[PathBuf], outcome: &mut Outcome) {
    for folder in folders {
        ui.horizontal(|ui| {
            let remove = ui.button(tr("Stop showing"));
            let remove = remove.on_hover_text(tr("Only from the library. The files stay"));
            if remove.clicked() {
                outcome.remove_folder = Some(folder.clone());
            }
            // A long path would make the window wider than the screen.
            let whole = printable(ui.ctx(), &folder.display().to_string());
            let label = egui::Label::new(&whole).truncate();
            ui.add(label).on_hover_text(whole);
        });
    }
    if ui.button(tr("Add folders...")).clicked() {
        outcome.add_folders = true;
    }
}

#[cfg(test)]
mod tests {
    use super::covers::Queue;
    use super::shelf::{leaf_at, without_middle};
    use super::*;
    use egui::pos2;

    #[test]
    fn folders_become_one_list() {
        let root = std::env::temp_dir().join(format!("paneltrail-library-{}", std::process::id()));
        let deep = root.join("Nowości (1)").join("DC");
        std::fs::create_dir_all(&deep).unwrap();
        let write = |folder: &Path, name: &str, size: usize| {
            std::fs::write(folder.join(name), vec![0; size]).unwrap();
        };
        write(&root, "Saga 10.cbz", 5);
        write(&root, "Saga 2.CBR", 5);
        write(&root, "notes.txt", 5);
        write(&deep, "Red.Skull.01.cbr", 7);
        write(&deep, "Saga 2.CBR", 5);
        // The same name, but another file.
        write(&deep, "Saga 10.cbz", 6);
        write(&deep, "pack.rar", 6);
        let mut library = Library {
            comics: scan(std::slice::from_ref(&root)).unwrap().comics,
            ..Library::default()
        };
        let titles = |library: &Library| -> Vec<String> {
            let listed = library.listed(&History::default(), Order::Name);
            let title = |(i, _): &(usize, _)| library.comics[*i].title.clone();
            listed.iter().map(title).collect()
        };
        let all = ["Red Skull 01", "Saga 2", "Saga 10", "Saga 10"];
        assert_eq!(titles(&library), all);
        let mut back = library.listed(&History::default(), Order::NameBack);
        back.reverse();
        assert_eq!(back, library.listed(&History::default(), Order::Name));
        library.proven = library.comics.iter().map(|c| c.id.clone()).collect();
        assert_eq!(titles(&library)[0], "pack");
        library.filter = "SKULL red".into();
        assert_eq!(titles(&library), ["Red Skull 01"]);
        library.filter = "nowosci saga".into();
        // A copy counts too.
        assert_eq!(titles(&library), ["Saga 2", "Saga 10"]);
        let copies: usize = library.comics.iter().map(|c| c.copies.len()).sum();
        assert_eq!(copies, 1);

        library.filter.clear();
        library.folders = vec![root.clone()];
        let mut settings = LibrarySettings {
            by_folder: true,
            stacks: false,
            ..LibrarySettings::default()
        };
        let show = |library: &Library, settings: &LibrarySettings| -> Vec<String> {
            let listed = library.listed(&History::default(), settings.order);
            let items = library.items(&listed, settings);
            let name = |item: &Item| match item {
                Item::Folder(folder) => format!("{}/{}", folder.name, folder.comics.len()),
                Item::Stack(stack) => format!("{} x{}", stack.name, stack.comics.len()),
                Item::Comic { path, .. } => path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            };
            items.iter().map(name).collect()
        };
        let top = ["Nowości (1)/4", "Saga 2.CBR", "Saga 10.cbz"];
        assert_eq!(show(&library, &settings), top);
        library.go_to("Nowości (1)".into());
        assert_eq!(show(&library, &settings), ["DC/4"]);
        library.go_to(Path::new("Nowości (1)").join("DC"));
        // The copy is shown here as well.
        assert_eq!(show(&library, &settings).len(), 4);
        assert!(show(&library, &settings).contains(&"Nowości (1)/DC/Saga 2.CBR".into()));
        library.go_to("Nowości (1)".into());
        assert_eq!(library.left, Some(Path::new("Nowości (1)").join("DC")));
        library.filter = "saga".into();
        let found = ["Nowości (1)/DC/Saga 2.CBR", "Nowości (1)/DC/Saga 10.cbz"];
        assert_eq!(show(&library, &settings), found);
        library.find = Some(deep.join("Saga 2.CBR"));
        library.look_for_folder();
        assert_eq!(library.at, Path::new("Nowości (1)").join("DC"));
        (library.find, library.at) = (None, "gone".into());
        library.look_for_folder();
        assert_eq!(library.at, PathBuf::new());
        library.filter.clear();
        settings.by_folder = false;
        assert_eq!(show(&library, &settings).len(), 5);
        settings.stacks = true;
        let pack = "Nowości (1)/DC/pack.rar";
        let skull = "Nowości (1)/DC/Red.Skull.01.cbr";
        assert_eq!(show(&library, &settings), [pack, skull, "Saga x3"]);
        library.filter = "saga".into();
        assert_eq!(show(&library, &settings).len(), 3);
        library.filter.clear();
        library.open_stack("saga".into());
        assert_eq!(show(&library, &settings).len(), 3);
        // The comic that is being read is on another stack.
        library.look_for_stack(&settings);
        assert!(library.stack.is_some());
        library.find = Some(deep.join("Red.Skull.01.cbr"));
        library.look_for_stack(&settings);
        assert_eq!(library.stack, None);
        library.find = None;
        // A model may join what the file names keep apart.
        let mut names = Names::default();
        names.add([("redskull".to_owned(), "SAGA".to_owned())]);
        library.names = Some(names);
        assert_eq!(show(&library, &settings).len(), 3);
        settings.model_names = true;
        assert_eq!(show(&library, &settings), [pack, "SAGA x4"]);
        library.names = None;
        settings.by_folder = true;
        settings.model_names = false;
        assert_eq!(show(&library, &settings), ["Nowości (1)/4", "Saga x2"]);
        settings.by_folder = false;

        let mut history = History::default();
        history.visit(&deep.join("Red.Skull.01.cbr"), 4, 20, false);
        history.visit(&root.join("Saga 10.cbz"), 19, 20, false);
        library.filter.clear();
        for (shown, count) in [
            (Shown::Unread, 3),
            (Shown::Started, 1),
            (Shown::Finished, 1),
        ] {
            library.shown = shown;
            assert_eq!(library.listed(&history, Order::Name).len(), count);
        }
        library.shown = Shown::All;
        let first = library.listed(&history, Order::LastRead)[0].0;
        assert_eq!(library.comics[first].path, root.join("Saga 10.cbz"));
        let _ = std::fs::remove_dir_all(&root);
        assert!(scan(&[root]).is_err());
    }

    #[test]
    fn several_folders_are_one_library() {
        let root = std::env::temp_dir().join(format!("paneltrail-folders-{}", std::process::id()));
        let (one, two) = (root.join("a").join("Comics"), root.join("b").join("Comics"));
        std::fs::create_dir_all(one.join("Saga")).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        std::fs::write(one.join("Saga").join("Saga 1.cbz"), [0; 5]).unwrap();
        std::fs::write(two.join("Saga 1.cbz"), [0; 5]).unwrap();
        std::fs::write(two.join("Saga 2.cbz"), [0; 5]).unwrap();
        let folders = vec![one.clone(), two.clone()];
        let found = scan(&folders).unwrap();
        assert!(found.problems.is_empty());
        let mut library = Library {
            comics: found.comics,
            folders,
            ..Library::default()
        };
        let settings = LibrarySettings {
            by_folder: true,
            stacks: false,
            ..LibrarySettings::default()
        };
        let show = |library: &Library| -> Vec<String> {
            let listed = library.listed(&History::default(), Order::Name);
            let items = library.items(&listed, &settings);
            let name = |item: &Item| match item {
                Item::Folder(folder) => format!("{}/{}", folder.name, folder.comics.len()),
                Item::Stack(stack) => stack.name.clone(),
                Item::Comic { path, .. } => path.display().to_string(),
            };
            items.iter().map(name).collect()
        };
        assert_eq!(show(&library), ["Comics/1", "Comics (b)/2"]);
        library.go_to("Comics (b)".into());
        let path = |name: &str| two.join(name).display().to_string();
        assert_eq!(show(&library), [path("Saga 1.cbz"), path("Saga 2.cbz")]);
        library.find = Some(one.join("Saga").join("Saga 1.cbz"));
        library.look_for_folder();
        assert_eq!(library.at, Path::new("Comics").join("Saga"));
        // A drive that is not there does not hide the rest.
        let found = scan(&[root.join("gone"), two.clone()]).unwrap();
        assert_eq!((found.comics.len(), found.problems.len()), (2, 1));
        assert!(scan(&[root.join("gone"), root.join("too")]).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn folders_are_kept_once() {
        let mut settings = LibrarySettings::default();
        let path = |parts: &[&str]| parts.iter().collect::<PathBuf>();
        assert_eq!(settings.add_folder(path(&["x", "Comics", "DC"])), None);
        assert_eq!(settings.add_folder(path(&["y"])), None);
        assert!(settings.add_folder(path(&["y"])).is_some());
        assert!(settings.add_folder(path(&["y", "new"])).is_some());
        assert_eq!(settings.add_folder(path(&["x", "Comics"])), None);
        assert_eq!(settings.folders, [path(&["y"]), path(&["x", "Comics"])]);
        let names = names_of(&[path(&["a", "C"]), path(&["b", "c"]), path(&["b", "C"])]);
        assert_eq!(names, ["C", "c (b)", "C 2"]);
    }

    #[test]
    fn the_one_folder_of_older_versions_is_kept() {
        let read = |text: &str| {
            serde_json::from_str::<LibrarySettings>(text)
                .unwrap()
                .folders
        };
        assert_eq!(
            read(r#"{"folder": "x/Comics"}"#),
            [PathBuf::from("x/Comics")]
        );
        assert!(read(r#"{"folder": null}"#).is_empty());
        assert!(read("{}").is_empty());
        assert_eq!(read(r#"{"folders": ["a", "b"]}"#).len(), 2);
        let settings = LibrarySettings {
            folders: vec!["a".into(), "b".into()],
            ..LibrarySettings::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(read(&text), settings.folders);
    }

    #[test]
    fn the_filter_ignores_accents_and_dots() {
        assert_eq!(fold("Żółw_i.Łoś (2) #4"), "zolw i los 2 4");
        assert_eq!(fold("Cà et là"), "ca et la");
        assert_eq!(title_of("Flash.v2.51.cbz"), "Flash v2 51");
        assert_eq!(title_of("Dr. Who 1.cbz"), "Dr. Who 1");
    }

    #[test]
    fn long_names_keep_both_ends() {
        let letters: Vec<char> = "Nowości komiksowe (10)".chars().collect();
        assert_eq!(without_middle(&letters, 9), "Nowoś…(10)");
        assert_eq!(without_middle(&letters, 0), "…");
    }

    #[test]
    fn progress_tells_unread_from_finished() {
        assert_eq!(progress(0, 0, 20), None);
        assert_eq!(progress(9, 9, 20), Some(0.5));
        assert_eq!(progress(18, 18, 20), Some(1.0));
        assert_eq!(progress(15, 19, 20), Some(1.0), "leafed back a little");
        assert_eq!(progress(3, 19, 20), Some(0.2), "read again");
        assert_eq!(progress(5, 5, 0), None);
        assert_eq!(
            progress(usize::MAX, 0, 20),
            Some(1.0),
            "from a damaged file"
        );
    }

    #[test]
    fn the_row_at_the_top_has_unfinished_comics_only() {
        let mut history = History::default();
        for i in 0..7 {
            history.visit(Path::new(&format!("a/Begun_{i}.cbz")), 4, 20, false);
        }
        history.visit(Path::new("a/finished.cbz"), 19, 20, false);
        history.visit(Path::new("a/unread.cbz"), 0, 20, false);
        history.visit(Path::new("a/gone.cbz"), 4, 20, false);
        history.visit(Path::new("a/incognito.cbz"), 4, 20, true);
        let begun = onwards::begun(
            &history,
            |e| (!e.path.ends_with("gone.cbz")).then(|| e.path.clone()),
            |_| None,
        );
        let titles: Vec<&str> = begun.iter().map(|b| b.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Begun 6", "Begun 5", "Begun 4", "Begun 3", "Begun 2"]
        );
    }

    #[test]
    fn moving_across_a_cover_leafs_through_the_comic() {
        let place = Rect::from_min_size(pos2(100.0, 0.0), vec2(120.0, 180.0));
        let parts = [99.0, 101.0, 121.0, 159.0, 219.0, 230.0].map(|x| leaf_at(x, place, 6));
        assert_eq!(parts, [0, 0, 1, 2, 5, 5]);
    }

    #[test]
    fn covers_do_not_overlap() {
        for (width, height) in [(1500.0, 220.0), (700.0, 90.0), (100.0, 420.0)] {
            let sheet = Sheet::new(width, height);
            let places: Vec<Rect> = (0..40).map(|i| sheet.place(i)).collect();
            for (i, a) in places.iter().enumerate() {
                assert!(sheet.columns == 1 || a.right() <= width);
                assert!(a.bottom() <= sheet.height(40));
                assert!(places[..i].iter().all(|b| !a.intersects(*b)));
            }
        }
    }

    #[test]
    fn proven_comics_are_listed_in_batches() {
        let mut library = Library {
            proven_since: true,
            ..Library::default()
        };
        let ctx = egui::Context::default();
        library.list_proven(&ctx);
        assert_eq!((library.changes, library.proven_since), (1, false));
        library.proven_since = true;
        library.list_proven(&ctx);
        assert_eq!((library.changes, library.proven_since), (1, true));
        library.proven_shown = Instant::now().checked_sub(PROVEN_EVERY);
        library.list_proven(&ctx);
        assert_eq!((library.changes, library.proven_since), (2, false));
    }

    #[test]
    fn visible_covers_are_made_first() {
        let job = |id: &str| Job {
            id: id.into(),
            path: PathBuf::new(),
            show: true,
        };
        let mut queue = Queue {
            visible: vec![job("c")],
            rest: ["a", "c", "b"].map(job).into(),
            ..Queue::default()
        };
        let mut order = Vec::new();
        while let Some(job) = queue.next() {
            order.push(job.id);
        }
        // Nothing is made twice at the same time.
        assert_eq!(order, ["c", "a", "b"]);
        queue.rest.push_back(job("d"));
        queue.paused = true;
        assert!(queue.next().is_none());
        // What a menu shows is made all the same.
        queue.visible.push(job("e"));
        assert_eq!(queue.next().map(|job| job.id).as_deref(), Some("e"));
    }
}
