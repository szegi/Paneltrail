//! The pins of all comics on one board: finding them and drawing them, comic by comic.

use super::board::{caption_of, lay_out};
use super::{Pin, Pinboard, Place, SHAPES, Spot};
use crate::history::History;
use crate::{cards, identity, patient, streamed};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

/// The pins of one comic.
pub(super) struct Group {
    place: Place,
    id: String,
    name: String,
    /// Its file was found.
    there: bool,
    pins: Vec<Pin>,
}

/// The board of all comics, while it is chosen.
pub(super) enum Others {
    /// Has to be looked up, also again after a pin changed.
    Wanted,
    Looking(Receiver<Vec<Group>>),
    Found(Vec<Group>),
}

/// A comic read before: its id, its file, and whether it was read incognito.
type Known = (String, PathBuf, bool);

impl Pinboard {
    /// Looks for the pins of all comics if the reader wants to see them. That reads many small
    /// files and asks drives that may sleep, so it does not hold up the window.
    pub fn look_for_others(&mut self, ctx: &egui::Context, history: &History) {
        match &self.others {
            Some(Others::Wanted) => {
                let known = history.entries.iter();
                let known: Vec<Known> = known
                    .map(|entry| (entry.id.clone(), entry.path.clone(), entry.hidden))
                    .collect();
                let (folder, ctx) = (self.folder.clone(), ctx.clone());
                let find = move || find(&folder, &known);
                self.others = Some(Others::Looking(patient::ask(find, move || {
                    ctx.request_repaint();
                })));
            }
            Some(Others::Looking(answer)) => match answer.try_recv() {
                Ok(groups) => self.others = Some(Others::Found(groups)),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.others = Some(Others::Found(Vec::new())),
            },
            _ => {}
        }
    }

    /// Draws the pins of all comics. Gives the place the reader wants to go to.
    pub(super) fn draw_others(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        filter: &dyn Fn(&egui::Painter, egui::Rect),
    ) -> Option<Spot> {
        let Some(Others::Found(groups)) = self.others.take_if(|o| matches!(o, Others::Found(_)))
        else {
            ui.weak("Looking for pins...");
            return None;
        };
        if groups.is_empty() {
            let key = crate::hotkeys::primary_label(crate::hotkeys::Action::Pin);
            ui.weak(format!(
                "Nothing is pinned yet. Press {key} while reading to pin the panel or view on \
                 screen."
            ));
        }
        let mut chosen = None;
        for group in &groups {
            ui.horizontal(|ui| {
                ui.strong(&group.name);
                if !group.there {
                    ui.weak("Its file is not there now.");
                }
            });
            let pin = self.draw_group(ui, group, width, filter);
            chosen = chosen.or(pin.map(|pin| Spot {
                comic: group.place.comic.clone(),
                id: group.id.clone(),
                parts: pin.parts.clone(),
            }));
        }
        self.others = Some(Others::Found(groups));
        chosen
    }

    fn draw_group<'a>(
        &mut self,
        ui: &mut egui::Ui,
        group: &'a Group,
        width: f32,
        filter: &dyn Fn(&egui::Painter, egui::Rect),
    ) -> Option<&'a Pin> {
        let shape = |pin: &Pin| pin.shape.clamp(*SHAPES.start(), *SHAPES.end());
        let shapes: Vec<f32> = group.pins.iter().map(shape).collect();
        let (frames, height) = lay_out(&shapes, width);
        let (area, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        let mut chosen = None;
        for (pin, frame) in group.pins.iter().zip(frames) {
            let frame = frame.translate(area.min.to_vec2());
            let whole = frame.union(caption_of(frame));
            if !ui.is_rect_visible(whole) {
                continue;
            }
            self.want_from(ui.ctx(), &group.place, pin);
            self.draw_picture(ui.painter(), pin, frame, filter);
            if group.there {
                let id = ui.scope_id().with(("other_pin", &group.id, pin.id));
                let card = ui
                    .interact(frame, id, egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if card.hovered() {
                    let stroke = egui::Stroke::new(3.0, ui.visuals().selection.bg_fill);
                    let kind = egui::StrokeKind::Outside;
                    ui.painter().rect_stroke(frame, 4.0, stroke, kind);
                }
                if card.clicked() {
                    chosen = Some(pin);
                }
            }
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(caption_of(frame)));
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.strong(pin.title());
            if !pin.note.is_empty() {
                ui.add(egui::Label::new(&pin.note).truncate());
            }
        }
        chosen
    }
}

