use crate::archive::tests::{Folder, pack, png};
use crate::archive::{ComicArchive, is_supported_archive};
use std::path::PathBuf;
use zip::CompressionMethod::Deflated;

type Files = Vec<(String, Vec<u8>)>;

/// The files of an EPUB: its package in `OEBPS/content.opf`, and the others as they are given.
fn book(package: &str, others: &[(&str, &[u8])]) -> Files {
    let container = r#"<container><rootfiles>
        <rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/>
        </rootfiles></container>"#;
    let mut files: Files = vec![
        ("mimetype".into(), b"application/epub+zip".to_vec()),
        ("META-INF/container.xml".into(), container.into()),
        ("OEBPS/content.opf".into(), package.into()),
    ];
    files.extend(others.iter().map(|(n, b)| ((*n).to_owned(), b.to_vec())));
    files
}

fn save(folder: &Folder, files: &Files) -> PathBuf {
    let path = folder.0.join("comic.epub");
    pack(&path, Deflated, files);
    path
}

/// The shades that mark the pages of [`png`], in the order they are read.
fn shades(comic: &ComicArchive) -> Vec<u8> {
    (0..comic.page_count())
        .map(|page| comic.load_page(page).unwrap().get_pixel(3, 3).0[0])
        .collect()
}

/// A manga whose picture names say nothing about the order of its pages.
pub(in crate::archive) fn manga() -> Files {
    let package = r##"<package xmlns:dc="http://purl.org/dc/elements/1.1/">
      <metadata>
        <dc:title>The Long &amp; Winding Road</dc:title>
        <meta property="belongs-to-collection" id="c1">Saga</meta>
        <meta refines="#c1" property="group-position">2</meta>
      </metadata>
      <manifest>
        <item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/>
        <item id="a" href="Text/a.xhtml" media-type="application/xhtml+xml"/>
        <item id="b" href="Text/b%20b.xhtml" media-type="application/xhtml+xml"/>
        <item id="c" href="Images/m.png" media-type="image/png"/>
      </manifest>
      <spine page-progression-direction="rtl">
        <itemref idref="b" linear="no"/><itemref idref="a"/><itemref idref="c"/>
      </spine></package>"##;
    let nav = r#"<html><body><nav epub:type="toc"><ol>
        <li><a href="Text/b%20b.xhtml">Cover</a></li>
        <li><a href="Text/a.xhtml#top">Chapter <b>1</b></a></li></ol></nav></body></html>"#;
    let svg = r#"<html><body><svg><image xlink:href="../Images/z%201.png"/></svg></body></html>"#;
    // As in books for Kindle, the picture is there again for looking at its panels.
    let img = r#"<html><head><title>x</title></head><body><img src="../Images/A.PNG"><br>
        <div><img src="../Images/A.PNG"/></div></body></html>"#;
    book(
        package,
        &[
            ("OEBPS/nav.xhtml", nav.as_bytes()),
            ("OEBPS/Text/a.xhtml", img.as_bytes()),
            ("OEBPS/Text/b b.xhtml", svg.as_bytes()),
            ("OEBPS/Images/a.png", &png(2)),
            ("OEBPS/Images/m.png", &png(3)),
            ("OEBPS/Images/z 1.png", &png(1)),
            ("OEBPS/Images/logo.png", &png(9)),
        ],
    )
}

#[test]
fn epub_files_count_as_comics() {
    assert!(is_supported_archive(&PathBuf::from("Saga 1.EPUB")));
}

#[test]
fn pages_follow_the_book_and_not_the_names_of_the_pictures() {
    let folder = Folder::new("epub-order");
    let path = save(&folder, &manga());
    assert_eq!(shades(&ComicArchive::open(&path).unwrap()), [1, 2, 3]);
    let cover = ComicArchive::cover_file(&path).unwrap();
    assert_eq!(*cover, *png(1));
}

#[test]
fn series_direction_and_contents_come_from_the_book() {
    let folder = Folder::new("epub-info");
    let comic = ComicArchive::open(&save(&folder, &manga())).unwrap();
    let info = comic.comic_info().unwrap();
    assert_eq!(info.series.as_deref(), Some("Saga"));
    assert_eq!(info.number.as_deref(), Some("2"));
    assert_eq!(info.title.as_deref(), Some("The Long & Winding Road"));
    assert!(info.right_to_left);
    assert_eq!(
        info.bookmarks,
        [(0, "Cover".into()), (1, "Chapter 1".into())]
    );
}

