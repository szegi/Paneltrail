//! The cut-outs board: objects extracted from the comic and pasted pictures, shown in their
//! own window where they can be arranged on a canvas, exported, copied or sent to an image editor.

use crate::dragout;
use crate::extract::{Cutout, Prompt};
use crate::geometry::NormRect;
use image::RgbaImage;
use image::imageops::{self, FilterType};
use std::path::{Path, PathBuf};

const HIGHLIGHT: egui::Color32 = egui::Color32::from_rgba_premultiplied(120, 80, 20, 120);
const THUMB: f32 = 96.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Background {
    Transparent,
    White,
    Black,
}

pub struct Item {
    pub id: u64,
    /// `None` for a pasted picture.
    pub page: Option<usize>,
    pub prompts: Vec<Prompt>,
    pub cutout: Cutout,
    /// The comic and the page it is from, for a card; empty for a pasted picture.
    pub citation: String,
    texture: Option<egui::TextureHandle>,
    /// Shown on the composition canvas.
    pub on_canvas: bool,
    /// Top-left corner on the canvas, in canvas pixels.
    pos: egui::Pos2,
    scale: f32,
    flipped: bool,
}

/// What an object is called as a file.
fn file_title(id: u64, page: Option<usize>, citation: &str) -> String {
    match (citation.is_empty(), page) {
        (false, _) => format!("{citation} - cut-out {id}"),
        (true, Some(page)) => format!("page {} - cut-out {id}", page + 1),
        (true, None) => format!("picture {id}"),
    }
}

impl Item {
    pub fn texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        self.texture.get_or_insert_with(|| {
            let mut image = std::borrow::Cow::Borrowed(&self.cutout.image);
            // A pasted picture may be larger than the graphics card takes.
            let most = ctx.input(|i| i.max_texture_side) as u32;
            let side = image.width().max(image.height());
            if side > most {
                let fit = |length: u32| {
                    let length = u64::from(length) * u64::from(most) / u64::from(side);
                    (length as u32).max(1)
                };
                let (width, height) = (fit(image.width()), fit(image.height()));
                let smaller = imageops::resize(&*image, width, height, FilterType::Triangle);
                image = std::borrow::Cow::Owned(smaller);
            }
            ctx.load_texture(
                format!("cutout-{}", self.id),
                egui::ColorImage::from_rgba_unmultiplied(
                    [image.width() as usize, image.height() as usize],
                    image.as_raw(),
                ),
                egui::TextureOptions::LINEAR,
            )
        })
    }

    /// Where it is from, for the reader.
    pub fn origin(&self) -> String {
        match self.page {
            Some(page) => format!("page {}", page + 1),
            None => "pasted".into(),
        }
    }

    /// Hands it to the mouse as a file, in full size. Returns what to tell the reader.
    fn drag_out(&self) -> Option<String> {
        let mut image = std::borrow::Cow::Borrowed(&self.cutout.image);
        if self.flipped {
            image = std::borrow::Cow::Owned(imageops::flip_horizontal(&*image));
        }
        let name = file_title(self.id, self.page, &self.citation);
        let taken = dragout::save(&image, &name).and_then(|file| dragout::carry(&file));
        match taken {
            Ok(true) => Some(format!("#{} dragged out as a PNG.", self.id)),
            Ok(false) => None,
            Err(message) => Some(message),
        }
    }

    fn size(&self) -> egui::Vec2 {
        egui::vec2(
            self.cutout.image.width() as f32,
            self.cutout.image.height() as f32,
        ) * self.scale
    }

    fn rendered(&self) -> RgbaImage {
        let size = self.size();
        let mut image = imageops::resize(
            &self.cutout.image,
            (size.x.round() as u32).max(1),
            (size.y.round() as u32).max(1),
            FilterType::Lanczos3,
        );
        if self.flipped {
            imageops::flip_horizontal_in_place(&mut image);
        }
        image
    }
}

pub struct Board {
    pub items: Vec<Item>,
    pub open: bool,
    next_id: u64,
    active: Option<u64>,
    canvas: [u32; 2],
    background: Background,
    message: Option<String>,
    /// Goes on a card.
    for_card: Option<u64>,
    /// Whether a card is open that it can go on.
    card_open: bool,
    /// Where an object on the canvas was before it was dragged.
    dragged_from: Option<(u64, egui::Pos2)>,
    /// "Clear all" was clicked and waits to be confirmed.
    clearing: bool,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            open: false,
            next_id: 1,
            active: None,
            canvas: [1600, 1200],
            background: Background::Transparent,
            message: None,
            clearing: false,
            for_card: None,
            card_open: false,
            dragged_from: None,
        }
    }
}

