// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Windows over the reader: About, the library, the accordion, habits and reading online.

use super::CbzApp;
use super::arrival::Start;
#[cfg(feature = "online")]
use super::dialogs::Dialog;
use crate::accordion;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::library;
use crate::state::{PageNavMode, PanMode, ResumeMode};

const GITHUB_URL: &str = env!("CARGO_PKG_REPOSITORY");

impl CbzApp {
    pub(super) fn open_library(&mut self, ctx: &egui::Context) {
        self.pins.close_popup();
        if self.book.path.is_some() {
            // The page is noted a moment after it is turned, and the library shows it now.
            self.save_state();
        }
        // With no comic open, for instance after the start, the one that was read last.
        let last = self.history.recent().next().map(|(_, entry)| &*entry.path);
        self.library.enter(
            ctx,
            &self.settings.library.folders,
            self.book.path.as_deref().or(last),
            &self.history,
        );
    }

    /// Whether the library is what the program begins with, and no comic is open.
    fn is_home(&self) -> bool {
        self.book.pages == 0
            && self.book.failed.is_none()
            && self.settings.resume_mode != ResumeMode::Off
    }

    /// Without a comic to open at the start, the reader begins in the library.
    pub(super) fn go_home(&mut self, ctx: &egui::Context) {
        if self.is_home() {
            self.open_library(ctx);
        }
    }

    /// Adds folders to the library or takes one out, if that is asked for. A library that is
    /// open shows the change at once.
    pub(super) fn change_library_folders(
        &mut self,
        ctx: &egui::Context,
        outcome: &library::Outcome,
    ) {
        let library = &mut self.settings.library;
        if let Some(folder) = &outcome.remove_folder {
            library.folders.retain(|known| known != folder);
            self.library.note = None;
        } else if outcome.add_folders {
            let mut window = rfd::FileDialog::new();
            if let Some(folder) = library.folders.last() {
                window = window.set_directory(folder);
            }
            let Some(folders) = window.pick_folders() else {
                return;
            };
            let folders = folders.into_iter();
            let notes: Vec<String> = folders.filter_map(|f| library.add_folder(f)).collect();
            self.library.note = (!notes.is_empty()).then(|| notes.join("\n"));
        } else {
            return;
        }
        self.save_state();
        if self.library.is_open() {
            self.open_library(ctx);
        }
    }

    pub(super) fn draw_library(&mut self, ui: &mut egui::Ui) {
        let active = !self.dialog_open() && !self.settings_ui.open;
        // Pages from inside a comic would be spoilers.
        let leaf = !self.covering();
        let row = self.settings.comfort.reading_row;
        self.library.over_comic = self.book.pages > 0;
        let outcome = self.library.show(
            ui,
            &mut self.settings.library,
            &self.history,
            active,
            leaf,
            row,
        );
        if let Some(area) = outcome.area {
            self.filter_colors(&ui.painter_at(area), area);
        }
        self.change_library_folders(ui.ctx(), &outcome);
        if outcome.refresh {
            self.open_library(ui.ctx());
        }
        if !outcome.unread.is_empty() {
            self.mark_unread(ui.ctx(), &outcome.unread);
        }
        if !outcome.read.is_empty() {
            self.mark_read(ui.ctx(), outcome.read);
        }
        if let Some(path) = &outcome.show_file {
            self.show_file(path);
        }
        #[cfg(feature = "online")]
        if outcome.online {
            self.open_dialog(Dialog::Online);
        }
        if let Some(action) = outcome.key {
            self.do_action(ui.ctx(), action, Self::now(ui.ctx()));
        }
        if let Some(path) = outcome.restart {
            self.read_again(path);
        } else if let Some(path) = outcome.open {
            if self.book.path.as_ref() == Some(&path) {
                self.library.close();
            } else {
                self.approach(path, Start::PlaceOrAgain, None);
            }
        } else if outcome.close && self.is_home() {
            // There is nothing below it to go back to.
        } else if outcome.close {
            self.library.close();
            self.save_state();
        } else if let Some(path) = outcome.pointed {
            self.shelf.point_at(&path, self.history.start_of(&path));
        }
    }

