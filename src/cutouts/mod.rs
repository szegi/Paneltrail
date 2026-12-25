//! The cut-outs board: objects extracted from the comic and pasted pictures, shown in their
//! own window where they can be arranged on a canvas, exported, copied or sent to an image editor.

use crate::cards::Origin;
use crate::dragout;
use crate::extract::{Cutout, Prompt};
use crate::geometry::NormRect;
use crate::naming;
use crate::pins::Spot;
use crate::trim;
use image::RgbaImage;
use image::imageops;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

mod canvas;
mod history;
mod look;
mod store;
mod window;

const HIGHLIGHT: egui::Color32 = egui::Color32::from_rgba_premultiplied(120, 80, 20, 120);
const THUMB: f32 = 96.0;

/// Side of a sticker for chats, in pixels.
const STICKER: u32 = 512;
/// How far an object can be enlarged, and made smaller.
const SCALES: std::ops::RangeInclusive<f32> = 0.02..=20.0;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Background {
    #[default]
    Transparent,
    White,
    Black,
    Color([u8; 3]),
}

#[derive(Clone)]
pub struct Item {
    pub id: u64,
    /// Never changes, and no two objects have the same, not even in two windows of the program.
    key: u64,
    /// Changes with the picture; no two pictures have the same.
    revision: u64,
    /// `None` for a pasted picture.
    pub page: Option<usize>,
    /// Where to find it again, measured on the page in the file; `None` for a pasted picture.
    source: Option<Spot>,
    /// Measured in the same way.
    pub prompts: Vec<Prompt>,
    pub cutout: Arc<Cutout>,
    /// The comic and the page it is from, for a card; empty for a pasted picture.
    pub citation: String,
    texture: Option<egui::TextureHandle>,
    /// Shown on the composition canvas.
    pub on_canvas: bool,
    /// Top-left corner on the canvas before it is turned, in canvas pixels.
    pos: egui::Pos2,
    scale: f32,
    flipped: bool,
    /// Clockwise, in degrees.
    angle: f32,
    /// Width of the white rim, as a share of the longer side. 0 is none.
    rim: f32,
}

/// What an object is called as a file.
fn file_title(id: u64, page: Option<usize>, citation: &str) -> String {
    match (citation.is_empty(), page) {
        (false, _) => format!("{citation} - cut-out {id}"),
        (true, Some(page)) => format!("page {:03} - cut-out {id}", page + 1),
        (true, None) => format!("picture {id}"),
    }
}

impl Item {
    pub fn texture(&mut self, ctx: &egui::Context) -> &egui::TextureHandle {
        self.texture.get_or_insert_with(|| {
            let mut image = with_rim(&self.cutout.image, self.rim);
            // A pasted picture may be larger than the graphics card takes.
            let most = ctx.input(|i| i.max_texture_side) as u32;
            let side = image.width().max(image.height());
            if side > most {
                let fit = |length: u32| {
                    let length = u64::from(length) * u64::from(most) / u64::from(side);
                    (length as u32).max(1)
                };
                let (width, height) = (fit(image.width()), fit(image.height()));
                image = Cow::Owned(crate::cards::resize(image.into_owned(), width, height));
            }
            ctx.load_texture(
                format!("cutout-{}", self.id),
                to_color_image(&image),
                egui::TextureOptions::LINEAR,
            )
        })
    }

    fn is_on(&self, comic: &Path, page: usize) -> bool {
        self.page == Some(page) && self.source.as_ref().is_some_and(|s| s.comic == comic)
    }

    /// Where it is on the page as that is shown now.
    fn area(&self) -> NormRect {
        match self
            .source
            .as_ref()
            .and_then(|s| Some((s, s.parts.first()?)))
        {
            Some((source, part)) => trim::shown(&source.comic, part.page, part.area),
            None => self.cutout.rect,
        }
    }

    /// The clicks it was made with, on the page as that is shown now.
    pub fn prompts_shown(&self) -> Vec<Prompt> {
        let Some((source, page)) = self.source.as_ref().zip(self.page) else {
            return self.prompts.clone();
        };
        let shown = |prompt: &Prompt| {
            let (x, y) = trim::point_shown(&source.comic, page, (prompt.x, prompt.y));
            Prompt { x, y, ..*prompt }
        };
        self.prompts.iter().map(shown).collect()
    }

    /// Where it is from, for the reader.
    pub fn origin(&self) -> String {
        match self.page {
            Some(page) => format!("page {}", page + 1),
            None => "pasted".into(),
        }
    }

