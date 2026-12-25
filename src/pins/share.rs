//! Taking pins out of the board: a picture to copy or save, cut from the page in its full size,
//! and all pins on one picture. Reading comics takes a moment, so this happens in the background.

use super::board::lay_out;
use super::{CAPTION, Pin, Place, SHAPES, cut, pages_of, stored_picture};
use crate::cards::{self, CardSettings, Letters, Line, Origin, draw_text, paint};
use crate::naming;
use image::RgbaImage;
use image::imageops;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

/// The picture of all pins is this many times as large as the board.
const POSTER_SCALE: f32 = 2.0;
/// Width of that picture before it is enlarged.
const POSTER_WIDTH: f32 = 1200.0;
const HEADING: f32 = 44.0;
/// Pins copied or saved are not larger than this.
const MOST_SIDE: f32 = 6000.0;
/// A note on that picture has no more rows than this.
const NOTE_ROWS: usize = 6;

/// What pins are saved as, one file for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Card,
    Picture,
}

pub(super) enum Done {
    Copied(RgbaImage),
    Saved(PathBuf),
    /// So many files in a folder.
    SavedAll(usize, PathBuf),
    Failed(String),
}

pub(super) struct Errands {
    channel: (Sender<Done>, Receiver<Done>),
    /// On their way.
    pub(super) running: usize,
    /// The file saved last.
    pub(super) written: Option<PathBuf>,
}

impl Default for Errands {
    fn default() -> Self {
        Self {
            channel: channel(),
            running: 0,
            written: None,
        }
    }
}

impl Errands {
    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Done + Send + 'static) {
        self.running += 1;
        let (tx, ctx) = (self.channel.0.clone(), ctx.clone());
        std::thread::spawn(move || {
            let done = crate::loader::guarded(|| Ok(work()));
            let _ = tx.send(done.unwrap_or_else(Done::Failed));
            ctx.request_repaint();
        });
    }

    pub(super) fn next(&mut self) -> Option<Done> {
        let done = self.channel.1.try_recv().ok()?;
        self.running = self.running.saturating_sub(1);
        Some(done)
    }

    pub(super) fn copy(&mut self, ctx: &egui::Context, place: Place, pin: Pin) {
        self.start(ctx, move || match full_picture(&place, &pin) {
            Ok(picture) => Done::Copied(picture),
            Err(message) => Done::Failed(message),
        });
    }

    pub(super) fn save(&mut self, ctx: &egui::Context, place: Place, pin: Pin, path: PathBuf) {
        self.start(ctx, move || {
            let saved =
                full_picture(&place, &pin).and_then(|picture| cards::write_card(&picture, &path));
            finished(saved, path)
        });
    }

    /// Saves each pin as a file. Their names keep the order of the board.
    pub(super) fn save_each(
        &mut self,
        ctx: &egui::Context,
        place: Place,
        pins: Vec<Pin>,
        kind: Kind,
        cards: &CardSettings,
        folder: PathBuf,
    ) {
        let comic = cards::comic_name(None, &place.comic);
        let cards = cards.clone();
        let named: Vec<_> = pins
            .into_iter()
            .enumerate()
            .map(|(i, pin)| {
                let name = format!("{comic} {:03} p{:03} {}", i + 1, pin.page() + 1, pin.note);
                let origin = Origin::new(comic.clone(), pin.page(), pin.note.clone());
                // The text needs the fonts of the window.
                let line = (kind == Kind::Card).then(|| cards.draw_caption(ctx, &origin));
                (cards::plain_name(&name), line.flatten(), pin)
            })
            .collect();
        self.start(ctx, move || {
            let mut saved = 0;
            for (name, line, pin) in &named {
                let result = full_picture(&place, pin).and_then(|picture| {
                    let picture = match kind {
                        Kind::Card => cards::plain_card(&picture, line.as_ref(), &cards),
                        Kind::Picture => picture,
                    };
                    cards::write_card(&picture, &naming::free(&folder, name, "png"))
                });
                if let Err(e) = result {
                    let count = named.len();
                    return Done::Failed(format!("{saved} of {count} saved, then: {e}"));
                }
                saved += 1;
            }
            Done::SavedAll(saved, folder)
        });
    }

    /// Puts pins on one picture. `groups` are comics with their pins.
    pub(super) fn save_poster(
        &mut self,
        ctx: &egui::Context,
        groups: Vec<(String, Place, Vec<Pin>)>,
        path: PathBuf,
    ) {
        // Its text needs the fonts of the window.
        let groups = groups
            .into_iter()
            .map(|(name, place, pins)| Group::new(ctx, &name, place, pins))
            .collect::<Vec<_>>();
        self.start(ctx, move || {
            let saved = cards::write_card(&poster(&groups), &path);
            finished(saved, path)
        });
    }
}

fn finished(saved: Result<(), String>, path: PathBuf) -> Done {
    match saved {
        Ok(()) => Done::Saved(path),
        Err(e) => Done::Failed(format!("Could not save {}: {e}", path.display())),
    }
}

/// What a pin shows as large as it is in the comic. If the comic is gone, the picture on the
/// board has to do.
fn full_picture(place: &Place, pin: &Pin) -> Result<RgbaImage, String> {
    match pages_of(place, pin) {
        Ok(pages) => Ok(cut(&pages, MOST_SIDE)),
        Err(message) => stored_picture(place, pin).map_err(|_| message),
    }
}

/// The pins of one comic on the poster.
struct Group {
    place: Place,
    heading: Option<Line>,
    pins: Vec<(Pin, egui::Rect, [Option<Line>; 2])>,
    height: f32,
}

