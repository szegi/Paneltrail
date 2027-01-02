//! Saved files that are still JSON, but hold what no version of the program writes: numbers at
//! their limits, dates at the ends of the calendar, empty and very long texts, lists that are
//! empty or far too long. They come from a disk that went bad in a lucky place, from editing by
//! hand, or from another program. Reading them and going on with them must not panic.

use super::{Dice, Troubles, tell, try_out, watch_panics};
use crate::reading::{Log, Shown, Tracker};
use crate::state::AppState;
use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Values that do not belong anywhere.
fn odd(dice: &mut Dice) -> Value {
    let dates = [NaiveDate::MIN, NaiveDate::MAX];
    match dice.roll(22) {
        0 => json!(0),
        1 => json!(-1),
        2 => json!(u64::MAX),
        3 => json!(i64::MIN),
        4 => json!(u32::MAX),
        5 => json!(u16::MAX),
        // Too large for an f32: it is read as infinity.
        6 => json!(1e39),
        7 => json!(-1e39),
        8 => json!(f64::MAX),
        9 => json!(1e-45),
        10 => json!(""),
        11 => json!("x".repeat(10_000)),
        12 => json!("../../.."),
        13 => json!("\u{0}"),
        14 => serde_json::to_value(dates[dice.roll(2)]).unwrap(),
        15 => json!("2026-02-30"),
        16 => Value::Null,
        17 => json!(true),
        18 => json!([]),
        19 => json!({}),
        20 => json!([u64::MAX, u64::MAX]),
        _ => json!(0.5),
    }
}

/// Keys of maps that do not belong anywhere either; dates are keys of the reading log.
fn odd_key(dice: &mut Dice) -> String {
    let dates = [NaiveDate::MIN, NaiveDate::MAX];
    match dice.roll(4) {
        0 => dates[dice.roll(2)].to_string(),
        1 => String::new(),
        2 => "9999-99-99".into(),
        _ => "x".repeat(1000),
    }
}

/// Changes about one value in `chance` of `value`, wherever it is. Lists grow by `room` items
/// at most, all together.
fn twist(value: &mut Value, dice: &mut Dice, chance: usize, room: &mut usize) {
    match value {
        Value::Object(fields) => {
            if dice.roll(chance) == 0
                && let Some(copy) = fields.values().next().cloned()
            {
                fields.insert(odd_key(dice), copy);
            }
            for field in fields.values_mut() {
                twist(field, dice, chance, room);
            }
        }
        Value::Array(items) => {
            for item in items.iter_mut() {
                twist(item, dice, chance, room);
            }
            // After the items are twisted, so that copies are not copied again.
            match dice.roll(chance * 2) {
                0 => items.clear(),
                1 if !items.is_empty() => {
                    let copy = items[0].clone();
                    let copies = (*room / size(&copy)).min(5_000);
                    *room -= copies * size(&copy);
                    items.extend(std::iter::repeat_n(copy, copies));
                }
                _ => {}
            }
        }
        _ => {
            if dice.roll(chance) == 0 {
                *value = odd(dice);
            }
        }
    }
}

/// The values in a value, itself included.
fn size(value: &Value) -> usize {
    1 + match value {
        Value::Object(fields) => fields.values().map(size).sum(),
        Value::Array(items) => items.iter().map(size).sum(),
        _ => 0,
    }
}

fn comics() -> Vec<PathBuf> {
    ["a.cbz", "Saga/b.cbz", "Saga/c.cbr", "", "d.pdf"]
        .iter()
        .map(PathBuf::from)
        .collect()
}

fn time(date: NaiveDate, seconds: f64) -> NaiveDateTime {
    date.and_hms_opt(21, 0, 0).unwrap() + chrono::TimeDelta::milliseconds((seconds * 1e3) as i64)
}

fn shown(path: &Path, page: usize, total: usize) -> Option<Shown<'_>> {
    Some(Shown {
        path,
        pages: vec![page, page + 1],
        total,
        readable: true,
        by_panel: page.is_multiple_of(2),
        translated: false,
    })
}

/// A log of a few evenings of reading, as the program writes it.
fn written_log() -> Log {
    let mut tracker = Tracker::in_memory(Log::default());
    let mut clock = 0.0;
    for day in 1..=4 {
        let date = NaiveDate::from_ymd_opt(2026, 3, day).unwrap();
        for (comic, path) in comics().iter().enumerate() {
            for page in 0..6 {
                for second in 0..20 {
                    let shown = shown(path, page * 2, 12 + comic);
                    tracker.tick(clock, time(date, clock), shown, second == 0);
                    clock += 1.0;
                }
            }
        }
        tracker.tick(clock, time(date, clock), None, false);
        clock += 3.0 * 3600.0;
    }
    tracker.log
}

/// What is done with the reading log: reading on, the time left, the records and rewards.
fn use_log(log: Log) {
    let today = NaiveDate::from_ymd_opt(2026, 3, 5).unwrap();
    // As the program has it after reading the file.
    let mut tracker = Tracker::in_memory(log);
    let log = &tracker.log;
    log.streaks(today);
    log.streaks(NaiveDate::MAX);
    crate::rewards::bests(log);
    let goal = crate::rewards::Goal::default();
    goal.progress(log, today);
    goal.reached(log, today);
    for milestone in crate::rewards::Milestone::ALL {
        milestone.progress(log, today);
    }
    let mut clock = 0.0;
    for path in comics() {
        for page in [0, 5, usize::MAX / 2] {
            for second in 0..4 {
                tracker.tick(
                    clock,
                    time(today, clock),
                    shown(&path, page, 12),
                    second == 0,
                );
                clock += 3.0;
            }
            let _ = tracker.estimate();
        }
    }
    tracker.tick(clock, time(today, clock), None, false);
    for bedtime in [None, Some(0), Some(23 * 60 + 59), Some(u16::MAX)] {
        tracker.look_back(bedtime, time(today, clock));
    }
    if let Some(estimate) = tracker.estimate() {
        estimate.bedtime(0, 23 * 60);
        estimate.bedtime(u32::MAX, u16::MAX);
    }
}

