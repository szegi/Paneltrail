//! Comics read by many threads at once, while their files change: copied over by a newer
//! version, cut short by a sync that is not done, or taken away, as happens on network drives
//! and in folders that another program keeps in order. Pages may then fail, but nothing may
//! panic or wait forever.

use super::{Dice, Troubles, tell, try_out, watch_panics};
use crate::archive::ComicArchive;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Readers at the same time, as when pages are read ahead and the library draws covers.
const THREADS: usize = 8;

/// What happens to the file while it is read.
fn change(path: &Path, other: &[u8], how: usize) -> &'static str {
    // On Windows an open or mapped file often cannot be changed; then it stays as it was.
    match how {
        0 => {
            let _ = std::fs::write(path, other);
            "replaced"
        }
        1 => {
            if let Ok(file) = std::fs::OpenOptions::new().write(true).open(path) {
                let length = file.metadata().map_or(0, |m| m.len());
                let _ = file.set_len(length / 2);
            }
            "cut short"
        }
        2 => {
            let _ = std::fs::remove_file(path);
            "taken away"
        }
        _ => {
            let _ = std::fs::write(path, b"");
            "emptied"
        }
    }
}

fn read_together(path: &Path, seed: u64) {
    let Ok(comic) = ComicArchive::open(path) else {
        return;
    };
    let comic = Arc::new(comic);
    let pages = comic.page_count();
    let threads: Vec<_> = (0..THREADS as u64)
        .map(|thread| {
            let comic = comic.clone();
            std::thread::spawn(move || {
                let mut dice = Dice((seed + thread) | 1);
                for _ in 0..40 {
                    let page = dice.roll(pages + 2);
                    match dice.roll(4) {
                        0 => drop(comic.load_page(page)),
                        1 => drop(comic.decode_page(page)),
                        // As the reader and the analysis do, sharing what is decoded.
                        2 => drop(comic.shared_page(page)),
                        _ => drop(comic.page_count()),
                    }
                }
            })
        })
        .collect();
    for thread in threads {
        // A panic in one shows up through the hook.
        let _ = thread.join();
    }
}

#[test]
#[ignore = "takes a while and changes how panics are reported"]
fn comics_change_while_many_read_them() {
    let folder = std::env::temp_dir().join(format!("paneltrail-racing-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let samples = crate::archive::samples();
    watch_panics();
    let mut troubles = Troubles::new();
    let mut dice = Dice(0xace);
    for turn in 0..120 {
        let (name, bytes) = &samples[turn % samples.len()];
        let (_, other) = &samples[dice.roll(samples.len())];
        let path = folder.join(format!("{turn}-{name}"));
        std::fs::write(&path, bytes).unwrap();
        let how = dice.roll(4);
        let delay = Duration::from_millis(dice.roll(30) as u64);
        let (reader, changer, other) = (path.clone(), path.clone(), other.clone());
        let what = format!("{name}, {turn}");
        try_out(&mut troubles, &what, move || {
            let changing = std::thread::spawn(move || {
                std::thread::sleep(delay);
                change(&changer, &other, how)
            });
            read_together(&reader, turn as u64 * 977);
            let _ = changing.join();
            // Once more, now that the file is different or gone.
            read_together(&reader, turn as u64);
            let mut left = 4;
            let _ = ComicArchive::read_all(&reader, 1, &mut |_, _| {
                left -= 1;
                left > 0
            });
        });
        let _ = std::fs::remove_file(path);
    }
    let _ = std::fs::remove_dir_all(folder);
    let _ = std::panic::take_hook();
    tell(&troubles);
    assert!(troubles.is_empty(), "{} kinds of trouble", troubles.len());
}
