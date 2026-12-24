//! Keeps count of what was read each day and when, and how long pages take, and works out from that how
//! much time the rest of a comic needs. Everything stays in a file next to the settings.

use crate::identity::comic_id;
use crate::lan::Reached;
use crate::loader::Stamp;
use crate::rewards::{self, Bests, Milestone, News, Run};
use crate::state::{AppState, write_file};
use chrono::{Days, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// A page flipped past faster than this was not read.
const MIN_PAGE_SECONDS: f64 = 2.0;
/// Without a click, key or mouse move for this long, the reader has walked away.
const IDLE_SECONDS: f64 = 180.0;
/// After a break shorter than this, reading goes on in the same session.
const BREAK_SECONDS: u32 = 15 * 60;
/// Page times kept for the pace, of one comic and of everything read.
const COMIC_TIMES: usize = 20;
const ALL_TIMES: usize = 60;
/// Page times needed before saying anything about the time left.
const MIN_TIMES: usize = 3;
/// How many pages of a comic weigh as much as the pace of everything read before.
const USUAL_PACE_WEIGHT: f32 = 5.0;
/// A page counts towards the pace with at most this many times the usual page.
const LONGEST_PAGE: f32 = 3.0;
const MOST_COMICS: usize = 200;

mod estimate;
use estimate::typical;
pub use estimate::{Bedtime, Estimate};

/// What was read in one day.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    pub pages: u32,
    /// Comics whose last page was reached.
    pub issues: u32,
    pub seconds: f64,
}

impl Day {
    pub fn add(&mut self, other: &Self) {
        self.pages = self.pages.saturating_add(other.pages);
        self.issues = self.issues.saturating_add(other.issues);
        self.seconds += other.seconds;
    }
}

/// The pages of one comic read in a session.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Read {
    id: String,
    /// The name of the file.
    pub name: String,
    /// First and last pages of the runs of pages read, in order, counted from 0.
    pub pages: Vec<(usize, usize)>,
}

impl Read {
    fn add(&mut self, page: usize) {
        self.pages.push((page, page));
        self.pages.sort_unstable();
        self.pages.dedup_by(|next, run| {
            let joins = next.0 <= run.1.saturating_add(1);
            if joins {
                run.1 = run.1.max(next.1);
            }
            joins
        });
    }
}

/// A time of reading without a long break.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// In seconds since midnight.
    pub start: u32,
    pub end: u32,
    /// In the order in which they were opened.
    pub comics: Vec<Read>,
}

/// When and what was read in one day. Days before the diary was added have none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Diary {
    pub sessions: Vec<Session>,
    /// Seconds of reading in each hour of the day.
    pub hours: [f64; 24],
}

impl Diary {
    /// The session going on between the two times, which begins here if there is none.
    fn session(&mut self, start: u32, end: u32) -> &mut Session {
        let at = self
            .sessions
            .iter()
            .rposition(|s| start <= s.end + BREAK_SECONDS && s.start <= end + BREAK_SECONDS)
            .unwrap_or_else(|| {
                self.sessions.push(Session {
                    start,
                    end,
                    comics: Vec::new(),
                });
                self.sessions.len() - 1
            });
        let session = &mut self.sessions[at];
        session.start = session.start.min(start);
        session.end = session.end.max(end);
        session
    }
}

impl Session {
    fn comic(&mut self, id: &str, name: &str) -> &mut Read {
        let at = self
            .comics
            .iter()
            .position(|c| c.id == id)
            .unwrap_or_else(|| {
                self.comics.push(Read {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    pages: Vec::new(),
                });
                self.comics.len() - 1
            });
        &mut self.comics[at]
    }
}

