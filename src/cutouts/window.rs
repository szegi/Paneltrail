//! The board's window: its toolbar, the list of objects and the canvas they are arranged on.

use super::canvas::{Control, draw_item, draw_look, paint_item, paint_paper};
use super::{Background, Board, Brush, Item, look, open_path, save_temp, to_color_image};
use crate::app::menu_name;
use crate::dragout;
use crate::lang::tr;
use crate::naming;
use crate::theme::{self, Part};
use egui::containers::menu::MenuButton;

impl Board {
    /// The board in its own native window. Returns an object that is to go on a card.
    pub fn show_window(&mut self, ctx: &egui::Context, card_open: bool) -> Option<&Item> {
        self.keep();
        if !self.open {
            return None;
        }
        self.card_open = card_open;
        let title = format!("Paneltrail — cut-outs ({})", self.items.len());
        let size = [1100.0, 760.0];
        let closed = ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("paneltrail_cutouts"),
            egui::ViewportBuilder::default()
                .with_title(tr(title))
                .with_inner_size(size),
            |ui, _| {
                self.ui(ui);
                // Everything here is kept, so there is nothing to ask about. The first Escape
                // only puts the brush away.
                let leaves = self.leaving.check(ui, None);
                let button = ui.input(|i| i.viewport().close_requested());
                button || (leaves && self.brush.take().is_none())
            },
        );
        self.watch(ctx);
        if closed {
            self.settle();
            self.brush = None;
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
        theme::side_panel(ui, "cutouts_options", |ui, part| match part {
            Part::Options => {
                self.draw_steps(ui, &ctx);
                self.draw_canvas_options(ui);
                self.draw_objects(ui, &ctx);
            }
            Part::Foot => self.draw_output(ui, &ctx),
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::TABLE))
            .show(ui, |ui| self.canvas_ui(ui));
    }

    /// What was done last, saving the picture, and what else can be done with it.
    fn draw_output(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(message) = &self.message {
            ui.label(crate::cards::message_text(ui, message));
            ui.add_space(4.0);
        }
        ui.horizontal(|ui| {
            let save = theme::primary_button(ui, menu_name("Save"));
            MenuButton::from_button(save).ui(ui, |ui| self.draw_export_menu(ui));
            if ui
                .button(tr("Copy"))
                .on_hover_text(tr("Copy to the clipboard as an image"))
                .clicked()
            {
                ctx.copy_image(to_color_image(&self.compose()));
                self.message = Some("Composition copied to the clipboard.".into());
            }
            theme::rest_menu(ui, |ui| self.draw_rest(ui));
        });
    }

    fn draw_export_menu(&mut self, ui: &mut egui::Ui) {
        let [w, h] = self.canvas;
        if ui.button(tr(format!("Whole canvas ({w} × {h})"))).clicked() {
            self.export(Some(self.compose()), "composition");
        }
        let trimmed = ui
            .button(tr("Only as large as the objects"))
            .on_hover_text(tr("Without the empty canvas around them"));
        if trimmed.clicked() {
            self.export(self.trimmed(), "composition");
        }
        let sticker = ui.button(tr("Sticker (512 × 512)")).on_hover_text(tr(
            "For stickers in chats. A transparent background stays so",
        ));
        if sticker.clicked() {
            self.export(self.sticker(), "sticker");
        }
        ui.separator();
        if ui.button(tr("Save all as PNGs…")).clicked() {
            self.save_all();
        }
    }

    fn draw_rest(&mut self, ui: &mut egui::Ui) {
        if ui
            .button(tr("Open in image editor"))
            .on_hover_text(tr("Saves a PNG and opens it with your default image app"))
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
        let show = egui::Button::new(tr("Show in folder"));
        if ui.add_enabled(self.written.is_some(), show).clicked()
            && let Some(path) = &self.written
            && let Err(message) = naming::show_in_folder(path)
        {
            self.message = Some(message);
        }
        ui.separator();
        // It takes a second click, on another entry.
        ui.add_enabled_ui(!self.items.is_empty(), |ui| {
            ui.menu_button(tr("Clear all..."), |ui| {
                let all = format!("Remove all {}?", self.items.len());
                ui.label(tr(all));
                if ui.button(tr("Remove all")).clicked() {
                    self.clear();
                }
            });
        });
    }

