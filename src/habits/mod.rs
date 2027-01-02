//! The reading window: time left in the open comic, whether it fits before bedtime, and a
//! calendar of what was read in the past year, with a diary of each day and the usual hours.

use crate::lang::{self, tr};
use crate::reading::{Day, Estimate, Log};
use crate::rewards::{self, Goal, Milestone, News};
use crate::state::AppSettings;
use chrono::{Datelike, Days, Local, NaiveDate};
use egui::{Align2, RichText, Vec2};

mod calendar;
mod goals;
mod words;
use calendar::{draw_months, top_value};
pub use goals::draw_goal;
use goals::{draw_bars, draw_goal_progress, draw_milestones, draw_new, draw_rank, draw_runs};
pub use words::short_text;
use words::{about, count, duration, habit, hours, pace, pages_text, summary, verdict};

const CELL: f32 = 11.0;
const STEP: f32 = CELL + 3.0;
const WEEKDAYS_WIDTH: f32 = 34.0;
const MONTHS_HEIGHT: f32 = 18.0;
const MOST_WEEKS: usize = 53;

const BARS_HEIGHT: f32 = 120.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Measure {
    #[default]
    Pages,
    Issues,
    Minutes,
}

impl Measure {
    const ALL: [Self; 3] = [Self::Pages, Self::Issues, Self::Minutes];

    fn label(self) -> &'static str {
        match self {
            Self::Pages => "Pages",
            Self::Issues => "Finished issues",
            Self::Minutes => "Minutes",
        }
    }

    fn of(self, day: &Day) -> u32 {
        match self {
            Self::Pages => day.pages,
            Self::Issues => day.issues,
            Self::Minutes => (day.seconds / 60.0).round() as u32,
        }
    }
}

/// The days whose hours are shown.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Week {
    #[default]
    All,
    Workdays,
    Weekend,
}

impl Week {
    const ALL: [Self; 3] = [Self::All, Self::Workdays, Self::Weekend];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All days",
            Self::Workdays => "Monday to Friday",
            Self::Weekend => "Weekends",
        }
    }

    fn has(self, date: NaiveDate) -> bool {
        let weekend = date.weekday().num_days_from_monday() >= 5;
        match self {
            Self::All => true,
            Self::Workdays => !weekend,
            Self::Weekend => weekend,
        }
    }
}

/// The comic that is open, for the time that is left.
#[derive(Clone, Copy)]
pub struct Comic<'a> {
    pub name: &'a str,
    /// Counted from 1.
    pub page: usize,
    pub pages: usize,
    pub estimate: Option<Estimate>,
}

#[derive(Default)]
pub struct Window {
    pub open: bool,
    measure: Measure,
    /// Shows the hours of the day instead of the calendar.
    by_hour: bool,
    week: Week,
    /// The day whose diary is open.
    picked: Option<NaiveDate>,
    /// Whether that diary still has to be scrolled into view.
    reveal: bool,
    /// Records beaten since the window was last open.
    pub news: News,
}

