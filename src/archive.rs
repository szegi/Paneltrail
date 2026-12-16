// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

use quick_xml::Reader;
use quick_xml::events::Event;
use sevenz_rust2::{ArchiveReader as SevenZReader, Password};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufReader, Read};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use zip::ZipArchive;

const MAX_PREALLOC_BYTES: u64 = 64 * 1024 * 1024;
const MAX_7Z_RAM_CACHE: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Default)]
pub struct ComicInfo {
    pub series: Option<String>,
    pub number: Option<String>,
    pub title: Option<String>,
    /// Chapters and other marked pages: the page, counted from 0, and what it is called.
    pub bookmarks: Vec<(usize, String)>,
    /// Marked as a manga read from right to left (`<Manga>YesAndRightToLeft</Manga>`).
    pub right_to_left: bool,
    /// Marked as one long strip to scroll through (`<Format>Webtoon</Format>`).
    pub long_strip: bool,
}

impl ComicInfo {
    /// Formats a concise header label: "Series #Number", "Series — Title", "Series", or "Title".
    pub fn header_label(&self) -> Option<String> {
        match (&self.series, &self.number, &self.title) {
            (Some(series), Some(num), _) => Some(format!("{series} #{num}")),
            (Some(series), None, Some(title)) if title != series => {
                Some(format!("{series} — {title}"))
            }
            (Some(series), None, _) => Some(series.clone()),
            (None, _, Some(title)) => Some(title.clone()),
            _ => None,
        }
    }
}

enum ArchiveFormat {
    Zip,
    SevenZ,
    Rar,
}

enum ArchiveBackend {
    Zip(ZipPages),
    SevenZCached {
        pages: Vec<Arc<Vec<u8>>>,
    },
    SevenZStream {
        reader: Box<Mutex<SevenZReader<BufReader<File>>>>,
        names: Vec<String>,
    },
    Rar {
        path: PathBuf,
        names: Vec<String>,
    },
    /// Pages that are still arriving, each a file in this folder.
    Streamed {
        folder: PathBuf,
        pages: usize,
    },
}

struct ZipPages {
    archive: Mutex<ZipArchive<File>>,
    /// Set if pages may be read by mapping the file into memory.
    mapped: Option<File>,
    pages: Vec<ZipPage>,
}

struct ZipPage {
    index: usize,
    /// Offset and length of a page that was packed without compression.
    stored: Option<(u64, u64)>,
}

impl ZipPages {
    /// The file of a page as it was before packing.
    fn file(&self, page: usize) -> Result<PageFile, String> {
        let entry = self
            .pages
            .get(page)
            .ok_or_else(|| format!("Page index {page} out of bounds"))?;
        if let (Some(file), Some((offset, length))) = (&self.mapped, entry.stored)
            && let Some(map) = map_range(file, offset, length)
        {
            return Ok(PageFile::Mapped(map));
        }
        let mut archive = self.archive.lock().unwrap_or_else(PoisonError::into_inner);
        let mut entry = archive
            .by_index(entry.index)
            .map_err(|e| format!("Failed to read page {}: {e}", page + 1))?;
        let size = entry.size();
        let bytes = read_page(&mut entry, size)
            .map_err(|e| format!("Failed to decompress page {}: {e}", page + 1))?;
        Ok(PageFile::Read(bytes))
    }
}

/// The image file of one page.
pub enum PageFile {
    Read(Vec<u8>),
    Kept(Arc<Vec<u8>>),
    /// Part of the archive itself. Not to be held for longer than decoding takes: meanwhile
    /// Windows does not let the archive be deleted or shortened.
    Mapped(memmap2::Mmap),
}

impl Deref for PageFile {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Read(bytes) => bytes,
            Self::Kept(bytes) => bytes,
            Self::Mapped(map) => map,
        }
    }
}

