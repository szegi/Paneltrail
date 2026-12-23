//! Treats the program badly: damaged comics, pictures of odd shapes and file names nobody would
//! think of. Nothing may panic or go on forever.
//!
//! Set PANELTRAIL_TEST_CHAOS to a folder with copies of real comics to damage those too; the
//! damaged ones are written to the temporary folder.

mod folders;
mod racing;
mod saved;
mod xml;

use crate::archive::{ComicArchive, PageFile, page_checksums};
use crate::geometry::NormRect;
use image::{Rgba, RgbaImage};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

/// Longer than this counts as going on forever.
const PATIENCE: Duration = Duration::from_secs(30);

/// Random numbers that are the same every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides.max(1) as u64) as usize
    }
}

/// What went wrong, and where first.
type Troubles = BTreeMap<String, (usize, String)>;

static PLACES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Does `work` on another thread, and notes if it panics or does not end.
fn try_out(troubles: &mut Troubles, name: &str, work: impl FnOnce() + Send + 'static) {
    let mut note = |what: String| {
        let trouble = troubles.entry(what).or_insert((0, name.to_owned()));
        trouble.0 += 1;
    };
    PLACES.lock().unwrap().clear();
    let (done, ended) = mpsc::channel();
    let start = Instant::now();
    std::thread::spawn(move || {
        let _ = catch_unwind(AssertUnwindSafe(work));
        let _ = done.send(());
    });
    if ended.recv_timeout(PATIENCE).is_err() {
        note("does not end".into());
    } else if start.elapsed() > PATIENCE / 6 {
        note(format!("takes {:.0?}", start.elapsed()));
    }
    for place in PLACES.lock().unwrap().drain(..) {
        note(place);
    }
}

/// Notes the place of every panic, also of those that are caught on the way.
fn watch_panics() {
    std::panic::set_hook(Box::new(|info| {
        let place = info.location().map(ToString::to_string).unwrap_or_default();
        let message = info.payload_as_str().unwrap_or_default().to_owned();
        PLACES.lock().unwrap().push(format!("{place}: {message}"));
    }));
}

fn tell(troubles: &Troubles) {
    for (what, (times, first)) in troubles {
        println!("TROUBLE {times}x {what} (first: {first})");
    }
}

/// Damages a file in one of several ways, and says how.
fn damage(bytes: &mut Vec<u8>, dice: &mut Dice) -> &'static str {
    let length = bytes.len();
    match dice.roll(7) {
        0 => {
            bytes.truncate(dice.roll(length));
            "cut off"
        }
        1 => {
            for _ in 0..=dice.roll(20) {
                let at = dice.roll(length);
                bytes[at] ^= 1 << dice.roll(8);
            }
            "flipped bits"
        }
        2 => {
            let from = dice.roll(length);
            let to = (from + dice.roll(length / 4 + 1)).min(length);
            bytes[from..to].fill(0);
            "zeros"
        }
        3 => {
            // Where the lists and headers are.
            let near = dice.roll(200.min(length));
            let at = if dice.roll(2) == 0 {
                near
            } else {
                length - 1 - near
            };
            for byte in bytes.iter_mut().skip(at).take(4) {
                *byte = 0xff;
            }
            "a huge number near an end"
        }
        4 => {
            let from = dice.roll(length);
            let to = (from + dice.roll(length / 4 + 1)).min(length);
            bytes.drain(from..to);
            "a piece missing"
        }
        5 => {
            let from = dice.roll(length);
            let piece = bytes[from..].to_vec();
            bytes.extend(piece);
            "a piece twice"
        }
        _ => {
            for _ in 0..200 {
                let at = dice.roll(length);
                bytes[at] = dice.roll(256) as u8;
            }
            "noise"
        }
    }
}

/// Everything that is done with a comic without a window.
fn use_comic(path: &Path) {
    // A panic in one of them does not keep the others from being tried.
    let step = |work: &dyn Fn()| drop(catch_unwind(AssertUnwindSafe(work)));
    step(&|| drop(ComicArchive::cover_file(path).and_then(PageFile::decode)));
    step(&|| drop(page_checksums(path)));
    step(&|| {
        let mut left = 8;
        let _ = ComicArchive::read_all(path, 2, &mut |_, page| {
            drop(page.decode());
            left -= 1;
            left > 0
        });
    });
    step(&|| {
        let Ok(comic) = ComicArchive::open(path) else {
            return;
        };
        let pages = comic.page_count();
        for page in [0, 1, pages / 2, pages.saturating_sub(1), pages] {
            step(&|| drop(comic.load_page(page)));
        }
    });
}

