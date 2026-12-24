//! The board's window: its toolbar, the list of objects and the canvas they are arranged on.

use super::canvas::{draw_item, paint_paper};
use super::{Background, Board, Item, open_path, save_temp, to_color_image};
use crate::dragout;

impl Board {
    /// The board in its own native window. Returns an object that is to go on a card.
    pub fn show_window(&mut self, ctx: &egui::Context, card_open: bool) -> Option<&Item> {
        if !self.open {
            return None;
        }
        self.card_open = card_open;
        let title = format!("Paneltrail — cut-outs ({})", self.items.len());
        let size = [1100.0, 760.0];
        let closed = ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("paneltrail_cutouts"),
            egui::ViewportBuilder::default()
                .with_title(title)
                .with_inner_size(size),
            |ui, _| {
                self.ui(ui);
                ui.input(|i| i.viewport().close_requested())
            },
        );
        if closed {
            self.open = false;
        }
        let id = self.for_card.take()?;
        self.items.iter().find(|i| i.id == id)
    }

    fn card_hint(&self) -> &'static str {
        if self.card_open {
            "Add it to the open card"
        } else {
            "Make a 16:9, 1:1 or 9:16 card with it, on a blurred picture of where it is from"
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.take_keys(&ctx);
        egui::Panel::top("cutouts_toolbar").show(ui, |ui| self.draw_toolbar(ui, &ctx));

        egui::Panel::left("cutouts_list")
            .resizable(true)
            .default_size(260.0)
            .show(ui, |ui| self.draw_objects(ui, &ctx));

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_gray(40)))
            .show(ui, |ui| self.canvas_ui(ui));
    }

    fn draw_toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            self.draw_composition_buttons(ui, ctx);
            ui.separator();
            self.draw_canvas_options(ui);
            self.draw_clear_all(ui);
        });
        if let Some(message) = &self.message {
            ui.label(egui::RichText::new(message).small().weak());
        }
    }

    fn draw_composition_buttons(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if ui.button("Export composition…").clicked() {
            self.export_composition();
        }
        if ui
            .button("Copy composition")
            .on_hover_text("Copy to the clipboard as an image")
            .clicked()
        {
            ctx.copy_image(to_color_image(&self.compose()));
            self.message = Some("Composition copied to the clipboard.".into());
        }
        if ui
            .button("Open in image editor")
            .on_hover_text("Saves a PNG and opens it with your default image app")
            .clicked()
        {
            let image = self.compose();
            self.message = Some(
                match save_temp(&image, "composition").and_then(|p| open_path(&p)) {
                    Ok(()) => "Opened in your image editor.".into(),
                    Err(e) => e,
                },
            );
        }
        if ui
            .button("Paste")
            .on_hover_text(format!(
                "Adds a picture from the clipboard ({}+V)",
                crate::hotkeys::CTRL
            ))
            .clicked()
        {
            // Stays only if nothing arrives.
            self.message = Some("There is no picture on the clipboard.".into());
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            ctx.request_repaint();
        }
        if ui.button("Save all as PNGs…").clicked() {
            self.save_all();
        }
    }

    fn draw_canvas_options(&mut self, ui: &mut egui::Ui) {
        ui.label("Canvas:");
        ui.add(
            egui::DragValue::new(&mut self.canvas[0])
                .range(64..=8000)
                .suffix(" px"),
        );
        ui.label("×");
        ui.add(
            egui::DragValue::new(&mut self.canvas[1])
                .range(64..=8000)
                .suffix(" px"),
        );
        egui::ComboBox::from_id_salt("cutouts_background")
            .selected_text(match self.background {
                Background::Transparent => "Transparent",
                Background::White => "White",
                Background::Black => "Black",
            })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.background, Background::Transparent, "Transparent");
                ui.selectable_value(&mut self.background, Background::White, "White");
                ui.selectable_value(&mut self.background, Background::Black, "Black");
            });
    }

    fn draw_clear_all(&mut self, ui: &mut egui::Ui) {
        if self.items.is_empty() {
            self.clearing = false;
        } else if self.clearing {
            ui.label(format!("Remove all {}?", self.items.len()));
            // First, so that a double click on "Clear all" removes nothing.
            if ui.button("Keep").clicked() {
                self.clearing = false;
            }
            if ui.button("Remove all").clicked() {
                self.items.clear();
                self.active = None;
                self.clearing = false;
            }
        } else if ui.button("Clear all...").clicked() {
            self.clearing = true;
        }
    }

    /// The list of objects, each with its picture and buttons.
    fn draw_objects(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(egui::RichText::new("Objects").strong());
        ui.label(
            egui::RichText::new(format!(
                "In the reader press E, then click an object. Shift+click adds to the last \
                 object, right-click removes a part of it. {}+V pastes a picture, Delete \
                 removes the selected one.",
                crate::hotkeys::CTRL,
            ))
            .small()
            .weak(),
        );
        if dragout::WORKS {
            let hint = "Drag an object from this list, or from the canvas over the edge \
                        of the window, into another program or onto the desktop.";
            ui.label(egui::RichText::new(hint).small().weak());
        }
        ui.separator();
        let mut remove = None;
        let mut out = None;
        let card_hint = self.card_hint();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for item in &mut self.items {
                let selected = self.active == Some(item.id);
                let clicks = draw_item(ui, ctx, item, selected, card_hint);
                if clicks.select {
                    self.active = Some(item.id);
                }
                if clicks.drag_out {
                    out = Some(item.id);
                }
                if let Some(message) = clicks.message {
                    self.message = Some(message);
                }
                if clicks.card {
                    self.for_card = Some(item.id);
                }
                if clicks.go_to {
                    self.go_to = item.source.clone();
                }
                if clicks.remove {
                    remove = Some(item.id);
                }
            }
        });
        if let Some(id) = remove {
            self.remove(id);
        }
        if let Some(id) = out {
            self.drag_out(id);
        }
    }

    fn drag_out(&mut self, id: u64) {
        let item = self.items.iter().find(|item| item.id == id);
        if let Some(message) = item.and_then(Item::drag_out) {
            self.message = Some(message);
        }
    }

    /// The composition: drag to move, scroll to resize, buttons for order and flipping.
    fn canvas_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let area = ui.available_rect_before_wrap().shrink(16.0);
        let canvas = egui::vec2(self.canvas[0] as f32, self.canvas[1] as f32);
        let zoom = (area.width() / canvas.x)
            .min(area.height() / canvas.y)
            .max(0.01);
        let frame = egui::Rect::from_center_size(area.center(), canvas * zoom);
        let painter = ui.painter_at(area.expand(16.0));
        paint_paper(&painter, frame, self.background);

        self.draw_canvas_items(ui, &ctx, &painter, frame, zoom);

        // Controls for the selected object.
        if let Some(index) = self
            .active
            .and_then(|id| self.items.iter().position(|i| i.id == id))
        {
            self.draw_controls(ui, &ctx, area, index);
        }
        if self.items.is_empty() {
            painter.text(
                frame.center(),
                egui::Align2::CENTER_CENTER,
                "Press E in the reader and click objects to collect them here, or paste a picture",
                egui::FontId::proportional(16.0),
                egui::Color32::GRAY,
            );
        }
    }

    fn draw_canvas_items(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        painter: &egui::Painter,
        frame: egui::Rect,
        zoom: f32,
    ) {
        let mut clicked_item = None;
        let mut out = None;
        // Over the edge of the window an object leaves the canvas as a file.
        let window = ctx.content_rect();
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let outside = dragout::WORKS && pointer.is_some_and(|pos| !window.contains(pos));
        for item in self.items.iter_mut().filter(|i| i.on_canvas) {
            let rect = egui::Rect::from_min_size(
                frame.min + item.pos.to_vec2() * zoom,
                item.size() * zoom,
            );
            let id = ui.scope_id().with(("cutout_item", item.id));
            let response = ui.interact(rect, id, egui::Sense::click_and_drag());
            if response.drag_started() {
                self.dragged_from = Some((item.id, item.pos));
            }
            if response.dragged() {
                item.pos += response.drag_delta() / zoom;
                if outside
                    && response.dragged_by(egui::PointerButton::Primary)
                    && let Some((id, from)) = self.dragged_from.take()
                    && id == item.id
                {
                    item.pos = from;
                    out = Some(id);
                }
            }
            if response.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll != 0.0 {
                    let before = item.size();
                    item.scale = (item.scale * (1.0 + scroll * 0.002)).clamp(0.02, 20.0);
                    // Resize around the centre.
                    item.pos -= (item.size() - before) / 2.0;
                }
            }
            if response.clicked() || response.drag_started() {
                clicked_item = Some(item.id);
            }
            let uv = if item.flipped {
                egui::Rect::from_min_max(egui::pos2(1.0, 0.0), egui::pos2(0.0, 1.0))
            } else {
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))
            };
            let texture = item.texture(ctx).id();
            painter.image(texture, rect, uv, egui::Color32::WHITE);
            if self.active == Some(item.id) {
                painter.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(1.5, egui::Color32::from_rgb(255, 170, 40)),
                    egui::StrokeKind::Outside,
                );
            }
        }
        if let Some(id) = clicked_item {
            self.active = Some(id);
        }
        if let Some(id) = out {
            self.drag_out(id);
        }
    }

    /// Controls for the selected object.
    fn draw_controls(
        &mut self,
        ui: &egui::Ui,
        ctx: &egui::Context,
        area: egui::Rect,
        index: usize,
    ) {
        egui::Area::new(ui.scope_id().with("cutout_controls"))
            .fixed_pos(area.left_top() + egui::vec2(4.0, -12.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let card_hint = self.card_hint();
                        let item = &mut self.items[index];
                        ui.label(format!("#{}", item.id));
                        ui.add(
                            egui::Slider::new(&mut item.scale, 0.02..=4.0)
                                .logarithmic(true)
                                .text("size"),
                        );
                        if ui.small_button("Flip").clicked() {
                            item.flipped = !item.flipped;
                        }
                        if ui.small_button("Front").clicked() {
                            let item = self.items.remove(index);
                            self.items.push(item);
                        } else if ui.small_button("Back").clicked() {
                            let item = self.items.remove(index);
                            self.items.insert(0, item);
                        } else if ui.small_button("Card").on_hover_text(card_hint).clicked() {
                            self.for_card = Some(self.items[index].id);
                        } else if ui.small_button("Hide").clicked() {
                            self.items[index].on_canvas = false;
                        } else if ui
                            .small_button("Delete")
                            .on_hover_text("Delete key")
                            .clicked()
                        {
                            let id = self.items[index].id;
                            self.remove(id);
                        }
                    });
                });
            });
    }
}
