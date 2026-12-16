// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The reading area: drawing the pages and what goes over them.

use super::drawing::{dim_outside, to_page};
use super::tool::PickTool;
use super::{ACCENT, CbzApp, MIDDLE_ZOOM, SpreadMode};
use crate::comfort;
use crate::geometry::NormRect;
use crate::guided;
use crate::hotkeys::{self, Action, CTRL};
use crate::state::{PageNavMode, PanMode, ResumeMode};

impl CbzApp {
    pub(super) fn draw_canvas(&mut self, ui: &mut egui::Ui) {
        self.page_area = ui.max_rect().size();
        if self.library.is_open() {
            self.draw_library(ui);
            return;
        }
        if self.total_pages == 0 {
            self.draw_start_screen(ui);
            return;
        }

        if std::mem::take(&mut self.open_overview) {
            self.enter_overview(ui.ctx());
        }
        if self.overview.is_open() {
            self.draw_overview(ui);
            return;
        }
        if self.draw_page_errors(ui) {
            return;
        }

        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::CLICK | egui::Sense::DRAG);
        let pointer = self.take_pointer(ui, rect, &response);
        self.glide(ui.ctx());
        let (zoom, pan) = (self.glide.zoom(), self.glide.pan());

        let painter = ui.painter_at(rect);
        let now = Self::now(ui.ctx());
        let canvas = Canvas {
            painter: &painter,
            rect,
            now,
            zoom,
            pan,
        };
        let mut drawn = Drawn::default();
        if self.settings.depth_effect {
            // Clicks that cut something out have to hit what they point at.
            let hold = self.picking() || self.dialog_open();
            self.sway.follow(ui.ctx(), rect, hold);
        }

