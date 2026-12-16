//! The library: the covers of all comics in the chosen folders and the folders inside them, as one
//! sheet that can be filtered, or folder by folder.

use crate::archive::is_supported_archive;
use crate::history::History;
use crate::identity::{self, comic_id_of};
use crate::series::{self, Asking, Named, Names};
use crate::translate::Reader;
use covers::{Covers, Job, lock};
use egui::{Color32, Rect, TextureHandle, Vec2, vec2};
use serde::{Deserialize, Serialize};
use shelf::printable;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::SystemTime;

mod covers;
mod shelf;
mod stacks;
mod view;

/// Height of a stored cover in pixels.
const COVER_PIXELS: u32 = 420;
/// Width of a place for a cover by its height.
const SHAPE: f32 = 0.66;
pub const HEIGHTS: std::ops::RangeInclusive<f32> = 90.0..=420.0;
const GAP: f32 = 14.0;
const CAPTION: f32 = 34.0;
/// Covers shown smaller than this have no name below them.
const CAPTION_FROM: f32 = 130.0;
/// Covers kept in graphics memory beyond those on screen.
const MOST_TEXTURES: usize = 400;
const UPLOADS_PER_FRAME: usize = 6;
/// The pointer has to rest on a cover for a moment before its comic is opened for a look inside.
const LEAF_AFTER: f64 = 0.12;
/// Comics whose inside pages are kept.
const MOST_LEAVES: usize = 12;
const LEAF_SECONDS: f32 = 0.1;
/// The row of comics that are being read.
const MOST_BEGUN: usize = 5;
const BEGUN_HEIGHT: f32 = 84.0;
const BEGUN_WIDTHS: std::ops::RangeInclusive<f32> = 190.0..=330.0;

const BACKGROUND: Color32 = Color32::from_gray(58);
const EMPTY_COVER: Color32 = Color32::from_gray(80);
const FOLDER: Color32 = Color32::from_rgb(112, 101, 80);
const ACCENT: Color32 = Color32::from_rgb(255, 170, 40);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Order {
    Name,
    Newest,
    LastRead,
}

impl Order {
    const ALL: [Self; 3] = [Self::Name, Self::Newest, Self::LastRead];

    fn label(self) -> &'static str {
        match self {
            Self::Name => "By name",
            Self::Newest => "Newest first",
            Self::LastRead => "Last read first",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LibrarySettings {
    /// There was only one `folder` up to version 0.3.0.
    #[serde(alias = "folder", deserialize_with = "one_or_many")]
    pub folders: Vec<PathBuf>,
    pub order: Order,
    /// Height of the covers on screen.
    pub height: f32,
    /// Shows one folder at a time instead of all comics at once.
    pub by_folder: bool,
    /// Comics of one series lie on a stack.
    pub stacks: bool,
    /// Names of a series that are written in different ways count as one.
    pub join_names: bool,
    /// So do names that a small model finds alike.
    pub like_names: bool,
    /// Stacks go by the series names a language model found.
    pub model_names: bool,
    /// The service and model that are asked for them.
    pub namer: Reader,
    pub namer_model: String,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            order: Order::Name,
            height: 220.0,
            by_folder: false,
            stacks: true,
            join_names: true,
            like_names: false,
            model_names: false,
            namer: Reader::OpenAiCompatible,
            namer_model: Reader::OpenAiCompatible.default_model().into(),
        }
    }
}

fn one_or_many<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<PathBuf>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Folders {
        Many(Vec<PathBuf>),
        One(Option<PathBuf>),
    }
    Ok(match Folders::deserialize(from)? {
        Folders::Many(folders) => folders,
        Folders::One(folder) => folder.into_iter().collect(),
    })
}

impl LibrarySettings {
    /// Adds a folder. One inside another is not kept, because it is looked through anyway;
    /// the answer says so if that is the new one.
    pub fn add_folder(&mut self, folder: PathBuf) -> Option<String> {
        if let Some(known) = self.folders.iter().find(|known| folder.starts_with(known)) {
            let (known_path, new, known) = (known.as_path(), folder.display(), known.display());
            return Some(if folder.as_path() == known_path {
                format!("{new} is in the library already.")
            } else {
                format!("{new} is in the library already, as a part of {known}.")
            });
        }
        self.folders.retain(|known| !known.starts_with(&folder));
        self.folders.push(folder);
        None
    }
}

