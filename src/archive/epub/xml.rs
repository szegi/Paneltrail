// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The little of XML and of paths that reading an EPUB takes. Books are often not quite in order,
//! so nothing here insists on it.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

pub(super) enum Node<'a> {
    /// The name in small letters and without its namespace. An element without contents is
    /// opened and closed as well.
    Open(&'a str, &'a BytesStart<'a>),
    Text(String),
    Close(&'a str),
}

/// Hands over everything up to the end or the first damaged place, and tells if it was the end.
pub(super) fn walk(bytes: &[u8], visit: &mut dyn FnMut(Node)) -> bool {
    let mut reader = Reader::from_reader(bytes);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    let lower = |name: &[u8]| String::from_utf8_lossy(name).to_ascii_lowercase();
    loop {
        match reader.read_event() {
            Ok(Event::Start(tag)) => {
                visit(Node::Open(&lower(tag.local_name().as_ref()), &tag));
            }
            Ok(Event::Empty(tag)) => {
                let name = lower(tag.local_name().as_ref());
                visit(Node::Open(&name, &tag));
                visit(Node::Close(&name));
            }
            Ok(Event::End(tag)) => visit(Node::Close(&lower(tag.local_name().as_ref()))),
            Ok(Event::Text(text)) => visit(Node::Text(unescape(&text))),
            Ok(Event::CData(text)) => {
                visit(Node::Text(String::from_utf8_lossy(&text).into_owned()));
            }
            Ok(Event::Eof) => return true,
            Err(_) => return false,
            Ok(_) => {}
        }
    }
}

/// Text with names such as `&nbsp;`, which XML does not know, is taken as it stands.
fn unescape(raw: &[u8]) -> String {
    let raw = String::from_utf8_lossy(raw);
    let html = quick_xml::escape::resolve_html5_entity;
    match quick_xml::escape::unescape_with(&raw, html) {
        Ok(text) => text.into_owned(),
        Err(_) => raw.into_owned(),
    }
}

/// The value of an attribute, whatever its namespace.
pub(super) fn attribute(tag: &BytesStart, name: &str) -> Option<String> {
    tag.html_attributes()
        .with_checks(false)
        .flatten()
        .find(|a| {
            let local = a.key.local_name();
            local.as_ref().eq_ignore_ascii_case(name.as_bytes())
        })
        .map(|a| unescape(&a.value))
}

/// With single spaces and none around.
pub(super) fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The path in the archive that a link in the file `base` leads to.
pub(super) fn resolve(base: &str, link: &str) -> String {
    let link = link.split(['#', '?']).next().unwrap_or(link).trim();
    let link = percent_decode(link).replace('\\', "/");
    let folder = match base.rsplit_once('/') {
        Some((folder, _)) if !link.starts_with('/') => folder,
        _ => "",
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in folder.split('/').chain(link.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok())
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        decoded.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_lead_to_paths_in_the_archive() {
        for (base, link, path) in [
            (
                "OEBPS/Text/a.xhtml",
                "../Images/1.png",
                "OEBPS/Images/1.png",
            ),
            ("OEBPS/a.xhtml", "./b%20%C5%BC.png#top", "OEBPS/b ż.png"),
            ("OEBPS/a.xhtml", "/1.png", "1.png"),
            ("a.opf", "../../100%.png", "100%.png"),
        ] {
            assert_eq!(resolve(base, link), path);
        }
    }
}
