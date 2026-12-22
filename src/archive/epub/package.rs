// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The package file of an EPUB: what the book is called, its documents in order and its contents.

use super::xml::{Node, attribute, resolve, tidy, walk};
use super::{CONTAINER, Files};
use quick_xml::events::BytesStart;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Package {
    pub(super) title: Option<String>,
    pub(super) series: Option<String>,
    pub(super) number: Option<String>,
    pub(super) right_to_left: bool,
    /// Paths of the documents in the order they are read.
    pub(super) spine: Vec<String>,
    /// The table of contents of EPUB 3, and the one of EPUB 2.
    nav: Option<String>,
    ncx: Option<String>,
}

impl Package {
    pub(super) fn read(files: &mut Files) -> Option<Self> {
        let container = files.read(CONTAINER)?;
        let mut path = None;
        walk(&container, &mut |node| {
            if let Node::Open("rootfile", tag) = node
                && path.is_none()
            {
                path = attribute(tag, "full-path").map(|path| resolve("", &path));
            }
        });
        let path = path?;
        Self::parse(&files.read(&path)?, &path)
    }

    fn parse(bytes: &[u8], path: &str) -> Option<Self> {
        let mut package = Self::default();
        let mut manifest: HashMap<String, String> = HashMap::new();
        let mut spine: Vec<String> = Vec::new();
        let mut meta = Meta::default();
        let whole = walk(bytes, &mut |node| match node {
            Node::Open("item", tag) => {
                if let (Some(id), Some(link)) = (attribute(tag, "id"), attribute(tag, "href")) {
                    let item = resolve(path, &link);
                    package.note_contents(tag, &item);
                    manifest.insert(id, item);
                }
            }
            Node::Open("spine", tag) => {
                package.right_to_left =
                    attribute(tag, "page-progression-direction").is_some_and(|d| d == "rtl");
            }
            Node::Open("itemref", tag) => spine.extend(attribute(tag, "idref")),
            Node::Open(name @ ("title" | "meta"), tag) => meta.open(name, tag),
            Node::Text(text) => meta.text.push_str(&text),
            Node::Close("title" | "meta") => meta.close(&mut package),
            _ => {}
        });
        package.spine = (spine.iter())
            .filter_map(|id| manifest.get(id).cloned())
            .collect();
        whole.then_some(package)
    }

    fn note_contents(&mut self, tag: &BytesStart, item: &str) {
        let has = |name, wanted| {
            attribute(tag, name).is_some_and(|v| v.split_whitespace().any(|v| v == wanted))
        };
        if has("properties", "nav") {
            self.nav = Some(item.to_owned());
        } else if has("media-type", "application/x-dtbncx+xml") {
            self.ncx = Some(item.to_owned());
        }
    }

    /// What the table of contents calls the documents, by their paths.
    pub(super) fn contents(&self, files: &mut Files) -> HashMap<String, String> {
        let mut names = HashMap::new();
        if let Some(path) = &self.nav
            && let Some(bytes) = files.read(path)
        {
            names = nav_contents(&bytes, path);
        }
        if names.is_empty()
            && let Some(path) = &self.ncx
            && let Some(bytes) = files.read(path)
        {
            names = ncx_contents(&bytes, path);
        }
        names
    }
}

/// The piece of the book's description that is being read.
#[derive(Default)]
struct Meta {
    /// `title`, or the `property` of a `meta` element.
    kind: String,
    /// Its own id, or the one of the element that it says more about.
    id: Option<String>,
    text: String,
    /// The id of the series the book belongs to.
    series_id: Option<String>,
}

impl Meta {
    fn open(&mut self, name: &str, tag: &BytesStart) {
        self.text.clear();
        self.id = attribute(tag, "refines").or_else(|| attribute(tag, "id"));
        self.kind = if name == "title" {
            name.to_owned()
        } else if let Some(name) = attribute(tag, "name") {
            self.text = attribute(tag, "content").unwrap_or_default();
            name
        } else {
            attribute(tag, "property").unwrap_or_default()
        };
    }

    fn close(&mut self, package: &mut Package) {
        let text = tidy(&self.text);
        let kind = std::mem::take(&mut self.kind);
        if text.is_empty() {
            return;
        }
        let number = || text.strip_suffix(".0").unwrap_or(&text).to_owned();
        match kind.as_str() {
            "title" if package.title.is_none() => package.title = Some(text),
            "belongs-to-collection" if package.series.is_none() => {
                package.series = Some(text);
                self.series_id = self.id.take().map(|id| format!("#{id}"));
            }
            "group-position" if self.id.is_some() && self.id == self.series_id => {
                package.number = Some(number());
            }
            "calibre:series" if package.series.is_none() => package.series = Some(text),
            "calibre:series_index" if package.number.is_none() => package.number = Some(number()),
            _ => {}
        }
    }
}

/// `<nav epub:type="toc">… <a href="page.xhtml">Chapter 1</a>`
fn nav_contents(bytes: &[u8], path: &str) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let mut in_contents = false;
    let mut link = None;
    let mut name = String::new();
    walk(bytes, &mut |node| match node {
        // There may be others, with landmarks or the pages of the printed book.
        Node::Open("nav", tag) => {
            in_contents = attribute(tag, "type").is_some_and(|kind| kind == "toc");
        }
        Node::Close("nav") => in_contents = false,
        Node::Open("a", tag) if in_contents => {
            link = attribute(tag, "href").map(|link| resolve(path, &link));
            name.clear();
        }
        Node::Text(text) if link.is_some() => name.push_str(&text),
        Node::Close("a") => note(&mut names, link.take(), &name),
        _ => {}
    });
    names
}

/// `<navPoint><navLabel><text>Chapter 1</text></navLabel><content src="page.xhtml"/>`
fn ncx_contents(bytes: &[u8], path: &str) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let mut in_name = false;
    let mut name = String::new();
    walk(bytes, &mut |node| match node {
        Node::Open("text", _) => {
            in_name = true;
            name.clear();
        }
        Node::Close("text") => in_name = false,
        Node::Text(text) if in_name => name.push_str(&text),
        Node::Open("content", tag) => {
            let link = attribute(tag, "src").map(|link| resolve(path, &link));
            note(&mut names, link, &name);
        }
        _ => {}
    });
    names
}

/// The first name of a document stays: later ones are for places further down in it.
fn note(names: &mut HashMap<String, String>, link: Option<String>, name: &str) {
    let name = tidy(name);
    if let Some(link) = link.filter(|_| !name.is_empty()) {
        names.entry(link).or_insert(name);
    }
}