/// What the folders of the library are called in it, each differently.
fn names_of(folders: &[PathBuf]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for folder in folders {
        // A drive has no name.
        let name = |path: &Path| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            name.to_string_lossy().replace(['/', '\\'], "")
        };
        let own = name(folder);
        let above = folder.parent().map(name).unwrap_or_default();
        let with_above = format!("{own} ({above})");
        let numbered = (2..).map(|n| format!("{own} {n}"));
        let mut choices = [own.clone(), with_above].into_iter().chain(numbered);
        let free = choices.find(|choice| {
            let taken = |name: &String| name.to_lowercase() == choice.to_lowercase();
            !names.iter().any(taken)
        });
        names.extend(free);
    }
    names
}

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
    // Two pages may be open side by side.
    if page + 2 >= total {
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

/// File names often have dots or underscores for spaces.
fn title_of(name: &str) -> String {
    let stem = Path::new(name).file_stem().unwrap_or_default();
    let stem = stem.to_string_lossy();
    if stem.contains(' ') {
        return stem.into_owned();
    }
    stem.replace(['.', '_'], " ").trim().to_owned()
}

/// What was found, and which folders of the library could not be read.
#[derive(Debug, Default)]
struct Found {
    comics: Vec<Comic>,
    problems: Vec<String>,
}

/// All comics in the folders of the library and the folders inside them, each file once. Fails
/// if none of them can be read.
fn scan(roots: &[PathBuf]) -> Result<Found, String> {
    let mut comics: Vec<Comic> = Vec::new();
    let mut problems = Vec::new();
    let mut place: HashMap<String, usize> = HashMap::new();
    // Each with its place within the library.
    let mut folders: VecDeque<(PathBuf, PathBuf)> = match roots {
        [root] => VecDeque::from([(root.clone(), PathBuf::new())]),
        _ => {
            let names = names_of(roots).into_iter().map(PathBuf::from);
            roots.iter().cloned().zip(names).collect()
        }
    };
    while let Some((folder, within)) = folders.pop_front() {
        let files = match std::fs::read_dir(&folder) {
            Ok(files) => files,
            Err(e) if roots.contains(&folder) => {
                problems.push(format!("Cannot read {}: {e}", folder.display()));
                continue;
            }
            Err(_) => continue,
        };
        let within_key = fold(&within.to_string_lossy());
        for file in files.flatten() {
            // Links are not followed: they may lead in a circle.
            let Ok(kind) = file.file_type() else { continue };
            let path = file.path();
            if kind.is_dir() {
                folders.push_back((path, within.join(file.file_name())));
                continue;
            }
            if !kind.is_file() || !is_supported_archive(&path) {
                continue;
            }
            let Ok(data) = file.metadata() else { continue };
            let name = file.file_name().to_string_lossy().into_owned();
            let id = comic_id_of(&path, &name, data.len());
            if let Some(&at) = place.get(&id) {
                comics[at].copies.push((path, within.clone()));
                comics[at].key += &format!(" {within_key}");
                continue;
            }
            place.insert(id.clone(), comics.len());
            let title = title_of(&name);
            let series = series::name_of(&title);
            let extension = path.extension().unwrap_or_default().to_string_lossy();
            comics.push(Comic {
                key: format!("{} {within_key}", fold(&title)),
                unsure: !extension.to_ascii_lowercase().starts_with("cb"),
                path,
                id,
                stem: series::key_of(series.as_ref().unwrap_or(&title)),
                series,
                title,
                folder: within.clone(),
                size: data.len(),
                added: data.created().or_else(|_| data.modified()).ok(),
                copies: Vec::new(),
            });
        }
    }
    if !problems.is_empty() && problems.len() == roots.len() {
        return Err(problems.join("\n"));
    }
    comics.sort_by(|a, b| natord::compare_ignore_case(&a.title, &b.title));
    Ok(Found { comics, problems })
}

// ---- The sheet ---------------------------------------------------------------------------

/// Where each cover lies on the sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sheet {
    columns: usize,
    cover: Vec2,
    cell: Vec2,
    left: f32,
}

impl Sheet {
    fn new(width: f32, height: f32) -> Self {
        let caption = if height >= CAPTION_FROM { CAPTION } else { 0.0 };
        let cover = vec2(height * SHAPE, height);
        let cell = cover + vec2(GAP, GAP + caption);
        let columns = (((width - GAP) / cell.x) as usize).max(1);
        Self {
            columns,
            cover,
            cell,
            left: ((width - columns as f32 * cell.x + GAP) / 2.0).max(0.0),
        }
    }