/// A time in which pages were looked at without a break.
#[derive(Clone, Copy, Debug)]
struct Stretch {
    from: NaiveDateTime,
    to: NaiveDateTime,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Comic {
    id: String,
    /// Pages read since the comic was last finished.
    read: BTreeSet<usize>,
    /// Those of them read with the guided view or the panel map.
    by_panel: BTreeSet<usize>,
    times: Vec<f32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Log {
    pub days: BTreeMap<NaiveDate, Day>,
    pub diary: BTreeMap<NaiveDate, Diary>,
    /// Pages already counted on the latest day, so that turning back does not count them twice.
    counted: (NaiveDate, BTreeSet<(String, usize)>),
    /// Seconds spent on the latest pages of any comic.
    times: Vec<f32>,
    /// From the most to the least recently read.
    comics: Vec<Comic>,
    /// Every comic that was ever read to its end.
    finished: BTreeSet<String>,
    /// Folders with nothing but finished comics.
    pub runs: Vec<Run>,
    /// When each milestone was reached.
    pub milestones: BTreeMap<Milestone, NaiveDate>,
    /// The records at the time the reading window was last opened.
    pub seen_bests: Option<Bests>,
}

/// Days before and after these are not read on: they come from a damaged or edited file, and
/// counting from them runs off the end of the calendar.
const FIRST_DAY: NaiveDate = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
const LAST_DAY: NaiveDate = NaiveDate::from_ymd_opt(9999, 12, 31).unwrap();
/// Seconds in a day: the times of sessions are within one.
const DAY_SECONDS: u32 = 24 * 3600;

impl Log {
    /// Leaves out what this program never writes, as dates at the ends of the calendar and
    /// times that are not times, which a damaged or edited file can hold.
    fn tidy(&mut self) {
        let fits = |date: &NaiveDate| (FIRST_DAY..=LAST_DAY).contains(date);
        self.days.retain(|date, _| fits(date));
        self.diary.retain(|date, _| fits(date));
        for diary in self.diary.values_mut() {
            for session in &mut diary.sessions {
                session.start = session.start.min(DAY_SECONDS);
                session.end = session.end.clamp(session.start, DAY_SECONDS);
            }
            for hour in &mut diary.hours {
                if !hour.is_finite() || *hour < 0.0 {
                    *hour = 0.0;
                }
            }
        }
        for day in self.days.values_mut() {
            if !day.seconds.is_finite() || day.seconds < 0.0 {
                day.seconds = 0.0;
            }
        }
        if !fits(&self.counted.0) {
            self.counted = Default::default();
        }
        let is_time = |t: &f32| t.is_finite() && *t >= 0.0;
        self.times.retain(is_time);
        for comic in &mut self.comics {
            comic.times.retain(is_time);
        }
        self.runs.retain(|run| fits(&run.date));
        self.milestones.retain(|_, date| fits(date));
        if self.seen_bests.is_some_and(|bests| !fits(&bests.day)) {
            self.seen_bests = None;
        }
    }

    fn comic(&mut self, id: &str) -> &mut Comic {
        let comic = match self.comics.iter().position(|c| c.id == id) {
            Some(at) => self.comics.remove(at),
            None => Comic {
                id: id.to_owned(),
                ..Comic::default()
            },
        };
        self.comics.insert(0, comic);
        self.comics.truncate(MOST_COMICS);
        &mut self.comics[0]
    }

    /// Counts pages as read today. Returns whether any of them is new today.
    fn read_pages(&mut self, visit: &Visit, today: NaiveDate) -> bool {
        let (id, pages, total) = (&*visit.id, &*visit.pages, visit.total);
        if self.counted.0 != today {
            self.counted = (today, BTreeSet::new());
        }
        let new = pages
            .iter()
            .filter(|&&p| self.counted.1.insert((id.to_owned(), p)))
            .count();
        let comic = self.comic(id);
        comic.read.extend(pages);
        if visit.by_panel {
            comic.by_panel.extend(pages);
        }
        // Only looking up the last page does not finish a comic.
        let finished = pages.contains(&total.saturating_sub(1)) && comic.read.len() * 2 > total;
        if finished {
            // A cover or an advertisement may have been passed quickly.
            let by_panel = comic.by_panel.len() * 10 >= total * 9;
            comic.read.clear();
            comic.by_panel.clear();
            self.finished.insert(id.to_owned());
            if by_panel {
                self.milestones.entry(Milestone::Panels).or_insert(today);
            }
            self.finish_run(&visit.path, today);
        }
        if new > 0 || finished {
            let day = self.days.entry(today).or_default();
            day.pages = day.pages.saturating_add(new as u32);
            day.issues = day.issues.saturating_add(u32::from(finished));
        }
        new > 0
    }

    /// Notes when the folder of a comic just finished holds no other comics any more.
    fn finish_run(&mut self, comic: &Path, today: NaiveDate) {
        let Some(folder) = comic.parent() else { return };
        let Some(issues) = rewards::completed_run(folder, &self.finished) else {
            return;
        };
        match self.runs.iter_mut().find(|r| r.folder == folder) {
            // Read again, or with new issues.
            Some(run) if run.issues >= issues => {}
            Some(run) => (run.issues, run.date) = (issues, today),
            None => self.runs.push(Run {
                folder: folder.to_owned(),
                issues,
                date: today,
            }),
        }
    }

    /// Writes down when pages were read, for the day, its hours and its sessions.
    fn add_time(&mut self, id: &str, name: &str, pages: &[usize], stretch: Stretch) {
        let mut from = stretch.from;
        while from < stretch.to {
            let date = from.date();
            let hour = from.hour() as usize;
            let midnight = date.and_time(NaiveTime::MIN);
            let to = (midnight + TimeDelta::hours(hour as i64 + 1)).min(stretch.to);
            let seconds = (to - from).num_milliseconds() as f64 / 1000.0;
            self.days.entry(date).or_default().seconds += seconds;
            let diary = self.diary.entry(date).or_default();
            diary.hours[hour] += seconds;
            let since = |t: NaiveDateTime| (t - midnight).num_seconds() as u32;
            let read = diary.session(since(from), since(to)).comic(id, name);
            pages.iter().for_each(|&p| read.add(p));
            from = to;
        }
    }

    /// Writes down the time of a visit that is not in the log yet.
    fn add_times(&mut self, visit: &mut Visit) {
        for stretch in std::mem::take(&mut visit.unlogged) {
            self.add_time(&visit.id, &visit.name, &visit.pages, stretch);
        }
    }

    fn add_page_times(&mut self, id: &str, seconds: f32, pages: usize) {
        let each = seconds / pages.max(1) as f32;
        let keep = |times: &mut Vec<f32>, most: usize| {
            times.extend(std::iter::repeat_n(each, pages));
            times.drain(..times.len().saturating_sub(most));
        };
        keep(&mut self.times, ALL_TIMES);
        keep(&mut self.comic(id).times, COMIC_TIMES);
    }

    /// Seconds this reader needs for a page of the comic: their usual pace at first, more and
    /// more the pace of this comic. `None` until a few pages have been read.
    fn pace(&self, id: &str) -> Option<f32> {
        if self.times.len() < MIN_TIMES {
            return None;
        }
        let usual = typical(&self.times);
        let own = self
            .comics
            .iter()
            .find(|c| c.id == id)
            .map_or(&[][..], |c| &c.times);
        if own.is_empty() {
            return Some(usual);
        }
        let n = own.len() as f32;
        Some((typical(own) * n + usual * USUAL_PACE_WEIGHT) / (n + USUAL_PACE_WEIGHT))
    }

    /// Days read in a row up to today (or yesterday, while today can still be added), and the
    /// most there ever were.
    pub fn streaks(&self, today: NaiveDate) -> (usize, usize) {
        let (mut longest, mut run, mut last) = (0, 0, None);
        for (&date, _) in self.days.iter().filter(|(_, d)| d.pages > 0) {
            run = if last.is_some() && last == date.pred_opt() {
                run + 1
            } else {
                1
            };
            longest = longest.max(run);
            last = Some(date);
        }
        let current = last.is_some_and(|l| l + Days::new(1) >= today);
        (if current { run } else { 0 }, longest)
    }
}

/// The pages on screen.
pub struct Shown<'a> {
    pub path: &'a Path,
    pub pages: Vec<usize>,
    pub total: usize,
    /// Whether they can be read: loaded, not covered by a dialog, in the window being used.
    pub readable: bool,
    /// Whether they are read panel by panel, or with the panel map.
    pub by_panel: bool,
    /// Whether they are shown translated.
    pub translated: bool,
}

struct Visit {
    id: String,
    path: PathBuf,
    /// The name of the comic's file.
    name: String,
    pages: Vec<usize>,
    total: usize,
    seconds: f64,
    /// What of that time the log does not have yet.
    unlogged: Vec<Stretch>,
    read: bool,
    by_panel: bool,
    translated: bool,
    /// Whether the time says something about the pace: pages new today, no break taken.
    typical: bool,
}

impl Visit {
    /// One page read on another device.
    fn elsewhere(place: &Reached) -> Self {
        let name = place.path.file_name().unwrap_or_default();
        Self {
            id: comic_id(&place.path),
            path: place.path.clone(),
            name: name.to_string_lossy().into_owned(),
            pages: vec![place.page],
            total: place.pages,
            seconds: 0.0,
            unlogged: Vec::new(),
            read: true,
            by_panel: false,
            translated: false,
            typical: false,
        }
    }

