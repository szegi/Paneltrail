//! Recognises a comic after its file was moved, renamed or given new tags, so that its place,
//! pins, translations and stats stay with it.
//!
//! Everything about a comic is stored under an id made of its file name and size. A list beside
//! the settings adds fingerprints of the file to that id. A file with an unknown name is
//! compared with them, and if it matches, it goes on with the id the comic already has.

use crate::archive::page_checksums;
use crate::state::{AppState, write_file};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// How much of the beginning and of the end of a file is looked at.
const END: u64 = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Print {
    size: u64,
    /// BLAKE3 of the size and both ends of the file: the same after renaming.
    ends: String,
    /// BLAKE3 of the checksums of all pages, for ZIP: the same after changing tags or names of
    /// pages too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pages: Option<String>,
}

impl Print {
    fn of(path: &Path) -> Option<Self> {
        let (size, ends) = ends_of(path)?;
        Some(Self {
            size,
            ends,
            pages: pages_of(path),
        })
    }

    fn is_same(&self, other: &Self) -> bool {
        (self.size == other.size && self.ends == other.ends)
            || (self.pages.is_some() && self.pages == other.pages)
    }
}

fn ends_of(path: &Path) -> Option<(u64, String)> {
    let mut file = File::open(path).ok()?;
    let size = file
        .metadata()
        .ok()
        .filter(|m| m.is_file() && m.len() > 0)?;
    let size = size.len();
    let mut hash = blake3::Hasher::new();
    hash.update(&size.to_le_bytes());
    let mut part = Vec::new();
    (&mut file).take(END).read_to_end(&mut part).ok()?;
    hash.update(&part);
    if size > END {
        part.clear();
        file.seek(SeekFrom::Start(size.saturating_sub(END).max(END)))
            .ok()?;
        file.take(END).read_to_end(&mut part).ok()?;
        hash.update(&part);
    }
    Some((size, hash.finalize().to_hex().to_string()))
}

fn pages_of(path: &Path) -> Option<String> {
    let mut pages = page_checksums(path)?;
    // Renamed pages may come in another order.
    pages.sort_unstable();
    let mut hash = blake3::Hasher::new();
    for (checksum, size) in pages {
        hash.update(&checksum.to_le_bytes());
        hash.update(&size.to_le_bytes());
    }
    Some(hash.finalize().to_hex().to_string())
}

/// What is kept on disk.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    /// By the id a comic had first.
    comics: HashMap<String, Print>,
    /// Ids that its file would have by its later names, and the one it goes on with.
    renamed: HashMap<String, String>,
}

#[derive(Default)]
struct Index {
    book: Book,
    /// Ids that have something stored under them, so they never become another comic.
    taken: HashSet<String>,
    /// Unknown files already compared with all known comics of their size.
    strangers: HashSet<String>,
    /// The sizes of the files opened since the program started, and of those that come next.
    sizes: HashMap<PathBuf, u64>,
    /// Where comics were met since the program started, such as in the library, by their ids.
    places: HashMap<String, PathBuf>,
}

impl Index {
    fn known(&self, id: &str) -> Option<String> {
        if let Some(first) = self.book.renamed.get(id) {
            return Some(first.clone());
        }
        let own = self.book.comics.contains_key(id) || self.taken.contains(id);
        (own || self.strangers.contains(id)).then(|| id.to_owned())
    }

    fn has_size(&self, size: u64) -> bool {
        self.book.comics.values().any(|p| p.size == size)
    }

    fn first_with(&self, same: impl Fn(&Print) -> bool) -> Option<String> {
        let mut ids: Vec<&String> = (self.book.comics.iter())
            .filter(|(_, print)| same(print))
            .map(|(id, _)| id)
            .collect();
        // Any would do, but it has to be the same one every time.
        ids.sort_unstable();
        ids.first().map(|id| (*id).clone())
    }

    /// Notes the fingerprint of a comic that is being read, or finds out which one it is.
    fn meet(&mut self, id: &str, print: Print) {
        if self.book.renamed.contains_key(id) || self.book.comics.contains_key(id) {
            return;
        }
        let first = (!self.taken.contains(id))
            .then(|| self.first_with(|p| p.is_same(&print)))
            .flatten();
        match first {
            Some(first) => {
                self.book.renamed.insert(id.to_owned(), first);
            }
            None => {
                self.book.comics.insert(id.to_owned(), print);
            }
        }
        self.strangers.clear();
    }
}