        let pop_clicked = self.pop_clicked(ui, &response);
        if self.guided {
            self.draw_guided_page(ui, &canvas, &response, &pointer, pop_clicked, &mut drawn);
        } else {
            self.watch_progress();
            self.look_for_long_strip();
            match self.spread_mode {
                SpreadMode::Scroll => self.draw_scroll_pages(&canvas, &mut drawn),
                SpreadMode::Single => {
                    if !self.draw_single_page(&canvas, &mut drawn) {
                        draw_loading(&painter, rect);
                    }
                }
                SpreadMode::Double => self.draw_two_pages(&canvas, &mut drawn),
            }
            self.cover_pages(ui, &canvas, &response, &pointer, pop_clicked, &drawn);
        }
        // In the guided view and with the cover, a click anywhere goes on.
        let click_zones = self.settings.page_nav_mode == PageNavMode::ClickZones
            && !self.guided
            && !self.covering();
        if click_zones && !self.picking() && !pop_clicked {
            self.handle_click_zones(ui, rect, &response, pointer.ctrl_held);
        }
        if drawn.plain.is_empty() {
            // A turned page is pinned whole.
            self.pin_turned(ui.ctx(), &drawn.turned);
        } else {
            self.pin_what_shows(ui.ctx(), rect, &drawn.plain, now);
        }
        self.frame_pin(&painter, &drawn.plain, now);
        self.draw_bubble_pop(ui, &painter, &response, &drawn.plain, now);
        for (_, page_rect) in drawn.plain.iter().chain(&drawn.turned) {
            self.filter_colors(&painter, *page_rect);
        }
        if !drawn.turned.is_empty() && (self.show_translation || self.picking()) {
            draw_turned_note(&painter, rect);
        }
        self.draw_color_filter_name(&painter, rect, now);
        self.use_picture_tool(ui, &canvas, &response, &drawn.plain, pointer.can_pan);
        let content = self.let_go_of_pan(ui, &canvas, &response, &drawn);
        self.handle_wheel(ui, rect, content.unwrap_or(rect));
        self.draw_reading_status(ui, rect);
        // Draw hover-only left/right navigation arrows on top of the canvas.
        if !click_zones {
            let still = !response.dragged() && !self.dialog_open() && !self.rest.is_asleep();
            self.draw_nav_arrows(ui, rect, still);
        }
    }

    /// No comic open: the message or the error of the last try, the comic to continue, the
    /// library and the comics read last.
    fn draw_start_screen(&mut self, ui: &mut egui::Ui) {
        self.open_overview = false;
        let rect = ui.max_rect();
        ui.vertical_centered(|ui| {
            ui.add_space((rect.height() * 0.42).max(20.0));
            let msg = self.status_msg.clone().unwrap_or_else(|| {
                format!("Drop a comic archive (.cbz, .cbr, .cb7) here or press {CTRL}+O to open")
            });
            ui.label(
                egui::RichText::new(msg)
                    .size(18.0)
                    .color(egui::Color32::LIGHT_GRAY),
            );

            if self.status_msg.is_none()
                && self.settings.resume_mode != ResumeMode::Off
                && let Some((path, page)) = self.resume_target.clone()
            {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("last comic");

                ui.add_space(16.0);
                let btn = egui::Button::new(
                    egui::RichText::new(format!("Continue reading: {name} (Page {})", page + 1))
                        .size(15.0),
                )
                .min_size(egui::vec2(0.0, 34.0));

                if ui
                    .add(btn)
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    self.open_file_at(path, page);
                }
            }
            ui.add_space(12.0);
            let library = format!(
                "Library ({})",
                hotkeys::primary_label(Action::ToggleLibrary)
            );
            if ui
                .button(library)
                .on_hover_text("Covers of all comics in your folders")
                .clicked()
            {
                self.open_library(ui.ctx());
            }
            #[cfg(feature = "online")]
            if ui
                .button("Online...")
                .on_hover_text("Find manga through Aidoku sources and save chapters to read")
                .clicked()
            {
                self.online.open = true;
            }
            if !self.history.entries.is_empty() {
                ui.add_space(20.0);
                ui.label(egui::RichText::new("Recently read").color(egui::Color32::GRAY));
                // As wide as the longest name, so the list as a whole is centred.
                let width_id = egui::Id::unique("recent_list_width");
                let width = ui.data(|d| d.get_temp(width_id)).unwrap_or(400.0_f32);
                let size = egui::vec2(width.min(rect.width()), 0.0);
                let list = ui.allocate_ui_with_layout(
                    size,
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        self.draw_history(ui, 8);
                        ui.min_rect().width()
                    },
                );
                if (list.inner - width).abs() > 1.0 {
                    ui.data_mut(|d| d.insert_temp(width_id, list.inner));
                    ui.ctx().request_repaint();
                }
            }
        });
    }

    /// If any visible page failed to decode, shows the error with a Retry button, and says so.
    fn draw_page_errors(&mut self, ui: &mut egui::Ui) -> bool {
        let failed: Vec<usize> = self
            .visible_pages()
            .into_iter()
            .filter(|idx| self.comic.page_errors.contains_key(idx))
            .collect();
        if failed.is_empty() {
            return false;
        }
        let rect = ui.max_rect();
        ui.vertical_centered(|ui| {
            ui.add_space((rect.height() * 0.42).max(20.0));
            for &idx in &failed {
                if let Some(err) = self.comic.page_errors.get(&idx) {
                    ui.colored_label(egui::Color32::LIGHT_RED, format!("Page {}: {err}", idx + 1));
                }
            }
            ui.add_space(8.0);
            if ui.button("Retry").clicked() {
                for &idx in &failed {
                    self.comic.page_errors.remove(&idx);
                }
            }
        });
        self.handle_wheel(ui, rect, rect);
        self.draw_nav_arrows(ui, rect, !self.dialog_open());
        true
    }

    /// What the pointer does to the page itself: the thumb menu, panning, wiping the cover and
    /// zooming with the middle button.
    fn take_pointer(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        response: &egui::Response,
    ) -> Pointer {
        if (response.clicked() || response.drag_started())
            && let Some(id) = ui.ctx().memory(|m| m.focused())
        {
            ui.ctx().memory_mut(|m| m.surrender_focus(id));
        }

        let ctrl_held = ui.input(|i| i.modifiers.command);
        // A finger resting on the page opens the menu around it, instead of going back.
        let thumb = self.settings.comfort.thumb_menu && !self.picking();
        if thumb
            && response.long_touched()
            && let Some(at) = response.interact_pointer_pos()
        {
            self.thumb_menu.open(at, Self::now(ui.ctx()));
        }
        let back_clicked = if thumb {
            response.clicked_by(egui::PointerButton::Secondary)
        } else {
            response.secondary_clicked()
        };
        let can_pan = match self.settings.pan_mode {
            _ if self.thumb_menu.is_open() => false,
            // In X-ray and card mode a plain drag selects an area, so panning needs Ctrl.
            _ if matches!(self.tool, PickTool::Xray | PickTool::Card | PickTool::Clip) => ctrl_held,
            _ if self.comic.picks.wiping.is_some() => false,
            _ if self.can_wipe() => ctrl_held,
            PanMode::CtrlDrag => ctrl_held,
            PanMode::Drag => true,
        };
        if response.drag_started() && !can_pan && !self.thumb_menu.is_open() && self.can_wipe() {
            // From where it was pressed, not from where that became a drag.
            self.comic.picks.wiping = ui.input(|i| i.pointer.press_origin());
        }
        if response.dragged() && can_pan {
            if !self.panning {
                // Takes hold of a page that is still moving.
                self.pan = self.glide.pan();
            }
            self.panning = true;
            self.pan += response.drag_delta();
            self.glide.carry(response.drag_delta());
        }
        if self.settings.comfort.middle_zoom
            && response.clicked_by(egui::PointerButton::Middle)
            && !self.thumb_menu.is_open()
            && let Some(at) = response.interact_pointer_pos()
        {
            if self.zoom > 1.01 {
                self.reset_view();
            } else {
                self.zoom = MIDDLE_ZOOM;
                self.bring_to_middle(at, rect);
            }
        }
        Pointer {
            ctrl_held,
            back_clicked,
            can_pan,
        }
    }

    /// The guided view: the current panel, the rest of the page dimmed, and clicks that go
    /// from panel to panel.
    fn draw_guided_page(
        &mut self,
        ui: &egui::Ui,
        canvas: &Canvas,
        response: &egui::Response,
        pointer: &Pointer,
        pop_clicked: bool,
        drawn: &mut Drawn,
    ) {
        let Canvas {
            painter,
            rect,
            now,
            zoom,
            pan,
        } = *canvas;
        self.resolve_pending_stop(now);
        self.watch_progress();
        if let Some(tex) = self.comic.textures.get(&self.current_page) {
            let view = self.animated_view(now);
            let quarters = self.quarters(self.current_page);
            let size = comfort::turned_size(tex.size_vec2(), quarters);
            let fitted = guided::page_rect_for_view(view, size, rect);
            let page_rect = egui::Rect::from_center_size(
                rect.center() + (fitted.center() - rect.center()) * zoom + pan,
                fitted.size() * zoom,
            );
            comfort::draw_page(painter, tex, page_rect, quarters);
            let plain = quarters == 0;
            if self.show_translation && plain {
                // Before the dimming, so balloons of other panels fade with them.
                self.draw_translation_overlay(ui, painter, &[(self.current_page, page_rect)]);
            }
            if plain {
                self.shift_layers(painter, self.current_page, page_rect, now);
            }
            self.cover_unread(painter, self.current_page, page_rect, None);
            if self.is_animating(now) {
                ui.ctx().request_repaint();
            } else {
                let lit = match (self.guided_place, self.stops_for(self.current_page)) {
                    (guided::Place::Panel(i), Some(stops)) if stops.get(i) == Some(&view) => {
                        guided::lit(&stops, i)
                    }
                    _ => view,
                };
                let place = lit.on_screen(page_rect);
                dim_outside(painter, rect, place);
                self.draw_ghost(painter, rect, page_rect, place, now);
                self.draw_next_arrow(painter, rect, page_rect, place, now);
            }
            drawn.push(self.current_page, page_rect, quarters);
            if self.picking() || pop_clicked {
                // Clicks ask about (or cut out) the picture instead of turning panels.
            } else if response.clicked() {
                self.guided_next(now);
            } else if pointer.back_clicked {
                self.guided_prev(now);
            }
            self.pace_overview(ui.ctx(), now);
        } else {
            draw_loading(painter, rect);
        }
    }

    /// Outside the guided view: translations, depth and the spoiler cover over the pages, and
    /// clicks that open panels under the cover or go on.
    fn cover_pages(
        &mut self,
        ui: &egui::Ui,
        canvas: &Canvas,
        response: &egui::Response,
        pointer: &Pointer,
        pop_clicked: bool,
        drawn: &Drawn,
    ) {
        let Canvas {
            painter, rect, now, ..
        } = *canvas;
        if self.show_translation {
            self.draw_translation_overlay(ui, painter, &drawn.plain);
        }
        let light = self.flashlight(ui.ctx(), rect);
        for &(page, page_rect) in &drawn.plain {
            self.shift_layers(painter, page, page_rect, now);
            self.cover_unread(painter, page, page_rect, light);
        }
        for &(page, page_rect) in &drawn.turned {
            self.cover_unread(painter, page, page_rect, None);
        }
        if self.settings.cover_scratch && self.covering() {
            self.wipe(painter, response, &drawn.plain);
        }
        if self.covering() && !self.picking() && !pop_clicked {
            if self.reveal_clicked(response, &drawn.plain) {
                // The flashlight opened the panel under it.
            } else if response.clicked() {
                self.forward(now);
            } else if pointer.back_clicked {
                self.backward(now);
            }
        }
    }

    /// Clicks and drags of the tool that is on: X-ray, a card, a clip or a cutout.
    fn use_picture_tool(
        &mut self,
        ui: &mut egui::Ui,
        canvas: &Canvas,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        can_pan: bool,
    ) {
        let Canvas { painter, rect, .. } = *canvas;
        if self.tool == PickTool::Xray {
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
                && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(pos))
            {
                let (x, y) = to_page(pos, page_rect);
                self.start_xray(page, crate::xray::Target::Point(x, y));
            }
            // Drag out an area to ask about everything inside it.
            if let Some(area) = self.drag_area(painter, response, can_pan)
                && let Some(&(page, page_rect)) =
                    drawn.iter().find(|(_, r)| r.contains(area.center()))
            {
                let (x0, y0) = to_page(area.min, page_rect);
                let (x1, y1) = to_page(area.max, page_rect);
                let area = NormRect::new(x0, y0, x1, y1);
                self.start_xray(page, crate::xray::Target::Area(area));
            }
        }
        self.draw_xray(ui, painter, drawn);
        if self.tool == PickTool::Card {
            self.handle_card_clicks(ui, painter, response, drawn, can_pan);
        }
        if self.tool == PickTool::Clip {
            self.handle_clip_clicks(ui, painter, response, drawn, can_pan);
        }
        if self.tool == PickTool::Extract {
            self.handle_extract_clicks(ui, response, drawn, can_pan);
            for &(page, page_rect) in drawn {
                self.cutouts
                    .draw_on_page(ui.ctx(), painter, page, page_rect);
            }
            if let Some((_, _, _, _, spot)) = self.comic.picks.extract_pending {
                painter.circle_filled(spot, 6.0, ACCENT);
                ui.ctx().request_repaint();
            }
            let hint = self.extract_error.clone().unwrap_or_else(|| {
                "Extract: click an object · Shift+click adds to it · right-click removes a part · Esc to stop".into()
            });
            painter.text(
                rect.center_top() + egui::vec2(0.0, 14.0),
                egui::Align2::CENTER_TOP,
                hint,
                egui::FontId::proportional(14.0),
                if self.extract_error.is_some() {
                    egui::Color32::LIGHT_RED
                } else {
                    ACCENT
                },
            );
        }
    }

    /// A page let go of while it moved glides on, as far as there is room. Returns where the
    /// pages will have come to rest, for the wheel to know the edges.
    fn let_go_of_pan(
        &mut self,
        ui: &egui::Ui,
        canvas: &Canvas,
        response: &egui::Response,
        drawn: &Drawn,
    ) -> Option<egui::Rect> {
        let Canvas {
            rect,
            now,
            zoom,
            pan,
            ..
        } = *canvas;
        let mut all = drawn.plain.iter().chain(&drawn.turned);
        let content = if self.guided {
            // A panel still sliding in has no edges to scroll to yet.
            all.next()
                .filter(|_| !self.is_animating(now))
                .map(|&(_, page_rect)| self.view_to.on_screen(page_rect))
        } else {
            all.map(|&(_, r)| r).reduce(|a, b| a.union(b))
        };
        // Where it will have come to rest.
        let content = content.map(|now| {
            let grown = self.zoom / zoom;
            let center = rect.center() + (now.center() - rect.center() - pan) * grown + self.pan;
            egui::Rect::from_center_size(center, now.size() * grown)
        });
        if self.panning && !response.dragged() {
            self.panning = false;
            if self.settings.comfort.smooth
                && let Some(content) = content
            {
                let speed = ui.input(|i| i.pointer.velocity());
                let room = [
                    content.right() - rect.right(),
                    rect.left() - content.left(),
                    content.bottom() - rect.bottom(),
                    rect.top() - content.top(),
                ];
                self.pan += self.glide.let_go(speed, room);
                ui.ctx().request_repaint();
            }
        }
        content
    }

    fn draw_nav_arrows(&mut self, ui: &mut egui::Ui, rect: egui::Rect, allow_hover: bool) {
        if !allow_hover || self.total_pages <= 1 {
            return;
        }
        let Some(pos) = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()))
        else {
            return;
        };
        if !rect.contains(pos) {
            return;
        }

        let zone_w = 90.0_f32.min(rect.width() * 0.2);
        let now = Self::now(ui.ctx());
        let (can_left, can_right) = self.can_navigate_sides();

        // Left edge hover zone
        if can_left && pos.x <= rect.left() + zone_w {
            let center = egui::pos2(rect.left() + 36.0, rect.center().y);
            if draw_arrow_button(ui.ctx(), center, true, "nav_left_overlay") {
                self.navigate_left(now);
            }
        }

        // Right edge hover zone
        if can_right && pos.x >= rect.right() - zone_w {
            let center = egui::pos2(rect.right() - 36.0, rect.center().y);
            if draw_arrow_button(ui.ctx(), center, false, "nav_right_overlay") {
                self.navigate_right(now);
            }
        }
    }
}

