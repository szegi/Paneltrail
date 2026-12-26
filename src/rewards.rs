//! What the reading log adds up to: the reader's rank, milestones, finished folders, personal
//! bests and the goal for the week.

use crate::identity::comic_id_of;
use crate::reading::{Day, Log};
use chrono::{Datelike, Days, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

// ---- Rank --------------------------------------------------------------------------------

/// The rank for a number of finished issues, with the next one and the issues it takes.
pub fn rank(issues: u32) -> (&'static str, Option<(&'static str, u32)>) {
    match issues {
        0..5 => ("Reader", Some(("Pull-Lister", 5))),
        5..20 => ("Pull-Lister", Some(("Collector", 20))),
        20..50 => ("Collector", Some(("Omnibus Reader", 50))),
        50..100 => ("Omnibus Reader", Some(("Archivist", 100))),
        _ => ("Archivist", None),
    }
}

// ---- Goal for the week -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unit {
    #[default]
    Issues,
    Pages,
}

impl Unit {
    pub const ALL: [Self; 2] = [Self::Issues, Self::Pages];

    pub fn label(self) -> &'static str {
        match self {
            Self::Issues => "issues",
            Self::Pages => "pages",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Goal {
    pub on: bool,
    pub unit: Unit,
    /// Each unit keeps its own number.
    pub issues: u32,
    pub pages: u32,
}

impl Default for Goal {
    fn default() -> Self {
        Self {
            on: false,
            unit: Unit::Issues,
            issues: 3,
            pages: 100,
        }
    }
}

impl Goal {
    pub fn target(&mut self) -> &mut u32 {
        match self.unit {
            Unit::Issues => &mut self.issues,
            Unit::Pages => &mut self.pages,
        }
    }

    /// What was read towards the goal in the week of the given day, and how much it takes.
    pub fn progress(mut self, log: &Log, date: NaiveDate) -> (u32, u32) {
        let week = week_of(log, date);
        let done = match self.unit {
            Unit::Issues => week.issues,
            Unit::Pages => week.pages,
        };
        (done, (*self.target()).max(1))
    }

    pub fn reached(self, log: &Log, date: NaiveDate) -> bool {
        let (done, target) = self.progress(log, date);
        self.on && done >= target
    }
}

pub fn monday_of(date: NaiveDate) -> NaiveDate {
    date - Days::new(u64::from(date.weekday().num_days_from_monday()))
}

fn week_of(log: &Log, date: NaiveDate) -> Day {
    let monday = monday_of(date);
    sum(log, monday, monday + Days::new(6))
}

fn sum(log: &Log, from: NaiveDate, to: NaiveDate) -> Day {
    let mut total = Day::default();
    for (_, day) in log.days.range(from..=to) {
        total.add(day);
    }
    total
}

// ---- Finished folders --------------------------------------------------------------------

/// A folder whose comics were all read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub folder: PathBuf,
    pub issues: usize,
    /// When the last one was finished.
    pub date: NaiveDate,
}

impl Run {
    pub fn name(&self) -> String {
        self.folder
            .file_name()
            .unwrap_or(self.folder.as_os_str())
            .to_string_lossy()
            // Some names begin with signs that the font does not have.
            .trim_start_matches(|c: char| !c.is_ascii() && !c.is_alphanumeric())
            .to_owned()
    }
}

/// How many comics a folder holds, if all of them are among the finished ones. A single comic
/// is not a series.
pub fn completed_run(folder: &Path, finished: &BTreeSet<String>) -> Option<usize> {
    let mut comics = BTreeSet::new();
    for file in std::fs::read_dir(folder).ok()?.flatten() {
        let path = file.path();
        let extension = path.extension().unwrap_or_default().to_string_lossy();
        if !matches!(
            extension.to_ascii_lowercase().as_str(),
            "cbz" | "cbr" | "cb7" | "epub"
        ) {
            continue;
        }
        let data = file.metadata().ok()?;
        if data.is_file() {
            let id = comic_id_of(&path, &file.file_name().to_string_lossy(), data.len());
            if !finished.contains(&id) {
                return None;
            }
            comics.insert(id);
        }
    }
    (comics.len() >= 2).then_some(comics.len())
}

// ---- Milestones --------------------------------------------------------------------------

const STREAK: usize = 7;
const PAGES: u32 = 1000;
const WEEKEND_PAGES: u32 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Milestone {
    FirstIssue,
    Streak,
    Pages,
    Series,
    Weekend,
    Bedtime,
    Panels,
    Translated,
}

impl Milestone {
    pub const ALL: [Self; 8] = [
        Self::FirstIssue,
        Self::Streak,
        Self::Pages,
        Self::Series,
        Self::Weekend,
        Self::Bedtime,
        Self::Panels,
        Self::Translated,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::FirstIssue => "First Issue",
            Self::Streak => "7-Day Streak",
            Self::Pages => "1,000 Pages",
            Self::Series => "Series Finisher",
            Self::Weekend => "Weekend Marathon",
            Self::Bedtime => "Bedtime Discipline",
            Self::Panels => "Panel Explorer",
            Self::Translated => "Polyglot",
        }
    }

