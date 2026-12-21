//! Saves a chapter as a CBZ with a ComicInfo.xml, so that it is read like any other comic.

use super::error::OnlineError;
use super::source::{ImageRequest, Source};
use super::types::{Chapter, Manga, PageContent, Viewer};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

/// Pictures fetched at the same time.
const AT_ONCE: usize = 2;
/// The pause each fetching thread makes between two pictures, so that sites do not answer
/// "too many requests".
const PACE: std::time::Duration = std::time::Duration::from_millis(350);
/// The longest wait a site may ask for before a picture is tried again.
const LONGEST_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// A picture, once it was fetched or failed.
type Fetched = Option<Result<Vec<u8>, OnlineError>>;

/// Where a page picture comes from.
enum Wanted {
    Picture(ImageRequest),
    InZip { url: String, path: String },
}

/// How far saving a chapter has got.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    pub pages: usize,
    pub total: usize,
    /// Bytes of the pictures fetched so far.
    pub bytes: u64,
}

/// Saves the chapter in `folder/<manga>/<chapter>.cbz`, telling how far it got along the way.
pub fn save_chapter(
    source: &mut Source,
    manga: &Manga,
    chapter: &Chapter,
    folder: &Path,
    progress: &dyn Fn(Progress),
) -> Result<PathBuf, OnlineError> {
    let pages = source.pages(manga, chapter)?;
    let mut wanted = Vec::new();
    for page in &pages {
        match &page.content {
            PageContent::Url(url, context) => {
                wanted.push(Wanted::Picture(source.image_request(url, context.as_ref())));
            }
            PageContent::Zip(url, path) => wanted.push(Wanted::InZip {
                url: url.clone(),
                path: path.clone(),
            }),
            // Text pages and pictures drawn by the source are not saved yet.
            PageContent::Text(_) | PageContent::Image(_) => {}
        }
    }
    if wanted.is_empty() {
        return Err(OnlineError::Unreadable(
            "The chapter has no pictures that can be saved".into(),
        ));
    }
    let total = wanted.len();
    progress(Progress {
        total,
        ..Progress::default()
    });
    let pictures = fetch_all(&wanted, progress)?;

    let target = target_of(manga, chapter, folder);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| OnlineError::File(format!("Cannot make {}: {e}", parent.display())))?;
    }
    write_cbz(&target, manga, chapter, &pictures)?;
    Ok(target)
}

/// Where a saved chapter goes: `folder/<manga>/<chapter>.cbz`.
pub fn target_of(manga: &Manga, chapter: &Chapter, folder: &Path) -> PathBuf {
    folder
        .join(file_name(&manga.title))
        .join(format!("{}.cbz", file_name(&chapter.label())))
}

/// The folder a chapter is streamed into, the same each time, so that pages that came before
/// are not fetched again.
fn stream_folder(source: &str, manga: &Manga, chapter: &Chapter) -> PathBuf {
    let key = format!("{source}\n{}\n{}", manga.key, chapter.key);
    let hash = blake3::hash(key.as_bytes()).to_hex();
    crate::state::data_dir()
        .join("cache")
        .join("online")
        .join(&hash[..16])
}