    /// Adds reading time that ended at `to`.
    fn add_time(&mut self, seconds: f64, to: NaiveDateTime) {
        if seconds <= 0.0 {
            return;
        }
        self.seconds += seconds;
        let from = to - span(seconds);
        match self.unlogged.last_mut() {
            // The two clocks never agree exactly.
            Some(last) if (from - last.to).abs() < TimeDelta::seconds(2) => {
                last.to = last.to.max(to);
            }
            _ => self.unlogged.push(Stretch { from, to }),
        }
    }
}

fn span(seconds: f64) -> TimeDelta {
    TimeDelta::milliseconds((seconds * 1000.0).round() as i64)
}

/// Watches the pages on screen and writes the log.
pub struct Tracker {
    pub log: Log,
    file: Option<PathBuf>,
    /// The file as it was when `log` was last read from it or written to it.
    known: Option<Stamp>,
    comic: Option<(PathBuf, String)>,
    visit: Option<Visit>,
    /// The page a device was on last, which counts once it was looked at for a moment.
    elsewhere: Option<Reached>,
    last_tick: f64,
    last_input: f64,
    counting: bool,
}

impl Tracker {
    pub fn load() -> Self {
        Self::at(Some(
            AppState::path().with_file_name("paneltrail_reading.json"),
        ))
    }

