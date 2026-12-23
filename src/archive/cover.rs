//! The first page of a comic alone, for the library. It makes covers of thousands of comics,
//! often from a hard disk, where every jump within a file takes time. So as little as possible is
//! read, and pages after the first not at all.

use super::epub::CONTAINER;
use super::open::detect_format;
use super::read::{MAX_PAGE_BYTES, read_page, too_large};
use super::{ArchiveFormat, ComicArchive, PageFile, is_ignored_path, is_supported_image};
use sevenz_rust2::{ArchiveReader as SevenZReader, Password};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use zip::ZipArchive;

const NO_PAGES: &str = "No supported images found in this archive.";

impl ComicArchive {
    /// The image file of the first page, without reading the comic any further than needed.
    pub fn cover_file(path: &Path) -> Result<PageFile, String> {
        match detect_format(path)? {
            ArchiveFormat::Zip => of_zip(path)?.map_or_else(|| first_page(path), Ok),
            ArchiveFormat::SevenZ => of_7z(path),
            ArchiveFormat::Rar => of_rar(path),
            ArchiveFormat::Pdf => first_page(path),
        }
    }
}

/// By opening the comic as for reading.
fn first_page(path: &Path) -> Result<PageFile, String> {
    ComicArchive::open(path)?.page_file(0)
}

fn is_page(name: &str) -> bool {
    !is_ignored_path(name) && is_supported_image(name)
}

/// From the list of files at the end of the archive. `None` for an EPUB, which has an order of
/// its own.
fn of_zip(path: &Path) -> Result<Option<PageFile>, String> {
    let file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("Failed to read ZIP/CBZ archive: {e}"))?;
    if archive.index_for_name(CONTAINER).is_some() {
        return Ok(None);
    }
    let names = archive.file_names().zip(archive.file_names_raw());
    let names = names.map(|(name, raw)| match name {
        Ok(name) => name.into_owned(),
        Err(_) => String::from_utf8_lossy(raw).into_owned(),
    });
    let (index, name) = (names.enumerate())
        .filter(|(_, name)| is_page(name))
        .min_by(|a, b| natord::compare(&a.1, &b.1))
        .ok_or(NO_PAGES)?;
    let failed = |e: String| format!("Failed to read '{name}': {e}");
    let mut entry = archive.by_index(index).map_err(|e| failed(e.to_string()))?;
    let size = entry.size();
    let bytes = read_page(&mut entry, size).map_err(|e| failed(e.to_string()))?;
    Ok(Some(PageFile::Read(bytes)))
}

fn of_7z(path: &Path) -> Result<PageFile, String> {
    let file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
    let mut reader = SevenZReader::new(BufReader::new(file), Password::empty())
        .map_err(|e| format!("Failed to read 7Z/CB7 archive: {e}"))?;
    let files = reader.archive().files.iter();
    let cover = files
        .filter(|entry| !entry.is_directory() && entry.has_stream())
        .filter(|entry| is_page(entry.name()))
        .min_by(|a, b| natord::compare(a.name(), b.name()))
        .ok_or(NO_PAGES)?;
    let name = cover.name().to_owned();
    if cover.size() > MAX_PAGE_BYTES {
        return Err(too_large(&name));
    }
    reader
        .read_file(&name)
        .map(PageFile::Read)
        .map_err(|e| format!("Failed to decompress '{name}': {e}"))
}

/// A RAR archive has no list of its files: each says only where the next one starts.
fn of_rar(path: &Path) -> Result<PageFile, String> {
    let cover = first_name_in_rar(path)?;
    let mut archive = unrar::Archive::new(path)
        .open_for_processing()
        .map_err(|e| format!("Failed to reopen RAR archive: {e}"))?;
    while let Some(header) = archive
        .read_header()
        .map_err(|e| format!("Failed to read RAR header: {e}"))?
    {
        let entry = header.entry();
        if entry.filename.to_string_lossy() != cover {
            archive = header
                .skip()
                .map_err(|e| format!("Failed to skip RAR entry: {e}"))?;
            continue;
        }
        if entry.unpacked_size > MAX_PAGE_BYTES {
            return Err(too_large(&cover));
        }
        let (bytes, _) = header
            .read()
            .map_err(|e| format!("Failed to decompress '{cover}': {e}"))?;
        return Ok(PageFile::Read(bytes));
    }
    Err(format!("'{cover}' was not found in the archive"))
}

/// The name of the first page. Only the names are read, and none after a clear beginning.
fn first_name_in_rar(path: &Path) -> Result<String, String> {
    let archive = unrar::Archive::new(path)
        .open_for_listing()
        .map_err(|e| format!("Failed to read RAR/CBR archive: {e}"))?;
    let mut names: Vec<String> = Vec::new();
    for entry in archive {
        let entry = entry.map_err(|e| format!("Failed to inspect RAR entry: {e}"))?;
        let name = entry.filename.to_string_lossy();
        if entry.is_file() && is_page(&name) {
            names.push(name.into_owned());
            if is_beginning(&names) {
                return Ok(names.swap_remove(0));
            }
        }
    }
    names
        .into_iter()
        .min_by(|a, b| natord::compare(a, b))
        .ok_or_else(|| NO_PAGES.into())
}