    pub fn task(self) -> &'static str {
        match self {
            Self::FirstIssue => "Finish a comic",
            Self::Streak => "Read on 7 days in a row",
            Self::Pages => "Read 1,000 pages",
            Self::Series => "Finish all comics in one folder",
            Self::Weekend => "Read more than 50 pages on one weekend",
            Self::Bedtime => "Read in the evening and stop before bedtime",
            Self::Panels => "Read a whole comic with Guided or Panels on",
            Self::Translated => "Read a translated page",
        }
    }

    /// How far the reader is with those that take long.
    pub fn progress(self, log: &Log, today: NaiveDate) -> Option<String> {
        match self {
            Self::Streak => Some(format!("{} / {STREAK} days", log.streaks(today).1)),
            Self::Pages => {
                let pages = log
                    .days
                    .values()
                    .fold(0u32, |all, d| all.saturating_add(d.pages));
                Some(format!("{pages} / 1,000 pages"))
            }
            _ => None,
        }
    }
}

/// The day a milestone was reached, for those that follow from the log. The others are noted
/// while reading.
fn reached(
    milestone: Milestone,
    log: &Log,
    bedtime: Option<u16>,
    now: NaiveDateTime,
) -> Option<NaiveDate> {
    let mut days = log.days.iter();
    match milestone {
        Milestone::FirstIssue => days.find(|(_, d)| d.issues > 0).map(|(date, _)| *date),
        Milestone::Pages => {
            let mut pages = 0;
            days.find(|(_, d)| {
                pages += d.pages;
                pages >= PAGES
            })
            .map(|(date, _)| *date)
        }
        Milestone::Streak => {
            let read = |date: NaiveDate| log.days.get(&date).is_some_and(|d| d.pages > 0);
            days.map(|(date, _)| *date)
                .find(|&date| (0..STREAK as u64).all(|back| read(date - Days::new(back))))
        }
        Milestone::Weekend => days.map(|(date, _)| *date).find(|&date| {
            let saturday = monday_of(date) + Days::new(5);
            date >= saturday && sum(log, saturday, date).pages > WEEKEND_PAGES
        }),
        Milestone::Bedtime => {
            let bedtime = bedtime?;
            log.diary
                .keys()
                .copied()
                .find(|&date| stopped_in_time(log, date, bedtime, now))
        }
        Milestone::Series => log.runs.iter().map(|r| r.date).min(),
        Milestone::Panels | Milestone::Translated => None,
    }
}

/// Whether there was reading in the evening of a day, and none after bedtime. Bedtime may be
/// after midnight.
fn stopped_in_time(log: &Log, date: NaiveDate, bedtime: u16, now: NaiveDateTime) -> bool {
    let next = u64::from(bedtime < 12 * 60);
    let bedtime =
        (date + Days::new(next)).and_time(NaiveTime::MIN) + TimeDelta::minutes(i64::from(bedtime));
    if now < bedtime {
        return false; // There is still time to go on reading.
    }
    let (evening, night) = (bedtime - TimeDelta::hours(3), bedtime + TimeDelta::hours(4));
    let mut read = false;
    for (start, end) in sessions(log, date, date + Days::new(1)) {
        if end > bedtime && start < night {
            return false;
        }
        read |= end > evening && end <= bedtime;
    }
    read
}

// ---- Personal bests ----------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bests {
    /// Most pages read in a day, and that day.
    pub pages: u32,
    pub day: NaiveDate,
    /// Seconds of the longest session.
    pub session: u32,
}