    /// Ids of all comics read to the end.
    pub fn finished(&self) -> impl Iterator<Item = &String> {
        self.log.finished.iter()
    }

    /// A tracker that keeps its log in memory only, starting from this one.
    #[cfg(test)]
    pub(crate) fn in_memory(log: Log) -> Self {
        let mut tracker = Self::at(None);
        tracker.log = log;
        tracker.log.tidy();
        tracker
    }

    fn at(file: Option<PathBuf>) -> Self {
        let mut tracker = Self {
            log: Log::default(),
            file,
            known: None,
            comic: None,
            visit: None,
            elsewhere: None,
            last_tick: 0.0,
            last_input: 0.0,
            counting: false,
        };
        tracker.reload();
        tracker
    }

    fn reload(&mut self) {
        let Some(file) = &self.file else { return };
        let stamp = Stamp::of(file);
        // The log of years takes a while to read, and is rarely written by anyone else.
        if self.known == Some(stamp) {
            return;
        }
        self.known = Some(stamp);
        let Some(text) = crate::state::read_text(file) else {
            return;
        };
        match serde_json::from_str(&text) {
            Ok(log) => {
                self.log = log;
                self.log.tidy();
                // Finished before finished comics were kept: nothing else leaves one without
                // pages but with their times.
                for comic in &self.log.comics {
                    if comic.read.is_empty() && !comic.times.is_empty() {
                        self.log.finished.insert(comic.id.clone());
                    }
                }
            }
            // Keep what cannot be read instead of writing over it.
            Err(e) => crate::state::keep_damaged(file, &e.to_string()),
        }
    }

    /// Changes the log, starting from the file: another paneltrail window may have written to it.
    fn change<T>(&mut self, change: impl FnOnce(&mut Log) -> T) -> T {
        self.reload();
        let result = change(&mut self.log);
        if let Some(file) = &self.file
            && let Ok(json) = serde_json::to_string(&self.log)
        {
            if let Some(folder) = file.parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            write_file(file, &json);
            self.known = Some(Stamp::of(file));
        }
        result
    }

    /// Counts what was read on another device: its pages and finished comics, but not the time,
    /// as nobody can tell there whether the reader went away.
    pub fn read_elsewhere(&mut self, place: &Reached, today: NaiveDate) {
        if place.hidden {
            self.elsewhere = None;
            return;
        }
        let same = |last: &Reached| last.path == place.path && last.page == place.page;
        if self.elsewhere.as_ref().is_some_and(same) {
            return;
        }
        let is_last = |place: &Reached| place.page + 1 >= place.pages;
        // A device tells of the first page only by turning it.
        let known = |last: &Reached| last.path == place.path;
        let begins = place.page == 1 && !self.elsewhere.as_ref().is_some_and(known);
        let first = begins.then(|| Reached {
            page: 0,
            ..place.clone()
        });
        let before = self.elsewhere.replace(place.clone()).filter(|last| {
            let looked = place.at.saturating_duration_since(last.at);
            !is_last(last) && looked.as_secs_f64() >= MIN_PAGE_SECONDS
        });
        // Nothing comes after the last page that could tell how long it was looked at.
        let read = before
            .into_iter()
            .chain(first)
            .chain(is_last(place).then(|| place.clone()));
        let visits: Vec<Visit> = read.map(|place| Visit::elsewhere(&place)).collect();
        if !visits.is_empty() {
            self.change(|log| {
                for visit in &visits {
                    log.read_pages(visit, today);
                }
            });
        }
    }

