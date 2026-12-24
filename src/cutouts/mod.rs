//! The cut-outs board: objects extracted from the comic and pasted pictures, shown in their
//! own window where they can be arranged on a canvas, exported, copied or sent to an image editor.

use crate::dragout;
use crate::extract::{Cutout, Prompt};
use crate::geometry::NormRect;
use crate::pins::Spot;
use image::RgbaImage;
use image::imageops::{self, FilterType};
use std::path::{Path, PathBuf};

mod canvas;
mod window;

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
    /// Where to find it again; `None` for a pasted picture.
    source: Option<Spot>,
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
                let smaller = crate::scale::resize(&image, width, height, FilterType::Triangle);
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

    fn is_on(&self, comic: &Path, page: usize) -> bool {
        self.page == Some(page) && self.source.as_ref().is_some_and(|s| s.comic == comic)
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
        let mut image = crate::scale::resize(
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
            go_to: None,
            for_card: None,
            card_open: false,
            dragged_from: None,
        }
    }
}

impl Board {
    pub fn last_on_page(&self, comic: &Path, page: usize) -> Option<&Item> {
        self.items.iter().rev().find(|i| i.is_on(comic, page))
    }

    /// Adds a new cut-out, or replaces `replace` (refined with more clicks).
    pub fn put(
        &mut self,
        source: Spot,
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
        self.add(Some(source), prompts, cutout, citation);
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
        source: Option<Spot>,
        prompts: Vec<Prompt>,
        cutout: Cutout,
        citation: String,
    ) -> u64 {
        let offset = 40.0 * (self.items.len() % 8) as f32;
        let scale = self.fit_scale(&cutout.image);
        let item = Item {
            id: self.next_id,
            page: source.as_ref().map(Spot::page),
            source,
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
        comic: &Path,
        page: usize,
        page_rect: egui::Rect,
    ) {
        for item in self.items.iter_mut().filter(|i| i.is_on(comic, page)) {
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

/// Shows a file in the folder it lies in. On Linux the folder opens without choosing the file.
pub fn show_in_folder(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer reads the quotes itself, only around the path.
        let choose = format!("/select,\"{}\"", path.display());
        std::process::Command::new("explorer")
            .raw_arg(choose)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not show {}: {e}", path.display()))
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not show {}: {e}", path.display()))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    open_path(path.parent().unwrap_or(path))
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
mod tests {
    use super::*;

    fn on(page: usize) -> Spot {
        Spot::shown(Path::new("one.cbz"), "one", page, NormRect::FULL)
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
