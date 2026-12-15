// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Keys, the mouse wheel and clicks on the sides of the page.

use super::{ACCENT, CbzApp, SpreadMode};
use crate::archive::is_supported_archive;
use crate::hotkeys::{self, Action};

impl CbzApp {
    pub(super) fn handle_input(&mut self, ctx: &egui::Context) {
        // Drag-and-drop a CBZ anywhere onto the window.
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(path) = dropped
            .into_iter()
            .map(|f| f.path().to_path_buf())
            .find(|p| is_supported_archive(p))
        {
            self.open_file(path);
        }

        if self.pins.typing() {
            // Keys are letters of a note.
            return;
        }
        let actions = hotkeys::poll_actions(ctx, self.rtl_mode);

        // If a dialog is open, let Esc close them and pause page hotkeys.
        if self.dialog_open() {
            if actions.contains(&Action::Escape) || actions.contains(&Action::TogglePinboard) {
                self.pins.close();
            }
            if actions.contains(&Action::Escape) || actions.contains(&Action::ToggleReading) {
                self.habits.open = false;
                self.pins.close();
            }
            if actions.contains(&Action::Escape) {
                self.show_about = false;
                self.show_settings = false;
                #[cfg(feature = "online")]
                {
                    self.online.open = false;
                }
            }
            if actions.contains(&Action::ToggleAbout) {
                self.show_about = !self.show_about;
                self.show_settings = false;
                self.habits.open = false;
                self.pins.close();
            }
            if actions.contains(&Action::ToggleSettings) {
                self.show_settings = !self.show_settings;
                self.show_about = false;
                self.habits.open = false;
                self.pins.close();
            }
            return;
        }
        if self.show_settings {
            if actions.contains(&Action::ToggleSettings) {
                self.show_settings = false;
                return;
            }
            if actions.contains(&Action::Escape) {
                if self.settings_search.is_empty() {
                    self.show_settings = false;
                } else {
                    self.settings_search.clear();
                }
                return;
            }
            if ctx.memory(|m| m.focused().is_some()) {
                // Keys are letters of a field, or move a slider.
                return;
            }
        }

        if self.library.is_open() {
            // Letters go to its filter; it looks after the other keys itself.
            for action in actions {
                match action {
                    Action::Open => self.pick_file(),
                    Action::ToggleSettings => self.show_settings = true,
                    Action::ToggleAbout => {
                        self.show_settings = false;
                        self.show_about = true;
                    }
                    Action::ToggleFullscreen if ctx.input(|i| i.key_pressed(egui::Key::F11)) => {
                        self.toggle_fullscreen(ctx);
                    }
                    _ => {}
                }
            }
            return;
        }

        if self.overview.is_open() {
            self.handle_overview_keys(ctx, &actions);
        } else if self.settings.bubble_pop
            && self.total_pages > 0
            && !self.picking()
            && !self.show_settings
            && ctx.memory(|m| m.focused().is_none())
        {
            let tab = |mods| ctx.input_mut(|i| i.consume_key(mods, egui::Key::Tab));
            let back = tab(egui::Modifiers::SHIFT);
            if back || tab(egui::Modifiers::NONE) {
                // Or else it would go to the buttons of the toolbar too.
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                self.comic.picks.pops.ask_step(back, Self::now(ctx));
            }
        }
        let in_overview = self.overview.is_open();
        let now = Self::now(ctx);
        for action in actions {
            // The rest is about the page being read.
            if in_overview
                && !matches!(
                    action,
                    Action::Open
                        | Action::ToggleRtl
                        | Action::ToggleHud
                        | Action::ToggleFullscreen
                        | Action::ToggleSettings
                        | Action::ToggleAbout
                        | Action::ToggleReading
                        | Action::TogglePinboard
                        | Action::ToggleLibrary
                        | Action::NextColorFilter
                )
            {
                continue;
            }
            match action {
                Action::Open => self.pick_file(),
                Action::NextPage => self.forward(now),
                Action::PrevPage => self.backward(now),
                Action::FirstPage => self.jump_to_page(0),
                Action::LastPage if self.total_pages > 0 => self.jump_to_page(self.total_pages - 1),
                Action::LastPage => {}
                Action::ToggleSpread if self.guided => {}
                Action::ToggleSpread => self.toggle_spread_mode(),
                Action::ToggleGuided => self.toggle_guided(),
                Action::TogglePanelMap => self.show_panel_map = !self.show_panel_map,
                Action::ToggleTranslation => self.show_translation = !self.show_translation,
                Action::ToggleXray => self.toggle_xray(),
                Action::ToggleExtract => self.toggle_extract(),
                Action::ToggleCard => self.toggle_card(),
                Action::ToggleClip => self.toggle_clip(),
                Action::NextColorFilter => {
                    self.settings.color_filter = self.settings.color_filter.next();
                    self.color_filter_changed = Some(now);
                }
                Action::ToggleCover => {
                    self.settings.cover_unread = !self.settings.cover_unread;
                }
                Action::ToggleBubblePop => {
                    self.settings.bubble_pop = !self.settings.bubble_pop;
                }
                Action::ToggleDepth => {
                    self.settings.depth_effect = !self.settings.depth_effect;
                }
                Action::ToggleRtl => {
                    self.rtl_mode = !self.rtl_mode;
                    self.rtl_from_comic = false;
                }
                Action::ToggleHud => self.toggle_hud(),
                Action::ToggleFullscreen => self.toggle_fullscreen(ctx),
                Action::ToggleSettings => {
                    self.show_settings = true;
                    self.show_about = false;
                }
                Action::ToggleAbout => {
                    self.show_settings = false;
                    self.show_about = true;
                }
                Action::ToggleReading => self.open_habits(),
                Action::ToggleOverview => self.toggle_overview(),
                Action::Pin => self.ask_for_pin(),
                Action::TogglePinboard => self.open_pinboard(),
                Action::ToggleLibrary => self.open_library(ctx),
                Action::NextComic => self.open_next_comic(),
                Action::TurnPage => self.turn_page(ctx),
                Action::JumpBack => self.jump_back(false),
                Action::JumpOnwards => self.jump_back(true),
                Action::Escape => {
                    if self.dragging_slider {
                        self.scrub_cancelled = true;
                    } else if self.pins.close_popup() {
                        // Only the question for a note goes away.
                    } else if self.thumb_menu.close() {
                        // Only the menu goes away.
                    } else if self.comic.picks.pops.close() {
                        // Only the balloon goes back.
                    } else if self.comic.past_the_end {
                        self.comic.past_the_end = false;
                    } else if self.comic.picks.xray_popup.is_some()
                        && !self.settings.windows.xray.own
                    {
                        self.comic.picks.xray_popup = None;
                    } else if self.card_mode {
                        self.card_mode = false;
                    } else if self.clip_mode {
                        self.clip_mode = false;
                    } else if self.extract_mode {
                        self.extract_mode = false;
                    } else if self.xray_mode {
                        self.xray_mode = false;
                    } else if self.is_fullscreen(ctx) {
                        self.set_fullscreen(ctx, false);
                    } else if let Some(id) = ctx.memory(|m| m.focused()) {
                        ctx.memory_mut(|m| m.surrender_focus(id));
                    } else if self.guided {
                        self.exit_guided();
                    } else {
                        self.reset_view();
                    }
                }
            }
        }

        let zoom_delta = ctx.input(|i| i.zoom_delta());
        if !in_overview && (zoom_delta - 1.0).abs() > f32::EPSILON {
            self.apply_zoom(zoom_delta);
        }
    }

