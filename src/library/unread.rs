//! The menu on a cover, a folder or a stack that marks its comics as unread.

use super::{Item, Library, Outcome, progress};
use crate::history::History;
use std::collections::HashSet;

pub(super) const HINT: &str = "Right-click to mark as unread";
const ABOUT: &str = "Forgets where you stopped and takes it off the history. \
                     The reading stats stay as they are";

/// Ids of the comics that show as read.
pub(super) fn read_in(history: &History) -> HashSet<String> {
    let entries = history.listed().map(|(_, entry)| entry);
    entries
        .filter(|e| progress(e.page, e.reached, e.total_pages).is_some())
        .map(|e| e.id.clone())
        .collect()
}

impl Library {
    /// The menu for what lies on the sheet.
    pub(super) fn offer_unread_of(
        &self,
        response: &egui::Response,
        item: &Item,
        active: bool,
        outcome: &mut Outcome,
    ) {
        // Tens of thousands of comics may be in a folder: they are gone through only for its menu.
        if !response.secondary_clicked() && !response.context_menu_opened() {
            return;
        }
        let comics = match item {
            Item::Folder(folder) => &folder.comics[..],
            Item::Stack(stack) => &stack.comics[..],
            Item::Comic { index, .. } => std::slice::from_ref(index),
        };
        let ids = comics.iter().map(|&index| self.comics[index].id.clone());
        let read: Vec<String> = ids.filter(|id| self.read.contains(id)).collect();
        if matches!(item, Item::Comic { .. }) {
            self.offer_unread(response, &read, active, outcome);
            return;
        }
        if !active {
            return;
        }
        response.context_menu(|ui| {
            ui.add_enabled_ui(!read.is_empty(), |ui| {
                // Many places are lost at once, so it takes a second click.
                ui.menu_button("Mark all as unread", |ui| {
                    let noun = if read.len() == 1 { "comic" } else { "comics" };
                    let sure = ui.button(format!("Yes, {} {noun}", read.len()));
                    if sure.on_hover_text(ABOUT).clicked() {
                        outcome.unread.clone_from(&read);
                        ui.close();
                    }
                });
            });
        });
    }

    /// The menu for one comic, whose id is in `read` if it was read.
    pub(super) fn offer_unread(
        &self,
        response: &egui::Response,
        read: &[String],
        active: bool,
        outcome: &mut Outcome,
    ) {
        if !active {
            return;
        }
        response.context_menu(|ui| {
            let mark = ui.add_enabled(!read.is_empty(), egui::Button::new("Mark as unread"));
            if mark.on_hover_text(ABOUT).clicked() {
                outcome.unread = read.to_vec();
                ui.close();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Library, LibrarySettings, Outcome, scan};
    use crate::history::History;
    use egui::{Event, Modifiers, PointerButton, Pos2, pos2};
    use std::path::{Path, PathBuf};

    /// A library window with a mouse.
    struct Window {
        ctx: egui::Context,
        library: Library,
        settings: LibrarySettings,
        history: History,
        time: f64,
    }

    impl Window {
        fn frame(&mut self, events: Vec<Event>) -> Outcome {
            self.time += 0.1;
            let input = egui::RawInput {
                events,
                time: Some(self.time),
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    egui::vec2(1200.0, 800.0),
                )),
                ..Default::default()
            };
            let mut outcome = Outcome::default();
            let ctx = self.ctx.clone();
            let mut output = ctx.run_ui(input, |ui| {
                let (settings, history) = (&mut self.settings, &self.history);
                let library = &mut self.library;
                outcome = library.show(ui, settings, history, true, false, false);
            });
            // Nothing paints here, which egui checks in debug builds.
            output.textures_delta.clear();
            outcome
        }

        fn click(&mut self, pos: Pos2, button: PointerButton) -> Outcome {
            self.frame(vec![Event::PointerMoved(pos)]);
            let press = |pressed| Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(vec![press(true)]);
            let outcome = self.frame(vec![press(false)]);
            // Menus take a frame to find their place.
            self.frame(Vec::new());
            outcome
        }

        /// The middle of the first thing on the sheet.
        fn first(&mut self) -> Pos2 {
            self.frame(Vec::new());
            let area = self.frame(Vec::new()).area.unwrap();
            let sheet = super::super::Sheet::new(area.width(), self.settings.height);
            area.min + sheet.place(0).center().to_vec2()
        }
    }

    fn window(name: &str, files: &[&str]) -> (Window, PathBuf) {
        let folder = std::env::temp_dir().join(format!("paneltrail-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for file in files {
            std::fs::write(folder.join(file), file).unwrap();
        }
        let library = Library {
            comics: scan(std::slice::from_ref(&folder)).unwrap().comics,
            folders: vec![folder.clone()],
            ..Library::default()
        };
        let settings = LibrarySettings {
            folders: vec![folder.clone()],
            ..LibrarySettings::default()
        };
        let window = Window {
            ctx: egui::Context::default(),
            library,
            settings,
            history: History::default(),
            time: 0.0,
        };
        (window, folder)
    }

    fn read(window: &mut Window, comic: &Path, page: usize) {
        window.history.visit(comic, page, 20, false);
    }

    #[test]
    fn a_read_comic_is_marked_as_unread_from_its_cover() {
        let (mut window, folder) = window("unread-one", &["Thorgal.cbz"]);
        read(&mut window, &folder.join("Thorgal.cbz"), 7);
        let cover = window.first();
        window.click(cover, PointerButton::Secondary);
        assert!(egui::Popup::is_any_open(&window.ctx));
        let entry = cover + egui::vec2(20.0, 14.0);
        let outcome = window.click(entry, PointerButton::Primary);
        assert_eq!(outcome.unread, [window.library.comics[0].id.clone()]);
        assert_eq!(outcome.open, None);
        window.history.forget_comics(&outcome.unread);
        window.frame(Vec::new());
        assert!(window.library.read.is_empty());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_click_beside_the_menu_only_closes_it() {
        let (mut window, folder) = window("unread-beside", &["Thorgal.cbz"]);
        read(&mut window, &folder.join("Thorgal.cbz"), 7);
        let cover = window.first();
        window.click(cover, PointerButton::Secondary);
        let beside = cover - egui::vec2(20.0, 20.0);
        let outcome = window.click(beside, PointerButton::Primary);
        assert_eq!((outcome.open, outcome.unread.len()), (None, 0));
        assert!(!egui::Popup::is_any_open(&window.ctx));
        let outcome = window.click(beside, PointerButton::Primary);
        assert!(outcome.open.is_some());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_stack_asks_first_and_counts_only_what_was_read() {
        let files = ["Saga 1.cbz", "Saga 2.cbz", "Saga 3.cbz"];
        let (mut window, folder) = window("unread-stack", &files);
        read(&mut window, &folder.join(files[0]), 19);
        read(&mut window, &folder.join(files[2]), 4);
        let cover = window.first();
        window.click(cover, PointerButton::Secondary);
        let entry = cover + egui::vec2(20.0, 14.0);
        let outcome = window.click(entry, PointerButton::Primary);
        assert!(outcome.unread.is_empty(), "not before it is confirmed");
        // The second menu opens to the right of the first.
        let mut marked = Vec::new();
        for right in (100..260).step_by(20) {
            let sure = pos2(cover.x + right as f32, entry.y);
            let outcome = window.click(sure, PointerButton::Primary);
            if !outcome.unread.is_empty() {
                marked = outcome.unread;
                break;
            }
        }
        assert_eq!(marked.len(), 2);
        let _ = std::fs::remove_dir_all(folder);
    }
}