/// Whether the first files of an archive show that its pages are packed in their order, starting
/// with the first one: three in a row in one folder, numbered from 0. A start at 1 is not enough,
/// as the cover can be a page 0 that was added at the end.
fn is_beginning(names: &[String]) -> bool {
    let [first, second, third] = names else {
        return false;
    };
    let split = |name: &str| {
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let start = stem.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let number = stem[start..].parse::<u32>().ok();
        number.map(|number| (stem[..start].to_owned(), number))
    };
    match (split(first), split(second), split(third)) {
        (Some((a, first)), Some((b, second)), Some((c, third))) => {
            a == b && b == c && (first, second, third) == (0, 1, 2)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Folder, pack, png};
    use super::*;
    use std::time::{Duration, Instant};
    use zip::CompressionMethod::{Deflated, Stored};

    #[test]
    fn the_cover_of_a_zip_is_its_first_page_in_natural_order() {
        let folder = Folder::new("cover");
        let files: Vec<_> = [
            ("10.png", 10),
            ("__MACOSX/1.png", 3),
            ("2.png", 2),
            ("notes.txt", 4),
        ]
        .map(|(name, level)| (name.to_owned(), png(level)))
        .into();
        for method in [Stored, Deflated] {
            let path = folder.0.join("comic.cbz");
            pack(&path, method, &files);
            assert_eq!(*ComicArchive::cover_file(&path).unwrap(), *png(2));
            assert_eq!(*first_page(&path).unwrap(), *png(2));
        }
        let path = folder.0.join("empty.cbz");
        pack(&path, Stored, &files[3..]);
        assert_eq!(
            ComicArchive::cover_file(&path).err().as_deref(),
            Some(NO_PAGES)
        );
    }

    #[test]
    fn only_a_clear_beginning_spares_reading_the_other_names() {
        let clear = |names: [&str; 3]| is_beginning(&names.map(str::to_owned));
        assert!(clear(["Saga 000.jpg", "Saga 001.jpg", "Saga 002.jpg"]));
        assert!(clear(["a/00.jpg", "a/01.png", "a/02.jpg"]));
        assert!(!clear(["a/01.jpg", "a/02.png", "a/03.jpg"]));
        assert!(!clear(["2.jpg", "3.jpg", "4.jpg"]));
        assert!(!clear(["1.jpg", "10.jpg", "11.jpg"]));
        assert!(!clear(["a/00.jpg", "b/01.jpg", "b/02.jpg"]));
        assert!(!clear(["cover.jpg", "01.jpg", "02.jpg"]));
        assert!(!clear(["00.jpg", "01.jpg", "01b.jpg"]));
    }

    /// Compares covers with the first pages of opened comics, and the time both take:
    /// `PANELTRAIL_TEST_LIBRARY=path/to/comics cargo test covers_of_a_library -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a folder of comics"]
    fn covers_of_a_library() {
        const TIME: Duration = Duration::from_secs(40);
        let folder = std::env::var_os("PANELTRAIL_TEST_LIBRARY").expect("a folder of comics");
        let mut folders = vec![std::path::PathBuf::from(folder)];
        let mut comics = Vec::new();
        while let Some(folder) = folders.pop() {
            for file in std::fs::read_dir(folder).unwrap().flatten() {
                let path = file.path();
                if path.is_dir() {
                    folders.push(path);
                } else if crate::archive::is_supported_archive(&path) {
                    comics.push(path);
                }
            }
        }
        // Another selection every time, as Windows keeps what was read in memory.
        let seed = std::process::id().to_le_bytes();
        comics.sort_by_key(|path| {
            let name = path.to_string_lossy();
            crate::identity::fnv1a(&[name.as_bytes(), &seed].concat())
        });
        let mut sums = std::collections::BTreeMap::<String, (u32, Duration, Duration)>::new();
        let (started, mut different) = (Instant::now(), 0);
        for (i, path) in comics.iter().enumerate() {
            if started.elapsed() > TIME {
                break;
            }
            let timed = |read: &dyn Fn() -> Result<PageFile, String>| {
                let started = Instant::now();
                (read(), started.elapsed())
            };
            let cover = || timed(&|| ComicArchive::cover_file(path));
            let page = || timed(&|| first_page(path));
            // The second one finds part of the file in memory, so they take turns.
            let (cover, page) = if i % 2 == 0 {
                let cover = cover();
                (cover, page())
            } else {
                let page = page();
                (cover(), page)
            };
            match (&cover.0, &page.0) {
                (Ok(cover), Ok(page)) if **cover != **page => {
                    different += 1;
                    println!("another picture: {}", path.display());
                }
                (Ok(_), Err(e)) | (Err(e), Ok(_)) => println!("{}: {e}", path.display()),
                _ => {}
            }
            let kind = path.extension().unwrap_or_default().to_string_lossy();
            let first = if i % 2 == 0 { "cover" } else { "page" };
            let sum = sums.entry(format!("{kind}, {first} first")).or_default();
            *sum = (sum.0 + 1, sum.1 + cover.1, sum.2 + page.1);
        }
        for (kind, (count, cover, page)) in sums {
            let each = |time: Duration| time / count;
            println!(
                "{kind}: {count} comics, cover {:?}, before {:?}",
                each(cover),
                each(page)
            );
        }
        assert_eq!(different, 0);
    }
}
