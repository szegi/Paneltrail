//! The window with all keys: found by typing, in groups, and each can be changed where it stands.

use super::CbzApp;
use super::dialogs::Dialog;
use crate::hotkeys::{self, Group, Row};
use crate::lang::tr;
use crate::library::fold;
use crate::state::{PageNavMode, PanMode};
use crate::theme;

#[derive(Default)]
pub(super) struct Shortcuts {
    pub(super) open: bool,
    search: String,
    /// The search field gets the cursor as the window opens.
    begun: bool,
    /// Which action has another key now, because its own was taken.
    note: Option<String>,
}

/// Whether a row has every word that was typed, in English or in the reader's language.
fn fits(row: &Row, typed: &str) -> bool {
    let text = format!(
        "{} {} {} {} {}",
        row.keys,
        tr(&row.keys),
        row.about,
        tr(row.about),
        tr(row.group.label())
    );
    let text = fold(&text);
    fold(typed)
        .split_whitespace()
        .all(|word| text.contains(word))
}

/// The keys as a small button. Those that can be changed are one.
fn draw_key(ui: &mut egui::Ui, keys: &str, waits: bool, changes: bool) -> bool {
    const WIDTH: f32 = 150.0;
    let sense = if changes {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let size = egui::vec2(WIDTH, theme::CONTROL);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.set_min_width(WIDTH);
        let text = egui::RichText::new(keys).size(12.0);
        let key = egui::Button::selectable(waits, text)
            .frame_when_inactive(true)
            .wrap()
            .sense(sense)
            .min_size(egui::vec2(28.0, 24.0));
        ui.add(key).clicked()
    })
    .inner
}

