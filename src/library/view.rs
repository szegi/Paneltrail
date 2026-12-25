//! The library window: its bar, the row of begun comics, the path of folders and the empty sheet.

use super::covers::Covers;
use super::keys;
use super::shelf::{comics_in, printable};
use super::{
    ACCENT, BACKGROUND, BEGUN_HEIGHT, BEGUN_WIDTHS, Comic, GAP, HEIGHTS, Item, Library,
    LibrarySettings, Order, Outcome, SHAPE, Sheet, Shown, draw_folders, names_of,
};
use crate::history::History;
use crate::lang::tr;
use egui::{Align2, Color32, FontId, Key, Rect, vec2};
use std::path::{Path, PathBuf};

impl Library {
    /// Draws the library over the whole page area.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut LibrarySettings,
        history: &History,
        active: bool,
        leaf: bool,
        row: bool,
    ) -> Outcome {
        let mut outcome = Outcome::default();
        self.frame += 1;
        self.draw_details(ui, active, history);
        self.compare_names(ui.ctx(), settings);
        match &mut self.leafing {
            Some((_, _, here)) if *here && leaf => *here = false,
            _ => self.leafing = None,
        }
        self.may_leaf = leaf;
        self.take_results(ui.ctx());
        let was_open = self.menu_open;
        self.menu_open = egui::Popup::is_any_open(ui.ctx());
        // Keys such as Esc are for the menu while one is open. A menu of the toolbar has closed
        // by now with the same press.
        let keys_here = active && !self.menu_open && !was_open;
        let pressed =
            |key| keys_here && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        // Taken before the filter field sees them.
        let steps = keys::pressed(ui, keys_here);
        let enter = pressed(Key::Enter);
        outcome.refresh = pressed(Key::F5);
        self.go_up_on_keys(ui, keys_here, settings, &mut outcome);

        if settings.by_folder {
            self.look_for_folder();
        }
        if settings.model_names {
            self.names();
            self.take_names();
        }
        self.look_for_stack(settings);
        let items = self.listing(history, settings);
        self.draw_bar(ui, settings, comics_in(&items), active, &mut outcome);
        // The bar may have changed what is listed.
        let items = self.listing(history, settings);
        self.selected = self.selected.min(items.len().saturating_sub(1));
        if let Some(at) = self.item_to_show(&items) {
            self.selected = at;
            self.scroll_to_selected = true;
        }

        let whole = ui.available_rect_before_wrap();
        outcome.area = Some(whole);
        ui.painter().rect_filled(whole, 0.0, BACKGROUND);
        if row
            && !self.begun.is_empty()
            && self.filter.is_empty()
            && self.shown == Shown::All
            && self.stack.is_none()
        {
            self.draw_begun(ui, active, &mut outcome);
        }
        let window = ui.available_rect_before_wrap();
        if items.is_empty() {
            self.ask_for_covers();
            self.draw_empty(ui, window, settings, &mut outcome);
            if outcome.show_all {
                self.filter.clear();
                self.shown = Shown::All;
                ui.ctx().request_repaint();
            }
            return outcome;
        }

        let pinch = ui.input(|i| i.zoom_delta());
        let before = Sheet::new(window.width(), settings.height);
        if active && pinch != 1.0 && ui.rect_contains_pointer(window) {
            settings.height = (settings.height * pinch).clamp(*HEIGHTS.start(), *HEIGHTS.end());
        }
        let sheet = Sheet::new(window.width(), settings.height);
        for step in steps {
            self.selected = keys::moved(self.selected, step, sheet.columns, items.len());
            self.scroll_to_selected = true;
        }
        let mut go = None;
        let mut spread = None;
        if enter {
            match &items[self.selected] {
                Item::Folder(folder) => go = Some(folder.path.clone()),
                Item::Stack(stack) => spread = Some(stack.key.clone()),
                Item::Comic { path, .. } => outcome.open = Some(path.clone()),
            }
        }

        self.picked = match &items[self.selected] {
            Item::Comic { path, .. } => Some(path.clone()),
            _ => None,
        };
        self.draw_sheet(
            ui,
            settings,
            (&before, &sheet),
            &items,
            active,
            &mut outcome,
        );
        if let Some((id, path)) = outcome.details.take() {
            self.tell_about(ui.ctx(), id, path);
        }
        if let Some(folder) = go {
            self.go_to(folder);
            ui.ctx().request_repaint();
        }
        if let Some(key) = spread {
            self.find_in_stack(&key, &items);
            self.open_stack(key);
            ui.ctx().request_repaint();
        }
        outcome
    }

    /// Backspace goes up a folder or out of a stack; Escape too, or clears the filter, or
    /// closes the library.
    fn go_up_on_keys(
        &mut self,
        ui: &egui::Ui,
        active: bool,
        settings: &LibrarySettings,
        outcome: &mut Outcome,
    ) {
        let pressed = |key| active && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let mouse_back = active
            && ui.rect_contains_pointer(ui.max_rect())
            && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1));
        let above = (settings.by_folder && self.filter.is_empty())
            .then(|| self.at.parent().map(Path::to_owned))
            .flatten();
        // Out of a stack one comes back to the folder it is in.
        let above = match &self.stack {
            Some(_) => self.filter.is_empty().then(|| self.at.clone()),
            None => above,
        };
        if let Some(above) = &above
            && (pressed(Key::Backspace) || mouse_back)
        {
            self.go_to(above.clone());
        } else if pressed(Key::Escape) {
            if let Some(above) = above {
                self.go_to(above);
            } else if self.filter.is_empty() {
                outcome.close = true;
            } else {
                self.filter.clear();
                self.selected = 0;
                // The comic that was looked for stays in view.
                self.find = self.picked.take();
                self.scroll_to_selected = true;
            }
        }
    }

    /// The item to bring into view: the comic asked for, or the stack or folder just left.
    fn item_to_show(&mut self, items: &[Item]) -> Option<usize> {
        if self.scanning.is_none()
            && let Some(wanted) = self.find.take()
        {
            return items.iter().position(|item| match item {
                Item::Folder(_) => false,
                Item::Stack(stack) => stack.comics.iter().any(|index| {
                    let comic = &self.comics[*index];
                    comic.path == wanted || comic.copies.iter().any(|(copy, _)| *copy == wanted)
                }),
                Item::Comic { index, path, .. } => {
                    *path == wanted
                        || self.comics[*index]
                            .copies
                            .iter()
                            .any(|(copy, _)| *copy == wanted)
                }
            });
        } else if let Some(left) = self.left_stack.take() {
            self.left = None;
            return items
                .iter()
                .position(|item| matches!(item, Item::Stack(stack) if stack.key == left));
        } else if let Some(left) = self.left.take() {
            return items.iter().position(|item| match item {
                Item::Folder(folder) => left.starts_with(&folder.path),
                _ => false,
            });
        }
        None
    }

    /// The covers in a scroll area of their own for every folder, which keeps the comic at the
    /// top in place when the covers change size from `before` to `sheet`.
    fn draw_sheet(
        &mut self,
        ui: &mut egui::Ui,
        settings: &LibrarySettings,
        (before, sheet): (&Sheet, &Sheet),
        items: &[Item],
        active: bool,
        outcome: &mut Outcome,
    ) {
        // Every folder keeps its own place.
        let scroll_id =
            egui::Id::unique("library_sheet").with((settings.by_folder, &self.at, &self.stack));
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(scroll_id)
            .auto_shrink(false)
            .scroll_source(egui::scroll_area::ScrollSource::ALL);
        if sheet != before {
            // The comic at the top stays there.
            let offset_id = scroll_id.with("offset");
            let offset: f32 = ui.data(|d| d.get_temp(offset_id)).unwrap_or(0.0);
            let row = (offset / before.cell.y).floor();
            let first = row as usize * before.columns;
            let rest = (offset / before.cell.y).fract() * sheet.cell.y;
            let offset = (first / sheet.columns) as f32 * sheet.cell.y + rest;
            scroll = scroll.vertical_scroll_offset(offset);
        }
        let output = scroll.show_viewport(ui, |ui, viewport| {
            self.draw_covers(ui, settings, (viewport, sheet), items, active, outcome);
        });
        let offset = output.state.clamped_offset().y;
        ui.data_mut(|d| d.insert_temp(scroll_id.with("offset"), offset));
    }
    fn draw_bar(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut LibrarySettings,
        listed: usize,
        active: bool,
        outcome: &mut Outcome,
    ) {
        let frame = egui::Frame::side_top_panel(ui.style());
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                self.draw_bar_choices(ui, settings, active);
                self.draw_count(ui, listed);
                // Where there is no room beside the count, the buttons go below, not over it.
                let needed = width_of_buttons(ui, settings);
                go_below_without(ui, needed);
                if room_in_row(ui) >= needed {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        draw_bar_buttons(ui, settings, outcome);
                    });
                } else {
                    draw_bar_buttons(ui, settings, outcome);
                }
            });
            if let Some(note) = &self.note {
                ui.colored_label(ui.visuals().warn_fg_color, tr(note));
            }
            if (settings.by_folder || self.stack.is_some()) && !settings.folders.is_empty() {
                self.draw_path(ui, settings);
            }
        });
    }

    /// The filter, what is shown, flat or by folder, series, order and the size of the covers.
    fn draw_bar_choices(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut LibrarySettings,
        active: bool,
    ) {
        let field = egui::TextEdit::singleline(&mut self.filter)
            .hint_text(tr("Filter by name or folder"))
            .desired_width(170.0);
        let field = ui.add_enabled(!settings.folders.is_empty(), field);
        if field.has_focus() && std::mem::take(&mut self.select_filter) {
            let mut state = egui::TextEdit::load_state(ui.ctx(), field.id).unwrap_or_default();
            let all = egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(self.filter.chars().count()),
            );
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), field.id);
        }
        if field.changed() {
            self.selected = 0;
            self.scroll_to_selected = true;
        }
        // Typing filters right away.
        if active && ui.memory(|m| m.focused().is_none()) {
            field.request_focus();
        }
        for (shown, label) in Shown::ALL {
            if ui
                .selectable_label(self.shown == shown, tr(label))
                .clicked()
            {
                self.shown = shown;
                self.selected = 0;
                self.scroll_to_selected = true;
            }
        }
        ui.separator();
        for (by_folder, label, about) in [
            (
                false,
                "Flat",
                "All comics at once, whatever folder they are in",
            ),
            (
                true,
                "Folders",
                "Folder by folder; Esc or Backspace goes one up",
            ),
        ] {
            let picked = ui
                .selectable_value(&mut settings.by_folder, by_folder, tr(label))
                .on_hover_text(tr(about));
            if picked.changed() {
                self.go_to(PathBuf::new());
            }
        }
        let stacks = ui
            .toggle_value(&mut settings.stacks, tr("Series"))
            .on_hover_text(tr("The comics of a series lie on one stack"));
        if stacks.changed() {
            self.stack = None;
            self.selected = 0;
            self.scroll_to_selected = true;
        }
        go_below_without(ui, 150.0);
        egui::ComboBox::from_id_salt("library_order")
            .selected_text(tr(settings.order.label()))
            .width(120.0)
            .show_ui(ui, |ui| {
                for order in Order::ALL {
                    let picked = ui.selectable_value(&mut settings.order, order, tr(order.label()));
                    if picked.changed() {
                        self.selected = 0;
                        self.scroll_to_selected = true;
                    }
                }
            });
        go_below_without(ui, ui.spacing().slider_width + 20.0);
        let size = egui::Slider::new(&mut settings.height, HEIGHTS).show_value(false);
        ui.add(size).on_hover_text(tr(format!(
            "Size of the covers ({} + Scroll)",
            crate::hotkeys::CTRL
        )));
    }

    /// How many comics are listed, of how many.
    fn draw_count(&self, ui: &mut egui::Ui, listed: usize) {
        let sure = |c: &&Comic| !c.unsure || self.proven.contains(&c.id);
        let all = self.comics.iter().filter(sure).count();
        let copies: usize = self.comics.iter().map(|c| c.copies.len()).sum();
        let mut count = if listed == all {
            format!("{all} comics")
        } else {
            // Without a word more, so that the buttons stay on the row.
            format!("{listed} of {all}")
        };
        if self.scanning.is_some() {
            count = format!("{count}, looking for more...");
        }
        let count = ui.label(tr(count));
        if copies > 0 {
            count.on_hover_text(tr(format!(
                "{copies} more files are copies of these and not listed twice"
            )));
        }
    }

    /// The comics that are being read, to change between them with one click.
    fn draw_begun(&mut self, ui: &mut egui::Ui, active: bool, outcome: &mut Outcome) {
        self.covers.get_or_insert_with(|| Covers::spawn(ui.ctx()));
        let begun = std::mem::take(&mut self.begun);
        let width = ui.available_width() - GAP;
        let least = BEGUN_WIDTHS.start() + GAP;
        let count = ((width / least) as usize).clamp(1, begun.len());
        let each = (width / count as f32 - GAP).min(*BEGUN_WIDTHS.end());
        let size = vec2(ui.available_width(), BEGUN_HEIGHT + 2.0 * GAP);
        let (strip, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let painter = ui.painter_at(strip);
        painter.rect_filled(strip, 0.0, Color32::from_gray(44));
        for (i, comic) in begun.iter().take(count).enumerate() {
            let corner = strip.min + vec2(GAP + i as f32 * (each + GAP), GAP);
            let card = Rect::from_min_size(corner, vec2(each, BEGUN_HEIGHT));
            let id = ui.scope_id().with(("begun", &comic.id));
            let response = ui.interact(card, id, egui::Sense::click());
            let hovered = response.hovered() && active;
            let back = if hovered { 84 } else { 66 };
            painter.rect_filled(card, 4.0, Color32::from_gray(back));
            let place = Rect::from_min_size(card.min, vec2(BEGUN_HEIGHT * SHAPE, BEGUN_HEIGHT));
            self.draw_cover(&painter, &comic.id, &comic.path, place);
            let beside = card.with_min_x(place.right()).shrink2(vec2(9.0, 7.0));
            let name = printable(ui.ctx(), &comic.title);
            let font = FontId::proportional(13.0);
            let mut job = egui::text::LayoutJob::simple(name, font, Color32::WHITE, beside.width());
            job.wrap.max_rows = 2;
            painter.galley(beside.min, painter.layout_job(job), Color32::WHITE);
            let line = beside.with_min_y(beside.bottom() - 5.0);
            painter.text(
                line.left_top() - vec2(0.0, 5.0),
                Align2::LEFT_BOTTOM,
                tr(if comic.total == 0 {
                    "Next issue".to_owned()
                } else {
                    format!("Page {} of {}", comic.page + 1, comic.total)
                }),
                FontId::proportional(12.0),
                Color32::from_gray(190),
            );
            if comic.total > 0 {
                let read = (comic.page + 1) as f32 / comic.total as f32;
                painter.rect_filled(line, 2.0, Color32::from_black_alpha(150));
                let done = line.with_max_x(line.left() + line.width() * read.min(1.0));
                painter.rect_filled(done, 2.0, ACCENT);
            }
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                outcome.pointed = Some(comic.path.clone());
            }
            if response.clicked() && active && !self.menu_open {
                outcome.open = Some(comic.path.clone());
            }
            let file = (comic.id.clone(), comic.path.clone());
            self.offer_menu(&response, &file, &[], active, outcome);
            response.on_hover_ui(|ui| {
                ui.set_max_width(420.0);
                ui.strong(printable(ui.ctx(), &comic.title));
                ui.label(comic.path.display().to_string());
                ui.weak(tr(super::menu::HINT));
            });
        }
        self.begun = begun;
    }

    /// Lets the covers of this frame be made before all others.
    pub(super) fn ask_for_covers(&mut self) {
        let wanted = std::mem::take(&mut self.wanted);
        self.covers_due = !wanted.is_empty();
        if let Some(covers) = &self.covers {
            covers.change(|queue| queue.visible = wanted);
        }
    }

    /// The way to the folder that is shown; a click goes back to a folder above.
    fn draw_path(&mut self, ui: &mut egui::Ui, settings: &LibrarySettings) {
        let mut go = None;
        ui.horizontal_wrapped(|ui| {
            let above = match &self.stack {
                Some(_) => Some(self.at.as_path()),
                None => self.at.parent(),
            };
            let up = ui.add_enabled(above.is_some(), egui::Button::new(tr("Up")));
            if up.on_hover_text(tr("Esc or Backspace")).clicked() {
                go = above.map(Path::to_owned);
            }
            let name = match &self.folders[..] {
                [root] => names_of(std::slice::from_ref(root)).remove(0),
                _ => "Library".into(),
            };
            let mut way = vec![(name, PathBuf::new())];
            for part in self.at.components() {
                let path = way[way.len() - 1].1.join(part);
                way.push((part.as_os_str().to_string_lossy().into_owned(), path));
            }
            if let Some(open) = &self.stack {
                let series = self.comics.iter().map(|c| self.series_of(c, settings));
                let name = series
                    .filter(|(key, _)| key == open)
                    .find_map(|(_, name)| name);
                way.push((name.unwrap_or(open).to_owned(), PathBuf::new()));
            }
            let here = way.len() - 1;
            for (i, (name, path)) in way.into_iter().enumerate() {
                if i > 0 {
                    ui.weak(tr("/"));
                }
                let name = printable(ui.ctx(), &name);
                if i == here {
                    ui.strong(tr(name));
                } else if ui.button(tr(name)).clicked() {
                    go = Some(path);
                }
            }
            if let Some(open) = &self.stack {
                let there = (0..self.comics.len())
                    .filter(|at| self.series_of(&self.comics[*at], settings).0 == open);
                let issues: Vec<_> = there.map(|at| self.issue_of(at)).collect();
                if let Some(missing) = crate::series::order::missing(&issues) {
                    ui.separator();
                    ui.label(tr(format!("Missing numbers: {missing}")))
                        .on_hover_text(tr("Between the first and the last issue you have"));
                }
            }
        });
        if let Some(folder) = go {
            self.go_to(folder);
        }
    }

    fn draw_empty(
        &self,
        ui: &mut egui::Ui,
        window: Rect,
        settings: &LibrarySettings,
        outcome: &mut Outcome,
    ) {
        let text = if settings.folders.is_empty() {
            "Choose the folders with your comics, or drop one here. Comics in the folders inside \
             them are listed too."
        } else if let Some(error) = &self.error {
            error
        } else if self.scanning.is_some() {
            "Looking for comics..."
        } else if self.comics.is_empty() {
            "There are no comics in the folders of the library."
        } else {
            match self.shown {
                _ if !self.filter.is_empty() => "No comic fits the filter.",
                Shown::Unread => "There are no unread comics here.",
                Shown::Started => "No comic here is begun and not finished.",
                Shown::Finished => "No comic here is read to the end yet.",
                Shown::All => "There are no comics here.",
            }
        };
        let lost = settings.folders.is_empty() || self.error.is_some();
        ui.vertical_centered(|ui| {
            ui.add_space(window.height() * 0.4);
            let text = egui::RichText::new(tr(text)).size(18.0);
            ui.label(text.color(Color32::from_gray(220)));
            ui.add_space(12.0);
            if self.error.is_some() && ui.button(tr("Try again (F5)")).clicked() {
                outcome.refresh = true;
            }
            if lost && ui.button(tr("Add folders...")).clicked() {
                outcome.add_folders = true;
            }
            let hidden =
                !self.comics.is_empty() && (self.shown != Shown::All || !self.filter.is_empty());
            if hidden && !lost && ui.button(tr("Show all comics")).clicked() {
                outcome.show_all = true;
            }
        });
    }
}