impl Group {
    fn new(ctx: &egui::Context, name: &str, place: Place, pins: Vec<Pin>) -> Self {
        let text = |text: &str, size: f32, widest: f32, rows: usize| {
            let letters = Letters {
                font: egui::FontFamily::Proportional,
                size: size * POSTER_SCALE,
                widest: widest * POSTER_SCALE,
                rows,
                align: egui::Align::Min,
            };
            draw_text(ctx, text, &letters)
        };
        let shape = |pin: &Pin| pin.shape.clamp(*SHAPES.start(), *SHAPES.end());
        let shapes: Vec<f32> = pins.iter().map(shape).collect();
        // How wide the pictures are does not depend on the room under them.
        let (frames, _) = lay_out(&shapes, POSTER_WIDTH, CAPTION);
        let lines: Vec<_> = pins
            .iter()
            .zip(&frames)
            .map(|(pin, frame)| {
                [
                    text(&pin.title(), 15.0, frame.width(), 1),
                    text(&pin.note, 14.0, frame.width(), NOTE_ROWS),
                ]
            })
            .collect();
        let notes = lines.iter().filter_map(|[_, note]| note.as_ref());
        let tallest = notes.map(|note| note.height).max().unwrap_or(0) as f32;
        let caption = CAPTION.max(CAPTION * 0.45 + 8.0 + tallest / POSTER_SCALE);
        let (frames, height) = lay_out(&shapes, POSTER_WIDTH, caption);
        let pins = pins.into_iter().zip(frames).zip(lines);
        Self {
            heading: text(name, 22.0, POSTER_WIDTH - 20.0, 1),
            pins: pins
                .map(|((pin, frame), lines)| (pin, frame, lines))
                .collect(),
            place,
            height,
        }
    }
}

fn poster(groups: &[Group]) -> RgbaImage {
    let px = |v: f32| (v * POSTER_SCALE).round() as i64;
    let height: f32 = groups.iter().map(|g| g.height + HEADING).sum();
    let size = (px(POSTER_WIDTH) as u32, px(height + 10.0) as u32);
    let mut poster = RgbaImage::from_pixel(size.0, size.1, image::Rgba([28, 28, 30, 255]));
    let mut top = 0.0;
    for group in groups {
        if let Some(heading) = &group.heading {
            paint(&mut poster, heading, px(6.0), px(top + 12.0), [255; 3], 1.0);
        }
        top += HEADING;
        for (pin, frame, lines) in &group.pins {
            let frame = frame.translate(egui::vec2(0.0, top));
            if let Ok(picture) = stored_picture(&group.place, pin) {
                let (w, h) = (picture.width() as f32, picture.height() as f32);
                let scale = (frame.width() / w).min(frame.height() / h) * POSTER_SCALE;
                let side = |v: f32| ((v * scale).round() as u32).max(1);
                let picture = cards::resize(picture, side(w), side(h));
                let middle = frame.center();
                let left = px(middle.x) - i64::from(picture.width()) / 2;
                let up = px(middle.y) - i64::from(picture.height()) / 2;
                imageops::overlay(&mut poster, &picture, left, up);
            }
            let [title, note] = lines;
            let under = frame.bottom() + 5.0;
            if let Some(title) = title {
                paint(
                    &mut poster,
                    title,
                    px(frame.left()),
                    px(under),
                    [255; 3],
                    0.95,
                );
            }
            if let Some(note) = note {
                let down = px(under + CAPTION * 0.45);
                paint(&mut poster, note, px(frame.left()), down, [205; 3], 1.0);
            }
        }
        top += group.height;
    }
    poster
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::NormRect;
    use crate::pins::Part;

    #[test]
    fn a_poster_has_room_for_all_pins() {
        let folder = std::env::temp_dir().join(format!("paneltrail-poster-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let place = Place {
            comic: PathBuf::from("gone.cbz"),
            folder: folder.clone(),
        };
        let pin = |id: u64| Pin {
            id,
            parts: vec![Part {
                page: 0,
                area: NormRect::FULL,
            }],
            note: "a note".into(),
            shape: 1.0,
            rank: None,
        };
        let red = image::RgbImage::from_pixel(300, 300, image::Rgb([220, 20, 20]));
        red.save(place.picture(1)).unwrap();
        let ctx = egui::Context::default();
        let mut groups = Vec::new();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            // The picture of the second one is missing.
            let pins = vec![pin(1), pin(2)];
            groups = vec![Group::new(ui.ctx(), "Comic", place.clone(), pins)];
        });
        // Nothing paints here, which egui checks in debug builds.
        output.textures_delta.clear();
        let poster = poster(&groups);
        assert_eq!(poster.width(), 2400);
        let at = |frame: egui::Rect| {
            let middle = (frame.center() + egui::vec2(0.0, HEADING)) * POSTER_SCALE;
            poster.get_pixel(middle.x as u32, middle.y as u32).0
        };
        assert!(at(groups[0].pins[0].1)[0] > 200);
        assert!(at(groups[0].pins[1].1)[0] < 50);
        let lower = |note: &str| {
            let mut pin = pin(1);
            pin.note = note.into();
            let mut height = 0.0;
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                height = Group::new(ui.ctx(), "Comic", place.clone(), vec![pin.clone()]).height;
            });
            output.textures_delta.clear();
            height
        };
        assert!(lower(&"a long note ".repeat(20)) > lower("short") + 30.0);
        // A comic that is gone still gives the picture that was kept.
        assert_eq!(full_picture(&place, &pin(1)).unwrap().width(), 300);
        assert!(full_picture(&place, &pin(2)).is_err());
        let _ = std::fs::remove_dir_all(folder);
    }
}
