//! Reading online through Aidoku sources: repositories the user adds list sources, a source is
//! a WebAssembly program that finds manga and their pages on one site, and chapters are saved as
//! CBZ files, so that everything else in Paneltrail works on them as on any comic.
//!
//! Paneltrail comes with no repository. Many sources lead to sites that publish comics without
//! the permission of those who made them, so which ones to add is left to the user.

mod answers;
mod bidi;
mod browse_tab;
mod covers;
mod downloads_tab;
pub mod error;
pub mod fetch;
#[cfg(test)]
mod fetch_failures;
mod filters;
pub mod follow;
mod following_tab;
mod health;
mod host;
mod queue;
pub mod repo;
mod search_tab;
pub mod source;
mod sources_tab;
#[cfg(test)]
mod testsite;
pub mod types;
mod worker;

use error::OnlineError;
use repo::Repo;
use serde::{Deserialize, Serialize};
use source::Source;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use types::{Chapter, Listing, Manga, MangaPageResult, SourceId};
use worker::{Checked, Done, Find, Job, spawn_worker};

type Settings = BTreeMap<String, serde_json::Value>;

/// Sources asked at the same time by the search of all sources.
const GLOBAL_AT_ONCE: usize = 4;
/// Titles shown for each source there.
const GLOBAL_SHOWN: usize = 8;

/// What is kept between runs, in `config/paneltrail_online.json`.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct OnlineConfig {
    repos: Vec<String>,
    /// Where chapters are saved; by default a folder in the data folder.
    folder: Option<PathBuf>,
    show_adult: bool,
    /// What the user changed in the settings of each source.
    settings: BTreeMap<SourceId, Settings>,
    /// The file when this window read or wrote it last, to tell its own changes from those of
    /// another window.
    #[serde(skip)]
    in_file: serde_json::Value,
}

impl OnlineConfig {
    fn path() -> PathBuf {
        crate::state::data_dir()
            .join("config")
            .join("paneltrail_online.json")
    }

    fn load() -> Self {
        let mut config: Self = crate::state::read_json(&Self::path());
        config.in_file = serde_json::to_value(&config).unwrap_or_default();
        config
    }

    /// Takes over what another window changed since this one looked.
    fn take_in(&mut self, file: &Self) {
        let value = |config: &Self| serde_json::to_value(config).unwrap_or_default();
        let mut merged = value(self);
        crate::merge::take_changes(&mut merged, &self.in_file, &value(file));
        if let Ok(merged) = serde_json::from_value(merged) {
            *self = merged;
        }
    }

    fn save(&mut self) {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if path.exists() {
            let file = crate::state::read_json(&path);
            // Not if it could not be read and was put aside.
            if path.exists() {
                self.take_in(&file);
            }
        }
        if let Ok(json) = serde_json::to_string_pretty(self)
            && crate::state::write_file(&path, &json)
        {
            self.in_file = serde_json::to_value(&*self).unwrap_or_default();
        }
    }

    fn folder(&self) -> PathBuf {
        self.folder
            .clone()
            .unwrap_or_else(|| crate::state::data_dir().join("Online"))
    }
}

/// What the health check of an installed source has come to.
enum Health {
    Running,
    Done(health::Report),
}

/// A source on this computer.
#[derive(Clone)]
struct Installed {
    folder: PathBuf,
    info: source::SourceInfo,
}

fn installed_sources() -> Vec<Installed> {
    let mut found: Vec<Installed> = std::fs::read_dir(repo::sources_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| repo::valid_id(&e.file_name().to_string_lossy()))
        .filter_map(|e| {
            let folder = e.path();
            let info = source::read_source_file(&folder).ok()?.info;
            Some(Installed { folder, info })
        })
        .collect();
    found.sort_by_key(|s| s.info.name.to_lowercase());
    found
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Browse,
    SearchAll,
    Following,
    Downloads,
    Sources,
    Repositories,
}

/// What the window asks of the rest of the program.
#[derive(Default)]
pub struct Outcome {
    /// A chapter to read.
    pub open: Option<PathBuf>,
    /// The folder chapters were saved in, to be put in the library.
    pub saved_into: Option<PathBuf>,
}