impl Board {
    pub fn last_on_page(&self, page: usize) -> Option<&Item> {
        self.items.iter().rev().find(|i| i.page == Some(page))
    }

    /// Adds a new cut-out, or replaces `replace` (refined with more clicks).
    pub fn put(
        &mut self,
        page: usize,
        prompts: Vec<Prompt>,
        cutout: Cutout,
        replace: Option<u64>,
        citation: String,
    ) {
        let fit = self.fit_scale(&cutout.image);
        if let Some(item) = replace.and_then(|id| self.items.iter_mut().find(|i| i.id == id)) {
            item.prompts = prompts;
            item.cutout = cutout;
            item.texture = None;
            item.scale = item.scale.min(fit);
            return;
        }
        self.add(Some(page), prompts, cutout, citation);
        self.open = true;
    }

    /// Puts a picture from the clipboard on the canvas.
    fn paste(&mut self, picture: &egui::ColorImage) {
        let [width, height] = picture.size;
        let mut pixels: Vec<u8> = Vec::with_capacity(picture.pixels.len() * 4);
        for pixel in &picture.pixels {
            pixels.extend(pixel.to_srgba_unmultiplied());
        }
        let image = RgbaImage::from_raw(width as u32, height as u32, pixels);
        let Some(image) = image.filter(|_| width > 0 && height > 0) else {
            self.message = Some("The picture on the clipboard is empty.".into());
            return;
        };
        let cutout = Cutout {
            image,
            rect: NormRect::FULL,
            around: None,
        };
        let id = self.add(None, Vec::new(), cutout, String::new());
        self.message = Some(format!("#{id} pasted from the clipboard."));
    }

    fn add(
        &mut self,
        page: Option<usize>,
        prompts: Vec<Prompt>,
        cutout: Cutout,
        citation: String,
    ) -> u64 {
        let offset = 40.0 * (self.items.len() % 8) as f32;
        let scale = self.fit_scale(&cutout.image);
        let item = Item {
            id: self.next_id,
            page,
            prompts,
            cutout,
            citation,
            texture: None,
            on_canvas: true,
            pos: egui::pos2(60.0 + offset, 60.0 + offset),
            scale,
            flipped: false,
        };
        let id = item.id;
        self.active = Some(id);
        self.next_id += 1;
        self.items.push(item);
        id
    }

    fn remove(&mut self, id: u64) {
        self.items.retain(|i| i.id != id);
        if self.active == Some(id) {
            self.active = None;
        }
        self.message = Some(format!("#{id} removed."));
    }