fn map_range(file: &File, offset: u64, length: u64) -> Option<memmap2::Mmap> {
    let length = usize::try_from(length).ok()?;
    let mut options = memmap2::MmapOptions::new();
    // SAFETY: the bytes must not change under the decoder. Only files on fixed disks of
    // Windows get here (see `may_map`), which cannot be shortened while they are mapped. A
    // program writing into the archive right now could at worst garble the page.
    let map = unsafe { options.offset(offset).len(length).map(file) }.ok()?;
    fetch_ahead(&map);
    Some(map)
}

/// Has the whole range read from the disk at once instead of bit by bit as it is used.
#[cfg(windows)]
fn fetch_ahead(map: &memmap2::Mmap) {
    use windows::Win32::System::Memory::{PrefetchVirtualMemory, WIN32_MEMORY_RANGE_ENTRY};
    use windows::Win32::System::Threading::GetCurrentProcess;
    let range = WIN32_MEMORY_RANGE_ENTRY {
        VirtualAddress: map.as_ptr().cast_mut().cast(),
        NumberOfBytes: map.len(),
    };
    // SAFETY: the range is the mapping itself. It is only a hint, so failing is fine.
    let _ = unsafe { PrefetchVirtualMemory(GetCurrentProcess(), &[range], 0) };
}

#[cfg(not(windows))]
fn fetch_ahead(_map: &memmap2::Mmap) {}

/// Whether the file is on a built-in disk. If a network share or a USB stick goes away while a
/// mapped file on it is read, the whole program is ended, so there pages are read normally.
#[cfg(windows)]
fn may_map(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW};
    use windows::core::PCWSTR;
    const DRIVE_FIXED: u32 = 3;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut root = vec![0u16; wide.len().max(260) + 1];
    // SAFETY: both strings end with a zero, and the buffer's length is passed along.
    unsafe {
        GetVolumePathNameW(PCWSTR(wide.as_ptr()), &mut root).is_ok()
            && GetDriveTypeW(PCWSTR(root.as_ptr())) == DRIVE_FIXED
    }
}

/// Elsewhere a file can be shortened while it is mapped, which would end the program.
#[cfg(not(windows))]
fn may_map(_path: &Path) -> bool {
    false
}

pub struct ComicArchive {
    path: PathBuf,
    backend: ArchiveBackend,
    comic_info: Option<ComicInfo>,
    /// Files of the last pages that took unpacking, because a page is often decoded again for
    /// another size.
    recent: Mutex<VecDeque<(usize, Arc<Vec<u8>>)>>,
}

const RECENT_KEPT: usize = 12;

impl ComicArchive {
    pub fn open(path: &Path) -> Result<Self, String> {
        if crate::streamed::is_streamed(path) {
            return Self::open_streamed(path);
        }
        match detect_format(path)? {
            ArchiveFormat::Zip => Self::open_zip(path),
            ArchiveFormat::SevenZ => Self::open_7z(path),
            ArchiveFormat::Rar => Self::open_rar(path),
        }
    }