    /// Where it is from, for the caption of a card.
    pub fn card_origin(&self) -> Origin {
        Origin::of_citation(&self.citation)
    }

    /// The picture in full size, with its rim, and turned as on the canvas.
    pub fn as_shown(&self) -> Cow<'_, RgbaImage> {
        let mut image = with_rim(&self.cutout.image, self.rim);
        if self.flipped {
            imageops::flip_horizontal_in_place(image.to_mut());
        }
        if self.angle != 0.0 {
            image = Cow::Owned(look::turned(&image, self.angle));
        }
        if image.pixels().any(|p| p.0[3] == 0 && p.0 != [0; 4]) {
            image = Cow::Owned(look::cleared(image.into_owned()));
        }
        image
    }

    /// What it is called as a file.
    fn title(&self) -> String {
        crate::cards::plain_name(&file_title(self.id, self.page, &self.citation))
    }

    /// Hands it to the mouse as a file, in full size. Returns what to tell the reader.
    fn drag_out(&self) -> Option<String> {
        let taken =
            dragout::save(&self.as_shown(), &self.title()).and_then(|file| dragout::carry(&file));
        match taken {
            Ok(true) => Some(format!("#{} dragged out as a PNG.", self.id)),
            Ok(false) => None,
            Err(message) => Some(message),
        }
    }

    /// Width of the rim in pixels of the picture.
    fn rim_pixels(&self) -> u32 {
        rim_pixels(&self.cutout.image, self.rim)
    }

    /// On the canvas, before it is turned.
    fn size(&self) -> egui::Vec2 {
        let image = &self.cutout.image;
        let rim = 2.0 * self.rim_pixels() as f32;
        (egui::vec2(image.width() as f32, image.height() as f32) + egui::Vec2::splat(rim))
            * self.scale
    }

    fn middle(&self) -> egui::Pos2 {
        self.pos + self.size() / 2.0
    }

    /// Changes its size, or something that its size depends on, around its middle.
    fn change_size(&mut self, change: impl FnOnce(&mut Self)) {
        let middle = self.middle();
        change(self);
        self.pos = middle - self.size() / 2.0;
    }

    fn set_scale(&mut self, scale: f32) {
        self.change_size(|item| item.scale = scale.clamp(*SCALES.start(), *SCALES.end()));
    }

    fn set_rim(&mut self, rim: f32) {
        self.change_size(|item| item.rim = rim);
        self.texture = None;
    }

    /// The pixel of the picture at a place of the canvas, also beyond its sides.
    fn pixel_at(&self, at: egui::Pos2) -> [f32; 2] {
        let away = at - self.middle();
        let (sin, cos) = self.angle.to_radians().sin_cos();
        let mut away = egui::vec2(away.x * cos + away.y * sin, away.y * cos - away.x * sin);
        if self.flipped {
            away.x = -away.x;
        }
        let image = &self.cutout.image;
        [
            away.x / self.scale + image.width() as f32 / 2.0,
            away.y / self.scale + image.height() as f32 / 2.0,
        ]
    }

    /// Whether something of it is at a place of the canvas, and not only its transparent corner.
    fn covers(&self, at: egui::Pos2) -> bool {
        let [x, y] = self.pixel_at(at);
        let image = &self.cutout.image;
        let (w, h) = (image.width() as f32, image.height() as f32);
        // Thin and small things are hit beside them too.
        let near = self.rim_pixels() as f32 + 3.0 / self.scale;
        let steps = [
            (0.0, 0.0),
            (near, 0.0),
            (-near, 0.0),
            (0.0, near),
            (0.0, -near),
        ];
        steps.iter().any(|(dx, dy)| {
            let (x, y) = (x + dx, y + dy);
            (0.0..w).contains(&x)
                && (0.0..h).contains(&y)
                && image.get_pixel(x as u32, y as u32).0[3] > 20
        })
    }

    fn rendered(&self) -> RgbaImage {
        let size = self.size();
        let (w, h) = (size.x.round().max(1.0), size.y.round().max(1.0));
        let image = with_rim(&self.cutout.image, self.rim).into_owned();
        let mut image = crate::cards::resize(image, w as u32, h as u32);
        if self.flipped {
            imageops::flip_horizontal_in_place(&mut image);
        }
        if self.angle != 0.0 {
            image = look::turned(&image, self.angle);
        }
        image
    }
}