/// What a frame draws with: where, when, and the zoom and pan of the glide at this moment.
#[derive(Clone, Copy)]
pub(super) struct Canvas<'a> {
    pub(super) painter: &'a egui::Painter,
    pub(super) rect: egui::Rect,
    now: f64,
    pub(super) zoom: f32,
    pub(super) pan: egui::Vec2,
}

/// What the pointer did on the page in this frame.
struct Pointer {
    ctrl_held: bool,
    back_clicked: bool,
    can_pan: bool,
}

/// Where the pages were drawn on screen: as they are, and turned (which nothing but the
/// cover can be drawn on).
#[derive(Default)]
pub(super) struct Drawn {
    pub(super) plain: Vec<(usize, egui::Rect)>,
    pub(super) turned: Vec<(usize, egui::Rect)>,
}

impl Drawn {
    pub(super) fn push(&mut self, page: usize, place: egui::Rect, quarters: u8) {
        let pages = if quarters == 0 {
            &mut self.plain
        } else {
            &mut self.turned
        };
        pages.push((page, place));
    }
}

/// Translation and the picture tools can't work on a turned page.
fn draw_turned_note(painter: &egui::Painter, rect: egui::Rect) {
    let galley = painter.layout_no_wrap(
        format!(
            "Translation and the tools for pictures need a page that is not turned ({} turns it)",
            hotkeys::primary_label(Action::TurnPage)
        ),
        egui::FontId::proportional(14.0),
        ACCENT,
    );
    let size = galley.size() + egui::vec2(16.0, 8.0);
    let place = egui::Align2::CENTER_BOTTOM.align_size_within_rect(size, rect.shrink(10.0));
    painter.rect_filled(place, 4.0, egui::Color32::from_black_alpha(200));
    painter.galley(place.min + egui::vec2(8.0, 4.0), galley, ACCENT);
}

