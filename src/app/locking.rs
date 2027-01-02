//! The child lock and the shortcuts of the reader's own, in the settings.

use super::CbzApp;
use crate::lang::tr;
use crate::lock;

/// Why something is off.
pub(super) const LOCKED: &str = "The child lock is on. It is opened in Settings, under General.";

impl CbzApp {
    pub(super) fn draw_lock(&mut self, ui: &mut egui::Ui) {
        let on = self.settings.lock.is_on();
        if on {
            ui.label(tr(
                "The lock is on: no reading online, no X-ray and no downloads.",
            ));
        } else {
            super::settings_notes::with_note(
                ui,
                "It works until the code is typed again. It keeps a child from the wrong button, \
                 not somebody who can delete the program's files. Reset Defaults does not open \
                 it, so remember the code.",
                |ui| ui.label(tr("Turns off reading online, X-ray and downloads")),
            );
        }
        let typed = ui
            .horizontal(|ui| {
                let field = egui::TextEdit::singleline(&mut self.settings_ui.code)
                    .password(true)
                    .hint_text(tr("Code, at least 4 signs"))
                    .desired_width(170.0);
                let field = ui.add(field);
                if field.changed() {
                    self.settings_ui.wrong_code = false;
                }
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let long = self.settings_ui.code.trim().chars().count() >= lock::SHORTEST;
                let name = if on { "Open the lock" } else { "Lock" };
                let clicked = ui.add_enabled(long, egui::Button::new(tr(name))).clicked();
                clicked || (enter && long)
            })
            .inner;
        if typed {
            let code = std::mem::take(&mut self.settings_ui.code);
            if on {
                self.settings_ui.wrong_code = !self.settings.lock.open(&code);
            } else {
                self.settings.lock.close(&code);
                self.close_what_is_locked();
            }
            self.settings.lock.apply();
            self.save_state();
        }
        if self.settings_ui.wrong_code {
            ui.colored_label(ui.visuals().error_fg_color, tr("That is another code."));
        }
    }

    fn close_what_is_locked(&mut self) {
        #[cfg(feature = "online")]
        {
            self.close_dialog(super::dialogs::Dialog::Online);
            self.online.lock_up();
        }
        if self.pick.tool == super::tool::PickTool::Xray {
            self.pick.tool = super::tool::PickTool::None;
        }
        self.drop_xray_answer();
    }
}