static INDEX: Mutex<Option<Index>> = Mutex::new(None);

fn file() -> PathBuf {
    AppState::path().with_file_name("paneltrail_comics.json")
}

fn read_book() -> Book {
    // Tests leave no files beside the program.
    if cfg!(test) {
        return Book::default();
    }
    // An unreadable file is put aside and the user told, instead of written over.
    crate::state::read_json(&file())
}

fn index() -> MutexGuard<'static, Option<Index>> {
    let mut index = INDEX.lock().unwrap_or_else(PoisonError::into_inner);
    index.get_or_insert_with(|| Index {
        book: read_book(),
        ..Index::default()
    });
    index
}

/// Looks at or changes the index, which is never locked while a comic's file is read.
fn with<T>(act: impl FnOnce(&mut Index) -> T) -> T {
    act(index().as_mut().expect("filled above"))
}

fn save() {
    if cfg!(test) {
        return;
    }
    with(|index| {
        // Another running Paneltrail may have added some.
        let other = read_book();
        for (id, print) in other.comics {
            index.book.comics.entry(id).or_insert(print);
        }
        for (id, first) in other.renamed {
            index.book.renamed.entry(id).or_insert(first);
        }
        if let Ok(json) = serde_json::to_string(&index.book) {
            if let Some(folder) = file().parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            write_file(&file(), &json);
        }
    });
}

/// The id of a comic. It stays the same when the file is moved, and when it is renamed too if
/// Paneltrail has met the comic before. For a comic that was opened the drive is not asked: it
/// may be gone by now, which must not make it another comic, nor hold up the window.
pub fn comic_id(path: &Path) -> String {
    if let Some(id) = stream_id(path) {
        return id;
    }
    let name = path.file_name().unwrap_or(path.as_os_str());
    let size = with(|index| index.sizes.get(path).copied());
    let size = size.unwrap_or_else(|| std::fs::metadata(path).map_or(0, |m| m.len()));
    comic_id_of(path, &name.to_string_lossy(), size)
}

/// The comic as it was read while it arrived, and the file it was saved in.
static SAVED: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());

/// A comic read while it arrived is a file now: that one goes on with its place, pins and all.
pub fn saved_as(stream: &Path, file: &Path) {
    let (first, name) = (comic_id(stream), file.file_name().unwrap_or_default());
    let id = id_of(&name.to_string_lossy(), remember_size(file));
    let print = Print::of(file);
    with(|index| {
        // One that was saved before, and deleted since, has its own.
        if index.book.comics.contains_key(&id) || index.book.renamed.contains_key(&id) {
            return;
        }
        index.book.renamed.insert(id.clone(), first.clone());
        index.strangers.remove(&id);
        if let Some(print) = print {
            index.book.comics.entry(first).or_insert(print);
        }
    });
    save();
    let mut saved = SAVED.lock().unwrap_or_else(PoisonError::into_inner);
    saved.retain(|(from, _)| from != stream);
    saved.push((stream.to_owned(), file.to_owned()));
}

/// Where a comic stays: the file it was saved in, if it was read while it arrived.
pub fn lasting(path: &Path) -> PathBuf {
    let saved = SAVED.lock().unwrap_or_else(PoisonError::into_inner);
    let file = saved.iter().find(|(from, to)| from == path && to.is_file());
    file.map_or(path, |(_, to)| to).to_owned()
}

/// A comic that is still arriving has an id of its own by the folder made for it: chapters of
/// many series have the same name.
fn stream_id(path: &Path) -> Option<String> {
    let folder = path.parent()?.file_name()?;
    crate::streamed::is_streamed(path).then(|| id_of(&folder.to_string_lossy(), 1))
}

/// The same for a file whose name and size are known. Reads from the file only if a known comic
/// has exactly its size.
pub fn comic_id_of(path: &Path, name: &str, size: u64) -> String {
    if size == 0 {
        return id_of(name, size);
    }
    let id = recognise(path, name, size);
    with(|index| match index.places.get_mut(&id) {
        Some(place) if place == path => {}
        Some(place) => path.clone_into(place),
        None => {
            index.places.insert(id.clone(), path.to_owned());
        }
    });
    id
}