    /// Delete removes the selected object, Ctrl+V adds a picture.
    fn take_keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.text_edit_focused();
        if !typing
            && let Some(id) = self.active
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
        {
            self.remove(id);
        }
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PasteImage(picture) => self.paste(&picture),
                egui::Event::Paste(_) if !typing => {
                    let message = "There is text on the clipboard, not a picture.";
                    self.message = Some(message.into());
                }
                _ => {}
            }
        }
    }

    fn fit_scale(&self, image: &RgbaImage) -> f32 {
        let limit = 0.6 * self.canvas[0].min(self.canvas[1]) as f32;
        (limit / image.width().max(image.height()) as f32).min(1.0)
    }

    /// Tints the extracted objects on the page so you can see what is already taken.
    pub fn draw_on_page(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        page: usize,
        page_rect: egui::Rect,
    ) {
        for item in self.items.iter_mut().filter(|i| i.page == Some(page)) {
            let rect = item.cutout.rect.on_screen(page_rect);
            let texture = item.texture(ctx).id();
            painter.image(
                texture,
                rect,
                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                HIGHLIGHT,
            );
            painter.rect_stroke(
                rect,
                2.0,
                egui::Stroke::new(1.0, egui::Color32::from_rgb(255, 170, 40)),
                egui::StrokeKind::Outside,
            );
        }
    }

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
            "Make a 16:9 or 9:16 card with it, on a blurred picture of where it is from"
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.take_keys(&ctx);
        egui::Panel::top("cutouts_toolbar").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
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
                ui.separator();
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
                        ui.selectable_value(
                            &mut self.background,
                            Background::Transparent,
                            "Transparent",
                        );
                        ui.selectable_value(&mut self.background, Background::White, "White");
                        ui.selectable_value(&mut self.background, Background::Black, "Black");
                    });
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
            });
            if let Some(message) = &self.message {
                ui.label(egui::RichText::new(message).small().weak());
            }
        });

        egui::Panel::left("cutouts_list")
            .resizable(true)
            .default_size(260.0)
            .show(ui, |ui| {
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
                        let frame = egui::Frame::group(ui.style()).fill(if selected {
                            ui.visuals().selection.bg_fill.gamma_multiply(0.3)
                        } else {
                            egui::Color32::TRANSPARENT
                        });
                        frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let texture = item.texture(&ctx).clone();
                                let size = texture.size_vec2();
                                let fit = (THUMB / size.x.max(size.y)).min(1.0);
                                let response = ui.add(
                                    egui::Image::new((texture.id(), size * fit))
                                        .sense(if dragout::WORKS {
                                            egui::Sense::click_and_drag()
                                        } else {
                                            egui::Sense::click()
                                        })
                                        .bg_fill(egui::Color32::from_gray(60)),
                                );
                                if response.clicked() {
                                    self.active = Some(item.id);
                                }
                                if response.drag_started_by(egui::PointerButton::Primary) {
                                    self.active = Some(item.id);
                                    out = Some(item.id);
                                }
                                if dragout::WORKS && response.hovered() {
                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                }
                                ui.vertical(|ui| {
                                    ui.label(format!("#{} · {}", item.id, item.origin()));
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{}×{} px",
                                            item.cutout.image.width(),
                                            item.cutout.image.height()
                                        ))
                                        .small()
                                        .weak(),
                                    );
                                    ui.checkbox(&mut item.on_canvas, "On canvas");
                                    ui.horizontal(|ui| {
                                        if ui.small_button("Save…").clicked()
                                            && let Some(path) = rfd::FileDialog::new()
                                                .add_filter("PNG image", &["png"])
                                                .set_file_name(format!("cutout-{}.png", item.id))
                                                .save_file()
                                        {
                                            self.message = Some(save(&item.cutout.image, &path));
                                        }
                                        if ui.small_button("Copy").clicked() {
                                            ctx.copy_image(to_color_image(&item.cutout.image));
                                            self.message = Some(format!("#{} copied.", item.id));
                                        }
                                        if ui
                                            .small_button("Edit")
                                            .on_hover_text("Open in your image editor")
                                            .clicked()
                                        {
                                            self.message = Some(
                                                match save_temp(
                                                    &item.cutout.image,
                                                    &format!("cutout-{}", item.id),
                                                )
                                                .and_then(|p| open_path(&p))
                                                {
                                                    Ok(()) => {
                                                        format!(
                                                            "#{} opened in your image editor.",
                                                            item.id
                                                        )
                                                    }
                                                    Err(e) => e,
                                                },
                                            );
                                        }
                                        if ui
                                            .small_button("Card")
                                            .on_hover_text(card_hint)
                                            .clicked()
                                        {
                                            self.for_card = Some(item.id);
                                        }
                                        if ui.small_button("x").on_hover_text("Remove").clicked() {
                                            remove = Some(item.id);
                                        }
                                    });
                                });
                            });
                        });
                    }
                });
                if let Some(id) = remove {
                    self.remove(id);
                }
                if let Some(id) = out {
                    self.drag_out(id);
                }
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_gray(40)))
            .show(ui, |ui| self.canvas_ui(ui));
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
        match self.background {
            Background::Transparent => checkerboard(&painter, frame),
            Background::White => {
                painter.rect_filled(frame, 0.0, egui::Color32::WHITE);
            }
            Background::Black => {
                painter.rect_filled(frame, 0.0, egui::Color32::BLACK);
            }
        }
        painter.rect_stroke(
            frame,
            0.0,
            egui::Stroke::new(1.0, egui::Color32::GRAY),
            egui::StrokeKind::Outside,
        );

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
            let texture = item.texture(&ctx).id();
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

        // Controls for the selected object.
        if let Some(index) = self
            .active
            .and_then(|id| self.items.iter().position(|i| i.id == id))
        {
            egui::Area::new(ui.scope_id().with("cutout_controls"))
                .fixed_pos(area.left_top() + egui::vec2(4.0, -12.0))
                .show(&ctx, |ui| {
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

    /// Renders the canvas at full resolution.
    pub fn compose(&self) -> RgbaImage {
        let background = match self.background {
            Background::Transparent => image::Rgba([0, 0, 0, 0]),
            Background::White => image::Rgba([255, 255, 255, 255]),
            Background::Black => image::Rgba([0, 0, 0, 255]),
        };
        let mut out = RgbaImage::from_pixel(self.canvas[0], self.canvas[1], background);
        for item in self.items.iter().filter(|i| i.on_canvas) {
            imageops::overlay(
                &mut out,
                &item.rendered(),
                item.pos.x.round() as i64,
                item.pos.y.round() as i64,
            );
        }
        out
    }

    fn export_composition(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .set_file_name("composition.png")
            .save_file()
        {
            self.message = Some(save(&self.compose(), &path));
        }
    }

    fn save_all(&mut self) {
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let mut saved = 0;
        for item in &self.items {
            let origin = item.origin().replace(' ', "");
            let path = dir.join(format!("cutout-{}-{origin}.png", item.id));
            if item.cutout.image.save(&path).is_ok() {
                saved += 1;
            }
        }
        self.message = Some(format!("Saved {saved} PNGs to {}", dir.display()));
    }
}

pub fn to_color_image(image: &RgbaImage) -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    )
}

