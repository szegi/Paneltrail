//! The worker thread that runs sources, and the checker that looks for new chapters.

use super::repo::{self, Listed, Repo};
use super::source::Source;
use super::types::{self, Chapter, Listing, Manga, MangaPageResult};
use super::{Installed, Settings, fetch, filters};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};

pub(super) enum Find {
    Listing(Listing),
    Search(String, Vec<types::FilterValue>),
}

pub(super) enum Job {
    Repos(Vec<String>),
    Install(Repo, Listed),
    Listings {
        source: Installed,
        settings: Settings,
    },
    Find {
        source: Installed,
        settings: Settings,
        find: Find,
        page: i32,
        turn: u64,
    },
    Details {
        source: Installed,
        settings: Settings,
        manga: Manga,
    },
    Save {
        source: Installed,
        settings: Settings,
        manga: Manga,
        chapters: Vec<Chapter>,
        folder: PathBuf,
        open: bool,
    },
    /// Reads a chapter while it arrives, then saves it.
    Stream {
        source: Installed,
        settings: Settings,
        manga: Manga,
        chapter: Chapter,
        folder: PathBuf,
        stop: Arc<AtomicBool>,
    },
}

pub(super) enum Done {
    Repos(Vec<(String, Result<Repo, String>)>),
    Installed(Result<String, String>),
    Listings(String, Result<(Vec<Listing>, Vec<filters::Filter>), String>),
    Found {
        turn: u64,
        page: i32,
        result: Result<MangaPageResult, String>,
    },
    Details(String, Box<Result<Manga, String>>),
    Progress(String),
    /// What one source found in the search of all sources.
    FoundIn {
        turn: u64,
        id: String,
        result: Result<MangaPageResult, String>,
    },
    /// The search of all sources is over.
    SearchedAll(u64),
    Saved {
        result: Result<PathBuf, String>,
        open: bool,
        left: usize,
    },
    /// A chapter can be opened while the rest of it arrives.
    StreamReady(PathBuf),
    StreamProgress(String),
    /// The streamed chapter is saved, or could not be.
    Streamed(Result<PathBuf, String>),
}

/// What a check for new chapters found for one series: source, series and its chapters.
pub(super) type Checked = (String, String, Result<Vec<Chapter>, String>);

/// How long the check for new chapters waits between two series.
const CHECK_PAUSE: std::time::Duration = std::time::Duration::from_secs(3);

/// What the reader asked for about following the series shown.
pub(super) enum FollowAsk {
    Follow,
    Unfollow(usize),
    MoveHere(usize),
}

