//! The reading window: time left in the open comic, whether it fits before bedtime, and a
//! calendar of what was read in the past year, with a diary of each day and the usual hours.

use crate::reading::{Day, Estimate, Log};
use crate::rewards::{self, Goal, Milestone, News};
use crate::state::AppSettings;
use chrono::{Datelike, Days, Local, NaiveDate};
use egui::{Align2, Color32, FontId, RichText, pos2, vec2};

mod goals;
mod words;
use goals::{draw_bars, draw_goal, draw_milestones, draw_new, draw_rank, draw_runs};
pub use words::short_text;
use words::{about, count, duration, habit, hours, pace, pages_text, summary, verdict};

const CELL: f32 = 11.0;
const STEP: f32 = CELL + 3.0;
const WEEKDAYS_WIDTH: f32 = 34.0;
const MONTHS_HEIGHT: f32 = 18.0;
const MOST_WEEKS: usize = 53;
/// One hue, from little to much, for light and for dark windows.
const LIGHT_STEPS: [u32; 4] = [0x84b9f3, 0x338ced, 0x1757ac, 0x0e3d7e];
const DARK_STEPS: [u32; 4] = [0x1757ac, 0x257de0, 0x6aabf1, 0xcce3fd];

const TOP_GAP: f32 = 40.0;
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
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        log: &Log,
        comic: Option<(&str, Option<Estimate>)>,
        settings: &mut AppSettings,
    ) {
        if !self.open {
            return;
        }
        let screen = ctx.content_rect();
        let weeks = ((screen.width() - 70.0 - WEEKDAYS_WIDTH) / STEP) as usize;
        let weeks = weeks.clamp(8, MOST_WEEKS);
        let width = WEEKDAYS_WIDTH + weeks as f32 * STEP;
        let mut open = true;
        let mut closed = false;
        egui::Window::new("Reading")
            .open(&mut open)
            .collapsible(false)
            .auto_sized()
            // Hung from the top, so that the calendar stays in place when a day is opened below it.
            .anchor(Align2::CENTER_TOP, vec2(0.0, TOP_GAP))
            .show(ctx, |ui| {
                ui.set_width(width);
                egui::ScrollArea::vertical()
                    .max_height((screen.height() - 120.0).max(150.0))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        draw_time_left(ui, log, comic, settings);
                        ui.separator();
                        self.draw_calendar(ui, log, weeks, settings.weekly_goal);
                        ui.separator();
                        ui.checkbox(&mut settings.track_reading, "Keep count of what I read")
                            .on_hover_text(
                                "Pages, finished comics and reading time are written to \
                                 config/paneltrail_reading.json next to the program and sent nowhere.",
                            );
                    });
                // In a row of its own height, or it would take all the room the window may have.
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        closed = ui.button("Close (Esc)").clicked();
                    });
                });
            });
        self.open = open && !closed;
    }

    fn draw_calendar(&mut self, ui: &mut egui::Ui, log: &Log, weeks: usize, goal: Goal) {
        let today = Local::now().date_naive();
        let start = rewards::monday_of(today) - Days::new(7 * (weeks as u64 - 1));

        let mut total = Day::default();
        let mut days_read = 0;
        for (_, day) in log.days.range(start..=today) {
            total.add(day);
            days_read += usize::from(day.pages > 0);
        }
        let (streak, longest) = log.streaks(today);
        ui.label(
            RichText::new(format!("Since {}", start.format("%-d %B %Y")))
                .small()
                .weak(),
        );
        let bests = rewards::bests(log);
        let best_day = match bests.pages {
            0 => "best day".to_owned(),
            _ => format!("best day ({})", bests.day.format("%-d %b")),
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 20.0;
            for (value, label, new) in [
                (total.pages.to_string(), "pages", false),
                (total.issues.to_string(), "finished issues", false),
                (duration(total.seconds), "reading", false),
                (days_read.to_string(), "days with reading", false),
                (streak.to_string(), "days in a row", false),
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
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        ui.label(RichText::new(value).size(18.0).strong());
                        if new {
                            draw_new(ui);
                        }
                    });
                    ui.label(RichText::new(label).small().weak());
                });
            }
        });
        draw_rank(ui, log.days.values().map(|d| d.issues).sum());
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Show:");
            for measure in Measure::ALL {
                let chosen = !self.by_hour && self.measure == measure;
                if ui.selectable_label(chosen, measure.label()).clicked() {
                    self.measure = measure;
                    self.by_hour = false;
                }
            }
            if ui
                .selectable_label(self.by_hour, "Time of day")
                .on_hover_text("At which hours you read")
                .clicked()
            {
                self.by_hour = true;
            }
        });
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
                RichText::new("Click a day to see when and what you read.")
                    .small()
                    .weak(),
            );
        }

        if days_read == 0 {
            ui.label(
                RichText::new(
                    "Nothing counted yet. A page counts once it has been open for two seconds.",
                )
                .weak(),
            );
        } else {
            egui::CollapsingHeader::new("Month by month")
                .default_open(false)
                .show(ui, |ui| draw_months(ui, log));
            let (reached, all) = (log.milestones.len(), Milestone::ALL.len());
            egui::CollapsingHeader::new(format!("Milestones ({reached} / {all})"))
                .id_salt("milestones")
                .default_open(false)
                .show(ui, |ui| draw_milestones(ui, log, today));
            egui::CollapsingHeader::new(format!("Completed runs ({})", log.runs.len()))
                .id_salt("completed_runs")
                .default_open(false)
                .show(ui, |ui| draw_runs(ui, log));
        }
    }

    /// What was read on one day, and when.
    fn draw_day(&mut self, ui: &mut egui::Ui, log: &Log, date: NaiveDate) {
        let day = log.days.get(&date).copied().unwrap_or_default();
        ui.add_space(4.0);
        let frame = egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong(date.format("%A, %-d %B %Y").to_string());
                ui.label(RichText::new(summary(&day)).weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Hide").clicked() {
                        self.picked = None;
                    }
                });
            });
            let sessions = log.diary.get(&date).map_or(&[][..], |d| &d.sessions);
            if sessions.is_empty() {
                ui.label("Hours and comics were not written down yet on this day.");
            }
            for (i, session) in sessions.iter().enumerate() {
                if i > 0 {
                    ui.add_space(2.0);
                }
                ui.horizontal_top(|ui| {
                    ui.scope(|ui| {
                        ui.set_min_width(82.0);
                        ui.strong(hours(session.start, session.end));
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
            ui.label(RichText::new(habit).size(16.0).strong());
        }
        ui.horizontal(|ui| {
            for week in Week::ALL {
                ui.selectable_value(&mut self.week, week, week.label());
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
                (*first).max(start).format("%-d %B %Y")
            ),
        };
        ui.label(RichText::new(text).small().weak());
    }

    /// Returns the day that was clicked.
    #[allow(clippy::too_many_arguments)]
    fn draw_heatmap(
        &self,
        ui: &mut egui::Ui,
        log: &Log,
        start: NaiveDate,
        today: NaiveDate,
        weeks: usize,
        top: u32,
        goal: Goal,
    ) -> Option<NaiveDate> {
        let size = vec2(
            WEEKDAYS_WIDTH + weeks as f32 * STEP,
            MONTHS_HEIGHT + 7.0 * STEP,
        );
        let (response, painter) = ui.allocate_painter(size, egui::Sense::click());
        let origin = response.rect.min;
        let grid = origin + vec2(WEEKDAYS_WIDTH, MONTHS_HEIGHT);
        let ink = ui.visuals().weak_text_color();
        let font = FontId::proportional(10.5);
        for (row, name) in [(0, "Mon"), (2, "Wed"), (4, "Fri"), (6, "Sun")] {
            painter.text(
                pos2(origin.x, grid.y + row as f32 * STEP + CELL / 2.0),
                Align2::LEFT_CENTER,
                name,
                font.clone(),
                ink,
            );
        }
        let pointed = response.hover_pos().and_then(|p| {
            let (x, y) = ((p.x - grid.x) / STEP, (p.y - grid.y) / STEP);
            (x >= 0.0 && (0.0..7.0).contains(&y))
                .then(|| start + Days::new(x as u64 * 7 + y as u64))
                .filter(|d| *d <= today)
        });

        for week in 0..weeks {
            let x = grid.x + week as f32 * STEP;
            if goal.reached(log, start + Days::new(week as u64 * 7)) {
                let column =
                    egui::Rect::from_min_size(pos2(x, grid.y), vec2(CELL, CELL + 6.0 * STEP));
                painter.rect_stroke(
                    column.expand(1.5),
                    3.0,
                    egui::Stroke::new(1.0, color(ui.visuals(), 2)),
                    egui::StrokeKind::Middle,
                );
            }
            for row in 0..7 {
                let date = start + Days::new((week * 7 + row) as u64);
                if date > today {
                    break;
                }
                if date.day() == 1 && x + 2.0 * STEP <= response.rect.right() {
                    painter.text(
                        pos2(x, origin.y),
                        Align2::LEFT_TOP,
                        date.format("%b").to_string(),
                        font.clone(),
                        ink,
                    );
                }
                let cell = egui::Rect::from_min_size(
                    pos2(x, grid.y + row as f32 * STEP),
                    vec2(CELL, CELL),
                );
                let value = log.days.get(&date).map_or(0, |d| self.measure.of(d));
                painter.rect_filled(cell, 2.0, color(ui.visuals(), level(value, top)));
                if self.picked == Some(date) {
                    painter.rect_stroke(
                        cell,
                        2.0,
                        egui::Stroke::new(2.5, ui.visuals().warn_fg_color),
                        egui::StrokeKind::Outside,
                    );
                } else if date == today || pointed == Some(date) {
                    painter.rect_stroke(
                        cell,
                        2.0,
                        egui::Stroke::new(1.5, ui.visuals().strong_text_color()),
                        egui::StrokeKind::Outside,
                    );
                }
            }
        }
        let date = pointed?;
        let day = log.days.get(&date).copied().unwrap_or_default();
        let active = day != Day::default();
        let clicked = active && response.clicked();
        let response = response.on_hover_ui_at_pointer(|ui| {
            ui.strong(date.format("%A, %-d %B %Y").to_string());
            ui.label(summary(&day));
        });
        if active {
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        clicked.then_some(date)
    }

    fn draw_legend(&self, ui: &mut egui::Ui, top: u32) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(WEEKDAYS_WIDTH - 4.0);
            let swatch = |ui: &mut egui::Ui, step: usize| {
                let (rect, _) = ui.allocate_exact_size(vec2(CELL, CELL), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 2.0, color(ui.visuals(), step));
            };
            swatch(ui, 0);
            ui.label(RichText::new("none").small().weak());
            for step in 1..=4 {
                let (from, to) = range(step, top);
                ui.add_space(6.0);
                swatch(ui, step);
                let text = match step {
                    4 => format!("{from} or more"),
                    _ if from == to => from.to_string(),
                    _ => format!("{from} to {to}"),
                };
                ui.label(RichText::new(text).small().weak());
            }
            ui.add_space(6.0);
            let unit = format!("{} a day", self.measure.label().to_lowercase());
            ui.label(RichText::new(unit).small().weak());
        });
    }
}

fn draw_time_left(
    ui: &mut egui::Ui,
    log: &Log,
    comic: Option<(&str, Option<Estimate>)>,
    settings: &mut AppSettings,
) {
    match comic {
        None => {
            ui.label(RichText::new("Open a comic to see how long the rest of it takes.").weak());
        }
        Some((name, estimate)) => {
            ui.label(RichText::new(name).weak());
            match estimate {
                _ if !settings.track_reading => {
                    ui.label("The time left needs the count of what you read, see below.");
                }
                None => {
                    ui.label("Read a few pages to see how long the rest takes.");
                }
                Some(estimate) => {
                    ui.label(
                        RichText::new(format!("{} left", about(estimate.seconds)))
                            .size(26.0)
                            .strong(),
                    );
                    ui.label(format!(
                        "{} to go at your pace of {} a page",
                        count(estimate.pages_left, "page"),
                        pace(estimate.seconds_per_page)
                    ));
                    if let Some(verdict) = verdict(&estimate, settings) {
                        ui.label(RichText::new(verdict).strong());
                    }
                }
            }
        }
    }
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut settings.bedtime_on, "Bedtime at");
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
                        ui.label(":");
                    }
                }
            });
        });
        settings.bedtime = hour.min(23) * 60 + minute.min(59);
        ui.add_space(16.0);
        draw_goal(ui, log, &mut settings.weekly_goal);
    });
}