    /// Opens a comic at its first page.
    pub(super) fn read_again(&mut self, path: std::path::PathBuf) {
        if self.book.path.as_ref() == Some(&path) {
            self.library.close();
            self.jump_to_page(0);
        } else {
            self.approach(path, Start::Page(0), None);
        }
    }

    pub(super) fn draw_about_window(&mut self, ctx: &egui::Context) {
        if !self.chrome.about {
            return;
        }

        let mut open = self.chrome.about;
        let mut close_clicked = false;

        egui::Window::new(tr("About Paneltrail"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                let room = ui.ctx().content_rect().width() - 40.0;
                ui.set_max_width(room.clamp(200.0, 1000.0));
                // All of it scrolls: with large letters it is higher than the window.
                let height = (ui.ctx().content_rect().height() - 110.0).max(100.0);
                egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                ui.heading(tr("Paneltrail"));
                ui.horizontal(|ui| {
                    ui.strong(tr(format!("Version {}", env!("CARGO_PKG_VERSION"))));
                });
                ui.add_space(4.0);
                ui.label(
                    tr("A lightweight, native comic reader (CBZ, CBR, CB7, PDF and EPUB) built with Rust and egui."),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(tr("Find Paneltrail useful? Consider leaving a star on"));
                    ui.hyperlink_to(tr("GitHub"), GITHUB_URL);
                    ui.label(tr("!"));
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(tr("Based on"));
                    ui.hyperlink_to(tr("Komaz"), "https://github.com/foxdie987/komaz");
                    ui.label(tr("by foxdie987, changed and extended. An independent project under the"));
                    ui.hyperlink_to(tr("Apache License 2.0"), format!("{GITHUB_URL}/blob/main/LICENSE"));
                    ui.label(tr("without any warranty."));
                    ui.label(tr("Opens RAR archives with UnRAR by Alexander Roshal."));
                    ui.hyperlink_to(
                        tr("All libraries and licences"),
                        format!("{GITHUB_URL}/blob/main/THIRD-PARTY-LICENSES.md"),
                    );
                });

                if ui.button(tr("Show the introduction")).clicked() {
                    self.settings.comfort.introduced = false;
                    close_clicked = true;
                }
                ui.separator();
                ui.strong(tr("Hotkeys"));
                ui.add_space(4.0);

                let descriptions = (ui.available_width() * 0.62).max(120.0);
                egui::Grid::new("about_hotkeys")
                    .num_columns(2)
                    .max_col_width(descriptions)
                    .striped(true)
                    .spacing([20.0, 6.0])
                    .show(ui, |ui| {
                        let ctrl_pan = self.settings.pan_mode == PanMode::CtrlDrag;
                        let click_zones =
                            self.settings.page_nav_mode == PageNavMode::ClickZones;
                        for (key, desc) in hotkeys::about_rows(ctrl_pan, click_zones) {
                            ui.add(egui::Label::new(egui::RichText::new(tr(key)).monospace()).wrap());
                            ui.add(egui::Label::new(tr(desc)).wrap());
                            ui.end_row();
                        }
                    });
                });

                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(tr(format!(
                            "Close ({})",
                            hotkeys::primary_label(Action::Escape)
                        )))
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });

        self.chrome.about = open && !close_clicked;
    }

    /// The pointer may go from the strip to the cards, and a click opens the one under it.
    fn reach_for_cards(&mut self, ctx: &egui::Context) {
        let Some(reach) = self.accordion.reach().filter(|_| !self.dialog_open()) else {
            return;
        };
        let area = egui::Area::new(egui::Id::unique("accordion_cards"))
            .order(egui::Order::Foreground)
            .fixed_pos(reach.min)
            .show(ctx, |ui| {
                ui.allocate_response(reach.size(), egui::Sense::click())
            });
        // The frame around the strip lies between the two.
        const FRAME: f32 = 16.0;
        let way = reach.with_max_y(reach.bottom() + FRAME);
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        if pointer.is_some_and(|at| way.contains(at)) {
            self.accordion.hold();
        }
        let Some(at) = area.inner.hover_pos() else {
            return;
        };
        let Some(page) = self.accordion.card_at(at) else {
            return;
        };
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        if area.inner.clicked() {
            self.accordion.release(page);
            self.jump_to_page(page);
        }
    }

    /// Draws the fanned-out pages over everything else.
    pub(super) fn draw_accordion(&mut self, ctx: &egui::Context, window: egui::Rect) {
        if !self.accordion.is_visible() || self.book.pages == 0 {
            return;
        }
        if let Some(path) = &self.book.path {
            self.overview
                .prepare(ctx, path, self.book.pages, self.book.page);
        }
        self.reach_for_cards(ctx);
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("accordion"));
        let painter = ctx.layer_painter(layer);
        let picture = |page: usize| {
            let small = self.overview.picture(page);
            small.or_else(|| self.comic.textures.get(&page))
        };
        let aspect = picture(self.book.page).map_or(0.7, |texture| {
            let size = texture.size_vec2();
            size.x / size.y.max(1.0)
        });
        let covered = self.covering();
        let filtered = self.settings.color_filter != crate::colorfilter::ColorFilter::Off;
        let area = self.accordion.draw(
            &painter,
            window,
            self.book.pages,
            aspect,
            filtered,
            |page| {
                if covered && !self.comic.progress.opened(page) {
                    return accordion::Face::Back;
                }
                picture(page).map_or(accordion::Face::Empty, |texture| {
                    accordion::Face::Picture(texture.id(), texture.size_vec2())
                })
            },
        );
        if let Some(area) = area {
            // What shows through at the top has been filtered already.
            let solid = area.with_min_y(area.top() + area.height() * 0.25);
            self.filter_colors(&painter, solid);
            self.dim(&painter, solid);
        }
        if let Some((page, center)) = self.accordion.label() {
            let page = page.min(self.book.pages - 1);
            let mut text = format!("Page {}", page + 1);
            if let Some((_, chapter)) = self
                .comic
                .bookmarks
                .iter()
                .rev()
                .find(|(at, _)| *at <= page)
            {
                text += &format!(" · {chapter}");
            }
            let marks = self.slider_marks();
            if marks.spreads.contains(&page) {
                text += " · two pages in one";
            }
            if marks.other_edges.contains(&page) {
                let color = if marks.black { "black" } else { "white" };
                text += &format!(" · {color} edges");
            }
            if self.pins.pages().any(|pinned| pinned == page) {
                text += " · pinned";
            }
            let shown = self.accordion.opening();
            let font = egui::FontId::proportional(15.0);
            let color = egui::Color32::WHITE.gamma_multiply(shown);
            let galley = painter.layout_no_wrap(tr(text), font, color);
            let half = galley.size().x / 2.0 + 10.0;
            let x = center
                .x
                .max(window.left() + half)
                .min(window.right() - half);
            let corner = egui::pos2(x, center.y) - galley.size() / 2.0;
            painter.galley(corner, galley, color);
        }
    }

    /// The window for reading online. A chapter saved there joins the library, and one asked
    /// for is opened.
    #[cfg(feature = "online")]
    pub(super) fn show_online(&mut self, ctx: &egui::Context) {
        let outcome = self.online.show_window(ctx);
        if let Some(folder) = outcome.saved_into {
            let _ = self.settings.library.add_folder(folder);
        }
        if let Some(path) = outcome.open {
            self.close_dialog(Dialog::Online);
            self.open_file(path);
        }
    }
}
