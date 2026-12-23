// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Opening each kind of archive: ZIP, 7z, RAR and streamed chapters, told apart by their first bytes.

use super::ahead::Jumps;
use super::epub;
use super::info::parse_comic_info;
use super::read::{MAX_PAGE_BYTES, read_page};
use super::{
    ArchiveBackend, ArchiveFormat, ComicArchive, ComicInfo, EMPTY_FILE, MAX_7Z_RAM_CACHE, Readers,
    SevenZPages, Unpacking, ZipPage, ZipPages, apart_reader, is_comic_info, is_ignored_path,
    is_supported_image, may_map,
};
use sevenz_rust2::{Archive as SevenZIndex, ArchiveReader as SevenZReader, Password};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use zip::ZipArchive;

impl ComicArchive {
    pub(super) fn open_streamed(path: &Path) -> Result<Self, String> {
        let manifest = crate::streamed::read_manifest(path)?;
        if manifest.pages == 0 {
            return Err("No supported images found in this archive.".into());
        }
        let folder = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        Ok(Self {
            path: path.to_path_buf(),
            backend: ArchiveBackend::Streamed {
                folder,
                pages: manifest.pages,
            },
            comic_info: manifest
                .comic_info
                .as_deref()
                .and_then(|xml| parse_comic_info(xml.as_bytes())),
            recent: Mutex::default(),
            unpacking: Unpacking::default(),
        })
    }

    pub(super) fn open_zip(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
        let mapped = file.try_clone().ok().filter(|_| may_map(path));
        let mut archive = ZipArchive::new(BufReader::new(file))
            .map_err(|e| format!("Failed to read ZIP/CBZ archive: {e}"))?;

        let mut entries: Vec<(ZipPage, String)> = Vec::new();
        let mut comic_info_idx: Option<usize> = None;

        for i in 0..archive.len() {
            let inspect = |e| format!("Failed to inspect archive entry {i}: {e}");
            // From the list at the end of the file. Looking at the entries themselves would read
            // a little from all over the file, which takes seconds on a slow disk or network.
            let entry = archive.by_index_data(i).map_err(inspect)?;

            let name = entry.name().map_or_else(
                |_| String::from_utf8_lossy(entry.name_raw()).into_owned(),
                |n| n.into_owned(),
            );

            if entry.is_dir() || is_ignored_path(&name) {
                continue;
            }
            if comic_info_idx.is_none() && is_comic_info(&name) {
                comic_info_idx = Some(i);
            } else if is_supported_image(&name) {
                let stored = entry.compression() == zip::CompressionMethod::Stored
                    && entry.size() > 0
                    && entry.size() == entry.compressed_size();
                if entry.encrypted() {
                    // Says what is wrong with it.
                    archive.by_index(i).map_err(inspect)?;
                }
                entries.push((ZipPage { index: i, stored }, name));
            }
        }

        let book = epub::Book::read(&mut archive)?;
        if entries.is_empty() {
            return Err("No supported images found in this archive.".into());
        }

        let pages = if let Some(book) = &book {
            book.in_order(entries)
        } else {
            entries.sort_by(|a, b| natord::compare(&a.1, &b.1));
            entries.into_iter().map(|(page, _)| page).collect()
        };

        let comic_info = comic_info_idx.and_then(|idx| {
            let mut entry = archive.by_index(idx).ok()?;
            parse_comic_info(&read_page(&mut entry, 0).ok()?)
        });
        let comic_info = comic_info.or(book.map(|book| book.info));

        Ok(Self {
            path: path.to_path_buf(),
            backend: ArchiveBackend::Zip(ZipPages {
                path: path.to_path_buf(),
                readers: Readers::new(archive),
                mapped,
                pages,
            }),
            comic_info,
            recent: Mutex::default(),
            unpacking: Unpacking::default(),
        })
    }

