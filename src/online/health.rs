//! A health check of one source: it finds a title, opens it, asks for the pages of a chapter and
//! fetches the first picture, the way reading does, and says which step broke. A site that
//! changed makes a source fail in one of these steps, long before anyone tries to read.

use std::sync::atomic::AtomicBool;
use super::error::OnlineError;
use super::fetch;
use super::source::Source;
use super::types::{Chapter, Manga, PageContent};
use std::time::{Duration, Instant};

/// The word searched for; nearly every title has it somewhere.
const PROBE_QUERY: &str = "a";
/// Titles tried for one that has chapters, since a new series may have none yet.
const TITLES_TRIED: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Start,
    Titles,
    Chapters,
    Pages,
    Picture,
}

impl Step {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start the source",
            Self::Titles => "Find titles",
            Self::Chapters => "Open a title",
            Self::Pages => "List the pages",
            Self::Picture => "Fetch a picture",
        }
    }
}

/// One step: what came of it, and how long it took.
#[derive(Clone, Debug)]
pub struct Check {
    pub step: Step,
    pub result: Result<String, OnlineError>,
    pub took: Duration,
}

/// The steps taken, up to the first that failed.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub checks: Vec<Check>,
}

impl Report {
    /// All four steps went well.
    pub fn healthy(&self) -> bool {
        self.checks.len() == 4 && self.checks.iter().all(|c| c.result.is_ok())
    }

    pub fn failure(&self) -> Option<&Check> {
        self.checks.iter().find(|c| c.result.is_err())
    }

    /// Runs one step, keeps what it said and gives what it found, or nothing when it failed.
    fn record<T>(
        &mut self,
        step: Step,
        work: impl FnOnce() -> Result<(T, String), OnlineError>,
    ) -> Option<T> {
        let started = Instant::now();
        let result = work();
        let took = started.elapsed();
        let (found, said) = match result {
            Ok((found, said)) => (Some(found), Ok(said)),
            Err(e) => (None, Err(e)),
        };
        self.checks.push(Check {
            step,
            result: said,
            took,
        });
        found
    }
}

/// The report of a source that could not even be started.
pub fn failed_to_start(error: OnlineError) -> Report {
    let mut report = Report::default();
    let _: Option<()> = report.record(Step::Start, || Err(error));
    report
}

/// Runs the check against a loaded source.
pub fn run(source: &mut Source) -> Report {
    let mut report = Report::default();
    let _ = steps(source, &mut report);
    report
}

fn steps(source: &mut Source, report: &mut Report) -> Option<()> {
    let titles = report.record(Step::Titles, || find_titles(source))?;
    let (manga, chapter) = report.record(Step::Chapters, || open_a_title(source, &titles))?;
    let pages = report.record(Step::Pages, || list_pages(source, &manga, &chapter))?;
    report.record(Step::Picture, || fetch_first(source, &pages))?;
    Some(())
}

/// Titles from a search, or from the first list when the search gives nothing.
fn find_titles(source: &mut Source) -> Result<(Vec<Manga>, String), OnlineError> {
    let searched = source.search(PROBE_QUERY, 1, &[]);
    if let Ok(found) = &searched
        && !found.entries.is_empty()
    {
        let said = format!("search found {} titles", found.entries.len());
        return Ok((found.entries.clone(), said));
    }
    let listing = source.listings().into_iter().next();
    if let Some(listing) = listing
        && let Ok(found) = source.manga_list(&listing, 1)
        && !found.entries.is_empty()
    {
        let said = format!(
            "search found nothing; \"{}\" lists {} titles",
            listing.name,
            found.entries.len()
        );
        return Ok((found.entries, said));
    }
    match searched {
        Err(e) => Err(e),
        Ok(_) => Err(OnlineError::Unreadable(
            "Neither a search nor the lists give any title".into(),
        )),
    }
}

/// The first of a few titles that has a chapter to read, with that chapter.
fn open_a_title(
    source: &mut Source,
    titles: &[Manga],
) -> Result<((Manga, Chapter), String), OnlineError> {
    let mut last = OnlineError::Unreadable("The titles show no chapter to read".into());
    for title in titles.iter().take(TITLES_TRIED) {
        match source.manga_details(title) {
            Ok(manga) => {
                let chapters = manga.chapters.clone().unwrap_or_default();
                if let Some(chapter) = chapters.into_iter().find(|c| !c.locked) {
                    let said = format!("\"{}\" has {}", manga.title, chapter_count(&manga));
                    return Ok(((manga, chapter), said));
                }
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn chapter_count(manga: &Manga) -> String {
    let count = manga.chapters.as_ref().map_or(0, Vec::len);
    format!("{count} chapter{}", if count == 1 { "" } else { "s" })
}

fn list_pages(
    source: &mut Source,
    manga: &Manga,
    chapter: &Chapter,
) -> Result<(Vec<super::types::Page>, String), OnlineError> {
    let pages = source.pages(manga, chapter)?;
    if pages.is_empty() {
        return Err(OnlineError::Unreadable(format!(
            "{} has no pages",
            chapter.label()
        )));
    }
    let said = format!("{} has {} pages", chapter.label(), pages.len());
    Ok((pages, said))
}

fn fetch_first(
    source: &mut Source,
    pages: &[super::types::Page],
) -> Result<((), String), OnlineError> {
    let Some(first) = pages.first() else {
        return Err(OnlineError::Unreadable("There is no page".into()));
    };
    match &first.content {
        PageContent::Url(url, context) => {
            let request = source.image_request(url, context.as_ref());
            let bytes = fetch::fetch_picture(&request, &AtomicBool::new(false))?;
            Ok(((), format!("{} KB", bytes.len().div_ceil(1024))))
        }
        PageContent::Zip(..) => Ok(((), "pictures come in a zip; not fetched".into())),
        PageContent::Text(_) | PageContent::Image(_) => Ok((
            (),
            "the page is text or drawn by the source; not fetched".into(),
        )),
    }
}

#[cfg(test)]
#[path = "health_tests.rs"]
mod tests;
