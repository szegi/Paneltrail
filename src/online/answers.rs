//! Taking in what the worker answers: found titles, details, saved and streamed chapters.

use super::error::OnlineError;
use super::filters;
use super::types::{Manga, MangaPageResult};
use super::worker::Done;
use super::{Health, Online, Outcome, installed_sources};
use std::path::PathBuf;

impl Online {
    pub(super) fn take_answers(&mut self, ctx: &egui::Context, outcome: &mut Outcome) {
        let mut answers: Vec<Done> = Vec::new();
        for (_, done) in [&self.worker, &self.saver, &self.streamer]
            .into_iter()
            .flatten()
        {
            answers.extend(done.try_iter());
        }
        if let Some(done) = &self.global_answers {
            answers.extend(done.try_iter());
        }
        for answer in answers {
            self.take_answer(answer, outcome);
        }
        self.start_next_download(ctx);
    }

    fn take_answer(&mut self, answer: Done, outcome: &mut Outcome) {
        match answer {
            Done::Repos(repos) => {
                self.repos = repos;
                self.repos_loading = false;
            }
            Done::Installed(result) => {
                self.busy = None;
                self.installed = installed_sources();
                self.note = Some(match result {
                    Ok(name) => format!("{name} is installed."),
                    Err(e) => format!("Cannot install: {e}"),
                });
            }
            Done::Listings(id, result) => {
                if self.current.as_ref() == Some(&id) {
                    match result {
                        Ok((listings, filters)) => {
                            self.listings = listings;
                            self.filters = filters::Filters::new(filters);
                        }
                        Err(e) => self.note = Some(e.to_string()),
                    }
                }
            }
            Done::Found { turn, page, result } => self.found(turn, page, result),
            Done::Details(key, result) => self.details_arrived(&key, *result),
            Done::Checked(id, report) => {
                self.health.insert(id, Health::Done(report));
            }
            Done::Progress(id, progress) => self.queue.progress(id, progress),
            Done::FoundIn { turn, id, result } => {
                if turn == self.global_turn
                    && let Some(slot) = self.global.iter_mut().find(|(s, _)| *s == id)
                {
                    slot.1 = Some(result);
                }
            }
            Done::SearchedAll(turn) => {
                if turn == self.global_turn {
                    self.global_running = false;
                }
            }
            Done::StreamReady(path) => outcome.open = Some(path),
            Done::StreamProgress(text) => self.streaming = Some(text),
            Done::Streamed(result) => self.streamed(result, outcome),
            Done::Saved { id, result } => self.saved(id, result, outcome),
        }
    }

    fn found(&mut self, turn: u64, page: i32, result: Result<MangaPageResult, OnlineError>) {
        if turn != self.turn {
            return;
        }
        self.finding = false;
        match result {
            Ok(found) => {
                self.page = page;
                self.has_next = found.has_next_page;
                self.results.extend(found.entries);
            }
            Err(e) => {
                self.has_next = false;
                self.note = Some(e.to_string());
            }
        }
    }

    fn details_arrived(&mut self, key: &str, result: Result<Manga, OnlineError>) {
        if self.picked.as_ref().is_some_and(|m| m.key == key) {
            self.details_loading = false;
            match result {
                Ok(manga) => {
                    if let Some(id) = &self.current {
                        self.following.seen(id, &manga);
                    }
                    self.picked = Some(manga);
                }
                Err(e) => self.note = Some(e.to_string()),
            }
        }
    }

    fn streamed(&mut self, result: Result<Option<PathBuf>, OnlineError>, outcome: &mut Outcome) {
        self.streaming = None;
        match result {
            Ok(Some(path)) => {
                outcome.saved_into = Some(self.config.folder());
                self.note = Some(format!("Saved {}", path.display()));
            }
            // Stopped by the reader.
            Ok(None) => {}
            Err(e) => self.note = Some(format!("Cannot read {e}")),
        }
    }

    fn saved(
        &mut self,
        id: u64,
        result: Result<(PathBuf, u64), OnlineError>,
        outcome: &mut Outcome,
    ) {
        let open = self.queue.items().iter().any(|i| i.id == id && i.open);
        match &result {
            Ok((path, _)) => {
                outcome.saved_into = Some(self.config.folder());
                self.note = Some(format!("Saved {}", path.display()));
                if open {
                    outcome.open = Some(path.clone());
                }
            }
            Err(e) => self.note = Some(format!("Cannot save {e}")),
        }
        self.queue.finish(id, result.map_err(|e| e.to_string()));
    }
}