    /// Undo, redo, and a picture from the clipboard.
    fn draw_steps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let key = crate::hotkeys::CTRL;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.can_undo(), egui::Button::new(tr("Undo")))
                .on_hover_text(tr(format!("{key}+Z")))
                .clicked()
            {
                self.undo();
            }
            if ui
                .add_enabled(self.can_redo(), egui::Button::new(tr("Redo")))
                .on_hover_text(tr(format!("{key}+Y")))
                .clicked()
            {
                self.redo();
            }
            if ui
                .button(tr("Paste"))
                .on_hover_text(tr(format!("Adds a picture from the clipboard ({key}+V)")))
                .clicked()
            {
                // Stays only if nothing arrives.
                self.message = Some("There is no picture on the clipboard.".into());
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                ctx.request_repaint();
            }
        });
    }

    fn draw_canvas_options(&mut self, ui: &mut egui::Ui) {
        theme::section(ui, "Canvas");
        let mut resized = false;
        ui.horizontal(|ui| {
            for (i, sign) in ["×", ""].into_iter().enumerate() {
                let side = egui::DragValue::new(&mut self.canvas[i]);
                let response = ui.add(side.range(64..=8000).suffix(" px"));
                // While it is dragged or typed the objects wait.
                resized |= response.drag_stopped() || response.lost_focus();
                if !sign.is_empty() {
                    ui.label(tr(sign));
                }
            }
        });
        if resized {
            self.bring_back_lost();
        }
        let color = match self.background {
            Background::Color(color) => color,
            _ => [250, 220, 120],
        };
        let kinds = [
            (Background::Transparent, "Transparent"),
            (Background::White, "White"),
            (Background::Black, "Black"),
            (Background::Color(color), "Color"),
        ];
        let chosen = kinds.iter().find(|(kind, _)| *kind == self.background);
        ui.horizontal(|ui| {
            ui.label(tr("Background"));
            egui::ComboBox::from_id_salt("cutouts_background")
                .selected_text(tr(chosen.map_or("", |(_, label)| label)))
                .show_ui(ui, |ui| {
                    for (kind, label) in kinds {
                        ui.selectable_value(&mut self.background, kind, tr(label));
                    }
                });
            if let Background::Color(color) = &mut self.background {
                ui.color_edit_button_srgb(color);
            }
        });
    }

    /// The list of objects, each with its picture and buttons.
    fn draw_objects(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        theme::section(ui, "Objects");
        ui.label(
            egui::RichText::new(tr(format!(
                "In the reader press E, then click an object. Shift+click adds to the selected \
                 object, right-click removes a part of it. {}+V pastes a picture, Delete \
                 removes the selected one.",
                crate::hotkeys::CTRL,
            )))
            .small()
            .weak(),
        );
        if dragout::WORKS {
            let hint = "Drag an object from this list, or from the canvas over the edge \
                        of the window, into another program or onto the desktop.";
            ui.label(egui::RichText::new(tr(hint)).small().weak());
        }
        ui.add_space(4.0);
        let mut remove = None;
        let mut out = None;
        let card_hint = self.card_hint();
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
            if clicks.written.is_some() {
                self.written = clicks.written;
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

    /// The composition: drag to move, scroll to resize, controls for the selected object.
    fn canvas_ui(&mut self, ui: &mut egui::Ui) {
        self.draw_controls(ui);
        let area = ui.available_rect_before_wrap().shrink(16.0);
        let canvas = egui::vec2(self.canvas[0] as f32, self.canvas[1] as f32);
        let zoom = (area.width() / canvas.x)
            .min(area.height() / canvas.y)
            .max(0.01);
        let frame = egui::Rect::from_center_size(area.center(), canvas * zoom);
        let painter = ui.painter_at(area.expand(16.0));
        paint_paper(&painter, frame, self.background);

        self.draw_canvas_items(ui, &painter, frame, zoom);

        if self.items.is_empty() {
            crate::side::draw_hint(
                &painter,
                frame.center(),
                egui::Align2::CENTER_CENTER,
                "Press E in the reader and click objects to collect them here, or paste a picture",
                egui::Color32::WHITE,
            );
        }
    }

    fn draw_canvas_items(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        frame: egui::Rect,
        zoom: f32,
    ) {
        for item in self.items.iter_mut().filter(|i| i.on_canvas) {
            let selected = self.active == Some(item.id);
            paint_item(painter, item, frame.min, zoom, selected);
        }
        let id = ui.scope_id().with("cutouts_canvas");
        let response = ui.interact(painter.clip_rect(), id, egui::Sense::click_and_drag());
        let on_canvas = |pos: egui::Pos2| ((pos - frame.min) / zoom).to_pos2();
        let brushes = self.brush.is_some() && self.active_item().is_some_and(|item| item.on_canvas);
        if brushes {
            self.paint_with_brush(ui, painter, &response, frame, zoom);
            return;
        }
        let under = |board: &Self, pos: Option<egui::Pos2>| {
            let at = on_canvas(pos?);
            let there = board.items.iter().rev().filter(|i| i.on_canvas);
            there.into_iter().find(|i| i.covers(at)).map(|i| i.id)
        };
        if response.clicked() {
            self.active = under(self, response.interact_pointer_pos());
        }
        if response.drag_started() {
            // Where the button went down, not where the drag was noticed.
            let from = ui.input(|i| i.pointer.press_origin());
            let id = under(self, from);
            if id.is_some() {
                self.active = id;
            }
            let item = self.items.iter().find(|item| Some(item.id) == id);
            self.dragged = item.map(|item| (item.id, item.pos));
        }
        if response.dragged() {
            self.drag(ui, &response, zoom);
        }
        if response.drag_stopped() {
            self.dragged = None;
        }
        if response.hovered() {
            let hovered = under(self, response.hover_pos());
            if hovered.is_some() {
                ui.set_cursor_icon(egui::CursorIcon::Grab);
            }
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0
                && let Some(item) = self.items.iter_mut().find(|i| Some(i.id) == hovered)
            {
                item.set_scale(item.scale * (1.0 + scroll * 0.002));
            }
        }
    }

    /// Moves what is dragged. Over the edge of the window it leaves the canvas as a file.
    fn drag(&mut self, ui: &egui::Ui, response: &egui::Response, zoom: f32) {
        let Some((id, from)) = self.dragged else {
            return;
        };
        let Some(item) = self.items.iter_mut().find(|item| item.id == id) else {
            return;
        };
        item.shift(response.drag_delta() / zoom);
        let window = ui.content_rect();
        let pointer = ui.input(|i| i.pointer.latest_pos());
        let outside = dragout::WORKS && pointer.is_some_and(|pos| !window.contains(pos));
        if outside && response.dragged_by(egui::PointerButton::Primary) {
            item.pos = from;
            self.dragged = None;
            self.drag_out(id);
        }
    }

    fn paint_with_brush(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        frame: egui::Rect,
        zoom: f32,
    ) {
        let Some(brush) = self.brush else { return };
        let revision = self.next_revision();
        let pointer = response.hover_pos().or(response.interact_pointer_pos());
        if let Some(pos) = pointer {
            let color = if brush.bring_back {
                egui::Color32::LIGHT_GREEN
            } else {
                egui::Color32::LIGHT_RED
            };
            let radius = brush.radius * zoom;
            painter.circle_stroke(pos, radius, egui::Stroke::new(3.0, egui::Color32::BLACK));
            painter.circle_stroke(pos, radius, egui::Stroke::new(1.5, color));
            ui.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let painting = response.is_pointer_button_down_on() || response.clicked();
        let Some(to) = pointer.filter(|_| painting) else {
            return;
        };
        let from = to - response.drag_delta();
        let Some(item) = self.active_item() else {
            return;
        };
        let steps = ((to - from).length() / (brush.radius * zoom * 0.3).max(1.0)).ceil() as u32;
        let radius = brush.radius / item.scale;
        let places: Vec<[f32; 2]> = (0..=steps)
            .map(|i| from.lerp(to, i as f32 / steps.max(1) as f32))
            .map(|pos| item.pixel_at(((pos - frame.min) / zoom).to_pos2()))
            .collect();
        let image = &mut std::sync::Arc::make_mut(&mut item.cutout).image;
        let mut changed = false;
        for place in places {
            changed |= look::brush(image, place, radius, brush.bring_back);
        }
        if changed {
            item.revision = revision;
            item.texture = None;
        }
    }

    /// Controls for the selected object. They keep their place, so that the canvas does not jump.
    fn draw_controls(&mut self, ui: &mut egui::Ui) {
        let frame = egui::Frame::side_top_panel(ui.style());
        egui::Panel::top("cutout_controls")
            .frame(frame)
            .show(ui, |ui| {
                let tall = egui::Id::unique("cutout_controls_height");
                let index = self.items.iter().position(|i| Some(i.id) == self.active);
                let Some(index) = index else {
                    self.brush = None;
                    // As high as the controls.
                    let height = ui.data(|d| d.get_temp(tall));
                    ui.set_min_height(height.unwrap_or(3.0 * ui.spacing().interact_size.y));
                    ui.weak(tr(
                        "Click an object to turn, outline, layer or clean it. Drag moves it, \
                         the wheel changes its size, the arrow keys move it a little.",
                    ));
                    return;
                };
                let card_hint = self.card_hint();
                let clicked = draw_look(ui, &mut self.items[index], card_hint);
                self.draw_brush(ui);
                let height = ui.min_rect().height();
                ui.data_mut(|d| d.insert_temp(tall, height));
                if let Some(control) = clicked {
                    self.apply(control, index);
                }
            });
    }

    fn draw_brush(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let radius = self.brush.map_or(20.0, |brush| brush.radius);
            for (bring_back, label, about) in [
                (false, "Eraser", "Rub parts of this object out"),
                (true, "Bring back", "Paint parts of the page back in"),
            ] {
                let brush = Brush { bring_back, radius };
                let on = self.brush == Some(brush);
                if ui
                    .selectable_label(on, tr(label))
                    .on_hover_text(tr(about))
                    .clicked()
                {
                    self.brush = (!on).then_some(brush);
                }
            }
            if let Some(brush) = &mut self.brush {
                let slider = egui::Slider::new(&mut brush.radius, 2.0..=200.0);
                ui.add(slider.logarithmic(true).text(tr("brush")));
                ui.weak(tr("Esc puts it away"));
            }
        });
    }

    fn apply(&mut self, control: Control, index: usize) {
        let id = self.items[index].id;
        let shown = |item: &Item| item.on_canvas;
        self.settle();
        match control {
            Control::Front => {
                let item = self.items.remove(index);
                self.items.push(item);
            }
            Control::Back => {
                let item = self.items.remove(index);
                self.items.insert(0, item);
            }
            Control::Forward => {
                if let Some(next) = self.items[index + 1..].iter().position(shown) {
                    let item = self.items.remove(index);
                    self.items.insert(index + 1 + next, item);
                }
            }
            Control::Backward => {
                if let Some(before) = self.items[..index].iter().rposition(shown) {
                    let item = self.items.remove(index);
                    self.items.insert(before, item);
                }
            }
            Control::Double => self.duplicate(id),
            Control::Card => self.for_card = Some(id),
            Control::Hide => self.items[index].on_canvas = false,
            Control::Pieces => self.remove_pieces(index),
            Control::Delete => self.remove(id),
        }
        self.settle();
    }

    fn remove_pieces(&mut self, index: usize) {
        let revision = self.next_revision();
        let item = &mut self.items[index];
        let image = &mut std::sync::Arc::make_mut(&mut item.cutout).image;
        let message = if look::leave_out_pieces(image, 1.0) {
            item.revision = revision;
            item.texture = None;
            "Only the largest piece was kept."
        } else {
            "It is all one piece."
        };
        self.message = Some(message.into());
    }
}