/// Start and end of the sessions from one day to another, those past midnight in one piece.
fn sessions(log: &Log, from: NaiveDate, to: NaiveDate) -> Vec<(NaiveDateTime, NaiveDateTime)> {
    let mut all: Vec<(NaiveDateTime, NaiveDateTime)> = Vec::new();
    for (date, diary) in log.diary.range(from..=to) {
        let midnight = date.and_time(NaiveTime::MIN);
        let at = |s: u32| midnight + TimeDelta::seconds(i64::from(s));
        let mut today: Vec<_> = diary
            .sessions
            .iter()
            .map(|s| (at(s.start), at(s.end)))
            .collect();
        today.sort_unstable();
        for (start, end) in today {
            match all.last_mut() {
                Some(last) if last.1 == start && start == midnight => last.1 = end,
                _ => all.push((start, end)),
            }
        }
    }
    all
}

pub fn bests(log: &Log) -> Bests {
    let mut bests = Bests::default();
    for (date, day) in &log.days {
        if day.pages > bests.pages {
            (bests.pages, bests.day) = (day.pages, *date);
        }
    }
    if let (Some((first, _)), Some((last, _))) =
        (log.diary.first_key_value(), log.diary.last_key_value())
    {
        // A session goes on over short pauses, which are no reading: it cannot be longer than
        // what was read on its days.
        let read_on = |date: NaiveDate| log.days.get(&date).map_or(0.0, |day| day.seconds);
        let length = |(start, end): &(NaiveDateTime, NaiveDateTime)| {
            let (first, last) = (start.date(), (*end - TimeDelta::seconds(1)).date());
            let mut read = read_on(first);
            if last != first {
                read += read_on(last);
            }
            ((*end - *start).num_seconds() as f64).min(read.ceil()) as u32
        };
        let all = sessions(log, *first, *last);
        bests.session = all.iter().map(length).max().unwrap_or(0);
    }
    bests
}

/// What the reading window tells about the time since it was last open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct News {
    pub best_day: bool,
    pub longest_session: bool,
}

