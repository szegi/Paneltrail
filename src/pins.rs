//! The pinboard: places in a comic the reader wants to find again, kept as small pictures with
//! an optional note. They are stored beside the settings, in one folder for each comic.

use crate::archive::ComicArchive;
use crate::geometry::NormRect;
use crate::identity::comic_id;
use crate::state::{AppState, write_file};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Longest side of a stored picture.
const PICTURE_SIDE: f32 = 800.0;
/// How tall pictures are drawn on the board, before a row is stretched to its full width.
const ROW_HEIGHT: f32 = 190.0;
const GAP: f32 = 12.0;
const CAPTION: f32 = 46.0;
/// Very wide and very tall pictures are drawn smaller inside a card of these shapes.
const SHAPES: std::ops::RangeInclusive<f32> = 0.5..=3.2;

/// What a pin shows of one page. Kept pins are measured on the page in the file.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub page: usize,
    pub area: NormRect,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    /// When it was made, in milliseconds.
    id: u64,
    /// From left to right; two where two pages were open.
    pub parts: Vec<Part>,
    #[serde(default)]
    note: String,
    /// Width of the picture by its height.
    shape: f32,
}

impl Pin {
    pub fn page(&self) -> usize {
        self.parts.iter().map(|p| p.page).min().unwrap_or(0)
    }

    fn title(&self) -> String {
        match self.parts.len() {
            2 => format!("Pages {}-{}", self.page() + 1, self.page() + 2),
            _ => format!("Page {}", self.page() + 1),
        }
    }

    fn shows(&self, parts: &[Part]) -> bool {
        let same = |a: &Part, b: &Part| a.page == b.page && overlap(&a.area, &b.area) > 0.97;
        self.parts.len() == parts.len() && self.parts.iter().zip(parts).all(|(a, b)| same(a, b))
    }
}

/// How much of two areas is shared, from 0 to 1.
pub fn overlap(a: &NormRect, b: &NormRect) -> f32 {
    let shared = a.intersection_area(b);
    let all = a.area() + b.area() - shared;
    if all <= 0.0 { 0.0 } else { shared / all }
}

/// Where the pins of the open comic are kept.
#[derive(Clone)]
struct Place {
    comic: PathBuf,
    folder: PathBuf,
}

impl Place {
    fn list(&self) -> PathBuf {
        self.folder.join("pins.json")
    }

    fn picture(&self, id: u64) -> PathBuf {
        self.folder.join(format!("{id}.jpg"))
    }
}

type Picture = (u64, Result<egui::ColorImage, String>);

/// The little window that confirms a new pin and asks for a note.
struct Popup {
    id: u64,
    /// Not drawn yet.
    fresh: bool,
}

pub struct Pinboard {
    place: Option<Place>,
    /// In the order of the pages.
    pins: Vec<Pin>,
    pictures: HashMap<u64, Result<egui::TextureHandle, String>>,
    asked: HashSet<u64>,
    work: Option<Sender<(Place, Pin)>>,
    ready: (Sender<Picture>, Receiver<Picture>),
    open: bool,
    /// The board is in a window of its own and does not close with the others.
    outside: bool,
    popup: Option<Popup>,
    /// The note being typed.
    draft: Option<(u64, String)>,
    /// It is typed in another window than the page.
    draft_outside: bool,
    /// Can be put back until the board is closed.
    removed: Option<Pin>,
}

impl Default for Pinboard {
    fn default() -> Self {
        Self {
            place: None,
            pins: Vec::new(),
            pictures: HashMap::new(),
            asked: HashSet::new(),
            work: None,
            ready: channel(),
            open: false,
            outside: false,
            popup: None,
            draft: None,
            draft_outside: false,
            removed: None,
        }
    }
}

/// What the reader chose on the board.
pub enum Choice {
    Jump(Pin),
    /// Pin what is on screen behind the board.
    Add,
    Back,
    /// Move the board to a window of its own, or back.
    Switch,
}

impl Pinboard {
    /// Turns to the pins of another comic.
    pub fn turn_to(&mut self, comic: &Path) {
        let folder = AppState::path().with_file_name("pins");
        self.turn_to_at(comic, &folder);
    }

    fn turn_to_at(&mut self, comic: &Path, folder: &Path) {
        self.close();
        self.forget_removed();
        self.popup = None;
        self.pictures.clear();
        self.asked.clear();
        self.pins.clear();
        self.place = Some(Place {
            comic: comic.to_owned(),
            folder: folder.join(comic_id(comic)),
        });
        self.reload();
    }