fn use_damaged(name: &str, original: &[u8], times: usize, troubles: &mut Troubles) {
    let folder = std::env::temp_dir().join(format!("paneltrail-chaos-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut dice = Dice(crate::identity::fnv1a(name.as_bytes()) | 1);
    for turn in 0..times {
        let mut bytes = original.to_vec();
        let how = damage(&mut bytes, &mut dice);
        let path = folder.join(format!("{turn}-{name}"));
        std::fs::write(&path, bytes).unwrap();
        let file = path.clone();
        try_out(troubles, &format!("{name}, {turn}: {how}"), move || {
            use_comic(&file);
        });
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_dir_all(folder);
}

/// Everything that is worked out from a page without a model.
fn use_page(page: &RgbaImage) {
    let step = |work: &dyn Fn()| drop(catch_unwind(AssertUnwindSafe(work)));
    let areas = [
        NormRect::new(0.0, 0.0, 1.0, 1.0),
        NormRect::new(0.4, 0.4, 0.4, 0.4),
        NormRect::new(0.99, 0.99, 1.0, 1.0),
        NormRect::new(0.2, 0.3, 0.7, 0.6),
    ];
    step(&|| drop(crate::panels::heuristic::detect(page)));
    step(&|| drop(crate::thumbs::make(page, 30)));
    step(&|| {
        if let Some(map) = crate::fog::PaperMap::find(page) {
            map.regions(&areas, Some(&areas));
        }
    });
    step(&|| drop(crate::cards::cut_balloons(page, &areas)));
    step(&|| drop(crate::cards::backdrop(page, 108, 192)));
    for area in &areas {
        step(&|| drop(crate::lettering::blank_balloon(page, area)));
    }
    let all = vec![true; page.pixels().len()];
    step(&|| drop(crate::extract::cut_out(page, &all)));
    step(&|| drop(crate::trim::trimmed(page.clone().into())));
    for fit in [crate::scale::Fit::FULL, crate::scale::Fit::Room([256, 256])] {
        step(&|| drop(crate::scale::picture(page.clone().into(), fit, 4096)));
    }
}

#[test]
#[ignore = "takes a while and changes how panics are reported"]
fn nothing_breaks() {
    watch_panics();
    let mut troubles = Troubles::new();

    let (white, black) = (Rgba([255; 4]), Rgba([0, 0, 0, 255]));
    let sizes = [
        (1, 1),
        (1, 900),
        (900, 1),
        (2, 2),
        (3, 7),
        (11, 13),
        (40, 9000),
        (9000, 40),
        (640, 640),
    ];
    for (w, h) in sizes {
        for (kind, color) in [("white", white), ("black", black), ("clear", Rgba([0; 4]))] {
            let page = RgbaImage::from_pixel(w, h, color);
            try_out(&mut troubles, &format!("{kind} {w}x{h}"), move || {
                use_page(&page);
            });
        }
        let page = RgbaImage::from_fn(w, h, |x, y| {
            if (x * 7 + y * 13) % 11 < 5 {
                white
            } else {
                black
            }
        });
        try_out(&mut troubles, &format!("pattern {w}x{h}"), move || {
            use_page(&page);
        });
    }

    let mut dice = Dice(7);
    let pieces = [
        "Ł",
        "#",
        " ",
        "001",
        "(",
        ")",
        "[",
        "İ",
        "ß",
        "\u{301}",
        ".",
        "_",
        "v2",
        "Tom",
        "漫画",
        "№",
        "99999999999999999999999",
        "-",
        "’",
        "Batman",
        "of",
        "1999",
        "½",
        "🦇",
        "ǅ",
        "",
    ];
    for turn in 0..300 {
        let names: Vec<String> = (0..60)
            .map(|_| {
                let count = dice.roll(9);
                (0..count)
                    .map(|_| pieces[dice.roll(pieces.len())])
                    .collect()
            })
            .collect();
        try_out(
            &mut troubles,
            &format!("names {turn}: {names:?}"),
            move || {
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                let series = crate::series::names_of(&names);
                let comics = series
                    .iter()
                    .map(Option::as_deref)
                    .zip(names.iter().copied());
                crate::series::join(comics);
                for name in &names {
                    crate::library::fold(name);
                    crate::cards::plain_name(name);
                    crate::cards::comic_name(None, Path::new(name));
                }
            },
        );
    }

    for (name, bytes) in crate::archive::samples() {
        use_damaged(&name, &bytes, 400, &mut troubles);
    }
    if let Ok(folder) = std::env::var("PANELTRAIL_TEST_CHAOS") {
        let times = std::env::var("PANELTRAIL_TEST_TIMES").map_or(40, |n| n.parse().unwrap());
        let mut comics: Vec<PathBuf> = std::fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|file| file.path())
            .collect();
        comics.sort();
        for (at, path) in comics.iter().enumerate() {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            // Seen last if the whole program is brought down.
            println!("{at} {name}");
            let whole = path.clone();
            try_out(&mut troubles, &name, move || use_comic(&whole));
            let extension = path.extension().unwrap_or_default().to_string_lossy();
            let bytes = std::fs::read(path).unwrap();
            use_damaged(&format!("{at}.{extension}"), &bytes, times, &mut troubles);
        }
    }
    let _ = std::panic::take_hook();
    tell(&troubles);
    assert!(troubles.is_empty(), "{} kinds of trouble", troubles.len());
}

/// The checksum of a PNG chunk.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// A PNG that claims to be this large, with hardly any pixels in it.
fn png_claiming(width: u32, height: u32) -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], data: &[u8]| {
        png.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        png.extend_from_slice(&body);
        png.extend(crc32(&body).to_be_bytes());
    };
    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    // Eight bits of red, green, blue and alpha.
    header.extend([8, 6, 0, 0, 0]);
    chunk(b"IHDR", &header);
    // A deflate stream of a few zeros.
    chunk(
        b"IDAT",
        &[0x78, 0x9c, 0x63, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01],
    );
    chunk(b"IEND", &[]);
    png
}

