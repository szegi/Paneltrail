//! Drawing the pinboard: the cards in rows, their pictures and notes, and the popup that confirms a pin.

use super::others::Others;
use super::share::{Done, Kind};
use super::{CAPTION, Choice, GAP, Pin, Pinboard, Place, Popup, ROW_HEIGHT, SHAPES};
use crate::app::menu_name;
use crate::hotkeys::{self, Action, CTRL};
use crate::lang::tr;
use crate::naming;
use crate::theme::{self, Part};
use egui::containers::menu::MenuButton;

/// How long the popup stays when nobody touches it, in seconds.
const POPUP_SECONDS: f64 = 12.0;

/// What was asked of one pin.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Wish {
    Go,
    Copy,
    Save,
    Card,
    Clip,
    Remove,
    /// In front of the card at this place.
    Move(usize),
}

pub(super) type Filter<'a> = &'a dyn Fn(&egui::Painter, egui::Rect);

/// From this width on there is room for the panel with the options beside the pins.
const WIDE: f32 = 760.0;

impl Pinboard {
    /// Draws the picture of a pin into `frame`. `filter` changes its colors as on the pages.
    pub(super) fn draw_picture(
        &self,
        painter: &egui::Painter,
        pin: &Pin,
        frame: egui::Rect,
        filter: Filter<'_>,
    ) {
        painter.rect_filled(frame, 4.0, egui::Color32::from_gray(20));
        let message = match self.pictures.get(&pin.id) {
            Some(Ok(texture)) => {
                let size = texture.size_vec2();
                let scale = (frame.size() / size).min_elem();
                let place = egui::Rect::from_center_size(frame.center(), size * scale);
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(texture.id(), place, uv, egui::Color32::WHITE);
                filter(painter, place);
                // White margins would run into a light window.
                let edge = egui::Stroke::new(1.0, egui::Color32::from_gray(128));
                painter.rect_stroke(place, 0.0, edge, egui::StrokeKind::Inside);
                return;
            }
            Some(Err(message)) => message.as_str(),
            None => "...",
        };
        let font = egui::FontId::proportional(12.0);
        let width = (frame.width() - 12.0).max(20.0);
        let text = painter.layout(tr(message), font, egui::Color32::GRAY, width);
        let corner = frame.center() - text.size() / 2.0;
        painter.galley(corner, text, egui::Color32::GRAY);
    }

