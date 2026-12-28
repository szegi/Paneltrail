// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The side panel with the map of pages and panels, the history and the contents.

use super::CbzApp;
use super::arrival::Start;
use super::drawing::{ACCENT, MAP_DIM};
use super::drawing::{dim_outside, fit_size};
use super::groups::StopTarget;
use super::losing::Lost;
use crate::analysis::Downloadable;
use crate::guided;
use crate::lang::tr;
use crate::panels::DetectorKind;

/// What a click on the panel map asks for.
#[derive(Clone, Copy)]
enum MapPick {
    Panel(usize),
    WholePage,
}

impl CbzApp {
    /// Recently read comics; a click reopens one where reading stopped (and returns true).
    pub(super) fn draw_history(&mut self, ui: &mut egui::Ui, most: usize) -> bool {
        /// Of the cover, and of the row that it is in.
        const COVER: egui::Vec2 = egui::vec2(24.0, 32.0);
        const ROW: f32 = 40.0;
        let mut open = None;
        let mut forget = None;
        let (mut again, mut show, mut about) = (None, None, None);
        let colors = crate::theme::of(ui.visuals());
        ui.set_min_width(340.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        let width = ui.available_width();
        for (i, entry) in self.history.recent().take(most) {
            let is_open = self.book.path.as_ref() == Some(&entry.path);
            let (row, _) = ui.allocate_exact_size(egui::vec2(width, ROW), egui::Sense::hover());
            if !ui.is_rect_visible(row) {
                continue;
            }
            let id = ui.scope_id().with(("read_lately", &entry.id));
            let response = ui.interact(row, id, egui::Sense::click());
            let name = entry.name();
            let name = crate::library::shown_name(&crate::library::title_of(&name));
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, &name)
            });
            let here = response.contains_pointer() || response.has_focus();
            if here || is_open {
                let fill = if here { colors.hovered } else { colors.button };
                ui.painter().rect_filled(row, 6.0, fill);
            }
            let inside = row.shrink2(egui::vec2(6.0, 4.0));
            let cover = egui::Rect::from_min_size(inside.min, COVER);
            self.library
                .draw_small_cover(ui.painter(), &entry.id, &entry.path, cover);
            let beside = inside.with_min_x(cover.right() + 10.0);
            let page = if entry.total_pages > 0 {
                format!("Page {} of {}", entry.page + 1, entry.total_pages)
            } else {
                format!("Page {}", entry.page + 1)
            };
            let line = |text: String, size: f32, color, room: f32| {
                let font = egui::FontId::proportional(size);
                let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
                job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                ui.painter().layout_job(job)
            };
            // The buttons at the end lie over nothing.
            let room = beside.width() - 2.0 * crate::theme::CONTROL - 12.0;
            let name = line(name, 14.0, colors.text, room);
            let page = line(tr(page), 12.0, colors.quiet, room);
            ui.painter().galley(beside.min, name, colors.text);
            let below = beside.left_bottom() - egui::vec2(0.0, page.size().y);
            ui.painter().galley(below, page, colors.quiet);

