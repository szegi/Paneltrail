//! Closing a window that may hold work: Escape first leaves the field that is being typed into,
//! and what is not saved yet is not thrown away without asking.

use crate::lang::tr;
use eframe::egui;

#[derive(Default)]
pub struct Leaving {
    /// The frame `busy` is from. A frame can be drawn twice.
    frame: u64,
    /// A field had the keys, or a menu was open, at the end of the frame before this one and of
    /// this one. egui takes both away on Escape before the window hears of it.
    busy: [bool; 2],
    asking: bool,
}

impl Leaving {
    /// To be called at the end of each frame of the window. `at_stake` is what would be lost, as
    /// a question, if there is anything. Says whether the window is to be closed.
    pub fn check(&mut self, ui: &egui::Ui, at_stake: Option<&str>) -> bool {
        let ctx = ui.ctx();
        let frame = ctx.cumulative_frame_nr();
        if frame != self.frame {
            self.frame = frame;
            self.busy[0] = self.busy[1];
        }
        self.busy[1] = ctx.text_edit_focused() || egui::Popup::is_any_open(ctx);
        let (escape, button) = ui.input(|i| {
            let escape = i.key_pressed(egui::Key::Escape);
            (escape, i.viewport().close_requested())
        });
        // Inside the main window it is the program that is asked to end, which asks by itself.
        let button = button && ctx.viewport_id() != egui::ViewportId::ROOT;
        if self.asking {
            return self.ask(ctx, at_stake, escape, button);
        }
        if !button && (!escape || self.busy[0]) {
            return false;
        }
        if at_stake.is_none() {
            return true;
        }
        if button {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.asking = true;
        ctx.request_repaint();
        false
    }

    fn ask(
        &mut self,
        ctx: &egui::Context,
        at_stake: Option<&str>,
        escape: bool,
        button: bool,
    ) -> bool {
        let Some(question) = at_stake else {
            // It was saved in the meantime.
            self.asking = false;
            return button;
        };
        let mut close = false;
        egui::Modal::new(egui::Id::unique("leave_window")).show(ctx, |ui| {
            ui.set_max_width(360.0);
            ui.label(tr(question));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Keep it open")).clicked() {
                    self.asking = false;
                }
                close = ui.button(tr("Close anyway")).clicked();
            });
        });
        // Escape puts the question away. The window's own button insists.
        if escape {
            self.asking = false;
        }
        close || button
    }
}

/// Asks whether something new takes the place of what is not saved. `None` until it is answered.
pub fn ask_to_replace(ui: &egui::Ui, question: &str) -> Option<bool> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("replace_work")).show(ui.ctx(), |ui| {
        ui.set_max_width(380.0);
        ui.label(tr(question));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button(tr("Keep what is here")).clicked() {
                answer = Some(false);
            }
            if ui.button(tr("Start the new one")).clicked() {
                answer = Some(true);
            }
        });
    });
    let escape = egui::Modifiers::NONE;
    if ui.input_mut(|i| i.consume_key(escape, egui::Key::Escape)) {
        answer = Some(false);
    }
    answer
}