    /// The note of a pin, to be typed in place.
    fn note_field(
        &mut self,
        ui: &mut egui::Ui,
        pin: &Pin,
        width: f32,
        framed: bool,
    ) -> egui::Response {
        let mut text = match &self.draft {
            Some((id, draft)) if *id == pin.id => draft.clone(),
            _ => pin.note.clone(),
        };
        let new_row = egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter);
        let field = egui::TextEdit::multiline(&mut text)
            .id(egui::Id::unique(("pin_note", pin.id, framed)))
            .hint_text(tr("Write a note: click here or press Enter"))
            .desired_rows(2)
            .return_key(new_row)
            .desired_width(width);
        let response = ui.add(field);
        // Enter ends the note, and Shift+Enter starts a new row in it.
        let enter = |i: &egui::InputState| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift;
        if response.has_focus() && !response.gained_focus() && ui.input(enter) {
            response.surrender_focus();
        }
        if response.has_focus() || response.lost_focus() {
            if self.draft.as_ref().is_some_and(|(id, _)| *id != pin.id) {
                self.keep_note();
            }
            self.draft = Some((pin.id, text));
            self.draft_outside = ui.ctx().viewport_id() != egui::ViewportId::ROOT;
            if !response.has_focus() {
                self.keep_note();
            }
        }
        response
    }

    /// The note under a card: one row of it, and all of it while the reader writes.
    fn note_line(&mut self, ui: &mut egui::Ui, pin: &Pin, frame: egui::Rect) {
        let writing = self.draft.as_ref().is_some_and(|(id, _)| *id == pin.id);
        let in_popup = self.popup.as_ref().is_some_and(|popup| popup.id == pin.id);
        if !writing || in_popup {
            let row = pin.note.split_whitespace().collect::<Vec<_>>().join(" ");
            let text = if row.is_empty() {
                egui::RichText::new(tr("Add a note")).weak()
            } else {
                egui::RichText::new(row)
            };
            let label = egui::Label::new(text).truncate().selectable(false);
            let line = ui
                .add(label.sense(egui::Sense::click()))
                .on_hover_cursor(egui::CursorIcon::Text);
            if line.clicked() {
                self.keep_note();
                self.draft = Some((pin.id, pin.note.clone()));
                self.draft_outside = ui.ctx().viewport_id() != egui::ViewportId::ROOT;
                ui.ctx().request_repaint();
            }
            if !pin.note.is_empty() {
                line.on_hover_text(&pin.note);
            }
            return;
        }
        // Over the other cards, as a note can have many rows.
        egui::Area::new(egui::Id::unique(("pin_note_area", pin.id)))
            .order(egui::Order::Tooltip)
            .fixed_pos(ui.next_widget_position() - egui::vec2(6.0, 8.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let field = self.note_field(ui, pin, frame.width().max(220.0), false);
                    if !field.has_focus() && !field.lost_focus() {
                        field.request_focus();
                    }
                    ui.weak(tr("Enter: done · Shift+Enter: new row"));
                });
            });
    }

    /// The window after pinning something. It leaves the keys to the page until the reader wants
    /// to write a note, and goes away by itself. `top` is where the page area begins.
    pub fn show_popup(&mut self, ctx: &egui::Context, top: f32, filter: Filter<'_>) {
        self.take_pictures(ctx);
        let Some(Popup { id, until }) = self.popup else {
            return;
        };
        let Some(pin) = self.pins.iter().find(|pin| pin.id == id).cloned() else {
            self.close_popup();
            return;
        };
        let now = ctx.input(|i| i.time);
        let mut done = false;
        let mut remove = false;
        let mut writing = false;
        let shown = egui::Area::new(egui::Id::unique("pinned"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-14.0, top + 12.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let height = 96.0;
                        let size = egui::vec2(height * pin.shape.clamp(0.5, 1.5), height);
                        let (frame, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                        self.draw_picture(ui.painter(), &pin, frame, filter);
                        ui.vertical(|ui| {
                            crate::theme::strong(
                                ui,
                                tr(format!("{}: on the pinboard", pin.title())),
                            );
                            let nothing = ui.memory(|m| m.focused().is_none());
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let field = self.note_field(ui, &pin, 230.0, true);
                            writing = field.has_focus();
                            done = field.lost_focus() && enter;
                            if enter && nothing && !done && until.is_some() {
                                field.request_focus();
                                writing = true;
                            }
                            if writing {
                                ui.weak(tr("Enter: done · Shift+Enter: new row"));
                            }
                            ui.horizontal(|ui| {
                                done |= ui.button(tr("Done")).clicked();
                                remove = ui.button(tr("Remove")).clicked();
                            });
                        });
                    });
                });
            });
        if remove {
            self.remove(id);
        }
        let first = until.is_none();
        let hovered = shown.response.contains_pointer();
        let until = match until {
            Some(until) if !writing && !hovered => until,
            _ => now + POPUP_SECONDS,
        };
        let elsewhere = !first && shown.response.clicked_elsewhere();
        if done || remove || elsewhere || now >= until {
            self.close_popup();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(until - now));
            let until = Some(until);
            self.popup = Some(Popup { id, until });
        }
    }

    /// The board itself. `back` names the place the reader left for a pin.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        can_add: bool,
        back: Option<&str>,
        filter: Filter<'_>,
    ) -> Option<Choice> {
        if !self.open {
            return None;
        }
        /// Below this width the name has no room beside a button.
        const SWITCH_FROM: f32 = 480.0;
        let screen = theme::room(ctx);
        let width = (screen.width() - 90.0).clamp(200.0, 1400.0);
        let height = (screen.height() - 110.0).max(150.0);
        let mut open = true;
        let mut crossed = false;
        let mut choice = None;
        egui::Window::new(tr("Pinboard"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            // Above the status line at the edge of the page.
            .order(egui::Order::Foreground)
            .constrain_to(screen)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(width);
                let header = theme::header(ui);
                crossed = theme::wide_cross(ui);
                let switch;
                if width >= SWITCH_FROM {
                    let place = header.with_max_x(header.right() - theme::WINDOW_CONTROL - 12.0);
                    let layout = egui::Layout::right_to_left(egui::Align::Center);
                    let place = egui::UiBuilder::new().max_rect(place).layout(layout);
                    let mut bar = ui.new_child(place);
                    bar.set_clip_rect(screen);
                    switch = self.draw_switch(&mut bar);
                } else {
                    switch = self.draw_switch(ui);
                }
                choice = self.contents(ui, width, height, can_add, back, filter);
                if switch {
                    choice = Some(Choice::Switch);
                }
            });
        if crossed || !open || choice.as_ref().is_some_and(Choice::leaves) {
            self.close();
        }
        choice
    }

    /// Draws the board in a window of its own.
    pub fn show_outside(
        &mut self,
        ui: &mut egui::Ui,
        can_add: bool,
        back: Option<&str>,
        filter: Filter<'_>,
    ) -> Option<Choice> {
        let margin = egui::Frame::new().inner_margin(10.0);
        let board = margin.show(ui, |ui| {
            let size = ui.available_size();
            let height = (size.y - 34.0).max(60.0);
            self.contents(ui, size.x, height, can_add, back, filter)
        });
        board.inner
    }

    fn contents(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        height: f32,
        can_add: bool,
        back: Option<&str>,
        filter: Filter<'_>,
    ) -> Option<Choice> {
        self.take_errands(ui.ctx());
        if !ui.ctx().text_edit_focused()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))
        {
            self.put_back();
        }
        let mut choice = None;
        // In a narrow or enlarged window the options go on in rows above the pins.
        if width >= WIDE {
            ui.set_height(height);
            theme::side_panel(ui, "pins_options", |ui, part| match part {
                Part::Options => {
                    let chosen = self.draw_buttons(ui, can_add, back);
                    choice = chosen.or(choice.take());
                }
                Part::Foot => {
                    self.draw_message(ui);
                    ui.add_space(4.0);
                    let chosen = self.draw_save_menu(ui);
                    choice = chosen.or(choice.take());
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                choice = self.draw_buttons(ui, can_add, back);
                choice = self.draw_save_menu(ui).or(choice.take());
            });
            ui.horizontal_wrapped(|ui| self.draw_message(ui));
            ui.add_space(4.0);
        }
        let most = if width >= WIDE { height } else { height - 22.0 };
        egui::ScrollArea::vertical()
            .max_height(most)
            .min_scrolled_height(most)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                // Leaves room for the scroll bar.
                let room = (ui.available_width() - 14.0).max(0.0);
                if self.others.is_some() {
                    self.draw_search(ui);
                    if let Some(spot) = self.draw_others(ui, room, filter) {
                        choice = Some(Choice::Open(spot));
                    }
                } else {
                    choice = self.draw_own(ui, room, filter).or(choice.take());
                }
            });
        choice
    }

    fn draw_buttons(
        &mut self,
        ui: &mut egui::Ui,
        can_add: bool,
        back: Option<&str>,
    ) -> Option<Choice> {
        let mut choice = None;
        let mut all = self.others.is_some();
        let about = "The pins of every comic, to go to the comic they are from";
        ui.add_enabled_ui(self.place.is_some(), |ui| {
            let choices = [
                (false, tr("This comic"), String::new()),
                (true, tr("All comics"), tr(about)),
            ];
            theme::segments(ui, &mut all, choices);
        });
        if all != self.others.is_some() {
            self.keep_note();
            self.others = all.then_some(Others::Wanted);
            ui.ctx().request_repaint();
        }
        ui.end_row();
        if can_add && ui.button(tr("Pin this view")).clicked() {
            choice = Some(Choice::Add);
        }
        if let Some(back) = back
            && ui.button(tr(back)).clicked()
        {
            choice = Some(Choice::Back);
        }
        if let Some(pin) = self.removed.last() {
            let undo = format!("Undo: put {} back", pin.title().to_lowercase());
            let more = match self.removed.len() {
                1 => String::new(),
                n => format!(" (and {} more after it)", n - 1),
            };
            let hint = format!("{CTRL}+Z{more}");
            if ui.button(tr(undo)).on_hover_text(tr(hint)).clicked() {
                self.put_back();
            }
        }
        if self.others.is_none() && self.is_sorted_by_hand() {
            let sort = ui
                .button(tr("Sort by page"))
                .on_hover_text(tr("Forget the order you dragged the cards into"));
            if sort.clicked() {
                self.sort_by_page();
            }
        } else if self.others.is_none() && !self.unsorted.is_empty() {
            let back = ui.button(tr("Back to my order")).on_hover_text(tr(
                "As you had dragged the cards before they were sorted by page",
            ));
            if back.clicked() {
                self.unsort();
            }
        }
        if self.outside && self.draw_switch(ui) {
            choice = Some(Choice::Switch);
        }
        choice
    }

    /// Moves the board to a window of its own, or back.
    fn draw_switch(&self, ui: &mut egui::Ui) -> bool {
        let (text, hint) = if self.outside {
            (
                "Back to the main window",
                "Show the pins in the main window again",
            )
        } else {
            (
                "Own window",
                "Keep the pins in a window of their own, for example on a second monitor",
            )
        };
        ui.button(tr(text)).on_hover_text(tr(hint)).clicked()
    }

    fn draw_save_menu(&mut self, ui: &mut egui::Ui) -> Option<Choice> {
        let mut choice = None;
        ui.add_enabled_ui(!self.is_bare(), |ui| {
            let button = theme::primary_button(ui, menu_name("Save"));
            MenuButton::from_button(button).ui(ui, |ui| {
                if ui
                    .button(tr("All on one picture…"))
                    .on_hover_text(tr("All pins shown here with their notes"))
                    .clicked()
                {
                    ui.close();
                    self.save_poster(ui.ctx());
                }
                if self.others.is_some() || self.pins.is_empty() {
                    return;
                }
                if ui
                    .button(tr("Each as a card…"))
                    .on_hover_text(tr("With the shape and the caption the last card had"))
                    .clicked()
                {
                    ui.close();
                    choice = Some(Choice::SaveEach(Kind::Card));
                }
                if ui.button(tr("Each as a picture…")).clicked() {
                    ui.close();
                    choice = Some(Choice::SaveEach(Kind::Picture));
                }
            });
        });
        choice
    }

    /// Nothing is shown.
    fn is_bare(&self) -> bool {
        match &self.others {
            None => self.pins.is_empty(),
            Some(Others::Found(groups)) => groups.is_empty(),
            Some(_) => true,
        }
    }

    fn draw_message(&mut self, ui: &mut egui::Ui) {
        let count = self.pins.len();
        let text = match &self.message {
            _ if self.errands.running > 0 => "One moment...".into(),
            Some(message) => message.clone(),
            None if self.others.is_some() => "Click a pin to open its comic there.".into(),
            None if count == 0 => format!(
                "Nothing pinned in this comic yet. Press {} while reading to pin the panel or view \
                 on screen, or use the Pin button to click a panel.",
                hotkeys::primary_label(Action::Pin)
            ),
            None => {
                let pins = if count == 1 { "pin" } else { "pins" };
                format!(
                    "{count} {pins}. Click one to go there, drag it to another place, right-click \
                     it to copy, save or share it."
                )
            }
        };
        ui.label(egui::RichText::new(tr(text)).weak());
        let saved = |message: &String| message.starts_with("Saved");
        if self.message.as_ref().is_some_and(saved)
            && let Some(path) = self.errands.written.clone()
            && ui.button(tr("Show in folder")).clicked()
            && let Err(message) = naming::show_in_folder(&path)
        {
            self.message = Some(message);
        }
    }

    fn take_errands(&mut self, ctx: &egui::Context) {
        while let Some(done) = self.errands.next() {
            self.message = Some(match done {
                Done::Copied(picture) => {
                    ctx.copy_image(crate::cutouts::to_color_image(&picture));
                    let (w, h) = picture.dimensions();
                    format!("Copied to the clipboard ({w} × {h}).")
                }
                Done::Saved(path) => {
                    let message = format!("Saved {}", path.display());
                    self.errands.written = Some(path);
                    message
                }
                Done::SavedAll(count, folder) => {
                    let message = format!("Saved {count} pictures to {}", folder.display());
                    self.errands.written = Some(folder);
                    message
                }
                Done::Failed(message) => message,
            });
        }
    }

    fn save_poster(&mut self, ctx: &egui::Context) {
        let mut groups = match &self.place {
            _ if self.others.is_some() => self.shown_of_others(),
            Some(place) => {
                let name = crate::cards::comic_name(None, &place.comic);
                vec![(name, place.clone(), self.pins.clone())]
            }
            None => Vec::new(),
        };
        groups.retain(|(_, _, pins)| !pins.is_empty());
        let name = match groups.as_slice() {
            [(name, ..)] => format!("{name} pins"),
            _ => "All pins".into(),
        };
        let kinds: [(&str, &[&str]); 2] =
            [("PNG image", &["png"]), ("JPEG image", &["jpg", "jpeg"])];
        if let Some(path) = naming::ask(&crate::cards::plain_name(&name), "png", &kinds) {
            self.message = None;
            self.errands.save_poster(ctx, groups, path);
        }
    }

    fn draw_own(&mut self, ui: &mut egui::Ui, width: f32, filter: Filter<'_>) -> Option<Choice> {
        let place = self.place.clone()?;
        let pins = self.pins.clone();
        let asked = self.draw_cards(ui, width, &place, &pins, true, filter);
        if (1..=FEW).contains(&pins.len()) {
            let key = hotkeys::primary_label(Action::Pin);
            ui.weak(tr(format!(
                "Press {key} while reading to pin what is on screen, or Shift+{key} to pin the \
                 panel under the pointer."
            )));
        }
        let (pin, wish) = asked?;
        match wish {
            Wish::Go => return Some(Choice::Jump(pin)),
            Wish::Card => return Some(Choice::Card(pin)),
            Wish::Clip => return Some(Choice::Clip(pin)),
            Wish::Remove => self.remove(pin.id),
            Wish::Move(to) => self.move_to(pin.id, to),
            Wish::Copy | Wish::Save => self.run_errand(ui.ctx(), &place, pin, wish),
        }
        None
    }

    /// Saves every pin of the open comic as a file of its own in a folder the reader chooses.
    pub fn save_each(
        &mut self,
        ctx: &egui::Context,
        kind: Kind,
        cards: &crate::cards::CardSettings,
    ) {
        let Some(place) = self.place.clone() else {
            return;
        };
        if let Some(folder) = naming::ask_folder() {
            self.message = None;
            let pins = self.pins.clone();
            self.errands
                .save_each(ctx, place, pins, kind, cards, folder);
        }
    }

    pub(super) fn run_errand(&mut self, ctx: &egui::Context, place: &Place, pin: Pin, wish: Wish) {
        self.message = None;
        match wish {
            Wish::Copy => self.errands.copy(ctx, place.clone(), pin),
            Wish::Save => {
                let comic = crate::cards::comic_name(None, &place.comic);
                let name = format!("{comic} p{:03} {}", pin.page() + 1, pin.note);
                let name = crate::cards::plain_name(&name);
                let kinds: [(&str, &[&str]); 2] =
                    [("PNG image", &["png"]), ("JPEG image", &["jpg", "jpeg"])];
                if let Some(path) = naming::ask(&name, "png", &kinds) {
                    self.errands.save(ctx, place.clone(), pin, path);
                }
            }
            _ => {}
        }
    }

    /// Draws pins of one comic. `own` are those of the open one, which can be changed.
    pub(super) fn draw_cards(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        place: &Place,
        pins: &[Pin],
        own: bool,
        filter: Filter<'_>,
    ) -> Option<(Pin, Wish)> {
        let shape = |pin: &Pin| pin.shape.clamp(*SHAPES.start(), *SHAPES.end());
        let shapes: Vec<f32> = pins.iter().map(shape).collect();
        let (frames, height) = lay_out(&shapes, width, CAPTION);
        let (area, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        let frames: Vec<egui::Rect> = frames
            .into_iter()
            .map(|frame| frame.translate(area.min.to_vec2()))
            .collect();
        let mut wish = None;
        for (pin, &frame) in pins.iter().zip(&frames) {
            if ui.is_rect_visible(frame) {
                self.want(ui.ctx(), place, pin);
                self.draw_picture(ui.painter(), pin, frame, filter);
            }
            let sense = if own {
                egui::Sense::click_and_drag()
            } else {
                egui::Sense::click()
            };
            let id = ui.scope_id().with(("pin", pin.id));
            let card = ui
                .interact(frame, id, sense)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if card.hovered() || card.dragged() {
                let stroke = egui::Stroke::new(3.0, ui.visuals().selection.bg_fill);
                let kind = egui::StrokeKind::Outside;
                ui.painter().rect_stroke(frame, 4.0, stroke, kind);
            }
            let mut asked = None;
            let here = (card.contains_pointer() && !card.dragged()) || card.has_focus();
            draw_buttons_of(ui, pin, own, frame, (id.with("buttons"), here), &mut asked);
            card.context_menu(|ui| draw_menu(ui, pin, own, &mut asked));
            if card.clicked() {
                asked = Some(Wish::Go);
            }
            if (card.dragged() || card.drag_stopped())
                && let Some(at) = card.interact_pointer_pos()
                && let Some((to, line)) = drop_place(&frames, at)
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                let stroke = egui::Stroke::new(4.0, ui.visuals().selection.bg_fill);
                ui.painter().line_segment(line, stroke);
                if card.drag_stopped() {
                    asked = Some(Wish::Move(to));
                }
            }
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(caption_of(frame)));
            ui.spacing_mut().item_spacing.y = 2.0;
            crate::theme::strong(&mut ui, tr(pin.title()));
            if own {
                self.note_line(&mut ui, pin, frame);
            } else if !pin.note.is_empty() {
                let row = pin.note.split_whitespace().collect::<Vec<_>>().join(" ");
                ui.add(egui::Label::new(tr(row)).truncate())
                    .on_hover_text(&pin.note);
            }
            if let Some(asked) = asked {
                wish = Some((pin.clone(), asked));
            }
        }
        wish
    }
}