/// What is done with the state: places in comics, and the list of comics read.
fn use_state(state: AppState) {
    let mut history = state.history.clone();
    let mut paths = comics();
    paths.extend(history.entries.iter().map(|entry| entry.path.clone()));
    for path in &paths {
        history.start_of(path);
        history.page_of(path);
        // As the reader does when it opens the comic.
        let mut progress = crate::fog::Progress::new(history.reached_of(path));
        progress.visit(3, 2);
        progress.opened(usize::MAX);
    }
    let _ = history.listed().count();
    history.merge(state.history.clone(), true);
    for path in &paths {
        history.set_reached(path, usize::MAX);
        history.visit(path, usize::MAX, 3, false);
        history.visit(path, 2, 0, true);
        history.start_of(path);
    }
    history.forget(0);
    history.forget(usize::MAX);
    for entry in &history.entries {
        entry.name();
    }
}

/// A state as the program writes it, after reading a few comics.
fn written_state() -> AppState {
    let mut state = AppState::default();
    for (at, path) in comics().iter().enumerate() {
        state.history.visit(path, at * 3, 20 + at, at == 2);
    }
    state.last_file = Some(comics()[0].clone());
    state.last_page = 3;
    state.settings.library.folders = vec!["C:/comics".into(), "/mnt/comics".into()];
    state
}

#[test]
#[ignore = "takes a while and changes how panics are reported"]
fn odd_saved_files_are_survived() {
    let folder = std::env::temp_dir().join(format!("paneltrail-saved-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let state = serde_json::to_value(written_state()).unwrap();
    let log = serde_json::to_value(written_log()).unwrap();
    watch_panics();
    let mut troubles = Troubles::new();
    let mut dice = Dice(0x5eed);
    for turn in 0..400 {
        // From a single odd value to many.
        let chance = [3, 10, 40, 200][turn % 4];

        let mut twisted = state.clone();
        twist(&mut twisted, &mut dice, chance, &mut 50_000);
        let path = folder.join(format!("state-{turn}.json"));
        std::fs::write(&path, twisted.to_string()).unwrap();
        try_out(&mut troubles, &format!("state {turn}"), move || {
            use_state(AppState::read_at(&path));
        });

        let mut twisted = log.clone();
        twist(&mut twisted, &mut dice, chance, &mut 50_000);
        let text = twisted.to_string();
        try_out(&mut troubles, &format!("log {turn}"), move || {
            // A log that cannot be read is put aside, and reading starts over.
            if let Ok(log) = serde_json::from_str::<Log>(&text) {
                use_log(log);
            }
        });
    }
    for (at, log) in extreme_logs().into_iter().enumerate() {
        try_out(
            &mut troubles,
            &format!("extreme log {at}: {log}"),
            move || {
                if let Ok(log) = serde_json::from_value::<Log>(log) {
                    use_log(log);
                }
            },
        );
    }
    let _ = std::fs::remove_dir_all(folder);
    let _ = std::panic::take_hook();
    tell(&troubles);
    assert!(troubles.is_empty(), "{} kinds of trouble", troubles.len());
}

/// Logs with one thing each at the very end of what it can be.
fn extreme_logs() -> Vec<Value> {
    let (first, last) = (NaiveDate::MIN.to_string(), NaiveDate::MAX.to_string());
    let day = json!({ "pages": 3, "issues": 1, "seconds": 600.0 });
    let big_day = json!({ "pages": u32::MAX, "issues": u32::MAX, "seconds": 1e300 });
    let session = json!({ "start": u32::MAX - 5, "end": u32::MAX, "comics": [
        { "id": "x", "name": "x.cbz", "pages": [[usize::MAX, usize::MAX], [0, usize::MAX]] }
    ] });
    let diary = json!({ "sessions": [session], "hours": vec![1e39; 24] });
    let comic = json!({ "id": "x", "read": [0, usize::MAX], "by_panel": [usize::MAX],
        "times": [1e39, -1.0, 0.0, -1e39] });
    vec![
        json!({ "days": { &last: day } }),
        json!({ "days": { &first: day } }),
        json!({ "days": { &first: day, &last: day } }),
        json!({ "days": { "2026-03-04": big_day, "2026-03-05": big_day } }),
        json!({ "diary": { &last: diary } }),
        json!({ "diary": { "2026-03-05": diary } }),
        json!({ "comics": [comic], "times": [1e39, 1e39, 1e39, -1e39] }),
        json!({ "times": [0.0, 0.0, 0.0], "comics": [{ "id": "x", "times": [0.0] }] }),
        json!({ "milestones": { "Streak": last, "Bedtime": first } }),
        json!({ "runs": [{ "folder": "", "issues": usize::MAX, "date": last }] }),
        json!({ "counted": [last, [["x", usize::MAX]]] }),
        json!({ "seen_bests": { "pages": u32::MAX, "day": last, "session": u32::MAX } }),
    ]
}
