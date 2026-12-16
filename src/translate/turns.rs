//! Lets the pages on screen go first. The offline models work on one page at a time, so a page
//! being translated in advance, or one the reader has already left, pauses between balloons
//! while a page on screen is being translated.

use crate::analysis::Generation;
use std::sync::{Condvar, Mutex, MutexGuard};

/// Comic (as the app's generation number) and page.
type Key = (Generation, usize);

#[derive(Default)]
struct State {
    visible: Vec<Key>,
    running: Vec<Key>,
}

impl State {
    fn must_wait(&self, key: Key) -> bool {
        !self.visible.contains(&key) && self.running.iter().any(|k| self.visible.contains(k))
    }
}

static STATE: Mutex<State> = Mutex::new(State {
    visible: Vec::new(),
    running: Vec::new(),
});
static CHANGED: Condvar = Condvar::new();

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Tells which pages are on screen now.
pub fn show(generation: Generation, pages: &[usize]) {
    let mut state = state();
    let same = state.visible.len() == pages.len()
        && state
            .visible
            .iter()
            .zip(pages)
            .all(|(key, &page)| *key == (generation, page));
    if !same {
        state.visible = pages.iter().map(|&page| (generation, page)).collect();
        CHANGED.notify_all();
    }
}

/// One page's place in the queue, held for as long as it is being translated.
/// The default one belongs to no page and never waits.
#[derive(Default)]
pub struct Turn(Option<Key>);

impl Turn {
    pub fn new(generation: Generation, page: usize) -> Self {
        let key = (generation, page);
        state().running.push(key);
        Self(Some(key))
    }

    /// Whether a page on screen needs the models more than this one. Release them, then [`wait`].
    ///
    /// [`wait`]: Self::wait
    #[cfg(feature = "onnx")]
    pub fn must_wait(&self) -> bool {
        self.0.is_some_and(|key| state().must_wait(key))
    }

    /// Returns once no page on screen is waiting for its translation, or this one is on screen.
    /// Never call it while holding a model.
    pub fn wait(&self) {
        let Some(key) = self.0 else {
            return;
        };
        let mut state = state();
        while state.must_wait(key) {
            state = CHANGED.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let Some(key) = self.0 else {
            return;
        };
        let mut state = state();
        if let Some(i) = state.running.iter().position(|k| *k == key) {
            state.running.swap_remove(i);
        }
        CHANGED.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_hidden_pages_wait_for_visible_ones() {
        let before = Generation::default();
        let now = before.next();
        let mut state = State {
            visible: vec![(now, 4)],
            running: vec![(now, 3), (now, 5)],
        };
        // Nothing on screen is being translated.
        assert!(!state.must_wait((now, 3)));
        state.running.push((now, 4));
        assert!(state.must_wait((now, 3)));
        assert!(state.must_wait((now, 5)));
        assert!(!state.must_wait((now, 4)));
        // Page 4 of the comic that was open before is not the one on screen.
        assert!(state.must_wait((before, 4)));
        // The reader moves on: the page just left gives way to the new one.
        state.visible = vec![(now, 5)];
        assert!(state.must_wait((now, 4)));
        assert!(!state.must_wait((now, 5)));
    }
}