pub struct Online {
    pub open: bool,
    config: OnlineConfig,
    worker: Option<(Sender<Job>, Receiver<Done>)>,
    /// Saves chapters, so that browsing goes on meanwhile.
    saver: Option<(Sender<Job>, Receiver<Done>)>,
    /// Brings the chapter being read.
    streamer: Option<(Sender<Job>, Receiver<Done>)>,
    /// The chapters to save, one after another, on the saver.
    queue: queue::Queue,
    stream_stop: Arc<AtomicBool>,
    streaming: Option<String>,
    tab: Tab,
    repo_input: String,
    repos: Vec<(String, Result<Repo, OnlineError>)>,
    repos_loading: bool,
    source_filter: String,
    health: BTreeMap<SourceId, Health>,
    installed: Vec<Installed>,
    current: Option<SourceId>,
    listings: Vec<Listing>,
    following: follow::Following,
    checker: Option<Receiver<Checked>>,
    /// Series the running check has still to look at.
    checking: usize,
    /// When to see again whether a check is due, in seconds of the window's clock.
    next_look: f64,
    /// The followed series the reader is looking for in other sources, to move it there.
    migrating: Option<(SourceId, String)>,
    filters: filters::Filters,
    show_filters: bool,
    /// The listing shown, or none for the search.
    listing: Option<usize>,
    query: String,
    results: Vec<Manga>,
    page: i32,
    has_next: bool,
    turn: u64,
    finding: bool,
    picked: Option<Manga>,
    details_loading: bool,
    busy: Option<String>,
    note: Option<String>,
    covers: covers::Covers,
    global_query: String,
    global_turn: u64,
    /// What each source found, in the order of the sources; none while it looks.
    global: Vec<(SourceId, Option<Result<MangaPageResult, OnlineError>>)>,
    global_answers: Option<Receiver<Done>>,
    global_running: bool,
}

impl Default for Online {
    fn default() -> Self {
        Self {
            open: false,
            config: OnlineConfig::load(),
            worker: None,
            saver: None,
            streamer: None,
            queue: queue::Queue::default(),
            stream_stop: Arc::default(),
            streaming: None,
            tab: Tab::default(),
            repo_input: String::new(),
            repos: Vec::new(),
            repos_loading: false,
            source_filter: String::new(),
            health: BTreeMap::new(),
            installed: installed_sources(),
            current: None,
            listings: Vec::new(),
            following: follow::Following::load(),
            checker: None,
            checking: 0,
            next_look: 0.0,
            migrating: None,
            filters: filters::Filters::default(),
            show_filters: false,
            listing: None,
            query: String::new(),
            results: Vec::new(),
            page: 1,
            has_next: false,
            turn: 0,
            finding: false,
            picked: None,
            details_loading: false,
            busy: None,
            note: None,
            covers: covers::Covers::default(),
            global_query: String::new(),
            global_turn: 0,
            global: Vec::new(),
            global_answers: None,
            global_running: false,
        }
    }
}

impl Online {
    /// The child lock was closed: nothing more comes in, and no chapter opens by itself.
    pub fn lock_up(&mut self) {
        self.stream_stop.store(true, Ordering::Relaxed);
        self.queue.set_paused(true);
        self.queue.open_none();
    }

    fn send(&mut self, ctx: &egui::Context, job: Job) {
        let (jobs, _) = self.worker.get_or_insert_with(|| spawn_worker(ctx.clone()));
        let _ = jobs.send(job);
    }

    fn current_source(&self) -> Option<Installed> {
        let id = self.current.as_ref()?;
        self.installed.iter().find(|s| &s.info.id == id).cloned()
    }

    fn settings_of(&self, source: &Installed) -> Settings {
        let empty = Settings::new();
        let changed = self.config.settings.get(&source.info.id).unwrap_or(&empty);
        source::starting_settings(&source.folder, &source.info, changed)
    }

    /// Opens a source: asks for its listings and shows the first one.
    fn choose_source(&mut self, ctx: &egui::Context, id: SourceId) {
        self.current = Some(id);
        self.listings.clear();
        self.filters = filters::Filters::default();
        self.listing = None;
        self.results.clear();
        self.picked = None;
        self.note = None;
        if let Some(source) = self.current_source() {
            let settings = self.settings_of(&source);
            self.send(ctx, Job::Listings { source, settings });
            self.find(ctx, 1);
        }
    }

