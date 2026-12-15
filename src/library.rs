//! The library: the covers of all comics in the chosen folders and the folders inside them, as one
//! sheet that can be filtered, or folder by folder.

use crate::analysis::Downloadable;
use crate::archive::{ComicArchive, is_supported_archive};
use crate::history::History;
use crate::identity::{self, comic_id_of};
use crate::likeness::{self, Series};
use crate::series::{self, Asking, Named, Names, Question};
use crate::state::AppState;
use crate::translate::{Reader, TranslationSettings};
use egui::{Align2, Color32, FontId, Key, Rect, Stroke, StrokeKind, TextureHandle, Vec2};
use egui::{pos2, vec2};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::SystemTime;

/// Height of a stored cover in pixels.
const COVER_PIXELS: u32 = 420;
/// Width of a place for a cover by its height.
const SHAPE: f32 = 0.66;
pub const HEIGHTS: std::ops::RangeInclusive<f32> = 90.0..=420.0;
const GAP: f32 = 14.0;
const CAPTION: f32 = 34.0;
/// Covers shown smaller than this have no name below them.
const CAPTION_FROM: f32 = 130.0;
const THREADS: usize = 3;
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

// ---- Covers ------------------------------------------------------------------------------

#[derive(Clone)]
struct Job {
    id: String,
    path: PathBuf,
    /// Its picture is needed now, not only its file for later.
    show: bool,
}

#[derive(Default)]
struct Queue {
    visible: Vec<Job>,
    /// The covers of all others, made while there is nothing better to do.
    rest: VecDeque<Job>,
    /// Being made, or finished but not yet picked up.
    busy: HashSet<String>,
    paused: bool,
    closed: bool,
}

