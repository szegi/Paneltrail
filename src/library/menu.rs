//! The menu on a cover, a folder or a stack: marks its comics as read or unread, shows the file
//! and tells about the comic.

use super::shelf::printable;
use super::{Item, Library, LibrarySettings, Outcome, progress};
use crate::history::History;
use crate::lang::tr;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub(super) const HINT: &str = "Right-click to mark as read or unread, and more";
const ABOUT_UNREAD: &str = "Forgets where you stopped and takes it off the history. \
                            The reading stats stay as they are";
const ABOUT_READ: &str = "As if you had read it to the end. The reading stats stay as they are";

/// Ids of the comics that show as read, and of those of them that were read to the end.
pub(super) fn read_in(history: &History) -> (HashSet<String>, HashSet<String>) {
    let (mut read, mut finished) = (HashSet::new(), HashSet::new());
    for (_, entry) in history.listed() {
        let Some(part) = progress(entry.page, entry.reached, entry.total_pages) else {
            continue;
        };
        read.insert(entry.id.clone());
        if part >= 1.0 {
            finished.insert(entry.id.clone());
        }
    }
    (read, finished)
}

/// Marks many comics at once, so it takes a second click. Says whether it was clicked.
fn marks_all(ui: &mut egui::Ui, name: &str, comics: usize, about: &str) -> bool {
    let mut sure = false;
    ui.add_enabled_ui(comics > 0, |ui| {
        ui.menu_button(tr(name), |ui| {
            let noun = if comics == 1 { "comic" } else { "comics" };
            let yes = ui.button(tr(format!("Yes, {comics} {noun}")));
            sure = yes.on_hover_text(tr(about)).clicked();
            if sure {
                ui.close();
            }
        });
    });
    sure
}

impl Library {
    /// The menu for what lies on the sheet.
    pub(super) fn offer_menu_of(
        &self,
        response: &egui::Response,
        item: &Item,
        settings: &LibrarySettings,
        active: bool,
        outcome: &mut Outcome,
    ) {
        // Tens of thousands of comics may be in a folder: they are gone through only for its menu.
        if !response.secondary_clicked() && !response.context_menu_opened() {
            return;
        }
        let (comics, enter) = match item {
            Item::Folder(folder) => (&folder.comics[..], (Some(folder.path.clone()), None)),
            Item::Stack(stack) => (&stack.comics[..], (None, Some(stack.key.clone()))),
            Item::Comic { index, path, .. } => {
                let comic = (self.comics[*index].id.clone(), path.clone());
                let up_to = self.up_to(*index, settings);
                self.offer_menu(response, &comic, &up_to, active, outcome);
                return;
            }
        };
        if !active {
            return;
        }
        let comics = || comics.iter().map(|&index| &self.comics[index]);
        let read = comics().filter(|c| self.read.contains(&c.id));
        let unfinished = comics().filter(|c| !self.finished.contains(&c.id));
        let go_on = match item {
            Item::Stack(stack) => self.go_on_with(&stack.comics),
            _ => None,
        };
        // A folder is shown itself, a stack by its first comic.
        let first = comics().next().map(|comic| comic.path.clone());
        let place = match (first, &enter.0) {
            (Some(first), Some(folder)) => {
                let mut above = first.ancestors();
                above
                    .find(|path| path.ends_with(folder))
                    .map(Path::to_owned)
            }
            (first, _) => first,
        };
        response.context_menu(|ui| {
            if ui.button(tr("Open")).clicked() {
                outcome.enter = enter;
                ui.close();
            }
            if let Some(comic) = go_on.map(|index| &self.comics[index])
                && ui
                    .button(tr(format!(
                        "Continue: {}",
                        printable(ui.ctx(), &comic.title)
                    )))
                    .clicked()
            {
                outcome.open = Some(comic.path.clone());
                ui.close();
            }
            if let Some(place) = place
                && ui.button(tr("Show in folder")).clicked()
            {
                outcome.show_file = Some(place);
                ui.close();
            }
            ui.separator();
            let count = read.clone().count();
            if marks_all(ui, "Mark all as unread", count, ABOUT_UNREAD) {
                outcome.unread = read.map(|c| c.id.clone()).collect();
                ui.close();
            }
            let count = unfinished.clone().count();
            if marks_all(ui, "Mark all as read", count, ABOUT_READ) {
                outcome.read = unfinished.map(|c| (c.id.clone(), c.path.clone())).collect();
                ui.close();
            }
        });
    }

