//! Reading online through Aidoku sources: repositories the user adds list sources, a source is
//! a WebAssembly program that finds manga and their pages on one site, and chapters are saved as
//! CBZ files, so that everything else in Paneltrail works on them as on any comic.
//!
//! Paneltrail comes with no repository. Many sources lead to sites that publish comics without
//! the permission of those who made them, so which ones to add is left to the user.

mod bidi;
mod browse_tab;
mod covers;
pub mod fetch;
mod filters;
pub mod follow;
mod host;
pub mod repo;
pub mod source;
mod sources_tab;
pub mod types;
mod worker;

use repo::Repo;
use serde::{Deserialize, Serialize};
use source::Source;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use types::{Chapter, Listing, Manga, MangaPageResult};
use worker::{Checked, Done, Find, Job, spawn_checker, spawn_worker};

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
    settings: BTreeMap<String, Settings>,
}

impl OnlineConfig {
    fn path() -> PathBuf {
        crate::state::data_dir()
            .join("config")
            .join("paneltrail_online.json")
    }

    fn load() -> Self {
        crate::state::read_json(&Self::path())
    }

    fn save(&self) {
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            crate::state::write_file(&path, &json);
        }
    }

    fn folder(&self) -> PathBuf {
        self.folder
            .clone()
            .unwrap_or_else(|| crate::state::data_dir().join("Online"))
    }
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
    stream_stop: Arc<AtomicBool>,
    streaming: Option<String>,
    tab: Tab,
    repo_input: String,
    repos: Vec<(String, Result<Repo, String>)>,
    repos_loading: bool,
    source_filter: String,
    installed: Vec<Installed>,
    current: Option<String>,
    listings: Vec<Listing>,
    following: follow::Following,
    checker: Option<Receiver<Checked>>,
    /// Series the running check has still to look at.
    checking: usize,
    /// When to see again whether a check is due, in seconds of the window's clock.
    next_look: f64,
    /// The followed series the reader is looking for in other sources, to move it there.
    migrating: Option<usize>,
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
    global: Vec<(String, Option<Result<MangaPageResult, String>>)>,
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
            stream_stop: Arc::default(),
            streaming: None,
            tab: Tab::default(),
            repo_input: String::new(),
            repos: Vec::new(),
            repos_loading: false,
            source_filter: String::new(),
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
    fn choose_source(&mut self, ctx: &egui::Context, id: String) {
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

    fn save(&mut self, ctx: &egui::Context, chapters: Vec<Chapter>, open: bool) {
        let (Some(source), Some(manga)) = (self.current_source(), self.picked.clone()) else {
            return;
        };
        let settings = self.settings_of(&source);
        self.busy = Some(format!("Saving {} chapter(s)…", chapters.len()));
        self.note = None;
        let folder = self.config.folder();
        let (jobs, _) = self.saver.get_or_insert_with(|| spawn_worker(ctx.clone()));
        let _ = jobs.send(Job::Save {
            source,
            settings,
            manga,
            chapters,
            folder,
            open,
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
    fn open_found(&mut self, ctx: &egui::Context, id: String, manga: Manga) {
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
        id: String,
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

    fn take_answers(&mut self, outcome: &mut Outcome) {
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
                            Err(e) => self.note = Some(e),
                        }
                    }
                }
                Done::Found { turn, page, result } => {
                    if turn != self.turn {
                        continue;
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
                            self.note = Some(e);
                        }
                    }
                }
                Done::Details(key, result) => {
                    if self.picked.as_ref().is_some_and(|m| m.key == key) {
                        self.details_loading = false;
                        match *result {
                            Ok(manga) => {
                                if let Some(id) = &self.current {
                                    self.following.seen(id, &manga);
                                }
                                self.picked = Some(manga);
                            }
                            Err(e) => self.note = Some(e),
                        }
                    }
                }
                Done::Progress(text) => self.busy = Some(text),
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
                Done::Streamed(result) => {
                    self.streaming = None;
                    match result {
                        Ok(path) => {
                            outcome.saved_into = Some(self.config.folder());
                            self.note = Some(format!("Saved {}", path.display()));
                        }
                        Err(e) if e.ends_with("Stopped") => {}
                        Err(e) => self.note = Some(format!("Cannot read {e}")),
                    }
                }
                Done::Saved { result, open, left } => {
                    if left == 0 {
                        self.busy = None;
                    }
                    match result {
                        Ok(path) => {
                            outcome.saved_into = Some(self.config.folder());
                            self.note = Some(format!("Saved {}", path.display()));
                            if open {
                                outcome.open = Some(path);
                            }
                        }
                        Err(e) => {
                            self.busy = None;
                            self.note = Some(format!("Cannot save {e}"));
                        }
                    }
                }
            }
        }
    }

    pub fn show_window(&mut self, ctx: &egui::Context) -> Outcome {
        let mut outcome = Outcome::default();
        self.take_answers(&mut outcome);
        self.look_for_updates(ctx);
        self.covers.take_answers(ctx);
        if !self.open {
            return outcome;
        }
        let mut open = self.open;
        egui::Window::new("Online")
            // Below the toolbar, which it would hide.
            .default_pos([24.0, 64.0])
            .open(&mut open)
            .resizable(true)
            .default_size([720.0, 520.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (tab, name) in [
                        (Tab::Browse, "Browse"),
                        (Tab::SearchAll, "Search all"),
                        (Tab::Following, "Following"),
                        (Tab::Sources, "Sources"),
                        (Tab::Repositories, "Repositories"),
                    ] {
                        let new = follow::new_chapters();
                        let name = if tab == Tab::Following && new > 0 {
                            format!("{name} ({new} new)")
                        } else {
                            name.to_string()
                        };
                        if ui.selectable_label(self.tab == tab, name).clicked() {
                            self.tab = tab;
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
                    Tab::Sources => self.draw_sources(ui, ctx),
                    Tab::Repositories => self.draw_repos(ui, ctx),
                }
            });
        self.open = open;
        outcome
    }

    /// Starts a check for new chapters when one is due, and takes in what it found.
    fn look_for_updates(&mut self, ctx: &egui::Context) {
        if let Some(answers) = &self.checker {
            let found: Vec<Checked> = answers.try_iter().collect();
            for (source, key, result) in found {
                self.checking = self.checking.saturating_sub(1);
                self.following.checked(&source, &key, result);
            }
            if self.checking == 0 {
                self.checker = None;
            }
        }
        let time = ctx.input(|i| i.time);
        if self.checker.is_some() || time < self.next_look {
            return;
        }
        self.next_look = time + 600.0;
        if !self.following.items.is_empty()
            && follow::now() - self.following.last_check >= follow::CHECK_EVERY_SECONDS
        {
            self.check_now(ctx);
        }
    }

    fn check_now(&mut self, ctx: &egui::Context) {
        if self.checker.is_some() {
            return;
        }
        let series: Vec<(Installed, Settings, Manga)> = self
            .following
            .items
            .iter()
            .filter_map(|f| {
                let source = self
                    .installed
                    .iter()
                    .find(|s| s.info.id == f.source)?
                    .clone();
                let settings = self.settings_of(&source);
                Some((source, settings, f.manga.clone()))
            })
            .collect();
        self.following.last_check = follow::now();
        self.following.save();
        if series.is_empty() {
            return;
        }
        self.checking = series.len();
        self.checker = Some(spawn_checker(ctx.clone(), series));
    }

    fn draw_following(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            if self.checker.is_some() {
                ui.spinner();
                ui.label(format!(
                    "Looking for new chapters, {} to go…",
                    self.checking
                ));
            } else if ui
                .add_enabled(
                    !self.following.items.is_empty(),
                    egui::Button::new("Check now"),
                )
                .clicked()
            {
                self.check_now(ctx);
            }
            if self.following.last_check > 0 {
                let minutes = (follow::now() - self.following.last_check).max(0) / 60;
                let ago = match minutes {
                    0 => "just now".to_string(),
                    1..=59 => format!("{minutes} min ago"),
                    _ => format!("{} h ago", minutes / 60),
                };
                ui.label(
                    egui::RichText::new(format!("Last checked {ago}; again every 6 hours.")).weak(),
                );
            }
        });
        ui.separator();
        if self.following.items.is_empty() {
            ui.label(
                egui::RichText::new(
                    "Open a series in Browse and press Follow to hear of its new chapters.",
                )
                .weak(),
            );
            return;
        }
        let mut open = None;
        let mut unfollow = None;
        let mut elsewhere = None;
        egui::ScrollArea::vertical()
            .id_salt("online_following")
            .show(ui, |ui| {
                for (index, followed) in self.following.items.iter().enumerate() {
                    let installed = self.installed.iter().find(|s| s.info.id == followed.source);
                    ui.horizontal(|ui| {
                        let headers = installed
                            .map(|s| source::plain_request(&s.info, "").headers)
                            .unwrap_or_default();
                        self.covers.show(
                            ui,
                            ctx,
                            followed.manga.cover.as_deref(),
                            &headers,
                            egui::vec2(36.0, 52.0),
                        );
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(bidi::text(
                                    ui,
                                    &followed.manga.title,
                                    egui::TextStyle::Body,
                                    ui.visuals().strong_text_color(),
                                ));
                                if followed.new > 0 {
                                    ui.label(
                                        egui::RichText::new(format!("{} new", followed.new))
                                            .color(ui.visuals().warn_fg_color)
                                            .strong(),
                                    );
                                }
                            });
                            let mut about = followed.source_name.clone();
                            if let Some(latest) = followed.latest {
                                about.push_str(&format!(
                                    " · seen up to Ch. {}",
                                    types::number(latest)
                                ));
                            }
                            if installed.is_none() {
                                about.push_str(" · source not installed");
                            }
                            ui.label(egui::RichText::new(about).weak());
                            if let Some(error) = &followed.error {
                                ui.colored_label(ui.visuals().error_fg_color, error);
                            }
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(installed.is_some(), egui::Button::new("Open"))
                                    .clicked()
                                {
                                    open = Some(index);
                                }
                                if ui
                                    .button("Find elsewhere")
                                    .on_hover_text(
                                        "Search every source for this title, to move the \
                                         series to one that works better",
                                    )
                                    .clicked()
                                {
                                    elsewhere = Some(index);
                                }
                                if ui.button("Unfollow").clicked() {
                                    unfollow = Some(index);
                                }
                            });
                        });
                    });
                    ui.add_space(4.0);
                }
            });
        if let Some(index) = open
            && let Some(followed) = self.following.items.get(index).cloned()
        {
            self.show_in_source(
                ctx,
                followed.source.clone(),
                followed.manga.clone(),
                None,
                String::new(),
            );
        }
        if let Some(index) = elsewhere
            && let Some(followed) = self.following.items.get(index)
        {
            self.migrating = Some(index);
            self.global_query = followed
                .manga
                .title
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            self.tab = Tab::SearchAll;
            self.search_all(ctx);
        }
        if let Some(index) = unfollow {
            self.following.unfollow(index);
            self.migrating = None;
        }
    }

    fn draw_search_all(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.installed.is_empty() {
            ui.label("Install a source first, from the Sources tab.");
            return;
        }
        let mut go = false;
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.global_query)
                    .hint_text("A title, in every installed source")
                    .desired_width(320.0),
            );
            go |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            go |= ui.button("Search all").clicked();
            if self.global_running {
                ui.spinner();
                let done = self.global.iter().filter(|(_, r)| r.is_some()).count();
                ui.label(format!("{done} of {} sources", self.global.len()));
            }
        });
        if go {
            self.search_all(ctx);
        }
        ui.separator();
        let mut open = None;
        egui::ScrollArea::vertical()
            .id_salt("online_search_all")
            .show(ui, |ui| {
                // Sources that found something first, then the rest.
                let mut order: Vec<usize> = (0..self.global.len()).collect();
                order.sort_by_key(|&i| match &self.global[i].1 {
                    Some(Ok(found)) if !found.entries.is_empty() => 0,
                    None => 1,
                    _ => 2,
                });
                for index in order {
                    let (id, result) = &self.global[index];
                    let Some(source) = self.installed.iter().find(|s| &s.info.id == id) else {
                        continue;
                    };
                    let headers = source::plain_request(&source.info, "").headers;
                    let languages = source.info.languages.iter().take(3).cloned();
                    let languages: Vec<String> = languages.collect();
                    ui.horizontal(|ui| {
                        ui.strong(&source.info.name);
                        ui.label(egui::RichText::new(languages.join(", ")).weak());
                        match result {
                            None => {
                                ui.spinner();
                            }
                            Some(Ok(found)) => {
                                let more = if found.has_next_page { "+" } else { "" };
                                ui.label(format!("{}{more} found", found.entries.len()));
                            }
                            Some(Err(e)) => {
                                ui.label(egui::RichText::new(e).weak());
                            }
                        }
                    });
                    if let Some(Ok(found)) = result {
                        ui.horizontal_wrapped(|ui| {
                            for manga in found.entries.iter().take(GLOBAL_SHOWN) {
                                let clicked = ui
                                    .vertical(|ui| {
                                        ui.set_width(84.0);
                                        let cover = self.covers.show(
                                            ui,
                                            ctx,
                                            manga.cover.as_deref(),
                                            &headers,
                                            egui::vec2(84.0, 120.0),
                                        );
                                        let title = ui.add(
                                            egui::Label::new(bidi::text(
                                                ui,
                                                &manga.title,
                                                egui::TextStyle::Small,
                                                ui.visuals().text_color(),
                                            ))
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        );
                                        cover.clicked() || title.clicked()
                                    })
                                    .inner;
                                if clicked {
                                    open = Some((id.clone(), manga.clone()));
                                }
                            }
                        });
                    }
                    ui.add_space(8.0);
                }
            });
        if let Some((id, manga)) = open {
            self.open_found(ctx, id, manga);
        }
    }

    /// The language a source with several shows its manga in.
    fn draw_language(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(source) = self.current_source() else {
            return;
        };
        let Some(key) = source.info.language_key() else {
            return;
        };
        let settings = self.settings_of(&source);
        let now = match settings.get(key) {
            Some(serde_json::Value::String(one)) => one.clone(),
            Some(serde_json::Value::Array(many)) => many
                .first()
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            _ => String::new(),
        };
        let mut picked = None;
        egui::ComboBox::from_id_salt("online_language")
            .selected_text(&now)
            .show_ui(ui, |ui| {
                for language in &source.info.languages {
                    if ui.selectable_label(*language == now, language).clicked() {
                        picked = Some(language.clone());
                    }
                }
            });
        if let Some(language) = picked
            && language != now
        {
            let value = if key == "language" {
                serde_json::Value::String(language)
            } else {
                serde_json::json!([language])
            };
            self.config
                .settings
                .entry(source.info.id.clone())
                .or_default()
                .insert(key.to_string(), value);
            self.config.save();
            let id = source.info.id.clone();
            self.choose_source(ctx, id);
        }
    }
}