pub(super) fn draw_loading(painter: &egui::Painter, rect: egui::Rect) {
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Loading page...",
        egui::FontId::proportional(16.0),
        egui::Color32::GRAY,
    );
}

fn draw_arrow_button(ctx: &egui::Context, center: egui::Pos2, point_left: bool, id: &str) -> bool {
    let radius = 24.0;
    let top_left = egui::pos2(center.x - radius, center.y - radius);

    egui::Area::new(egui::Id::unique(id))
        .order(egui::Order::Foreground)
        .fixed_pos(top_left)
        .show(ctx, |ui| {
            let (btn_rect, resp) = ui
                .allocate_exact_size(egui::vec2(radius * 2.0, radius * 2.0), egui::Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let c = btn_rect.center();

            let bg = if resp.hovered() {
                egui::Color32::from_black_alpha(200)
            } else {
                egui::Color32::from_black_alpha(130)
            };
            let fg = egui::Color32::from_gray(235);

            let painter = ui.painter();
            painter.circle_filled(c, radius, bg);

            // Draw a crisp vector chevron (< or >)
            let dir = if point_left { -1.0 } else { 1.0 };
            let tip = egui::pos2(c.x + dir * 5.0, c.y);
            let top = egui::pos2(c.x - dir * 4.0, c.y - 9.0);
            let bot = egui::pos2(c.x - dir * 4.0, c.y + 9.0);
            let stroke = egui::Stroke::new(2.5, fg);

            painter.line_segment([top, tip], stroke);
            painter.line_segment([tip, bot], stroke);

            resp.clicked()
        })
        .inner
}
