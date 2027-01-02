//! The worker thread that runs sources, and the checker that looks for new chapters.

use super::error::OnlineError;
use super::repo::{self, Listed, Repo};
use super::source::Source;
use super::types::{self, Chapter, Listing, Manga, MangaPageResult, SourceId};
use super::{Installed, Settings, fetch, filters, health};
use crate::loader::Stamp;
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
    /// Tries a source from a search to a picture.
    Check {
        source: Installed,
        settings: Settings,
    },
    /// Saves one chapter of the download queue.
    Save {
        id: u64,
        source: Installed,
        settings: Settings,
        manga: Manga,
        chapter: Chapter,
        folder: PathBuf,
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
    Repos(Vec<(String, Result<Repo, OnlineError>)>),
    Installed(Result<String, OnlineError>),
    Listings(
        SourceId,
        Result<(Vec<Listing>, Vec<filters::Filter>), OnlineError>,
    ),
    Found {
        turn: u64,
        page: i32,
        result: Result<MangaPageResult, OnlineError>,
    },
    Details(String, Box<Result<Manga, OnlineError>>),
    Checked(SourceId, health::Report),
    /// How far the chapter of the queue with this id has got.
    Progress(u64, fetch::Progress),
    /// What one source found in the search of all sources.
    FoundIn {
        turn: u64,
        id: SourceId,
        result: Result<MangaPageResult, OnlineError>,
    },
    /// The search of all sources is over.
    SearchedAll(u64),
    /// A chapter of the queue is saved, with its size, or could not be.
    Saved {
        id: u64,
        result: Result<(PathBuf, u64), OnlineError>,
    },
    /// A chapter can be opened while the rest of it arrives.
    StreamReady(PathBuf),
    StreamProgress(String),
    /// The streamed chapter is saved, or could not be.
    /// `None` when the reader stopped it.
    Streamed(Result<Option<PathBuf>, OnlineError>),
}

/// What a check for new chapters found for one series: source, series and its chapters.
pub(super) type Checked = (SourceId, String, Result<Vec<Chapter>, OnlineError>);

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
            let mut loaded: Loaded = HashMap::new();
            let send = |message: Done| {
                let _ = done_sender.send(message);
                ctx.request_repaint();
            };
            while let Ok(job) = job_receiver.recv() {
                // A source that breaks down must not take the others with it.
                let failure = failure_of(&job);
                let done = crate::loader::guarded(|| {
                    run(job, &mut loaded, &send);
                    Ok(())
                });
                if done.is_err() {
                    // Whoever waits for it is told, and the source starts afresh next time.
                    loaded.clear();
                    send(failure(OnlineError::Source("The source broke down".into())));
                }
            }
        })
        .expect("cannot start the thread for online sources");
    (jobs, done)
}

/// The answer to a job that broke down before it gave one.
fn failure_of(job: &Job) -> Box<dyn FnOnce(OnlineError) -> Done> {
    match job {
        Job::Repos(urls) => {
            let urls = urls.clone();
            Box::new(move |e| {
                let failed = |url| (url, Err(OnlineError::Source(e.to_string())));
                Done::Repos(urls.into_iter().map(failed).collect())
            })
        }
        Job::Install(..) => Box::new(|e| Done::Installed(Err(e))),
        Job::Listings { source, .. } => {
            let id = source.info.id.clone();
            Box::new(move |e| Done::Listings(id, Err(e)))
        }
        &Job::Find { page, turn, .. } => Box::new(move |e| Done::Found {
            turn,
            page,
            result: Err(e),
        }),
        Job::Details { manga, .. } => {
            let key = manga.key.clone();
            Box::new(move |e| Done::Details(key, Box::new(Err(e))))
        }
        Job::Check { source, .. } => {
            let id = source.info.id.clone();
            Box::new(move |e| Done::Checked(id, health::failed_to_start(e)))
        }
        &Job::Save { id, .. } => Box::new(move |e| Done::Saved { id, result: Err(e) }),
        Job::Stream { chapter, .. } => {
            let label = chapter.label();
            Box::new(move |e| Done::Streamed(Err(e.context(&label))))
        }
    }
}

/// The sources started so far, with the settings they were started with and the program as it
/// was: another worker may have installed a newer one.
type Loaded = HashMap<SourceId, (Settings, Stamp, Source)>;

/// Does one job of the worker and sends what came of it.
fn run(job: Job, loaded: &mut Loaded, send: &(dyn Fn(Done) + Sync)) {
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
            let result = with_source(loaded, &source, &settings, |s| {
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
            let result = with_source(loaded, &source, &settings, |s| match &find {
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
            let result = with_source(loaded, &source, &settings, |s| s.manga_details(&manga));
            send(Done::Details(key, Box::new(result)));
        }
        Job::Check { source, settings } => {
            let id = source.info.id.clone();
            let report = with_source(loaded, &source, &settings, |s| Ok(health::run(s)))
                .unwrap_or_else(health::failed_to_start);
            send(Done::Checked(id, report));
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
            let result = with_source(loaded, &source, &settings, |s| {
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
            send(Done::Streamed(result.map_err(|e| e.context(&label))));
        }
        Job::Save {
            id,
            source,
            settings,
            manga,
            chapter,
            folder,
        } => {
            let label = chapter.label();
            let result = with_source(loaded, &source, &settings, |s| {
                fetch::save_chapter(s, &manga, &chapter, &folder, &|progress| {
                    send(Done::Progress(id, progress))
                })
            });
            let result = result
                .map(|path| {
                    let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
                    (path, bytes)
                })
                .map_err(|e| e.context(&label));
            send(Done::Saved { id, result });
        }
    }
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
            let mut loaded: Loaded = HashMap::new();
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
    loaded: &mut Loaded,
    source: &Installed,
    settings: &Settings,
    work: impl FnOnce(&mut Source) -> Result<T, OnlineError>,
) -> Result<T, OnlineError> {
    let id = &source.info.id;
    let stamp = Stamp::of(&source.folder.join("main.wasm"));
    let known = loaded.get(id);
    if known.is_none_or(|(with, made, _)| with != settings || *made != stamp) {
        loaded.remove(id);
        let fresh = Source::load(&source.folder, settings)?;
        loaded.insert(id.clone(), (settings.clone(), stamp, fresh));
    }
    let (_, _, running) = loaded.get_mut(id).expect("loaded just now");
    work(running)
}
