//! The child lock and the shortcuts of the reader's own, in the settings.

use super::CbzApp;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::lock;

/// Why something is off.
pub(super) const LOCKED: &str = "The child lock is on. It is opened in Settings, Picture tools.";

impl CbzApp {
    pub(super) fn draw_lock(&mut self, ui: &mut egui::Ui) {
        let on = self.settings.lock.is_on();
        let about = if on {
            "The lock is on: no reading online, no X-ray and no downloads."
        } else {
            "Turns off reading online, X-ray and downloads until the code is typed again. It keeps \
             a child from the wrong button, not somebody who can delete the program's files. \
             Reset Defaults does not open it, so remember the code."
        };
        ui.label(tr(about));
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
        self.close_dialog(super::dialogs::Dialog::Online);
        if self.pick.tool == super::tool::PickTool::Xray {
            self.pick.tool = super::tool::PickTool::None;
        }
        self.drop_xray_answer();
    }

    pub(super) fn draw_own_keys(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(tr("Change shortcuts"))
            .id_salt("own_keys")
            .show(ui, |ui| {
                ui.weak(tr(
                    "Click a key, then press another one, alone or with Ctrl. An action that had \
                     it gets the old one.",
                ));
                let width = ui.available_width();
                egui::Grid::new("own_keys_grid")
                    .num_columns(2)
                    .max_col_width((width - 130.0).max(120.0))
                    .striped(true)
                    .show(ui, |ui| {
                        for kb in hotkeys::KEYBINDS {
                            if hotkeys::may_change(kb.action) {
                                self.draw_own_key(ui, kb.action, kb.description);
                            }
                        }
                    });
                let own = &mut self.settings.keys;
                let back = egui::Button::new(tr("Back to the usual shortcuts"));
                if ui.add_enabled(!own.is_empty(), back).clicked() {
                    own.clear();
                    self.settings_ui.key_for = None;
                }
            });
    }

    fn draw_own_key(&mut self, ui: &mut egui::Ui, action: Action, description: &str) {
        let waits = self.settings_ui.key_for == Some(action);
        let label = if waits {
            "Press a key...".to_owned()
        } else {
            let label = hotkeys::primary_label(action);
            if label.is_empty() {
                "None".to_owned()
            } else {
                label
            }
        };
        let button = egui::Button::selectable(waits, tr(label)).min_size(egui::vec2(100.0, 0.0));
        if ui.add(button).clicked() {
            self.settings_ui.key_for = (!waits).then_some(action);
            // Or else Space and Enter would press the button again.
            ui.memory_mut(|m| m.stop_text_input());
        }
        ui.add(egui::Label::new(tr(description)).wrap());
        ui.end_row();
    }

    /// The key pressed now is the new one of an action. Says whether one is waited for.
    pub(super) fn take_own_key(&mut self, ctx: &egui::Context) -> bool {
        let Some(action) = self.settings_ui.key_for else {
            return false;
        };
        if !self.settings_ui.open {
            self.settings_ui.key_for = None;
            return false;
        }
        let pressed = ctx.input_mut(|i| {
            let press = i.events.iter().find_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => Some((*key, *modifiers)),
                _ => None,
            });
            i.events
                .retain(|event| !matches!(event, egui::Event::Key { .. } | egui::Event::Text(_)));
            press
        });
        let Some((key, held)) = pressed else {
            return true;
        };
        if key == egui::Key::Escape {
            self.settings_ui.key_for = None;
        } else if hotkeys::may_be_chosen(key, held.command) && !held.alt && !held.shift {
            hotkeys::choose(&mut self.settings.keys, action, key, held.command);
            self.settings_ui.key_for = None;
        } else {
            self.say_briefly(ctx, "This key cannot be changed. Try another one");
        }
        true
    }
}