    fn open_streamed(path: &Path) -> Result<Self, String> {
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
        })
    }

    fn open_zip(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
        let length = file.metadata().map_or(0, |m| m.len());
        let mapped = file.try_clone().ok().filter(|_| may_map(path));
        let mut archive =
            ZipArchive::new(file).map_err(|e| format!("Failed to read ZIP/CBZ archive: {e}"))?;

        let mut entries: Vec<(ZipPage, String)> = Vec::new();
        let mut comic_info_idx: Option<usize> = None;

        for i in 0..archive.len() {
            let entry = archive
                .by_index(i)
                .map_err(|e| format!("Failed to inspect archive entry {i}: {e}"))?;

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
                let stored = (entry.compression() == zip::CompressionMethod::Stored
                    && !entry.encrypted()
                    && entry.size() > 0
                    && entry.size() == entry.compressed_size())
                .then(|| entry.data_start())
                .flatten()
                .map(|start| (start, entry.size()))
                .filter(|(start, size)| start.checked_add(*size).is_some_and(|e| e <= length));
                entries.push((ZipPage { index: i, stored }, name));
            }
        }

        if entries.is_empty() {
            return Err("No supported images found in this archive.".into());
        }

        entries.sort_by(|a, b| natord::compare(&a.1, &b.1));
        let pages = entries.into_iter().map(|(page, _)| page).collect();

        let comic_info = comic_info_idx.and_then(|idx| {
            let mut entry = archive.by_index(idx).ok()?;
            parse_comic_info(&read_page(&mut entry, 0).ok()?)
        });

        Ok(Self {
            path: path.to_path_buf(),
            backend: ArchiveBackend::Zip(ZipPages {
                archive: Mutex::new(archive),
                mapped,
                pages,
            }),
            comic_info,
            recent: Mutex::default(),
        })
    }

    fn open_7z(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
        let mut reader = SevenZReader::new(BufReader::new(file), Password::empty())
            .map_err(|e| format!("Failed to read 7Z/CB7 archive: {e}"))?;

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
        })
    }

    fn open_rar(path: &Path) -> Result<Self, String> {
        let mut archive = unrar::Archive::new(path)
            .open_for_processing()
            .map_err(|e| format!("Failed to read RAR/CBR archive: {e}"))?;

        let mut names = Vec::new();
        let mut comic_info: Option<ComicInfo> = None;

        while let Some(header) = archive
            .read_header()
            .map_err(|e| format!("Failed to inspect RAR entry: {e}"))?
        {
            let entry = header.entry();
            let name = entry.filename.to_string_lossy().into_owned();
            let is_file = entry.is_file() && !is_ignored_path(&name);

            if is_file && comic_info.is_none() && is_comic_info(&name) {
                let (bytes, next) = header
                    .read()
                    .map_err(|e| format!("Failed to read ComicInfo.xml: {e}"))?;
                comic_info = parse_comic_info(&bytes);
                archive = next;
            } else {
                if is_file && is_supported_image(&name) {
                    names.push(name);
                }
                archive = header
                    .skip()
                    .map_err(|e| format!("Failed to skip RAR entry: {e}"))?;
            }
        }

        if names.is_empty() {
            return Err("No supported images found in this archive.".into());
        }

        names.sort_by(|a, b| natord::compare(a, b));

        Ok(Self {
            path: path.to_path_buf(),
            backend: ArchiveBackend::Rar {
                path: path.to_path_buf(),
                names,
            },
            comic_info,
            recent: Mutex::default(),
        })
    }

    pub fn page_count(&self) -> usize {
        match &self.backend {
            ArchiveBackend::Zip(zip) => zip.pages.len(),
            ArchiveBackend::SevenZCached { pages } => pages.len(),
            ArchiveBackend::SevenZStream { names, .. } => names.len(),
            ArchiveBackend::Rar { names, .. } => names.len(),
            ArchiveBackend::Streamed { pages, .. } => *pages,
        }
    }

    /// Memory taken by the files of pages that were unpacked when the archive was opened.
    pub fn held_bytes(&self) -> u64 {
        match &self.backend {
            ArchiveBackend::SevenZCached { pages } => pages.iter().map(|p| p.len() as u64).sum(),
            _ => 0,
        }
    }

    pub fn comic_info(&self) -> Option<&ComicInfo> {
        self.comic_info.as_ref()
    }

    /// Hands over the files of all pages, packed as they are, until `visit` returns false. Zip
    /// archives start around the page `first`; the others are read once from start to end, as
    /// picking single files out of them is slow.
    pub fn read_all(
        path: &Path,
        first: usize,
        visit: &mut dyn FnMut(usize, PageFile) -> bool,
    ) -> Result<(), String> {
        let index_of = |names: &[String]| -> HashMap<String, usize> {
            names.iter().cloned().zip(0..).collect()
        };
        match Self::open(path)?.backend {
            ArchiveBackend::Zip(zip) => {
                let mut order: Vec<usize> = (0..zip.pages.len()).collect();
                order.sort_by_key(|page| page.abs_diff(first));
                for page in order {
                    // A damaged page is handed over empty, and does not decode.
                    let file = zip.file(page).unwrap_or(PageFile::Read(Vec::new()));
                    if !visit(page, file) {
                        break;
                    }
                }
            }
            ArchiveBackend::Streamed { folder, pages } => {
                // Only the pages that have arrived: this is not worth waiting for.
                let mut order: Vec<usize> = (0..pages).collect();
                order.sort_by_key(|page| page.abs_diff(first));
                for page in order {
                    let Ok(bytes) = std::fs::read(crate::streamed::page_path(&folder, page)) else {
                        continue;
                    };
                    if !visit(page, PageFile::Read(bytes)) {
                        break;
                    }
                }
            }
            ArchiveBackend::SevenZCached { pages } => {
                for (page, bytes) in pages.into_iter().enumerate() {
                    if !visit(page, PageFile::Kept(bytes)) {
                        break;
                    }
                }
            }
            ArchiveBackend::SevenZStream { reader, names } => {
                let index = index_of(&names);
                let mut reader = reader.lock().unwrap_or_else(PoisonError::into_inner);
                reader
                    .for_each_entries(|entry, data| {
                        let Some(&page) = index.get(entry.name()) else {
                            return Ok(true);
                        };
                        let bytes = read_page(data, entry.size())?;
                        Ok(visit(page, PageFile::Read(bytes)))
                    })
                    .map_err(|e| format!("Failed to decompress 7Z/CB7 archive: {e}"))?;
            }
            ArchiveBackend::Rar { path, names } => {
                let index = index_of(&names);
                let mut archive = unrar::Archive::new(&path)
                    .open_for_processing()
                    .map_err(|e| format!("Failed to reopen RAR archive: {e}"))?;
                while let Some(header) = archive
                    .read_header()
                    .map_err(|e| format!("Failed to read RAR header: {e}"))?
                {
                    let name = header.entry().filename.to_string_lossy().into_owned();
                    archive = if let Some(&page) = index.get(&name) {
                        if header.entry().unpacked_size > MAX_PAGE_BYTES {
                            return Err(too_large(&name));
                        }
                        let (bytes, next) = header
                            .read()
                            .map_err(|e| format!("Failed to decompress '{name}': {e}"))?;
                        if !visit(page, PageFile::Read(bytes)) {
                            break;
                        }
                        next
                    } else {
                        header
                            .skip()
                            .map_err(|e| format!("Failed to skip RAR entry: {e}"))?
                    };
                }
            }
        }
        Ok(())
    }

    /// The image file of a comic's first page. Does not unpack the other pages, unlike opening
    /// a small 7z file.
    pub fn cover_file(path: &Path) -> Result<PageFile, String> {
        if !matches!(detect_format(path)?, ArchiveFormat::SevenZ) {
            return Self::open(path)?.page_file(0);
        }
        let file = File::open(path).map_err(|e| format!("Failed to open file: {e}"))?;
        let mut reader = SevenZReader::new(BufReader::new(file), Password::empty())
            .map_err(|e| format!("Failed to read 7Z/CB7 archive: {e}"))?;
        let files = reader.archive().files.iter();
        let cover = files
            .filter(|entry| !entry.is_directory() && entry.has_stream())
            .filter(|entry| !is_ignored_path(entry.name()) && is_supported_image(entry.name()))
            .min_by(|a, b| natord::compare(a.name(), b.name()))
            .ok_or("No supported images found in this archive.")?;
        let name = cover.name().to_owned();
        if cover.size() > MAX_PAGE_BYTES {
            return Err(too_large(&name));
        }
        reader
            .read_file(&name)
            .map(PageFile::Read)
            .map_err(|e| format!("Failed to decompress '{name}': {e}"))
    }

    /// The image file of a page. Several threads can ask at once.
    pub fn page_file(&self, index: usize) -> Result<PageFile, String> {
        let recent = || self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        match &self.backend {
            ArchiveBackend::Zip(zip) => return zip.file(index),
            ArchiveBackend::SevenZCached { pages } => {
                return pages
                    .get(index)
                    .map(|bytes| PageFile::Kept(bytes.clone()))
                    .ok_or_else(|| format!("Page index {index} out of bounds"));
            }
            ArchiveBackend::Streamed { folder, pages } => {
                if index >= *pages {
                    return Err(format!("Page index {index} out of bounds"));
                }
                return crate::streamed::page(folder, index).map(PageFile::Read);
            }
            ArchiveBackend::SevenZStream { .. } | ArchiveBackend::Rar { .. } => {}
        }
        if let Some((_, bytes)) = recent().iter().find(|(page, _)| *page == index) {
            return Ok(PageFile::Kept(bytes.clone()));
        }
        // Getting at a page of these means unpacking all before it, so the pages that are
        // probably read next are kept from the same pass.
        let pages = self.unpack_from(index)?;
        let mut found = None;
        let mut recent = recent();
        for (page, bytes) in pages.into_iter().rev() {
            let bytes = Arc::new(bytes);
            if page == index {
                found = Some(bytes.clone());
            }
            recent.retain(|(kept, _)| *kept != page);
            recent.push_front((page, bytes));
        }
        recent.truncate(RECENT_KEPT);
        found
            .map(PageFile::Kept)
            .ok_or_else(|| format!("Page {} was not found in the archive", index + 1))
    }

    /// The files of the page `first` and of the few after it, from one pass over the archive.
    fn unpack_from(&self, first: usize) -> Result<Vec<(usize, Vec<u8>)>, String> {
        let wanted = |names: &[String]| -> Result<HashMap<String, usize>, String> {
            if first >= names.len() {
                return Err(format!("Page index {first} out of bounds"));
            }
            let last = (first + READ_AHEAD).min(names.len());
            Ok((first..last)
                .map(|page| (names[page].clone(), page))
                .collect())
        };
        let mut pages = Vec::new();
        match &self.backend {
            ArchiveBackend::SevenZStream { reader, names } => {
                let wanted = wanted(names)?;
                let mut reader = reader.lock().unwrap_or_else(PoisonError::into_inner);
                reader
                    .for_each_entries(|entry, data| {
                        let Some(&page) = wanted.get(entry.name()) else {
                            return Ok(true);
                        };
                        let bytes = read_page(data, entry.size())?;
                        pages.push((page, bytes));
                        Ok(pages.len() < wanted.len())
                    })
                    .map_err(|e| format!("Failed to decompress 7Z/CB7 archive: {e}"))?;
            }
            ArchiveBackend::Rar { path, names } => {
                let wanted = wanted(names)?;
                let mut archive = unrar::Archive::new(path)
                    .open_for_processing()
                    .map_err(|e| format!("Failed to reopen RAR archive: {e}"))?;
                while pages.len() < wanted.len()
                    && let Some(header) = archive
                        .read_header()
                        .map_err(|e| format!("Failed to read RAR header: {e}"))?
                {
                    let entry = header.entry();
                    let name = entry.filename.to_string_lossy().into_owned();
                    archive = match wanted.get(&name) {
                        Some(&page) => {
                            if entry.unpacked_size > MAX_PAGE_BYTES {
                                return Err(too_large(&name));
                            }
                            let (bytes, next) = header
                                .read()
                                .map_err(|e| format!("Failed to decompress '{name}': {e}"))?;
                            pages.push((page, bytes));
                            next
                        }
                        None => header
                            .skip()
                            .map_err(|e| format!("Failed to skip RAR entry: {e}"))?,
                    };
                }
            }
            ArchiveBackend::Zip(_)
            | ArchiveBackend::SevenZCached { .. }
            | ArchiveBackend::Streamed { .. } => {
                return self
                    .page_file(first)
                    .map(|file| vec![(first, file.to_vec())]);
            }
        }
        Ok(pages)
    }

    /// Straightened and without its borders, if that is wanted.
    pub fn decode_page(&self, index: usize) -> Result<image::DynamicImage, String> {
        let image = image::load_from_memory(&self.page_file(index)?)
            .map_err(|e| format!("Failed to decode page {}: {e}", index + 1))?;
        Ok(crate::trim::apply(&self.path, index, image))
    }

    pub fn load_page(&self, index: usize) -> Result<image::RgbaImage, String> {
        Ok(self.decode_page(index)?.into_rgba8())
    }
}

