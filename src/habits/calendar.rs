//! The calendar of the past year: the heatmap of days, its legend, the month list and the colors.

use super::{CELL, MONTHS_HEIGHT, STEP, WEEKDAYS_WIDTH, Window, duration, summary};
use crate::lang::{self, tr};
use crate::reading::{Day, Log};
use crate::rewards::Goal;
use chrono::{Datelike, Days, NaiveDate};
use egui::{Align2, Color32, FontId, RichText, pos2, vec2};

impl Window {
    /// Returns the day that was clicked.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_heatmap(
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
                tr(name),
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
                    egui::Stroke::new(1.0, color(ui.visuals(), 4)),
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
                        lang::month_short(date),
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
                        egui::Stroke::new(2.5, ui.visuals().text_color()),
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
            crate::theme::strong(ui, lang::day_long(date));
            ui.label(tr(summary(&day)));
        });
        if active {
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        clicked.then_some(date)
    }

    pub(super) fn draw_legend(&self, ui: &mut egui::Ui, top: u32) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(WEEKDAYS_WIDTH - 4.0);
            let swatch = |ui: &mut egui::Ui, step: usize| {
                let (rect, _) = ui.allocate_exact_size(vec2(CELL, CELL), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 2.0, color(ui.visuals(), step));
            };
            swatch(ui, 0);
            ui.label(RichText::new(tr("none")).small().weak());
            for step in 1..=4 {
                let (from, to) = range(step, top);
                ui.add_space(6.0);
                swatch(ui, step);
                let text = match step {
                    4 => format!("{from} or more"),
                    _ if from == to => from.to_string(),
                    _ => format!("{from} to {to}"),
                };
                ui.label(RichText::new(tr(text)).small().weak());
            }
            ui.add_space(6.0);
            let unit = format!("{} a day", self.measure.label().to_lowercase());
            ui.label(RichText::new(tr(unit)).small().weak());
        });
    }
}

pub(super) fn draw_months(ui: &mut egui::Ui, log: &Log) {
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
                crate::theme::strong(ui, tr(title));
            }
            ui.end_row();
            for (month, sum, days) in months {
                ui.label(lang::month_long(month));
                ui.label(tr(sum.pages.to_string()));
                ui.label(tr(sum.issues.to_string()));
                ui.label(tr(duration(sum.seconds)));
                ui.label(tr(days.to_string()));
                ui.end_row();
            }
        });
}

/// What the strongest color stands for: a busy day, but not the single busiest one, which would
/// leave all others pale.
pub(super) fn top_value(mut values: Vec<u32>) -> u32 {
    values.retain(|v| *v > 0);
    values.sort_unstable();
    values.get(values.len() * 9 / 10).map_or(4, |v| (*v).max(4))
}

/// 0 for nothing, then 1 to 4.
pub(super) fn level(value: u32, top: u32) -> usize {
    (1..=4)
        .rev()
        .find(|&l| value >= range(l, top).0)
        .unwrap_or(0)
}

/// The values shown in the color of a level; the last one has no real upper end.
pub(super) fn range(level: usize, top: u32) -> (u32, u32) {
    let end = |l: usize| top * l as u32 / 4;
    (end(level - 1) + 1, end(level))
}

/// From a line that hardly shows to the accent of the interface, in four steps.
pub(super) fn color(visuals: &egui::Visuals, level: usize) -> Color32 {
    let colors = crate::theme::of(visuals);
    let least = if *colors == crate::theme::CONTRAST {
        colors.pressed
    } else {
        colors.line
    };
    match level {
        0 => colors.button,
        _ => least.lerp_to_gamma(colors.accent, [0.35, 0.55, 0.78, 1.0][level.min(4) - 1]),
    }
}
