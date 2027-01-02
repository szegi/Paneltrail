//! The menu that a right click on a page opens, and copying or saving a page as a picture.

use super::CbzApp;
use super::toolbar::entry;
use crate::archive::ComicArchive;
use crate::geometry::NormRect;
use crate::hotkeys::Action;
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
    CardPanel,
    PinPage,
    Turn,
    Read,
    About,
}

/// An entry with its key, if it has one.
type Entry = (&'static str, Option<Action>, Choice);

enum Line {
    Entry(&'static str, Option<Action>, Choice),
    Menu(&'static str, Vec<Entry>),
}

fn of_key(name: &'static str, action: Action) -> Entry {
    (name, Some(action), Choice::Key(action))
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
        let groups = self.menu_groups(reading);
        let shown = self.shown_panel();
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
                    for line in group {
                        match line {
                            Line::Entry(name, key, choice) => {
                                let of_panel =
                                    matches!(choice, Choice::PinPanel | Choice::CopyPanel);
                                let enabled = !of_panel || panel.is_some();
                                if entry(ui, enabled, false, name, key).clicked() {
                                    chosen = Some(choice);
                                }
                            }
                            Line::Menu(name, lines) => {
                                ui.menu_button(tr(name), |ui| {
                                    for (name, key, choice) in lines {
                                        if entry(ui, true, false, name, key).clicked() {
                                            chosen = Some(choice);
                                        }
                                    }
                                });
                            }
                        }
                    }
                }
            });
        if menu.is_none() || chosen.is_some() {
            self.page_menu.spot = None;
        }
        let ctx = &response.ctx;
        match chosen {
            Some(Choice::Key(action)) => self.do_action(ctx, action),
            Some(Choice::Save) => self.take_page_out(ctx, page),
            Some(Choice::Copy) => self.copy_page(ctx, page, None),
            Some(Choice::CopyPanel) => self.copy_page(ctx, page, panel),
            Some(Choice::PinPanel) => {
                let area = panel.unwrap_or(NormRect::FULL);
                self.pin_part(ctx, page, area);
            }
            // Of the panel that was clicked, without asking for another click.
            Some(Choice::CardPanel) if shown.is_some() => {
                let at = response.interact_pointer_pos().unwrap_or(egui::Pos2::ZERO);
                let pick = shown.unwrap_or(NormRect::FULL);
                self.make_card(page, crate::cards::Pick::Panel(pick), at, String::new());
            }
            Some(Choice::CardPanel) => self.do_action(ctx, Action::ToggleCard),
            Some(Choice::PinPage) => self.pin_part(ctx, page, NormRect::FULL),
            Some(Choice::Turn) if reading && self.in_strip() => self.turn_page(ctx),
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

    /// What the menu offers: what is used most stands on top, the rest in two menus of its own.
    fn menu_groups(&self, reading: bool) -> Vec<Vec<Line>> {
        let entry = |name, choice| Line::Entry(name, None, choice);
        let key = |name, action| Line::Entry(name, Some(action), Choice::Key(action));
        let copy = "Copy the page as a picture";
        let save = "Save the page as a picture...";
        let about = entry("About this comic...", Choice::About);
        if !reading {
            return vec![
                vec![
                    entry("Read this page", Choice::Read),
                    entry("Pin this page", Choice::PinPage),
                    entry("Rotate the page by 90°", Choice::Turn),
                ],
                vec![entry(copy, Choice::Copy), entry(save, Choice::Save)],
                vec![about],
            ];
        }
        let mut groups = vec![
            vec![
                entry("Pin this panel", Choice::PinPanel),
                entry("Copy this panel", Choice::CopyPanel),
                Line::Entry("Make a card", Some(Action::ToggleCard), Choice::CardPanel),
            ],
            vec![
                Line::Menu(
                    "Copy and save",
                    vec![
                        (copy, None, Choice::Copy),
                        (save, None, Choice::Save),
                        (
                            "Pin what is on screen",
                            Some(Action::Pin),
                            Choice::Key(Action::Pin),
                        ),
                    ],
                ),
                Line::Menu(
                    "Page view",
                    vec![
                        of_key("Fit to width or whole page", Action::ToggleFit),
                        (
                            "Rotate the page by 90°",
                            Some(Action::TurnPage),
                            Choice::Turn,
                        ),
                        of_key("Go to page...", Action::GoToPage),
                        of_key("Full screen", Action::ToggleFullscreen),
                        of_key("Show or hide the toolbar", Action::ToggleHud),
                    ],
                ),
            ],
            vec![key("Next comic", Action::NextComic), about],
        ];
        if self.guide.on || self.covering() {
            groups.insert(0, vec![key("Back one panel", Action::PrevPage)]);
        }
        groups
    }

    /// The panel that was clicked, unless it is the whole page. Its page may still be looked
    /// through.
    fn shown_panel(&self) -> Option<NormRect> {
        let (x, y) = self.page_menu.spot?;
        let page = self.page_menu.page;
        let panels = &self.comic.analysis.panels;
        let panels = panels.get(&(page, self.settings.detector))?.as_ref().ok()?;
        let panel = crate::cards::Pick::at(&[], panels, x, y).rect();
        (panel.area() < 0.9).then_some(panel)
    }

    /// The same as it is in the file.
    fn clicked_panel(&self) -> Option<NormRect> {
        let comic = self.book.path.as_ref()?;
        let panel = self.shown_panel()?;
        Some(crate::trim::in_file(comic, self.page_menu.page, panel))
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
