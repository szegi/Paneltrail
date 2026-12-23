//! The first page of a comic alone, with as little reading from the disk as possible: a library
//! of thousands of comics is often on a slow disk.

use super::open::detect_format;
use super::read::{MAX_PAGE_BYTES, read_page, too_large};
use super::{ArchiveFormat, ComicArchive, PageFile, epub, is_ignored_path, is_supported_image};
use sevenz_rust2::{ArchiveReader as SevenZReader, Password};
use std::cmp::Ordering;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use zip::ZipArchive;

const NO_PAGES: &str = "No supported images found in this archive.";

impl ComicArchive {
    /// The image file of a comic's first page. Unlike opening the comic, it neither looks at
    /// each page nor unpacks others.
    pub fn cover_file(path: &Path) -> Result<PageFile, String> {
        match detect_format(path)? {
            ArchiveFormat::Zip => match from_zip(path)? {
                Some(cover) => Ok(cover),
                None => Self::open(path)?.page_file(0),
            },
            ArchiveFormat::SevenZ => from_7z(path),
            ArchiveFormat::Rar => from_rar(path),
            ArchiveFormat::Pdf => Self::open(path)?.page_file(0),
        }
    }

    /// Whether the first page in a RAR file is surely the first one of the comic.
    #[cfg(test)]
    pub fn starts_with_its_cover(path: &Path) -> bool {
        let Ok(listing) = unrar::Archive::new(path).open_for_listing() else {
            return false;
        };
        let names = listing.flatten().filter(|entry| entry.is_file());
        let mut names = names.map(|entry| entry.filename.to_string_lossy().into_owned());
        names
            .find(|n| is_page(n))
            .is_some_and(|n| starts_a_comic(&n))
    }
}

fn is_page(name: &str) -> bool {
    !name.ends_with('/') && !is_ignored_path(name) && is_supported_image(name)
}

/// By the list at the end of the file. `None` for a book that has its own order of pages.
fn from_zip(path: &Path) -> Result<Option<PageFile>, String> {
    let file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("Failed to read ZIP/CBZ archive: {e}"))?;
    if archive.index_for_name(epub::CONTAINER).is_some() {
        return Ok(None);
    }
    let raw = archive.file_names_raw();
    let names = archive.file_names().zip(raw).map(|(name, raw)| {
        name.map_or_else(
            |_| String::from_utf8_lossy(raw).into_owned(),
            |name| name.into_owned(),
        )
    });
    let first = names
        .enumerate()
        .filter(|(_, name)| is_page(name))
        .min_by(|a, b| natord::compare(&a.1, &b.1));
    let (index, name) = first.ok_or(NO_PAGES)?;
    let mut entry = archive
        .by_index(index)
        .map_err(|e| format!("Failed to read '{name}': {e}"))?;
    let size = entry.size();
    let bytes = read_page(&mut entry, size);
    let bytes = bytes.map_err(|e| format!("Failed to decompress '{name}': {e}"))?;
    Ok(Some(PageFile::Read(bytes)))
}

