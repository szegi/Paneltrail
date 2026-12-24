//! The menu that a right click on the page opens, and saving a page as a picture.

use super::CbzApp;
use super::canvas::Drawn;
use crate::archive::ComicArchive;
use crate::hotkeys::{self, Action};
use crate::patient;
use std::sync::mpsc::{Receiver, TryRecvError};

/// A picture as it is in the comic, and the ending of its name.
type PictureFile = Result<(Vec<u8>, &'static str), String>;

#[derive(Default)]
pub(super) struct PageMenu {
    /// The page that was clicked.
    page: usize,
    /// The page that is taken out of the comic to be saved.
    saving: Option<(usize, Receiver<PictureFile>)>,
}

impl CbzApp {
    /// The menu for the page under the pointer. `asked` is whether it was just asked for.
    pub(super) fn draw_page_menu(&mut self, response: &egui::Response, asked: bool, drawn: &Drawn) {
        if asked {
            let at = response.interact_pointer_pos();
            let mut pages = drawn.plain.iter().chain(&drawn.turned);
            let clicked = pages.find(|(_, place)| at.is_some_and(|at| place.contains(at)));
            self.page_menu.page = clicked.map_or(self.book.page, |(page, _)| *page);
        }
        let page = self.page_menu.page;
        let keyed = |name: &str, action| format!("{name} ({})", hotkeys::primary_label(action));
        let mut save = false;
        let mut chosen = None;
        egui::Popup::menu(response)
            .open_memory(asked.then_some(egui::SetOpenCommand::Bool(true)))
            .at_pointer_fixed()
            .show(|ui| {
                ui.weak(format!("Page {}", page + 1));
                for (name, action) in [
                    ("Pin what is on screen", Action::Pin),
                    ("Make a card...", Action::ToggleCard),
                ] {
                    if ui.button(keyed(name, action)).clicked() {
                        chosen = Some(action);
                    }
                }
                save = ui
                    .button("Save the page as a picture...")
                    .on_hover_text("As it is in the comic, without translation or effects")
                    .clicked();
                if ui
                    .button(keyed("Turn the page", Action::TurnPage))
                    .clicked()
                {
                    chosen = Some(Action::TurnPage);
                }
                ui.separator();
                if ui
                    .button(keyed("Go to page...", Action::GoToPage))
                    .clicked()
                {
                    chosen = Some(Action::GoToPage);
                }
            });
        if save {
            self.take_page_out(&response.ctx, page);
        }
        match chosen {
            Some(Action::TurnPage) => self.turn_this_page(page),
            Some(action) => self.do_action(&response.ctx, action, Self::now(&response.ctx)),
            None => {}
        }
        self.save_page();
    }

    /// Reads a page from the comic again, in the background: what is shown was made to fit the
    /// window.
    fn take_page_out(&mut self, ctx: &egui::Context, page: usize) {
        let Some(path) = self.book.path.clone() else {
            return;
        };
        let ctx = ctx.clone();
        let take = move || {
            crate::loader::guarded(|| ComicArchive::open(&path)?.page_file(page)?.into_picture())
        };
        let answer = patient::ask(take, move || ctx.request_repaint());
        self.page_menu.saving = Some((page, answer));
    }

    /// Asks where to put the page once it is there.
    fn save_page(&mut self) {
        let Some((page, answer)) = &self.page_menu.saving else {
            return;
        };
        let (page, file) = match answer.try_recv() {
            Ok(file) => (*page, file),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => (*page, Err("The page cannot be read".into())),
        };
        self.page_menu.saving = None;
        let saved = file.and_then(|(bytes, ending)| {
            let comic = self.book.path.as_ref().and_then(|path| path.file_stem());
            let comic = comic.unwrap_or_default().to_string_lossy();
            let place = rfd::FileDialog::new()
                .set_file_name(format!("{comic} - page {}.{ending}", page + 1))
                .add_filter("Picture", &[ending])
                .save_file();
            let Some(place) = place else { return Ok(()) };
            std::fs::write(&place, bytes)
                .map_err(|e| format!("Could not save {}: {e}", place.display()))
        });
        if let Err(message) = saved {
            self.chrome.notice = Some(message);
        }
    }
}
