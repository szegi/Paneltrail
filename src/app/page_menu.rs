//! The menu that a right click on a page opens, and copying or saving a page as a picture.

use super::CbzApp;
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
    /// The same, to be copied.
    copying: Option<Receiver<Result<egui::ColorImage, String>>>,
}

/// What the menu asks for.
#[derive(Clone, Copy)]
enum Choice {
    Key(Action),
    Save,
    Copy,
    Turn,
    Read,
    ShowFile,
    About,
}

impl CbzApp {
    /// The menu for a page, on the page itself or in the bird's-eye view. `asked` is the page
    /// it was just asked for.
    pub(super) fn draw_page_menu(&mut self, response: &egui::Response, asked: Option<usize>) {
        if let Some(page) = asked {
            self.page_menu.page = page;
        }
        let page = self.page_menu.page;
        // What is about the view, not the page, has no place in the bird's-eye view.
        let reading = !self.overview.is_open();
        let key = |name: &str, action| {
            let label = format!("{name} ({})", hotkeys::primary_label(action));
            (label, Choice::Key(action))
        };
        let mut groups = vec![vec![
            ("Copy the page as a picture".to_owned(), Choice::Copy),
            ("Save the page as a picture...".to_owned(), Choice::Save),
        ]];
        let rotate = ("Rotate the page by 90°".to_owned(), Choice::Turn);
        if !reading {
            groups.insert(0, vec![("Read this page".to_owned(), Choice::Read), rotate]);
        } else {
            groups[0].push(key("Make a card...", Action::ToggleCard));
            groups[0].insert(0, key("Pin what is on screen", Action::Pin));
            let turn = format!(
                "Rotate the page by 90° ({})",
                hotkeys::primary_label(Action::TurnPage)
            );
            groups.push(vec![
                key("Fit to width or whole page", Action::ToggleFit),
                (turn, Choice::Turn),
                key("Go to page...", Action::GoToPage),
            ]);
            groups.push(vec![
                key("Full screen", Action::ToggleFullscreen),
                key("Show or hide the toolbar", Action::ToggleHud),
            ]);
            groups.push(vec![
                key("Next comic", Action::NextComic),
                key("Previous comic", Action::PreviousComic),
            ]);
        }
        groups.push(vec![
            ("Show in folder".to_owned(), Choice::ShowFile),
            ("About this comic...".to_owned(), Choice::About),
        ]);
        let mut chosen = None;
        egui::Popup::menu(response)
            .open_memory(asked.map(|_| egui::SetOpenCommand::Bool(true)))
            .at_pointer_fixed()
            .show(|ui| {
                ui.weak(format!("Page {}", page + 1));
                for (at, group) in groups.into_iter().enumerate() {
                    if at > 0 {
                        ui.separator();
                    }
                    for (label, choice) in group {
                        if ui.button(label).clicked() {
                            chosen = Some(choice);
                        }
                    }
                }
            });
        let ctx = &response.ctx;
        match chosen {
            Some(Choice::Key(action)) => self.do_action(ctx, action, Self::now(ctx)),
            Some(Choice::Save) => self.take_page_out(ctx, page),
            Some(Choice::Copy) => self.copy_page(ctx, page),
            Some(Choice::Turn) if reading => self.turn_this_page(page),
            Some(Choice::Turn) => {
                self.turn_this_page(page);
                // The sheet shows pages as they are in the file.
                self.leave_overview(page);
            }
            Some(Choice::Read) => self.leave_overview(page),
            Some(Choice::ShowFile) => {
                if let Some(path) = self.book.path.clone() {
                    self.show_file(&path);
                }
            }
            Some(Choice::About) => {
                if let Some(path) = self.book.path.clone() {
                    let id = crate::identity::comic_id(&path);
                    self.library.tell_about(ctx, id, path);
                }
            }
            None => {}
        }
        self.finish_copy(ctx);
        self.save_page();
    }

    /// Shows a comic's file in its folder.
    pub(super) fn show_file(&mut self, path: &std::path::Path) {
        if let Err(message) = crate::cutouts::show_in_folder(path) {
            self.chrome.notice = Some(message);
        }
    }

    /// Puts a page on the clipboard, as it is in the comic.
    fn copy_page(&mut self, ctx: &egui::Context, page: usize) {
        let Some(path) = self.book.path.clone() else {
            return;
        };
        let ctx = ctx.clone();
        let take = move || {
            crate::loader::guarded(|| {
                let picture = ComicArchive::open(&path)?.page_file(page)?.decode()?;
                Ok(crate::cutouts::to_color_image(&picture.into_rgba8()))
            })
        };
        self.page_menu.copying = Some(patient::ask(take, move || ctx.request_repaint()));
    }

    fn finish_copy(&mut self, ctx: &egui::Context) {
        let Some(answer) = &self.page_menu.copying else {
            return;
        };
        match answer.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(Ok(picture)) => {
                ctx.copy_image(picture);
                self.say_briefly(ctx, "Copied");
            }
            Ok(Err(message)) => self.chrome.notice = Some(message),
            Err(TryRecvError::Disconnected) => {
                self.chrome.notice = Some("The page cannot be read".into());
            }
        }
        self.page_menu.copying = None;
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
            let place = crate::cards::with_ending(place, &[ending, "png", "jpg", "jpeg", "webp"])?;
            // Another ending asks for another kind of picture.
            let asked = image::ImageFormat::from_path(&place).ok();
            if asked != image::guess_format(&bytes).ok() {
                let picture = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
                // JPEG has no transparent parts.
                return image::DynamicImage::ImageRgb8(picture.into_rgb8())
                    .save(&place)
                    .map_err(|e| format!("Could not save {}: {e}", place.display()));
            }
            std::fs::write(&place, bytes)
                .map_err(|e| format!("Could not save {}: {e}", place.display()))
        });
        if let Err(message) = saved {
            self.chrome.notice = Some(message);
        }
    }
}