fn rim_pixels(image: &RgbaImage, rim: f32) -> u32 {
    if rim <= 0.0 {
        return 0;
    }
    ((rim * image.width().max(image.height()) as f32).round() as u32).max(1)
}

fn with_rim(image: &RgbaImage, rim: f32) -> Cow<'_, RgbaImage> {
    match rim_pixels(image, rim) {
        0 => Cow::Borrowed(image),
        rim => Cow::Owned(look::with_rim(image, rim)),
    }
}

/// Rubbing out parts of the selected object, or bringing them back.
#[derive(Clone, Copy, PartialEq)]
struct Brush {
    bring_back: bool,
    /// In canvas pixels.
    radius: f32,
}

pub struct Board {
    pub items: Vec<Item>,
    pub open: bool,
    /// The reader wants to see where an object is from.
    pub go_to: Option<Spot>,
    next_id: u64,
    active: Option<u64>,
    canvas: [u32; 2],
    background: Background,
    message: Option<String>,
    /// Goes on a card.
    for_card: Option<u64>,
    /// Whether a card is open that it can go on.
    card_open: bool,
    /// The object that is dragged on the canvas, and where it was before.
    dragged: Option<(u64, egui::Pos2)>,
    brush: Option<Brush>,
    /// "Clear all" was clicked and waits to be confirmed.
    clearing: bool,
    history: history::History,
    /// Changed since it was written to the disk.
    unsaved: bool,
    store: Option<store::Store>,
    /// The file or folder written last.
    written: Option<PathBuf>,
    leaving: crate::leave::Leaving,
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
            go_to: None,
            for_card: None,
            card_open: false,
            dragged: None,
            brush: None,
            history: Default::default(),
            unsaved: false,
            store: None,
            written: None,
            leaving: Default::default(),
        }
    }
}

impl Board {
    pub fn last_on_page(&self, comic: &Path, page: usize) -> Option<&Item> {
        self.items.iter().rev().find(|i| i.is_on(comic, page))
    }

    /// What further clicks on a page belong to: the selected object if it is on that page, or
    /// else the last one there.
    pub fn to_refine(&self, comic: &Path, page: usize) -> Option<&Item> {
        let selected = self.items.iter().find(|i| Some(i.id) == self.active);
        selected
            .filter(|i| i.is_on(comic, page))
            .or_else(|| self.last_on_page(comic, page))
    }