    /// The menu for one comic, given by its id and file. `up_to` are those of its series up to it
    /// that are not finished.
    pub(super) fn offer_menu(
        &self,
        response: &egui::Response,
        comic: &(String, PathBuf),
        up_to: &[(String, PathBuf)],
        active: bool,
        outcome: &mut Outcome,
    ) {
        if !active {
            return;
        }
        let (id, path) = comic;
        response.context_menu(|ui| {
            let choice = |ui: &mut egui::Ui, enabled: bool, name: &str, about: &str| {
                let button = ui.add_enabled(enabled, egui::Button::new(tr(name)));
                let clicked = button.on_hover_text(tr(about)).clicked();
                if clicked {
                    ui.close();
                }
                clicked
            };
            if choice(ui, true, "Open", "Where you stopped") {
                outcome.open = Some(path.clone());
            }
            let begun = self.read.contains(id);
            if choice(
                ui,
                begun,
                "Read from the first page",
                "Opens it at the start",
            ) {
                outcome.restart = Some(path.clone());
            }
            if choice(ui, begun, "Mark as unread", ABOUT_UNREAD) {
                outcome.unread = vec![id.clone()];
            }
            if choice(ui, !self.finished.contains(id), "Mark as read", ABOUT_READ) {
                outcome.read = vec![comic.clone()];
            }
            // With this one alone there is nothing more to mark than above.
            if up_to.iter().any(|(other, _)| other != id)
                && marks_all(
                    ui,
                    "Mark this and all before as read",
                    up_to.len(),
                    ABOUT_READ,
                )
            {
                outcome.read = up_to.to_vec();
                ui.close();
            }
            if choice(ui, true, "Show in folder", "Shows the file where it lies") {
                outcome.show_file = Some(path.clone());
            }
            if choice(
                ui,
                true,
                "About this comic...",
                "Pages, size and what is written in it",
            ) {
                outcome.details = Some(comic.clone());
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

    /// The height of an entry of a menu.
    const ENTRY: f32 = 22.0;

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
            let area = self.frame(Vec::new()).sheet.unwrap();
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
        // Below those for opening it.
        let entry = cover + egui::vec2(20.0, 14.0 + 2.0 * ENTRY);
        let outcome = window.click(entry, PointerButton::Primary);
        assert_eq!(outcome.unread, [window.library.comics[0].id.clone()]);
        assert_eq!(outcome.open, None);
        window.history.forget_comics(&outcome.unread);
        window.frame(Vec::new());
        assert!(window.library.read.is_empty());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_comic_is_marked_as_read_without_opening_it() {
        let (mut window, folder) = window("read-one", &["Thorgal.cbz"]);
        let cover = window.first();
        window.click(cover, PointerButton::Secondary);
        // Below the entry for marking as unread, which is off for this comic.
        let entry = cover + egui::vec2(20.0, 14.0 + 3.0 * ENTRY);
        let outcome = window.click(entry, PointerButton::Primary);
        assert_eq!(outcome.open, None);
        assert_eq!(outcome.read.len(), 1);
        window.history.mark_read(outcome.read);
        window.frame(Vec::new());
        assert_eq!(window.library.finished.len(), 1);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn a_begun_comic_can_be_read_from_its_first_page() {
        let (mut window, folder) = window("read-again", &["Thorgal.cbz"]);
        read(&mut window, &folder.join("Thorgal.cbz"), 7);
        let cover = window.first();
        window.click(cover, PointerButton::Secondary);
        let entry = cover + egui::vec2(20.0, 14.0 + ENTRY);
        let outcome = window.click(entry, PointerButton::Primary);
        assert_eq!(outcome.restart, Some(folder.join("Thorgal.cbz")));
        assert_eq!(outcome.open, None);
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
        // Below those for opening it, going on with it and its folder, and the line under them.
        let entry = cover + egui::vec2(20.0, 24.0 + 3.0 * ENTRY);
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
