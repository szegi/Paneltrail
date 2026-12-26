//! The Downloads tab: chapters waiting to be saved, being saved, saved or failed.

use super::Online;
use super::queue::{Item, State, size_text};
use crate::lang::tr;
use std::time::Instant;

/// What a row's buttons ask for.
enum Ask {
    Retry(u64),
    Remove(u64),
}

impl Online {
    pub(super) fn draw_downloads(&mut self, ui: &mut egui::Ui) {
        if self.queue.items().is_empty() {
            ui.label(tr(
                "Chapters you save wait here, and are saved one after another.",
            ));
            return;
        }
        self.draw_downloads_bar(ui);
        ui.separator();
        let mut ask = None;
        egui::ScrollArea::vertical()
            .id_salt("online_downloads")
            .show(ui, |ui| {
                for item in self.queue.items() {
                    ui.horizontal(|ui| draw_row(ui, item, &mut ask));
                }
            });
        match ask {
            Some(Ask::Retry(id)) => self.queue.retry(id),
            Some(Ask::Remove(id)) => {
                self.queue.remove(id);
            }
            None => {}
        }
    }

    /// Pause or go on, try failed chapters again, forget saved ones, and the speed.
    fn draw_downloads_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let paused = self.queue.paused();
            let label = if paused { "Resume" } else { "Pause" };
            if ui
                .button(tr(label))
                .on_hover_text(tr("The chapter being saved is finished first"))
                .clicked()
            {
                self.queue.set_paused(!paused);
            }
            if ui
                .add_enabled(
                    self.queue.failed() > 0,
                    egui::Button::new(tr("Retry failed")),
                )
                .clicked()
            {
                self.queue.retry_failed();
            }
            if ui.button(tr("Clear saved")).clicked() {
                self.queue.clear_done();
            }
            if paused {
                ui.label(egui::RichText::new(tr("Paused")).family(crate::theme::semibold()));
            } else if let Some(speed) = self.queue.bytes_per_second(Instant::now()) {
                ui.label(tr(format!("{}/s", size_text(speed as u64))));
            }
        });
    }
}

fn draw_row(ui: &mut egui::Ui, item: &Item, ask: &mut Option<Ask>) {
    let running = matches!(item.state, State::Running { .. });
    let removable = !running;
    if ui
        .add_enabled(removable, egui::Button::new(tr("✖")).small())
        .on_hover_text(tr("Take it out of the queue"))
        .clicked()
    {
        *ask = Some(Ask::Remove(item.id));
    }
    ui.label(tr(format!(
        "{} – {}",
        item.manga.title,
        item.chapter.label()
    )));
    match &item.state {
        State::Waiting => {
            ui.label(egui::RichText::new(tr("waiting")).weak());
        }
        State::Running { progress, .. } => {
            ui.add(
                egui::ProgressBar::new(item.fraction())
                    .desired_width(140.0)
                    .text(tr(format!(
                        "{} of {} · {}",
                        progress.pages,
                        progress.total,
                        size_text(progress.bytes)
                    ))),
            );
        }
        State::Done { path, bytes } => {
            ui.label(tr(format!("✔ saved, {}", size_text(*bytes))))
                .on_hover_text(path.display().to_string());
        }
        State::Failed(why) => {
            if ui.button(tr("Retry")).clicked() {
                *ask = Some(Ask::Retry(item.id));
            }
            ui.colored_label(ui.visuals().error_fg_color, tr(why));
        }
    }
}