/// Runs the sources, one job after another, on a thread of its own: a source must stay on the
/// thread that loaded it, and sites can take long to answer.
pub(super) fn spawn_worker(ctx: egui::Context) -> (Sender<Job>, Receiver<Done>) {
    let (jobs, job_receiver) = channel::<Job>();
    let (done_sender, done) = channel::<Done>();
    std::thread::Builder::new()
        .name("online sources".into())
        .spawn(move || {
            let mut loaded: HashMap<String, (Settings, Source)> = HashMap::new();
            let send = |message: Done| {
                let _ = done_sender.send(message);
                ctx.request_repaint();
            };
            while let Ok(job) = job_receiver.recv() {
                match job {
                    Job::Repos(urls) => {
                        let repos = urls
                            .into_iter()
                            .map(|url| {
                                let repo = repo::fetch(&url);
                                (url, repo)
                            })
                            .collect();
                        send(Done::Repos(repos));
                    }
                    Job::Install(repo, listed) => {
                        loaded.remove(&listed.id);
                        let result = repo::install(&repo, &listed).map(|_| listed.name.clone());
                        send(Done::Installed(result));
                    }
                    Job::Listings { source, settings } => {
                        let id = source.info.id.clone();
                        let result = with_source(&mut loaded, &source, &settings, |s| {
                            Ok((s.listings(), s.filters()))
                        });
                        send(Done::Listings(id, result));
                    }
                    Job::Find {
                        source,
                        settings,
                        find,
                        page,
                        turn,
                    } => {
                        let result =
                            with_source(&mut loaded, &source, &settings, |s| match &find {
                                Find::Listing(listing) => s.manga_list(listing, page),
                                Find::Search(query, values) => s.search(query, page, values),
                            });
                        send(Done::Found { turn, page, result });
                    }
                    Job::Details {
                        source,
                        settings,
                        manga,
                    } => {
                        let key = manga.key.clone();
                        let result = with_source(&mut loaded, &source, &settings, |s| {
                            s.manga_details(&manga)
                        });
                        send(Done::Details(key, Box::new(result)));
                    }
                    Job::Stream {
                        source,
                        settings,
                        manga,
                        chapter,
                        folder,
                        stop,
                    } => {
                        let label = chapter.label();
                        let result = with_source(&mut loaded, &source, &settings, |s| {
                            fetch::stream_chapter(
                                s,
                                &source.info.id,
                                &manga,
                                &chapter,
                                &folder,
                                &stop,
                                &|path| send(Done::StreamReady(path)),
                                &|done, all| {
                                    send(Done::StreamProgress(format!(
                                        "Reading {label}: {done} of {all} pages here"
                                    )))
                                },
                            )
                        });
                        send(Done::Streamed(result.map_err(|e| format!("{label}: {e}"))));
                    }
                    Job::Save {
                        source,
                        settings,
                        manga,
                        chapters,
                        folder,
                        open,
                    } => {
                        let count = chapters.len();
                        for (index, chapter) in chapters.iter().enumerate() {
                            let label = chapter.label();
                            let result = with_source(&mut loaded, &source, &settings, |s| {
                                fetch::save_chapter(s, &manga, chapter, &folder, &|done, all| {
                                    send(Done::Progress(format!(
                                        "Saving {label}: page {done} of {all}"
                                    )));
                                })
                            });
                            let failed = result.is_err();
                            send(Done::Saved {
                                result: result.map_err(|e| format!("{label}: {e}")),
                                open: open && index == 0,
                                left: count - index - 1,
                            });
                            if failed {
                                break;
                            }
                        }
                    }
                }
            }
        })
        .expect("cannot start the thread for online sources");
    (jobs, done)
}

/// Looks for new chapters of followed series on a thread of its own, one series after another,
/// a few seconds apart, asking only for chapter lists and never for pictures.
pub(super) fn spawn_checker(
    ctx: egui::Context,
    series: Vec<(Installed, Settings, Manga)>,
) -> Receiver<Checked> {
    let (sender, answers) = channel::<Checked>();
    std::thread::Builder::new()
        .name("online updates".into())
        .spawn(move || {
            let mut loaded: HashMap<String, (Settings, Source)> = HashMap::new();
            for (index, (source, settings, manga)) in series.into_iter().enumerate() {
                if index > 0 {
                    std::thread::sleep(CHECK_PAUSE);
                }
                let result =
                    with_source(&mut loaded, &source, &settings, |s| s.manga_details(&manga))
                        .map(|m| m.chapters.unwrap_or_default());
                if sender
                    .send((source.info.id.clone(), manga.key.clone(), result))
                    .is_err()
                {
                    return;
                }
                ctx.request_repaint();
            }
        })
        .expect("cannot start the thread for online updates");
    answers
}

/// Runs something with a source, loading it first if it is not loaded with these settings.
fn with_source<T>(
    loaded: &mut HashMap<String, (Settings, Source)>,
    source: &Installed,
    settings: &Settings,
    work: impl FnOnce(&mut Source) -> Result<T, String>,
) -> Result<T, String> {
    let id = &source.info.id;
    if loaded.get(id).is_none_or(|(known, _)| known != settings) {
        loaded.remove(id);
        let fresh = Source::load(&source.folder, settings)?;
        loaded.insert(id.clone(), (settings.clone(), fresh));
    }
    let (_, running) = loaded.get_mut(id).expect("loaded just now");
    work(running)
}