/// Notes milestones and records reached since the last time.
pub fn look_back(log: &mut Log, bedtime: Option<u16>, now: NaiveDateTime) -> News {
    for milestone in Milestone::ALL {
        if !log.milestones.contains_key(&milestone)
            && let Some(date) = reached(milestone, log, bedtime, now)
        {
            log.milestones.insert(milestone, date);
        }
    }
    let bests = bests(log);
    let seen = log.seen_bests.replace(bests).unwrap_or(bests);
    // The very first one does not beat anything.
    News {
        best_day: seen.pages > 0 && bests.pages > seen.pages,
        longest_session: seen.session > 0 && bests.session > seen.session,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reading::{Diary, Session};

    /// 2 March 2026 is a Monday.
    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, d).unwrap()
    }

    fn log(days: &[(u32, u32, u32)]) -> Log {
        let mut log = Log::default();
        for &(d, pages, issues) in days {
            let entry = log.days.entry(day(d)).or_default();
            (entry.pages, entry.issues) = (pages, issues);
        }
        log
    }

    fn session(log: &mut Log, d: u32, start: u32, end: u32) {
        let diary: &mut Diary = log.diary.entry(day(d)).or_default();
        diary.sessions.push(Session {
            start: start * 60,
            end: end * 60,
            comics: Vec::new(),
        });
    }

    fn noon(d: u32) -> NaiveDateTime {
        day(d).and_hms_opt(12, 0, 0).unwrap()
    }

    #[test]
    fn ranks_follow_each_other() {
        assert_eq!(rank(0).0, "Reader");
        for issues in 0..100 {
            let (_, next) = rank(issues);
            let (name, at) = next.unwrap();
            assert!(at > issues);
            assert_eq!(rank(at).0, name);
        }
        assert_eq!(rank(100), ("Archivist", None));
    }

    #[test]
    fn the_goal_counts_from_monday_to_sunday() {
        let log = log(&[(1, 90, 5), (2, 10, 1), (8, 20, 2), (9, 70, 1)]);
        let mut goal = Goal {
            on: true,
            ..Goal::default()
        };
        assert_eq!(goal.progress(&log, day(5)), (3, 3));
        assert!(goal.reached(&log, day(2)) && goal.reached(&log, day(8)));
        assert!(!goal.reached(&log, day(9)));
        goal.unit = Unit::Pages;
        assert_eq!(goal.progress(&log, day(8)), (30, 100));
        goal.on = false;
        goal.pages = 10;
        assert!(!goal.reached(&log, day(8)));
    }

    #[test]
    fn milestones_know_their_day() {
        // Seven days in a row, then a weekend with 26 and 25 pages.
        let mut pages: Vec<_> = (1..=7).map(|d| (d, 10, u32::from(d == 3))).collect();
        pages.extend([(14, 26, 0), (15, 25, 0), (20, 900, 0)]);
        let mut log = log(&pages);
        look_back(&mut log, None, noon(21));
        assert_eq!(log.milestones[&Milestone::FirstIssue], day(3));
        assert_eq!(log.milestones[&Milestone::Streak], day(7));
        assert_eq!(log.milestones[&Milestone::Weekend], day(15));
        assert_eq!(log.milestones[&Milestone::Pages], day(20));
        assert_eq!(log.milestones.len(), 4);
    }

    #[test]
    fn bedtime_is_kept_by_stopping_before_it() {
        let hm = |h: u32, m: u32| h * 60 + m;
        let bedtime = 23 * 60;
        let mut log = Log::default();
        // In the morning only.
        session(&mut log, 2, hm(8, 0), hm(9, 0));
        assert!(!stopped_in_time(&log, day(2), bedtime, noon(5)));
        // Gone on after bedtime, or again after midnight.
        session(&mut log, 3, hm(22, 0), hm(23, 10));
        assert!(!stopped_in_time(&log, day(3), bedtime, noon(5)));
        session(&mut log, 4, hm(21, 0), hm(22, 0));
        assert!(stopped_in_time(&log, day(4), bedtime, noon(5)));
        assert!(!stopped_in_time(&log, day(4), bedtime, noon(4)), "not yet");
        session(&mut log, 5, hm(0, 30), hm(0, 50));
        assert!(!stopped_in_time(&log, day(4), bedtime, noon(5)));
        // Bedtime after midnight.
        assert!(stopped_in_time(&log, day(4), 60, noon(5)));
    }

    #[test]
    fn only_beaten_records_are_new() {
        let mut log = log(&[(2, 30, 0)]);
        session(&mut log, 2, 23 * 60 + 50, 24 * 60);
        log.days.entry(day(2)).or_default().seconds = 600.0;
        assert_eq!(look_back(&mut log, None, noon(3)), News::default());
        // Goes on past midnight.
        session(&mut log, 3, 0, 20);
        let third = log.days.entry(day(3)).or_default();
        (third.pages, third.seconds) = (30, 1200.0);
        let news = look_back(&mut log, None, noon(3));
        assert!(news.longest_session && !news.best_day);
        let seen = log.seen_bests.unwrap();
        assert_eq!((seen.day, seen.session), (day(2), 30 * 60));
        assert_eq!(look_back(&mut log, None, noon(3)), News::default());
        log.days.entry(day(3)).or_default().pages = 31;
        assert!(look_back(&mut log, None, noon(3)).best_day);
        // Pauses are no reading.
        log.days.entry(day(3)).or_default().seconds = 60.0;
        assert_eq!(bests(&log).session, 660);
    }

    #[test]
    fn a_run_needs_every_comic_of_the_folder() {
        let folder = std::env::temp_dir().join(format!("paneltrail-runs-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("more")).unwrap();
        let mut finished = BTreeSet::new();
        for (name, size) in [("one.cbz", 1), ("two.CBR", 2), ("notes.txt", 3)] {
            std::fs::write(folder.join(name), vec![0; size]).unwrap();
        }
        finished.insert(comic_id_of(Path::new("one.cbz"), "one.cbz", 1));
        assert_eq!(completed_run(&folder, &finished), None);
        finished.insert(comic_id_of(Path::new("two.CBR"), "two.CBR", 2));
        assert_eq!(completed_run(&folder, &finished), Some(2));
        std::fs::remove_file(folder.join("two.CBR")).unwrap();
        assert_eq!(completed_run(&folder, &finished), None, "one is no series");
        let _ = std::fs::remove_dir_all(folder);
    }
}
