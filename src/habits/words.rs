//! Reading put in words: the usual hours, a day's summary, time left and the bedtime verdict.

use super::Week;
use crate::lang::{self, tr};
use crate::reading::{Bedtime, Day, Diary, Estimate};
use crate::state::AppSettings;
use chrono::{Local, NaiveDate, Timelike};

/// In a sentence, when most of the reading happens. `None` before there is enough to tell.
pub(super) fn habit<'a>(diary: impl Iterator<Item = (NaiveDate, &'a Diary)>) -> Option<String> {
    const LEAST_SECONDS: f64 = 30.0 * 60.0;
    const LEAST_DAYS: usize = 3;
    const PARTS: [(&str, &str); 4] = [
        ("at night", "nights"),
        ("in the morning", "mornings"),
        ("in the afternoon", "afternoons"),
        ("in the evening", "evenings"),
    ];
    let part = |hour: usize| match hour {
        5..12 => 1,
        12..18 => 2,
        18..22 => 3,
        _ => 0,
    };
    // Seconds by part of the day, on workdays and on weekends.
    let mut sums = [[0.0; 2]; 4];
    let mut days = 0;
    for (date, day) in diary {
        days += 1;
        for (hour, seconds) in day.hours.iter().enumerate() {
            sums[part(hour)][usize::from(Week::Weekend.has(date))] += seconds;
        }
    }
    let total: f64 = sums.iter().flatten().sum();
    if days < LEAST_DAYS || total < LEAST_SECONDS {
        return None;
    }
    let sum = |part: usize| sums[part][0] + sums[part][1];
    let best = (0..4).max_by(|&a, &b| sum(a).total_cmp(&sum(b)))?;
    let percent = |seconds: f64| (seconds / total * 100.0).round();
    let weekends = sums[best][1];
    let (when, plural) = PARTS[best];
    let (text, share) = if weekends > total / 2.0 {
        (
            format!("You read mostly on weekend {plural}"),
            percent(weekends),
        )
    } else if sum(best) < total * 0.4 {
        (
            format!("You read at all hours, a little more {when}"),
            percent(sum(best)),
        )
    } else if best == 0 {
        (
            "You are a night owl, reading mostly from 22:00 to 5:00".to_owned(),
            percent(sum(best)),
        )
    } else {
        (format!("You read mostly {when}"), percent(sum(best)))
    };
    Some(format!("{text} ({share}% of your reading time)"))
}

/// What was read on a day, in the language of the reader.
pub(super) fn summary(day: &Day) -> String {
    if *day == Day::default() {
        return tr("Nothing read");
    }
    let pages = lang::counted(
        day.pages as usize,
        ("page", "pages"),
        ["strona", "strony", "stron"],
    );
    let mut parts = vec![format!("{} {pages}", day.pages)];
    if day.issues > 0 {
        let issues = lang::counted(
            day.issues as usize,
            ("finished issue", "finished issues"),
            [
                "przeczytany zeszyt",
                "przeczytane zeszyty",
                "przeczytanych zeszytów",
            ],
        );
        parts.push(format!("{} {issues}", day.issues));
    }
    parts.push(match day.seconds {
        0.0..30.0 => tr("less than a minute"),
        seconds => duration(seconds),
    });
    parts.join(", ")
}

/// "21:40–22:15", from seconds since midnight.
pub(super) fn hours(start: u32, end: u32) -> String {
    let text = |s: u32| format!("{:02}:{:02}", s / 3600, s / 60 % 60);
    match (text(start), text(end)) {
        (start, end) if start == end => start,
        (start, end) => format!("{start}\u{2013}{end}"),
    }
}

/// "pages 1–11, 14", counted from 1, in the language of the reader.
pub(super) fn pages_text(pages: &[(usize, usize)]) -> String {
    let runs: Vec<_> = pages
        .iter()
        .map(|&(first, last)| match last - first {
            0 => (first + 1).to_string(),
            _ => format!("{}\u{2013}{}", first + 1, last + 1),
        })
        .collect();
    let one = matches!(pages, [(first, last)] if first == last);
    let count = if one { 1 } else { 2 };
    let thing = lang::counted(count, ("page", "pages"), ["strona", "strony", "strony"]);
    format!("{thing} {}", runs.join(", "))
}

/// "~14 min left, done 20 min before bedtime", for next to the page slider.
pub fn short_text(estimate: &Estimate, settings: &AppSettings) -> String {
    let left = format!("{} left", about(estimate.seconds));
    let minutes = |m: u32| duration(f64::from(m) * 60.0);
    match evening(estimate, settings) {
        Some(Bedtime::Fits { spare }) => format!("{left}, done {} before bedtime", minutes(spare)),
        Some(Bedtime::TooLong { late, .. }) => {
            format!("{left}, done {} past bedtime", minutes(late))
        }
        Some(Bedtime::Passed { .. }) => format!("{left}, bedtime has passed"),
        None => left,
    }
}

pub(super) fn verdict(estimate: &Estimate, settings: &AppSettings) -> Option<String> {
    let end = Local::now() + chrono::Duration::seconds(estimate.seconds as i64);
    let end = end.format("%H:%M");
    let minutes = |m: u32| duration(f64::from(m) * 60.0);
    Some(match evening(estimate, settings)? {
        Bedtime::Fits { spare } => format!(
            "You can finish before bedtime: done around {end}, with {} to spare.",
            minutes(spare)
        ),
        Bedtime::TooLong { late, pages } => format!(
            "Too long for tonight: done around {end}, {} past bedtime. {} in time.",
            minutes(late),
            match pages {
                0 => "Not even one page fits".to_owned(),
                1 => "About 1 page fits".to_owned(),
                n => format!("About {n} pages fit"),
            }
        ),
        Bedtime::Passed { since } => format!(
            "Bedtime was {} ago. Reading to the end takes until about {end}.",
            minutes(since)
        ),
    })
}

fn evening(estimate: &Estimate, settings: &AppSettings) -> Option<Bedtime> {
    if !settings.bedtime_on {
        return None;
    }
    estimate.bedtime(Local::now().num_seconds_from_midnight(), settings.bedtime)
}

pub(super) fn about(seconds: f64) -> String {
    if seconds < 60.0 {
        "Less than a minute".to_owned()
    } else {
        format!("~{}", duration(seconds))
    }
}

pub(super) fn duration(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round() as u64;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

pub(super) fn pace(seconds: f64) -> String {
    let seconds = seconds.round() as u64;
    if seconds < 60 {
        format!("{seconds} s")
    } else {
        format!("{} min {:02} s", seconds / 60, seconds % 60)
    }
}

pub(super) fn count(n: usize, thing: &str) -> String {
    format!("{n} {thing}{}", if n == 1 { "" } else { "s" })
}
