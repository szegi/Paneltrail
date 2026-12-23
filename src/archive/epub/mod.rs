//! Comics saved as EPUB: a ZIP archive with a package file that lists its documents in the order
//! they are read, each showing one picture or a few. Books of text are not for this program.

mod package;
#[cfg(test)]
pub(super) mod tests;
mod xml;

use super::read::read_page;
use super::{ComicInfo, ZipPage, is_supported_image};
use package::Package;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::BufReader;
use xml::Node;
use zip::ZipArchive;

pub(super) const CONTAINER: &str = "META-INF/container.xml";
/// Lists the files that are encrypted.
const ENCRYPTION: &str = "META-INF/encryption.xml";
/// A book with more letters than this for each of its pictures is one to read as text. Comics
/// have a page of credits or a table of contents at most.
const LETTERS_PER_PICTURE: usize = 500;

const TEXT_BOOK: &str = "This EPUB is a book of text. Paneltrail opens EPUB files whose pages are \
     pictures, such as comics and manga.";
const PROTECTED: &str = "This EPUB is protected against copying (DRM) and cannot be opened.";

/// What an EPUB says about its pages.
pub(super) struct Book {
    /// Where the pictures are in the archive, in the order they are read. Empty if the documents
    /// of the book do not show any.
    pages: Vec<usize>,
    pub(super) info: ComicInfo,
}

impl Book {
    /// `None` for an archive that is not an EPUB, or one without a readable list of its pages.
    pub(super) fn read(archive: &mut ZipArchive<BufReader<File>>) -> Result<Option<Self>, String> {
        if archive.index_for_name(CONTAINER).is_none() {
            return Ok(None);
        }
        let mut files = Files::of(archive);
        let Some(package) = Package::read(&mut files) else {
            return Ok(None);
        };
        let locked = locked_files(&mut files);
        let contents = package.contents(&mut files);

        let mut pages: Vec<usize> = Vec::new();
        let mut bookmarks = Vec::new();
        let mut letters = 0;
        for path in &package.spine {
            let document = if is_supported_image(path) {
                Document::of_picture(path)
            } else {
                files
                    .read(path)
                    .map_or_else(Document::default, |bytes| Document::parse(&bytes, path))
            };
            if locked.contains(path) || document.pictures.iter().any(|p| locked.contains(p)) {
                return Err(PROTECTED.into());
            }
            letters += document.letters;
            let mut first = pages.len();
            for (i, picture) in document.pictures.iter().enumerate() {
                let Some(picture) = files.find(picture) else {
                    continue;
                };
                // The cover is often there once more as the first page.
                if pages.last() != Some(&picture) {
                    pages.push(picture);
                } else if i == 0 {
                    first -= 1;
                }
            }
            if let Some(name) = contents.get(path) {
                bookmarks.push((first, name.clone()));
            }
        }
        if letters > LETTERS_PER_PICTURE * pages.len().max(1) {
            return Err(TEXT_BOOK.into());
        }
        bookmarks.retain(|(page, _)| *page < pages.len());
        Ok(Some(Self {
            pages,
            info: ComicInfo {
                series: package.series,
                number: package.number,
                title: package.title,
                bookmarks,
                right_to_left: package.right_to_left,
                long_strip: false,
            },
        }))
    }

    /// The pages of the book out of all pictures in the archive, or all of them by their names
    /// if the book does not tell.
    pub(super) fn in_order(&self, mut pictures: Vec<(ZipPage, String)>) -> Vec<ZipPage> {
        if self.pages.is_empty() {
            pictures.sort_by(|a, b| natord::compare(&a.1, &b.1));
            return pictures.into_iter().map(|(page, _)| page).collect();
        }
        let by_index: HashMap<usize, ZipPage> =
            pictures.into_iter().map(|(p, _)| (p.index, p)).collect();
        self.pages
            .iter()
            .filter_map(|index| by_index.get(index).copied())
            .collect()
    }
}

/// The files of an EPUB by their paths. Capital letters do not count, as some books are
/// careless about them.
struct Files<'a> {
    archive: &'a mut ZipArchive<BufReader<File>>,
    by_path: HashMap<String, usize>,
}

impl<'a> Files<'a> {
    fn of(archive: &'a mut ZipArchive<BufReader<File>>) -> Self {
        let mut by_path = HashMap::with_capacity(archive.len());
        for i in 0..archive.len() {
            if let Some(Ok(name)) = archive.name_for_index(i) {
                by_path.entry(name.to_lowercase()).or_insert(i);
            }
        }
        Self { archive, by_path }
    }

    fn find(&self, path: &str) -> Option<usize> {
        self.by_path.get(&path.to_lowercase()).copied()
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let mut entry = self.archive.by_index(self.find(path)?).ok()?;
        let size = entry.size();
        read_page(&mut entry, size).ok()
    }
}

/// Most often only fonts, which are not needed here.
fn locked_files(files: &mut Files) -> HashSet<String> {
    let mut locked = HashSet::new();
    if let Some(bytes) = files.read(ENCRYPTION) {
        xml::walk(&bytes, &mut |node| {
            if let Node::Open("cipherreference", tag) = node {
                locked.extend(xml::attribute(tag, "URI").map(|uri| xml::resolve("", &uri)));
            }
        });
    }
    locked
}

/// What one document of the book shows.
#[derive(Default)]
struct Document {
    /// Paths of its pictures, each once: books for Kindle repeat them for looking at panels.
    pictures: Vec<String>,
    letters: usize,
}

impl Document {
    fn of_picture(path: &str) -> Self {
        Self {
            pictures: vec![path.to_owned()],
            letters: 0,
        }
    }

    /// Reads as far as the document is in order.
    fn parse(bytes: &[u8], path: &str) -> Self {
        let mut document = Self::default();
        // The element being passed over, whose text is not shown.
        let mut hidden: Option<String> = None;
        xml::walk(bytes, &mut |node| match node {
            Node::Open("body", _) => hidden = None,
            Node::Open(name @ ("head" | "script" | "style"), _) if hidden.is_none() => {
                hidden = Some(name.to_owned());
            }
            Node::Close(name) if hidden.as_deref() == Some(name) => hidden = None,
            Node::Open("img" | "image", tag) if hidden.is_none() => {
                let source = xml::attribute(tag, "src").or_else(|| xml::attribute(tag, "href"));
                if let Some(picture) = source.map(|source| xml::resolve(path, &source))
                    && is_supported_image(&picture)
                    && !document.pictures.contains(&picture)
                {
                    document.pictures.push(picture);
                }
            }
            Node::Text(text) if hidden.is_none() => {
                document.letters += text.chars().filter(|c| !c.is_whitespace()).count();
            }
            _ => {}
        });
        document
    }
}