/// Reads the pins of every comic whose file is known. Those read incognito are not shown.
fn find(folder: &Path, known: &[Known]) -> Vec<Group> {
    let folders = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut groups: Vec<Group> = folders
        .filter_map(|entry| {
            let id = entry.file_name().into_string().ok()?;
            let read = known.iter().find(|(known, ..)| *known == id);
            if read.is_some_and(|(.., hidden)| *hidden) {
                return None;
            }
            let mut place = Place {
                comic: PathBuf::new(),
                folder: entry.path(),
            };
            // One that is damaged is dealt with when its comic is opened.
            let text = std::fs::read_to_string(place.list()).ok()?;
            let pins: Vec<Pin> = serde_json::from_str(&text).ok()?;
            if pins.is_empty() {
                return None;
            }
            // Pins from before the comic was noted beside them have only the history to tell.
            place.comic = place
                .noted_comic()
                .or_else(|| read.map(|(_, path, _)| path.clone()))?;
            let mut there = is_there(&place.comic);
            if !there {
                let read = read.map(|(_, path, _)| path).filter(|path| is_there(path));
                let now = read.cloned();
                let now = now.or_else(|| identity::renamed_to(&place.comic, &id));
                there = now.is_some();
                place.comic = now.unwrap_or(place.comic);
            }
            Some(Group {
                name: cards::comic_name(None, &place.comic),
                place,
                id,
                there,
                pins,
            })
        })
        .collect();
    groups.sort_by(|a, b| natord::compare_ignore_case(&a.name, &b.name));
    groups
}

fn is_there(comic: &Path) -> bool {
    comic.is_file() || streamed::is_streamed(comic)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::NormRect;
    use crate::pins::Part;

    #[test]
    fn pins_of_all_comics_are_found() {
        let name = format!("paneltrail-all-pins-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let ctx = egui::Context::default();
        let pins = folder.join("pins");
        let mut ids = Vec::new();
        for (i, name) in ["b 10.cbz", "b 2.cbz", "secret.cbz", "a.cbz"]
            .iter()
            .enumerate()
        {
            let comic = folder.join(name);
            std::fs::write(&comic, vec![7; 50 + i]).unwrap();
            let mut board = Pinboard::default();
            board.turn_to_at(&comic, &pins);
            let area = NormRect::FULL;
            board.add(&ctx, vec![Part { page: i, area }], 1.0);
            ids.push((identity::comic_id(&comic), comic));
        }
        // This one was pinned by an older version, and its file is gone.
        std::fs::remove_file(pins.join(&ids[3].0).join("comic.json")).unwrap();
        std::fs::remove_file(&ids[3].1).unwrap();
        let known = |(id, path): &(String, PathBuf)| {
            let hidden = path.ends_with("secret.cbz");
            (id.clone(), path.clone(), hidden)
        };
        let known: Vec<Known> = ids[2..].iter().map(known).collect();
        let found = find(&pins, &known);
        let found: Vec<_> = (found.iter())
            .map(|group| (group.name.as_str(), group.there, group.pins[0].page()))
            .collect();
        assert_eq!(
            found,
            [("a", false, 3), ("b 2", true, 1), ("b 10", true, 0)]
        );
        let _ = std::fs::remove_dir_all(folder);
    }
}