fn draw_months(ui: &mut egui::Ui, log: &Log) {
    let mut months: Vec<(NaiveDate, Day, usize)> = Vec::new();
    for (date, day) in log.days.iter().rev() {
        let month = date.with_day(1).unwrap_or(*date);
        if months.last().is_none_or(|m| m.0 != month) {
            months.push((month, Day::default(), 0));
        }
        if let Some((_, sum, days)) = months.last_mut() {
            sum.add(day);
            *days += usize::from(day.pages > 0);
        }
    }
    egui::Grid::new("reading_months")
        .striped(true)
        .spacing([24.0, 4.0])
        .show(ui, |ui| {
            for title in ["Month", "Pages", "Finished issues", "Time", "Days"] {
                ui.strong(title);
            }
            ui.end_row();
            for (month, sum, days) in months {
                ui.label(month.format("%B %Y").to_string());
                ui.label(sum.pages.to_string());
                ui.label(sum.issues.to_string());
                ui.label(duration(sum.seconds));
                ui.label(days.to_string());
                ui.end_row();
            }
        });
}

/// What the strongest color stands for: a busy day, but not the single busiest one, which would
/// leave all others pale.
fn top_value(mut values: Vec<u32>) -> u32 {
    values.retain(|v| *v > 0);
    values.sort_unstable();
    values.get(values.len() * 9 / 10).map_or(4, |v| (*v).max(4))
}

/// 0 for nothing, then 1 to 4.
fn level(value: u32, top: u32) -> usize {
    (1..=4)
        .rev()
        .find(|&l| value >= range(l, top).0)
        .unwrap_or(0)
}

/// The values shown in the color of a level; the last one has no real upper end.
fn range(level: usize, top: u32) -> (u32, u32) {
    let end = |l: usize| top * l as u32 / 4;
    (end(level - 1) + 1, end(level))
}

fn color(visuals: &egui::Visuals, level: usize) -> Color32 {
    let steps = if visuals.dark_mode {
        DARK_STEPS
    } else {
        LIGHT_STEPS
    };
    match level.checked_sub(1) {
        None if visuals.dark_mode => Color32::from_gray(48),
        None => Color32::from_gray(228),
        Some(i) => {
            let [_, r, g, b] = steps[i.min(3)].to_be_bytes();
            Color32::from_rgb(r, g, b)
        }
    }
}

#[cfg(test)]
mod tests {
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