impl Window {
    /// Says whether the settings of the stats are asked for.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        log: &Log,
        comic: Option<Comic>,
        settings: &mut AppSettings,
    ) -> bool {
        if !self.open {
            return false;
        }
        let screen = crate::theme::room(ctx);
        let strip = crate::theme::SCROLL_STRIP;
        let weeks = ((screen.width() - 70.0 - strip - WEEKDAYS_WIDTH) / STEP) as usize;
        let weeks = weeks.clamp(8, MOST_WEEKS);
        let width = WEEKDAYS_WIDTH + weeks as f32 * STEP;
        let mut open = true;
        let mut closed = false;
        let mut options = false;
        egui::Window::new(tr("Stats"))
            .open(&mut open)
            .collapsible(false)
            .auto_sized()
            // Hung from the top, so that the calendar stays in place when a day is opened below it.
            .anchor(Align2::CENTER_TOP, Vec2::ZERO)
            .constrain_to(screen)
            .show(ctx, |ui| {
                ui.set_width(width + strip);
                let crossed = crate::theme::wide_cross(ui);
                egui::ScrollArea::both()
                    .max_width((screen.width() - 40.0).max(200.0))
                    .max_height((screen.height() - 156.0).max(150.0))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        draw_time_left(ui, comic, settings);
                        ui.add_space(8.0);
                        self.draw_calendar(ui, log, weeks, settings.weekly_goal);
                        ui.separator();
                        ui.checkbox(&mut settings.track_reading, tr("Keep count of what I read"))
                            .on_hover_text(
                                tr("Pages, finished comics and reading time are written to \
                                 config/paneltrail_reading.json next to the program and sent nowhere."),
                            );
                    });
                // In a row of its own height, or it would take all the room the window may have.
                ui.horizontal(|ui| {
                    options = ui.button(tr("Bedtime and weekly goal...")).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        closed = ui.button(tr("Close (Esc)")).clicked();
                    });
                });
                closed |= crossed;
            });
        self.open = open && !closed;
        options
    }

    fn draw_calendar(&mut self, ui: &mut egui::Ui, log: &Log, weeks: usize, goal: Goal) {
        let today = Local::now().date_naive();
        let start = rewards::monday_of(today) - Days::new(7 * (weeks as u64 - 1));

        let mut total = Day::default();
        let mut days_read = 0;
        // All there is, and not only the weeks that the window has room for.
        for (_, day) in log.days.range(..=today) {
            total.add(day);
            days_read += usize::from(day.pages > 0);
        }
        self.draw_numbers(ui, log, &total, today);
        if goal.on {
            draw_goal_progress(ui, log, goal);
        }
        ui.add_space(8.0);
        self.draw_measure_picker(ui);
        ui.add_space(4.0);

        if self.by_hour {
            self.draw_hours(ui, log, start, today);
            return;
        }
        let values = log
            .days
            .range(start..=today)
            .map(|(_, d)| self.measure.of(d));
        let top = top_value(values.collect());
        if let Some(date) = self.draw_heatmap(ui, log, start, today, weeks, top, goal) {
            self.picked = (self.picked != Some(date)).then_some(date);
            self.reveal = true;
        }
        self.draw_legend(ui, top);
        if let Some(date) = self.picked.filter(|d| (start..=today).contains(d)) {
            self.draw_day(ui, log, date);
        } else if days_read > 0 {
            ui.label(
                RichText::new(tr("Click a day to see when and what you read."))
                    .small()
                    .weak(),
            );
        }

        if days_read > 0 {
            let mut days = log.days.iter().filter(|(_, day)| day.pages > 0);
            let first = days.next().map_or(start, |(date, _)| *date);
            self.draw_records(ui, log, &total, days_read, (first, today));
        }
        draw_more(ui, log, today, days_read);
    }

    /// The three numbers that matter most.
    fn draw_numbers(&self, ui: &mut egui::Ui, log: &Log, total: &Day, today: NaiveDate) {
        let mut week = Day::default();
        for (_, day) in log.days.range(rewards::monday_of(today)..=today) {
            week.add(day);
        }
        let (streak, _) = log.streaks(today);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 40.0;
            for (value, label) in [
                (
                    week.pages as usize,
                    lang::counted(
                        week.pages as usize,
                        ("page this week", "pages this week"),
                        [
                            "strona w tym tygodniu",
                            "strony w tym tygodniu",
                            "stron w tym tygodniu",
                        ],
                    ),
                ),
                (
                    total.issues as usize,
                    lang::counted(
                        total.issues as usize,
                        ("finished issue", "finished issues"),
                        [
                            "przeczytany zeszyt",
                            "przeczytane zeszyty",
                            "przeczytanych zeszytów",
                        ],
                    ),
                ),
                (
                    streak as usize,
                    lang::counted(
                        streak as usize,
                        ("day in a row", "days in a row"),
                        ["dzień z rzędu", "dni z rzędu", "dni z rzędu"],
                    ),
                ),
            ] {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let value = RichText::new(value.to_string()).size(20.0);
                    ui.label(value.family(crate::theme::semibold()));
                    ui.label(RichText::new(label).small().weak());
                });
            }
        });
    }

    /// The bests, and all that was read since `start`. Open if there is a new best.
    fn draw_records(
        &self,
        ui: &mut egui::Ui,
        log: &Log,
        total: &Day,
        days_read: usize,
        (start, today): (NaiveDate, NaiveDate),
    ) {
        let news = self.news.best_day || self.news.longest_session;
        egui::CollapsingHeader::new(tr("Records"))
            .id_salt(("records", news))
            .default_open(news)
            .show(ui, |ui| {
                let issues = log.days.values();
                draw_rank(ui, issues.fold(0, |all, d| all.saturating_add(d.issues)));
                let (_, longest) = log.streaks(today);
                let bests = rewards::bests(log);
                let best_day = match bests.pages {
                    0 => "best day".to_owned(),
                    _ => format!("best day ({})", lang::day_short(bests.day)),
                };
                let since = format!("Since {}", lang::day(start));
                ui.label(RichText::new(tr(since)).small().weak());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 24.0;
                    for (value, label, new) in [
                        (
                            total.pages.to_string(),
                            lang::counted(
                                total.pages as usize,
                                ("page", "pages"),
                                ["strona", "strony", "stron"],
                            ),
                            false,
                        ),
                        (duration(total.seconds), "reading", false),
                        (
                            days_read.to_string(),
                            lang::counted(
                                days_read,
                                ("day with reading", "days with reading"),
                                ["dzień z czytaniem", "dni z czytaniem", "dni z czytaniem"],
                            ),
                            false,
                        ),
                        (longest.to_string(), "longest streak", false),
                        (
                            count(bests.pages as usize, "page"),
                            &best_day,
                            self.news.best_day,
                        ),
                        (
                            duration(f64::from(bests.session)),
                            "longest session",
                            self.news.longest_session,
                        ),
                    ] {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                crate::theme::strong(ui, tr(value));
                                if new {
                                    draw_new(ui);
                                }
                            });
                            ui.label(RichText::new(tr(label)).small().weak());
                        });
                    }
                });
            });
    }

    fn draw_measure_picker(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(tr("Show:"));
            for measure in Measure::ALL {
                let chosen = !self.by_hour && self.measure == measure;
                if ui.selectable_label(chosen, tr(measure.label())).clicked() {
                    self.measure = measure;
                    self.by_hour = false;
                }
            }
            if ui
                .selectable_label(self.by_hour, tr("Time of day"))
                .on_hover_text(tr("At which hours you read"))
                .clicked()
            {
                self.by_hour = true;
            }
        });
    }

    /// What was read on one day, and when.
    fn draw_day(&mut self, ui: &mut egui::Ui, log: &Log, date: NaiveDate) {
        let day = log.days.get(&date).copied().unwrap_or_default();
        ui.add_space(4.0);
        let frame = egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                crate::theme::strong(ui, lang::day_long(date));
                ui.label(RichText::new(summary(&day)).weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("Hide")).clicked() {
                        self.picked = None;
                    }
                });
            });
            let sessions = log.diary.get(&date).map_or(&[][..], |d| &d.sessions);
            if sessions.is_empty() {
                ui.label(tr(
                    "Hours and comics were not written down yet on this day.",
                ));
            }
            for (i, session) in sessions.iter().enumerate() {
                if i > 0 {
                    ui.add_space(2.0);
                }
                ui.horizontal_top(|ui| {
                    ui.scope(|ui| {
                        ui.set_min_width(82.0);
                        crate::theme::strong(ui, tr(hours(session.start, session.end)));
                    });
                    ui.vertical(|ui| {
                        for read in &session.comics {
                            let text = format!("{}: {}", read.name, pages_text(&read.pages));
                            ui.add(egui::Label::new(text).wrap());
                        }
                    });
                });
            }
        });
        // The diary makes the window longer, maybe more than fits.
        if std::mem::take(&mut self.reveal) {
            frame.response.scroll_to_me(None);
        }
    }

    /// Minutes read in each hour of the day.
    fn draw_hours(&mut self, ui: &mut egui::Ui, log: &Log, start: NaiveDate, today: NaiveDate) {
        let diary = || log.diary.range(start..=today).map(|(date, d)| (*date, d));
        if let Some(habit) = habit(diary()) {
            ui.label(
                RichText::new(tr(habit))
                    .size(16.0)
                    .family(crate::theme::semibold()),
            );
        }
        ui.horizontal(|ui| {
            for week in Week::ALL {
                ui.selectable_value(&mut self.week, week, tr(week.label()));
            }
        });
        let mut minutes = [0.0; 24];
        for (_, day) in diary().filter(|(date, _)| self.week.has(*date)) {
            for (sum, seconds) in minutes.iter_mut().zip(day.hours) {
                *sum += seconds / 60.0;
            }
        }
        draw_bars(ui, &minutes);
        let total: f64 = minutes.iter().sum();
        let text = match log.diary.keys().next() {
            None => {
                "Hours are written down from now on. Read a few pages and come back.".to_owned()
            }
            Some(_) if total == 0.0 => "Nothing read on these days.".to_owned(),
            Some(first) => format!(
                "Minutes of reading in each hour, {} in all since {}",
                duration(total * 60.0),
                lang::day((*first).max(start))
            ),
        };
        ui.label(RichText::new(tr(text)).small().weak());
    }
}