/// Removes streamed chapters not touched for a while; they were saved as CBZ files, or given up.
fn clear_old_streams(keep: &Path) {
    let Some(root) = keep.parent() else {
        return;
    };
    let old = std::time::Duration::from_secs(2 * 24 * 60 * 60);
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        let stale = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > old);
        if path != keep && stale {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

/// Reads a chapter while it arrives. As soon as the list of pages is known, `ready` gets a
/// `.cbstream` file the reader can open; pages come in the order the reader asks for them, then
/// those after the last one asked for, then the rest. Each picture's address is asked of the
/// source only just before it is fetched, as some expire. When all are in, the chapter is saved
/// as a CBZ like any other. `None` when `stop` was set before all pages were in.
#[allow(clippy::too_many_arguments)]
pub fn stream_chapter(
    source: &mut Source,
    source_id: &str,
    manga: &Manga,
    chapter: &Chapter,
    folder: &Path,
    stop: &std::sync::atomic::AtomicBool,
    ready: &dyn Fn(PathBuf),
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<Option<PathBuf>, OnlineError> {
    use crate::streamed;
    use std::sync::atomic::Ordering;
    let target = target_of(manga, chapter, folder);
    if target.is_file() {
        ready(target.clone());
        return Ok(Some(target));
    }
    let pages: Vec<PageContent> = source
        .pages(manga, chapter)?
        .into_iter()
        .map(|p| p.content)
        .filter(|c| matches!(c, PageContent::Url(..) | PageContent::Zip(..)))
        .collect();
    if pages.is_empty() {
        return Err(OnlineError::Unreadable(
            "The chapter has no pictures that can be shown".into(),
        ));
    }
    let total = pages.len();
    let (stream, manifest_path) = prepare_stream(source_id, manga, chapter, total)?;
    let present = |index: usize| streamed::page_path(&stream, index).is_file();
    let mut assigned: Vec<bool> = (0..total).map(present).collect();
    progress(assigned.iter().filter(|a| **a).count(), total);
    ready(manifest_path);

    let zips = std::sync::Mutex::new(std::collections::HashMap::<String, Vec<u8>>::new());
    let arrived = std::sync::atomic::AtomicUsize::new(assigned.iter().filter(|a| **a).count());
    let (sender, receiver) = std::sync::mpsc::sync_channel::<(usize, Wanted)>(0);
    let receiver = std::sync::Mutex::new(receiver);
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE {
            let (receiver, zips, arrived, stream) = (&receiver, &zips, &arrived, &stream);
            scope.spawn(move || {
                fetch_wished(receiver, zips, arrived, stream, progress, total);
            });
        }
        // Where the reader is: pages after it come before the rest.
        let mut reading_at = 0;
        let mut wished: std::collections::VecDeque<usize> = Default::default();
        while !stop.load(Ordering::Relaxed) {
            wished.extend(streamed::take_wishes(&stream));
            let Some(index) = next_page(&mut wished, &mut reading_at, &assigned) else {
                break;
            };
            assigned[index] = true;
            let wanted = match &pages[index] {
                PageContent::Url(url, context) => {
                    Wanted::Picture(source.image_request(url, context.as_ref()))
                }
                PageContent::Zip(url, path) => Wanted::InZip {
                    url: url.clone(),
                    path: path.clone(),
                },
                _ => continue,
            };
            if sender.send((index, wanted)).is_err() {
                break;
            }
        }
        drop(sender);
    });
    if stop.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let pictures = streamed_pictures(&stream, total)?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| OnlineError::File(format!("Cannot make {}: {e}", parent.display())))?;
    }
    write_cbz(&target, manga, chapter, &pictures)?;
    Ok(Some(target))
}

/// Makes the folder a chapter streams into, with its manifest, and forgets pages that failed
/// before so they are tried again. Returns the folder and the manifest.
fn prepare_stream(
    source_id: &str,
    manga: &Manga,
    chapter: &Chapter,
    total: usize,
) -> Result<(PathBuf, PathBuf), OnlineError> {
    use crate::streamed;
    let stream = stream_folder(source_id, manga, chapter);
    std::fs::create_dir_all(&stream)
        .map_err(|e| OnlineError::File(format!("Cannot make {}: {e}", stream.display())))?;
    clear_old_streams(&stream);
    // Pages that failed before are tried again.
    for index in 0..total {
        let _ = std::fs::remove_file(streamed::failed_path(&stream, index));
    }
    let manifest_path = stream.join(format!(
        "{}.{}",
        file_name(&chapter.label()),
        streamed::EXTENSION
    ));
    streamed::write_manifest(
        &manifest_path,
        &streamed::Manifest {
            pages: total,
            comic_info: Some(comic_info(manga, chapter, total)),
        },
    )
    .map_err(OnlineError::File)?;
    Ok((stream, manifest_path))
}

/// Fetches the pages handed over until there are no more, writing each into the stream folder,
/// or why it failed.
fn fetch_wished(
    receiver: &std::sync::Mutex<std::sync::mpsc::Receiver<(usize, Wanted)>>,
    zips: &std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>,
    arrived: &std::sync::atomic::AtomicUsize,
    stream: &Path,
    progress: &(dyn Fn(usize, usize) + Sync),
    total: usize,
) {
    use crate::streamed;
    use std::sync::atomic::Ordering;
    loop {
        let next = receiver
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv();
        let Ok((index, wanted)) = next else {
            break;
        };
        let result = match &wanted {
            Wanted::Picture(request) => fetch_picture(request),
            Wanted::InZip { url, path } => from_zip(zips, url, path),
        };
        let written = result.and_then(|bytes| {
            streamed::write_whole(&streamed::page_path(stream, index), &bytes)
                .map_err(OnlineError::File)
        });
        if let Err(e) = written {
            let _ = std::fs::write(streamed::failed_path(stream, index), e.to_string());
        }
        arrived.fetch_add(1, Ordering::Relaxed);
        progress(arrived.load(Ordering::Relaxed), total);
        std::thread::sleep(PACE);
    }
}