#[test]
fn series_written_by_calibre_and_contents_of_epub_2_are_read() {
    let package = r#"<package><metadata>
        <meta name="calibre:series" content="Bone"/>
        <meta name="calibre:series_index" content="3.0"/></metadata>
      <manifest><item id="p" href="p.xhtml"/>
        <item id="toc" href="toc.ncx" media-type="application/x-dtbncx+xml"/></manifest>
      <spine toc="toc"><itemref idref="p"/></spine></package>"#;
    let ncx = r#"<ncx><navMap><navPoint><navLabel><text>Start</text></navLabel>
        <content src="p.xhtml"/></navPoint></navMap></ncx>"#;
    let page = r#"<html><body><img src="1.png"/></body></html>"#;
    let folder = Folder::new("epub-calibre");
    let files = book(
        package,
        &[
            ("OEBPS/toc.ncx", ncx.as_bytes()),
            ("OEBPS/p.xhtml", page.as_bytes()),
            ("OEBPS/1.png", &png(1)),
        ],
    );
    let comic = ComicArchive::open(&save(&folder, &files)).unwrap();
    let info = comic.comic_info().unwrap();
    assert_eq!(info.series.as_deref(), Some("Bone"));
    assert_eq!(info.number.as_deref(), Some("3"));
    assert_eq!(info.bookmarks, [(0, "Start".into())]);
}

#[test]
fn a_book_that_does_not_list_its_pages_is_read_by_names() {
    let folder = Folder::new("epub-damaged");
    for package in ["<package", "<package><manifest/><spine/></package>"] {
        let files = book(package, &[("10.png", &png(10)), ("2.png", &png(2))]);
        let comic = ComicArchive::open(&save(&folder, &files)).unwrap();
        assert_eq!(shades(&comic), [2, 10]);
    }
}

fn one_page(page: &str, more: &[(&str, &[u8])]) -> Files {
    let package = r#"<package><manifest><item id="p" href="p.xhtml"/></manifest>
        <spine><itemref idref="p"/></spine></package>"#;
    let picture = png(1);
    let mut others: Vec<(&str, &[u8])> = vec![
        ("OEBPS/p.xhtml", page.as_bytes()),
        ("OEBPS/1.png", &picture),
    ];
    others.extend(more);
    book(package, &others)
}

#[test]
fn a_book_of_text_is_refused_instead_of_shown_as_its_few_pictures() {
    let folder = Folder::new("epub-text");
    let text = "It was a dark and stormy night. ".repeat(100);
    let page = format!(r#"<html><body><img src="1.png"/><p>{text}</p></body></html>"#);
    let error = ComicArchive::open(&save(&folder, &one_page(&page, &[]))).err();
    assert!(error.unwrap().contains("text"));
}

#[test]
fn styles_and_scripts_are_not_text() {
    let folder = Folder::new("epub-style");
    let style = "img { width: 100% } ".repeat(200);
    let page = format!(
        r#"<html><head><style>{style}</style></head><body><img src="1.png"/></body></html>"#
    );
    let comic = ComicArchive::open(&save(&folder, &one_page(&page, &[]))).unwrap();
    assert_eq!(comic.page_count(), 1);
}

#[test]
fn a_protected_book_is_named_as_such_but_hidden_fonts_do_no_harm() {
    let folder = Folder::new("epub-drm");
    let page = r#"<html><body><img src="1.png"/></body></html>"#;
    for (locked, opens) in [("OEBPS/1.png", false), ("OEBPS/font.otf", true)] {
        let list = format!(
            r#"<encryption><enc:EncryptedData><enc:CipherData>
            <enc:CipherReference URI="{locked}"/></enc:CipherData></enc:EncryptedData></encryption>"#
        );
        let files = one_page(page, &[("META-INF/encryption.xml", list.as_bytes())]);
        let comic = ComicArchive::open(&save(&folder, &files));
        assert_eq!(comic.is_ok(), opens);
        if let Err(error) = comic {
            assert!(error.contains("DRM"));
        }
    }
}
