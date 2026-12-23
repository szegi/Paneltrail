//! How long the work on a real library takes, by kind of archive. Set PANELTRAIL_TEST_LIBRARY to
//! its folder; it is only read. PANELTRAIL_TEST_SKIP leaves out so many comics, so that a second
//! run does not find the files of the first in the memory of the system.

use super::covers::cover;
use super::scan::scan;
use crate::archive::ComicArchive;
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
                time(&mut decode, path, || {
                    image::load_from_memory(&file).map_err(|e| e.to_string())
                });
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
    let start = Instant::now();
    let known = comics.iter().filter(|c| c.path.metadata().is_ok()).count();
    println!(
        "asking for the size of {known} files: {:.0?}",
        start.elapsed()
    );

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
        let step = (paths.len() / (SAMPLES * 2 + 1)).max(1);
        let mut paths = paths.into_iter().skip(skip).step_by(step);
        let mut covers = Times::new();
        for path in paths.by_ref().take(SAMPLES) {
            let _ = std::fs::remove_file(&nowhere);
            time(&mut covers, &path, || cover(&path, &nowhere, true));
        }
        tell("cover", covers);
        read(&paths.take(SAMPLES).collect::<Vec<_>>());
    }
    let _ = std::fs::remove_file(&nowhere);
}