/// The buttons on the picture of a pin, once the pointer is on it.
fn draw_buttons_of(
    ui: &mut egui::Ui,
    pin: &Pin,
    own: bool,
    frame: egui::Rect,
    (id, here): (egui::Id, bool),
    asked: &mut Option<Wish>,
) {
    let corner = frame.shrink(6.0);
    let place = corner.with_max_y(corner.top() + theme::CONTROL);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(place).layout(layout));
    row.spacing_mut().item_spacing.x = 4.0;
    theme::on_demand(&mut row, id, here, |ui| {
        let square = egui::Vec2::splat(theme::CONTROL);
        let mut keep = false;
        if own {
            let cross = ui.add(egui::Button::new("×").min_size(square));
            keep |= cross.has_focus();
            if cross
                .on_hover_text(tr("Take it off the pinboard"))
                .clicked()
            {
                *asked = Some(Wish::Remove);
            }
        }
        let button = egui::Button::new("…").min_size(square);
        let more = MenuButton::from_button(button).ui(ui, |ui| draw_menu(ui, pin, own, asked));
        keep |= more.0.has_focus() || more.1.is_some();
        more.0.on_hover_text(tr("Copy, save or share it"));
        keep
    });
}

/// What can be done with a pin.
fn draw_menu(ui: &mut egui::Ui, pin: &Pin, own: bool, wish: &mut Option<Wish>) {
    let mut entries = vec![
        (Wish::Copy, "Copy picture"),
        (Wish::Save, "Save picture..."),
    ];
    if own {
        if pin.parts.len() == 1 {
            entries.push((Wish::Card, "Make a card..."));
        }
        entries.push((Wish::Clip, "Add to clip"));
        entries.push((Wish::Remove, "Take off the pinboard"));
    }
    for (chosen, label) in entries {
        if ui.button(tr(label)).clicked() {
            *wish = Some(chosen);
            ui.close();
        }
    }
}

