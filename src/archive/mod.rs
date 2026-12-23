// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

use sevenz_rust2::{Archive as SevenZIndex, ArchiveReader as SevenZReader, Password};
use std::collections::VecDeque;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use zip::ZipArchive;

mod ahead;
mod cover;
mod epub;
mod info;
mod open;
mod pdf;
mod read;
mod unpacking;
pub use info::ComicInfo;
use open::detect_format;
use read::read_page;
use unpacking::Unpacking;

const MAX_PREALLOC_BYTES: u64 = 64 * 1024 * 1024;
const MAX_7Z_RAM_CACHE: u64 = 256 * 1024 * 1024;
/// Open readers of one archive kept for the threads that read pages at the same time. As in
/// Komaz 0.2.2.
const READERS_KEPT: usize = 8;

enum ArchiveFormat {
    Zip,
    SevenZ,
    Rar,
    Pdf,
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
    /// Each page packed on its own, so any page can be unpacked alone, and several at once.
    SevenZApart(Box<SevenZPages>),
    Rar {
        path: PathBuf,
        names: Vec<String>,
    },
    /// Pages of a PDF, drawn when they are asked for.
    Pdf(Arc<pdf::PdfPages>),
    /// Pages that are still arriving, each a file in this folder.
    Streamed {
        folder: PathBuf,
        pages: usize,
    },
}

struct ZipPages {
    path: PathBuf,
    /// Readers not in use right now. A thread that finds none opens the file once more, so
    /// pages that need unpacking are not read one after the other.
    readers: Readers<ZipArchive<BufReader<File>>>,
    /// Set if pages may be read by mapping the file into memory.
    mapped: Option<File>,
    pages: Vec<ZipPage>,
}

#[derive(Clone, Copy)]
struct ZipPage {
    index: usize,
    /// It was packed without compression.
    stored: bool,
}

impl ZipPages {
    /// The file of a page as it was before packing.
    fn file(&self, page: usize) -> Result<PageFile, String> {
        let &ZipPage { index, stored } = self
            .pages
            .get(page)
            .ok_or_else(|| format!("Page index {page} out of bounds"))?;
        let mut archive = match self.readers.take() {
            Some(archive) => archive,
            None => {
                let file =
                    File::open(&self.path).map_err(|e| format!("Failed to open file: {e}"))?;
                ZipArchive::new(BufReader::new(file))
                    .map_err(|e| format!("Failed to read ZIP/CBZ archive: {e}"))?
            }
        };
        let file = {
            let mut entry = archive
                .by_index(index)
                .map_err(|e| format!("Failed to read page {}: {e}", page + 1))?;
            let size = entry.size();
            let mapped = self.mapped.as_ref().filter(|_| stored);
            let map = mapped.and_then(|file| map_range(file, entry.data_start()?, size));
            match map {
                Some(map) => PageFile::Mapped(map),
                None => read_page(&mut entry, size)
                    .map(PageFile::Read)
                    .map_err(|e| format!("Failed to decompress page {}: {e}", page + 1))?,
            }
        };
        self.readers.give_back(archive);
        Ok(file)
    }
}

/// A 7z archive whose pages were packed one by one rather than as one solid block.
struct SevenZPages {
    path: PathBuf,
    index: SevenZIndex,
    names: Vec<String>,
    readers: Readers<SevenZReader<BufReader<File>>>,
}

impl SevenZPages {
    fn file(&self, page: usize) -> Result<PageFile, String> {
        let name = self
            .names
            .get(page)
            .ok_or_else(|| format!("Page index {page} out of bounds"))?;
        let mut reader = match self.readers.take() {
            Some(reader) => reader,
            None => {
                let file =
                    File::open(&self.path).map_err(|e| format!("Failed to open file: {e}"))?;
                apart_reader(self.index.clone(), BufReader::new(file))
            }
        };
        let bytes = reader
            .read_file(name)
            .map_err(|e| format!("Failed to decompress '{name}': {e}"))?;
        self.readers.give_back(reader);
        Ok(PageFile::Read(bytes))
    }
}

/// One thread per reader: the loader already unpacks several pages at once.
fn apart_reader(index: SevenZIndex, file: BufReader<File>) -> SevenZReader<BufReader<File>> {
    let mut reader = SevenZReader::from_archive(index, file, Password::empty());
    reader.set_thread_count(1);
    reader
}

/// Open readers of an archive that no thread uses at the moment.
struct Readers<T>(Mutex<Vec<T>>);