/// How many pages are unpacked together from archives that are read from the start each time.
const READ_AHEAD: usize = 6;

/// No page of a comic is near this; a larger one is a broken or hostile file that would use up
/// the memory when unpacked.
const MAX_PAGE_BYTES: u64 = 256 * 1024 * 1024;

fn too_large(name: &str) -> String {
    format!("'{name}' is too large to be a page")
}

/// Unpacks a page, stopping at [`MAX_PAGE_BYTES`] whatever size the archive gives for it.
fn read_page(data: &mut dyn Read, size: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(size.min(MAX_PREALLOC_BYTES) as usize);
    data.take(MAX_PAGE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PAGE_BYTES {
        return Err(std::io::Error::other("a page is too large"));
    }
    Ok(bytes)
}

/// What is wrong with a file of zero bytes, as downloads that did not finish leave behind.
pub const EMPTY_FILE: &str =
    "This file is empty (0 bytes). Its download probably did not finish; get it again.";

fn detect_format(path: &Path) -> Result<ArchiveFormat, String> {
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

    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("cbz" | "zip") => Ok(ArchiveFormat::Zip),
        Some("cb7" | "7z") => Ok(ArchiveFormat::SevenZ),
        Some("cbr" | "rar") => Ok(ArchiveFormat::Rar),
        _ => Err("Unsupported archive format.".into()),
    }
}

