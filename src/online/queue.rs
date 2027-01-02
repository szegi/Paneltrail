//! The chapters waiting to be saved, being saved, saved or failed. One is saved at a time, in the
//! order they were asked for, and the queue can be paused between two chapters.

use super::fetch::Progress;
use super::types::{Chapter, Manga, SourceId};
use std::path::PathBuf;
use std::time::Instant;

pub enum State {
    Waiting,
    Running { progress: Progress, since: Instant },
    Done { path: PathBuf, bytes: u64 },
    Failed(String),
}

pub struct Item {
    pub id: u64,
    pub source: SourceId,
    pub manga: Manga,
    pub chapter: Chapter,
    /// Open the chapter when it is saved.
    pub open: bool,
    pub state: State,
}

impl Item {
    /// How much of the chapter is in, from 0 to 1.
    pub fn fraction(&self) -> f32 {
        match &self.state {
            State::Waiting | State::Failed(_) => 0.0,
            State::Running { progress, .. } => progress.pages as f32 / progress.total.max(1) as f32,
            State::Done { .. } => 1.0,
        }
    }

    fn is_same(&self, source: &SourceId, manga: &Manga, chapter: &Chapter) -> bool {
        self.source == *source && self.manga.key == manga.key && self.chapter.key == chapter.key
    }

    fn is_active(&self) -> bool {
        matches!(self.state, State::Waiting | State::Running { .. })
    }
}

#[derive(Default)]
pub struct Queue {
    items: Vec<Item>,
    paused: bool,
    last_id: u64,
}

impl Queue {
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Chapters asked for to be read are only saved.
    pub fn open_none(&mut self) {
        for item in &mut self.items {
            item.open = false;
        }
    }

    /// Chapters waiting or being saved.
    pub fn active(&self) -> usize {
        self.items.iter().filter(|i| i.is_active()).count()
    }

    pub fn failed(&self) -> usize {
        self.items
            .iter()
            .filter(|i| matches!(i.state, State::Failed(_)))
            .count()
    }

    /// Whether this chapter is already waiting or being saved.
    pub fn holds(&self, source: &SourceId, manga: &Manga, chapter: &Chapter) -> bool {
        self.items
            .iter()
            .any(|i| i.is_active() && i.is_same(source, manga, chapter))
    }

    /// Puts a chapter last in line; false if it is in line already.
    pub fn add(&mut self, source: &SourceId, manga: &Manga, chapter: &Chapter, open: bool) -> bool {
        if self.holds(source, manga, chapter) {
            return false;
        }
        // Only the series itself is kept, not its list of chapters.
        let manga = Manga {
            chapters: None,
            ..manga.clone()
        };
        self.last_id += 1;
        self.items.push(Item {
            id: self.last_id,
            source: source.clone(),
            manga,
            chapter: chapter.clone(),
            open,
            state: State::Waiting,
        });
        true
    }

    /// Starts the first chapter in line, unless paused or one is being saved already.
    pub fn start_next(&mut self, now: Instant) -> Option<&Item> {
        let running = self
            .items
            .iter()
            .any(|i| matches!(i.state, State::Running { .. }));
        if self.paused || running {
            return None;
        }
        let item = self
            .items
            .iter_mut()
            .find(|i| matches!(i.state, State::Waiting))?;
        item.state = State::Running {
            progress: Progress::default(),
            since: now,
        };
        Some(item)
    }

    pub fn progress(&mut self, id: u64, now: Progress) {
        if let Some(Item {
            state: State::Running { progress, .. },
            ..
        }) = self.items.iter_mut().find(|i| i.id == id)
        {
            *progress = now;
        }
    }

    pub fn finish(&mut self, id: u64, result: Result<(PathBuf, u64), String>) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.state = match result {
                Ok((path, bytes)) => State::Done { path, bytes },
                Err(why) => State::Failed(why),
            };
        }
    }

    /// Puts a failed chapter last in line again.
    pub fn retry(&mut self, id: u64) {
        if let Some(index) = self.items.iter().position(|i| i.id == id)
            && matches!(self.items[index].state, State::Failed(_))
        {
            let mut item = self.items.remove(index);
            item.state = State::Waiting;
            self.items.push(item);
        }
    }

    pub fn retry_failed(&mut self) {
        let failed: Vec<u64> = self
            .items
            .iter()
            .filter(|i| matches!(i.state, State::Failed(_)))
            .map(|i| i.id)
            .collect();
        for id in failed {
            self.retry(id);
        }
    }

    /// Takes a chapter out of line. The one being saved cannot be stopped.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items
            .retain(|i| i.id != id || matches!(i.state, State::Running { .. }));
        self.items.len() != before
    }

    /// Forgets the chapters that are saved.
    pub fn clear_done(&mut self) {
        self.items
            .retain(|i| !matches!(i.state, State::Done { .. }));
    }

    /// How fast the chapter being saved comes in, in bytes a second.
    pub fn bytes_per_second(&self, now: Instant) -> Option<f64> {
        self.items.iter().find_map(|i| match &i.state {
            State::Running { progress, since } => {
                let seconds = now.saturating_duration_since(*since).as_secs_f64();
                (seconds > 0.5 && progress.bytes > 0).then(|| progress.bytes as f64 / seconds)
            }
            _ => None,
        })
    }
}

/// A size such as "850 KB" or "12.4 MB".
pub fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < KB * KB {
        format!("{:.0} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.2} GB", b / (KB * KB * KB))
    }
}

#[cfg(test)]
#[path = "queue_tests.rs"]
mod tests;