/// Close, Online, other devices and the library folders, from the right.
fn draw_bar_buttons(ui: &mut egui::Ui, settings: &LibrarySettings, outcome: &mut Outcome) {
    if ui.button(tr("Close")).on_hover_text(tr("Esc")).clicked() {
        outcome.close = true;
    }
    #[cfg(feature = "online")]
    if !crate::lock::is_locked()
        && ui
            .button(tr(online_label()))
            .on_hover_text(tr(
                "Find manga through Aidoku sources from repositories you add, \
                     and save chapters here to read",
            ))
            .clicked()
    {
        outcome.online = true;
    }
    if !settings.folders.is_empty()
        && ui
            .button(tr("Other devices..."))
            .on_hover_text(tr(format!(
                "Read these comics on a TV, tablet, phone or e-reader at home, \
                 in its browser ({})",
                crate::hotkeys::primary_label(crate::hotkeys::Action::ToggleDevices)
            )))
            .clicked()
    {
        outcome.devices = true;
    }
    let Some(text) = folders_label(settings) else {
        return;
    };
    let menu = |ui: &mut egui::Ui| {
        draw_folders(ui, &settings.folders, outcome);
        if outcome.add_folders {
            ui.close();
        }
    };
    ui.menu_button(tr(text), menu)
        .response
        .on_hover_text(tr("Add folders to the library, or take some out"));
}