    fn find(&mut self, ctx: &egui::Context, page: i32) {
        let Some(source) = self.current_source() else {
            return;
        };
        let find = match self.listing.and_then(|i| self.listings.get(i)) {
            Some(listing) => Find::Listing(listing.clone()),
            None => Find::Search(self.query.trim().to_string(), self.filters.values()),
        };
        if page == 1 {
            self.results.clear();
            self.picked = None;
        }
        self.turn += 1;
        self.finding = true;
        let settings = self.settings_of(&source);
        self.send(
            ctx,
            Job::Find {
                source,
                settings,
                find,
                page,
                turn: self.turn,
            },
        );
    }

    fn pick(&mut self, ctx: &egui::Context, manga: Manga) {
        let Some(source) = self.current_source() else {
            return;
        };
        self.picked = Some(manga.clone());
        self.details_loading = true;
        let settings = self.settings_of(&source);
        self.send(
            ctx,
            Job::Details {
                source,
                settings,
                manga,
            },
        );
    }

    /// Puts chapters of the shown series last in the queue of downloads.
    fn save(&mut self, ctx: &egui::Context, chapters: Vec<Chapter>, open: bool) {
        let (Some(source), Some(manga)) = (self.current_source(), self.picked.clone()) else {
            return;
        };
        let mut added = 0;
        for (index, chapter) in chapters.iter().enumerate() {
            let first = open && index == 0;
            if self.queue.add(&source.info.id, &manga, chapter, first) {
                added += 1;
            }
        }
        self.note = Some(match added {
            0 => "Those chapters are in the queue already.".to_string(),
            1 => "1 chapter added to Downloads.".to_string(),
            n => format!("{n} chapters added to Downloads."),
        });
        self.start_next_download(ctx);
    }

    /// Sends the next chapter of the queue to the saver, if it is free and the queue is not paused.
    fn start_next_download(&mut self, ctx: &egui::Context) {
        let Some(item) = self.queue.start_next(std::time::Instant::now()) else {
            return;
        };
        let (id, source_id) = (item.id, item.source.clone());
        let (manga, chapter) = (item.manga.clone(), item.chapter.clone());
        let Some(source) = self
            .installed
            .iter()
            .find(|s| s.info.id == source_id)
            .cloned()
        else {
            let why = format!("The source {source_id:?} is not installed");
            self.queue.finish(id, Err(why));
            return self.start_next_download(ctx);
        };
        let settings = self.settings_of(&source);
        let folder = self.config.folder();
        let (jobs, _) = self.saver.get_or_insert_with(|| spawn_worker(ctx.clone()));
        let _ = jobs.send(Job::Save {
            id,
            source,
            settings,
            manga,
            chapter,
            folder,
        });
    }

    /// Opens a chapter at once and brings its pages while it is read; the chapter read before
    /// stops coming.
    fn read(&mut self, ctx: &egui::Context, chapter: Chapter) {
        let (Some(source), Some(manga)) = (self.current_source(), self.picked.clone()) else {
            return;
        };
        self.stream_stop.store(true, Ordering::Relaxed);
        self.stream_stop = Arc::default();
        let settings = self.settings_of(&source);
        self.streaming = Some(format!("Opening {}…", chapter.label()));
        self.note = None;
        let folder = self.config.folder();
        let stop = self.stream_stop.clone();
        let (jobs, _) = self
            .streamer
            .get_or_insert_with(|| spawn_worker(ctx.clone()));
        let _ = jobs.send(Job::Stream {
            source,
            settings,
            manga,
            chapter,
            folder,
            stop,
        });
    }

