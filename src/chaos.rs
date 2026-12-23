//! Treats the program badly: damaged comics, pictures of odd shapes and file names nobody would
//! think of. Nothing may panic or go on forever.
//!
//! Set PANELTRAIL_TEST_CHAOS to a folder with copies of real comics to damage those too; the
//! damaged ones are written to the temporary folder.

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
    for fit in [None, Some([256, 256])] {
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