    pub(super) fn handle_click_zones(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        response: &egui::Response,
        ctrl_held: bool,
    ) {
        if self.total_pages <= 1
            || self.dialog_open()
            || self.dragging_slider
            || ctrl_held
            || response.dragged()
            || response.drag_stopped()
        {
            return;
        }

        // Left 35% and right 35% flip pages; middle 30% stays neutral.
        let zone_w = rect.width() * 0.35;
        let (can_left, can_right) = self.can_navigate_sides();
        let in_left = |pos: egui::Pos2| can_left && pos.x <= rect.left() + zone_w;
        let in_right = |pos: egui::Pos2| can_right && pos.x >= rect.right() - zone_w;

        if response
            .hover_pos()
            .is_some_and(|pos| in_left(pos) || in_right(pos))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let now = Self::now(ui.ctx());
            if in_left(pos) {
                self.navigate_left(now);
            } else if in_right(pos) {
                self.navigate_right(now);
            }
        }
    }

    /// Mouse wheel over the page: scrolls a zoomed-in page (or panel) up to its edge, then
    /// turns to the next or previous one. `content` is where that page or panel is drawn.
    pub(super) fn handle_wheel(&mut self, ui: &egui::Ui, rect: egui::Rect, content: egui::Rect) {
        if self.dialog_open() || !ui.rect_contains_pointer(rect) {
            return;
        }
        let now = Self::now(ui.ctx());
        let smooth = ui.input(|i| i.smooth_scroll_delta().y);
        let lines = ui.input(|i| crate::wheel::lines(&i.events));
        if self.spread_mode == SpreadMode::Scroll && !self.guided {
            // The wheel only ever scrolls the strip; it never turns a page.
            if smooth != 0.0 {
                self.scroll_by(-smooth, self.scroll_width(rect));
                ui.ctx().request_repaint();
            }
            return;
        }
        let direction = if lines != 0.0 { lines } else { smooth };
        let room = if direction < 0.0 {
            content.bottom() - rect.bottom()
        } else {
            rect.top() - content.top()
        };
        if direction != 0.0 && room > 1.0 {
            self.pan.y += smooth.clamp(-room, room);
            if self.settings.comfort.edge_stop {
                self.wheel.hold_until_rest(now);
            } else {
                self.wheel.hold(now);
            }
            ui.ctx().request_repaint();
            return;
        }
        // Panels of a new page are still being found: wait instead of skipping the page.
        if self.guided && self.pending_stop.is_some() {
            return;
        }
        match self.wheel.turn(lines, now) {
            Some(crate::wheel::Turn::Next) => self.forward(now),
            Some(crate::wheel::Turn::Previous) => self.backward(now),
            None => {
                self.draw_edge_stop(ui, rect, content, now);
                return;
            }
        }
        ui.ctx().request_repaint();
    }

    /// Shows with a line at the edge of the window that scrolling was stopped there.
    fn draw_edge_stop(&self, ui: &egui::Ui, rect: egui::Rect, content: egui::Rect, now: f64) {
        const SECONDS: f64 = 0.5;
        let Some(since) = self.wheel.stopped().map(|at| now - at) else {
            return;
        };
        if since >= SECONDS {
            return;
        }
        let below = (content.bottom() - rect.bottom()).abs() < (content.top() - rect.top()).abs();
        let line = if below {
            rect.with_min_y(rect.bottom() - 4.0)
        } else {
            rect.with_max_y(rect.top() + 4.0)
        };
        let faded = (1.0 - since / SECONDS) as f32;
        ui.painter_at(rect)
            .rect_filled(line, 0.0, ACCENT.gamma_multiply(faded));
        ui.ctx().request_repaint();
    }
}