    /// To be called on every frame, with the running time in seconds and the time of day.
    /// Returns in how many seconds it needs the next one.
    pub fn tick(
        &mut self,
        now: f64,
        clock: NaiveDateTime,
        shown: Option<Shown>,
        input: bool,
    ) -> Option<f64> {
        let today = clock.date();
        if self.counting
            && let Some(visit) = &mut self.visit
        {
            let idle_from = self.last_input + IDLE_SECONDS;
            let until = now.min(idle_from);
            let seconds = (until - self.last_tick).max(0.0);
            visit.add_time(seconds, clock - span(now - until));
            visit.typical &= now <= idle_from;
        }
        self.last_tick = now;
        if input {
            self.last_input = now;
        }
        self.count_visit(today);

        self.counting = shown.as_ref().is_some_and(|s| s.readable);
        let Some(shown) = shown else {
            self.end_visit();
            self.comic = None;
            return None;
        };
        if self.comic.as_ref().is_none_or(|(p, _)| p != shown.path) {
            self.comic = Some((shown.path.to_owned(), comic_id(shown.path)));
        }
        let id = self.comic.as_ref().map(|(_, id)| id.clone())?;
        if self
            .visit
            .as_ref()
            .is_none_or(|v| v.id != id || v.pages != shown.pages)
        {
            self.end_visit();
            // Turning the page is a sign of life, however it was done.
            self.last_input = now;
            let name = shown.path.file_name().unwrap_or_default();
            self.visit = Some(Visit {
                id,
                path: shown.path.to_owned(),
                name: name.to_string_lossy().into_owned(),
                pages: shown.pages,
                total: shown.total,
                seconds: 0.0,
                unlogged: Vec::new(),
                read: false,
                by_panel: false,
                translated: false,
                typical: true,
            });
        }
        let visit = self.visit.as_mut()?;
        visit.by_panel = shown.by_panel;
        visit.translated = shown.translated;
        let visit = self.visit.as_ref()?;
        (self.counting && !visit.read).then(|| (MIN_PAGE_SECONDS - visit.seconds).max(0.0) + 0.05)
    }

    fn count_visit(&mut self, today: NaiveDate) {
        let Some(mut visit) = self.visit.take() else {
            return;
        };
        if !visit.read && visit.seconds >= MIN_PAGE_SECONDS {
            visit.read = true;
            visit.typical &= self.change(|log| log.read_pages(&visit, today));
        }
        // The translation may come a while after the page.
        if visit.read
            && visit.translated
            && !self.log.milestones.contains_key(&Milestone::Translated)
        {
            self.change(|log| *log.milestones.entry(Milestone::Translated).or_insert(today));
        }
        self.visit = Some(visit);
    }

    /// Writes down the time spent so far.
    pub fn log_time(&mut self) {
        let Some(mut visit) = self.visit.take() else {
            return;
        };
        if visit.read && !visit.unlogged.is_empty() {
            self.change(|log| log.add_times(&mut visit));
        }
        self.visit = Some(visit);
    }

    pub fn end_visit(&mut self) {
        let Some(mut visit) = self.visit.take() else {
            return;
        };
        if visit.read && (visit.typical || !visit.unlogged.is_empty()) {
            // Both at once: every change writes the whole file.
            self.change(|log| {
                log.add_times(&mut visit);
                if visit.typical {
                    log.add_page_times(&visit.id, visit.seconds as f32, visit.pages.len());
                }
            });
        }
    }

    /// Notes milestones and records when the reading window opens.
    pub fn look_back(&mut self, bedtime: Option<u16>, now: NaiveDateTime) -> News {
        self.log_time();
        self.change(|log| rewards::look_back(log, bedtime, now))
    }

    /// Time needed for the rest of the comic on screen.
    pub fn estimate(&self) -> Option<Estimate> {
        let visit = self.visit.as_ref()?;
        let pace = f64::from(self.log.pace(&visit.id)?);
        let pages_left = visit.total.saturating_sub(*visit.pages.first()?);
        // The pages on screen have been read in part.
        let done = visit.seconds.min(pace * visit.pages.len() as f64);
        Some(Estimate {
            seconds: (pages_left as f64 * pace - done).max(0.0),
            pages_left,
            seconds_per_page: pace,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, d).unwrap()
    }

    fn shown(page: usize, total: usize) -> Option<Shown<'static>> {
        Some(Shown {
            path: Path::new("one.cbz"),
            pages: vec![page],
            total,
            readable: true,
            by_panel: false,
            translated: false,
        })
    }

    #[test]
    fn pages_read_on_another_device_count() {
        let mut tracker = Tracker::in_memory(Log::default());
        let start = std::time::Instant::now();
        let turn = |tracker: &mut Tracker, page, second, hidden| {
            let place = Reached {
                path: "elsewhere.cbz".into(),
                page,
                pages: 4,
                hidden,
                at: start + std::time::Duration::from_secs(second),
            };
            tracker.read_elsewhere(&place, day(1));
            tracker.log.days.get(&day(1)).copied().unwrap_or_default()
        };
        assert_eq!(turn(&mut tracker, 0, 0, false).pages, 0, "just opened");
        assert_eq!(turn(&mut tracker, 1, 10, false).pages, 1);
        assert_eq!(turn(&mut tracker, 2, 11, false).pages, 1, "leafed past");
        assert_eq!(turn(&mut tracker, 2, 20, false).pages, 1, "the same page");
        let day = turn(&mut tracker, 3, 30, false);
        assert_eq!((day.pages, day.issues), (3, 1), "read to its end");
        assert_eq!(turn(&mut tracker, 0, 40, true).pages, 3, "incognito");
        assert_eq!(turn(&mut tracker, 1, 50, false).pages, 3);
    }