    /// A number no other picture has, not even one of another window of the program.
    fn next_revision(&self) -> u64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_micros() as u64);
        let numbers = self.items.iter().flat_map(|i| [i.revision, i.key]);
        now.max(numbers.max().unwrap_or(0) + 1)
    }

    /// Adds a new cut-out, or replaces `replace` (refined with more clicks). Gives its number.
    /// The clicks are those on the page as it is shown.
    pub fn put(
        &mut self,
        source: Spot,
        prompts: Vec<Prompt>,
        cutout: Cutout,
        replace: Option<u64>,
        citation: String,
    ) -> u64 {
        self.settle();
        let in_file = |prompt: Prompt| {
            let (x, y) = trim::point_in_file(&source.comic, source.page(), (prompt.x, prompt.y));
            Prompt { x, y, ..prompt }
        };
        let prompts: Vec<Prompt> = prompts.into_iter().map(in_file).collect();
        let revision = self.next_revision();
        if let Some(item) = replace.and_then(|id| self.items.iter_mut().find(|i| i.id == id)) {
            // What was there already stays where it is on the canvas, and as large.
            let (old, new) = (item.area(), cutout.rect);
            let page = egui::vec2(
                item.cutout.image.width() as f32 / old.width().max(1e-4),
                item.cutout.image.height() as f32 / old.height().max(1e-4),
            );
            let before = item.middle();
            let ((ox, oy), (nx, ny)) = (old.center(), new.center());
            let mut moved = egui::vec2(nx - ox, ny - oy) * page * item.scale;
            if item.flipped {
                moved.x = -moved.x;
            }
            let moved = egui::emath::Rot2::from_angle(item.angle.to_radians()) * moved;
            item.prompts = prompts;
            item.source = Some(source);
            item.cutout = Arc::new(cutout);
            item.revision = revision;
            item.texture = None;
            item.pos = before + moved - item.size() / 2.0;
            let id = item.id;
            self.active = Some(id);
            self.settle();
            return id;
        }
        self.open = true;
        self.add(Some(source), prompts, cutout, citation)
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
        source: Option<Spot>,
        prompts: Vec<Prompt>,
        cutout: Cutout,
        citation: String,
    ) -> u64 {
        self.settle();
        let scale = self.fit_scale(&cutout.image);
        let size = egui::vec2(cutout.image.width() as f32, cutout.image.height() as f32) * scale;
        let revision = self.next_revision();
        let item = Item {
            id: self.next_id,
            key: revision,
            revision,
            page: source.as_ref().map(Spot::page),
            source,
            prompts,
            cutout: Arc::new(cutout),
            citation,
            texture: None,
            on_canvas: true,
            pos: self.free_place(size),
            scale,
            flipped: false,
            angle: 0.0,
            rim: 0.0,
        };
        self.push(item)
    }

    fn push(&mut self, item: Item) -> u64 {
        let id = item.id;
        self.active = Some(id);
        self.next_id = self.next_id.max(id) + 1;
        self.items.push(item);
        self.settle();
        id
    }

    /// Where on the canvas something of this size covers the least of what is there.
    fn free_place(&self, size: egui::Vec2) -> egui::Pos2 {
        const STEPS: u32 = 8;
        let canvas = egui::vec2(self.canvas[0] as f32, self.canvas[1] as f32);
        let margin = canvas.min_elem() * 0.04;
        let room = (canvas - size - egui::Vec2::splat(2.0 * margin)).max(egui::Vec2::ZERO);
        let there: Vec<egui::Rect> = (self.items.iter())
            .filter(|item| item.on_canvas)
            .map(|item| egui::Rect::from_min_size(item.pos, item.size()))
            .collect();
        let mut best = (f32::MAX, egui::pos2(margin, margin));
        for y in 0..=STEPS {
            for x in 0..=STEPS {
                let at = egui::vec2(x as f32, y as f32) / STEPS as f32 * room;
                let pos = egui::pos2(margin, margin) + at;
                let rect = egui::Rect::from_min_size(pos, size);
                let shared = |other: &egui::Rect| other.intersect(rect);
                let covered = there.iter().map(shared).filter(|r| r.is_positive());
                let covered: f32 = covered.map(|r| r.area()).sum();
                if covered < best.0 {
                    best = (covered, pos);
                }
            }
        }
        best.1
    }

    /// Objects whose middle is outside of the canvas come back onto it.
    fn bring_back_lost(&mut self) {
        let canvas = egui::vec2(self.canvas[0] as f32, self.canvas[1] as f32);
        let canvas = egui::Rect::from_min_size(egui::Pos2::ZERO, canvas);
        for item in self.items.iter_mut().filter(|item| item.on_canvas) {
            let middle = item.middle();
            item.pos += canvas.clamp(middle) - middle;
        }
    }

    fn duplicate(&mut self, id: u64) {
        let Some(item) = self.items.iter().find(|i| i.id == id) else {
            return;
        };
        let mut item = item.clone();
        self.settle();
        item.id = self.next_id;
        item.key = self.next_revision();
        item.texture = None;
        item.pos += egui::vec2(30.0, 30.0);
        self.push(item);
    }

    fn remove(&mut self, id: u64) {
        self.settle();
        self.items.retain(|i| i.id != id);
        if self.active == Some(id) {
            self.active = None;
        }
        self.settle();
        self.message = Some(format!(
            "#{id} removed. {}+Z brings it back.",
            crate::hotkeys::CTRL
        ));
    }

    fn clear(&mut self) {
        self.settle();
        self.items.clear();
        self.active = None;
        self.clearing = false;
        self.settle();
        let key = crate::hotkeys::CTRL;
        self.message = Some(format!("All removed. {key}+Z brings them back."));
    }

    fn active_item(&mut self) -> Option<&mut Item> {
        let id = self.active?;
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// Delete removes the selected object, the arrow keys move it, Ctrl+D doubles it, Ctrl+V
    /// adds a picture, Ctrl+Z and Ctrl+Y go back and forth.
    fn take_keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.text_edit_focused();
        if !typing {
            let press = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
            let both = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
            // The one with Shift first: the other would take it for its own.
            if press(both, egui::Key::Z) || press(egui::Modifiers::COMMAND, egui::Key::Y) {
                self.redo();
            } else if press(egui::Modifiers::COMMAND, egui::Key::Z) {
                self.undo();
            }
            if let Some(id) = self.active {
                if press(egui::Modifiers::NONE, egui::Key::Delete) {
                    self.remove(id);
                } else if press(egui::Modifiers::COMMAND, egui::Key::D) {
                    self.duplicate(id);
                }
            }
            self.move_with_arrows(ctx);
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

    /// One canvas pixel at a time, or ten with Shift. Not while Tab goes through the buttons.
    fn move_with_arrows(&mut self, ctx: &egui::Context) {
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let Some(item) = self.active_item().filter(|item| item.on_canvas) else {
            return;
        };
        for (key, x, y) in [
            (egui::Key::ArrowLeft, -1.0, 0.0),
            (egui::Key::ArrowRight, 1.0, 0.0),
            (egui::Key::ArrowUp, 0.0, -1.0),
            (egui::Key::ArrowDown, 0.0, 1.0),
        ] {
            for (modifiers, step) in [(egui::Modifiers::SHIFT, 10.0), (egui::Modifiers::NONE, 1.0)]
            {
                let count = ctx.input_mut(|i| i.count_and_consume_key(modifiers, key));
                item.pos += egui::vec2(x, y) * step * count as f32;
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
        comic: &Path,
        page: usize,
        page_rect: egui::Rect,
    ) {
        let active = self.active;
        for item in self.items.iter_mut().filter(|i| i.is_on(comic, page)) {
            // The rim is not on the page.
            let rim = item.rim_pixels() as f32 / item.cutout.image.width().max(1) as f32;
            let place = item.area().on_screen(page_rect);
            let texture = item.texture(ctx).id();
            let whole = place.expand(rim * place.width());
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(texture, whole, uv, HIGHLIGHT);
            let width = if active == Some(item.id) { 2.5 } else { 1.0 };
            painter.rect_stroke(
                place,
                2.0,
                egui::Stroke::new(width, egui::Color32::from_rgb(255, 170, 40)),
                egui::StrokeKind::Outside,
            );
        }
    }

    /// Renders the canvas at full resolution.
    pub fn compose(&self) -> RgbaImage {
        self.compose_on(self.background.color())
    }

    fn compose_on(&self, background: image::Rgba<u8>) -> RgbaImage {
        let mut out = RgbaImage::from_pixel(self.canvas[0], self.canvas[1], background);
        for item in self.items.iter().filter(|i| i.on_canvas) {
            let picture = item.rendered();
            let half = egui::vec2(picture.width() as f32, picture.height() as f32) / 2.0;
            let corner = item.middle() - half;
            let (left, top) = (corner.x.round() as i64, corner.y.round() as i64);
            imageops::overlay(&mut out, &picture, left, top);
        }
        out
    }

    /// The composition without the empty canvas around the objects.
    fn trimmed(&self) -> Option<RgbaImage> {
        let all = self.compose_on(image::Rgba([0; 4]));
        let (mut x0, mut y0, mut x1, mut y1) = (all.width(), all.height(), 0, 0);
        for (x, y, _) in all.enumerate_pixels().filter(|(_, _, p)| p.0[3] > 0) {
            (x0, y0) = (x0.min(x), y0.min(y));
            (x1, y1) = (x1.max(x + 1), y1.max(y + 1));
        }
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let whole = self.compose();
        Some(imageops::crop_imm(&whole, x0, y0, x1 - x0, y1 - y0).to_image())
    }

    /// The objects in a square of the size chats use for stickers.
    fn sticker(&self) -> Option<RgbaImage> {
        let picture = self.trimmed()?;
        let (w, h) = (picture.width(), picture.height());
        let scale = STICKER as f32 / w.max(h) as f32;
        let side = |v: u32| ((v as f32 * scale).round() as u32).clamp(1, STICKER);
        let picture = crate::cards::resize(picture, side(w), side(h));
        let mut square = RgbaImage::from_pixel(STICKER, STICKER, self.background.color());
        let left = (STICKER - picture.width()) / 2;
        let top = (STICKER - picture.height()) / 2;
        imageops::overlay(&mut square, &picture, left.into(), top.into());
        Some(square)
    }

    /// Saves a picture of the whole board. `None` is an empty one.
    fn export(&mut self, picture: Option<RgbaImage>, what: &str) {
        let Some(picture) = picture else {
            self.message = Some("There is nothing on the canvas.".into());
            return;
        };
        // Named after the comic if all of it is from one page.
        let mut from = self.items.iter().filter(|i| i.on_canvas);
        let first = from.next().map(|i| i.citation.clone()).unwrap_or_default();
        let name = if !first.is_empty() && from.all(|i| i.citation == first) {
            format!("{first} {what}")
        } else {
            what.to_owned()
        };
        let name = crate::cards::plain_name(&name);
        if let Some(path) = naming::ask(&name, "png", &[("PNG image", &["png"])]) {
            self.message = Some(save(&picture, &path));
            self.written = Some(path);
        }
    }

    fn save_all(&mut self) {
        let Some(dir) = naming::ask_folder() else {
            return;
        };
        let mut failed = 0;
        for item in &self.items {
            let path = naming::free(&dir, &item.title(), "png");
            if item.as_shown().save(&path).is_err() {
                failed += 1;
                continue;
            }
            self.written = Some(path);
        }
        let saved = self.items.len() - failed;
        self.message = Some(match failed {
            0 => format!("Saved {saved} PNGs to {}", dir.display()),
            _ => format!(
                "Saved {saved} PNGs to {}, {failed} could not be saved",
                dir.display()
            ),
        });
    }
}

impl Background {
    fn color(self) -> image::Rgba<u8> {
        match self {
            Self::Transparent => image::Rgba([0, 0, 0, 0]),
            Self::White => image::Rgba([255, 255, 255, 255]),
            Self::Black => image::Rgba([0, 0, 0, 255]),
            Self::Color([r, g, b]) => image::Rgba([r, g, b, 255]),
        }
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

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    fn on(page: usize) -> Spot {
        Spot::shown(Path::new("one.cbz"), "one", page, NormRect::FULL)
    }

    /// A plain picture of this width.
    pub(in crate::cutouts) fn cut(width: u32) -> Cutout {
        Cutout {
            image: RgbaImage::from_pixel(width, 5, image::Rgba([9, 9, 9, 255])),
            rect: NormRect::FULL,
            around: None,
        }
    }

    pub(in crate::cutouts) fn put(
        board: &mut Board,
        page: usize,
        cutout: Cutout,
        replace: Option<u64>,
    ) -> u64 {
        board.put(on(page), Vec::new(), cutout, replace, String::new())
    }

    #[test]
    fn turned_objects_are_saved_turned() {
        let mut board = Board::default();
        let mut cutout = cut(2);
        cutout.image.put_pixel(0, 0, image::Rgba([200, 0, 0, 255]));
        put(&mut board, 0, cutout, None);
        assert_eq!(board.items[0].as_shown().get_pixel(0, 0).0[0], 200);
        board.items[0].flipped = true;
        assert_eq!(board.items[0].as_shown().get_pixel(1, 0).0[0], 200);
    }

    #[test]
    fn an_export_can_end_where_the_objects_end() {
        let mut board = Board::default();
        assert!(board.trimmed().is_none() && board.sticker().is_none());
        put(&mut board, 0, cut(20), None);
        assert_eq!(board.trimmed().unwrap().dimensions(), (20, 5));
        let sticker = board.sticker().unwrap();
        assert_eq!(sticker.dimensions(), (512, 512));
        assert_eq!(sticker.get_pixel(256, 256).0[3], 255);
        assert_eq!(sticker.get_pixel(256, 10).0[3], 0);
    }

    #[test]
    fn further_clicks_go_to_the_selected_object() {
        let mut board = Board::default();
        for page in [3, 3, 5] {
            put(&mut board, page, cut(5), None);
        }
        // The one selected last is on another page.
        assert_eq!(
            board.to_refine(Path::new("one.cbz"), 3).map(|i| i.id),
            Some(2)
        );
        board.active = Some(1);
        assert_eq!(
            board.to_refine(Path::new("one.cbz"), 3).map(|i| i.id),
            Some(1)
        );
        assert!(board.to_refine(Path::new("other.cbz"), 3).is_none());
    }

    #[test]
    fn composition_places_items() {
        let mut board = Board {
            canvas: [100, 80],
            ..Board::default()
        };
        let image = RgbaImage::from_pixel(10, 10, image::Rgba([255, 0, 0, 255]));
        board.put(
            on(0),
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
        let comic = Path::new("one.cbz");
        assert!(board.last_on_page(comic, 0).is_none());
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
        board.put(on(3), Vec::new(), cut(5), None, String::new());
        let id = board.items[0].id;
        board.put(on(3), Vec::new(), cut(9), Some(id), String::new());
        assert_eq!(board.items.len(), 1);
        assert_eq!(board.items[0].cutout.image.width(), 9);
        let comic = Path::new("one.cbz");
        // The same page of another comic is another page.
        assert!(board.last_on_page(Path::new("two.cbz"), 3).is_none());
        assert_eq!(board.last_on_page(comic, 3).map(|i| i.id), Some(id));
    }
}