    pub(super) fn open_7z(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
        let mut file = BufReader::new(file);
        let index = SevenZIndex::read(&mut file, &Password::empty())
            .map_err(|e| format!("Failed to read 7Z/CB7 archive: {e}"))?;
        if let Some(apart) = Self::open_7z_apart(path, &index, file.get_ref()) {
            return apart;
        }
        let mut reader = SevenZReader::from_archive(index, file, Password::empty());

        let mut total_image_bytes: u64 = 0;
        let mut image_count: usize = 0;

        for entry in &reader.archive().files {
            if entry.is_directory() || !entry.has_stream() {
                continue;
            }
            let name = entry.name();
            if !is_ignored_path(name) && is_supported_image(name) {
                image_count += 1;
                total_image_bytes = total_image_bytes.saturating_add(entry.size());
            }
        }

        if image_count == 0 {
            return Err("No supported images found in this archive.".into());
        }

        // Fast path: decompress solid/normal 7z in one sequential pass into compressed image bytes.
        if total_image_bytes <= MAX_7Z_RAM_CACHE {
            let mut raw_pages: Vec<(String, Vec<u8>)> = Vec::with_capacity(image_count);
            let mut comic_info: Option<ComicInfo> = None;

            reader
                .for_each_entries(|entry, data| {
                    if entry.is_directory() || !entry.has_stream() {
                        return Ok(true);
                    }
                    let name = entry.name();
                    if is_ignored_path(name) {
                        return Ok(true);
                    }

                    if comic_info.is_none() && is_comic_info(name) {
                        comic_info = parse_comic_info(&read_page(data, 0)?);
                    } else if is_supported_image(name) {
                        raw_pages.push((name.to_string(), read_page(data, entry.size())?));
                    }
                    Ok(true)
                })
                .map_err(|e| format!("Failed to decompress 7Z/CB7 archive: {e}"))?;

            raw_pages.sort_by(|a, b| natord::compare(&a.0, &b.0));
            let pages = raw_pages.into_iter().map(|(_, b)| Arc::new(b)).collect();

            return Ok(Self {
                path: path.to_path_buf(),
                backend: ArchiveBackend::SevenZCached { pages },
                comic_info,
                recent: Mutex::default(),
                unpacking: Unpacking::default(),
            });
        }

        // Fallback for very large archives (> 256 MB): stream entries on demand.
        let mut names = Vec::with_capacity(image_count);
        let mut comic_info_name: Option<String> = None;

        for entry in &reader.archive().files {
            if entry.is_directory() || !entry.has_stream() {
                continue;
            }
            let name = entry.name();
            if is_ignored_path(name) {
                continue;
            }
            if comic_info_name.is_none() && is_comic_info(name) {
                comic_info_name = Some(name.to_string());
            } else if is_supported_image(name) {
                names.push(name.to_string());
            }
        }

        names.sort_by(|a, b| natord::compare(a, b));

        let comic_info = comic_info_name.and_then(|name| {
            let bytes = reader.read_file(&name).ok()?;
            parse_comic_info(&bytes)
        });

        Ok(Self {
            path: path.to_path_buf(),
            backend: ArchiveBackend::SevenZStream {
                reader: Box::new(Mutex::new(reader)),
                names,
            },
            comic_info,
            recent: Mutex::default(),
            unpacking: Unpacking::default(),
        })
    }

    /// Opens a 7z archive whose pages can be unpacked one by one, as Komaz 0.2.2 does: then
    /// nothing is unpacked in advance, and pages can be read by several threads at once.
    /// `None` for a solid archive, where each page needs the ones before it.
    fn open_7z_apart(
        path: &Path,
        index: &SevenZIndex,
        file: &File,
    ) -> Option<Result<Self, String>> {
        let mut names = Vec::new();
        let mut comic_info_name = None;
        for entry in &index.files {
            if entry.is_directory() || !entry.has_stream() || is_ignored_path(entry.name()) {
                continue;
            }
            if comic_info_name.is_none() && is_comic_info(entry.name()) {
                comic_info_name = Some(entry.name().to_owned());
            } else if is_supported_image(entry.name()) {
                names.push(entry.name().to_owned());
            }
        }
        if index.is_solid || names.is_empty() || index.blocks.len() < names.len() {
            return None;
        }
        names.sort_by(|a, b| natord::compare(a, b));
        let file = match file.try_clone() {
            Ok(file) => file,
            Err(e) => return Some(Err(format!("Failed to open file: {e}"))),
        };
        let mut reader = apart_reader(index.clone(), BufReader::new(file));
        let comic_info = comic_info_name.and_then(|name| {
            let bytes = reader.read_file(&name).ok()?;
            parse_comic_info(&bytes)
        });
        Some(Ok(Self {
            path: path.to_path_buf(),
            backend: ArchiveBackend::SevenZApart(Box::new(SevenZPages {
                path: path.to_path_buf(),
                index: index.clone(),
                names,
                readers: Readers::new(reader),
            })),
            comic_info,
            recent: Mutex::default(),
            unpacking: Unpacking::default(),
        }))
    }

