// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Keys, the mouse wheel and clicks on the sides of the page.

use super::CbzApp;
use super::dialogs::Dialog;
use super::drawing::ACCENT;
use super::tool::PickTool;
use crate::archive::is_supported_archive;
use crate::hotkeys::{self, Action, CTRL};

impl CbzApp {
    pub(super) fn handle_input(&mut self, ctx: &egui::Context) {
        self.aids.just_introduced = false;
        // Drag-and-drop a CBZ anywhere onto the window.
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        self.take_dropped(
            ctx,
            dropped.iter().map(|f| f.path().to_path_buf()).collect(),
        );

        if self.is_asking() || self.take_own_key(ctx) {
            // A question looks after its own keys.
            return;
        }
        let naming = self.looks.open && !self.dialog_open() && ctx.text_edit_focused();
        if self.pins.typing() || self.slider.typed.is_some() || naming {
            // Keys are letters of a note or of a style's name, or a page to go to.
            return;
        }
        // A key does what it is for as well.
        if self.is_introducing() {
            self.close_introduction(ctx);
        }
        if self.pick.tool == PickTool::Extract && !ctx.text_edit_focused() {
            let press = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key));
            if press(egui::Key::Z) {
                self.studios.cutouts.undo();
            } else if press(egui::Key::Y) {
                self.studios.cutouts.redo();
            }
        }
        let mut actions = hotkeys::poll_actions(ctx, self.direction.rtl());
        if actions.contains(&Action::Quit) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if egui::Popup::is_any_open(ctx) {
            // Esc only closes the menu, which does that itself.
            actions.retain(|action| *action != Action::Escape);
        }
        if actions.contains(&Action::Escape) && self.chrome.notice.take().is_some() {
            take_escape(ctx);
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && !self.enter_is_for_page(ctx) {
            actions.retain(|action| *action != Action::ToggleFullscreen);
        }
        // If a dialog is open, let Esc close them and pause page hotkeys.
        if self.dialog_open() {
            self.keys_in_dialog(ctx, &actions);
            return;
        }
        if self.settings_ui.open && self.keys_in_settings(ctx, &actions) {
            return;
        }

        if self.library.is_open() {
            self.keys_in_library(ctx, actions);
            return;
        }

        if actions.contains(&Action::Escape) && self.library.close_details() {
            return;
        }

        if ctx.text_edit_focused() {
            // The keys are letters of a field in some window over the page.
            actions.retain(|action| *action == Action::Escape);
        }

        if self.overview.is_leaving() && !actions.is_empty() {
            // The key is for the page that is coming.
            self.overview.close();
        }
        if self.overview.is_open() {
            // What is pressed after the key that closes it is for the page too.
            let closes = |a: &Action| matches!(a, Action::Escape | Action::ToggleOverview);
            let rest = actions.iter().position(closes).map(|at| at + 1);
            let rest = actions.split_off(rest.unwrap_or(actions.len()));
            self.handle_overview_keys(ctx, &actions);
            if !rest.is_empty() {
                self.overview.close();
                actions = rest;
            }
        } else if self.settings.bubble_pop
            && self.book.pages > 0
            && !self.pick.is_on()
            && !self.settings_ui.open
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
        self.pick_by_keys(ctx, in_overview);
        if !in_overview {
            self.riffle_keys(ctx);
            self.riffle_on(ctx);
            self.scroll_keys(ctx);
        }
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
                        | Action::Find
                        | Action::ToggleReading
                        | Action::Incognito
                        | Action::TogglePinboard
                        | Action::ToggleLibrary
                        | Action::ToggleDevices
                        | Action::NextColorFilter
                )
            {
                continue;
            }
            self.do_action(ctx, action);
        }

        let zoom_delta = ctx.input(|i| i.zoom_delta());
        if !in_overview && (zoom_delta - 1.0).abs() > f32::EPSILON {
            self.zoom_at_pointer(ctx, zoom_delta);
        }
    }

    /// Whether nothing else waits for Enter: a button, a menu, a tool that picks panels, the
    /// page marked in the bird's-eye view or the button of the start screen.
    fn enter_is_for_page(&self, ctx: &egui::Context) -> bool {
        self.is_page_shown()
            && !self.pick.is_on()
            && !self.settings_ui.open
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.focused().is_none())
    }

    /// Nothing lies over the page or changes it, and a click turns it.
    pub(super) fn is_plain(&self) -> bool {
        self.on_now().is_empty() && !self.pick.is_on()
    }

    /// Turns everything off that changes the page or what a click on it does.
    pub(super) fn read_plainly(&mut self, ctx: &egui::Context) {
        if self.is_plain() {
            self.say_briefly(ctx, "No effects or tools are on");
            return;
        }
        if self.settings.speech.on {
            self.toggle_read_aloud();
        }
        self.settings.turn_effects_off();
        self.overlays.translation = false;
        self.overlays.panel_map = false;
        self.pick.tool = PickTool::None;
        self.drop_xray_answer();
        if self.guide.on {
            self.exit_guided();
        }
        self.say_briefly(ctx, "All effects and tools are off");
    }

    fn say_switched(&mut self, ctx: &egui::Context, what: &str, on: bool) {
        let state = if on { "on" } else { "off" };
        self.say_briefly(ctx, format!("{what} is {state}"));
    }

    /// Files let go over the window: a comic opens, and folders go into the library.
    fn take_dropped(&mut self, ctx: &egui::Context, dropped: Vec<std::path::PathBuf>) {
        if let Some(comic) = dropped.iter().find(|path| is_supported_archive(path)) {
            self.chrome.notice = None;
            self.open_file(comic.clone());
            return;
        }
        let folders: Vec<_> = dropped.iter().filter(|path| path.is_dir()).collect();
        if !folders.is_empty() {
            let library = &mut self.settings.library;
            let notes = folders.into_iter().cloned();
            let notes: Vec<String> = notes.filter_map(|f| library.add_folder(f)).collect();
            self.library.note = (!notes.is_empty()).then(|| notes.join("\n"));
            self.save_state();
            self.open_library(ctx);
        } else if let Some(other) = dropped.first() {
            let name = other.file_name().unwrap_or_default().to_string_lossy();
            self.chrome.notice = Some(format!(
                "{name} is not a comic that Paneltrail can open. It opens CBZ, CBR, CB7, ZIP, \
                 RAR, 7Z, PDF and EPUB files, and folders with comics for the library."
            ));
        }
    }

    /// Keys while About, the shortcuts, the reading habits, the pinboard or reading online is open: Esc closes
    /// them, the keys of dialogs open or close theirs, page keys wait.
    fn keys_in_dialog(&mut self, ctx: &egui::Context, actions: &[Action]) {
        if actions.contains(&Action::Escape) {
            take_escape(ctx);
            self.close_dialogs();
            return;
        }
        if self.finder.open {
            return;
        }
        if self.chrome.shortcuts.open && !actions.contains(&Action::ToggleAbout) {
            // What is typed there is looked for, also when the field was left.
            return;
        }
        for action in actions {
            match action {
                Action::ToggleAbout => self.toggle_dialog(Dialog::Shortcuts),
                Action::ToggleSettings => self.toggle_dialog(Dialog::Settings),
                Action::ToggleReading => self.toggle_dialog(Dialog::Habits),
                Action::TogglePinboard => self.toggle_pinboard(),
                _ => {}
            }
        }
    }

    /// Keys while Settings is open. Says whether they were all for Settings.
    fn keys_in_settings(&mut self, ctx: &egui::Context, actions: &[Action]) -> bool {
        if actions.contains(&Action::ToggleSettings) {
            self.close_dialog(Dialog::Settings);
            return true;
        }
        if actions.contains(&Action::Escape) {
            take_escape(ctx);
            if self.settings_ui.search.is_empty() {
                self.close_dialog(Dialog::Settings);
            } else {
                self.settings_ui.search.clear();
            }
            return true;
        }
        if ctx.memory(|m| m.focused().is_some()) {
            // Keys are letters of a field, or move a slider.
            return true;
        }
        false
    }

    /// Letters go to the library's filter; it looks after the other keys itself.
    fn keys_in_library(&mut self, ctx: &egui::Context, actions: Vec<Action>) {
        if actions.contains(&Action::Escape) && self.close_idle_devices() {
            // Only that window goes away. The library would take the same key.
            take_escape(ctx);
            return;
        }
        for action in actions {
            match action {
                Action::Open => self.pick_file(),
                Action::ToggleSettings => self.toggle_dialog(Dialog::Settings),
                Action::ToggleAbout => self.toggle_dialog(Dialog::Shortcuts),
                Action::Incognito => self.toggle_incognito(ctx),
                Action::ToggleDevices => self.toggle_devices(),
                Action::ToggleFullscreen if ctx.input(|i| i.key_pressed(egui::Key::F11)) => {
                    self.toggle_fullscreen(ctx);
                }
                _ => {}
            }
        }
    }

    /// Whether a comic is open, or about to be. What is done to its pages waits for one.
    pub(super) fn has_comic(&self) -> bool {
        self.book.pages > 0 || self.book.opening.is_some()
    }

    /// Whether there is nothing for it to do before a comic is open.
    pub(super) fn is_about_the_comic(action: Action) -> bool {
        matches!(
            action,
            Action::ToggleGuided
                | Action::TogglePanelMap
                | Action::ToggleTranslation
                | Action::ToggleXray
                | Action::ToggleExtract
                | Action::ToggleCard
                | Action::ToggleClip
                | Action::ToggleReadAloud
                | Action::ToggleOverview
        )
    }

    pub(super) fn do_action(&mut self, ctx: &egui::Context, action: Action) {
        if Self::is_about_the_comic(action) && !self.has_comic() {
            return;
        }
        match action {
            Action::Open => self.pick_file(),
            Action::NextPage => self.forward_by_key(ctx, false),
            Action::ReadOn => self.forward_by_key(ctx, true),
            Action::PrevPage => self.backward_by_key(ctx),
            Action::FirstPage => self.jump_to_page(0),
            Action::LastPage if self.book.pages > 0 => self.jump_to_page(self.book.pages - 1),
            Action::LastPage => {}
            Action::ToggleSpread if self.guide.on => {
                let key = hotkeys::primary_label(Action::ToggleGuided);
                let text = format!("The guided view shows one panel at a time. {key} leaves it");
                self.say_briefly(ctx, text);
            }
            Action::ToggleSpread => self.show_layout(self.spread_mode.next()),
            Action::ToggleGuided => self.toggle_guided(),
            Action::TogglePanelMap => self.overlays.panel_map = !self.overlays.panel_map,
            Action::ToggleTranslation => self.overlays.translation = !self.overlays.translation,
            Action::ToggleXray => self.toggle_xray(),
            Action::ToggleExtract => self.toggle_extract(),
            Action::ToggleCard => self.toggle_card(),
            Action::ToggleClip => self.toggle_clip(),
            Action::NextColorFilter => {
                self.settings.color_filter = self.settings.color_filter.next();
                self.say_briefly(ctx, self.settings.color_filter.label());
            }
            Action::ToggleCover => {
                self.settings.cover_unread = !self.settings.cover_unread;
                if self.settings.cover_unread && self.in_strip() {
                    self.say_briefly(ctx, "Spoiler cover is on, but not in the scroll view");
                } else {
                    self.say_switched(ctx, "Spoiler cover", self.settings.cover_unread);
                }
                if self.covering() {
                    let key = hotkeys::primary_label(Action::ToggleCover);
                    self.say_briefly(
                        ctx,
                        format!(
                            "Spoiler cover on. A click uncovers the next panel, {key} turns it off"
                        ),
                    );
                }
            }
            Action::ToggleBubblePop => {
                self.settings.bubble_pop = !self.settings.bubble_pop;
                self.say_switched(ctx, "Bubble pop", self.settings.bubble_pop);
            }
            Action::ToggleReadAloud => {
                self.toggle_read_aloud();
                let on = if self.settings.speech.on {
                    format!("Read aloud: {CTRL}+click a balloon")
                } else {
                    "Read aloud is off".into()
                };
                self.say_briefly(ctx, on);
            }
            Action::ToggleDepth => {
                self.settings.depth_effect = !self.settings.depth_effect;
                self.say_switched(ctx, "Depth effect", self.settings.depth_effect);
            }
            Action::MovePairs => self.move_pairs(),
            Action::ToggleFit => self.toggle_fit(),
            Action::ToggleRtl => {
                self.switch_direction();
                let way = if self.direction.rtl() {
                    "Reading from right to left"
                } else {
                    "Reading from left to right"
                };
                self.say_briefly(ctx, way);
            }
            Action::ToggleHud => self.toggle_hud(),
            Action::ToggleFullscreen => self.toggle_fullscreen(ctx),
            Action::ToggleSettings => self.toggle_dialog(Dialog::Settings),
            Action::ToggleAbout => self.toggle_dialog(Dialog::Shortcuts),
            Action::Incognito => self.toggle_incognito(ctx),
            Action::ToggleReading => self.toggle_dialog(Dialog::Habits),
            Action::PlainReading => self.read_plainly(ctx),
            Action::Find => {
                // The letter of the key is not what is looked for.
                let is_text = |e: &egui::Event| matches!(e, egui::Event::Text(_));
                ctx.input_mut(|i| i.events.retain(|e| !is_text(e)));
                self.toggle_dialog(Dialog::Find);
            }
            Action::ToggleOverview => self.toggle_overview(),
            Action::Pin if ctx.input(|i| i.modifiers.shift) => self.ask_for_pin_under(ctx),
            Action::Pin => self.ask_for_pin(),
            Action::TogglePinboard => self.toggle_pinboard(),
            Action::ToggleLibrary => self.open_library(ctx),
            Action::ToggleDevices => self.toggle_devices(),
            Action::NextComic | Action::PreviousComic => {
                let here = self.book.path.clone().map(|path| (path, self.book.page));
                self.chrome.came_from = here;
                if action == Action::NextComic {
                    self.open_next_comic();
                } else {
                    self.look_beside(false);
                }
            }
            Action::ZoomIn => self.apply_zoom(1.25),
            Action::ZoomOut => self.apply_zoom(0.8),
            Action::WholePage => self.reset_view(),
            Action::TurnPage => self.turn_page(ctx),
            Action::GoToPage => self.ask_for_page(),
            // Looked after before everything else.
            Action::Quit => {}
            Action::JumpBack => self.jump_back(false),
            Action::JumpOnwards => self.jump_back(true),
            Action::Escape => self.escape(ctx),
        }
    }

    /// The arrows up and down scroll the strip, and a page that is larger than the window.
    fn scroll_keys(&mut self, ctx: &egui::Context) {
        /// How much of the window a press goes on.
        const PART: f32 = 0.15;
        if self.book.pages == 0 || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let steps = ctx.input(|i| {
            let none = i.modifiers.is_none();
            let count = |key| i.num_presses(key) as f32;
            none.then(|| count(egui::Key::ArrowDown) - count(egui::Key::ArrowUp))
        });
        let by = steps.unwrap_or(0.0) * PART * self.page_area.y;
        if by == 0.0 {
            return;
        }
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, self.page_area);
        if self.in_strip() {
            self.scroll_by(by, self.scroll_width(area));
        } else if let Some(content) = self.camera.beyond {
            let room = if by > 0.0 {
                content.bottom() - area.bottom()
            } else {
                area.top() - content.top()
            };
            self.camera.pan.y -= by.signum() * by.abs().min(room.max(0.0));
        }
        ctx.request_repaint();
    }

    /// Esc puts away the last thing that came up, one at a time.
    fn escape(&mut self, ctx: &egui::Context) {
        if self.slider.dragging {
            self.slider.scrub_cancelled = true;
        } else if std::mem::take(&mut self.looks.open) {
            // Only the sheet with the looks goes away.
        } else if self.close_idle_devices() {
            // Only that window goes away.
        } else if self.pins.close_popup() {
            // Only the question for a note goes away.
        } else if self.aids.thumb_menu.close() {
            // Only the menu goes away.
        } else if self.speech.speaker.is_speaking() {
            self.speech.speaker.stop();
        } else if self.comic.picks.pops.close() {
            // Only the balloon goes back.
        } else if self.comic.past_the_end {
            self.comic.past_the_end = false;
        } else if std::mem::take(&mut self.overlays.panel_map) {
            // Only the panel map goes away.
        } else if self.comic.picks.xray_popup.is_some() && !self.settings.windows.xray.own {
            self.comic.picks.xray_popup = None;
        } else if self.pick.tool != PickTool::None {
            self.pick.tool = PickTool::None;
        } else if self.is_fullscreen(ctx) {
            self.set_fullscreen(ctx, false);
        } else if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        } else if self.guide.on {
            self.exit_guided();
        } else if self.settings.comfort.escape_to_library
            && self.book.pages > 0
            && self.camera.zoom == 1.0
        {
            // The library would take the same key for the way back.
            take_escape(ctx);
            self.open_library(ctx);
        } else if self.covering() && self.camera.zoom == 1.0 {
            self.settings.cover_unread = false;
            self.say_switched(ctx, "Spoiler cover", false);
        } else {
            self.reset_view();
        }
    }

    /// The button is held to riffle, and the hand is still. After a moment it counts as a drag
    /// all the same.
    fn is_riffling_still(&self, ui: &egui::Ui) -> bool {
        const STILL: f32 = 6.0;
        self.riffle.hand() == Some(crate::riffle::Hand::Mouse)
            && ui.input(|i| {
                let ends = i.pointer.press_origin().zip(i.pointer.latest_pos());
                ends.is_some_and(|(from, to)| from.distance(to) < STILL)
            })
    }

    pub(super) fn handle_click_zones(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        response: &egui::Response,
        ctrl_held: bool,
    ) {
        let now = Self::now(ui.ctx());
        if self.book.pages <= 1
            || self.dialog_open()
            || self.slider.dragging
            || ctrl_held
            || (response.dragged() && !self.is_riffling_still(ui))
            || response.drag_stopped()
        {
            self.riffle_by_mouse(None, now);
            return;
        }

        // Left 35% and right 35% flip pages; middle 30% stays neutral.
        let zone_w = rect.width() * 0.35;
        let (can_left, can_right) = self.can_navigate_sides();
        let in_left = |pos: egui::Pos2| can_left && pos.x <= rect.left() + zone_w;
        let in_right = |pos: egui::Pos2| can_right && pos.x >= rect.right() - zone_w;

        // Held on a side, the button riffles through the pages.
        let held = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        let side = response
            .interact_pointer_pos()
            .filter(|_| held)
            .and_then(|pos| {
                let left = in_left(pos);
                (left || in_right(pos)).then(|| self.way_of_side(left))
            });
        if self.riffle_by_mouse(side, now) {
            return;
        }

        if response
            .hover_pos()
            .is_some_and(|pos| in_left(pos) || in_right(pos))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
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
        if self.in_strip() {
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
            self.camera.pan.y += smooth.clamp(-room, room);
            if self.settings.comfort.edge_stop {
                self.wheel.hold_until_rest(now);
            } else {
                self.wheel.hold(now);
            }
            ui.ctx().request_repaint();
            return;
        }
        // Panels of a new page are still being found: wait instead of skipping the page.
        if self.guide.on && self.guide.pending_stop.is_some() {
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

/// What Esc closed is all that it closes: the library under a window sees the key too.
fn take_escape(ctx: &egui::Context) {
    ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
}
