//! Keeps threads from unpacking the same pages of an archive that can only be read from its start.

use std::ops::Range;
use std::sync::{Condvar, Mutex, PoisonError};

/// How many pages are unpacked together from archives that are read from the start each time.
pub(super) const READ_AHEAD: usize = 6;

/// Runs of pages that threads are unpacking right now, so that no other thread unpacks them too.
#[derive(Default)]
pub(super) struct Unpacking {
    runs: Mutex<Vec<Range<usize>>>,
    changed: Condvar,
}

/// A run being unpacked, until it is dropped.
pub(super) struct Run<'a> {
    of: &'a Unpacking,
    pages: Range<usize>,
}

impl Unpacking {
    /// Waits while another thread unpacks the page. Gives what `ready` finds then, or else notes
    /// that the caller unpacks a run of pages starting there.
    pub(super) fn wait_or_begin<T>(
        &self,
        page: usize,
        ready: impl Fn() -> Option<T>,
    ) -> Result<T, Run<'_>> {
        let mut runs = self.runs.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            // Looked up before the lock is given back: what a run left behind is not missed.
            if let Some(ready) = ready() {
                return Ok(ready);
            }
            if !runs.iter().any(|run| run.contains(&page)) {
                break;
            }
            runs = self
                .changed
                .wait(runs)
                .unwrap_or_else(PoisonError::into_inner);
        }
        let pages = page..page + READ_AHEAD;
        runs.push(pages.clone());
        Err(Run { of: self, pages })
    }
}

impl Drop for Run<'_> {
    fn drop(&mut self) {
        let mut runs = self.of.runs.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(at) = runs.iter().position(|run| *run == self.pages) {
            runs.swap_remove(at);
        }
        self.of.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Asks for each page on a thread of its own; returns how often something was unpacked.
    fn passes(pages: &[usize]) -> usize {
        let unpacking = Unpacking::default();
        let done = Mutex::new(Vec::new());
        let (passes, start) = (AtomicUsize::new(0), Barrier::new(pages.len()));
        std::thread::scope(|scope| {
            for &page in pages {
                let (unpacking, done, passes, start) = (&unpacking, &done, &passes, &start);
                scope.spawn(move || {
                    let ready = || done.lock().unwrap().contains(&page).then_some(());
                    start.wait();
                    let Err(run) = unpacking.wait_or_begin(page, ready) else {
                        return;
                    };
                    passes.fetch_add(1, Ordering::Relaxed);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    done.lock().unwrap().extend(run.pages.clone());
                });
            }
        });
        passes.into_inner()
    }

    #[test]
    fn a_page_on_its_way_is_not_unpacked_again() {
        assert_eq!(passes(&[7, 7, 7, 7]), 1);
        // Too far apart to come from one pass.
        assert_eq!(passes(&[0, 100]), 2);
    }

    #[test]
    fn after_a_failure_the_next_thread_tries() {
        let unpacking = Unpacking::default();
        let nothing = || None::<()>;
        for _ in 0..2 {
            assert!(unpacking.wait_or_begin(3, nothing).is_err());
        }
        assert!(unpacking.runs.lock().unwrap().is_empty());
    }
}
