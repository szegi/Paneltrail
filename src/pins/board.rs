//! Drawing the pinboard: the cards in rows, their pictures and notes, and the popup that asks for a note.

use super::others::Others;
use super::{CAPTION, Choice, GAP, Pin, Pinboard, Popup, ROW_HEIGHT, SHAPES};

impl Pinboard {
    /// Draws the picture of a pin into `frame`. `filter` changes its colors as on the pages.
    pub(super) fn draw_picture(
        &self,
        painter: &egui::Painter,
        pin: &Pin,
        frame: egui::Rect,
        filter: &dyn Fn(&egui::Painter, egui::Rect),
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
        let text = painter.layout(message.to_owned(), font, egui::Color32::GRAY, width);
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
        let mut field = egui::TextEdit::singleline(&mut text)
            .id(egui::Id::unique(("pin_note", pin.id, framed)))
            .hint_text("Add a note")
            .desired_width(width);
        if !framed {
            field = field.frame(egui::Frame::NONE);
        }
        let response = ui.add(field);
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

    /// The window after pinning something. `top` is where the page area begins.
    pub fn show_popup(
        &mut self,
        ctx: &egui::Context,
        top: f32,
        filter: &dyn Fn(&egui::Painter, egui::Rect),
    ) {
        self.take_pictures(ctx);
        let Some(Popup { id, fresh }) = self.popup else {
            return;
        };
        let Some(pin) = self.pins.iter().find(|pin| pin.id == id).cloned() else {
            self.close_popup();
            return;
        };
        let mut done = false;
        let mut remove = false;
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
                            ui.strong(format!("{}: on the pinboard", pin.title()));
                            let field = self.note_field(ui, &pin, 230.0, true);
                            if fresh {
                                // Takes effect in the next frame, so that the key that pinned
                                // does not end up in the note.
                                field.request_focus();
                            }
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            done = field.lost_focus() && enter;
                            ui.horizontal(|ui| {
                                done |= ui.button("Done").clicked();
                                remove = ui.button("Remove").clicked();
                            });
                        });
                    });
                });
            });
        if remove {
            self.remove(id);
        }
        if done || remove || (!fresh && shown.response.clicked_elsewhere()) {
            self.close_popup();
        } else {
            self.popup = Some(Popup { id, fresh: false });
        }
    }

    /// The board itself. `back` names the place the reader left for a pin.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        can_add: bool,
        back: Option<&str>,
        filter: &dyn Fn(&egui::Painter, egui::Rect),
    ) -> Option<Choice> {
        if !self.open {
            return None;
        }
        let screen = ctx.content_rect();
        let width = (screen.width() - 90.0).clamp(200.0, 1400.0);
        let height = (screen.height() - 130.0).max(150.0);
        let mut open = true;
        let mut choice = None;
        egui::Window::new("Pinboard")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_width(width);
                choice = self.contents(ui, width, height, can_add, back, filter);
            });
        if !open || choice.is_some() {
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
        filter: &dyn Fn(&egui::Painter, egui::Rect),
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
        filter: &dyn Fn(&egui::Painter, egui::Rect),
    ) -> Option<Choice> {
        let mut choice = None;
        ui.horizontal_wrapped(|ui| {
            let mut all = self.others.is_some();
            ui.add_enabled_ui(self.place.is_some(), |ui| {
                ui.selectable_value(&mut all, false, "This comic");
            });
            ui.selectable_value(&mut all, true, "All comics")
                .on_hover_text("The pins of every comic, to go to the comic they are from");
            if all != self.others.is_some() {
                self.keep_note();
                self.others = all.then_some(Others::Wanted);
                ui.ctx().request_repaint();
            }
            ui.separator();
            let key = crate::hotkeys::primary_label(crate::hotkeys::Action::Pin);
            ui.label(match self.pins.len() {
                _ if all => "Click a pin to open its comic there.".into(),
                0 => format!(
                    "Nothing pinned in this comic yet. Press {key} while reading to pin \
                             the panel or view on screen."
                ),
                1 => "1 pin. Click it to go there.".into(),
                n => format!("{n} pins. Click one to go there."),
            });
            if can_add && ui.button("Pin this view").clicked() {
                choice = Some(Choice::Add);
            }
            if let Some(back) = back
                && ui.button(back).clicked()
            {
                choice = Some(Choice::Back);
            }
            if let Some(pin) = &self.removed {
                let undo = format!("Put {} back", pin.title().to_lowercase());
                if ui.button(undo).clicked() {
                    self.put_back();
                }
            }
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
            if ui.button(text).on_hover_text(hint).clicked() {
                choice = Some(Choice::Switch);
            }
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                // Leaves room for the scroll bar.
                let room = (width - 14.0).max(0.0);
                if self.others.is_some() {
                    self.draw_search(ui);
                    if let Some(spot) = self.draw_others(ui, room, filter) {
                        choice = Some(Choice::Open(spot));
                    }
                } else if let Some(pin) = self.draw_cards(ui, room, filter) {
                    choice = Some(Choice::Jump(pin));
                }
            });
        choice
    }

    fn draw_cards(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        filter: &dyn Fn(&egui::Painter, egui::Rect),
    ) -> Option<Pin> {
        let pins = self.pins.clone();
        let shape = |pin: &Pin| pin.shape.clamp(*SHAPES.start(), *SHAPES.end());
        let shapes: Vec<f32> = pins.iter().map(shape).collect();
        let (frames, height) = lay_out(&shapes, width);
        let (area, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        let (mut picked, mut removed) = (None, None);
        for (pin, frame) in pins.into_iter().zip(frames) {
            let frame = frame.translate(area.min.to_vec2());
            if ui.is_rect_visible(frame) {
                self.want(ui.ctx(), &pin);
                self.draw_picture(ui.painter(), &pin, frame, filter);
            }
            let id = ui.scope_id().with(("pin", pin.id));
            let card = ui
                .interact(frame, id, egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if card.hovered() {
                let stroke = egui::Stroke::new(3.0, ui.visuals().selection.bg_fill);
                let kind = egui::StrokeKind::Outside;
                ui.painter().rect_stroke(frame, 4.0, stroke, kind);
            }
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(caption_of(frame)));
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.strong(pin.title());
                let right = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(right, |ui| {
                    if ui
                        .small_button("x")
                        .on_hover_text("Take it off the pinboard")
                        .clicked()
                    {
                        removed = Some(pin.id);
                    }
                });
            });
            let field = self.note_field(&mut ui, &pin, frame.width(), false);
            if !pin.note.is_empty() && !field.has_focus() {
                field.on_hover_text(&pin.note);
            }
            if card.clicked() {
                picked = Some(pin);
            }
        }
        if let Some(id) = removed {
            self.remove(id);
        }
        picked
    }
}

/// Where the title and the note of a picture go.
pub(super) fn caption_of(frame: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        frame.left_bottom() + egui::vec2(0.0, 3.0),
        frame.right_bottom() + egui::vec2(0.0, CAPTION),
    )
}

/// Places cards of these shapes in rows that fill `width`. Gives the frames of their pictures
/// and the height of everything.
pub(super) fn lay_out(shapes: &[f32], width: f32) -> (Vec<egui::Rect>, f32) {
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
        top += height + CAPTION + GAP;
        start = end;
    }
    (frames, top)
}