fn parse_comic_info(bytes: &[u8]) -> Option<ComicInfo> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(true);

    let mut info = ComicInfo::default();
    let mut current_tag: Option<String> = None;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Empty(e)) if e.local_name().as_ref() == b"Page" => {
                info.bookmarks.extend(bookmark(&e));
            }
            Ok(Event::Start(e)) => {
                if e.local_name().as_ref() == b"Page" {
                    info.bookmarks.extend(bookmark(&e));
                }
                let name = String::from_utf8_lossy(e.local_name().as_ref()).into_owned();
                current_tag = Some(name);
            }
            Ok(Event::Text(e)) => {
                if let Some(tag) = current_tag.as_deref()
                    && let Ok(text) = e.unescape()
                {
                    let value = text.trim();
                    if !value.is_empty() {
                        match tag {
                            "Series" => info.series = Some(value.to_string()),
                            "Number" => info.number = Some(value.to_string()),
                            "Title" => info.title = Some(value.to_string()),
                            "Manga" => info.right_to_left = value == "YesAndRightToLeft",
                            "Format" => info.long_strip = value.eq_ignore_ascii_case("webtoon"),
                            _ => {}
                        }
                    }
                }
            }
            Ok(Event::End(_)) => current_tag = None,
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }

    info.bookmarks.sort();
    if info.series.is_some()
        || info.number.is_some()
        || info.title.is_some()
        || info.right_to_left
        || !info.bookmarks.is_empty()
    {
        Some(info)
    } else {
        None
    }
}

