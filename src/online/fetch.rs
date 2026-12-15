//! Saves a chapter as a CBZ with a ComicInfo.xml, so that it is read like any other comic.

use super::source::{ImageRequest, Source};
use super::types::{Chapter, Manga, PageContent, Viewer};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// Pictures fetched at the same time.
const AT_ONCE: usize = 2;
/// The pause each fetching thread makes between two pictures, so that sites do not answer
/// "too many requests".
const PACE: std::time::Duration = std::time::Duration::from_millis(350);
/// The longest wait a site may ask for before a picture is tried again.
const LONGEST_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// A picture, once it was fetched or failed.
type Fetched = Option<Result<Vec<u8>, String>>;

/// Where a page picture comes from.
enum Wanted {
    Picture(ImageRequest),
    InZip { url: String, path: String },
}

/// Saves the chapter in `folder/<manga>/<chapter>.cbz`, telling how far it got along the way.
pub fn save_chapter(
    source: &mut Source,
    manga: &Manga,
    chapter: &Chapter,
    folder: &Path,
    progress: &dyn Fn(usize, usize),
) -> Result<PathBuf, String> {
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
        return Err("The chapter has no pictures that can be saved".into());
    }
    let total = wanted.len();
    progress(0, total);
    let pictures = fetch_all(&wanted, progress)?;

    let target_folder = folder.join(file_name(&manga.title));
    std::fs::create_dir_all(&target_folder)
        .map_err(|e| format!("Cannot make {}: {e}", target_folder.display()))?;
    let target = target_folder.join(format!("{}.cbz", file_name(&chapter.label())));
    write_cbz(&target, manga, chapter, &pictures)?;
    Ok(target)
}

fn fetch_all(wanted: &[Wanted], progress: &dyn Fn(usize, usize)) -> Result<Vec<Vec<u8>>, String> {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results: Mutex<Vec<Fetched>> = Mutex::new((0..wanted.len()).map(|_| None).collect());
    let zips = Mutex::new(std::collections::HashMap::<String, Vec<u8>>::new());
    let (sender, receiver) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(wanted.len()) {
            let sender = sender.clone();
            let (next, done, results, zips) = (&next, &done, &results, &zips);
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
                    results.lock().unwrap()[index] = Some(result);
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
            progress(done.load(Ordering::Relaxed), wanted.len());
        }
    });
    let results = results.into_inner().unwrap();
    let mut pictures = Vec::with_capacity(results.len());
    for (index, result) in results.into_iter().enumerate() {
        match result {
            Some(Ok(bytes)) => pictures.push(bytes),
            Some(Err(e)) => return Err(format!("Page {}: {e}", index + 1)),
            None => return Err(format!("Page {} was not fetched", index + 1)),
        }
    }
    Ok(pictures)
}

fn fetch_picture(request: &ImageRequest) -> Result<Vec<u8>, String> {
    let mut last_error = String::new();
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
                    .map_err(|e| e.to_string())?;
                if image::guess_format(&bytes).is_err() {
                    return Err("The site sent something that is not a picture".into());
                }
                return Ok(bytes);
            }
            Ok(response) => {
                let status = response.status();
                last_error = format!("The site answered {status}");
                let busy = status.as_u16() == 429 || status.as_u16() == 503;
                if !busy && status.is_client_error() {
                    // Missing or forbidden: asking again does not help.
                    return Err(last_error);
                }
                wait = retry_after(response.headers()).unwrap_or_default();
            }
            Err(e) => last_error = e.to_string(),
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
) -> Result<Vec<u8>, String> {
    let held = zips.lock().unwrap().get(url).cloned();
    let bytes = match held {
        Some(bytes) => bytes,
        None => {
            let bytes = fetch_picture_or_file(url)?;
            zips.lock().unwrap().insert(url.to_string(), bytes.clone());
            bytes
        }
    };
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut entry = archive.by_name(path).map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    entry
        .by_ref()
        .take(100 * 1024 * 1024)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    Ok(data)
}

fn fetch_picture_or_file(url: &str) -> Result<Vec<u8>, String> {
    let mut response = super::host::agent()
        .get(url)
        .call()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!("The site answered {}", response.status()));
    }
    response
        .body_mut()
        .with_config()
        .limit(1024 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())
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
    xml.push_str("</ComicInfo>\n");
    xml
}

fn write_cbz(
    target: &Path,
    manga: &Manga,
    chapter: &Chapter,
    pictures: &[Vec<u8>],
) -> Result<(), String> {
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
        return Err(format!("Cannot write {}: {e}", target.display()));
    }
    std::fs::rename(&draft, target).map_err(|e| format!("Cannot write {}: {e}", target.display()))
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
}
