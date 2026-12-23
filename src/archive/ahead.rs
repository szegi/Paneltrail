//! Makes going through all files of an archive quick on a hard disk.
//!
//! A RAR file has no list of what is in it. Finding the names means jumping from file to file,
//! and each jump takes a hard disk some 10 ms. Reading the whole archive in one go is often ten
//! times quicker, and the system then has it in memory for the jumps, and for the pages.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

/// Quicker jumps than this are not made on a hard disk.
const JUMP: Duration = Duration::from_millis(3);
/// So many jumps tell how long the others will take.
const TRIED: u32 = 3;
/// What a hard disk reads in a second when it does not have to jump.
const BYTES_A_SECOND: f64 = 100e6;
/// More might not stay in the memory of the system.
const LARGEST: u64 = 512 * 1024 * 1024;

/// Watches how long it takes to go from file to file.
pub(super) struct Jumps<'a> {
    archive: &'a Path,
    size: u64,
    start: Instant,
    files: u32,
    passed: u64,
    read: bool,
}

impl<'a> Jumps<'a> {
    pub(super) fn start(archive: &'a Path) -> Self {
        Self {
            archive,
            size: archive.metadata().map_or(0, |m| m.len()),
            start: Instant::now(),
            files: 0,
            passed: 0,
            read: false,
        }
    }

    /// To be called after each file, with its size.
    pub(super) fn passed(&mut self, size: u64) {
        self.files += 1;
        self.passed += size;
        if self.read || self.files < TRIED {
            return;
        }
        let each = self.start.elapsed() / self.files;
        if is_reading_quicker(each, self.passed / u64::from(self.files), self.size) {
            self.read = true;
            read_through(self.archive);
        }
    }
}

/// Whether reading an archive is quicker than going through its files, which are `file` bytes
/// large and take `each` to get to.
fn is_reading_quicker(each: Duration, file: u64, archive: u64) -> bool {
    let files = archive as f64 / file.max(1) as f64;
    each >= JUMP
        && archive <= LARGEST
        && each.as_secs_f64() * files > archive as f64 / BYTES_A_SECOND
}

fn read_through(path: &Path) {
    let Ok(mut file) = File::open(path) else {
        return;
    };
    let mut part = vec![0; 1024 * 1024];
    while file.read(&mut part).is_ok_and(|read| read > 0) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_slow_jumps_over_small_files_are_worth_reading_all() {
        const MB: u64 = 1024 * 1024;
        let slow = Duration::from_millis(15);
        assert!(is_reading_quicker(slow, MB / 2, 25 * MB));
        assert!(!is_reading_quicker(slow, 8 * MB, 400 * MB));
        assert!(!is_reading_quicker(slow, MB / 2, 2000 * MB));
        let quick = Duration::from_micros(200);
        assert!(!is_reading_quicker(quick, MB / 2, 25 * MB));
    }
}