fn draw_time_left(ui: &mut egui::Ui, comic: Option<Comic>, settings: &AppSettings) {
    let Some(comic) = comic else {
        ui.label(RichText::new(tr("Open a comic to see how long the rest of it takes.")).weak());
        return;
    };
    let estimate = comic.estimate.filter(|_| settings.track_reading);
    if let Some(estimate) = &estimate {
        let left = RichText::new(tr(format!("{} left", about(estimate.seconds))));
        let left = ui.label(left.size(28.0).family(crate::theme::semibold()));
        left.on_hover_text(tr(format!(
            "{} to go at your pace of {} a page",
            count(estimate.pages_left, "page"),
            pace(estimate.seconds_per_page)
        )));
    }
    let page = tr(format!("Page {} of {}", comic.page, comic.pages));
    ui.label(RichText::new(format!("{} · {page}", comic.name)).weak());
    if !settings.track_reading {
        ui.label(tr(
            "The time left needs the count of what you read, see below.",
        ));
    } else if let Some(estimate) = &estimate {
        if let Some(verdict) = verdict(estimate, settings) {
            ui.label(tr(verdict));
        }
    } else {
        ui.label(tr("Read a few pages to see how long the rest takes."));
    }
}

/// When the reader goes to sleep, for the settings.
pub fn draw_bedtime(ui: &mut egui::Ui, settings: &mut AppSettings) {
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut settings.bedtime_on, tr("Bedtime at"))
            .on_hover_text(tr(
                "The stats tell whether the comic can be finished before it",
            ));
        let (mut hour, mut minute) = (settings.bedtime / 60, settings.bedtime % 60);
        ui.add_enabled_ui(settings.bedtime_on, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for (value, last, speed) in [(&mut hour, 23, 0.1), (&mut minute, 59, 0.3)] {
                    ui.add(
                        egui::DragValue::new(value)
                            .range(0..=last)
                            .speed(speed)
                            .custom_formatter(|n, _| format!("{n:02.0}")),
                    );
                    if last == 23 {
                        ui.label(tr(":"));
                    }
                }
            });
        });
        settings.bedtime = hour.min(23) * 60 + minute.min(59);
    });
}

