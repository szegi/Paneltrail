//! The field that finds everything the program can do, under the toolbar.

use super::CbzApp;
use super::dialogs::Dialog;
use crate::find::{self, Target};
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::theme;
use egui::{Key, Modifiers};

/// Lines shown at most.
const MOST: usize = 8;
const ROW: f32 = 44.0;

#[derive(Default)]
pub(super) struct Finder {
    pub(super) open: bool,
    typed: String,
    /// The line that Enter takes.
    at: usize,
    begun: bool,
}

impl CbzApp {
    pub(super) fn draw_find_window(&mut self, ctx: &egui::Context) {
        if !self.finder.open {
            self.finder = Finder::default();
            return;
        }
        let begun = std::mem::replace(&mut self.finder.begun, true);
        let pressed = |key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let (down, up) = (pressed(Key::ArrowDown), pressed(Key::ArrowUp));
        let enter = pressed(Key::Enter);
        let room = theme::room(ctx);
        let mut chosen = None;
        let window = egui::Window::new("find")
            .title_bar(false)
            .resizable(false)
            .constrain_to(room)
            .anchor(
                egui::Align2::CENTER_TOP,
                [0.0, room.top() - ctx.content_rect().top()],
            )
            .show(ctx, |ui| {
                ui.set_width((room.width() - 60.0).clamp(220.0, 520.0));
                let field = egui::TextEdit::singleline(&mut self.finder.typed)
                    .hint_text(tr(
                        "What do you need? For example: too small, dark, translate",
                    ))
                    .margin(egui::vec2(10.0, 8.0))
                    .desired_width(f32::INFINITY);
                let field = ui.add(field);
                // Also after a click beside the lines.
                if !begun || !field.has_focus() {
                    field.request_focus();
                }
                if field.changed() {
                    self.finder.at = 0;
                }
                let searching = !self.finder.typed.trim().is_empty();
                let mut found = if searching {
                    find::find(&self.finder.typed)
                } else {
                    find::USUAL.to_vec()
                };
                found.truncate(MOST);
                if found.is_empty() {
                    ui.weak(tr("Nothing fits. Try another word."));
                    return;
                }
                if !searching {
                    ui.weak(tr("Often needed"));
                }
                let last = found.len() - 1;
                let at = self.finder.at.min(last);
                self.finder.at = match (down, up) {
                    (true, _) if at == last => 0,
                    (true, _) => at + 1,
                    (_, true) if at == 0 => last,
                    (_, true) => at - 1,
                    _ => at,
                };
                egui::ScrollArea::vertical()
                    .max_height((room.height() - 110.0).max(ROW))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (i, target) in found.iter().enumerate() {
                            let here = i == self.finder.at;
                            let line = self.draw_found(ui, *target, here);
                            if here && (down || up) {
                                line.scroll_to_me(None);
                            }
                            if line.clicked() || (here && enter) {
                                chosen = Some(*target);
                            }
                        }
                    });
            });
        if let Some(target) = chosen {
            let typed = std::mem::take(&mut self.finder.typed);
            self.close_dialog(Dialog::Find);
            self.go_to_found(ctx, target, &typed);
            return;
        }
        let Some(window) = window else { return };
        let layer = window.response.layer_id;
        ctx.memory_mut(|m| m.set_modal_layer(layer));
        let place = window.response.rect;
        let beside = ctx.input(|i| {
            let at = i.pointer.interact_pos();
            i.pointer.any_pressed() && at.is_some_and(|at| !place.contains(at))
        });
        if begun && beside {
            self.close_dialog(Dialog::Find);
        }
    }

    /// A line of what was found: its name with its key, and below it where it is.
    fn draw_found(&self, ui: &mut egui::Ui, target: Target, here: bool) -> egui::Response {
        let size = egui::vec2(ui.available_width(), ROW);
        let (place, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let colors = theme::of(ui.visuals());
        let (ink, quiet) = if here {
            ui.painter().rect_filled(place, 6.0, colors.chosen);
            (colors.on_chosen, colors.on_chosen)
        } else {
            if response.hovered() {
                ui.painter().rect_filled(place, 6.0, colors.hovered);
            }
            (colors.text, colors.quiet)
        };
        let (key, about, on) = match target {
            Target::Look(look) => (look.action(), tr(look.about()), self.is_look_on(look)),
            Target::Key(action) => (Some(action), String::new(), false),
            Target::Option(item) => {
                let tab = find::entry_of(item).map_or("", |entry| entry.tab.label());
                (None, format!("{} > {}", tr("Settings"), tr(tab)), false)
            }
        };
        let inside = place.shrink2(egui::vec2(10.0, 4.0));
        let mut room = inside.width();
        let mut end = key.map_or_else(String::new, |key| tr(hotkeys::primary_label(key)));
        if on {
            end = format!("{}   {end}", tr("On"));
        }
        if !end.trim().is_empty() {
            let font = egui::FontId::proportional(12.0);
            let end = ui.painter().text(
                inside.right_center(),
                egui::Align2::RIGHT_CENTER,
                end,
                font,
                quiet,
            );
            room -= end.width() + 12.0;
        }
        let line = |text: String, size: f32, family, color| {
            let font = egui::FontId::new(size, family);
            let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            ui.painter().layout_job(job)
        };
        let name = tr(target.name());
        let galley = line(name.clone(), 14.0, theme::semibold(), ink);
        if about.is_empty() {
            let top = inside.center().y - galley.size().y / 2.0;
            ui.painter()
                .galley(egui::pos2(inside.left(), top), galley, ink);
        } else {
            ui.painter().galley(inside.min, galley, ink);
            let about = line(about, 12.0, egui::FontFamily::Proportional, quiet);
            let below = inside.left_bottom() - egui::vec2(0.0, about.size().y);
            ui.painter().galley(below, about, quiet);
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, here, name.clone())
        });
        response
    }

    /// Does it at once, or shows the option.
    fn go_to_found(&mut self, ctx: &egui::Context, target: Target, typed: &str) {
        let of_comic = match target {
            Target::Look(_) => true,
            Target::Key(action) => Self::is_about_the_comic(action),
            Target::Option(_) => false,
        };
        if of_comic && !self.has_comic() {
            self.say_briefly(ctx, "Open a comic first");
            return;
        }
        match target {
            Target::Look(look) => {
                if !self.is_look_on(look) {
                    self.choose_look(ctx, look);
                }
                self.say_briefly(ctx, look.name());
            }
            Target::Key(action) => {
                if action != Action::Escape {
                    self.do_action(ctx, action);
                }
            }
            Target::Option(item) => {
                let Some(entry) = find::entry_of(item) else {
                    return;
                };
                self.settings_ui.tab = entry.tab;
                // Only this option, if the words lead to it there too.
                let fits = crate::options::search(typed);
                self.settings_ui.search = if fits.iter().any(|e| e.item == item) {
                    typed.to_owned()
                } else {
                    tr(entry.heading)
                };
                self.open_dialog(Dialog::Settings);
            }
        }
    }
}
