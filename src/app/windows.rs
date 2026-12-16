// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Windows over the reader: About, the library, the accordion, habits and reading online.

use super::CbzApp;
use crate::accordion;
use crate::hotkeys::{self, Action};
use crate::identity;
use crate::library;
use crate::state::{PageNavMode, PanMode};

const GITHUB_URL: &str = env!("CARGO_PKG_REPOSITORY");

impl CbzApp {
    pub(super) fn open_library(&mut self, ctx: &egui::Context) {
        self.pins.close_popup();
        self.library.enter(
            ctx,
            &self.settings.library.folders,
            self.current_file.as_deref(),
            &self.history,
        );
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
        #[cfg(feature = "online")]
        if outcome.online {
            self.online.open = true;
        }
        if let Some(path) = outcome.open {
            if self.current_file.as_ref() == Some(&path) {
                self.library.close();
            } else {
                identity::meet(&path);
                let page = self.history.start_of(&path);
                self.open_file_at(path, page);
            }
        } else if outcome.close {
            self.library.close();
            self.save_state();
        } else if let Some(path) = outcome.pointed {
            self.shelf.point_at(&path, self.history.start_of(&path));
        }
    }

    pub(super) fn draw_about_window(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }

        let mut open = self.show_about;
        let mut close_clicked = false;

        egui::Window::new("About Paneltrail")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.heading("Paneltrail");
                ui.horizontal(|ui| {
                    ui.strong(format!("Version {}", env!("CARGO_PKG_VERSION")));
                });
                ui.add_space(4.0);
                ui.label(
                    "A lightweight, native comic reader (CBZ / CBR / CB7) built with Rust and egui.",
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label("Find Paneltrail useful? Consider leaving a star on");
                    ui.hyperlink_to("GitHub", GITHUB_URL);
                    ui.label("!");
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label("Based on");
                    ui.hyperlink_to("Komaz", "https://github.com/foxdie987/komaz");
                    ui.label("by foxdie987, changed and extended. An independent project under the");
                    ui.hyperlink_to("Apache License 2.0", format!("{GITHUB_URL}/blob/main/LICENSE"));
                    ui.label("without any warranty.");
                    ui.label("Opens RAR archives with UnRAR by Alexander Roshal.");
                    ui.hyperlink_to(
                        "All libraries and licences",
                        format!("{GITHUB_URL}/blob/main/THIRD-PARTY-LICENSES.md"),
                    );
                });

                ui.separator();
                ui.strong("Hotkeys");
                ui.add_space(4.0);

                // The rest of the window needs about this much.
                let height = (ui.ctx().content_rect().height() - 290.0).max(120.0);
                egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                egui::Grid::new("about_hotkeys")
                    .num_columns(2)
                    .striped(true)
                    .spacing([20.0, 6.0])
                    .show(ui, |ui| {
                        let ctrl_pan = self.settings.pan_mode == PanMode::CtrlDrag;
                        let click_zones =
                            self.settings.page_nav_mode == PageNavMode::ClickZones;
                        for (key, desc) in hotkeys::about_rows(ctrl_pan, click_zones) {
                            ui.monospace(key);
                            ui.label(desc);
                            ui.end_row();
                        }
                    });
                });

                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(format!(
                            "Close ({})",
                            hotkeys::primary_label(Action::Escape)
                        ))
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });

        self.show_about = open && !close_clicked;
    }

    /// Draws the fanned-out pages over everything else.
    pub(super) fn draw_accordion(&mut self, ctx: &egui::Context, window: egui::Rect) {
        if !self.accordion.is_visible() || self.total_pages == 0 {
            return;
        }
        if let Some(path) = &self.current_file {
            self.overview
                .prepare(ctx, path, self.total_pages, self.current_page);
        }
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("accordion"));
        let painter = ctx.layer_painter(layer);
        let picture = |page: usize| {
            let small = self.overview.picture(page);
            small.or_else(|| self.comic.textures.get(&page))
        };
        let aspect = picture(self.current_page).map_or(0.7, |texture| {
            let size = texture.size_vec2();
            size.x / size.y.max(1.0)
        });
        let covered = self.covering();
        let filtered = self.settings.color_filter != crate::colorfilter::ColorFilter::Off;
        let area = self.accordion.draw(
            &painter,
            window,
            self.total_pages,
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
        }
        if let Some((page, center)) = self.accordion.label() {
            let page = page.min(self.total_pages - 1);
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
            let galley = painter.layout_no_wrap(text, font, color);
            let half = galley.size().x / 2.0 + 10.0;
            let x = center
                .x
                .max(window.left() + half)
                .min(window.right() - half);
            let corner = egui::pos2(x, center.y) - galley.size() / 2.0;
            painter.galley(corner, galley, color);
        }
    }

    /// Whether a window that stops page turning is open. The settings do not: the page beside
    /// them shows what they change.
    pub(super) fn dialog_open(&self) -> bool {
        self.show_about || self.habits.open || self.pins.is_open() || self.online_open()
    }

    #[cfg(feature = "online")]
    fn online_open(&self) -> bool {
        self.online.open
    }

    #[cfg(not(feature = "online"))]
    fn online_open(&self) -> bool {
        false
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
            self.online.open = false;
            self.open_file(path);
        }
    }

    pub(super) fn open_habits(&mut self) {
        let bedtime = self.settings.bedtime_on.then_some(self.settings.bedtime);
        self.habits.news = self
            .reading
            .look_back(bedtime, chrono::Local::now().naive_local());
        self.pins.close();
        self.habits.open = true;
        self.settings_ui.open = false;
        self.show_about = false;
    }
}