/// The next page to fetch: the one the reader wished for last, else the first one not yet asked
/// for after the place the reader is at.
fn next_page(
    wished: &mut std::collections::VecDeque<usize>,
    reading_at: &mut usize,
    assigned: &[bool],
) -> Option<usize> {
    let total = assigned.len();
    loop {
        match wished.pop_front() {
            Some(index) if index < total && !assigned[index] => {
                *reading_at = index;
                return Some(index);
            }
            Some(_) => continue,
            None => {
                return (*reading_at..total)
                    .chain(0..*reading_at)
                    .find(|&index| !assigned[index]);
            }
        }
    }
}

/// All pages of a finished stream, or which one failed and why.
fn streamed_pictures(stream: &Path, total: usize) -> Result<Vec<Vec<u8>>, OnlineError> {
    use crate::streamed;
    let mut pictures = Vec::with_capacity(total);
    for index in 0..total {
        match std::fs::read(streamed::page_path(stream, index)) {
            Ok(bytes) => pictures.push(bytes),
            Err(_) => {
                let why = std::fs::read_to_string(streamed::failed_path(stream, index))
                    .unwrap_or_else(|_| "not fetched".into());
                // Only the message was kept; nearly always the site did not give the picture.
                return Err(OnlineError::Network(format!("Page {}: {why}", index + 1)));
            }
        }
    }
    Ok(pictures)
}

fn fetch_all(wanted: &[Wanted], progress: &dyn Fn(Progress)) -> Result<Vec<Vec<u8>>, OnlineError> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let bytes = AtomicU64::new(0);
    let results: Mutex<Vec<Fetched>> = Mutex::new((0..wanted.len()).map(|_| None).collect());
    let zips = Mutex::new(std::collections::HashMap::<String, Vec<u8>>::new());
    let (sender, receiver) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(wanted.len()) {
            let sender = sender.clone();
            let (next, done, bytes, results, zips) = (&next, &done, &bytes, &results, &zips);
            scope.spawn(move || {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = wanted.get(index) else {
                        break;
                    };
                    let result = match item {
                        Wanted::Picture(request) => fetch_picture(request),
                        Wanted::InZip { url, path } => from_zip(zips, url, path),
                    };
                    let failed = result.is_err();
                    if let Ok(picture) = &result {
                        bytes.fetch_add(picture.len() as u64, Ordering::Relaxed);
                    }
                    results.lock().unwrap_or_else(PoisonError::into_inner)[index] = Some(result);
                    std::thread::sleep(PACE);
                    done.fetch_add(1, Ordering::Relaxed);
                    let _ = sender.send(());
                    if failed {
                        // The others stop as well.
                        next.store(usize::MAX / 2, Ordering::Relaxed);
                        break;
                    }
                }
            });
        }
        drop(sender);
        // Progress is told from this thread, which may not be one of the fetching ones.
        while receiver.recv().is_ok() {
            progress(Progress {
                pages: done.load(Ordering::Relaxed),
                total: wanted.len(),
                bytes: bytes.load(Ordering::Relaxed),
            });
        }
    });
    let results = results.into_inner().unwrap();
    let mut pictures = Vec::with_capacity(results.len());
    for (index, result) in results.into_iter().enumerate() {
        match result {
            Some(Ok(bytes)) => pictures.push(bytes),
            Some(Err(e)) => return Err(e.context(format!("Page {}", index + 1))),
            None => {
                return Err(OnlineError::Network(format!(
                    "Page {} was not fetched",
                    index + 1
                )));
            }
        }
    }
    Ok(pictures)
}

