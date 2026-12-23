//! How long the work on a real library takes, by kind of archive. Set PANELTRAIL_TEST_LIBRARY to
//! its folder; it is only read. PANELTRAIL_TEST_SKIP leaves out so many comics, so that a second
//! run does not find the files of the first in the memory of the system.

use super::covers::{cover, store};
use super::scan::scan;
use super::{Comic, Library, LibrarySettings};
use crate::archive::ComicArchive;
use crate::history::History;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Comics of each kind looked at for each kind of work.
const SAMPLES: usize = 12;

type Times = Vec<(Duration, PathBuf)>;

fn time<T>(times: &mut Times, path: &Path, work: impl FnOnce() -> Result<T, String>) -> Option<T> {
    let start = Instant::now();
    let done = work();
    match done {
        Ok(done) => {
            times.push((start.elapsed(), path.to_owned()));
            Some(done)
        }
        Err(message) => {
            println!("  FAILED {}: {message}", path.display());
            None
        }
    }
}

fn tell(what: &str, mut times: Times) {
    times.sort();
    let Some((slowest, path)) = times.last() else {
        return;
    };
    let ms = |t: Duration| t.as_secs_f64() * 1000.0;
    let all: Duration = times.iter().map(|(t, _)| *t).sum();
    println!(
        "  {what}: median {:.1} ms, mean {:.1} ms, slowest {:.1} ms ({}), of {}",
        ms(times[times.len() / 2].0),
        ms(all) / times.len() as f64,
        ms(*slowest),
        path.file_name().unwrap_or_default().to_string_lossy(),
        times.len()
    );
}

/// What a cover takes besides getting the page.
fn parts_of_covers(paths: &[PathBuf], file: &Path) {
    let (mut find, mut decode) = (Times::new(), Times::new());
    let (mut shrink, mut save) = (Times::new(), Times::new());
    for path in paths {
        let page = time(&mut find, path, || ComicArchive::cover_file(path));
        let page = page.and_then(|page| time(&mut decode, path, || page.decode()));
        let Some(page) = page else { continue };
        let small = time(&mut shrink, path, || {
            let room = [super::COVER_PIXELS * 2, super::COVER_PIXELS];
            Ok(crate::scale::smaller_than(page, room).into_rgb8())
        });
        time(&mut save, path, || {
            let _ = std::fs::remove_file(file);
            store(&small.unwrap_or_default(), file).map_err(|e| e.to_string())
        });
    }
    tell("cover, its page", find);
    tell("cover, decoding", decode);
    tell("cover, making it small", shrink);
    tell("cover, saving", save);
}

/// Opening a comic and going through its first pages, as a reader does.
fn read(paths: &[PathBuf]) {
    let (mut open, mut first, mut turn) = (Times::new(), Times::new(), Times::new());
    let (mut decode, mut jump) = (Times::new(), Times::new());
    for path in paths {
        let Some(comic) = time(&mut open, path, || ComicArchive::open(path)) else {
            continue;
        };
        for page in 0..comic.page_count().min(9) {
            let times = if page == 0 { &mut first } else { &mut turn };
            if let Some(file) = time(times, path, || comic.page_file(page)) {
                time(&mut decode, path, || file.decode());
            }
        }
        let far = comic.page_count() * 3 / 4;
        time(&mut jump, path, || comic.page_file(far));
    }
    tell("open", open);
    tell("file of the first page", first);
    tell("file of a page after it", turn);
    tell("decode a page", decode);
    tell("file of a page far away", jump);
}

/// The small pictures of all pages, for the slider and the bird's-eye view, by page.
fn small_pages(paths: &[PathBuf]) {
    let mut times = Times::new();
    for path in paths {
        let Ok(comic) = ComicArchive::open(path) else {
            continue;
        };
        let pages = comic.page_count();
        drop(comic);
        let start = Instant::now();
        let thumbs = crate::thumbs::Thumbs::spawn(egui::Context::default(), path.clone(), pages, 0);
        let mut made = 0;
        while made < pages && start.elapsed() < Duration::from_secs(20) {
            match thumbs.next() {
                Some(_) => made += 1,
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        times.push((start.elapsed() / made.max(1) as u32, path.clone()));
    }
    tell("small picture of a page", times);
}

/// What the window does with the list: once after a scan, and in every frame.
fn speed_of_the_list(comics: Vec<Comic>) {
    let mut library = Library {
        comics,
        ..Library::default()
    };
    let start = Instant::now();
    library.join_names();
    println!("joining the names of series: {:.1?}", start.elapsed());
    let history = History::default();
    for (stacks, by_folder) in [(false, false), (true, false), (true, true)] {
        let settings = LibrarySettings {
            stacks,
            by_folder,
            ..LibrarySettings::default()
        };
        let start = Instant::now();
        let items = library.listing(&history, &settings).len();
        let first = start.elapsed();
        let start = Instant::now();
        library.listing(&history, &settings);
        let again = start.elapsed();
        println!(
            "list of {items} (stacks {stacks}, folders {by_folder}): {first:.1?}, again {again:.1?}"
        );
    }
}

#[test]
#[ignore = "measures speed, needs PANELTRAIL_TEST_LIBRARY"]
fn speed_of_a_library() {
    let root = PathBuf::from(std::env::var("PANELTRAIL_TEST_LIBRARY").unwrap());
    let skip = std::env::var("PANELTRAIL_TEST_SKIP").map_or(0, |n| n.parse().unwrap());
    let roots = [root];
    let mut comics = Vec::new();
    for turn in ["first", "second"] {
        let start = Instant::now();
        comics = scan(&roots).unwrap().comics;
        println!(
            "{turn} scan: {} comics in {:.0?}",
            comics.len(),
            start.elapsed()
        );
    }
    speed_of_the_list(comics.clone());
    let mut kinds: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for comic in comics {
        let kind = comic.path.extension().unwrap_or_default();
        let kind = kind.to_string_lossy().to_lowercase();
        kinds.entry(kind).or_default().push(comic.path);
    }
    let nowhere = std::env::temp_dir().join("paneltrail-speed.jpg");
    for (kind, paths) in kinds {
        println!("{kind}: {} comics", paths.len());
        // From all over the library, and no comic twice.
        let step = (paths.len() / (SAMPLES * 3 + 1)).max(1);
        let mut paths = paths.into_iter().skip(skip).step_by(step);
        let mut covers = Times::new();
        for path in paths.by_ref().take(SAMPLES) {
            let _ = std::fs::remove_file(&nowhere);
            time(&mut covers, &path, || cover(&path, &nowhere, true));
        }
        tell("cover", covers);
        parts_of_covers(&paths.by_ref().take(SAMPLES).collect::<Vec<_>>(), &nowhere);
        let read_too: Vec<_> = paths.take(SAMPLES).collect();
        read(&read_too);
        small_pages(&read_too[..read_too.len().min(4)]);
    }
    let _ = std::fs::remove_file(&nowhere);
}