impl<T> Readers<T> {
    fn new(first: T) -> Self {
        Self(Mutex::new(vec![first]))
    }

    fn take(&self) -> Option<T> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).pop()
    }

    /// A reader that failed is not given back, as it may be in the middle of something.
    fn give_back(&self, reader: T) {
        let mut readers = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if readers.len() < READERS_KEPT {
            readers.push(reader);
        }
    }
}

/// The image file of one page.
pub enum PageFile {
    Read(Vec<u8>),
    Kept(Arc<Vec<u8>>),
    /// Part of the archive itself. Not to be held for longer than decoding takes: meanwhile
    /// Windows does not let the archive be deleted or shortened.
    Mapped(memmap2::Mmap),
    /// Not a file: a page of a PDF, which is drawn by the thread that decodes it.
    ToDraw(Arc<pdf::PdfPages>, usize),
}

impl PageFile {
    pub fn decode(self) -> Result<image::DynamicImage, String> {
        let decoded = match self {
            Self::ToDraw(pdf, page) => return pdf.draw(page).map(Into::into),
            Self::Read(bytes) => image::load_from_memory(&bytes),
            Self::Kept(bytes) => image::load_from_memory(&bytes),
            Self::Mapped(map) => image::load_from_memory(&map),
        };
        decoded.map_err(|e| e.to_string())
    }
}

#[cfg(test)]
impl std::ops::Deref for PageFile {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Read(bytes) => bytes,
            Self::Kept(bytes) => bytes,
            Self::Mapped(map) => map,
            Self::ToDraw(..) => &[],
        }
    }
}