pub(super) fn fetch_picture(request: &ImageRequest) -> Result<Vec<u8>, OnlineError> {
    let mut last_error = OnlineError::Network("Not fetched".into());
    let mut wait = std::time::Duration::ZERO;
    // Picture servers drop a request now and then, or ask to slow down.
    for attempt in 0..5u32 {
        if attempt > 0 {
            let backoff = std::time::Duration::from_millis(1000 * u64::from(attempt));
            std::thread::sleep(wait.max(backoff).min(LONGEST_WAIT));
        }
        let mut call = super::host::agent().get(&request.url);
        for (name, value) in &request.headers {
            call = call.header(name.as_str(), value.as_str());
        }
        match call.call() {
            Ok(mut response) if response.status().is_success() => {
                let bytes = response
                    .body_mut()
                    .with_config()
                    .limit(100 * 1024 * 1024)
                    .read_to_vec()
                    .map_err(|e| OnlineError::Network(e.to_string()))?;
                if image::guess_format(&bytes).is_err() {
                    return Err(OnlineError::Unreadable(
                        "The site sent something that is not a picture".into(),
                    ));
                }
                return Ok(bytes);
            }
            Ok(response) => {
                let status = response.status();
                last_error = OnlineError::Network(format!("The site answered {status}"));
                let busy = status.as_u16() == 429 || status.as_u16() == 503;
                if !busy && status.is_client_error() {
                    // Missing or forbidden: asking again does not help.
                    return Err(last_error);
                }
                wait = retry_after(response.headers()).unwrap_or_default();
            }
            Err(e) => last_error = OnlineError::Network(e.to_string()),
        }
    }
    Err(last_error)
}

/// How long a site asked to wait, if it said so in seconds.
fn retry_after(headers: &ureq::http::HeaderMap) -> Option<std::time::Duration> {
    let value = headers.get("retry-after")?.to_str().ok()?;
    value
        .trim()
        .parse::<u64>()
        .ok()
        .map(std::time::Duration::from_secs)
}

fn from_zip(
    zips: &std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>,
    url: &str,
    path: &str,
) -> Result<Vec<u8>, OnlineError> {
    let held = zips
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(url)
        .cloned();
    let bytes = match held {
        Some(bytes) => bytes,
        None => {
            let bytes = fetch_picture_or_file(url)?;
            zips.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(url.to_string(), bytes.clone());
            bytes
        }
    };
    let unreadable = |e: &dyn std::fmt::Display| OnlineError::Unreadable(e.to_string());
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| unreadable(&e))?;
    let mut entry = archive.by_name(path).map_err(|e| unreadable(&e))?;
    let mut data = Vec::new();
    entry
        .by_ref()
        .take(100 * 1024 * 1024)
        .read_to_end(&mut data)
        .map_err(|e| unreadable(&e))?;
    Ok(data)
}

fn fetch_picture_or_file(url: &str) -> Result<Vec<u8>, OnlineError> {
    let network = |e: &dyn std::fmt::Display| OnlineError::Network(e.to_string());
    let mut response = super::host::agent()
        .get(url)
        .call()
        .map_err(|e| network(&e))?;
    if !response.status().is_success() {
        return Err(OnlineError::Network(format!(
            "The site answered {}",
            response.status()
        )));
    }
    response
        .body_mut()
        .with_config()
        .limit(1024 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| network(&e))
}

/// A name that every system takes for a file.
pub fn file_name(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let mut cleaned = cleaned.trim().trim_end_matches(['.', ' ']).to_string();
    if cleaned.chars().count() > 120 {
        cleaned = cleaned
            .chars()
            .take(120)
            .collect::<String>()
            .trim_end()
            .to_string();
    }
    if cleaned.is_empty() {
        "Untitled".to_string()
    } else {
        cleaned
    }
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn comic_info(manga: &Manga, chapter: &Chapter, pages: usize) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<ComicInfo xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">\n",
    );
    let mut field = |name: &str, value: &str| {
        if !value.trim().is_empty() {
            xml.push_str(&format!(
                "  <{name}>{}</{name}>\n",
                xml_escape(value.trim())
            ));
        }
    };
    field("Series", &manga.title);
    if let Some(title) = &chapter.title {
        field("Title", title);
    }
    if let Some(number) = chapter.chapter_number {
        field("Number", &super::types::number(number));
    }
    if let Some(volume) = chapter.volume_number {
        field("Volume", &super::types::number(volume));
    }
    if let Some(description) = &manga.description {
        field("Summary", description);
    }
    if let Some(authors) = &manga.authors {
        field("Writer", &authors.join(", "));
    }
    if let Some(artists) = &manga.artists {
        field("Penciller", &artists.join(", "));
    }
    if let Some(tags) = &manga.tags {
        field("Genre", &tags.join(", "));
    }
    if let Some(scanlators) = &chapter.scanlators {
        field("Translator", &scanlators.join(", "));
    }
    if let Some(language) = &chapter.language {
        field("LanguageISO", language);
    }
    if let Some(url) = chapter.url.as_ref().or(manga.url.as_ref()) {
        field("Web", url);
    }
    field("PageCount", &pages.to_string());
    if manga.viewer == Viewer::RightToLeft {
        field("Manga", "YesAndRightToLeft");
    }
    if matches!(manga.viewer, Viewer::Webtoon | Viewer::Vertical) {
        field("Format", "Webtoon");
    }
    xml.push_str("</ComicInfo>\n");
    xml
}