fn recognise(path: &Path, name: &str, size: u64) -> String {
    let id = id_of(name, size);
    let (known, worth_it) = with(|index| (index.known(&id), index.has_size(size)));
    if let Some(known) = known {
        return known;
    }
    if worth_it
        && !has_files(&id)
        && let Some((size, ends)) = ends_of(path)
        && let Some(first) = with(|index| index.first_with(|p| p.size == size && p.ends == ends))
    {
        with(|index| index.book.renamed.insert(id, first.clone()));
        save();
        return first;
    }
    with(|index| index.strangers.insert(id.clone()));
    id
}

fn id_of(name: &str, size: u64) -> String {
    format!("{:016x}", fnv1a(format!("{name}|{size}").as_bytes()))
}

pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Whether pins or translations are stored under an id.
fn has_files(id: &str) -> bool {
    let beside = |folder: &str| AppState::path().with_file_name(folder);
    beside("pins").join(id).exists() || beside("translations").join(format!("{id}.json")).exists()
}

/// Asks the drive about a comic that may be opened soon, so that [`comic_id`] need not.
pub fn prepare(path: &Path) {
    if remember_size(path) > 0 {
        comic_id(path);
    }
}

fn remember_size(path: &Path) -> u64 {
    let size = std::fs::metadata(path).map_or(0, |m| m.len());
    if size > 0 {
        with(|index| index.sizes.insert(path.to_owned(), size));
    }
    size
}

/// To be called before a comic is opened: learns to recognise it, or recognises it.
pub fn meet(path: &Path) {
    // A comic still arriving has no lasting file to know it by.
    if crate::streamed::is_streamed(path) {
        return;
    }
    let name = path.file_name().unwrap_or(path.as_os_str());
    let size = remember_size(path);
    let id = id_of(&name.to_string_lossy(), size);
    let met = |index: &mut Index| {
        index.book.comics.contains_key(&id) || index.book.renamed.contains_key(&id)
    };
    if size == 0 || with(met) {
        return;
    }
    let Some(print) = Print::of(path) else {
        return;
    };
    let has_files = has_files(&id);
    with(|index| {
        if has_files {
            index.taken.insert(id.clone());
        }
        index.meet(&id, print);
    });
    save();
}

/// Ids that were in use before fingerprints were kept, and where their comics are, if known.
/// Those files are fingerprinted in the background, so that they can be renamed from now on.
pub fn start(ids: impl Iterator<Item = String>, paths: Vec<PathBuf>) {
    with(|index| index.taken.extend(ids));
    std::thread::spawn(move || {
        let sized = |path: PathBuf| {
            let size = std::fs::metadata(&path).ok()?.len();
            Some((path, size))
        };
        learn(paths.into_iter().filter_map(sized));
    });
}

/// Fingerprints in the background those of the files that have something stored about them. They
/// come with their sizes: asking for those of a large library keeps a slow disk busy for minutes.
pub fn learn(comics: impl Iterator<Item = (PathBuf, u64)>) {
    let wanted: Vec<PathBuf> = with(|index| {
        let wanted = |(path, size): &(PathBuf, u64)| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            let id = id_of(&name.to_string_lossy(), *size);
            index.taken.contains(&id) && !index.book.comics.contains_key(&id)
        };
        comics.filter(wanted).map(|(path, _)| path).collect()
    });
    if !wanted.is_empty() {
        std::thread::spawn(move || wanted.iter().for_each(|path| meet(path)));
    }
}