fn map_range(file: &File, offset: u64, length: u64) -> Option<memmap2::Mmap> {
    // A damaged archive may give a place that is not in the file.
    let end = offset.checked_add(length)?;
    if end > file.metadata().ok()?.len() {
        return None;
    }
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
    /// Pages on their way to `recent`.
    unpacking: Unpacking,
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
            ArchiveFormat::Pdf => Self::open_pdf(path),
        }
    }

    pub fn page_count(&self) -> usize {
        match &self.backend {
            ArchiveBackend::Zip(zip) => zip.pages.len(),
            ArchiveBackend::SevenZCached { pages } => pages.len(),
            ArchiveBackend::SevenZStream { names, .. } => names.len(),
            ArchiveBackend::SevenZApart(apart) => apart.names.len(),
            ArchiveBackend::Rar { names, .. } => names.len(),
            ArchiveBackend::Pdf(pdf) => pdf.len(),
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
}

/// What is wrong with a file of zero bytes, as downloads that did not finish leave behind.
pub const EMPTY_FILE: &str =
    "This file is empty (0 bytes). Its download probably did not finish; get it again.";

/// Checksum and size of every page of a ZIP archive, without reading the pages.
pub fn page_checksums(path: &Path) -> Option<Vec<(u32, u64)>> {
    if !matches!(detect_format(path), Ok(ArchiveFormat::Zip)) {
        return None;
    }
    let archive = ZipArchive::new(BufReader::new(File::open(path).ok()?)).ok()?;
    let mut pages = Vec::new();
    for i in 0..archive.len() {
        let entry = archive.by_index_data(i).ok()?;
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
                "cbz" | "zip" | "cb7" | "7z" | "cbr" | "rar" | "pdf" | "epub"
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

/// The files of a small EPUB manga, unpacked, for changing them before they are packed.
#[cfg(test)]
pub(crate) fn epub_files() -> Vec<(String, Vec<u8>)> {
    epub::tests::manga()
}

/// Small comics of each kind that can be made here, for trying out what damage does to them.
#[cfg(test)]
pub(crate) fn samples() -> Vec<(String, Vec<u8>)> {
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter, SourceReader};
    let folder = tests::Folder::new("samples");
    let mut files: Vec<_> = (1..=8)
        .map(|i| (format!("{i}.png"), tests::png(i)))
        .collect();
    files.push((
        "ComicInfo.xml".into(),
        b"<ComicInfo><Series>Saga &amp; co</Series><Pages><Page Image=\"3\" Bookmark=\"x\"/></Pages></ComicInfo>".to_vec(),
    ));
    let path = |name: &str| folder.0.join(name);
    tests::pack(&path("stored.cbz"), zip::CompressionMethod::Stored, &files);
    tests::pack(
        &path("packed.cbz"),
        zip::CompressionMethod::Deflated,
        &files,
    );
    let mut apart = ArchiveWriter::create(path("apart.cb7")).unwrap();
    for (name, bytes) in &files {
        let entry = ArchiveEntry::new_file(name);
        apart
            .push_archive_entry(entry, Some(bytes.as_slice()))
            .unwrap();
    }
    apart.finish().unwrap();
    let mut solid = ArchiveWriter::create(path("solid.cb7")).unwrap();
    let entries = files.iter().map(|(name, _)| ArchiveEntry::new_file(name));
    let readers = files
        .iter()
        .map(|(_, bytes)| SourceReader::new(bytes.as_slice()));
    solid
        .push_archive_entries(entries.collect(), readers.collect())
        .unwrap();
    solid.finish().unwrap();
    tests::pack(
        &path("book.epub"),
        zip::CompressionMethod::Deflated,
        &epub::tests::manga(),
    );
    std::fs::write(path("one.pdf"), pdf::tests::one_page_pdf()).unwrap();
    [
        "stored.cbz",
        "packed.cbz",
        "apart.cb7",
        "solid.cb7",
        "book.epub",
        "one.pdf",
    ]
    .map(|name| (name.to_owned(), std::fs::read(path(name)).unwrap()))
    .into()
}

#[cfg(test)]
mod tests {
    use super::info::parse_comic_info;
    use super::*;
    use std::io::Write;
    use zip::CompressionMethod::{Deflated, Stored};

    /// A folder of its own that is removed afterwards.
    pub(super) struct Folder(pub(super) PathBuf);

    impl Folder {
        pub(super) fn new(name: &str) -> Self {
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

    pub(super) fn pack(path: &Path, method: zip::CompressionMethod, files: &[(String, Vec<u8>)]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default().compression_method(method);
        for (name, bytes) in files {
            zip.start_file(name.as_str(), options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    pub(super) fn png(level: u8) -> Vec<u8> {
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
    fn pages_packed_one_by_one_in_7z_are_read_alone_and_at_once() {
        use sevenz_rust2::{ArchiveEntry, ArchiveWriter, SourceReader};
        let folder = Folder::new("sevenz");
        let files: Vec<_> = (1..=10).map(|i| (format!("{i}.png"), png(i))).collect();
        let apart = folder.0.join("apart.cb7");
        let mut writer = ArchiveWriter::create(&apart).unwrap();
        for (name, bytes) in &files {
            let entry = ArchiveEntry::new_file(name);
            writer
                .push_archive_entry(entry, Some(bytes.as_slice()))
                .unwrap();
        }
        writer.finish().unwrap();
        let solid = folder.0.join("solid.cb7");
        let mut writer = ArchiveWriter::create(&solid).unwrap();
        let entries = files.iter().map(|(name, _)| ArchiveEntry::new_file(name));
        let readers = files
            .iter()
            .map(|(_, bytes)| SourceReader::new(bytes.as_slice()));
        writer
            .push_archive_entries(entries.collect(), readers.collect())
            .unwrap();
        writer.finish().unwrap();

        for (path, one_by_one) in [(&apart, true), (&solid, false)] {
            let comic = ComicArchive::open(path).unwrap();
            assert_eq!(
                matches!(comic.backend, ArchiveBackend::SevenZApart(_)),
                one_by_one
            );
            assert_eq!(comic.page_count(), 10);
            std::thread::scope(|scope| {
                for _ in 0..3 {
                    scope.spawn(|| {
                        for (page, (_, bytes)) in files.iter().enumerate().rev() {
                            assert_eq!(*comic.page_file(page).unwrap(), **bytes);
                        }
                    });
                }
            });
            assert!(comic.page_file(10).is_err());
        }
    }

    #[test]
    fn several_threads_unpack_zip_pages_at_once() {
        let folder = Folder::new("threads");
        let files: Vec<_> = (1..=10).map(|i| (format!("{i}.png"), png(i))).collect();
        let path = folder.0.join("comic.cbz");
        pack(&path, Deflated, &files);
        let comic = ComicArchive::open(&path).unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for (page, (_, bytes)) in files.iter().enumerate() {
                        assert_eq!(*comic.page_file(page).unwrap(), **bytes);
                    }
                });
            }
        });
        let ArchiveBackend::Zip(zip) = &comic.backend else {
            panic!("not read as a zip");
        };
        let kept = zip.readers.0.lock().unwrap().len();
        assert!((1..=READERS_KEPT).contains(&kept));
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
