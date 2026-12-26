//! The menu that a right click on a page opens, and copying or saving a page as a picture.

use super::CbzApp;
use crate::archive::ComicArchive;
use crate::geometry::NormRect;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::patient;
use std::sync::mpsc::{Receiver, TryRecvError};

/// A picture as it is in the comic, and the ending of its name.
type PictureFile = Result<(Vec<u8>, &'static str), String>;

#[derive(Default)]
pub(super) struct PageMenu {
    /// The page that was clicked.
    page: usize,
    /// Where on that page, from 0 to 1, while the menu is open. A turned page has none.
    pub(super) spot: Option<(f32, f32)>,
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
    CopyPanel,
    PinPanel,
    PinPage,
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
        let own_window = response.ctx.viewport_id() != egui::ViewportId::ROOT;
        let reading = !self.overview.is_open() && !own_window;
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
            let pin = ("Pin this page".to_owned(), Choice::PinPage);
            groups.insert(
                0,
                vec![("Read this page".to_owned(), Choice::Read), pin, rotate],
            );
        } else {
            groups[0].push(key("Make a card...", Action::ToggleCard));
            if self.page_menu.spot.is_some() {
                groups[0].insert(0, ("Copy this panel".to_owned(), Choice::CopyPanel));
            }
            groups[0].insert(0, key("Pin what is on screen", Action::Pin));
            if self.page_menu.spot.is_some() {
                groups[0].insert(0, ("Pin this panel".to_owned(), Choice::PinPanel));
            }
            let turn = format!(
                "Rotate the page by 90° ({})",
                hotkeys::primary_label(Action::TurnPage)
            );
            if self.guide.on || self.covering() {
                groups.insert(0, vec![key("Back one panel", Action::PrevPage)]);
            }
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
        let panel = self.clicked_panel();
        let mut chosen = None;
        let menu = egui::Popup::menu(response)
            .open_memory(asked.map(|_| egui::SetOpenCommand::Bool(true)))
            .at_pointer_fixed()
            .show(|ui| {
                ui.weak(tr(format!("Page {}", page + 1)));
                for (at, group) in groups.into_iter().enumerate() {
                    if at > 0 {
                        ui.separator();
                    }
                    for (label, choice) in group {
                        let of_panel = matches!(choice, Choice::PinPanel | Choice::CopyPanel);
                        let button = egui::Button::new(tr(label));
                        if ui
                            .add_enabled(!of_panel || panel.is_some(), button)
                            .clicked()
                        {
                            chosen = Some(choice);
                        }
                    }
                }
            });
        if menu.is_none() || chosen.is_some() {
            self.page_menu.spot = None;
        }
        let ctx = &response.ctx;
        match chosen {
            Some(Choice::Key(action)) => self.do_action(ctx, action, Self::now(ctx)),
            Some(Choice::Save) => self.take_page_out(ctx, page),
            Some(Choice::Copy) => self.copy_page(ctx, page, None),
            Some(Choice::CopyPanel) => self.copy_page(ctx, page, panel),
            Some(Choice::PinPanel) => {
                let area = panel.unwrap_or(NormRect::FULL);
                self.pin_part(ctx, page, area);
            }
            Some(Choice::PinPage) => self.pin_part(ctx, page, NormRect::FULL),
            Some(Choice::Turn) if reading => self.turn_this_page(page),
            Some(Choice::Turn) => {
                self.turn_this_page(page);
                // The sheet shows pages as they are in the file.
                self.turn_to_page(page);
            }
            Some(Choice::Read) => {
                self.library.close();
                self.turn_to_page(page);
            }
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
        self.save_page(ctx);
    }

    /// The panel that was clicked, as it is in the file, unless it is the whole page. Its page
    /// may still be looked through.
    fn clicked_panel(&self) -> Option<NormRect> {
        let (x, y) = self.page_menu.spot?;
        let page = self.page_menu.page;
        let panels = &self.comic.analysis.panels;
        let panels = panels.get(&(page, self.settings.detector))?.as_ref().ok()?;
        let panel = crate::cards::Pick::at(&[], panels, x, y).rect();
        let comic = self.book.path.as_ref()?;
        (panel.area() < 0.9).then(|| crate::trim::in_file(comic, page, panel))
    }

    /// Shows a comic's file in its folder.
    pub(super) fn show_file(&mut self, path: &std::path::Path) {
        if let Err(message) = crate::naming::show_in_folder(path) {
            self.chrome.notice = Some(message);
        }
    }

    /// Puts a page or a part of it on the clipboard, in the size it has in the comic.
    fn copy_page(&mut self, ctx: &egui::Context, page: usize, part: Option<NormRect>) {
        let Some(path) = self.book.path.clone() else {
            return;
        };
        let (ctx, quarters) = (ctx.clone(), self.quarters(page));
        let take = move || {
            crate::loader::guarded(|| {
                let picture = ComicArchive::open(&path)?.page_file(page)?.decode()?;
                let picture = match part {
                    Some(part) => cut(&picture, part),
                    None => turned(picture, quarters),
                };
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
        let (ctx, quarters) = (ctx.clone(), self.quarters(page));
        let take = move || {
            crate::loader::guarded(|| {
                let file = ComicArchive::open(&path)?.page_file(page)?;
                if quarters == 0 {
                    return file.into_picture();
                }
                // It is saved as the reader turned it.
                let mut bytes = std::io::Cursor::new(Vec::new());
                turned(file.decode()?, quarters)
                    .write_to(&mut bytes, image::ImageFormat::Png)
                    .map_err(|e| e.to_string())?;
                Ok((bytes.into_inner(), "png"))
            })
        };
        let answer = patient::ask(take, move || ctx.request_repaint());
        self.page_menu.saving = Some((page, answer));
    }

    /// Asks where to put the page once it is there.
    fn save_page(&mut self, ctx: &egui::Context) {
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
            let name = format!("{comic} - page {:03}", page + 1);
            let place = crate::naming::ask(&name, ending, &[("Picture", &[ending])]);
            let Some(place) = place else { return Ok(None) };
            let place = crate::cards::with_ending(place, &[ending, "png", "jpg", "jpeg", "webp"])?;
            // Another ending asks for another kind of picture.
            let asked = image::ImageFormat::from_path(&place).ok();
            if asked != image::guess_format(&bytes).ok() {
                let picture = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
                // JPEG has no transparent parts.
                image::DynamicImage::ImageRgb8(picture.into_rgb8())
                    .save(&place)
                    .map_err(|e| format!("Could not save {}: {e}", place.display()))?;
            } else {
                std::fs::write(&place, bytes)
                    .map_err(|e| format!("Could not save {}: {e}", place.display()))?;
            }
            Ok(Some(place))
        });
        match saved {
            Ok(Some(place)) => {
                let name = place.file_name().unwrap_or_default().to_string_lossy();
                self.say_briefly(ctx, format!("Saved {name}"));
            }
            Ok(None) => {}
            Err(message) => self.chrome.notice = Some(message),
        }
    }
}

/// A picture turned by so many quarters, clockwise.
fn turned(picture: image::DynamicImage, quarters: u8) -> image::DynamicImage {
    match quarters % 4 {
        1 => picture.rotate90(),
        2 => picture.rotate180(),
        3 => picture.rotate270(),
        _ => picture,
    }
}

fn cut(picture: &image::DynamicImage, part: NormRect) -> image::DynamicImage {
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let part = part.clamped();
    let size = |share: f32, whole: f32| ((share * whole).round() as u32).max(1);
    picture.crop_imm(
        (part.x0 * w) as u32,
        (part.y0 * h) as u32,
        size(part.width(), w),
        size(part.height(), h),
    )
}
