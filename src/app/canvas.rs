// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The reading area: drawing the pages and what goes over them.

use super::CbzApp;
use super::arrival::Start;
#[cfg(feature = "online")]
use super::dialogs::Dialog;
use super::drawing::ACCENT;
use super::drawing::{draw_tool_hint, to_page};
use super::groups::SpreadMode;
use super::tool::PickTool;
use crate::geometry::NormRect;
use crate::hotkeys::{self, Action, CTRL};
use crate::lang::tr;
use crate::state::{PageNavMode, PanMode, ResumeMode};

/// How close the middle mouse button brings a page.
const MIDDLE_ZOOM: f32 = 2.0;

impl CbzApp {
    pub(super) fn draw_canvas(&mut self, ui: &mut egui::Ui) {
        self.page_area = ui.max_rect().size();
        self.page_middle = Some(ui.max_rect().center());
        self.open_beside();
        if !self.library.is_open() {
            // Here Esc is looked after with the other keys.
            self.library.draw_details(ui, false, &self.history);
        }
        if self.library.is_open() {
            self.draw_library(ui);
            return;
        }
        if self.book.pages == 0 {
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
        let (zoom, pan) = (self.camera.glide.zoom(), self.camera.glide.pan());

        let painter = ui.painter_at(rect);
        let now = Self::now(ui.ctx());
        let canvas = Canvas {
            painter: &painter,
            rect,
            now,
            zoom,
            pan,
            background: self.settings.comfort.background(),
        };
        let mut drawn = Drawn::default();
        // A click beside an open menu only closes it, as one on the introduction does.
        let introducing = self.is_introducing();
        let only_closes =
            egui::Popup::is_any_open(ui.ctx()) || introducing || self.aids.just_introduced;
        if self.settings.depth_effect {
            // Clicks that cut something out have to hit what they point at.
            let hold = self.pick.is_on() || self.dialog_open();
            self.effects.sway.follow(ui.ctx(), rect, hold);
        }

        let read_clicked = self.read_aloud_clicked(ui, &response);
        let pop_clicked = read_clicked || only_closes || self.pop_clicked(ui, &response);
        if self.guide.on {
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
            && !self.guide.on
            && !self.covering();
        if click_zones && !self.pick.is_on() && !pop_clicked {
            self.handle_click_zones(ui, rect, &response, pointer.ctrl_held);
        }
        if drawn.plain.is_empty() {
            // A turned page is pinned whole.
            self.pin_turned(ui.ctx(), &drawn.turned);
        } else {
            self.pin_what_shows(ui.ctx(), rect, &drawn.plain, now);
        }
        self.frame_pin(&painter, &drawn.plain, rect, now);
        self.draw_bubble_pop(ui, &painter, &response, &drawn.plain, now);
        self.read_aloud(ui.ctx(), &response, &drawn.plain, read_clicked);
        if let Some(area) = self.draw_curl(&canvas, &drawn) {
            self.filter_colors(&painter, area);
        } else {
            for (_, page_rect) in drawn.plain.iter().chain(&drawn.turned) {
                self.filter_colors(&painter, *page_rect);
            }
        }
        if !drawn.turned.is_empty() && (self.overlays.translation || self.pick.is_on()) {
            draw_turned_note(&painter, rect);
        }
        self.draw_color_filter_name(&painter, rect, now);
        self.use_picture_tool(ui, &canvas, &response, &drawn.plain, pointer.can_pan);
        let content = self.let_go_of_pan(ui, &canvas, &response, &drawn);
        self.handle_wheel(ui, rect, content.unwrap_or(rect));
        self.draw_reading_status(ui, rect);
        // In the guided view and under the cover, a right click may go back instead.
        let pages = drawn.plain.iter().chain(&drawn.turned);
        let at = response.interact_pointer_pos();
        let under = pages
            .clone()
            .find(|(_, place)| at.is_some_and(|at| place.contains(at)));
        let asked = pointer.back_clicked
            && !(self.settings.comfort.right_click_back && (self.guide.on || self.covering()))
            && !self.pick.is_on()
            && !self.dialog_open()
            && !introducing;
        let asked = asked.then(|| under.map_or(self.book.page, |(page, _)| *page));
        if let (Some(page), Some(at)) = (asked, at) {
            let place = drawn.plain.iter().find(|(shown, _)| *shown == page);
            self.page_menu.spot = place.map(|(_, place)| to_page(at, *place));
        }
        self.draw_page_menu(&response, asked);
        self.dim(&painter, rect);
        self.draw_corner_number(&canvas);
        if introducing {
            self.draw_introduction(ui, rect);
        }
        // Draw hover-only left/right navigation arrows on top of the canvas.
        if !click_zones {
            let still = !response.dragged() && !self.dialog_open() && !self.aids.rest.is_asleep();
            self.draw_nav_arrows(ui, rect, still);
        }
    }

    /// No comic open: the message or the error of the last try, the comic to continue, the
    /// library and the comics read last.
    fn draw_start_screen(&mut self, ui: &mut egui::Ui) {
        self.open_overview = false;
        let rect = ui.max_rect();
        // For the large button, unless another one was reached with Tab.
        let enter = !self.dialog_open()
            && !self.settings_ui.open
            && ui.memory(|m| m.focused().is_none())
            && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.vertical_centered(|ui| {
            ui.add_space((rect.height() * 0.42).max(20.0));
            let msg = self.chrome.status.clone().unwrap_or_else(|| {
                format!(
                    "Drop a comic (.cbz, .cbr, .cb7, .pdf, .epub) here or press {CTRL}+O to open"
                )
            });
            ui.label(
                egui::RichText::new(tr(msg))
                    .size(18.0)
                    .color(egui::Color32::LIGHT_GRAY),
            );

            if self.book.opening.is_some() {
                // Only for the moment until its first page is there.
                return;
            }
            if self.book.failed.is_some()
                && let Some((path, _)) = &self.comic.next_comic
            {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                let next = format!(
                    "Next: {name} ({})",
                    hotkeys::primary_label(Action::NextComic)
                );
                ui.add_space(12.0);
                if ui
                    .button(egui::RichText::new(tr(next)).size(15.0))
                    .clicked()
                {
                    self.open_next_comic();
                }
            }

            let mut going_on = false;
            if self.chrome.status.is_none()
                && self.settings.resume_mode != ResumeMode::Off
                && let Some((path, page)) = self.book.resume_target.clone()
            {
                going_on = true;
                // Read to the end: what comes after it is known once its folder was looked at.
                let finished = page > 0 && self.history.start_of(&path) == 0;
                let next = self.shelf.following(&path).filter(|_| finished);
                if let Some(next) = next.map(std::path::Path::to_owned) {
                    let name = next.file_stem().unwrap_or_default().to_string_lossy();
                    let button = egui::RichText::new(tr(format!("Next: {name}"))).size(15.0);
                    let button = egui::Button::new(button).min_size(egui::vec2(0.0, 34.0));
                    ui.add_space(16.0);
                    let button = ui.add(button).on_hover_text(next.display().to_string());
                    if button.clicked() {
                        self.approach(next, Start::PlaceOrAgain, None);
                        return;
                    }
                }
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("last comic");

                ui.add_space(16.0);
                let btn = egui::Button::new(
                    egui::RichText::new(tr(if finished {
                        format!("Read again: {name}")
                    } else {
                        format!("Continue reading: {name} (Page {})", page + 1)
                    }))
                    .size(15.0),
                )
                .min_size(egui::vec2(0.0, 34.0));

                if ui
                    .add(btn)
                    .on_hover_text(path.display().to_string())
                    .clicked()
                    || enter
                {
                    let page = if finished { 0 } else { page };
                    self.approach(path, Start::Page(page), None);
                }
            }
            ui.add_space(12.0);
            // The large button, unless there is a comic to go on with.
            let first = !going_on;
            let open = format!("Open a comic... ({})", hotkeys::primary_label(Action::Open));
            let open = if first {
                let text = egui::RichText::new(tr(open)).size(18.0).strong();
                egui::Button::new(text).min_size(egui::vec2(260.0, 48.0))
            } else {
                egui::Button::new(tr(open))
            };
            if ui.add(open).clicked() || (first && enter) {
                self.pick_file();
            }
            let library = format!(
                "Library ({})",
                hotkeys::primary_label(Action::ToggleLibrary)
            );
            if ui
                .button(tr(library))
                .on_hover_text(tr("Covers of all comics in your folders"))
                .clicked()
            {
                self.open_library(ui.ctx());
            }
            if !self.settings.library.folders.is_empty()
                && ui
                    .button(tr("Other devices..."))
                    .on_hover_text(tr(
                        "Read your comics on a TV, tablet, phone or e-reader at home",
                    ))
                    .clicked()
            {
                self.toggle_devices(ui.ctx());
            }
            #[cfg(feature = "online")]
            if !crate::lock::is_locked()
                && ui
                    .button(tr("Online..."))
                    .on_hover_text(tr(
                        "Find manga through Aidoku sources and save chapters to read",
                    ))
                    .clicked()
            {
                self.open_dialog(Dialog::Online);
            }
            if self.history.recent().next().is_some() {
                ui.add_space(20.0);
                ui.label(egui::RichText::new(tr("Recently read")).color(egui::Color32::GRAY));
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
        // Legible whatever the color around the page is.
        ui.painter()
            .rect_filled(rect, 0.0, super::drawing::CANVAS_COLOR);
        ui.vertical_centered(|ui| {
            ui.add_space((rect.height() * 0.42).max(20.0));
            for &idx in &failed {
                if let Some(err) = self.comic.page_errors.get(&idx) {
                    ui.colored_label(
                        egui::Color32::LIGHT_RED,
                        tr(format!("Page {}: {err}", idx + 1)),
                    );
                }
            }
            ui.add_space(8.0);
            if ui.button(tr("Retry")).clicked() {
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
        let thumb = self.settings.comfort.thumb_menu && !self.pick.is_on();
        if thumb
            && response.long_touched()
            && let Some(at) = response.interact_pointer_pos()
        {
            self.aids.thumb_menu.open(at, Self::now(ui.ctx()));
        }
        let back_clicked = if thumb {
            response.clicked_by(egui::PointerButton::Secondary)
        } else {
            response.secondary_clicked()
        };
        let pulls = self.pull_page(ui, response);
        let can_pan = match self.settings.pan_mode {
            // The page is turned by hand instead.
            _ if pulls => false,
            _ if self.aids.thumb_menu.is_open() => false,
            // In X-ray and card mode a plain drag selects an area, so panning needs Ctrl.
            _ if matches!(
                self.pick.tool,
                PickTool::Xray | PickTool::Card | PickTool::Clip | PickTool::Pin
            ) =>
            {
                ctrl_held
            }
            _ if self.comic.picks.wiping.is_some() => false,
            _ if self.can_wipe() => ctrl_held,
            // There is nothing else a drag could mean on a page larger than the window.
            PanMode::CtrlDrag => ctrl_held || self.camera.beyond.is_some() || self.in_strip(),
            PanMode::Drag => true,
        };
        if response.drag_started() && !can_pan && !self.aids.thumb_menu.is_open() && self.can_wipe()
        {
            // From where it was pressed, not from where that became a drag.
            self.comic.picks.wiping = ui.input(|i| i.pointer.press_origin());
        }
        if response.dragged() && can_pan {
            if !self.camera.panning {
                // Takes hold of a page that is still moving.
                self.camera.pan = self.camera.glide.pan();
            }
            self.camera.panning = true;
            self.camera.pan += response.drag_delta();
            self.camera.glide.carry(response.drag_delta());
        }
        if self.settings.comfort.middle_zoom
            && response.clicked_by(egui::PointerButton::Middle)
            && !self.aids.thumb_menu.is_open()
            && let Some(at) = response.interact_pointer_pos()
        {
            if self.camera.zoom > 1.01 {
                self.reset_view();
            } else {
                self.camera.zoom = MIDDLE_ZOOM;
                self.camera.spot = true;
                self.camera.bring_to_middle(at, rect);
            }
        }
        Pointer {
            ctrl_held,
            back_clicked,
            can_pan,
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
        if self.overlays.translation {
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
        if self.covering() && !self.pick.is_on() && !pop_clicked {
            if self.reveal_clicked(response, &drawn.plain) {
                // The flashlight opened the panel under it.
            } else if response.clicked() {
                self.forward(now);
            } else if pointer.back_clicked && self.settings.comfort.right_click_back {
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
        if self.pick.tool == PickTool::Xray {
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
            self.mark_chosen(painter, drawn);
            if let Some((page, panel)) = self.pick.by_keys.filter(|_| self.pick.entered) {
                self.start_xray(page, crate::xray::Target::Area(panel));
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
            if self.comic.picks.xray_popup.is_none() {
                let hint = "X-ray: click a panel or an object · drag over an area · Tab and Enter: by keys · Esc to stop";
                draw_tool_hint(painter, rect, hint, false);
            }
        }
        self.draw_xray(ui, painter, drawn);
        if self.pick.tool == PickTool::Card {
            self.handle_card_clicks(ui, painter, response, drawn, can_pan);
        }
        if self.pick.tool == PickTool::Clip {
            self.handle_clip_clicks(ui, painter, response, drawn, can_pan);
        }
        if self.pick.tool == PickTool::Cut {
            self.handle_cuts(ui, painter, response, drawn);
        }
        if self.pick.tool == PickTool::Pin {
            self.handle_pin_clicks(ui, painter, response, drawn, can_pan);
        }
        if self.pick.tool == PickTool::Extract {
            self.handle_extract_clicks(ui, painter, response, drawn, can_pan);
            let hint = self.pick.extract_error.clone().unwrap_or_else(|| {
                "Extract: rest the pointer on an object to see its outline, click to cut it out · \
                 Shift+click adds to it · right-click removes a part · Esc to stop"
                    .into()
            });
            draw_tool_hint(painter, rect, &hint, self.pick.extract_error.is_some());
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
        let content = if self.guide.on {
            // A panel still sliding in has no edges to scroll to yet.
            all.next()
                .filter(|_| !self.view.is_moving(now))
                .map(|&(_, page_rect)| self.view.to.on_screen(page_rect))
        } else {
            all.map(|&(_, r)| r).reduce(|a, b| a.union(b))
        };
        // Where it will have come to rest.
        let content = content.map(|now| {
            let grown = self.camera.zoom / zoom;
            let center =
                rect.center() + (now.center() - rect.center() - pan) * grown + self.camera.pan;
            egui::Rect::from_center_size(center, now.size() * grown)
        });
        self.camera.beyond = content
            .filter(|c| c.width() > rect.width() + 1.0 || c.height() > rect.height() + 1.0)
            .map(|c| c.translate(-rect.min.to_vec2()));
        if self.camera.panning && !response.dragged() {
            self.camera.panning = false;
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
                self.camera.pan += self.camera.glide.let_go(speed, room);
                ui.ctx().request_repaint();
            }
        }
        content
    }

    fn draw_nav_arrows(&mut self, ui: &mut egui::Ui, rect: egui::Rect, allow_hover: bool) {
        if !allow_hover || self.slider.dragging || self.book.pages <= 1 {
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
    pub(super) now: f64,
    pub(super) zoom: f32,
    pub(super) pan: egui::Vec2,
    /// The color around the pages.
    pub(super) background: egui::Color32,
}

/// What the pointer did on the page in this frame.
pub(super) struct Pointer {
    ctrl_held: bool,
    pub(super) back_clicked: bool,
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
    let font = egui::FontId::proportional(16.0);
    let galley = painter.layout_no_wrap(tr("Loading page..."), font, egui::Color32::GRAY);
    // Legible on any color around the page.
    let size = galley.size() + egui::vec2(20.0, 10.0);
    let place = egui::Align2::CENTER_CENTER.anchor_size(rect.center(), size);
    painter.rect_filled(place, 4.0, super::drawing::CANVAS_COLOR);
    painter.galley(
        place.min + egui::vec2(10.0, 5.0),
        galley,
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