/// A JPEG whose header claims the largest size there is, and then ends.
fn jpeg_claiming_the_most() -> Vec<u8> {
    let mut jpeg = vec![
        0xff, 0xd8, 0xff, 0xc0, 0x00, 0x11, 0x08, 0xff, 0xff, 0xff, 0xff, 0x03,
    ];
    for id in 1..=3 {
        jpeg.extend([id, 0x11, 0x00]);
    }
    jpeg.extend([0xff, 0xd9]);
    jpeg
}

fn zip_of(path: &Path, method: zip::CompressionMethod, files: &[(String, Vec<u8>)]) {
    use std::io::Write as _;
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(method)
        .large_file(true);
    for (name, bytes) in files {
        zip.start_file(name.as_str(), options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

/// Comics made to do harm rather than damaged by chance: pictures that claim to be huge, pages
/// that unpack to far more than they take, names that point out of the archive, and far too
/// many pages.
#[test]
#[ignore = "takes a while and changes how panics are reported"]
fn crafted_comics_do_no_harm() {
    use zip::CompressionMethod::{Deflated, Stored};
    let mut troubles = Troubles::new();
    let folder = std::env::temp_dir().join(format!("paneltrail-crafted-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let good = {
        let page = RgbaImage::from_pixel(40, 60, Rgba([90, 0, 0, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        page.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    };
    let one =
        |name: &str, bytes: Vec<u8>| vec![(name.to_owned(), bytes), ("2.png".into(), good.clone())];
    let comics: Vec<(&str, zip::CompressionMethod, Vec<(String, Vec<u8>)>)> = vec![
        (
            "huge png",
            Stored,
            one("1.png", png_claiming(60_000, 60_000)),
        ),
        (
            "widest png",
            Stored,
            one("1.png", png_claiming(i32::MAX as u32, 1)),
        ),
        ("zero png", Stored, one("1.png", png_claiming(0, 0))),
        ("huge jpeg", Stored, one("1.jpg", jpeg_claiming_the_most())),
        ("a bomb", Deflated, one("1.png", vec![0; 300 << 20])),
        (
            "many pages",
            Stored,
            (0..60_000)
                .map(|i| (format!("{i}.png"), Vec::new()))
                .collect(),
        ),
        (
            "odd names",
            Stored,
            [
                "../../../outside.png",
                "/absolute.png",
                "C:\\Windows\\win.png",
                "a/../../b.png",
                "nul.png",
                "con.png",
                ".png",
                "x.png",
                "X.PNG",
                "\u{202e}gnp.exe",
            ]
            .iter()
            .map(|name| ((*name).to_owned(), good.clone()))
            .collect(),
        ),
        (
            "odd comicinfo",
            Stored,
            vec![
                ("1.png".into(), good.clone()),
                (
                    "ComicInfo.xml".into(),
                    format!(
                        "<!DOCTYPE x [<!ENTITY a \"aaaaaaaa\"><!ENTITY b \"&a;&a;&a;&a;\">]>\
                         <ComicInfo><Series>&b;</Series>{}<Pages>\
                         <Page Image=\"99999999999999999999999\" Bookmark=\"far\"/>\
                         <Page Image=\"-1\" Bookmark=\"before\"/>\
                         <Page Image=\"18446744073709551615\" Bookmark=\"last\"/>\
                         </Pages></ComicInfo>",
                        "<a>".repeat(50_000)
                    )
                    .into_bytes(),
                ),
            ],
        ),
    ];
    let paths: Vec<(&str, PathBuf)> = comics
        .into_iter()
        .map(|(name, method, files)| {
            let path = folder.join(format!("{}.cbz", name.replace(' ', "-")));
            zip_of(&path, method, &files);
            (name, path)
        })
        .collect();
    watch_panics();
    for (name, path) in paths {
        try_out(&mut troubles, name, move || {
            use_comic(&path);
            if let Ok(comic) = ComicArchive::open(&path) {
                let _ = comic.comic_info();
            }
        });
    }
    let _ = std::fs::remove_dir_all(folder);
    let _ = std::panic::take_hook();
    tell(&troubles);
    assert!(troubles.is_empty(), "{} kinds of trouble", troubles.len());
}