/// With no more pins than this the board says how to get more.
const FEW: usize = 3;

/// Where the title and the note of a picture go.
pub(super) fn caption_of(frame: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        frame.left_bottom() + egui::vec2(0.0, 3.0),
        frame.right_bottom() + egui::vec2(0.0, CAPTION),
    )
}

/// Where a card let go of at `at` goes: in front of which one, and a line to mark that.
fn drop_place(frames: &[egui::Rect], at: egui::Pos2) -> Option<(usize, [egui::Pos2; 2])> {
    let away = |frame: &egui::Rect| frame.distance_sq_to_pos(at);
    let nearest =
        |a: &(usize, &egui::Rect), b: &(usize, &egui::Rect)| away(a.1).total_cmp(&away(b.1));
    let (index, frame) = frames.iter().enumerate().min_by(nearest)?;
    let after = at.x > frame.center().x;
    let x = if after {
        frame.right() + GAP / 2.0
    } else {
        frame.left() - GAP / 2.0
    };
    let line = [egui::pos2(x, frame.top()), egui::pos2(x, frame.bottom())];
    Some((index + usize::from(after), line))
}

/// Places cards of these shapes in rows that fill `width`. Gives the frames of their pictures
/// and the height of everything.
pub(super) fn lay_out(shapes: &[f32], width: f32, caption: f32) -> (Vec<egui::Rect>, f32) {
    let mut frames = Vec::with_capacity(shapes.len());
    // A window can be made narrower than the gaps.
    let room = |cards: usize| (width - GAP * cards as f32).max(1.0);
    let (mut top, mut start) = (4.0, 0);
    while start < shapes.len() {
        let (mut end, mut sum) = (start, 0.0);
        while end < shapes.len() && (end == start || sum * ROW_HEIGHT < room(end - start)) {
            sum += shapes[end];
            end += 1;
        }
        let mut height = room(end - start) / sum;
        // Rather a taller row than one that is much too low because of its last card.
        if height < ROW_HEIGHT * 0.8 && end - start > 1 {
            end -= 1;
            sum -= shapes[end];
            height = room(end - start) / sum;
        }
        // The last row does not have to be full.
        let most = if end == shapes.len() { 1.0 } else { 1.3 };
        height = height.min(ROW_HEIGHT * most);
        let mut left = GAP / 2.0;
        for shape in &shapes[start..end] {
            let size = egui::vec2(shape * height, height);
            frames.push(egui::Rect::from_min_size(egui::pos2(left, top), size));
            left += size.x + GAP;
        }
        top += height + caption + GAP;
        start = end;
    }
    (frames, top)
}