#[cfg(feature = "online")]
fn online_label() -> String {
    match crate::online::follow::new_chapters() {
        0 => "Online...".to_owned(),
        new => format!("Online... ({new} new)"),
    }
}

/// What the button of the folders says; `None` without any.
fn folders_label(settings: &LibrarySettings) -> Option<String> {
    match &settings.folders[..] {
        [] => None,
        [folder] => {
            let name = folder.file_name().unwrap_or(folder.as_os_str());
            let name: String = name.to_string_lossy().chars().take(30).collect();
            Some(format!("Folder: {name}"))
        }
        folders => Some(format!("{} folders", folders.len())),
    }
}

/// How much room the buttons at the end of the bar need.
fn width_of_buttons(ui: &egui::Ui, settings: &LibrarySettings) -> f32 {
    let folders = folders_label(settings);
    let mut names = vec!["Close"];
    #[cfg(feature = "online")]
    let online = online_label();
    #[cfg(feature = "online")]
    names.push(&online);
    if let Some(folders) = &folders {
        names.extend(["Other devices...", folders]);
    }
    let font = egui::TextStyle::Button.resolve(ui.style());
    let beside = 2.0 * ui.spacing().button_padding.x + ui.spacing().item_spacing.x;
    let width = |name: &str| {
        let text = (tr(name), font.clone(), Color32::WHITE);
        let text = ui.painter().layout_no_wrap(text.0, text.1, text.2);
        text.size().x + beside
    };
    names.into_iter().map(width).sum()
}

fn room_in_row(ui: &egui::Ui) -> f32 {
    ui.max_rect().right() - ui.cursor().left()
}

/// Lists and sliders do not go to the next row by themselves.
fn go_below_without(ui: &mut egui::Ui, room: f32) {
    if room_in_row(ui) < room {
        ui.end_row();
    }
}
