//! The XML in comics, changed piece by piece rather than byte by byte: damage to packed bytes
//! seldom leaves XML that still parses, but programs that write EPUBs and ComicInfo.xml get
//! all kinds of things wrong while it does. The files are stored, not packed, so that every
//! change reaches the reader.

use super::{Dice, Troubles, tell, try_out, use_comic, watch_panics, zip_of};
use crate::archive::ComicArchive;

/// Pieces that are put in.
const PIECES: [&str; 26] = [
    "<",
    ">",
    "/>",
    "\"",
    "'",
    "&",
    "&amp;",
    "&#0;",
    "&#xFFFFFFFF;",
    "&#x110000;",
    "&nosuch;",
    "<![CDATA[",
    "]]>",
    "<!DOCTYPE x [<!ENTITY e \"&e;\">]>",
    "<?xml version=\"9\" encoding=\"EBCDIC\"?>",
    "<!--",
    " href=\"../../../../../x.png\"",
    " href=\"\"",
    " href=\"%ff%\"",
    " src=\"data:image/png;base64,AAAA\"",
    " idref=\"a\"",
    " id=\"a\"",
    " properties=\"cover-image nav\"",
    " xmlns=\"\"",
    "\u{feff}",
    "\u{0}",
];

/// Changes a few places of an XML text.
fn twist(text: &str, dice: &mut Dice) -> String {
    let mut bytes = text.as_bytes().to_vec();
    for _ in 0..=dice.roll(6) {
        let at = dice.roll(bytes.len() + 1);
        match dice.roll(6) {
            0 => {
                let piece = PIECES[dice.roll(PIECES.len())];
                bytes.splice(at..at, piece.bytes());
            }
            1 => {
                let to = (at + dice.roll(40)).min(bytes.len());
                bytes.drain(at..to);
            }
            2 => {
                let to = (at + dice.roll(200)).min(bytes.len());
                let piece = bytes[at..to].to_vec();
                bytes.splice(at..at, piece);
            }
            3 => {
                // Very deep.
                let deep = "<a>".repeat(dice.roll(20_000));
                bytes.splice(at..at, deep.bytes());
            }
            4 => {
                // A long attribute or text.
                let long = format!(" x=\"{}\"", "y".repeat(dice.roll(200_000)));
                bytes.splice(at..at, long.bytes());
            }
            _ => bytes.truncate(at),
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn is_xml(name: &str) -> bool {
    [".xml", ".opf", ".xhtml", ".html", ".ncx"]
        .iter()
        .any(|end| name.to_ascii_lowercase().ends_with(end))
}

fn comic_info_comic() -> Vec<(String, Vec<u8>)> {
    let page = image::RgbaImage::from_pixel(30, 45, image::Rgba([10, 30, 200, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    page.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let info = r#"<?xml version="1.0"?>
<ComicInfo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <Series>Saga &amp; co</Series><Number>7</Number><Title>The &lt;End&gt;</Title>
  <Manga>YesAndRightToLeft</Manga><Format>Webtoon</Format>
  <Pages><Page Image="0" Type="FrontCover" Bookmark="Cover"/>
  <Page Image="1" Bookmark="Chapter 1"></Page></Pages>
</ComicInfo>"#;
    vec![
        ("1.png".into(), png.get_ref().clone()),
        ("2.png".into(), png.into_inner()),
        ("ComicInfo.xml".into(), info.into()),
    ]
}

#[test]
#[ignore = "takes a while and changes how panics are reported"]
fn odd_xml_is_read_or_refused() {
    let folder = std::env::temp_dir().join(format!("paneltrail-xml-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let books = [
        ("book.epub", crate::archive::epub_files()),
        ("info.cbz", comic_info_comic()),
    ];
    watch_panics();
    let mut troubles = Troubles::new();
    let mut dice = Dice(0x3a1);
    for turn in 0..600 {
        let (name, files) = &books[turn % books.len()];
        let files: Vec<(String, Vec<u8>)> = files
            .iter()
            .map(|(file, bytes)| match is_xml(file) && dice.roll(2) == 0 {
                true => (
                    file.clone(),
                    twist(&String::from_utf8_lossy(bytes), &mut dice).into(),
                ),
                false => (file.clone(), bytes.clone()),
            })
            .collect();
        let path = folder.join(format!("{turn}-{name}"));
        zip_of(&path, zip::CompressionMethod::Stored, &files);
        let file = path.clone();
        try_out(&mut troubles, &format!("{name}, {turn}"), move || {
            use_comic(&file);
            if let Ok(comic) = ComicArchive::open(&file)
                && let Some(info) = comic.comic_info()
            {
                drop(info.header_label());
            }
        });
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_dir_all(folder);
    let _ = std::panic::take_hook();
    tell(&troubles);
    assert!(troubles.is_empty(), "{} kinds of trouble", troubles.len());
}