/// `<Page Image="12" Bookmark="Chapter 2" />`
fn bookmark(tag: &quick_xml::events::BytesStart) -> Option<(usize, String)> {
    let value = |name: &str| {
        let attribute = tag.try_get_attribute(name).ok()??;
        Some(attribute.unescape_value().ok()?.trim().to_owned())
    };
    let name = value("Bookmark").filter(|name| !name.is_empty())?;
    Some((value("Image")?.parse().ok()?, name))
}

/// Checksum and size of every page of a ZIP archive, without reading the pages.
pub fn page_checksums(path: &Path) -> Option<Vec<(u32, u64)>> {
    if !matches!(detect_format(path), Ok(ArchiveFormat::Zip)) {
        return None;
    }
    let mut archive = ZipArchive::new(BufReader::new(File::open(path).ok()?)).ok()?;
    let mut pages = Vec::new();
    for i in 0..archive.len() {
        let entry = archive.by_index_raw(i).ok()?;
        let name = String::from_utf8_lossy(entry.name_raw());
        if !entry.is_dir() && !is_ignored_path(&name) && is_supported_image(&name) {
            pages.push((entry.crc32(), entry.size()));
        }
    }
    (!pages.is_empty()).then_some(pages)
}

pub fn is_supported_archive(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "cbz" | "zip" | "cb7" | "7z" | "cbr" | "rar"
            )
        })
}