    pub fn len(&self) -> usize {
        self.pins.len()
    }

    /// Every page with something pinned on it.
    pub fn pages(&self) -> impl Iterator<Item = usize> {
        self.pins.iter().flat_map(|pin| &pin.parts).map(|p| p.page)
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether keys belong to a note.
    pub fn typing(&self) -> bool {
        self.draft.is_some() && !self.draft_outside
    }

    /// Whether a note is being typed in the board's own window.
    pub fn typing_outside(&self) -> bool {
        self.draft.is_some() && self.draft_outside
    }

    pub fn open(&mut self) {
        self.close_popup();
        self.open = true;
    }

    /// Puts the board away. Anything removed is gone for good then.
    pub fn close(&mut self) {
        self.keep_note();
        let open = std::mem::take(&mut self.open);
        if !self.outside {
            self.forget_removed();
            if open {
                self.drop_pictures();
            }
        }
    }

    /// Dozens of pictures would stay in graphics memory.
    fn drop_pictures(&mut self) {
        let pictures = std::mem::take(&mut self.pictures);
        // Those still on their way are not asked for twice.
        self.asked.retain(|id| !pictures.contains_key(id));
    }

    /// To be called when the board's own window opens or closes.
    pub fn set_outside(&mut self, outside: bool) {
        if outside {
            self.outside = true;
        } else if std::mem::take(&mut self.outside) {
            self.keep_note();
            self.forget_removed();
            self.drop_pictures();
        }
    }

    /// Puts the question for a note away. Says whether it was there.
    pub fn close_popup(&mut self) -> bool {
        self.keep_note();
        self.popup.take().is_some()
    }

    fn reload(&mut self) {
        let Some(place) = &self.place else { return };
        let Ok(text) = std::fs::read_to_string(place.list()) else {
            return;
        };
        match serde_json::from_str(&text) {
            Ok(pins) => self.pins = pins,
            // Keep what cannot be read instead of writing over it.
            Err(_) => {
                let _ = std::fs::rename(place.list(), place.folder.join("pins.damaged.json"));
            }
        }
    }

    /// Changes the pins, starting from the file: another paneltrail window may have written to it.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Pin>)) {
        self.reload();
        change(&mut self.pins);
        self.pins.sort_by_key(|pin| (pin.page(), pin.id));
        let Some(place) = &self.place else { return };
        let _ = std::fs::create_dir_all(&place.folder);
        if let Ok(json) = serde_json::to_string_pretty(&self.pins) {
            write_file(&place.list(), &json);
        }
    }

    /// Pins a place and asks for a note. `shape` is its width by its height.
    pub fn add(&mut self, ctx: &egui::Context, parts: Vec<Part>, shape: f32) {
        self.keep_note();
        let there = self.pins.iter().find(|pin| pin.shows(&parts)).cloned();
        let pin = there.unwrap_or_else(|| {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            let newest = self.pins.iter().map(|pin| pin.id).max().unwrap_or(0);
            let pin = Pin {
                id: now.map_or(0, |d| d.as_millis() as u64).max(newest + 1),
                parts,
                note: String::new(),
                shape,
            };
            self.change(|pins| pins.push(pin.clone()));
            pin
        });
        self.popup = Some(Popup {
            id: pin.id,
            fresh: true,
        });
        self.want(ctx, &pin);
    }

    fn remove(&mut self, id: u64) {
        self.draft = None;
        self.forget_removed();
        self.removed = self.pins.iter().find(|pin| pin.id == id).cloned();
        self.change(|pins| pins.retain(|pin| pin.id != id));
    }

    fn put_back(&mut self) {
        if let Some(pin) = self.removed.take() {
            self.change(|pins| pins.push(pin));
        }
    }

    fn forget_removed(&mut self) {
        if let (Some(pin), Some(place)) = (self.removed.take(), &self.place) {
            let _ = std::fs::remove_file(place.picture(pin.id));
        }
    }

    /// Stores the note being typed.
    fn keep_note(&mut self) {
        let Some((id, note)) = self.draft.take() else {
            return;
        };
        let note = note.trim().to_owned();
        if self.pins.iter().any(|pin| pin.id == id && pin.note != note) {
            self.change(|pins| {
                if let Some(pin) = pins.iter_mut().find(|pin| pin.id == id) {
                    pin.note = note;
                }
            });
        }
    }