impl CbzApp {
    pub(super) fn draw_shortcuts_window(&mut self, ctx: &egui::Context) {
        if !self.chrome.shortcuts.open {
            self.chrome.shortcuts = Shortcuts::default();
            return;
        }
        let mut open = true;
        let mut closed = false;
        let mut about = false;
        let screen = theme::room(ctx);
        let rows = hotkeys::rows(
            self.settings.pan_mode == PanMode::CtrlDrag,
            self.settings.page_nav_mode == PageNavMode::ClickZones,
            self.settings.comfort.menu_key.name(),
        );
        let window = egui::Window::new(tr("Shortcuts"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .constrain_to(screen)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width((screen.width() - 72.0).clamp(240.0, 600.0));
                let crossed = theme::wide_cross(ui);
                let search = &mut self.chrome.shortcuts.search;
                let field = egui::TextEdit::singleline(search)
                    .hint_text(tr("What are you looking for?"))
                    .margin(egui::vec2(8.0, 6.0))
                    .desired_width(f32::INFINITY);
                let field = ui.add(field);
                if !std::mem::replace(&mut self.chrome.shortcuts.begun, true) {
                    field.request_focus();
                }
                if let Some(note) = &self.chrome.shortcuts.note {
                    ui.colored_label(ui.visuals().warn_fg_color, note);
                }
                let typed = self.chrome.shortcuts.search.clone();
                // As high for one row as for all, so that the field stays where it is.
                let note = if self.chrome.shortcuts.note.is_some() {
                    26.0
                } else {
                    0.0
                };
                let height = (screen.height() - 230.0).clamp(80.0, 560.0) - note;
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| self.draw_shortcut_groups(ui, &rows, &typed));
                ui.horizontal(|ui| {
                    let own = &mut self.settings.keys;
                    let back = egui::Button::new(tr("Back to the usual shortcuts"));
                    if ui.add_enabled(!own.is_empty(), back).clicked() {
                        own.clear();
                        self.settings_ui.key_for = None;
                        self.chrome.shortcuts.begun = false;
                        self.chrome.shortcuts.note = None;
                    }
                    about = ui.button(tr("About Paneltrail")).clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        closed = ui.button(tr("Close (Esc)")).clicked();
                    });
                });
                closed |= crossed;
            });
        if let Some(window) = window {
            // Tab stays in here instead of going to what lies below.
            let layer = window.response.layer_id;
            ctx.memory_mut(|m| m.set_modal_layer(layer));
        }
        self.chrome.shortcuts.open = open && !closed;
        if about {
            self.open_dialog(Dialog::About);
        }
    }

    fn draw_shortcut_groups(&mut self, ui: &mut egui::Ui, rows: &[Row], typed: &str) {
        let mut any = false;
        for group in Group::ALL {
            let found = rows.iter().filter(|row| row.group == group);
            let found: Vec<&Row> = found.filter(|row| fits(row, typed)).collect();
            if found.is_empty() {
                continue;
            }
            any = true;
            theme::section(ui, group.label());
            ui.spacing_mut().item_spacing.y = 4.0;
            for row in found {
                self.draw_shortcut(ui, row);
            }
            ui.spacing_mut().item_spacing.y = 8.0;
        }
        if !any {
            ui.add_space(8.0);
            ui.weak(tr("No shortcut fits. Try another word."));
        }
    }

    fn draw_shortcut(&mut self, ui: &mut egui::Ui, row: &Row) {
        let changes = row.action.filter(|action| hotkeys::may_change(*action));
        let waits = changes.is_some() && self.settings_ui.key_for == changes;
        let keys = if waits {
            tr("Press a key...")
        } else if row.keys.is_empty() {
            tr("None")
        } else {
            tr(&row.keys)
        };
        let place = egui::Rect::from_min_size(
            ui.cursor().min,
            egui::vec2(ui.available_width(), theme::CONTROL),
        );
        let hovered = ui.rect_contains_pointer(place);
        let mut clicked = false;
        ui.horizontal(|ui| {
            clicked = draw_key(ui, &keys, waits, changes.is_some());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if changes.is_some() && (hovered || waits) {
                    clicked |= ui.button(tr("Change")).clicked();
                }
                let rest = ui.available_size();
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(rest, layout, |ui| {
                    ui.add(egui::Label::new(tr(row.about)).wrap());
                });
            });
        });
        if let Some(action) = changes.filter(|_| clicked) {
            self.settings_ui.key_for = (!waits).then_some(action);
            self.chrome.shortcuts.begun = !waits;
            // Or else the key would be typed into the field, or press the button again.
            ui.memory_mut(|m| m.stop_text_input());
        }
    }

    /// The key pressed now is the new one of an action. Says whether one is waited for.
    pub(super) fn take_own_key(&mut self, ctx: &egui::Context) -> bool {
        let Some(action) = self.settings_ui.key_for else {
            return false;
        };
        if !self.chrome.shortcuts.open {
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
            self.chrome.shortcuts.begun = false;
        } else if hotkeys::may_be_chosen(key, held.command) && !held.alt && !held.shift {
            let had = hotkeys::choose(&mut self.settings.keys, action, key, held.command);
            self.settings_ui.key_for = None;
            // What is typed next is looked for again.
            self.chrome.shortcuts.begun = false;
            self.chrome.shortcuts.note =
                had.and_then(hotkeys::name_and_keys).map(|(name, keys)| {
                    let key = hotkeys::primary_label(action);
                    if keys.is_empty() {
                        tr(format!("{key} was taken. Without a key now: {name}"))
                    } else {
                        tr(format!(
                            "{key} was taken. The key is now {keys} for: {name}"
                        ))
                    }
                });
        } else {
            self.say_briefly(ctx, "This key cannot be changed. Try another one");
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkeys::Action;

    #[test]
    fn a_shortcut_is_found_by_its_name_or_key() {
        let rows = hotkeys::rows(true, true, Some("Shift"));
        let found = |typed: &str| -> Vec<Option<Action>> {
            let rows = rows.iter().filter(|row| fits(row, typed));
            rows.map(|row| row.action).collect()
        };
        assert!(found("rotate").contains(&Some(Action::TurnPage)));
        assert!(found("PINBOARD").contains(&Some(Action::TogglePinboard)));
        assert!(found("f11").contains(&Some(Action::ToggleFullscreen)));
        assert!(found("no such thing").is_empty());
        assert_eq!(found("").len(), rows.len());
        // Every one by the words it is described with.
        for row in &rows {
            assert!(fits(row, row.about), "{}", row.about);
        }
    }

    #[test]
    fn descriptions_are_short() {
        for row in hotkeys::rows(true, true, Some("Shift")) {
            assert!(row.about.chars().count() <= 60, "{}", row.about);
        }
    }
}