/// The comic after this one in its folder, with numbers in their natural order.
pub fn next_in_folder(path: &Path) -> Option<PathBuf> {
    let key = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    let name = key(path)?;
    std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|p| is_supported_archive(p))
        .filter_map(|p| Some((key(&p)?, p)))
        .filter(|(other, _)| natord::compare(other, &name).is_gt())
        .min_by(|a, b| natord::compare(&a.0, &b.0))
        .map(|(_, p)| p)
}

fn is_ignored_path(name: &str) -> bool {
    name.starts_with("__MACOSX/") || name.starts_with("__MACOSX\\")
}

fn is_comic_info(name: &str) -> bool {
    Path::new(name)
        .file_name()
        .and_then(|f| f.to_str())
        .is_some_and(|f| f.eq_ignore_ascii_case("ComicInfo.xml"))
}

fn is_supported_image(name: &str) -> bool {
    let Some(ext) = Path::new(name).extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::CompressionMethod::{Deflated, Stored};

    /// A folder of its own that is removed afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("paneltrail-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn pack(path: &Path, method: zip::CompressionMethod, files: &[(String, Vec<u8>)]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default().compression_method(method);
        for (name, bytes) in files {
            zip.start_file(name.as_str(), options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    fn png(level: u8) -> Vec<u8> {
        let page = image::RgbaImage::from_pixel(40, 60, image::Rgba([level, 0, 0, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        page.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn an_empty_file_is_named_as_such() {
        let name = format!("paneltrail-empty-{}.cbz", std::process::id());
        let path = std::env::temp_dir().join(name);
        File::create(&path).unwrap();
        let error = ComicArchive::open(&path).err();
        let _ = std::fs::remove_file(&path);
        assert_eq!(error.as_deref(), Some(EMPTY_FILE));
    }

    #[test]
    fn pages_are_the_same_with_and_without_compression() {
        let folder = Folder::new("stored");
        let files: Vec<_> = (1..=12).map(|i| (format!("{i}.png"), png(i))).collect();
        for (name, method) in [("a.cbz", Stored), ("b.cbz", Deflated)] {
            let path = folder.0.join(name);
            pack(&path, method, &files);
            let comic = ComicArchive::open(&path).unwrap();
            assert_eq!(comic.page_count(), 12);
            for (page, (_, bytes)) in files.iter().enumerate() {
                let file = comic.page_file(page).unwrap();
                assert_eq!(*file, **bytes);
                if method == Deflated || cfg!(not(windows)) {
                    assert!(matches!(file, PageFile::Read(_)));
                }
                drop(file);
                assert_eq!(
                    comic.load_page(page).unwrap().get_pixel(3, 3).0[0],
                    page as u8 + 1
                );
            }
            assert!(comic.page_file(12).is_err());
            // An open comic does not stand in the way of tidying up.
            std::fs::remove_file(&path).unwrap();
        }
    }

    #[test]
    fn the_next_comic_follows_in_natural_order() {
        let folder = Folder::new("next");
        for name in ["Saga 2.cbz", "saga 10.cbr", "Saga 1.cbz", "Saga 3.txt"] {
            std::fs::write(folder.0.join(name), "").unwrap();
        }
        let next = |name: &str| {
            let path = next_in_folder(&folder.0.join(name))?;
            Some(path.file_name()?.to_string_lossy().into_owned())
        };
        assert_eq!(next("Saga 1.cbz").as_deref(), Some("Saga 2.cbz"));
        assert_eq!(next("Saga 2.cbz").as_deref(), Some("saga 10.cbr"));
        assert_eq!(next("saga 10.cbr"), None);
    }

    #[test]
    fn bookmarks_are_read_from_the_comic_info() {
        let xml = r#"<ComicInfo><Series>Saga</Series><Pages>
            <Page Image="9" Bookmark="Two &amp; a half" /><Page Image="1" />
            <Page Image="0" Bookmark="One"></Page></Pages></ComicInfo>"#;
        let info = parse_comic_info(xml.as_bytes()).unwrap();
        assert_eq!(info.series.as_deref(), Some("Saga"));
        assert_eq!(
            info.bookmarks,
            [(0, "One".into()), (9, "Two & a half".into())]
        );
    }

    /// Set PANELTRAIL_TEST_COMIC to any comic; its pages are packed again in a temporary folder.
    #[test]
    #[ignore = "measures speed, needs PANELTRAIL_TEST_COMIC"]
    fn speed_of_stored_pages() {
        use std::time::{Duration, Instant};
        let comic = std::env::var("PANELTRAIL_TEST_COMIC").unwrap();
        let mut files = Vec::new();
        ComicArchive::read_all(Path::new(&comic), 0, &mut |page, file| {
            files.push((format!("{page:03}.jpg"), file.to_vec()));
            true
        })
        .unwrap();
        let folder = Folder::new("speed");
        let total: usize = files.iter().map(|f| f.1.len()).sum();
        println!("{} pages, {} KB", files.len(), total / 1024);
        let per_page = |time: Duration| time.as_secs_f64() * 1000.0 / files.len() as f64;
        for (name, method, map) in [
            ("deflate", Deflated, false),
            ("stored, read", Stored, false),
            ("stored, mapped", Stored, true),
        ] {
            let path = folder.0.join("comic.cbz");
            pack(&path, method, &files);
            let mut times = [Duration::MAX; 3];
            for _ in 0..8 {
                forget_cached(&path);
                let mut comic = ComicArchive::open(&path).unwrap();
                if let (ArchiveBackend::Zip(zip), false) = (&mut comic.backend, map) {
                    zip.mapped = None;
                }
                let mut sum = 0u64;
                for (i, time) in times.iter_mut().take(2).enumerate() {
                    // The first round comes from the disk, the second from memory.
                    let start = Instant::now();
                    for page in 0..files.len() {
                        let file = comic.page_file(page).unwrap();
                        sum += file.iter().step_by(64).map(|b| u64::from(*b)).sum::<u64>();
                    }
                    *time = (*time).min(start.elapsed());
                    assert!(i < 2 && sum > 0);
                }
                let start = Instant::now();
                for page in 0..files.len() {
                    comic.decode_page(page).unwrap();
                }
                times[2] = times[2].min(start.elapsed());
            }
            let [disk, memory, decode] = times.map(per_page);
            println!(
                "{name}: {disk:.2} ms from disk, {memory:.2} ms cached, {decode:.2} ms with decoding"
            );
        }
        let comic = ComicArchive::open(&folder.0.join("comic.cbz")).unwrap();
        for page in 0..files.len().min(3) {
            let decoded = comic.decode_page(page).unwrap();
            let start = Instant::now();
            let rgba = decoded.to_rgba8();
            let convert = start.elapsed();
            let size = [rgba.width() as usize, rgba.height() as usize];
            egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            println!(
                "to rgba {convert:?}, with egui's copy {:?}",
                start.elapsed()
            );
        }
    }

    /// Opening a file without buffering drops what Windows keeps of it in memory.
    fn forget_cached(path: &Path) {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let mut options = std::fs::OpenOptions::new();
            let _ = options.read(true).custom_flags(0x2000_0000).open(path);
        }
        #[cfg(not(windows))]
        let _ = path;
    }
}