    fn place(&self, index: usize) -> Rect {
        let (row, column) = (index / self.columns, index % self.columns);
        let corner = self.cell * vec2(column as f32, row as f32) + vec2(self.left, GAP);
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
    total: usize,
}

/// The comics for the row at the top, wherever they are. `is_there` is asked about few files.
fn begun(history: &History, is_there: impl Fn(&Path) -> bool) -> Vec<Begun> {
    let unfinished = history.entries.iter().filter(|e| {
        let read = progress(e.page, e.reached, e.total_pages);
        read.is_some_and(|read| read < 1.0)
    });
    unfinished
        .filter(|e| is_there(&e.path))
        .take(MOST_BEGUN)
        .map(|e| Begun {
            path: e.path.clone(),
            id: e.id.clone(),
            title: title_of(&e.name()),
            page: e.page,
            total: e.total_pages,
        })
        .collect()
}

/// What the reader asked for in this frame.
#[derive(Default)]
pub struct Outcome {
    pub open: Option<PathBuf>,
    pub close: bool,
    /// Asks for the window to add folders to the library.
    pub add_folders: bool,
    /// Takes this folder out of the library; its files stay.
    pub remove_folder: Option<PathBuf>,
    /// Asks for the window for reading online.
    #[cfg_attr(not(feature = "online"), allow(dead_code))]
    pub online: bool,
    /// The comic under the pointer.
    pub pointed: Option<PathBuf>,
    /// Where the covers are.
    pub area: Option<Rect>,
}

#[derive(Default)]
pub struct Library {
    open: bool,
    /// The folders `comics` are from.
    folders: Vec<PathBuf>,
    comics: Vec<Comic>,
    scanning: Option<Receiver<Result<Found, String>>>,
    /// Something to know about the folders, such as one that cannot be read.
    pub note: Option<String>,
    error: Option<String>,
    covers: Option<Covers>,
    /// With the frame each was last drawn in.
    textures: HashMap<String, (TextureHandle, u64)>,
    failed: HashMap<String, String>,
    /// Ordinary archives that turned out to be comics.
    proven: HashSet<String>,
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
    /// Covers needed in this frame that are not there yet.
    wanted: Vec<Job>,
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
        self.open = true;
        self.begun = begun(history, Path::is_file);
        self.find = current.map(Path::to_owned);
        if let Some(covers) = &self.covers {
            covers.change(|queue| queue.paused = false);
        }
        self.failed.clear();
        self.error = None;
        if self.folders != folders {
            self.folders = folders.to_owned();
            self.comics.clear();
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
            let found = scan(&folders);
            let comics = found.iter().flat_map(|found| &found.comics);
            identity::learn(comics.map(|comic| comic.path.clone()).collect());
            let _ = done.send(found);
            ctx.request_repaint();
        });
        self.scanning = Some(scanning);
    }

    pub fn close(&mut self) {
        self.open = false;
        self.note = None;
        self.leaves.clear();
        self.leafing = None;
        if let Some(covers) = &self.covers {
            covers.change(|queue| queue.paused = true);
        }
    }

    fn take_results(&mut self, ctx: &egui::Context) {
        if let Some(Ok(result)) = self.scanning.as_ref().map(Receiver::try_recv) {
            self.scanning = None;
            match result {
                Ok(Found { comics, problems }) => {
                    if !problems.is_empty() {
                        self.note = Some(problems.join("\n"));
                    }
                    // What may not be a comic comes first: it is not listed before that is known.
                    let (unsure, sure): (Vec<_>, Vec<_>) = comics.iter().partition(|c| c.unsure);
                    let job = |c: &&Comic| Job {
                        id: c.id.clone(),
                        path: c.path.clone(),
                        show: false,
                    };
                    let rest = unsure.iter().chain(&sure).map(job).collect();
                    let covers = self.covers.get_or_insert_with(|| Covers::spawn(ctx));
                    covers.change(|queue| queue.rest = rest);
                    self.comics = comics;
                    self.join_names();
                }
                Err(message) => {
                    self.comics.clear();
                    self.error = Some(message);
                }
            }
        }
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
                    self.proven.insert(id);
                }
                Err(message) => {
                    self.failed.insert(id, message);
                }
            }
        }
        ctx.request_repaint();
    }

    /// The comics to list, as places in `comics`, and how far each was read.
    fn listed(&self, history: &History, order: Order) -> Vec<(usize, Option<f32>)> {
        let read: HashMap<&str, (usize, Option<f32>)> = history
            .entries
            .iter()
            .enumerate()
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
            Order::Newest => {
                listed.sort_by_key(|(i, _)| std::cmp::Reverse(self.comics[*i].added));
            }
            Order::LastRead => listed.sort_by_key(|(i, _)| {
                let read = read.get(self.comics[*i].id.as_str());
                read.map_or(usize::MAX, |r| r.0)
            }),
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
        if settings.order == Order::Name {
            folders.sort_by(|a, b| natord::compare_ignore_case(&a.name, &b.name));
        }
        let comics = self.stacked(comics, settings, searching);
        if self.stack.is_some() {
            return comics;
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
            let remove = ui.small_button("Remove");
            let remove = remove.on_hover_text("Only from the library. The files stay");
            if remove.clicked() {
                outcome.remove_folder = Some(folder.clone());
            }
            ui.label(printable(ui.ctx(), &folder.display().to_string()));
        });
    }
    if ui.button("Add folders...").clicked() {
        outcome.add_folders = true;
        ui.close();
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
        history.visit(&deep.join("Red.Skull.01.cbr"), 4, 20);
        history.visit(&root.join("Saga 10.cbz"), 19, 20);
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
        assert_eq!(progress(5, 5, 0), None);
    }

    #[test]
    fn the_row_at_the_top_has_unfinished_comics_only() {
        let mut history = History::default();
        for i in 0..7 {
            history.visit(Path::new(&format!("a/Begun_{i}.cbz")), 4, 20);
        }
        history.visit(Path::new("a/finished.cbz"), 19, 20);
        history.visit(Path::new("a/unread.cbz"), 0, 20);
        history.visit(Path::new("a/gone.cbz"), 4, 20);
        let begun = begun(&history, |path| !path.ends_with("gone.cbz"));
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
    }
}