fn save(image: &RgbaImage, path: &Path) -> String {
    match image.save(path) {
        Ok(()) => format!("Saved {}", path.display()),
        Err(e) => format!("Could not save {}: {e}", path.display()),
    }
}

pub fn save_temp(image: &RgbaImage, name: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("paneltrail-cutouts");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let path = dir.join(format!("{name}-{stamp}.png"));
    image
        .save(&path)
        .map_err(|e| format!("Could not save {}: {e}", path.display()))?;
    Ok(path)
}

/// Opens a file with the system's default app for it.
pub fn open_path(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let result = std::process::Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(path).spawn();
    result
        .map(|_| ())
        .map_err(|e| format!("Could not open {}: {e}", path.display()))
}

fn checkerboard(painter: &egui::Painter, rect: egui::Rect) {
    let cell = 12.0;
    painter.rect_filled(rect, 0.0, egui::Color32::from_gray(200));
    let mut y = rect.min.y;
    let mut row = 0;
    while y < rect.max.y {
        let mut x = rect.min.x + if row % 2 == 0 { 0.0 } else { cell };
        while x < rect.max.x {
            let r = egui::Rect::from_min_max(
                egui::pos2(x, y),
                egui::pos2((x + cell).min(rect.max.x), (y + cell).min(rect.max.y)),
            );
            painter.rect_filled(r, 0.0, egui::Color32::from_gray(160));
            x += cell * 2.0;
        }
        y += cell;
        row += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composition_places_items() {
        let mut board = Board {
            canvas: [100, 80],
            ..Board::default()
        };
        let image = RgbaImage::from_pixel(10, 10, image::Rgba([255, 0, 0, 255]));
        board.put(
            0,
            Vec::new(),
            Cutout {
                image,
                rect: NormRect::FULL,
                around: None,
            },
            None,
            String::new(),
        );
        board.items[0].pos = egui::pos2(5.0, 6.0);
        board.items[0].scale = 2.0;
        let out = board.compose();
        assert_eq!(out.dimensions(), (100, 80));
        assert_eq!(out.get_pixel(4, 6).0[3], 0);
        assert_eq!(out.get_pixel(5, 6).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(24, 25).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(26, 26).0[3], 0);
    }

    #[test]
    fn keys_paste_and_delete() {
        let ctx = egui::Context::default();
        let press = |board: &mut Board, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| board.take_keys(ui.ctx()));
            // Nothing paints here, which egui checks in debug builds.
            output.textures_delta.clear();
        };
        let delete = || egui::Event::Key {
            key: egui::Key::Delete,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut board = Board::default();
        let color = egui::Color32::from_rgb(1, 2, 3);
        let picture = egui::ColorImage::filled([6, 4], color);
        let picture = std::sync::Arc::new(picture);
        let paste = egui::Event::PasteImage(picture);
        press(&mut board, vec![paste.clone(), paste]);
        assert_eq!(board.items.len(), 2);
        assert_eq!(board.items[1].cutout.image.dimensions(), (6, 4));
        assert_eq!(
            board.items[1].cutout.image.get_pixel(5, 3).0,
            [1, 2, 3, 255]
        );
        // It is on no page, so clicks in the comic do not change it.
        assert!(board.last_on_page(0).is_none());
        press(&mut board, vec![egui::Event::Paste("text".into())]);
        assert_eq!(board.items.len(), 2);
        // Only the selected one goes, and nothing is selected after that.
        press(&mut board, vec![delete()]);
        press(&mut board, vec![delete()]);
        assert_eq!(board.items.iter().map(|i| i.id).collect::<Vec<_>>(), [1]);
        board.active = Some(1);
        press(&mut board, vec![delete()]);
        assert!(board.items.is_empty());
    }

    #[test]
    fn refining_replaces_the_item() {
        let mut board = Board::default();
        let cut = |w| Cutout {
            image: RgbaImage::new(w, 5),
            rect: NormRect::FULL,
            around: None,
        };
        board.put(3, Vec::new(), cut(5), None, String::new());
        let id = board.items[0].id;
        board.put(3, Vec::new(), cut(9), Some(id), String::new());
        assert_eq!(board.items.len(), 1);
        assert_eq!(board.items[0].cutout.image.width(), 9);
        assert_eq!(board.last_on_page(3).map(|i| i.id), Some(id));
    }
}