            let layout = egui::Layout::right_to_left(egui::Align::Center);
            let mut end = ui.new_child(egui::UiBuilder::new().max_rect(inside).layout(layout));
            end.spacing_mut().item_spacing.x = 4.0;
            crate::theme::on_demand(&mut end, id.with("buttons"), here, |ui| {
                let square = egui::Vec2::splat(crate::theme::CONTROL);
                let mut keep = false;
                if !is_open {
                    let cross = ui.add(egui::Button::new("×").min_size(square));
                    keep |= cross.has_focus();
                    if cross.on_hover_text(tr("Remove from the history")).clicked() {
                        forget = Some(i);
                    }
                }
                // Not a right click: a menu cannot open over the menu that this list is in.
                let button = egui::Button::new("…").min_size(square);
                let more =
                    egui::containers::menu::SubMenuButton::from_button(button).ui(ui, |ui| {
                        if ui.button(tr("Read from the first page")).clicked() {
                            again = Some(entry.path.clone());
                        }
                        if ui.button(tr("Show in folder")).clicked() {
                            show = Some(entry.path.clone());
                        }
                        if ui.button(tr("About this comic...")).clicked() {
                            about = Some((entry.id.clone(), entry.path.clone()));
                        }
                    });
                keep |= more.0.has_focus() || more.1.is_some();
                more.0.on_hover_text(tr("More about this comic"));
                keep
            });
            if here && !is_open {
                self.shelf.point_at(&entry.path, entry.page);
            }
            if response.clicked() {
                // One that was read to the end begins again.
                let page = self.history.start_of(&entry.path);
                open = Some((entry.path.clone(), page, entry.id.clone()));
            }
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(entry.path.display().to_string());
        }
        self.library.make_small_covers(ui.ctx());
        if let Some(i) = forget {
            if let Some(taken) = self.history.forget(i) {
                let name = crate::library::title_of(&taken.1.name());
                let name = crate::library::shown_name(&name);
                let text = format!("{name} is out of the history.");
                self.offer_undo(ui.ctx(), text, Lost::Comics(vec![taken]));
            }
            self.save_state();
        }
        if let Some(path) = show {
            self.show_file(&path);
        }
        if let Some((id, path)) = about {
            self.library.tell_about(ui.ctx(), id, path);
        }
        if let Some(path) = again {
            self.read_again(path);
            return true;
        }
        let Some((path, page, id)) = open else {
            return false;
        };
        if self.book.path.as_ref() != Some(&path) {
            self.approach(path, Start::Page(page), Some(id));
        }
        true
    }

    /// The chapters marked in the comic; a click goes there.
    /// The one being read is marked, and in view when the list opens (Komaz 0.3.5).
    pub(super) fn draw_contents(&mut self, ui: &mut egui::Ui) {
        let mut target = None;
        // A chapter may start on the right page of a spread, which goes by its left one.
        let starts = self.comic.bookmarks.iter();
        let starts = starts.map(|(page, _)| self.normalize_page(*page));
        let current = starts.take_while(|start| *start <= self.book.page).count();
        // The first pass only measures the list.
        let place = !self.chrome.contents_placed && !ui.is_sizing_pass();
        self.chrome.contents_placed |= place;
        egui::ScrollArea::vertical()
            .max_height(400.0)
            .show(ui, |ui| {
                for (i, (page, name)) in self.comic.bookmarks.iter().enumerate() {
                    let label = format!("{name}   ({})", tr(format!("page {}", page + 1)));
                    let entry = ui.add(egui::Button::new(label).selected(i + 1 == current));
                    if place && i + 1 == current {
                        entry.scroll_to_me(Some(egui::Align::Center));
                    }
                    if entry.hovered()
                        && let Some(path) = &self.book.path
                    {
                        self.shelf.point_at(path, self.normalize_page(*page));
                    }
                    if entry.clicked() {
                        target = Some(*page);
                    }
                }
            });
        if let Some(page) = target {
            self.turn_to_page(page);
        }
    }

    pub(super) fn draw_panel_map(&mut self, ui: &mut egui::Ui) {
        let now = Self::now(ui.ctx());
        ui.horizontal(|ui| {
            ui.heading(tr("Panel map"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let size = egui::Vec2::splat(crate::theme::WINDOW_CONTROL);
                let cross = egui::Button::new(egui::RichText::new("×").size(20.0));
                if ui
                    .add(cross.frame(false).min_size(size))
                    .on_hover_text(tr("Hide panel map (P)"))
                    .clicked()
                {
                    self.overlays.panel_map = false;
                }
            });
        });
        let mut detector = self.settings.detector;
        egui::ComboBox::from_id_salt("map_detector")
            .selected_text(tr(detector.label()))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for kind in DetectorKind::ALL {
                    let mut about = tr(kind.description());
                    if let Some(rating) = crate::ratings::of_finder(kind, self.direction.rtl()) {
                        about += &format!("\n{}: {}", tr("For this comic"), rating.text());
                    }
                    ui.selectable_value(&mut detector, kind, tr(kind.label()))
                        .on_hover_text(about);
                }
            });
        if detector != self.settings.detector {
            self.settings.detector = detector;
            self.guide.pending_stop = Some(StopTarget::First);
        }
        if let Some(pack) = detector.pack()
            && !pack.is_installed()
        {
            self.draw_download_button(ui, Downloadable::Detector(detector));
        }
        ui.label(
            egui::RichText::new(tr(
                "Click a panel to read it, or outside the panels for the whole page.",
            ))
            .small()
            .weak(),
        );
        let cutting = self.pick.tool == super::tool::PickTool::Cut;
        let about = "Where several panels were taken for one, cut them apart by hand";
        let cut = ui.selectable_label(cutting, tr("Split panels..."));
        if cut.on_hover_text(tr(about)).clicked() {
            self.toggle_cutting(now);
        }
        ui.separator();

        let pages = if self.guide.on {
            vec![self.book.page]
        } else {
            self.visible_pages()
        };
        let mut picked = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for page in pages {
                if let Some(pick) = self.draw_map_page(ui, page) {
                    picked = Some((page, pick));
                }
                ui.add_space(8.0);
            }
        });
        // The empty space under the map counts as outside the panels too.
        let below = ui.available_size();
        if below.y > 1.0
            && ui
                .allocate_response(below, egui::Sense::click())
                .on_hover_text(tr("Show the whole page"))
                .clicked()
        {
            picked = Some((self.book.page, MapPick::WholePage));
        }
        match picked {
            Some((page, MapPick::Panel(stop))) => self.pick_stop(page, stop, now),
            Some((_, MapPick::WholePage)) => self.show_whole_page(now),
            None => {}
        }
    }

    /// Draws one page with its numbered stops; returns what the user clicked.
    fn draw_map_page(&self, ui: &mut egui::Ui, page: usize) -> Option<MapPick> {
        let Some(tex) = self.comic.textures.get(&page) else {
            ui.label(tr(format!("Page {}: loading...", page + 1)));
            return None;
        };
        let width = ui.available_width();
        let size = fit_size(tex.size_vec2(), egui::vec2(width, width * 2.0));
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let painter = ui.painter_at(rect);
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(tex.id(), rect, uv, egui::Color32::WHITE);
        if self.overlays.translation {
            self.draw_page_translation(&painter, page, rect, 2.0);
        }
        self.cover_unread(&painter, page, rect, None);
        self.filter_colors(&painter, rect);

        let Some(stops) = self.stops_for(page) else {
            painter.rect_filled(rect, 0.0, MAP_DIM);
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Detecting panels...",
                egui::FontId::proportional(14.0),
                egui::Color32::WHITE,
            );
            return None;
        };

        let pointer = response.hover_pos();
        let to_page = |pos: egui::Pos2| {
            (
                (pos.x - rect.left()) / rect.width(),
                (pos.y - rect.top()) / rect.height(),
            )
        };
        let hovered = pointer.and_then(|p| {
            let (x, y) = to_page(p);
            guided::stop_at(&stops, x, y)
        });
        let active = match self.guide.place {
            guided::Place::Panel(i)
                if self.guide.on && !self.guide.whole_page && page == self.book.page =>
            {
                Some(i)
            }
            _ => None,
        };

        if let Some(active) = active.and_then(|i| stops.get(i)) {
            dim_outside(&painter, rect, active.on_screen(rect));
        }
        for (i, stop) in stops.iter().enumerate() {
            let r = stop.on_screen(rect).shrink(1.0);
            if hovered == Some(i) {
                painter.rect_filled(
                    r,
                    0.0,
                    egui::Color32::from_rgba_unmultiplied(255, 170, 40, 50),
                );
            }
            painter.rect_stroke(
                r,
                0.0,
                egui::Stroke::new(3.0, egui::Color32::BLACK),
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                r,
                0.0,
                egui::Stroke::new(1.5, egui::Color32::WHITE),
                egui::StrokeKind::Inside,
            );
            let badge = r.left_top() + egui::vec2(11.0, 11.0);
            painter.circle_filled(badge, 9.0, egui::Color32::from_black_alpha(200));
            painter.text(
                badge,
                egui::Align2::CENTER_CENTER,
                (i + 1).to_string(),
                egui::FontId::proportional(11.0),
                egui::Color32::WHITE,
            );
        }
        if let Some(active) = active.and_then(|i| stops.get(i)) {
            painter.rect_stroke(
                active.on_screen(rect),
                0.0,
                egui::Stroke::new(3.0, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        let (pick, hint) = match hovered {
            Some(i) => (
                MapPick::Panel(i),
                format!("Page {}, panel {}", page + 1, i + 1),
            ),
            None => (MapPick::WholePage, "Show the whole page".to_owned()),
        };
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tr(hint))
            .clicked()
            .then_some(pick)
    }
}