    #[test]
    fn the_first_page_counts_when_a_device_turns_it() {
        let mut tracker = Tracker::in_memory(Log::default());
        let place = Reached {
            path: "elsewhere.cbz".into(),
            page: 1,
            pages: 2,
            hidden: false,
            at: std::time::Instant::now(),
        };
        tracker.read_elsewhere(&place, day(1));
        assert_eq!(tracker.log.days[&day(1)].pages, 2);
    }

    /// Shows pages for the given seconds each, with a frame every second and a key press per page.
    fn read(
        t: &mut Tracker,
        clock: &mut f64,
        date: NaiveDate,
        pages: &[(usize, u32)],
        total: usize,
    ) {
        for &(page, seconds) in pages {
            for second in 0..seconds {
                t.tick(*clock, at(date, *clock), shown(page, total), second == 0);
                *clock += 1.0;
            }
        }
        t.tick(*clock, at(date, *clock), None, false);
    }

    /// The clock starts at 21:40.
    fn at(date: NaiveDate, clock: f64) -> NaiveDateTime {
        date.and_hms_opt(21, 40, 0).unwrap() + span(clock)
    }

    #[test]
    fn the_diary_tells_when_and_what() {
        let (mut t, mut clock) = (Tracker::at(None), 0.0);
        // With a page skipped.
        let pages = [(0, 170), (1, 170), (3, 170), (4, 170), (5, 170)];
        for _ in 0..2 {
            read(&mut t, &mut clock, day(1), &pages, 20);
            clock += 200.0;
        }
        let diary = &t.log.diary[&day(1)];
        assert_eq!(diary.sessions.len(), 1, "a short break does not end it");
        let session = &diary.sessions[0];
        let start = 21 * 3600 + 40 * 60;
        assert_eq!(session.start, start);
        assert_eq!(session.end, start + 2 * 850 + 200);
        assert_eq!(session.comics.len(), 1);
        assert_eq!(session.comics[0].name, "one.cbz");
        assert_eq!(session.comics[0].pages, [(0, 1), (3, 5)]);
        // 850 seconds, a break of 200, and reading until the hour is over.
        assert_eq!(diary.hours[21].round(), 1000.0);
        assert_eq!(diary.hours[22].round(), 700.0);
        assert_eq!(t.log.days[&day(1)].seconds.round(), 1700.0);

        clock += 3600.0;
        read(&mut t, &mut clock, day(1), &[(6, 10)], 20);
        assert_eq!(t.log.diary[&day(1)].sessions.len(), 2);
        assert_eq!(t.log.diary[&day(1)].sessions[1].comics[0].pages, [(6, 6)]);
    }

    #[test]
    fn reading_past_midnight_belongs_to_both_days() {
        // 23:59:00.
        let (mut t, mut clock) = (Tracker::at(None), 139.0 * 60.0);
        read(&mut t, &mut clock, day(1), &[(0, 50), (1, 30)], 20);
        let (evening, night) = (&t.log.diary[&day(1)], &t.log.diary[&day(2)]);
        assert_eq!(evening.sessions[0].end, 24 * 3600);
        assert_eq!(evening.sessions[0].comics[0].pages, [(0, 1)]);
        assert_eq!((night.sessions[0].start, night.sessions[0].end), (0, 20));
        assert_eq!(night.sessions[0].comics[0].pages, [(1, 1)]);
        assert_eq!(night.hours[0].round(), 20.0);
        assert_eq!(t.log.days[&day(1)].seconds.round(), 60.0);
    }

    #[test]
    fn time_away_from_the_computer_is_not_in_the_diary() {
        let mut t = Tracker::at(None);
        t.tick(0.0, at(day(1), 0.0), shown(0, 20), true);
        // No frame was drawn for an hour.
        t.tick(3600.0, at(day(1), 3600.0), shown(0, 20), true);
        t.tick(3610.0, at(day(1), 3610.0), None, false);
        let sessions = &t.log.diary[&day(1)].sessions;
        let times: Vec<_> = sessions.iter().map(|s| (s.start, s.end)).collect();
        let start = 21 * 3600 + 40 * 60;
        assert_eq!(times, [(start, start + 180), (start + 3600, start + 3610)]);
    }

