//! How long a page takes from the archive to the screen, step by step, as the reader does it.
//! Set PANELTRAIL_TEST_LIBRARY to a folder of comics; it is only read:
//! `cargo test --release reading_speed -- --ignored --nocapture`

use crate::archive::ComicArchive;
use crate::scale::Fit;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Pages of each comic, from its start.
const PAGES: usize = 6;

#[derive(Default)]
struct Steps {
    file: Vec<Duration>,
    decode: Vec<Duration>,
    whole: Vec<Duration>,
    fit: Vec<Duration>,
    rgba: Vec<Duration>,
    panels: Vec<Duration>,
}

fn tell(what: &str, mut times: Vec<Duration>) {
    if times.is_empty() {
        return;
    }
    times.sort();
    let ms = |t: Duration| t.as_secs_f64() * 1000.0;
    let all: Duration = times.iter().sum();
    println!(
        "  {what:<34} median {:6.1} ms  mean {:6.1} ms  slowest {:6.1} ms  of {}",
        ms(times[times.len() / 2]),
        ms(all) / times.len() as f64,
        ms(*times.last().unwrap()),
        times.len()
    );
}

#[test]
#[ignore = "measures speed, needs PANELTRAIL_TEST_LIBRARY"]
fn reading_speed() {
    let Some(folder) = std::env::var_os("PANELTRAIL_TEST_LIBRARY") else {
        return;
    };
    let mut comics: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| crate::archive::is_supported_archive(path))
        .collect();
    comics.sort();
    // A screen of 1920 by 1080 pixels, and a page as the graphics card takes it.
    let room = Fit::Room([1920, 1080]);
    let most = 8192;
    let mut kinds: std::collections::BTreeMap<String, Steps> = Default::default();
    for path in &comics {
        let kind = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let steps = kinds.entry(kind).or_default();
        let Ok(comic) = ComicArchive::open(path) else {
            continue;
        };
        for page in 0..comic.page_count().min(PAGES) {
            let start = Instant::now();
            let Ok(file) = comic.page_file(page) else {
                continue;
            };
            steps.file.push(start.elapsed());
            let start = Instant::now();
            let Ok(image) = image::load_from_memory(&file) else {
                continue;
            };
            steps.decode.push(start.elapsed());
            let start = Instant::now();
            drop(crate::scale::picture(image.clone(), Fit::FULL, most));
            steps.whole.push(start.elapsed());
            let start = Instant::now();
            drop(crate::scale::picture(image.clone(), room, most));
            steps.fit.push(start.elapsed());
            // What the analysis does with the same page for the guided view.
            let start = Instant::now();
            let rgba = image.into_rgba8();
            steps.rgba.push(start.elapsed());
            let start = Instant::now();
            drop(crate::panels::heuristic::detect(&rgba));
            steps.panels.push(start.elapsed());
        }
    }
    for (kind, steps) in kinds {
        println!("{kind}:");
        tell("file of the page", steps.file);
        tell("decoding", steps.decode);
        tell("ready for the screen, whole", steps.whole);
        tell("ready for the screen, 1920x1080", steps.fit);
        tell("analysis: into RGBA", steps.rgba);
        tell("analysis: panels (simple detector)", steps.panels);
    }
}

/// A page shown in the guided view: the reader decodes it for the screen, the analysis for its
/// panels, and the reader once more after zooming; each with a comic of its own.
#[test]
#[ignore = "measures speed, needs PANELTRAIL_TEST_LIBRARY"]
fn sharing_speed() {
    let Some(folder) = std::env::var_os("PANELTRAIL_TEST_LIBRARY") else {
        return;
    };
    let mut comics: Vec<PathBuf> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| crate::archive::is_supported_archive(path))
        .collect();
    comics.sort();
    let (mut apart, mut shared) = (Vec::new(), Vec::new());
    for path in &comics {
        let (Ok(reader), Ok(analysis)) = (ComicArchive::open(path), ComicArchive::open(path))
        else {
            continue;
        };
        for page in 0..reader.page_count().min(PAGES) {
            // Its file is unpacked for both ways first, so that only decoding counts.
            if reader.page_file(page).is_err() || analysis.page_file(page).is_err() {
                continue;
            }
            let start = Instant::now();
            let screen = reader.decode_page(page);
            let panels = analysis.load_page(page);
            let zoomed = reader.decode_page(page);
            apart.push(start.elapsed());
            drop((screen, panels, zoomed));

            let start = Instant::now();
            let screen = reader
                .shared_page(page)
                .map(std::sync::Arc::unwrap_or_clone);
            let panels = analysis.shared_page(page).map(|page| page.to_rgba8());
            let zoomed = reader
                .shared_page(page)
                .map(std::sync::Arc::unwrap_or_clone);
            shared.push(start.elapsed());
            drop((screen, panels, zoomed));
        }
    }
    tell("each decoding for itself", apart);
    tell("decoded once and shared", shared);
}
