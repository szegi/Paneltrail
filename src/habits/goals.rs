//! Rewards and the usual hours: progress bars, milestones, reading runs, the weekly goal and the bars of the hours.

use super::calendar::color;
use super::{BARS_HEIGHT, count, duration};
use crate::lang::{self, tr};
use crate::reading::Log;
use crate::rewards::{self, Goal, Milestone, Unit};
use chrono::{Local, NaiveDate};
use egui::{Align2, FontId, RichText, pos2, vec2};

/// A bar filled up to a share of its width.
fn draw_progress(ui: &mut egui::Ui, width: f32, share: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), egui::Sense::hover());
    let round = 3.0;
    ui.painter()
        .rect_filled(rect, round, color(ui.visuals(), 0));
    if share > 0.0 {
        let mut filled = rect;
        filled.set_width((width * share.min(1.0)).max(6.0));
        ui.painter()
            .rect_filled(filled, round, color(ui.visuals(), 4));
    }
}

pub(super) fn draw_new(ui: &mut egui::Ui) {
    let ink = crate::theme::of(ui.visuals()).on_accent;
    let font = FontId::new(9.0, crate::theme::semibold());
    let text = ui.painter().layout_no_wrap(tr("NEW"), font, ink);
    let size = text.size() + vec2(8.0, 4.0);
    let (place, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let fill = color(ui.visuals(), 4);
    ui.painter().rect_filled(place, 4.0, fill);
    ui.painter().galley(place.min + vec2(4.0, 2.0), text, ink);
}

pub(super) fn draw_rank(ui: &mut egui::Ui, issues: u32) {
    let (name, next) = rewards::rank(issues);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        crate::theme::strong(ui, tr(name));
        let text = match next {
            Some((next, at)) => {
                draw_progress(ui, 140.0, issues as f32 / at as f32);
                format!("{issues} / {at} finished issues to {next}")
            }
            None => count(issues as usize, "finished issue"),
        };
        ui.label(RichText::new(tr(text)).small().weak());
    });
}

/// Drawn, because the font has no such sign.
fn draw_tick(ui: &egui::Ui, rect: egui::Rect) {
    let at = |x: f32, y: f32| rect.min + rect.size() * vec2(x, y);
    ui.painter().line(
        vec![at(0.12, 0.55), at(0.4, 0.82), at(0.9, 0.2)],
        egui::Stroke::new(2.0, color(ui.visuals(), 4)),
    );
}

pub(super) fn draw_milestones(ui: &mut egui::Ui, log: &Log, today: NaiveDate) {
    egui::Grid::new("reading_milestones")
        .striped(true)
        .min_col_width(0.0)
        .spacing([24.0, 4.0])
        .show(ui, |ui| {
            for milestone in Milestone::ALL {
                let reached = log.milestones.get(&milestone);
                let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                if reached.is_some() {
                    draw_tick(ui, rect);
                }
                let name = RichText::new(tr(milestone.name()));
                ui.label(match reached {
                    Some(_) => name.family(crate::theme::semibold()),
                    None => name.weak(),
                });
                ui.label(RichText::new(tr(milestone.task())).weak());
                let state = match reached {
                    Some(date) => lang::day(*date),
                    None => milestone.progress(log, today).unwrap_or_default(),
                };
                ui.label(RichText::new(tr(state)).weak());
                ui.end_row();
            }
        });
}

pub(super) fn draw_runs(ui: &mut egui::Ui, log: &Log) {
    if log.runs.is_empty() {
        ui.label(RichText::new(tr("Finish every comic in a folder to see it here.")).weak());
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        for run in log.runs.iter().rev() {
            let text = format!("{} ({} issues)", run.name(), run.issues);
            let room = ui.max_rect().width() - 34.0;
            let wrap = Some(egui::TextWrapMode::Truncate);
            let text =
                egui::WidgetText::from(RichText::new(tr(text)).family(crate::theme::semibold()))
                    .into_galley(ui, wrap, room, egui::TextStyle::Body);
            let size = text.size() + vec2(34.0, 8.0);
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter().rect_stroke(
                rect,
                4.0,
                egui::Stroke::new(1.0, color(ui.visuals(), 4)),
                egui::StrokeKind::Inside,
            );
            let tick = egui::Rect::from_center_size(
                rect.left_center() + vec2(14.0, 0.0),
                vec2(12.0, 12.0),
            );
            draw_tick(ui, tick);
            let ink = ui.visuals().strong_text_color();
            ui.painter().galley(rect.min + vec2(26.0, 4.0), text, ink);
            response.on_hover_text(tr(format!(
                "Finished on {}\n{}",
                lang::day(run.date),
                run.folder.display()
            )));
        }
    });
}