    /// Asks every installed source at once, a few at a time, each on a thread of its own.
    fn search_all(&mut self, ctx: &egui::Context) {
        let query = self.global_query.trim().to_string();
        if query.is_empty() || self.installed.is_empty() {
            return;
        }
        self.global_turn += 1;
        let turn = self.global_turn;
        let sources: Vec<(Installed, Settings)> = self
            .installed
            .iter()
            .map(|s| (s.clone(), self.settings_of(s)))
            .collect();
        self.global = sources
            .iter()
            .map(|(s, _)| (s.info.id.clone(), None))
            .collect();
        self.global_running = true;
        let (sender, answers) = channel();
        self.global_answers = Some(answers);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            use std::sync::atomic::{AtomicUsize, Ordering};
            let next = AtomicUsize::new(0);
            std::thread::scope(|scope| {
                for _ in 0..GLOBAL_AT_ONCE.min(sources.len()) {
                    let (next, sources, sender, ctx, query) =
                        (&next, &sources, sender.clone(), &ctx, &query);
                    scope.spawn(move || {
                        while let Some((source, settings)) =
                            sources.get(next.fetch_add(1, Ordering::Relaxed))
                        {
                            let result = Source::load(&source.folder, settings)
                                .and_then(|mut s| s.search(query, 1, &[]));
                            let _ = sender.send(Done::FoundIn {
                                turn,
                                id: source.info.id.clone(),
                                result,
                            });
                            ctx.request_repaint();
                        }
                    });
                }
            });
            let _ = sender.send(Done::SearchedAll(turn));
            ctx.request_repaint();
        });
    }

    /// Shows a title found by the search of all sources in its own source.
    fn open_found(&mut self, ctx: &egui::Context, id: SourceId, manga: Manga) {
        let entries = self
            .global
            .iter()
            .find(|(source, _)| *source == id)
            .and_then(|(_, r)| r.as_ref()?.as_ref().ok())
            .map(|found| (found.entries.clone(), found.has_next_page));
        let query = self.global_query.trim().to_string();
        self.show_in_source(ctx, id, manga, entries, query);
    }

    /// Shows a series in Browse, in its source, with these results beside it.
    fn show_in_source(
        &mut self,
        ctx: &egui::Context,
        id: SourceId,
        manga: Manga,
        entries: Option<(Vec<Manga>, bool)>,
        query: String,
    ) {
        self.tab = Tab::Browse;
        self.current = Some(id);
        self.listings.clear();
        self.filters = filters::Filters::default();
        self.listing = None;
        self.query = query;
        self.turn += 1;
        self.finding = false;
        self.page = 1;
        let (results, has_next) = entries.unwrap_or_default();
        self.results = results;
        self.has_next = has_next;
        self.note = None;
        if let Some(source) = self.current_source() {
            let settings = self.settings_of(&source);
            self.send(ctx, Job::Listings { source, settings });
        }
        self.pick(ctx, manga);
    }

    pub fn show_window(&mut self, ctx: &egui::Context) -> Outcome {
        let mut outcome = Outcome::default();
        self.take_answers(ctx, &mut outcome);
        self.look_for_updates(ctx);
        self.covers.take_answers(ctx);
        if !self.open {
            return outcome;
        }
        let mut open = self.open;
        let mut crossed = false;
        egui::Window::new("Online")
            // Below the toolbar, which it would hide.
            .default_pos([24.0, 64.0])
            .constrain_to(crate::theme::room(ctx))
            .collapsible(false)
            .open(&mut open)
            .resizable(true)
            .default_size([720.0, 520.0])
            .show(ctx, |ui| {
                crossed = crate::theme::wide_cross(ui);
                ui.horizontal(|ui| {
                    for (tab, name) in [
                        (Tab::Browse, "Browse"),
                        (Tab::SearchAll, "Search all"),
                        (Tab::Following, "Following"),
                        (Tab::Downloads, "Downloads"),
                        (Tab::Sources, "Sources"),
                        (Tab::Repositories, "Repositories"),
                    ] {
                        let new = follow::new_chapters();
                        let name = match tab {
                            Tab::Following if new > 0 => format!("{name} ({new} new)"),
                            Tab::Downloads if self.queue.active() > 0 => {
                                format!("{name} ({})", self.queue.active())
                            }
                            _ => name.to_string(),
                        };
                        if ui.selectable_label(self.tab == tab, name).clicked() {
                            self.tab = tab;
                            // Another series is looked for from now on.
                            self.migrating = None;
                        }
                    }
                });
                if let Some(busy) = &self.busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(busy);
                    });
                }
                if let Some(streaming) = &self.streaming {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(streaming);
                    });
                }
                if let Some(note) = &self.note {
                    ui.label(egui::RichText::new(note).weak());
                }
                ui.separator();
                match self.tab {
                    Tab::Browse => self.draw_browse(ui, ctx),
                    Tab::SearchAll => self.draw_search_all(ui, ctx),
                    Tab::Following => self.draw_following(ui, ctx),
                    Tab::Downloads => self.draw_downloads(ui),
                    Tab::Sources => self.draw_sources(ui, ctx),
                    Tab::Repositories => self.draw_repos(ui, ctx),
                }
            });
        self.open = open && !crossed;
        outcome
    }
}