/// Months, milestones and runs, or a word on how pages count when nothing was read.
fn draw_more(ui: &mut egui::Ui, log: &Log, today: NaiveDate, days_read: usize) {
    if days_read == 0 {
        ui.label(
            RichText::new(tr(
                "Nothing counted yet. A page counts once it has been open for two seconds.",
            ))
            .weak(),
        );
    } else {
        egui::CollapsingHeader::new(tr("Month by month"))
            .default_open(false)
            .show(ui, |ui| draw_months(ui, log));
        let (reached, all) = (log.milestones.len(), Milestone::ALL.len());
        egui::CollapsingHeader::new(tr(format!("Milestones ({reached} / {all})")))
            .id_salt("milestones")
            .default_open(false)
            .show(ui, |ui| draw_milestones(ui, log, today));
        egui::CollapsingHeader::new(tr(format!("Completed runs ({})", log.runs.len())))
            .id_salt("completed_runs")
            .default_open(false)
            .show(ui, |ui| draw_runs(ui, log));
    }
}

#[cfg(test)]
mod tests {
    use super::calendar::{level, range};
    use super::goals::grid_step;
    use super::*;
    use crate::reading::Diary;

    #[test]
    fn legend_and_cells_agree() {
        for top in [4, 5, 7, 30, 101] {
            for step in 1..=4 {
                let (from, to) = range(step, top);
                assert!(from <= to);
                for value in from..=to {
                    assert_eq!(level(value, top), step, "{value} of {top}");
                }
            }
            assert_eq!(level(0, top), 0);
            assert_eq!(level(top * 10, top), 4);
        }
    }

