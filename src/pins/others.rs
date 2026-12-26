//! The pins of all comics on one board: finding them and drawing them, comic by comic.

use super::board::{Filter, Wish};
use super::{Pin, Pinboard, Place, Spot};
use crate::history::History;
use crate::lang::tr;
use crate::library::fold;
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

    /// A field that looks through the notes and the names, and the order of the comics.
    pub(super) fn draw_search(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let field = egui::TextEdit::singleline(&mut self.find)
                .hint_text(tr("Find in notes and names"))
                .desired_width(240.0);
            ui.add(field);
            if !self.find.is_empty() && ui.button(tr("Clear")).clicked() {
                self.find.clear();
            }
            ui.checkbox(&mut self.newest_first, tr("Newest first"))
                .on_hover_text(tr(
                    "The comics with the latest pins at the top, and those pins first",
                ));
        });
        ui.add_space(4.0);
    }

    /// Draws the pins of all comics. Gives the place the reader wants to go to.
    pub(super) fn draw_others(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        filter: Filter<'_>,
    ) -> Option<Spot> {
        let Some(Others::Found(groups)) = self.others.take_if(|o| matches!(o, Others::Found(_)))
        else {
            ui.weak(tr("Looking for pins..."));
            return None;
        };
        if groups.is_empty() {
            let key = crate::hotkeys::primary_label(crate::hotkeys::Action::Pin);
            ui.weak(tr(format!(
                "Nothing is pinned yet. Press {key} while reading to pin the panel or view on \
                 screen."
            )));
        }
        let shown = chosen_of(&groups, &self.find, self.newest_first);
        if shown.is_empty() && !groups.is_empty() {
            ui.weak(tr("No pin has that in its note, and no comic in its name."));
        }
        let mut chosen = None;
        for (group, pins) in shown {
            ui.horizontal(|ui| {
                crate::theme::strong(ui, &group.name);
                if !group.there {
                    ui.weak(tr("Its file is not there now."));
                }
            });
            let pins: Vec<Pin> = pins.into_iter().cloned().collect();
            let asked = ui.push_id(&group.id, |ui| {
                self.draw_cards(ui, width, &group.place, &pins, false, filter)
            });
            match asked.inner {
                Some((pin, Wish::Go)) if group.there => {
                    chosen = Some(Spot {
                        comic: group.place.comic.clone(),
                        id: group.id.clone(),
                        parts: pin.parts,
                    });
                }
                Some((_, Wish::Go)) => {
                    let message = "This comic is not where it was. Open it once, and its pins \
                                   will find it again.";
                    self.message = Some(message.into());
                }
                Some((pin, wish)) => self.run_errand(ui.ctx(), &group.place, pin, wish),
                None => {}
            }
        }
        self.others = Some(Others::Found(groups));
        chosen
    }

    /// The pins that are drawn now, comic by comic.
    pub(super) fn shown_of_others(&self) -> Vec<(String, Place, Vec<Pin>)> {
        let Some(Others::Found(groups)) = &self.others else {
            return Vec::new();
        };
        let shown = chosen_of(groups, &self.find, self.newest_first);
        let whole = |(group, pins): (&Group, Vec<&Pin>)| {
            let pins = pins.into_iter().cloned().collect();
            (group.name.clone(), group.place.clone(), pins)
        };
        shown.into_iter().map(whole).collect()
    }
}

/// The comics with the pins to show: those whose note has the words, or all of a comic whose
/// name has them.
fn chosen_of<'a>(
    groups: &'a [Group],
    find: &str,
    newest_first: bool,
) -> Vec<(&'a Group, Vec<&'a Pin>)> {
    let words = fold(find);
    let has = |text: &str| words.is_empty() || fold(text).contains(&words);
    let mut shown: Vec<_> = (groups.iter())
        .map(|group| {
            let whole = has(&group.name);
            let pins = group.pins.iter().filter(|pin| whole || has(&pin.note));
            (group, pins.collect::<Vec<_>>())
        })
        .filter(|(_, pins)| !pins.is_empty())
        .collect();
    if newest_first {
        // A pin is numbered by the time at which it was made.
        for (_, pins) in &mut shown {
            pins.sort_by_key(|pin| std::cmp::Reverse(pin.id));
        }
        shown.sort_by_key(|(_, pins)| std::cmp::Reverse(pins[0].id));
    }
    shown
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
    fn pins_are_found_by_their_notes_and_the_newest_comics_lead() {
        let pin = |id: u64, note: &str| Pin {
            id,
            parts: vec![Part {
                page: 0,
                area: NormRect::FULL,
            }],
            shape: 1.0,
            rank: None,
            note: note.into(),
        };
        let group = |name: &str, pins: Vec<Pin>| Group {
            place: Place {
                comic: PathBuf::new(),
                folder: PathBuf::new(),
            },
            id: name.into(),
            name: name.into(),
            there: true,
            pins,
        };
        let groups = [
            group("Asterix", vec![pin(5, "Zażółć"), pin(9, "")]),
            group("Thorgal", vec![pin(7, "a fight"), pin(12, "")]),
        ];
        let ids = |find: &str, newest: bool| -> Vec<u64> {
            let shown = chosen_of(&groups, find, newest);
            let pins = shown.into_iter().flat_map(|(_, pins)| pins);
            pins.map(|pin| pin.id).collect()
        };
        assert_eq!(ids("", false), [5, 9, 7, 12]);
        assert_eq!(ids("", true), [12, 7, 9, 5]);
        assert_eq!(ids("zazolc", false), [5]);
        assert_eq!(ids("thorgal", false), [7, 12]);
        assert!(ids("nothing", false).is_empty());
    }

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