/// Where a comic is now, if its file was renamed in its folder, or moved to where the library
/// has met it.
pub fn renamed_to(path: &Path, id: &str) -> Option<PathBuf> {
    let files = path
        .parent()
        .and_then(|folder| std::fs::read_dir(folder).ok());
    let mut files = files
        .into_iter()
        .flatten()
        .flatten()
        .map(|file| file.path());
    let renamed = files
        .by_ref()
        .filter(|path| crate::archive::is_supported_archive(path))
        .find(|path| comic_id(path) == id);
    renamed.or_else(|| {
        let place = with(|index| index.places.get(id).cloned());
        place.filter(|place| place.is_file() && comic_id(place) == id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("paneltrail-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn comic(path: &Path, pages: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in pages {
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file(*name, options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn both_ends_and_the_size_count() {
        let folder = folder("ends");
        let path = folder.join("a.cbr");
        let print = |data: &[u8]| {
            std::fs::write(&path, data).unwrap();
            ends_of(&path)
        };
        assert_eq!(print(&[]), None);
        for size in [1, 70_000, 200_000] {
            let mut data = vec![7u8; size];
            let first = print(&data);
            assert!(first.is_some());
            assert_eq!(print(&data), first);
            data[size - 1] = 8;
            assert_ne!(print(&data), first);
            data[size - 1] = 7;
            data.push(7);
            assert_ne!(print(&data), first);
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_chapter_read_online_goes_on_in_its_file() {
        let folder = folder("arrived");
        let stream = |name: &str| folder.join(name).join("Ch. 1.cbstream");
        // Two series with a first chapter.
        assert_ne!(comic_id(&stream("alpha")), comic_id(&stream("omega")));
        let id = comic_id(&stream("alpha"));
        let file = folder.join("Ch. 1.cbz");
        comic(&file, &[("1.jpg", b"chapter one of alpha")]);
        let mut history = crate::history::History::default();
        history.visit(&stream("alpha"), 3, 8, false);
        assert_eq!(history.entries[0].path, stream("alpha"));
        saved_as(&stream("alpha"), &file);
        assert_eq!(comic_id(&file), id);
        assert_eq!(history.page_of(&file), 3);
        // Still open as it arrived, but the next start goes on with the file.
        history.visit(&stream("alpha"), 4, 8, false);
        assert_eq!(history.entries.len(), 1);
        assert_eq!(history.entries[0].path, file);
        // The file may be renamed later like any other.
        let renamed = folder.join("Alpha 1.cbz");
        std::fs::rename(&file, &renamed).unwrap();
        assert_eq!(comic_id(&renamed), id);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn renamed_and_tagged_comics_are_recognised() {
        let folder = folder("renamed");
        let old = folder.join("old name.cbz");
        comic(&old, &[("1.jpg", b"one"), ("2.jpg", b"two")]);
        meet(&old);
        let id = comic_id(&old);

        let new = folder.join("Series #001 (1952).cbz");
        std::fs::rename(&old, &new).unwrap();
        assert_eq!(comic_id(&new), id);
        assert_eq!(renamed_to(&old, &id).as_deref(), Some(new.as_path()));

        // A tagger adds its file and numbers the pages anew: known once it is opened.
        comic(
            &new,
            &[
                ("ComicInfo.xml", b"<ComicInfo/>"),
                ("p02.jpg", b"two"),
                ("p01.jpg", b"one"),
            ],
        );
        meet(&new);
        assert_eq!(comic_id(&new), id);

        // Another comic with the same name, and one of the same size, stay apart.
        comic(&old, &[("1.jpg", b"one"), ("2.jpg", b"other")]);
        meet(&old);
        assert_ne!(comic_id(&old), id);
        let twin = folder.join("twin.cbz");
        comic(&twin, &[("1.jpg", b"one"), ("2.jpg", b"tow")]);
        meet(&twin);
        assert_ne!(comic_id(&twin), id);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_comic_keeps_its_place_when_its_drive_goes_away() {
        let folder = folder("gone");
        let path = folder.join("read now.cbz");
        comic(&path, &[("1.jpg", b"gone one"), ("2.jpg", b"gone two")]);
        meet(&path);
        let id = comic_id(&path);
        let mut history = crate::history::History::default();
        history.visit(&path, 5, 20, false);
        history.set_reached(&path, 9);

        std::fs::remove_dir_all(&folder).unwrap();
        history.visit(&path, 6, 20, false);
        assert_eq!(comic_id(&path), id);
        assert_eq!(history.entries.len(), 1);
        assert_eq!((history.page_of(&path), history.reached_of(&path)), (6, 9));
        // Opened again while it is away, it is still the same.
        meet(&path);
        assert_eq!(comic_id(&path), id);

        // Another file in its place is another comic, once it is opened.
        std::fs::create_dir_all(&folder).unwrap();
        comic(&path, &[("1.jpg", b"quite another comic"), ("2.jpg", b"x")]);
        meet(&path);
        assert_ne!(comic_id(&path), id);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn comics_with_their_own_data_are_not_taken_over() {
        let print = Print {
            size: 5,
            ends: "x".into(),
            pages: None,
        };
        let mut index = Index::default();
        index.taken.insert("b".into());
        index.meet("a", print.clone());
        index.meet("b", print.clone());
        index.meet("c", print);
        assert_eq!(index.known("b").as_deref(), Some("b"));
        assert_eq!(index.known("c").as_deref(), Some("a"));
        assert_eq!(index.known("d"), None);
    }
}