    #[test]
    fn the_panel_view_must_be_on_for_the_whole_comic() {
        for (plain_page, expected) in [(None, true), (Some(2), false)] {
            let (mut t, mut clock) = (Tracker::at(None), 0.0);
            for page in (0..5).flat_map(|p| [p, p, p, p]) {
                let shown = shown(page, 5).map(|s| Shown {
                    by_panel: plain_page != Some(page),
                    translated: page == 4,
                    ..s
                });
                t.tick(clock, at(day(1), clock), shown, true);
                clock += 1.0;
            }
            t.tick(clock, at(day(1), clock), None, false);
            assert_eq!(t.log.days[&day(1)].issues, 1);
            let milestones = &t.log.milestones;
            assert_eq!(milestones.contains_key(&Milestone::Panels), expected);
            assert!(milestones.contains_key(&Milestone::Translated));
        }
    }

    #[test]
    fn comics_finished_before_the_list_was_kept_are_on_it() {
        let folder =
            std::env::temp_dir().join(format!("paneltrail-finished-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("log.json");
        let old = r#"{"comics":[{"id":"a","read":[],"times":[3.0]},{"id":"b","read":[1],"times":[3.0]}]}"#;
        std::fs::write(&file, old).unwrap();
        let mut t = Tracker::at(Some(file.clone()));
        t.look_back(None, at(day(1), 0.0));
        let log = Tracker::at(Some(file)).log;
        assert_eq!(log.finished.into_iter().collect::<Vec<_>>(), ["a"]);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn logs_from_before_the_diary_still_load() {
        let old = r#"{"days":{"2026-03-01":{"pages":9,"issues":1,"seconds":60.0}}}"#;
        let log: Log = serde_json::from_str(old).unwrap();
        assert_eq!(log.days[&day(1)].pages, 9);
        assert!(log.diary.is_empty());
    }

    #[test]
    fn pages_count_once_a_day_and_not_when_flipped_past() {
        let (mut t, mut clock) = (Tracker::at(None), 0.0);
        let pages = [(0, 10), (1, 1), (2, 10), (0, 10)];
        read(&mut t, &mut clock, day(1), &pages, 20);
        assert_eq!(t.log.days[&day(1)].pages, 2);
        assert_eq!(t.log.days[&day(1)].seconds.round(), 30.0);
        assert_eq!(t.log.days[&day(1)].issues, 0);
        read(&mut t, &mut clock, day(2), &[(0, 10)], 20);
        assert_eq!(t.log.days[&day(2)].pages, 1);
    }

    #[test]
    fn a_comic_is_finished_by_reading_it() {
        let (mut t, mut clock) = (Tracker::at(None), 0.0);
        // Only looked at the end.
        read(&mut t, &mut clock, day(1), &[(3, 10)], 4);
        assert_eq!(t.log.days[&day(1)].issues, 0);
        let pages = [(0, 9), (1, 9), (2, 9), (3, 9)];
        read(&mut t, &mut clock, day(1), &pages, 4);
        assert_eq!(t.log.days[&day(1)].issues, 1);
        // Turning back and forth at the end does not finish it again.
        read(&mut t, &mut clock, day(1), &[(2, 9), (3, 9)], 4);
        assert_eq!(t.log.days[&day(1)].issues, 1);
    }

    #[test]
    fn time_stops_when_the_reader_leaves() {
        let (mut t, mut clock) = (Tracker::at(None), 0.0);
        read(&mut t, &mut clock, day(1), &[(0, 10), (1, 5000)], 20);
        assert_eq!(t.log.days[&day(1)].seconds.round(), 190.0);
        // A page left open says nothing about the pace.
        assert_eq!(t.log.times, [10.0]);
    }

    #[test]
    fn estimate_follows_the_pace() {
        let (mut t, mut clock) = (Tracker::at(None), 0.0);
        read(&mut t, &mut clock, day(1), &[(0, 30), (1, 30)], 20);
        t.tick(clock, at(day(1), clock), shown(10, 20), true);
        assert_eq!(t.estimate(), None, "too few pages to tell");
        read(&mut t, &mut clock, day(1), &[(2, 30)], 20);
        t.tick(clock, at(day(1), clock), shown(10, 20), true);
        let estimate = t.estimate().unwrap();
        assert_eq!((estimate.pages_left, estimate.seconds), (10, 300.0));
        t.tick(clock + 20.0, at(day(1), clock + 20.0), shown(10, 20), true);
        assert_eq!(t.estimate().unwrap().seconds, 280.0);
        // One very slow page hardly moves it.
        assert!((typical(&[30.0, 30.0, 30.0, 170.0]) - 45.0).abs() < 0.1);
    }

    #[test]
    fn bedtime_is_judged_in_the_evening() {
        let hm = |h: u32, m: u32| h * 3600 + m * 60;
        let estimate = Estimate {
            seconds: 1200.0,
            pages_left: 10,
            seconds_per_page: 120.0,
        };
        let bed = 23 * 60;
        assert_eq!(estimate.bedtime(hm(10, 0), bed), None);
        assert_eq!(
            estimate.bedtime(hm(22, 30), bed),
            Some(Bedtime::Fits { spare: 10 })
        );
        assert_eq!(
            estimate.bedtime(hm(22, 50), bed),
            Some(Bedtime::TooLong { late: 10, pages: 5 })
        );
        assert_eq!(
            estimate.bedtime(hm(0, 30), bed),
            Some(Bedtime::Passed { since: 90 })
        );
        // Bedtime after midnight.
        assert_eq!(
            estimate.bedtime(hm(23, 50), 30),
            Some(Bedtime::Fits { spare: 20 })
        );
    }

    #[test]
    fn streaks_survive_until_the_day_is_over() {
        let mut log = Log::default();
        for d in [1, 2, 3, 6, 7] {
            log.days.entry(day(d)).or_default().pages = 5;
        }
        assert_eq!(log.streaks(day(7)), (2, 3));
        assert_eq!(log.streaks(day(8)), (2, 3));
        assert_eq!(log.streaks(day(9)), (0, 3));
    }

    #[test]
    fn what_another_window_wrote_is_kept() {
        let name = format!("paneltrail-windows-{}.json", std::process::id());
        let file = std::env::temp_dir().join(name);
        let (mut one, mut other) = (
            Tracker::at(Some(file.clone())),
            Tracker::at(Some(file.clone())),
        );
        one.change(|log| log.finished.insert("a".into()));
        other.change(|log| log.finished.insert("bb".into()));
        one.change(|log| log.finished.insert("ccc".into()));
        let _ = std::fs::remove_file(&file);
        assert!(one.finished().eq(["a", "bb", "ccc"]));
    }

    #[test]
    fn the_log_is_kept_in_its_file() {
        let folder =
            std::env::temp_dir().join(format!("paneltrail-reading-{}", std::process::id()));
        let file = folder.join("log.json");
        let mut clock = 0.0;
        // Two windows reading at the same time.
        let mut first = Tracker::at(Some(file.clone()));
        let mut second = Tracker::at(Some(file.clone()));
        read(&mut first, &mut clock, day(1), &[(0, 10)], 20);
        read(&mut second, &mut clock, day(1), &[(1, 10)], 20);
        let log = Tracker::at(Some(file.clone())).log;
        assert_eq!(log.days[&day(1)].pages, 2);
        assert_eq!(log.days[&day(1)].seconds.round(), 20.0);
        std::fs::write(&file, "{ broken").unwrap();
        assert!(Tracker::at(Some(file.clone())).log.days.is_empty());
        let kept = std::fs::read_dir(&folder).unwrap().flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("log.damaged-")
        });
        assert!(kept, "the broken log is kept beside it");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn what_no_version_writes_is_left_out_of_the_log() {
        let (first, last) = (NaiveDate::MIN.to_string(), NaiveDate::MAX.to_string());
        let text = format!(
            r#"{{"days": {{"{first}": {{"pages": 3}}, "{last}": {{"pages": 3}},
                "2026-03-04": {{"pages": 4294967295, "issues": 4294967295}},
                "2026-03-05": {{"pages": 4294967295, "issues": 4294967295}}}},
              "diary": {{"2026-03-05": {{"sessions": [{{"start": 4294967290, "end": 4294967295}}]}}}},
              "times": [1e39, -1.0, 2.0],
              "milestones": {{"Streak": "{last}"}}}}"#
        );
        let log: Log = serde_json::from_str(&text).unwrap();
        let tracker = Tracker::in_memory(log);
        let log = &tracker.log;
        assert_eq!(log.days.len(), 2, "the ends of the calendar are left out");
        assert!(log.milestones.is_empty());
        assert_eq!(log.times, [2.0]);
        let session = &log.diary[&day(5)].sessions[0];
        assert_eq!((session.start, session.end), (24 * 3600, 24 * 3600));
        assert_eq!(log.streaks(day(5)), (2, 2));
        crate::rewards::bests(log);
        let goal = crate::rewards::Goal::default();
        assert_eq!(
            goal.progress(log, day(5)).0,
            u32::MAX,
            "full, not wrapped around"
        );
        for milestone in crate::rewards::Milestone::ALL {
            milestone.progress(log, day(5));
        }
    }
}