    pub(super) fn open_rar(path: &Path) -> Result<Self, String> {
        // Only listed, as Komaz 0.2.5 does: going past the files of a solid archive in any other
        // way unpacks all of them.
        let listing = unrar::Archive::new(path)
            .open_for_listing()
            .map_err(|e| format!("Failed to read RAR/CBR archive: {e}"))?;

        let mut names = Vec::new();
        let mut comic_info_name: Option<PathBuf> = None;
        let mut jumps = Jumps::start(path);

        for entry in listing {
            let entry = entry.map_err(|e| format!("Failed to inspect RAR entry: {e}"))?;
            let name = entry.filename.to_string_lossy().into_owned();
            if entry.is_file() && !is_ignored_path(&name) {
                if comic_info_name.is_none() && is_comic_info(&name) {
                    comic_info_name = Some(entry.filename);
                } else if is_supported_image(&name) {
                    names.push(name);
                }
            }
            jumps.passed(entry.unpacked_size);
        }

        if names.is_empty() {
            return Err("No supported images found in this archive.".into());
        }

        // In a solid archive this unpacks what comes before it. It is read all the same, for the
        // reading direction and the chapters.
        let comic_info = comic_info_name.and_then(|name| rar_comic_info(path, &name));
        names.sort_by(|a, b| natord::compare(a, b));

        Ok(Self {
            path: path.to_path_buf(),
            backend: ArchiveBackend::Rar {
                path: path.to_path_buf(),
                names,
            },
            comic_info,
            recent: Mutex::default(),
            unpacking: Unpacking::default(),
        })
    }
}

impl ComicArchive {
    pub(super) fn open_pdf(path: &Path) -> Result<Self, String> {
        Ok(Self {
            path: path.to_path_buf(),
            backend: ArchiveBackend::Pdf(Arc::new(super::pdf::PdfPages::open(path)?)),
            comic_info: None,
            recent: Mutex::default(),
            unpacking: Unpacking::default(),
        })
    }
}

/// Reads the ComicInfo.xml of a RAR archive, which `name` is the path of in there.
fn rar_comic_info(path: &Path, name: &Path) -> Option<ComicInfo> {
    let mut archive = unrar::Archive::new(path).open_for_processing().ok()?;
    while let Some(header) = archive.read_header().ok()? {
        if header.entry().filename == name {
            if header.entry().unpacked_size > MAX_PAGE_BYTES {
                return None;
            }
            let (bytes, _) = header.read().ok()?;
            return parse_comic_info(&bytes);
        }
        archive = header.skip().ok()?;
    }
    None
}

pub(super) fn detect_format(path: &Path) -> Result<ArchiveFormat, String> {
    let mut file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
    if file.metadata().is_ok_and(|m| m.is_file() && m.len() == 0) {
        return Err(EMPTY_FILE.into());
    }
    let mut magic = [0u8; 8];
    let n = file.read(&mut magic).unwrap_or(0);

    if n >= 4 && &magic[..4] == b"PK\x03\x04" {
        return Ok(ArchiveFormat::Zip);
    }
    if n >= 6 && &magic[..6] == b"7z\xBC\xAF\x27\x1C" {
        return Ok(ArchiveFormat::SevenZ);
    }
    if n >= 7 && &magic[..7] == b"Rar!\x1A\x07\x00"
        || n >= 8 && &magic[..8] == b"Rar!\x1A\x07\x01\x00"
    {
        return Ok(ArchiveFormat::Rar);
    }
    if n >= 5 && &magic[..5] == b"%PDF-" {
        return Ok(ArchiveFormat::Pdf);
    }

    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("cbz" | "zip" | "epub") => Ok(ArchiveFormat::Zip),
        Some("cb7" | "7z") => Ok(ArchiveFormat::SevenZ),
        Some("cbr" | "rar") => Ok(ArchiveFormat::Rar),
        Some("pdf") => Ok(ArchiveFormat::Pdf),
        _ => Err("Unsupported archive format.".into()),
    }
}
