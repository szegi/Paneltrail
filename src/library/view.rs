//! The library window: its bar, the row of begun comics, the path of folders and the empty sheet.

use super::covers::Covers;
use super::keys;
use super::shelf::{comics_in, printable};
use super::{
    BEGUN_HEIGHTS, BEGUN_WIDTHS, Comic, GAP, HEIGHTS, Item, Library, LibrarySettings, Order,
    Outcome, SHAPE, SIDE, Sheet, Shown, names_of, shown_name,
};
use crate::app::menu_name;
use crate::history::History;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use egui::{Align2, FontId, Key, Rect, vec2};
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
        self.draw_bar(ui, settings, active, &mut outcome);

        // From the edge of the bar on, without the usual space between two things.
        let mut whole = ui.available_rect_before_wrap();
        whole.min.y -= ui.spacing().item_spacing.y;
        outcome.area = Some(whole);
        let ground = crate::theme::of(ui.visuals()).ground;
        ui.painter().rect_filled(whole, 0.0, ground);
        if row
            && !self.begun.is_empty()
            && self.filter.is_empty()
            && self.shown == Shown::All
            && self.stack.is_none()
        {
            self.draw_begun(ui, active, &mut outcome);
        }
        let items = self.listing(history, settings);
        self.draw_choice(ui, settings, comics_in(&items));
        // What is listed may have been changed just now.
        let items = self.listing(history, settings);
        self.selected = self.selected.min(items.len().saturating_sub(1));
        if let Some(at) = self.item_to_show(&items) {
            self.selected = at;
            self.scroll_to_selected = true;
        }

        let window = ui.available_rect_before_wrap();
        outcome.sheet = Some(window);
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

    /// One row: the name, the filter, opening a file, and menus for how it is shown and the rest.
    fn draw_bar(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut LibrarySettings,
        active: bool,
        outcome: &mut Outcome,
    ) {
        /// Below this width the name leaves its room to the filter.
        const NAME_FROM: f32 = 760.0;
        let frame = egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin {
            left: SIDE as i8,
            right: SIDE as i8,
            top: 8,
            bottom: 8,
        });
        let bar = frame.show(ui, |ui| {
            let width = ui.available_width();
            ui.set_width(width);
            let row = egui::vec2(width, crate::theme::CONTROL);
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(row, layout, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                if width >= NAME_FROM {
                    ui.heading(tr("Library"));
                    ui.add_space(8.0);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.draw_bar_buttons(ui, settings, outcome);
                    if !settings.folders.is_empty() {
                        ui.with_layout(layout, |ui| self.draw_filter(ui, active));
                    }
                });
            });
            if let Some(note) = &self.note {
                ui.colored_label(ui.visuals().warn_fg_color, tr(note));
            }
        });
        crate::theme::set_bar_bottom(ui.ctx(), bar.response.rect.bottom());
    }

    fn draw_filter(&mut self, ui: &mut egui::Ui, active: bool) {
        let field = egui::TextEdit::singleline(&mut self.filter)
            .hint_text(tr("Filter by name or folder"))
            .margin(egui::vec2(8.0, 5.0))
            .desired_width(ui.available_width().min(360.0) - 16.0);
        let field = ui.add(field);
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
    }

    /// From the right: the rest, how it is shown, a file, new chapters, and the way back.
    fn draw_bar_buttons(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut LibrarySettings,
        outcome: &mut Outcome,
    ) {
        ui.spacing_mut().item_spacing.x = 4.0;
        crate::theme::make_bar(ui);
        lasting_menu(&menu_name("More"))
            .ui(ui, |ui| draw_rest(ui, settings, outcome))
            .0
            .on_hover_text(tr("Folders, other devices, stats and settings"));
        if !settings.folders.is_empty() {
            lasting_menu(&menu_name("View"))
                .ui(ui, |ui| self.draw_view_menu(ui, settings))
                .0
                .on_hover_text(tr("Order, size of the covers, folders and series"));
            let open = ui.button(tr("Open a file..."));
            if open
                .on_hover_text(hotkeys::primary_label(Action::Open))
                .clicked()
            {
                outcome.key = Some(Action::Open);
            }
        }
        #[cfg(feature = "online")]
        if crate::online::follow::new_chapters() > 0
            && !crate::lock::is_locked()
            && ui.button(tr(online_label())).clicked()
        {
            outcome.online = true;
        }
        if self.over_comic {
            let back = ui.button(tr("Back to the comic"));
            if back.on_hover_text(tr("Esc")).clicked() {
                outcome.close = true;
            }
        }
    }

    /// The order, the size of the covers, and whether folders and series lie together.
    fn draw_view_menu(&mut self, ui: &mut egui::Ui, settings: &mut LibrarySettings) {
        let mut changed = false;
        ui.weak(tr("Order"));
        for order in Order::ALL {
            changed |= crate::theme::outlined(ui, |ui| {
                ui.radio_value(&mut settings.order, order, tr(order.label()))
            })
            .changed();
        }
        ui.separator();
        ui.weak(tr("Size of the covers"));
        let size = egui::Slider::new(&mut settings.height, HEIGHTS).show_value(false);
        ui.add(size)
            .on_hover_text(tr(format!("{} + Scroll", hotkeys::CTRL)));
        ui.separator();
        for (by_folder, label, about) in [
            (
                false,
                "All comics at once",
                "All comics at once, whatever folder they are in",
            ),
            (
                true,
                "Folder by folder",
                "Folder by folder; Esc or Backspace goes one up",
            ),
        ] {
            let picked = crate::theme::outlined(ui, |ui| {
                ui.radio_value(&mut settings.by_folder, by_folder, tr(label))
            })
            .on_hover_text(tr(about));
            if picked.changed() {
                self.go_to(PathBuf::new());
            }
        }
        let stacks = crate::theme::menu_check(ui, &mut settings.stacks, "Series on stacks", None)
            .on_hover_text(tr("The comics of a series lie on one stack"));
        if stacks.changed() {
            self.stack = None;
            changed = true;
        }
        if changed {
            self.selected = 0;
            self.scroll_to_selected = true;
        }
    }

    /// Right above the covers: which of them are listed and how many, and the folder.
    fn draw_choice(&mut self, ui: &mut egui::Ui, settings: &LibrarySettings, listed: usize) {
        if settings.folders.is_empty() {
            return;
        }
        let margin = egui::Margin {
            left: SIDE as i8,
            right: SIDE as i8,
            top: 6,
            bottom: 0,
        };
        egui::Frame::NONE.inner_margin(margin).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                for (shown, label) in Shown::ALL {
                    let chip = egui::Button::new(tr(label))
                        .selected(self.shown == shown)
                        .corner_radius(14);
                    if ui.add(chip).clicked() {
                        self.shown = shown;
                        self.selected = 0;
                        self.scroll_to_selected = true;
                    }
                }
                ui.add_space(4.0);
                self.draw_count(ui, listed);
            });
            if settings.by_folder || self.stack.is_some() {
                self.draw_path(ui, settings);
            }
        });
    }

    /// How many comics are listed, of how many.
    fn draw_count(&self, ui: &mut egui::Ui, listed: usize) {
        let sure = |c: &&Comic| !c.unsure || self.proven.contains(&c.id);
        let all = self.comics.iter().filter(sure).count();
        let copies: usize = self.comics.iter().map(|c| c.copies.len()).sum();
        let mut count = if listed == all {
            format!("{all} comics")
        } else {
            format!("{listed} of {all}")
        };
        if self.scanning.is_some() {
            count = format!("{count}, looking for more...");
        }
        let count = ui.weak(tr(count));
        if copies > 0 {
            count.on_hover_text(tr(format!(
                "{copies} more files are copies of these and not listed twice"
            )));
        }
    }

    /// The comics that are being read, to go on with one click. The last one is the largest.
    fn draw_begun(&mut self, ui: &mut egui::Ui, active: bool, outcome: &mut Outcome) {
        /// How much wider the first card is than the others.
        const FIRST: f32 = 1.6;
        /// Where the window is lower than this, the covers of the library need the room.
        const LOW: f32 = 560.0;
        self.covers.get_or_insert_with(|| Covers::spawn(ui.ctx()));
        let colors = crate::theme::of(ui.visuals());
        let begun = std::mem::take(&mut self.begun);
        let height = if ui.available_height() < LOW {
            BEGUN_HEIGHTS.start()
        } else {
            BEGUN_HEIGHTS.end()
        };
        // Half a gap less at each side than the margins, as every card has a gap after it.
        let width = ui.available_width() - 2.0 * SIDE + GAP;
        let least = BEGUN_WIDTHS.start() + GAP;
        let count = ((width / least + 1.0 - FIRST) as usize).clamp(1, begun.len());
        let parts = count as f32 - 1.0 + FIRST;
        let each = ((width - GAP * count as f32) / parts).min(*BEGUN_WIDTHS.end());
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: SIDE as i8,
                right: SIDE as i8,
                top: 12,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.label(crate::theme::section_name(tr("Continue reading")))
            });
        let size = vec2(ui.available_width(), height + 16.0);
        let (strip, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let painter = ui.painter_at(strip);
        let mut left = strip.left() + SIDE;
        for (i, comic) in begun.iter().take(count).enumerate() {
            let wide = if i == 0 { each * FIRST } else { each };
            let card = Rect::from_min_size(egui::pos2(left, strip.top()), vec2(wide, *height));
            left += wide + GAP;
            let id = ui.scope_id().with(("begun", &comic.id));
            let response = ui.interact(card, id, egui::Sense::click());
            let hovered = response.hovered() && active;
            let (back, edge) = if hovered {
                (colors.hovered, colors.accent)
            } else {
                (colors.surface, colors.line)
            };
            let edge = egui::Stroke::new(1.0, edge);
            painter.rect(card, 6.0, back, edge, egui::StrokeKind::Inside);
            let inside = card.shrink(6.0);
            let place =
                Rect::from_min_size(inside.min, vec2(inside.height() * SHAPE, inside.height()));
            self.draw_cover(&painter, &comic.id, &comic.path, place);
            let beside = inside
                .with_min_x(place.right() + 10.0)
                .shrink2(vec2(2.0, 2.0));
            let name = printable(ui.ctx(), &shown_name(&comic.title));
            let font = if i == 0 {
                FontId::new(16.0, crate::theme::semibold())
            } else {
                FontId::proportional(14.0)
            };
            let mut job = egui::text::LayoutJob::simple(name, font, colors.text, beside.width());
            job.wrap.max_rows = 2;
            painter.galley(beside.min, painter.layout_job(job), colors.text);
            // The first one has the button that this row is for.
            let read = (i == 0 && beside.width() >= 200.0).then(|| {
                let size = vec2(84.0, crate::theme::WINDOW_CONTROL);
                Align2::RIGHT_BOTTOM.align_size_within_rect(size, beside)
            });
            let free = read.map_or(beside.right(), |button| button.left() - 12.0);
            let line = beside.with_max_x(free).with_min_y(beside.bottom() - 4.0);
            painter.text(
                line.left_top() - vec2(0.0, 4.0),
                Align2::LEFT_BOTTOM,
                tr(if comic.total == 0 {
                    "Next issue".to_owned()
                } else {
                    format!("Page {} of {}", comic.page + 1, comic.total)
                }),
                FontId::proportional(12.0),
                colors.quiet,
            );
            if comic.total > 0 {
                let part = (comic.page + 1) as f32 / comic.total as f32;
                painter.rect_filled(line, 2.0, colors.line);
                let done = line.with_max_x(line.left() + line.width() * part.min(1.0));
                painter.rect_filled(done, 2.0, colors.accent);
            }
            let button = read.is_some_and(|place| {
                let button = crate::theme::primary_button(ui, tr("Read on"));
                // Not in this one, which would go on right below the button.
                let mut own = ui.new_child(egui::UiBuilder::new().max_rect(place));
                own.put(place, button).clicked()
            });
            if hovered {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                outcome.pointed = Some(comic.path.clone());
            }
            if (response.clicked() || button) && active && !self.menu_open {
                outcome.open = Some(comic.path.clone());
            }
            let file = (comic.id.clone(), comic.path.clone());
            self.offer_menu(&response, &file, &[], active, outcome);
            response.on_hover_ui(|ui| {
                ui.set_max_width(420.0);
                crate::theme::strong(ui, printable(ui.ctx(), &comic.title));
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
                    crate::theme::strong(ui, tr(name));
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
            ui.add_space(window.height() * 0.3);
            let text = egui::RichText::new(tr(text)).size(18.0);
            ui.label(text);
            ui.add_space(12.0);
            if self.error.is_some() && ui.button(tr("Try again (F5)")).clicked() {
                outcome.refresh = true;
            }
            if settings.folders.is_empty() {
                if crate::theme::primary(ui, tr("Choose folders...")).clicked() {
                    outcome.add_folders = true;
                }
                ui.add_space(4.0);
                if ui.button(tr("Open one file...")).clicked() {
                    outcome.key = Some(Action::Open);
                }
            } else if lost && ui.button(tr("Add folders...")).clicked() {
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

/// The folders, reading elsewhere, and the windows of the program.
fn draw_rest(ui: &mut egui::Ui, settings: &LibrarySettings, outcome: &mut Outcome) {
    let entry = |ui: &mut egui::Ui, name: &str, action: Option<Action>| {
        let mut button = egui::Button::selectable(false, tr(name));
        if let Some(action) = action {
            button = button.shortcut_text(hotkeys::primary_label(action));
        }
        let button = ui.add(button);
        if button.clicked() {
            ui.close();
        }
        button
    };
    ui.weak(tr("Comics folders"));
    if entry(ui, "Add folders...", None).clicked() {
        outcome.add_folders = true;
    }
    if !settings.folders.is_empty() {
        let refresh = egui::Button::selectable(false, tr("Look for new comics"));
        if ui.add(refresh.shortcut_text("F5")).clicked() {
            outcome.refresh = true;
            ui.close();
        }
    }
    // Last, and by a name that nobody takes for deleting comics.
    let gone = |ui: &mut egui::Ui, folder: &PathBuf, name: String, outcome: &mut Outcome| {
        let whole = printable(ui.ctx(), &folder.display().to_string());
        let hint = format!("{whole}\n{}", tr("Only from the library. The files stay"));
        let button = ui.add(egui::Button::selectable(false, name));
        if button.on_hover_text(hint).clicked() {
            outcome.remove_folder = Some(folder.clone());
            ui.close();
        }
    };
    match &settings.folders[..] {
        [] => {}
        [only] => gone(ui, only, tr("Stop showing this folder"), outcome),
        folders => {
            ui.menu_button(tr("Stop showing a folder"), |ui| {
                for (folder, name) in folders.iter().zip(names_of(folders)) {
                    gone(ui, folder, printable(ui.ctx(), &name), outcome);
                }
            });
        }
    }
    ui.separator();
    #[cfg(feature = "online")]
    if !crate::lock::is_locked()
        && entry(ui, &online_label(), None)
            .on_hover_text(tr(
                "Find manga through Aidoku sources from repositories you add, \
                     and save chapters here to read",
            ))
            .clicked()
    {
        outcome.online = true;
    }
    let actions = [
        ("Other devices...", Action::ToggleDevices),
        ("Reading stats", Action::ToggleReading),
        ("Incognito", Action::Incognito),
        ("Full screen", Action::ToggleFullscreen),
        ("Settings", Action::ToggleSettings),
        ("Shortcuts", Action::ToggleAbout),
    ];
    for (name, action) in actions {
        if action == Action::ToggleDevices && settings.folders.is_empty() {
            continue;
        }
        if entry(ui, name, Some(action)).clicked() {
            outcome.key = Some(action);
        }
    }
    if entry(ui, "About Paneltrail", None).clicked() {
        outcome.about = true;
    }
}

/// A menu that stays open while its fields are used.
fn lasting_menu(name: &str) -> egui::containers::menu::MenuButton<'_> {
    egui::containers::menu::MenuButton::new(name).config(
        egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
    )
}

#[cfg(feature = "online")]
fn online_label() -> String {
    match crate::online::follow::new_chapters() {
        0 => "Online...".to_owned(),
        new => format!("Online... ({new} new)"),
    }
}