    #[test]
    fn one_busy_day_does_not_fade_the_rest() {
        let mut values = vec![20; 30];
        values.push(500);
        assert_eq!(top_value(values), 20);
        assert_eq!(top_value(Vec::new()), 4);
    }

    #[test]
    fn the_diary_reads_well() {
        assert_eq!(hours(78_000, 80_100), "21:40\u{2013}22:15");
        assert_eq!(hours(86_370, 86_400), "23:59\u{2013}24:00");
        assert_eq!(hours(60, 70), "00:01");
        assert_eq!(pages_text(&[(4, 4)]), "page 5");
        assert_eq!(pages_text(&[(0, 10), (13, 13)]), "pages 1\u{2013}11, 14");
    }

    #[test]
    fn the_habit_needs_enough_reading() {
        // 2 March 2026 is a Monday.
        let day = |d: u32, hour: usize, minutes: f64| {
            let mut diary = Diary::default();
            diary.hours[hour] = minutes * 60.0;
            (NaiveDate::from_ymd_opt(2026, 3, d).unwrap(), diary)
        };
        let told = |days: &[(NaiveDate, Diary)]| habit(days.iter().map(|(date, d)| (*date, d)));
        assert_eq!(told(&[day(2, 23, 300.0)]), None);
        let owl = told(&[day(2, 23, 60.0), day(3, 0, 30.0), day(4, 13, 10.0)]).unwrap();
        assert!(owl.contains("night owl") && owl.contains("90%"), "{owl}");
        let weekend = told(&[day(7, 14, 60.0), day(8, 15, 30.0), day(4, 13, 10.0)]).unwrap();
        assert_eq!(
            weekend,
            "You read mostly on weekend afternoons (90% of your reading time)"
        );
        let evening = told(&[day(2, 19, 60.0), day(3, 20, 30.0), day(4, 13, 10.0)]).unwrap();
        assert_eq!(
            evening,
            "You read mostly in the evening (90% of your reading time)"
        );
    }

    #[test]
    fn the_grid_leaves_room_for_the_highest_bar() {
        assert_eq!(grid_step(0.0), 1.0);
        assert_eq!(grid_step(4.5), 2.0);
        assert_eq!(grid_step(20.0), 5.0);
        assert_eq!(grid_step(21.0), 10.0);
    }

    #[test]
    fn times_read_well() {
        assert_eq!(about(14.2 * 60.0), "~14 min");
        assert_eq!(about(20.0), "Less than a minute");
        assert_eq!(duration(65.0 * 60.0), "1 h 5 min");
        assert_eq!(pace(92.0), "1 min 32 s");
    }
}