    /// Has a picture loaded, or made if there is none yet.
    fn want(&mut self, ctx: &egui::Context, pin: &Pin) {
        let Some(place) = &self.place else { return };
        if !self.asked.insert(pin.id) {
            return;
        }
        let work = self.work.get_or_insert_with(|| {
            let (work, orders) = channel::<(Place, Pin)>();
            let (ready, ctx) = (self.ready.0.clone(), ctx.clone());
            std::thread::spawn(move || {
                for (place, pin) in orders {
                    let picture = stored_picture(&place, &pin);
                    let picture = picture.map(|image| crate::cutouts::to_color_image(&image));
                    if ready.send((pin.id, picture)).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            });
            work
        });
        let _ = work.send((place.clone(), pin.clone()));
    }

    fn take_pictures(&mut self, ctx: &egui::Context) {
        while let Ok((id, picture)) = self.ready.1.try_recv() {
            // Not asked for any more if the board was closed.
            if self.asked.contains(&id) {
                let options = egui::TextureOptions::LINEAR
                    .with_mipmap_mode(Some(egui::TextureFilter::Linear));
                let picture = picture.map(|p| ctx.load_texture(format!("pin_{id}"), p, options));
                self.pictures.insert(id, picture);
            }
        }
    }

    /// Draws the picture of a pin into `frame`. `filter` changes its colors as on the pages.
    fn draw_picture(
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

    /// The board itself. `back` is the page the reader left for a pin.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        can_add: bool,
        back: Option<usize>,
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
        back: Option<usize>,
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
        back: Option<usize>,
        filter: &dyn Fn(&egui::Painter, egui::Rect),
    ) -> Option<Choice> {
        let mut choice = None;
        ui.horizontal_wrapped(|ui| {
            let key = crate::hotkeys::primary_label(crate::hotkeys::Action::Pin);
            ui.label(match self.pins.len() {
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
            if let Some(page) = back
                && ui.button(format!("Back to page {}", page + 1)).clicked()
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
                if let Some(pin) = self.draw_cards(ui, width - 14.0, filter) {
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
            let caption = egui::Rect::from_min_max(
                frame.left_bottom() + egui::vec2(0.0, 3.0),
                frame.right_bottom() + egui::vec2(0.0, CAPTION),
            );
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(caption));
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

/// Places cards of these shapes in rows that fill `width`. Gives the frames of their pictures
/// and the height of everything.
fn lay_out(shapes: &[f32], width: f32) -> (Vec<egui::Rect>, f32) {
    let mut frames = Vec::with_capacity(shapes.len());
    let room = |cards: usize| width - GAP * cards as f32;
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

/// The picture of a pin from its file; cut out of the comic first if there is no such file.
fn stored_picture(place: &Place, pin: &Pin) -> Result<RgbaImage, String> {
    let file = place.picture(pin.id);
    if let Ok(picture) = image::open(&file) {
        return Ok(picture.into_rgba8());
    }
    let comic = ComicArchive::open(&place.comic)?;
    let pages = pin
        .parts
        .iter()
        .map(|part| {
            let page = comic.load_page(part.page)?;
            let area = crate::trim::shown(&place.comic, part.page, part.area);
            Ok((page, area))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let picture = cut(&pages);
    let save = || -> Result<(), String> {
        std::fs::create_dir_all(&place.folder).map_err(|e| e.to_string())?;
        let draft = file.with_extension("tmp");
        let mut out = std::fs::File::create(&draft).map_err(|e| e.to_string())?;
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&image::DynamicImage::ImageRgba8(picture.clone()).into_rgb8())
            .map_err(|e| e.to_string())?;
        drop(out);
        std::fs::rename(&draft, &file).map_err(|e| e.to_string())
    };
    // Without the file it is cut out again next time.
    let _ = save();
    Ok(picture)
}

/// Cuts areas out of pages and puts them next to each other, equally tall.
fn cut(pages: &[(RgbaImage, NormRect)]) -> RgbaImage {
    let pieces: Vec<RgbaImage> = pages
        .iter()
        .map(|(page, area)| {
            let area = area.clamped();
            let (w, h) = (page.width() as f32, page.height() as f32);
            let x = ((area.x0 * w).round() as u32).min(page.width() - 1);
            let y = ((area.y0 * h).round() as u32).min(page.height() - 1);
            let width = ((area.width() * w).round() as u32).max(1);
            let height = ((area.height() * h).round() as u32).max(1);
            image::imageops::crop_imm(page, x, y, width, height).to_image()
        })
        .collect();
    let tallest = pieces.iter().map(|p| p.height()).max().unwrap_or(1) as f32;
    let shape = |p: &RgbaImage| p.width() as f32 / p.height() as f32;
    let wide = pieces.iter().map(shape).sum::<f32>() * tallest;
    let height = tallest * (PICTURE_SIDE / wide.max(tallest)).min(1.0);
    let height = (height.round() as u32).max(1);
    let pieces: Vec<RgbaImage> = pieces
        .iter()
        .map(|piece| {
            let width = ((shape(piece) * height as f32).round() as u32).max(1);
            let filter = image::imageops::FilterType::CatmullRom;
            image::imageops::resize(piece, width, height, filter)
        })
        .collect();
    let mut picture = RgbaImage::new(pieces.iter().map(|p| p.width()).sum(), height);
    let mut left = 0;
    for piece in &pieces {
        image::imageops::replace(&mut picture, piece, left, 0);
        left += i64::from(piece.width());
    }
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(page: usize, x0: f32, x1: f32) -> Part {
        Part {
            page,
            area: NormRect::new(x0, 0.0, x1, 0.5),
        }
    }

    #[test]
    fn pins_are_kept_for_each_comic() {
        let folder = std::env::temp_dir().join(format!("paneltrail-pins-{}", std::process::id()));
        let ctx = egui::Context::default();
        let mut board = Pinboard::default();
        board.turn_to_at(Path::new("one.cbz"), &folder);
        board.add(&ctx, vec![part(8, 0.0, 0.5)], 1.0);
        board.add(&ctx, vec![part(2, 0.0, 1.0)], 2.0);
        // The same place again asks for the note of the pin that is there.
        board.add(&ctx, vec![part(8, 0.0, 0.5)], 1.0);
        let id = board.popup.as_ref().unwrap().id;
        board.draft = Some((id, " the map ".into()));
        assert!(board.typing());
        assert!(board.close_popup());

        let mut again = Pinboard::default();
        again.turn_to_at(Path::new("two.cbz"), &folder);
        assert_eq!(again.len(), 0);
        again.turn_to_at(Path::new("one.cbz"), &folder);
        let pages: Vec<usize> = again.pins.iter().map(Pin::page).collect();
        assert_eq!(pages, [2, 8]);
        assert_eq!(again.pins[1].note, "the map");

        again.remove(id);
        assert_eq!(again.len(), 1);
        again.put_back();
        assert_eq!(again.pins, board.pins);
        again.remove(id);
        again.close();
        assert!(again.removed.is_none());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn rows_fill_the_board() {
        let shapes = [1.0, 0.7, 2.5, 0.65, 1.4, 1.0, 3.2, 0.62, 1.0];
        for width in [300.0, 700.0, 1400.0] {
            let (frames, height) = lay_out(&shapes, width);
            assert_eq!(frames.len(), shapes.len());
            for (i, a) in frames.iter().enumerate() {
                assert!(
                    a.right() <= width && a.bottom() + CAPTION <= height,
                    "{a:?}"
                );
                assert!(frames[..i].iter().all(|b| !b.intersects(*a)));
            }
        }
        assert!(lay_out(&[], 500.0).0.is_empty());
        // A single pin is not blown up.
        assert_eq!(lay_out(&[1.0], 1400.0).0[0].height(), ROW_HEIGHT);
    }

    #[test]
    fn two_pages_are_joined_at_the_same_height() {
        let page = |w, h, v| RgbaImage::from_pixel(w, h, image::Rgba([v, v, v, 255]));
        let half = NormRect::new(0.0, 0.0, 1.0, 0.5);
        let picture = cut(&[(page(1000, 3000, 10), half), (page(500, 1500, 200), half)]);
        assert_eq!(picture.dimensions(), (800, 600));
        assert_eq!(picture.get_pixel(390, 300).0[0], 10);
        assert_eq!(picture.get_pixel(410, 300).0[0], 200);
        // Small pictures are not blown up.
        let corner = NormRect::new(0.9, 0.9, 1.0, 1.0);
        assert_eq!(cut(&[(page(100, 100, 1), corner)]).dimensions(), (10, 10));
    }
}
