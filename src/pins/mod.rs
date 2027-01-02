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

mod board;
mod others;
mod share;
mod spot;
pub use share::Kind;
pub use spot::Spot;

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
    /// Its place on the board, once the reader has moved a card; else the pages give the order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rank: Option<u32>,
}

impl Pin {
    pub fn page(&self) -> usize {
        self.parts.iter().map(|p| p.page).min().unwrap_or(0)
    }

    pub fn note(&self) -> &str {
        &self.note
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
#[derive(Clone, Debug)]
struct Place {
    comic: PathBuf,
    folder: PathBuf,
}

impl Place {
    fn list(&self) -> PathBuf {
        self.folder.join("pins.json")
    }

    /// Which comic the pins are from, so that they can be found without it.
    fn source(&self) -> PathBuf {
        self.folder.join("comic.json")
    }

    fn noted_comic(&self) -> Option<PathBuf> {
        let text = std::fs::read_to_string(self.source()).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Notes the comic, if that is new or its file was moved.
    fn note_comic(&self) {
        if self.noted_comic().as_ref() != Some(&self.comic)
            && let Ok(json) = serde_json::to_string(&self.comic)
        {
            write_file(&self.source(), &json);
        }
    }

    fn picture(&self, id: u64) -> PathBuf {
        self.folder.join(format!("{id}.jpg"))
    }
}

type Picture = (u64, Result<egui::ColorImage, String>);

/// The little window that confirms a new pin and asks for a note.
struct Popup {
    id: u64,
    /// Until when it stays by itself, once it was drawn.
    until: Option<f64>,
}

pub struct Pinboard {
    /// Where the pins of all comics are.
    folder: PathBuf,
    place: Option<Place>,
    /// The pins of all comics, if the board shows them instead.
    others: Option<others::Others>,
    /// What is looked for among them, and whether the comics pinned last come first.
    find: String,
    newest_first: bool,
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
    /// Can be put back, the last one first, until another comic is opened.
    removed: Vec<Pin>,
    /// The order the reader had dragged the cards into, before they were sorted by page.
    unsorted: Vec<(u64, u32)>,
    errands: share::Errands,
    message: Option<String>,
}

impl Default for Pinboard {
    fn default() -> Self {
        Self {
            folder: PathBuf::new(),
            place: None,
            others: None,
            find: String::new(),
            newest_first: false,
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
            removed: Vec::new(),
            unsorted: Vec::new(),
            errands: Default::default(),
            message: None,
        }
    }
}

/// What the reader chose on the board.
pub enum Choice {
    Jump(Pin),
    /// Go to a pin that may be in another comic.
    Open(Spot),
    /// Pin what is on screen behind the board.
    Add,
    Back,
    /// Move the board to a window of its own, or back.
    Switch,

    /// Make a card of a pin.
    Card(Pin),
    /// Add a pin to the collected panels.
    Clip(Pin),
    /// Save every pin as a file of its own.
    SaveEach(Kind),
}

impl Choice {
    /// Whether the reader goes on somewhere else, so that the board makes way.
    pub fn leaves(&self) -> bool {
        !matches!(self, Self::SaveEach(_))
    }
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
        self.others = None;
        self.message = None;
        self.unsorted.clear();
        self.popup = None;
        self.pictures.clear();
        self.asked.clear();
        self.pins.clear();
        self.folder = folder.to_owned();
        self.place = Some(Place {
            comic: comic.to_owned(),
            folder: folder.join(comic_id(comic)),
        });
        self.reload();
        if let Some(place) = self.place.as_ref().filter(|_| !self.pins.is_empty()) {
            place.note_comic();
        }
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

    /// Turns to the pins of all comics, as there are no others while no comic is open.
    pub fn show_all(&mut self) {
        if self.place.is_none() {
            self.folder = AppState::path().with_file_name("pins");
        }
        self.others = Some(others::Others::Wanted);
    }

    /// Puts the board away.
    pub fn close(&mut self) {
        self.keep_note();
        let open = std::mem::take(&mut self.open);
        if !self.outside {
            self.others = None;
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
            self.others = None;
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
        let Some(text) = crate::state::read_text(&place.list()) else {
            return;
        };
        match serde_json::from_str(&text) {
            Ok(pins) => self.pins = pins,
            // Keep what cannot be read instead of writing over it.
            Err(e) => crate::state::keep_damaged(&place.list(), &e.to_string()),
        }
    }

    /// Changes the pins, starting from the file: another paneltrail window may have written to it.
    fn change(&mut self, change: impl FnOnce(&mut Vec<Pin>)) {
        self.reload();
        change(&mut self.pins);
        self.pins
            .sort_by_key(|pin| (pin.rank.unwrap_or(u32::MAX), pin.page(), pin.id));
        let Some(place) = &self.place else { return };
        let _ = std::fs::create_dir_all(&place.folder);
        if let Ok(json) = serde_json::to_string_pretty(&self.pins) {
            write_file(&place.list(), &json);
        }
        place.note_comic();
        if self.others.is_some() {
            self.others = Some(others::Others::Wanted);
        }
    }

    /// Whether the reader has put the cards in an order of their own.
    fn is_sorted_by_hand(&self) -> bool {
        self.pins.iter().any(|pin| pin.rank.is_some())
    }

    fn sort_by_page(&mut self) {
        let ranks = self.pins.iter().filter_map(|pin| Some((pin.id, pin.rank?)));
        self.unsorted = ranks.collect();
        self.change(|pins| pins.iter_mut().for_each(|pin| pin.rank = None));
    }

    /// Takes the sorting back.
    fn unsort(&mut self) {
        let ranks = std::mem::take(&mut self.unsorted);
        self.change(|pins| {
            for pin in pins {
                let rank = ranks.iter().find(|(id, _)| *id == pin.id);
                pin.rank = rank.map(|(_, rank)| *rank);
            }
        });
    }

    /// Puts a card in front of the one at `to`, or at the end.
    fn move_to(&mut self, id: u64, to: usize) {
        self.unsorted.clear();
        self.change(|pins| {
            let Some(from) = pins.iter().position(|pin| pin.id == id) else {
                return;
            };
            let to = if to > from { to - 1 } else { to };
            let pin = pins.remove(from);
            pins.insert(to.min(pins.len()), pin);
            for (rank, pin) in (0..).zip(pins) {
                pin.rank = Some(rank);
            }
        });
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
                rank: None,
            };
            self.change(|pins| pins.push(pin.clone()));
            pin
        });
        self.popup = Some(Popup {
            id: pin.id,
            until: None,
        });
        if let Some(place) = self.place.clone() {
            self.want(ctx, &place, &pin);
        }
    }

    fn remove(&mut self, id: u64) {
        self.keep_note();
        self.removed
            .extend(self.pins.iter().find(|pin| pin.id == id).cloned());
        self.change(|pins| pins.retain(|pin| pin.id != id));
    }

    /// Brings back the pin removed last, unless the same place was pinned again meanwhile.
    fn put_back(&mut self) {
        while let Some(pin) = self.removed.pop() {
            if let Some(there) = self.pins.iter().find(|there| there.shows(&pin.parts)) {
                let (there, bare) = (there.id, there.note.is_empty());
                if bare && !pin.note.is_empty() {
                    self.change(|pins| {
                        if let Some(there) = pins.iter_mut().find(|p| p.id == there) {
                            there.note = pin.note.clone();
                        }
                    });
                    self.forget(&pin);
                    return;
                }
                self.forget(&pin);
                continue;
            }
            self.change(|pins| pins.push(pin));
            return;
        }
    }

    /// The pins removed are gone for good. To be called before the program ends.
    pub fn forget_removed(&mut self) {
        for pin in std::mem::take(&mut self.removed) {
            self.forget(&pin);
        }
    }

    fn forget(&self, pin: &Pin) {
        if let Some(place) = &self.place {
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
    fn want(&mut self, ctx: &egui::Context, place: &Place, pin: &Pin) {
        if !self.asked.insert(pin.id) {
            return;
        }
        let work = self.work.get_or_insert_with(|| {
            let (work, orders) = channel::<(Place, Pin)>();
            let (ready, ctx) = (self.ready.0.clone(), ctx.clone());
            std::thread::spawn(move || {
                for (place, pin) in orders {
                    let picture = crate::loader::guarded(|| stored_picture(&place, &pin));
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
}

/// The picture of a pin from its file; cut out of the comic first if there is no such file.
fn stored_picture(place: &Place, pin: &Pin) -> Result<RgbaImage, String> {
    let file = place.picture(pin.id);
    if let Ok(picture) = image::open(&file) {
        return Ok(picture.into_rgba8());
    }
    let picture = cut(&pages_of(place, pin)?, PICTURE_SIDE);
    let solid = image::DynamicImage::ImageRgba8(picture.clone()).into_rgb8();
    // Without the file it is cut out again next time.
    let _ = crate::jpeg::keep(&solid, &file, 90);
    Ok(picture)
}

/// The pages a pin shows, and what it shows of them.
fn pages_of(place: &Place, pin: &Pin) -> Result<Vec<(RgbaImage, NormRect)>, String> {
    let comic = ComicArchive::open(&place.comic)?;
    let page = |part: &Part| {
        let page = comic.load_page(part.page)?;
        let area = crate::trim::shown(&place.comic, part.page, part.area);
        Ok((page, area))
    };
    pin.parts.iter().map(page).collect()
}

/// Cuts areas out of pages and puts them next to each other, equally tall. The longer side of
/// the picture is `most` pixels at most.
fn cut(pages: &[(RgbaImage, NormRect)], most: f32) -> RgbaImage {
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
    let height = tallest * (most / wide.max(tallest)).min(1.0);
    let height = (height.round() as u32).max(1);
    let pieces: Vec<RgbaImage> = pieces
        .iter()
        .map(|piece| {
            let width = ((shape(piece) * height as f32).round() as u32).max(1);
            let filter = image::imageops::FilterType::CatmullRom;
            crate::scale::resize(piece, width, height, filter)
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
    use super::board::lay_out;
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

        // Several come back one by one, also after the board was closed in between.
        let first = again.pins[0].id;
        again.remove(id);
        again.remove(first);
        again.close();
        again.put_back();
        assert_eq!(again.pins[0].id, first);
        // The same place pinned anew: the old pin only brings its note.
        again.add(&ctx, vec![part(8, 0.0, 0.5)], 1.0);
        again.put_back();
        assert_eq!(again.len(), 2);
        assert_eq!(again.pins[1].note, "the map");
        again.remove(first);
        again.forget_removed();
        again.put_back();
        assert_eq!(again.len(), 1);

        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn pins_that_cannot_be_read_are_not_written_over() {
        let name = format!("paneltrail-pins-damaged-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let ctx = egui::Context::default();
        let mut board = Pinboard::default();
        board.turn_to_at(Path::new("one.cbz"), &folder);
        for page in 0..3 {
            board.add(&ctx, vec![part(page, 0.0, 0.5)], 1.0);
        }
        let list = board.place.as_ref().unwrap().list();
        let mut bytes = std::fs::read(&list).unwrap();
        bytes.push(0xff);
        std::fs::write(&list, &bytes).unwrap();
        let mut again = Pinboard::default();
        again.turn_to_at(Path::new("one.cbz"), &folder);
        again.add(&ctx, vec![part(7, 0.0, 0.5)], 1.0);
        let files = std::fs::read_dir(list.parent().unwrap()).unwrap().flatten();
        let kept = files.filter(|f| f.file_name().to_string_lossy().contains(".damaged-"));
        let kept: Vec<Vec<u8>> = kept.map(|f| std::fs::read(f.path()).unwrap()).collect();
        assert_eq!(kept, [bytes]);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn cards_can_be_put_in_another_order() {
        let folder = std::env::temp_dir().join(format!("paneltrail-order-{}", std::process::id()));
        let ctx = egui::Context::default();
        let mut board = Pinboard::default();
        board.turn_to_at(Path::new("one.cbz"), &folder);
        for page in [1, 2, 3] {
            board.add(&ctx, vec![part(page, 0.0, 0.5)], 1.0);
        }
        let pages = |board: &Pinboard| board.pins.iter().map(Pin::page).collect::<Vec<_>>();
        let id = board.pins[2].id;
        board.move_to(id, 0);
        assert_eq!(pages(&board), [3, 1, 2]);
        board.move_to(id, 2);
        assert_eq!(pages(&board), [1, 3, 2]);
        board.move_to(id, 3);
        assert_eq!(pages(&board), [1, 2, 3]);
        board.move_to(id, 0);
        // A new one goes to the end, and one that was removed back to where it was.
        board.add(&ctx, vec![part(0, 0.0, 0.5)], 1.0);
        assert_eq!(pages(&board), [3, 1, 2, 0]);
        board.remove(id);
        board.put_back();
        assert_eq!(pages(&board), [3, 1, 2, 0]);
        board.sort_by_page();
        assert_eq!(pages(&board), [0, 1, 2, 3]);
        assert!(!board.is_sorted_by_hand());
        board.unsort();
        assert_eq!(pages(&board), [3, 1, 2, 0]);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn rows_fill_the_board() {
        let shapes = [1.0, 0.7, 2.5, 0.65, 1.4, 1.0, 3.2, 0.62, 1.0];
        for width in [300.0, 700.0, 1400.0] {
            let (frames, height) = lay_out(&shapes, width, CAPTION);
            assert_eq!(frames.len(), shapes.len());
            for (i, a) in frames.iter().enumerate() {
                assert!(
                    a.right() <= width && a.bottom() + CAPTION <= height,
                    "{a:?}"
                );
                assert!(frames[..i].iter().all(|b| !b.intersects(*a)));
            }
        }
        assert!(lay_out(&[], 500.0, CAPTION).0.is_empty());
        // In a window with hardly any room the frames are tiny, but never turned inside out.
        let (frames, height) = lay_out(&[1.0, 0.5, 2.0], 0.0, CAPTION);
        assert!(height > 0.0 && frames.iter().all(|f| f.is_positive()));
        // A single pin is not blown up.
        assert_eq!(lay_out(&[1.0], 1400.0, CAPTION).0[0].height(), ROW_HEIGHT);
    }

    #[test]
    fn two_pages_are_joined_at_the_same_height() {
        let page = |w, h, v| RgbaImage::from_pixel(w, h, image::Rgba([v, v, v, 255]));
        let half = NormRect::new(0.0, 0.0, 1.0, 0.5);
        let picture = cut(
            &[(page(1000, 3000, 10), half), (page(500, 1500, 200), half)],
            PICTURE_SIDE,
        );
        assert_eq!(picture.dimensions(), (800, 600));
        assert_eq!(picture.get_pixel(390, 300).0[0], 10);
        assert_eq!(picture.get_pixel(410, 300).0[0], 200);
        // Small pictures are not blown up.
        let corner = NormRect::new(0.9, 0.9, 1.0, 1.0);
        assert_eq!(
            cut(&[(page(100, 100, 1), corner)], PICTURE_SIDE).dimensions(),
            (10, 10)
        );
    }
}