fn write_cbz(
    target: &Path,
    manga: &Manga,
    chapter: &Chapter,
    pictures: &[Vec<u8>],
) -> Result<(), OnlineError> {
    let draft = target.with_extension("cbz.part");
    let write = || -> Result<(), String> {
        let file = std::fs::File::create(&draft).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipWriter::new(std::io::BufWriter::new(file));
        // Pictures are packed already.
        let stored = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let digits = pictures.len().to_string().len().max(3);
        for (index, bytes) in pictures.iter().enumerate() {
            let extension = image::guess_format(bytes)
                .ok()
                .and_then(|f| f.extensions_str().first().copied())
                .unwrap_or("jpg");
            zip.start_file(format!("{:0digits$}.{extension}", index + 1), stored)
                .map_err(|e| e.to_string())?;
            zip.write_all(bytes).map_err(|e| e.to_string())?;
        }
        zip.start_file("ComicInfo.xml", zip::write::SimpleFileOptions::default())
            .map_err(|e| e.to_string())?;
        zip.write_all(comic_info(manga, chapter, pictures.len()).as_bytes())
            .map_err(|e| e.to_string())?;
        zip.finish().map_err(|e| e.to_string())?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&draft);
        return Err(OnlineError::File(format!(
            "Cannot write {}: {e}",
            target.display()
        )));
    }
    std::fs::rename(&draft, target)
        .map_err(|e| OnlineError::File(format!("Cannot write {}: {e}", target.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_how_long_to_wait() {
        let mut headers = ureq::http::HeaderMap::new();
        assert_eq!(retry_after(&headers), None);
        headers.insert("Retry-After", "7".parse().unwrap());
        assert_eq!(
            retry_after(&headers),
            Some(std::time::Duration::from_secs(7))
        );
    }

    #[test]
    fn names_fit_every_system() {
        assert_eq!(file_name("Ch. 1: A/B?"), "Ch. 1_ A_B_");
        assert_eq!(file_name("  ..."), "Untitled");
        assert_eq!(file_name("End."), "End");
    }

    #[test]
    fn comic_info_is_read_back() {
        let manga = Manga {
            title: "Tom & Jerry".into(),
            viewer: Viewer::RightToLeft,
            ..Default::default()
        };
        let chapter = Chapter {
            key: "c".into(),
            title: Some("Start".into()),
            chapter_number: Some(3.0),
            ..Default::default()
        };
        let xml = comic_info(&manga, &chapter, 12);
        assert!(xml.contains("<Series>Tom &amp; Jerry</Series>"));
        assert!(xml.contains("<Number>3</Number>"));
        assert!(xml.contains("<Manga>YesAndRightToLeft</Manga>"));
    }

    #[test]
    fn pages_come_in_reading_order() {
        let mut wished = std::collections::VecDeque::from([1, 9, 3]);
        let mut at = 0;
        let assigned = [false, false, false, true, false];
        // A wish beyond the end or for a page already asked for is passed over.
        assert_eq!(next_page(&mut wished, &mut at, &assigned), Some(1));
        assert_eq!((at, wished.len()), (1, 2));
        assert_eq!(next_page(&mut wished, &mut at, &assigned), Some(1));
        assert!(wished.is_empty());
        let assigned = [false, true, false, true, false];
        assert_eq!(next_page(&mut wished, &mut at, &assigned), Some(2));
        let assigned = [false, true, true, true, true];
        assert_eq!(next_page(&mut wished, &mut at, &assigned), Some(0));
        assert_eq!(next_page(&mut wished, &mut at, &[true; 5]), None);
    }
}