/// How many issues or pages the reader wants to read in a week, for the settings.
pub fn draw_goal(ui: &mut egui::Ui, goal: &mut Goal) {
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(&mut goal.on, tr("Weekly goal:")).on_hover_text(tr(
            "From Monday to Sunday. Weeks in which you reached it have a frame in the calendar.",
        ));
        ui.add_enabled_ui(goal.on, |ui| {
            ui.horizontal(|ui| {
                let speed = match goal.unit {
                    Unit::Issues => 0.05,
                    Unit::Pages => 1.0,
                };
                ui.add(
                    egui::DragValue::new(goal.target())
                        .range(1..=9999)
                        .speed(speed),
                );
                egui::ComboBox::from_id_salt("goal_unit")
                    .width(64.0)
                    .selected_text(tr(goal.unit.label()))
                    .show_ui(ui, |ui| {
                        for unit in Unit::ALL {
                            ui.selectable_value(&mut goal.unit, unit, tr(unit.label()));
                        }
                    });
            });
        });
    });
}

pub(super) fn draw_goal_progress(ui: &mut egui::Ui, log: &Log, goal: Goal) {
    let (done, target) = goal.progress(log, Local::now().date_naive());
    ui.horizontal(|ui| {
        ui.label(RichText::new(tr("Weekly goal:")).weak());
        draw_progress(ui, 140.0, done as f32 / target as f32);
        let unit = match goal.unit {
            Unit::Issues => crate::lang::counted(
                target as usize,
                ("issue this week", "issues this week"),
                [
                    "zeszyt w tym tygodniu",
                    "zeszyty w tym tygodniu",
                    "zeszytów w tym tygodniu",
                ],
            ),
            Unit::Pages => crate::lang::counted(
                target as usize,
                ("page this week", "pages this week"),
                [
                    "strona w tym tygodniu",
                    "strony w tym tygodniu",
                    "stron w tym tygodniu",
                ],
            ),
        };
        ui.label(RichText::new(format!("{done} / {target} {unit}")).weak());
    });
}

pub(super) fn draw_bars(ui: &mut egui::Ui, minutes: &[f64; 24]) {
    const LEFT: f32 = 34.0;
    const TOP: f32 = 8.0;
    const BOTTOM: f32 = 18.0;
    let width = ui.available_width();
    let size = vec2(width, TOP + BARS_HEIGHT + BOTTOM);
    let (response, painter) = ui.allocate_painter(size, egui::Sense::hover());
    let plot = egui::Rect::from_min_size(
        response.rect.min + vec2(LEFT, TOP),
        vec2(width - LEFT, BARS_HEIGHT),
    );
    let visuals = ui.visuals();
    let ink = visuals.weak_text_color();
    let font = FontId::proportional(10.5);
    let step = grid_step(minutes.iter().copied().fold(0.0, f64::max));
    let height = |value: f64| (value / (step * 4.0)) as f32 * plot.height();
    for line in 0..=4 {
        let value = step * f64::from(line);
        let y = plot.bottom() - height(value);
        let strength = if line == 0 { 0.5 } else { 0.18 };
        painter.hline(plot.x_range(), y, (1.0, ink.gamma_multiply(strength)));
        painter.text(
            pos2(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            value.to_string(),
            font.clone(),
            ink,
        );
    }
    let slot = plot.width() / 24.0;
    let pointed = response
        .hover_pos()
        .filter(|p| p.x >= plot.left() && p.x < plot.right())
        .map(|p| (((p.x - plot.left()) / slot) as usize).min(23));
    for (hour, &value) in minutes.iter().enumerate() {
        let column = egui::Rect::from_min_size(
            pos2(plot.left() + hour as f32 * slot, plot.top()),
            vec2(slot, plot.height()),
        );
        if pointed == Some(hour) {
            painter.rect_filled(column, 0.0, ink.gamma_multiply(0.12));
        }
        if value > 0.0 {
            let mut bar = column.shrink2(vec2((slot * 0.15).max(1.0), 0.0));
            bar.set_top(plot.bottom() - height(value).max(1.5));
            let round = egui::CornerRadius {
                nw: 3,
                ne: 3,
                ..egui::CornerRadius::ZERO
            };
            painter.rect_filled(bar, round, color(visuals, 4));
        }
        if hour % 3 == 0 || hour == 23 {
            painter.text(
                pos2(column.center().x, plot.bottom() + 4.0),
                Align2::CENTER_TOP,
                format!("{hour:02}:00"),
                font.clone(),
                ink,
            );
        }
    }
    if let Some(hour) = pointed {
        response.on_hover_ui_at_pointer(|ui| {
            crate::theme::strong(ui, tr(format!("{hour:02}:00 to {:02}:00", hour + 1)));
            ui.label(tr(match minutes[hour] {
                0.0 => "Nothing read".to_owned(),
                m if m < 1.0 => "Less than a minute".to_owned(),
                m => duration(m * 60.0),
            }));
        });
    }
}

/// The distance between four grid lines that leave room for the highest bar.
pub(super) fn grid_step(top: f64) -> f64 {
    let mut unit = 1.0;
    loop {
        for step in [1.0, 2.0, 5.0] {
            if top <= step * unit * 4.0 {
                return step * unit;
            }
        }
        unit *= 10.0;
    }
}
