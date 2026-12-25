// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The bird's-eye view of all pages, in the window and in a window of its own.

use super::CbzApp;
use super::tool::PickTool;
use crate::geometry::NormRect;
use crate::hotkeys::Action;
use crate::lang::tr;

impl CbzApp {
    // ---- Bird's-eye view ---------------------------------------------------------------

    pub(super) fn toggle_overview(&mut self) {
        if !self.settings.windows.overview.own {
            self.open_overview = true;
        } else if self.windows.overview.is_open() {
            self.close_overview_window();
        } else {
            self.windows.overview.open();
        }
    }

    fn close_overview_window(&mut self) {
        self.windows.overview.close();
        self.overview.close();
        self.comic.sharp_pages.clear();
    }

    /// Moves the sheet from the main window to its own one or back.
    fn switch_overview(&mut self) {
        let own = !self.settings.windows.overview.own;
        self.settings.windows.overview.own = own;
        if own {
            self.overview.close();
            self.windows.overview.open();
        } else {
            self.close_overview_window();
            self.open_overview = self.book.pages > 0;
        }
    }

    pub(super) fn draw_overview_window(&mut self, ctx: &egui::Context) {
        if !self.windows.overview.is_open() {
            return;
        }
        if let Some(path) = &self.book.path {
            self.overview
                .prepare(ctx, path, self.book.pages, self.book.page);
        }
        // Taken out while they are drawn, which needs the rest of the program.
        let nothing = crate::side::Window::new("", "", [0.0; 2]);
        let mut window = std::mem::replace(&mut self.windows.overview, nothing);
        let mut sheet = std::mem::take(&mut self.overview);
        let mut place = self.settings.windows.overview;
        let outcome = window.show(ctx, &mut place, true, |ui| {
            let menu_open = egui::Popup::is_any_open(ui.ctx());
            let pressed = |key| !menu_open && ui.input(|i| i.key_pressed(key));
            let close = pressed(egui::Key::Escape) || pressed(egui::Key::B);
            if self.book.pages == 0 {
                ui.centered_and_justified(|ui| ui.label(tr("No comic is open.")));
                return (crate::overview::Outcome::default(), close);
            }
            sheet.follow(self.book.page);
            sheet.around_page = self.settings.comfort.background();
            sheet.pinned = self.pins.pages().collect();
            let onwards = if self.direction.rtl() { -1 } else { 1 };
            for (key, pages, rows) in [
                (egui::Key::ArrowLeft, -onwards, 0),
                (egui::Key::ArrowRight, onwards, 0),
                (egui::Key::ArrowUp, 0, -1),
                (egui::Key::ArrowDown, 0, 1),
            ] {
                if pressed(key) {
                    sheet.step(pages, rows);
                }
            }
            if pressed(egui::Key::Home) {
                sheet.pick(0);
            }
            if pressed(egui::Key::End) {
                sheet.pick(self.book.pages - 1);
            }
            let enter = pressed(egui::Key::Enter).then(|| sheet.cursor());
            let pin = pressed(egui::Key::I);
            let (area, mut outcome) = sheet.show(
                ui,
                self.book.pages,
                self.book.page,
                self.direction.rtl(),
                &self.comic.textures,
                true,
            );
            let painter = ui.painter_at(area);
            self.filter_colors(&painter, area);
            self.dim(&painter, area);
            // Both take the pictures from the sheet.
            std::mem::swap(&mut self.overview, &mut sheet);
            if pin {
                self.pin_part(ui.ctx(), self.overview.cursor(), NormRect::FULL);
            }
            if let Some((response, asked)) = &outcome.menu {
                self.page_menu.spot = None;
                self.draw_page_menu(response, *asked);
            }
            std::mem::swap(&mut self.overview, &mut sheet);
            outcome.open = outcome.open.or(enter);
            if !ui.input(|i| i.pointer.has_pointer()) {
                // The page picked with the keys does not count while nobody is here.
                outcome.pointed = None;
            }
            (outcome, close)
        });
        self.overview = sheet;
        self.windows.overview = window;
        self.settings.windows.overview = place;
        let Some((outcome, close)) = outcome else {
            self.close_overview_window();
            return;
        };
        if let Some(sharp) = outcome.sharp {
            self.comic.sharp_pages = sharp;
        }
        if let (Some(page), Some(path)) = (outcome.pointed, &self.book.path) {
            self.shelf.point_at(path, self.normalize_page(page));
        }
        if let Some(page) = outcome.open {
            self.library.close();
            self.jump_to_page(page);
            crate::side::focus_reader(ctx);
        }
        if outcome.switch {
            self.switch_overview();
            crate::side::focus_reader(ctx);
        } else if close {
            self.close_overview_window();
        }
    }

    pub(super) fn enter_overview(&mut self, ctx: &egui::Context) {
        let Some(path) = self.book.path.clone() else {
            return;
        };
        self.pick.tool = PickTool::None;
        self.drop_xray_answer();
        self.overview
            .enter(ctx, path, self.book.pages, self.book.page, self.camera.zoom);
        self.reset_view();
    }

    pub(super) fn leave_overview(&mut self, page: usize) {
        // Loads the page while the view is still zooming in on it.
        self.jump_to_page(page);
        self.overview.leave(page);
    }

    pub(super) fn handle_overview_keys(&mut self, ctx: &egui::Context, actions: &[Action]) {
        for action in actions {
            match action {
                Action::Escape | Action::ToggleOverview => self.leave_overview(self.book.page),
                Action::NextPage | Action::ReadOn => self.overview.step(1, 0),
                Action::PrevPage => self.overview.step(-1, 0),
                Action::FirstPage => self.overview.pick(0),
                Action::Pin => self.pin_part(ctx, self.overview.cursor(), NormRect::FULL),
                Action::LastPage => self.overview.pick(self.book.pages.saturating_sub(1)),
                _ => {}
            }
        }
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        if pressed(egui::Key::ArrowUp) {
            self.overview.step(0, -1);
        }
        if pressed(egui::Key::ArrowDown) {
            self.overview.step(0, 1);
        }
        if pressed(egui::Key::Enter) {
            self.leave_overview(self.overview.cursor());
        }
    }

    pub(super) fn draw_overview(&mut self, ui: &mut egui::Ui) {
        let now = Self::now(ui.ctx());
        self.overview.around_page = self.settings.comfort.background();
        self.overview.pinned = self.pins.pages().collect();
        let (area, outcome) = self.overview.show(
            ui,
            self.book.pages,
            self.book.page,
            self.direction.rtl(),
            &self.comic.textures,
            !self.dialog_open() && !self.settings_ui.open,
        );
        // The page comes back as it is meant to be, without another way there.
        self.camera.glide_on = None;
        let painter = ui.painter_at(area);
        self.filter_colors(&painter, area);
        self.dim(&painter, area);
        self.draw_color_filter_name(&painter, area, now);
        if let Some((sheet, asked)) = &outcome.menu {
            self.page_menu.spot = None;
            self.draw_page_menu(sheet, *asked);
        }
        if outcome.switch {
            self.switch_overview();
        } else if let Some(page) = outcome.open {
            self.leave_overview(page);
        } else {
            if let Some(sharp) = outcome.sharp {
                self.comic.sharp_pages = sharp;
            }
            if let (Some(page), Some(path)) = (outcome.pointed, &self.book.path) {
                self.shelf.point_at(path, self.normalize_page(page));
            }
        }
    }
}