impl Queue {
    fn next(&mut self) -> Option<Job> {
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
struct Covers {
    shared: Shared,
    ready: Receiver<Made>,
}

fn lock(shared: &Shared) -> MutexGuard<'_, Queue> {
    shared.0.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Covers {
    fn spawn(ctx: &egui::Context) -> Self {
        let shared = Shared::default();
        let (done, ready) = mpsc::channel();
        for _ in 0..THREADS {
            let (shared, done, ctx) = (shared.clone(), done.clone(), ctx.clone());
            std::thread::spawn(move || work(&shared, &done, &ctx));
        }
        Self { shared, ready }
    }

    fn change(&self, change: impl FnOnce(&mut Queue)) {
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

fn cover_folder() -> PathBuf {
    AppState::path().with_file_name("covers")
}

/// The small picture of a comic's first page, from `file` or else from the comic itself.
fn cover(comic: &Path, file: &Path, show: bool) -> Result<Option<egui::ColorImage>, String> {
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

fn store(cover: &image::RgbImage, file: &Path) -> Result<(), Box<dyn std::error::Error>> {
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

    /// The series of a comic: what tells it from others, and its name if it is known.
    fn series_of<'a>(
        &'a self,
        comic: &'a Comic,
        settings: &LibrarySettings,
    ) -> (&'a str, Option<&'a str>) {
        let names = self.names.as_ref().filter(|_| settings.model_names);
        let named = names.and_then(|names| names.get(&comic.stem));
        let joined = self.joined.get(&comic.stem);
        let joined = joined.filter(|_| settings.join_names);
        let alike = |named: &&Named| self.alike.get(&named.key);
        let joined = joined
            .filter(|_| settings.like_names)
            .and_then(|named| alike(&named))
            .or(joined);
        // Where the model changed nothing there may still be another way to write the name.
        let same = named.is_some_and(|named| series::key_of(&named.name) == comic.stem);
        let found = if same {
            joined.or(named)
        } else {
            named.or(joined)
        };
        match found {
            Some(named) => (&named.key, Some(&named.name)),
            None => (&comic.stem, comic.series.as_deref()),
        }
    }

    fn join_names(&mut self) {
        let names = self.comics.iter();
        self.joined = series::join(names.map(|c| (c.series.as_deref(), c.title.as_str())));
        self.compare_again();
    }

    pub fn compare_again(&mut self) {
        self.compare = true;
        self.comparing_failed = None;
    }

    /// Lets the small model compare the names in the background, once after each change.
    fn compare_names(&mut self, ctx: &egui::Context, settings: &LibrarySettings) {
        if let Some(Ok(result)) = self.comparing.as_ref().map(Receiver::try_recv) {
            self.comparing = None;
            match result {
                Ok(alike) => self.take_alike(&alike),
                Err(message) => self.comparing_failed = Some(message),
            }
        }
        let on = settings.stacks && settings.join_names && settings.like_names;
        if !on || !self.compare || self.comparing.is_some() || self.comics.is_empty() {
            return;
        }
        if !Downloadable::SeriesNames.is_installed() {
            return;
        }
        self.compare = false;
        let mut all: HashMap<&str, Series> = HashMap::new();
        for comic in &self.comics {
            if let Some(named) = self.joined.get(&comic.stem) {
                let series = all.entry(&named.key).or_insert_with(|| Series {
                    key: named.key.clone(),
                    name: named.name.clone(),
                    comics: 0,
                });
                series.comics += 1;
            }
        }
        let mut all: Vec<Series> = all.into_values().collect();
        all.sort_by(|a, b| a.key.cmp(&b.key));
        let (done, comparing) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let store = AppState::path().with_file_name("series-vectors.bin");
            let _ = done.send(likeness::find(&all, &store));
            ctx.request_repaint();
        });
        self.comparing = Some(comparing);
    }

    fn take_alike(&mut self, pairs: &[(String, String)]) {
        self.alike.clear();
        let names: HashMap<&str, &Named> =
            self.joined.values().map(|n| (n.key.as_str(), n)).collect();
        for (from, to) in pairs {
            // The other one may itself have been put with a third.
            let to = match self.alike.get(to) {
                Some(named) => named.clone(),
                None => match names.get(to.as_str()) {
                    Some(named) => (*named).clone(),
                    None => continue,
                },
            };
            if to.key == *from {
                continue;
            }
            for named in self.alike.values_mut().filter(|named| named.key == *from) {
                *named = to.clone();
            }
            self.alike.insert(from.clone(), to);
        }
    }

    /// How the small model is getting on.
    pub fn draw_comparing(&mut self, ui: &mut egui::Ui) {
        if let Some(message) = &self.comparing_failed {
            ui.colored_label(ui.visuals().error_fg_color, message);
        } else if self.comparing.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Comparing names...");
            });
        } else if self.compare {
            ui.label("Names are compared when the library is open.");
        } else {
            let joined = match self.alike.len() {
                0 => "No more series were joined.".to_owned(),
                1 => "1 more comic joined a series.".to_owned(),
                many => format!("{many} more comics joined a series."),
            };
            ui.label(joined);
        }
    }

    /// Puts the comics of a series on a stack, or lists only those of the stack that is open.
    /// What is typed into the filter is looked for in single comics.
    fn stacked(
        &self,
        mut items: Vec<Item>,
        settings: &LibrarySettings,
        searching: bool,
    ) -> Vec<Item> {
        let key_of = |item: &Item| match item {
            Item::Comic { index, .. } => Some(self.series_of(&self.comics[*index], settings)),
            _ => None,
        };
        if let Some(open) = &self.stack {
            items.retain(|item| key_of(item).is_some_and(|(key, _)| key == open));
            return items;
        }
        if !settings.stacks || searching {
            return items;
        }
        let mut stacks: HashMap<&str, Stack> = HashMap::new();
        for item in &items {
            let Item::Comic {
                index, progress, ..
            } = item
            else {
                continue;
            };
            let (key, name) = self.series_of(&self.comics[*index], settings);
            let stack = stacks.entry(key).or_insert_with(|| Stack {
                key: key.to_owned(),
                name: String::new(),
                comics: Vec::new(),
                finished: 0,
                started: 0,
                read: 0.0,
            });
            if stack.name.is_empty() {
                name.unwrap_or_default().clone_into(&mut stack.name);
            }
            // A copy in the same folder.
            if stack.comics.contains(index) {
                continue;
            }
            stack.comics.push(*index);
            let read = progress.unwrap_or(0.0);
            stack.finished += usize::from(read >= 1.0);
            stack.started += usize::from(read > 0.0 && read < 1.0);
            stack.read += read;
        }
        // Equal titles without a number are no series.
        stacks.retain(|_, stack| stack.comics.len() > 1 && !stack.name.is_empty());
        let mut sheet: Vec<Item> = Vec::new();
        let mut laid: HashSet<&str> = HashSet::new();
        for item in &items {
            let Some((key, _)) = key_of(item) else {
                continue;
            };
            match stacks.get(key) {
                None => sheet.push(item.clone()),
                // It lies where the first of its comics would.
                Some(stack) if laid.insert(key) => {
                    let mut stack = stack.clone();
                    stack.read /= stack.comics.len() as f32;
                    sheet.push(Item::Stack(stack));
                }
                Some(_) => {}
            }
        }
        if settings.order == Order::Name {
            let name = |item: &Item| match item {
                Item::Folder(folder) => folder.name.clone(),
                Item::Stack(stack) => stack.name.clone(),
                Item::Comic { index, .. } => self.comics[*index].title.clone(),
            };
            sheet.sort_by(|a, b| natord::compare_ignore_case(&name(a), &name(b)));
        }
        sheet
    }

    /// Leaves the stack when the comic that is being read is not on it, or when it is gone.
    fn look_for_stack(&mut self, settings: &LibrarySettings) {
        if self.scanning.is_some() {
            return;
        }
        let Some(open) = &self.stack else { return };
        let mut on_it = self
            .comics
            .iter()
            .filter(|comic| self.series_of(comic, settings).0 == open)
            .peekable();
        let there = on_it.peek().is_some();
        let found = match &self.find {
            Some(path) => {
                on_it.any(|c| c.path == *path || c.copies.iter().any(|(copy, _)| copy == path))
            }
            None => true,
        };
        if !settings.stacks || !there || !found {
            self.stack = None;
        }
    }

    fn open_stack(&mut self, key: String) {
        self.stack = Some(key);
        self.selected = 0;
        self.scroll_to_selected = true;
    }

    fn names(&mut self) -> &mut Names {
        self.names.get_or_insert_with(Names::load)
    }

    /// The names a model has not been asked about, one for each series and single comic.
    fn questions(&mut self) -> Vec<Question> {
        self.names();
        let mut seen = HashSet::new();
        let names = self.names.as_ref();
        let new = self.comics.iter().filter(|comic| {
            names.is_none_or(|names| names.get(&comic.stem).is_none())
                && seen.insert(comic.stem.as_str())
        });
        new.map(|comic| Question {
            stem: comic.stem.clone(),
            name: comic.series.clone().unwrap_or_else(|| comic.title.clone()),
        })
        .collect()
    }

    fn take_names(&mut self) {
        let Some(mut asking) = self.asking.take() else {
            return;
        };
        match asking.take(self.names()) {
            Ok(true) => self.asking = Some(asking),
            Ok(false) => {}
            Err(message) => self.asking_failed = Some(message),
        }
    }

    /// The button that sends the file names to the model, and how far it is.
    pub fn draw_asking(
        &mut self,
        ui: &mut egui::Ui,
        settings: &LibrarySettings,
        translation: &TranslationSettings,
    ) {
        self.take_names();
        if let Some(asking) = &self.asking {
            let mut stop = false;
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("{} of {} names sorted", asking.done, asking.total));
                stop = ui.button("Stop").clicked();
            });
            if stop {
                self.asking = None;
            }
            return;
        }
        let questions = self.questions();
        ui.horizontal_wrapped(|ui| {
            if self.comics.is_empty() {
                ui.label("Open the library once, then the model can be asked here.");
            } else if questions.is_empty() {
                ui.label("The model has sorted all names.");
            } else {
                let label = format!("Send {} names to the model", questions.len());
                if ui.button(label).clicked() {
                    self.asking_failed = None;
                    let (who, model) = (settings.namer, settings.namer_model.trim().to_owned());
                    let translation = translation.clone();
                    let ask = move |prompt: &str| series::ask(who, &model, &translation, prompt);
                    self.asking = Some(Asking::start(ui.ctx(), questions, ask));
                }
            }
            if !self.names().is_empty() && ui.button("Forget its names").clicked() {
                self.names().forget();
            }
        });
        if let Some(message) = &self.asking_failed {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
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

    /// Draws the library over the whole page area.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut LibrarySettings,
        history: &History,
        active: bool,
        leaf: bool,
        row: bool,
    ) -> Outcome {
        let mut outcome = Outcome::default();
        self.frame += 1;
        self.compare_names(ui.ctx(), settings);
        match &mut self.leafing {
            Some((_, _, here)) if *here && leaf => *here = false,
            _ => self.leafing = None,
        }
        self.may_leaf = leaf;
        self.take_results(ui.ctx());
        let pressed = |key| active && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        // Taken before the filter field sees them.
        let steps = [
            (Key::ArrowLeft, -1, 0),
            (Key::ArrowRight, 1, 0),
            (Key::ArrowUp, 0, -1),
            (Key::ArrowDown, 0, 1),
            (Key::PageUp, 0, -3),
            (Key::PageDown, 0, 3),
        ]
        .map(|(key, by, rows)| if pressed(key) { (by, rows) } else { (0, 0) });
        let enter = pressed(Key::Enter);
        let above = (settings.by_folder && self.filter.is_empty())
            .then(|| self.at.parent().map(Path::to_owned))
            .flatten();
        // Out of a stack one comes back to the folder it is in.
        let above = match &self.stack {
            Some(_) => self.filter.is_empty().then(|| self.at.clone()),
            None => above,
        };
        if let Some(above) = &above
            && pressed(Key::Backspace)
        {
            self.go_to(above.clone());
        } else if pressed(Key::Escape) {
            if let Some(above) = above {
                self.go_to(above);
            } else if self.filter.is_empty() {
                outcome.close = true;
            } else {
                self.filter.clear();
                self.selected = 0;
                self.scroll_to_selected = true;
            }
        }

        if settings.by_folder {
            self.look_for_folder();
        }
        if settings.model_names {
            self.names();
            self.take_names();
        }
        self.look_for_stack(settings);
        let items = self.items(&self.listed(history, settings.order), settings);
        self.draw_bar(ui, settings, comics_in(&items), active, &mut outcome);
        // The bar may have changed what is listed.
        let items = self.items(&self.listed(history, settings.order), settings);
        self.selected = self.selected.min(items.len().saturating_sub(1));
        let mut show = None;
        if self.scanning.is_none()
            && let Some(wanted) = self.find.take()
        {
            show = items.iter().position(|item| match item {
                Item::Folder(_) => false,
                Item::Stack(stack) => stack.comics.iter().any(|index| {
                    let comic = &self.comics[*index];
                    comic.path == wanted || comic.copies.iter().any(|(copy, _)| *copy == wanted)
                }),
                Item::Comic { index, path, .. } => {
                    *path == wanted
                        || self.comics[*index]
                            .copies
                            .iter()
                            .any(|(copy, _)| *copy == wanted)
                }
            });
        } else if let Some(left) = self.left_stack.take() {
            self.left = None;
            show = items
                .iter()
                .position(|item| matches!(item, Item::Stack(stack) if stack.key == left));
        } else if let Some(left) = self.left.take() {
            show = items.iter().position(|item| match item {
                Item::Folder(folder) => left.starts_with(&folder.path),
                _ => false,
            });
        }
        if let Some(at) = show {
            self.selected = at;
            self.scroll_to_selected = true;
        }

        let whole = ui.available_rect_before_wrap();
        outcome.area = Some(whole);
        ui.painter().rect_filled(whole, 0.0, BACKGROUND);
        if row
            && !self.begun.is_empty()
            && self.filter.is_empty()
            && self.shown == Shown::All
            && self.stack.is_none()
        {
            self.draw_begun(ui, active, &mut outcome);
        }
        let window = ui.available_rect_before_wrap();
        if items.is_empty() {
            self.ask_for_covers();
            self.draw_empty(ui, window, settings, &mut outcome);
            return outcome;
        }

        let pinch = ui.input(|i| i.zoom_delta());
        let before = Sheet::new(window.width(), settings.height);
        if active && pinch != 1.0 && ui.rect_contains_pointer(window) {
            settings.height = (settings.height * pinch).clamp(*HEIGHTS.start(), *HEIGHTS.end());
        }
        let sheet = Sheet::new(window.width(), settings.height);
        for (by, rows) in steps.into_iter().filter(|step| *step != (0, 0)) {
            let by: isize = by + rows * sheet.columns as isize;
            let last = items.len() as isize - 1;
            self.selected = (self.selected as isize + by).clamp(0, last) as usize;
            self.scroll_to_selected = true;
        }
        let mut go = None;
        let mut spread = None;
        if enter {
            match &items[self.selected] {
                Item::Folder(folder) => go = Some(folder.path.clone()),
                Item::Stack(stack) => spread = Some(stack.key.clone()),
                Item::Comic { path, .. } => outcome.open = Some(path.clone()),
            }
        }

        // Every folder keeps its own place.
        let scroll_id =
            egui::Id::unique("library_sheet").with((settings.by_folder, &self.at, &self.stack));
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(scroll_id)
            .auto_shrink(false)
            .scroll_source(egui::scroll_area::ScrollSource::ALL);
        if sheet != before {
            // The comic at the top stays there.
            let offset_id = scroll_id.with("offset");
            let offset: f32 = ui.data(|d| d.get_temp(offset_id)).unwrap_or(0.0);
            let row = (offset / before.cell.y).floor();
            let first = row as usize * before.columns;
            let rest = (offset / before.cell.y).fract() * sheet.cell.y;
            let offset = (first / sheet.columns) as f32 * sheet.cell.y + rest;
            scroll = scroll.vertical_scroll_offset(offset);
        }
        let output = scroll.show_viewport(ui, |ui, viewport| {
            self.draw_covers(ui, viewport, &sheet, &items, active, &mut outcome);
        });
        let offset = output.state.clamped_offset().y;
        ui.data_mut(|d| d.insert_temp(scroll_id.with("offset"), offset));
        if let Some(folder) = go {
            self.go_to(folder);
            ui.ctx().request_repaint();
        }
        if let Some(key) = spread {
            self.open_stack(key);
            ui.ctx().request_repaint();
        }
        outcome
    }

    fn draw_bar(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut LibrarySettings,
        listed: usize,
        active: bool,
        outcome: &mut Outcome,
    ) {
        let frame = egui::Frame::side_top_panel(ui.style());
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let field = egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Filter by name or folder")
                    .desired_width(240.0);
                let field = ui.add_enabled(!settings.folders.is_empty(), field);
                if field.changed() {
                    self.selected = 0;
                    self.scroll_to_selected = true;
                }
                // Typing filters right away.
                if active && ui.memory(|m| m.focused().is_none()) {
                    field.request_focus();
                }
                for (shown, label) in Shown::ALL {
                    if ui.selectable_label(self.shown == shown, label).clicked() {
                        self.shown = shown;
                        self.selected = 0;
                        self.scroll_to_selected = true;
                    }
                }
                ui.separator();
                for (by_folder, label, about) in [
                    (
                        false,
                        "Flat",
                        "All comics at once, whatever folder they are in",
                    ),
                    (
                        true,
                        "Folders",
                        "Folder by folder; Esc or Backspace goes one up",
                    ),
                ] {
                    let picked = ui
                        .selectable_value(&mut settings.by_folder, by_folder, label)
                        .on_hover_text(about);
                    if picked.changed() {
                        self.go_to(PathBuf::new());
                    }
                }
                let stacks = ui
                    .toggle_value(&mut settings.stacks, "Series")
                    .on_hover_text("The comics of a series lie on one stack");
                if stacks.changed() {
                    self.stack = None;
                    self.selected = 0;
                    self.scroll_to_selected = true;
                }
                egui::ComboBox::from_id_salt("library_order")
                    .selected_text(settings.order.label())
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        for order in Order::ALL {
                            let picked =
                                ui.selectable_value(&mut settings.order, order, order.label());
                            if picked.changed() {
                                self.selected = 0;
                                self.scroll_to_selected = true;
                            }
                        }
                    });
                let size = egui::Slider::new(&mut settings.height, HEIGHTS).show_value(false);
                ui.add(size).on_hover_text(format!(
                    "Size of the covers ({} + Scroll)",
                    crate::hotkeys::CTRL
                ));
                let sure = |c: &&Comic| !c.unsure || self.proven.contains(&c.id);
                let all = self.comics.iter().filter(sure).count();
                let copies: usize = self.comics.iter().map(|c| c.copies.len()).sum();
                let mut count = if listed == all {
                    format!("{all} comics")
                } else {
                    format!("{listed} of {all} comics")
                };
                if self.scanning.is_some() {
                    count = format!("{count}, looking for more...");
                }
                let count = ui.label(count);
                if copies > 0 {
                    count.on_hover_text(format!(
                        "{copies} more files are copies of these and not listed twice"
                    ));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").on_hover_text("Esc").clicked() {
                        outcome.close = true;
                    }
                    #[cfg(feature = "online")]
                    let new = crate::online::follow::new_chapters();
                    #[cfg(feature = "online")]
                    if ui
                        .button(if new > 0 {
                            format!("Online... ({new} new)")
                        } else {
                            "Online...".to_string()
                        })
                        .on_hover_text(
                            "Find manga through Aidoku sources from repositories you add, \
                                 and save chapters here to read",
                        )
                        .clicked()
                    {
                        outcome.online = true;
                    }
                    let text = match &settings.folders[..] {
                        [] => return,
                        [folder] => {
                            let name = folder.file_name().unwrap_or(folder.as_os_str());
                            let name: String = name.to_string_lossy().chars().take(30).collect();
                            format!("Folder: {name}")
                        }
                        folders => format!("{} folders", folders.len()),
                    };
                    ui.menu_button(text, |ui| draw_folders(ui, &settings.folders, outcome))
                        .response
                        .on_hover_text("Add folders to the library, or take some out");
                });
            });
            if let Some(note) = &self.note {
                ui.colored_label(ui.visuals().warn_fg_color, note);
            }
            if (settings.by_folder || self.stack.is_some()) && !settings.folders.is_empty() {
                self.draw_path(ui, settings);
            }
        });
    }

    /// The comics that are being read, to change between them with one click.
    fn draw_begun(&mut self, ui: &mut egui::Ui, active: bool, outcome: &mut Outcome) {
        self.covers.get_or_insert_with(|| Covers::spawn(ui.ctx()));
        let begun = std::mem::take(&mut self.begun);
        let width = ui.available_width() - GAP;
        let least = BEGUN_WIDTHS.start() + GAP;
        let count = ((width / least) as usize).clamp(1, begun.len());
        let each = (width / count as f32 - GAP).min(*BEGUN_WIDTHS.end());
        let size = vec2(ui.available_width(), BEGUN_HEIGHT + 2.0 * GAP);
        let (strip, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let painter = ui.painter_at(strip);
        painter.rect_filled(strip, 0.0, Color32::from_gray(44));
        for (i, comic) in begun.iter().take(count).enumerate() {
            let corner = strip.min + vec2(GAP + i as f32 * (each + GAP), GAP);
            let card = Rect::from_min_size(corner, vec2(each, BEGUN_HEIGHT));
            let id = ui.scope_id().with(("begun", &comic.id));
            let response = ui.interact(card, id, egui::Sense::click());
            let hovered = response.hovered() && active;
            let back = if hovered { 84 } else { 66 };
            painter.rect_filled(card, 4.0, Color32::from_gray(back));
            let place = Rect::from_min_size(card.min, vec2(BEGUN_HEIGHT * SHAPE, BEGUN_HEIGHT));
            self.draw_cover(&painter, &comic.id, &comic.path, place);
            let beside = card.with_min_x(place.right()).shrink2(vec2(9.0, 7.0));
            let name = printable(ui.ctx(), &comic.title);
            let font = FontId::proportional(13.0);
            let mut job = egui::text::LayoutJob::simple(name, font, Color32::WHITE, beside.width());
            job.wrap.max_rows = 2;
            painter.galley(beside.min, painter.layout_job(job), Color32::WHITE);
            let line = beside.with_min_y(beside.bottom() - 5.0);
            painter.text(
                line.left_top() - vec2(0.0, 5.0),
                Align2::LEFT_BOTTOM,
                format!("Page {} of {}", comic.page + 1, comic.total),
                FontId::proportional(12.0),
                Color32::from_gray(190),
            );
            let read = (comic.page + 1) as f32 / comic.total.max(1) as f32;
            painter.rect_filled(line, 2.0, Color32::from_black_alpha(150));
            let done = line.with_max_x(line.left() + line.width() * read.min(1.0));
            painter.rect_filled(done, 2.0, ACCENT);
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                outcome.pointed = Some(comic.path.clone());
            }
            if response.clicked() && active {
                outcome.open = Some(comic.path.clone());
            }
            response.on_hover_ui(|ui| {
                ui.set_max_width(420.0);
                ui.strong(printable(ui.ctx(), &comic.title));
                ui.label(comic.path.display().to_string());
            });
        }
        self.begun = begun;
    }

    /// Lets the covers of this frame be made before all others.
    fn ask_for_covers(&mut self) {
        let wanted = std::mem::take(&mut self.wanted);
        if let Some(covers) = &self.covers {
            covers.change(|queue| queue.visible = wanted);
        }
    }

    /// The way to the folder that is shown; a click goes back to a folder above.
    fn draw_path(&mut self, ui: &mut egui::Ui, settings: &LibrarySettings) {
        let mut go = None;
        ui.horizontal_wrapped(|ui| {
            let above = match &self.stack {
                Some(_) => Some(self.at.as_path()),
                None => self.at.parent(),
            };
            let up = ui.add_enabled(above.is_some(), egui::Button::new("Up"));
            if up.on_hover_text("Esc or Backspace").clicked() {
                go = above.map(Path::to_owned);
            }
            let name = match &self.folders[..] {
                [root] => names_of(std::slice::from_ref(root)).remove(0),
                _ => "Library".into(),
            };
            let mut way = vec![(name, PathBuf::new())];
            for part in self.at.components() {
                let path = way[way.len() - 1].1.join(part);
                way.push((part.as_os_str().to_string_lossy().into_owned(), path));
            }
            if let Some(open) = &self.stack {
                let series = self.comics.iter().map(|c| self.series_of(c, settings));
                let name = series
                    .filter(|(key, _)| key == open)
                    .find_map(|(_, name)| name);
                way.push((name.unwrap_or(open).to_owned(), PathBuf::new()));
            }
            let here = way.len() - 1;
            for (i, (name, path)) in way.into_iter().enumerate() {
                if i > 0 {
                    ui.weak("/");
                }
                let name = printable(ui.ctx(), &name);
                if i == here {
                    ui.strong(name);
                } else if ui.button(name).clicked() {
                    go = Some(path);
                }
            }
        });
        if let Some(folder) = go {
            self.go_to(folder);
        }
    }

    fn draw_empty(
        &self,
        ui: &mut egui::Ui,
        window: Rect,
        settings: &LibrarySettings,
        outcome: &mut Outcome,
    ) {
        let text = if settings.folders.is_empty() {
            "Choose the folders with your comics. Comics in the folders inside them are listed too."
        } else if let Some(error) = &self.error {
            error
        } else if self.scanning.is_some() {
            "Looking for comics..."
        } else if self.comics.is_empty() {
            "There are no comics in the folders of the library."
        } else {
            "No comic fits the filter."
        };
        let lost = settings.folders.is_empty() || self.error.is_some();
        ui.vertical_centered(|ui| {
            ui.add_space(window.height() * 0.4);
            let text = egui::RichText::new(text).size(18.0);
            ui.label(text.color(Color32::from_gray(220)));
            ui.add_space(12.0);
            if lost && ui.button("Add folders...").clicked() {
                outcome.add_folders = true;
            }
        });
    }

    /// Draws a cover as large as fits at the bottom of `place`. Returns where it is.
    fn draw_cover(&mut self, painter: &egui::Painter, id: &str, path: &Path, place: Rect) -> Rect {
        if let Some((texture, used)) = self.textures.get_mut(id) {
            *used = self.frame;
            let size = texture.size_vec2();
            let scale = (place.size() / size).min_elem();
            let rect = Align2::CENTER_BOTTOM.align_size_within_rect(size * scale, place);
            let uv = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
            painter.image(texture.id(), rect, uv, Color32::WHITE);
            return rect;
        }
        painter.rect_filled(place, 0.0, EMPTY_COVER);
        if let Some(error) = self.failed.get(id) {
            let empty = error.contains(crate::archive::EMPTY_FILE);
            let text = if empty {
                "Empty file"
            } else {
                "Cannot be read"
            };
            let font = FontId::proportional(12.0);
            let text = painter.layout(text.into(), font, Color32::LIGHT_GRAY, f32::INFINITY);
            if text.size().x <= place.width() {
                let corner = place.center() - text.size() / 2.0;
                painter.galley(corner, text, Color32::LIGHT_GRAY);
            }
        } else {
            self.wanted.push(Job {
                id: id.to_owned(),
                path: path.to_owned(),
                show: true,
            });
        }
        place
    }

    fn draw_cover_of(&mut self, painter: &egui::Painter, index: usize, place: Rect) -> Rect {
        let comic = &self.comics[index];
        let (id, path) = (comic.id.clone(), comic.path.clone());
        self.draw_cover(painter, &id, &path, place)
    }

    /// Draws a folder with the first covers in it.
    fn draw_folder(&mut self, painter: &egui::Painter, folder: &Folder, place: Rect) {
        let edge = (place.height() * 0.03).clamp(3.0, 10.0);
        let tab = vec2(place.width() * 0.45, edge * 3.0);
        painter.rect_filled(Rect::from_min_size(place.min, tab), edge, FOLDER);
        let body = place.with_min_y(place.top() + edge * 1.5);
        painter.rect_filled(body, edge, FOLDER);
        let inside = body.shrink(edge);
        let half = (inside.size() - Vec2::splat(edge)) / 2.0;
        let readable = |i: &&usize| !self.failed.contains_key(&self.comics[**i].id);
        let first: Vec<usize> = folder
            .comics
            .iter()
            .filter(readable)
            .take(4)
            .copied()
            .collect();
        for (i, index) in first.into_iter().enumerate() {
            let step = vec2((i % 2) as f32, (i / 2) as f32) * (half + Vec2::splat(edge));
            let place = Rect::from_min_size(inside.min + step, half);
            self.draw_cover_of(painter, index, place);
        }
        let font = FontId::proportional(13.0);
        let count = folder.comics.len().to_string();
        let count = painter.layout_no_wrap(count, font, Color32::WHITE);
        let size = count.size() + vec2(12.0, 4.0);
        let badge = Align2::RIGHT_BOTTOM.align_size_within_rect(size, inside);
        painter.rect_filled(badge, 4.0, Color32::from_black_alpha(210));
        painter.galley(badge.center() - count.size() / 2.0, count, Color32::WHITE);
    }

    /// Draws the first cover of a series with others behind it. Returns where that is.
    fn draw_stack(&mut self, painter: &egui::Painter, stack: &Stack, place: Rect) -> Rect {
        let step = (place.height() * 0.022).clamp(2.5, 7.0);
        let behind = stack.comics.len().min(3) - 1;
        let room = step * 2.0;
        let front = Rect::from_min_max(
            pos2(place.left(), place.top() + room),
            pos2(place.right() - room, place.bottom()),
        );
        let readable = |i: &&usize| !self.failed.contains_key(&self.comics[**i].id);
        let first = stack.comics.iter().find(readable).or(stack.comics.first());
        let Some(&first) = first else { return place };
        // Where the cover will be, for those behind it.
        let cover = self.textures.get(&self.comics[first].id);
        let shape = cover.map_or(front, |(texture, _)| {
            let size = texture.size_vec2();
            let scale = (front.size() / size).min_elem();
            Align2::CENTER_BOTTOM.align_size_within_rect(size * scale, front)
        });
        for i in (1..=behind).rev() {
            let card = shape.translate(vec2(step, -step) * i as f32);
            painter.rect_filled(
                card,
                0.0,
                Color32::from_gray(if i == 1 { 205 } else { 165 }),
            );
            let edge = Stroke::new(1.0, Color32::from_gray(40));
            painter.rect_stroke(card, 0.0, edge, StrokeKind::Inside);
        }
        let rect = self.draw_cover_of(painter, first, front);
        let font = FontId::proportional(13.0);
        let count = stack.comics.len().to_string();
        let count = painter.layout_no_wrap(count, font, Color32::WHITE);
        let size = count.size() + vec2(12.0, 4.0);
        let badge = Align2::RIGHT_TOP.align_size_within_rect(size, rect.shrink(4.0));
        painter.rect_filled(badge, 4.0, Color32::from_black_alpha(210));
        painter.galley(badge.center() - count.size() / 2.0, count, Color32::WHITE);
        rect
    }

    /// Shows pages from inside a comic while the pointer moves across its cover at `place`.
    /// Its left end stands for the cover. Says whether a page is shown.
    fn leaf_through(
        &mut self,
        painter: &egui::Painter,
        index: usize,
        place: Rect,
        pointer: egui::Pos2,
    ) -> bool {
        let ctx = painter.ctx();
        let (id, path) = {
            let comic = &self.comics[index];
            (comic.id.clone(), comic.path.clone())
        };
        if !self.may_leaf || self.failed.contains_key(&id) {
            return false;
        }
        let now = ctx.input(|i| i.time);
        let since = match &mut self.leafing {
            Some((at, since, here)) if *at == id => {
                *here = true;
                *since
            }
            _ => {
                self.leafing = Some((id.clone(), now, true));
                now
            }
        };
        if let Some(at) = self.leaves.iter().position(|(known, _)| *known == id) {
            if at + 1 != self.leaves.len()
                && let Some(known) = self.leaves.remove(at)
            {
                self.leaves.push_back(known);
            }
        } else if now - since >= LEAF_AFTER {
            let leaves = crate::thumbs::Leaves::spawn(ctx, path, COVER_PIXELS);
            self.leaves.push_back((id.clone(), leaves));
            if self.leaves.len() > MOST_LEAVES {
                self.leaves.pop_front();
            }
        } else {
            let rest = std::time::Duration::from_secs_f64(LEAF_AFTER - (now - since));
            ctx.request_repaint_after(rest);
            return false;
        }
        let Some((_, leaves)) = self.leaves.back_mut() else {
            return false;
        };
        leaves.take(ctx);
        if leaves.pages.is_empty() {
            return false;
        }
        let parts = leaves.pages.len() + 1;
        let part = leaf_at(pointer.x, place, parts);
        let uv = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
        for (i, (page, texture)) in leaves.pages.iter().enumerate() {
            let key = egui::Id::unique(("leaf", &id, page));
            let shown = ctx.animate_bool_with_time(key, part == i + 1, LEAF_SECONDS);
            if shown <= 0.0 {
                continue;
            }
            let size = texture.size_vec2();
            let scale = (place.size() / size).min_elem();
            let rect = Rect::from_center_size(place.center(), size * scale);
            painter.rect_filled(place, 0.0, BACKGROUND.gamma_multiply(shown));
            painter.image(texture.id(), rect, uv, Color32::WHITE.gamma_multiply(shown));
        }
        // One short line for the cover and for each page.
        let width = place.width() / parts as f32;
        for i in 0..parts {
            let left = place.left() + i as f32 * width;
            let line = Rect::from_min_size(pos2(left, place.top()), vec2(width, 4.0));
            let color = if i == part {
                ACCENT
            } else {
                Color32::from_black_alpha(150)
            };
            painter.rect_filled(line.shrink2(vec2(1.0, 0.0)), 0.0, color);
        }
        if part > 0 {
            let (page, _) = &leaves.pages[part - 1];
            let font = FontId::proportional(12.0);
            let text = painter.layout_no_wrap(format!("Page {}", page + 1), font, Color32::WHITE);
            let size = text.size() + vec2(10.0, 4.0);
            let badge = Align2::RIGHT_TOP.align_size_within_rect(size, place.shrink(6.0));
            painter.rect_filled(badge, 4.0, Color32::from_black_alpha(190));
            painter.galley(badge.center() - text.size() / 2.0, text, Color32::WHITE);
        }
        part > 0
    }

    fn draw_covers(
        &mut self,
        ui: &mut egui::Ui,
        viewport: Rect,
        sheet: &Sheet,
        items: &[Item],
        active: bool,
        outcome: &mut Outcome,
    ) {
        ui.set_height(sheet.height(items.len()));
        let origin = ui.max_rect().min.to_vec2();
        let painter = ui.painter().clone();
        let rows = |y: f32| (y / sheet.cell.y).max(0.0) as usize;
        let first = rows(viewport.top()) * sheet.columns;
        let last = ((rows(viewport.bottom()) + 1) * sheet.columns).min(items.len());
        let mut go = None;
        let mut spread = None;
        for (at, item) in items.iter().enumerate().take(last).skip(first) {
            let place = sheet.place(at).translate(origin);
            let (rect, progress, title, id) = match item {
                Item::Folder(folder) => {
                    self.draw_folder(&painter, folder, place);
                    let read = folder.finished as f32 / folder.comics.len().max(1) as f32;
                    let read = (folder.finished > 0).then_some(read);
                    (place, read, &folder.name, egui::Id::unique(&folder.path))
                }
                Item::Stack(stack) => {
                    let rect = self.draw_stack(&painter, stack, place);
                    let read = (stack.read > 0.0).then_some(stack.read);
                    let id = egui::Id::unique(("stack", &stack.key));
                    (rect, read, &stack.name, id)
                }
                Item::Comic {
                    index,
                    progress,
                    path,
                } => {
                    let rect = self.draw_cover_of(&painter, *index, place);
                    let title = &self.comics[*index].title;
                    (rect, *progress, title, egui::Id::unique(path))
                }
            };
            if let Some(progress) = progress {
                let line = Rect::from_min_max(rect.left_bottom() - vec2(0.0, 5.0), rect.max);
                painter.rect_filled(line, 0.0, Color32::from_black_alpha(190));
                let done = line.with_max_x(line.left() + line.width() * progress);
                painter.rect_filled(done, 0.0, ACCENT);
            }
            let captions = sheet.cell.y > sheet.cover.y + GAP;
            // Small covers speak for themselves, folders do not.
            let group = !matches!(item, Item::Comic { .. });
            if captions || group {
                let mut text = caption(&painter, title, place.width());
                if text.elided && group {
                    // The number that tells folders apart is often at the end.
                    let letters: Vec<char> = title.chars().collect();
                    let most = (1..letters.len())
                        .collect::<Vec<_>>()
                        .partition_point(|keep| {
                            let shorter = without_middle(&letters, *keep);
                            !caption(&painter, &shorter, place.width()).elided
                        });
                    text = caption(&painter, &without_middle(&letters, most), place.width());
                }
                let mut top = pos2(place.center().x, place.bottom() + 4.0);
                if !captions {
                    top.y = place.center().y - text.size().y / 2.0;
                    let back = Rect::from_center_size(
                        place.center(),
                        vec2(place.width(), text.size().y + 6.0),
                    );
                    painter.rect_filled(back, 0.0, Color32::from_black_alpha(200));
                }
                painter.galley(top, text, Color32::WHITE);
            }
            let response = ui.interact(
                place,
                ui.scope_id().with(("item", id)),
                egui::Sense::click(),
            );
            if at == self.selected {
                let stroke = Stroke::new(3.0, ACCENT);
                painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Outside);
            }
            let hovered = response.hovered() && active;
            let mut leafed = false;
            if hovered {
                if let (Item::Comic { index, .. }, Some(pointer)) = (item, response.hover_pos()) {
                    leafed = self.leaf_through(&painter, *index, place, pointer);
                }
                let stroke = Stroke::new(2.0, Color32::WHITE);
                painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Outside);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let clicked = response.clicked() && active;
            match item {
                Item::Folder(folder) => {
                    if clicked {
                        go = Some(folder.path.clone());
                    }
                    response.on_hover_ui(|ui| describe_folder(ui, folder));
                }
                Item::Stack(stack) => {
                    if clicked {
                        spread = Some(stack.key.clone());
                    }
                    response.on_hover_ui(|ui| describe_stack(ui, stack));
                }
                Item::Comic { index, path, .. } => {
                    if hovered {
                        outcome.pointed = Some(path.clone());
                    }
                    if clicked {
                        outcome.open = Some(path.clone());
                    }
                    let comic = &self.comics[*index];
                    let failure = self.failed.get(&comic.id);
                    // The description would lie over the pages.
                    if !leafed {
                        response.on_hover_ui(|ui| describe(ui, comic, progress, failure));
                    }
                }
            }
        }
        if std::mem::take(&mut self.scroll_to_selected) {
            let place = sheet.place(self.selected).translate(origin);
            let place = place.with_max_y(place.top() + sheet.cell.y).expand(GAP);
            ui.scroll_to_rect(place, None);
        }
        self.ask_for_covers();
        if self.textures.len() > MOST_TEXTURES {
            self.textures.retain(|_, (_, used)| *used == self.frame);
        }
        if let Some(folder) = go {
            self.go_to(folder);
            ui.ctx().request_repaint();
        }
        if let Some(key) = spread {
            self.open_stack(key);
            ui.ctx().request_repaint();
        }
    }
}