fn from_7z(path: &Path) -> Result<PageFile, String> {
    let file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
    let mut reader = SevenZReader::new(BufReader::new(file), Password::empty())
        .map_err(|e| format!("Failed to read 7Z/CB7 archive: {e}"))?;
    let files = reader.archive().files.iter();
    let cover = files
        .filter(|entry| !entry.is_directory() && entry.has_stream())
        .filter(|entry| !is_ignored_path(entry.name()) && is_supported_image(entry.name()))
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

/// In one pass. A RAR file has no list of what is in it: finding all names means going through
/// the whole file, or even unpacking it, so this stops at a page that is surely the first.
fn from_rar(path: &Path) -> Result<PageFile, String> {
    let mut archive = unrar::Archive::new(path)
        .open_for_processing()
        .map_err(|e| format!("Failed to read RAR/CBR archive: {e}"))?;
    let mut first: Option<(String, Vec<u8>)> = None;
    while let Some(header) = archive
        .read_header()
        .map_err(|e| format!("Failed to inspect RAR entry: {e}"))?
    {
        let entry = header.entry();
        let name = entry.filename.to_string_lossy().into_owned();
        let earlier = |known: &str| natord::compare(&name, known) == Ordering::Less;
        let wanted = entry.is_file()
            && is_page(&name)
            && first.as_ref().is_none_or(|(known, _)| earlier(known));
        if !wanted {
            archive = header
                .skip()
                .map_err(|e| format!("Failed to skip RAR entry: {e}"))?;
            continue;
        }
        if entry.unpacked_size > MAX_PAGE_BYTES {
            return Err(too_large(&name));
        }
        let (bytes, next) = header
            .read()
            .map_err(|e| format!("Failed to decompress '{name}': {e}"))?;
        if starts_a_comic(&name) {
            return Ok(PageFile::Read(bytes));
        }
        first = Some((name, bytes));
        archive = next;
    }
    first
        .map(|(_, bytes)| PageFile::Read(bytes))
        .ok_or_else(|| NO_PAGES.into())
}

/// Whether the last number in the name of a page is 0 or 1, as in "Saga 012-000.jpg". There may
/// be a page 0 besides a page 1, but packers put files in the order of their names, so it would
/// have come first.
fn starts_a_comic(name: &str) -> bool {
    let stem = Path::new(name).file_stem().unwrap_or_default();
    let stem = stem.to_string_lossy();
    let digits = stem.trim_end_matches(|c: char| !c.is_ascii_digit());
    let rest = digits.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = &digits[rest.len()..];
    !number.is_empty() && matches!(number.trim_start_matches('0'), "" | "1")
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Folder, pack, png};
    use super::*;
    use zip::CompressionMethod::{Deflated, Stored};

    fn cover(path: &Path) -> Vec<u8> {
        ComicArchive::cover_file(path).unwrap().to_vec()
    }

    fn checksum(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |sum, &byte| {
            (0..8).fold(sum ^ u32::from(byte), |sum, _| {
                (sum >> 1) ^ (0xedb8_8320 * (sum & 1))
            })
        })
    }

    /// A RAR file with nothing packed smaller. What follows the last page may be broken.
    fn rar(files: &[(&str, Vec<u8>)], broken_end: bool) -> Vec<u8> {
        rar_marked(0, files, broken_end)
    }

    /// The same with these flags for the whole archive.
    fn rar_marked(flags: u8, files: &[(&str, Vec<u8>)], broken_end: bool) -> Vec<u8> {
        let block = |rest: &[u8]| {
            let sum = checksum(rest) as u16;
            [&sum.to_le_bytes()[..], rest].concat()
        };
        let mut all = b"Rar!\x1a\x07\x00".to_vec();
        all.extend(block(&[0x73, flags, 0, 13, 0, 0, 0, 0, 0, 0, 0]));
        for (name, bytes) in files {
            let size = (bytes.len() as u32).to_le_bytes();
            let mut head = vec![0x74, 0, 0x80];
            head.extend((32 + name.len() as u16).to_le_bytes());
            head.extend([size, size].concat());
            head.push(3);
            head.extend(checksum(bytes).to_le_bytes());
            head.extend([0, 0, 0x21, 0x50, 20, 0x30]);
            head.extend((name.len() as u16).to_le_bytes());
            head.extend(0o100_644u32.to_le_bytes());
            head.extend(name.as_bytes());
            all.extend(block(&head));
            all.extend(bytes);
        }
        if broken_end {
            all.extend([0x55; 40]);
        } else {
            all.extend(block(&[0x7b, 0, 0x40, 7, 0]));
        }
        all
    }

    #[test]
    fn the_cover_is_the_first_page() {
        let folder = Folder::new("covers");
        let names = ["notes.txt", "p10.png", "p2.png", "__MACOSX/a.png", "p3.png"];
        let files: Vec<(String, Vec<u8>)> = names
            .iter()
            .map(|n| (*n).to_owned())
            .zip((1..).map(png))
            .collect();
        for (name, method) in [("a.cbz", Stored), ("b.cbz", Deflated)] {
            let path = folder.0.join(name);
            pack(&path, method, &files);
            assert_eq!(cover(&path), png(3));
            let opened = ComicArchive::open(&path).unwrap();
            assert_eq!(cover(&path), opened.page_file(0).unwrap().to_vec());
        }
        pack(&folder.0.join("c.cbz"), Stored, &files[..1]);
        assert!(ComicArchive::cover_file(&folder.0.join("c.cbz")).is_err());

        // Without a page 1 every name has to be seen.
        let path = folder.0.join("d.cbr");
        let pages: Vec<_> = files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect();
        std::fs::write(&path, rar(&pages, false)).unwrap();
        assert_eq!(cover(&path), png(3));
        let opened = ComicArchive::open(&path).unwrap();
        assert_eq!(opened.page_file(0).unwrap().to_vec(), png(3));
    }

    #[test]
    fn a_solid_rar_is_listed_without_unpacking_it() {
        const SOLID: u8 = 8;
        let folder = Folder::new("rar-solid");
        let path = folder.0.join("a.cbr");
        let pages = [("2.png", png(2)), ("1.png", png(1)), ("10.png", png(3))];
        let mut bytes = rar_marked(SOLID, &pages, false);
        // Unpacking this page fails, which must not matter to the list of pages.
        let damaged = png(2);
        let at = bytes.windows(damaged.len()).position(|w| w == damaged);
        bytes[at.unwrap() + 20] ^= 0xff;
        std::fs::write(&path, bytes).unwrap();
        let comic = ComicArchive::open(&path).unwrap();
        assert_eq!(comic.page_count(), 3);
    }

    #[test]
    fn the_comic_info_of_a_rar_is_read_wherever_it_is() {
        let folder = Folder::new("rar-info");
        let info = b"<ComicInfo><Series>Saga</Series></ComicInfo>".to_vec();
        for flags in [0, 8] {
            let path = folder.0.join(format!("{flags}.cbr"));
            let files = [("1.png", png(1)), ("ComicInfo.xml", info.clone())];
            std::fs::write(&path, rar_marked(flags, &files, false)).unwrap();
            let comic = ComicArchive::open(&path).unwrap();
            assert_eq!(comic.page_count(), 1);
            let title = comic.comic_info().and_then(|info| info.header_label());
            assert!(title.is_some_and(|title| title.contains("Saga")));
            assert_eq!(comic.page_file(0).unwrap().to_vec(), png(1));
        }
    }

    #[test]
    fn a_rar_is_not_read_beyond_its_first_page() {
        let folder = Folder::new("rar-cover");
        let path = folder.0.join("a.cbr");
        let pages = [("a 012-000.png", png(7)), ("a 012-001.png", png(8))];
        std::fs::write(&path, rar(&pages, true)).unwrap();
        assert!(ComicArchive::open(&path).is_err());
        assert_eq!(cover(&path), png(7));
    }

    #[test]
    fn the_first_page_is_known_by_its_number() {
        for name in ["Saga 012-000.jpg", "01.jpg", "x/1.png", "Page 1a.jpg"] {
            assert!(starts_a_comic(name), "{name}");
        }
        for name in ["Saga 2.jpg", "10.jpg", "cover.jpg", "2000.jpg", "1/x.png"] {
            assert!(!starts_a_comic(name), "{name}");
        }
    }
}