/// Which of `parts` equal parts of a cover is under the pointer.
fn leaf_at(x: f32, place: Rect, parts: usize) -> usize {
    let along = (x - place.left()) / place.width().max(1.0);
    ((along * parts as f32).max(0.0) as usize).min(parts.saturating_sub(1))
}

/// A name in two lines at most.
fn caption(painter: &egui::Painter, name: &str, width: f32) -> Arc<egui::Galley> {
    let font = FontId::proportional(12.0);
    let color = Color32::from_gray(225);
    let name = printable(painter.ctx(), name);
    let mut job = egui::text::LayoutJob::simple(name, font, color, width);
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = false;
    job.halign = egui::Align::Center;
    painter.layout_job(job)
}

/// The first and last letters, `keep` together.
fn without_middle(letters: &[char], keep: usize) -> String {
    let (start, end) = (keep.div_ceil(2), letters.len() - keep / 2);
    let start: String = letters[..start].iter().collect();
    let end: String = letters[end..].iter().collect();
    format!("{}…{}", start.trim_end(), end.trim_start())
}

/// Without the signs that the font does not have, which would show as boxes.
fn printable(ctx: &egui::Context, name: &str) -> String {
    let font = FontId::proportional(12.0);
    ctx.fonts_mut(|fonts| {
        name.chars()
            .filter(|c| fonts.has_glyph(&font, *c))
            .collect()
    })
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

/// The comics on the sheet and in its folders, each counted once.
fn comics_in(items: &[Item]) -> usize {
    let mut comics = HashSet::new();
    for item in items {
        match item {
            Item::Folder(folder) => comics.extend(&folder.comics),
            Item::Stack(stack) => comics.extend(&stack.comics),
            Item::Comic { index, .. } => {
                comics.insert(index);
            }
        }
    }
    comics.len()
}

fn describe_folder(ui: &mut egui::Ui, folder: &Folder) {
    ui.set_max_width(420.0);
    ui.strong(printable(ui.ctx(), &folder.name));
    let comics = folder.comics.len();
    let noun = if comics == 1 { "comic" } else { "comics" };
    ui.label(format!("{comics} {noun}, {} finished", folder.finished));
}

fn describe_stack(ui: &mut egui::Ui, stack: &Stack) {
    ui.set_max_width(420.0);
    ui.strong(printable(ui.ctx(), &stack.name));
    ui.label(format!(
        "{} comics, {} finished, {} started, {:.0}% read",
        stack.comics.len(),
        stack.finished,
        stack.started,
        stack.read * 100.0
    ));
}

fn describe(ui: &mut egui::Ui, comic: &Comic, progress: Option<f32>, failure: Option<&String>) {
    ui.set_max_width(420.0);
    ui.strong(&comic.title);
    if !comic.folder.as_os_str().is_empty() {
        ui.label(format!("In {}", comic.folder.display()));
    }
    let read = match progress {
        None => "not read yet".to_owned(),
        Some(p) if p >= 1.0 => "finished".to_owned(),
        Some(p) => format!("{:.0}% read", (p * 100.0).max(1.0)),
    };
    ui.label(format!("{:.0} MB, {read}", comic.size as f64 / 1e6));
    if !comic.copies.is_empty() {
        let copies = comic.copies.len();
        let noun = if copies == 1 { "copy" } else { "copies" };
        ui.label(format!("{copies} more {noun} in other folders"));
    }
    if let Some(failure) = failure {
        ui.label(failure);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
