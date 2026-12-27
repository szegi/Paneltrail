// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The toolbar, at the top or floating, and hiding it while reading.

use super::CbzApp;
use super::groups::SpreadMode;
use super::tool::PickTool;
use crate::comfort;
use crate::hotkeys::{self, Action, CTRL};
use crate::lang::tr;
use egui::containers::menu::MenuButton;

/// Below this width the guided view has its button in a menu.
const GUIDED_FROM: f32 = 640.0;

impl CbzApp {
    /// Whether the toolbar is there all the time, with what is on lit up in it.
    pub(super) fn toolbar_tells(&self, mode: super::badges::Mode, width: f32) -> bool {
        use super::badges::Mode;
        let there = self.chrome.hud && !self.settings.comfort.auto_hide && !self.has_tool_bar();
        there
            && match mode {
                Mode::Guided => width >= GUIDED_FROM,
                Mode::Translation => true,
                _ => false,
            }
    }

    /// Whether the toolbar says which panel is read.
    pub(super) fn toolbar_counts(&self) -> bool {
        self.chrome.hud && !self.settings.comfort.auto_hide && !self.has_tool_bar()
    }

    /// The toolbar, docked or floating, the docked slider, or a button to bring them back.
    pub(super) fn draw_hud(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        viewport_rect: egui::Rect,
        floating: bool,
        dock_slider: bool,
    ) {
        self.slider.in_bar = false;
        if self.library.is_open() {
            // It has a bar of its own with all that is needed there.
            return;
        }
        let tool = self.has_tool_bar();
        if tool {
            // These two have a row of buttons at the top, which a floating bar would cover.
            let buttons = matches!(self.pick.tool, PickTool::Clip | PickTool::Cut);
            let docked = buttons || (self.chrome.hud && !floating);
            self.draw_tool_bar(ui, ctx, viewport_rect, docked);
        } else {
            self.aids.tool_since = None;
        }
        if self.chrome.hud {
            if tool {
                // Its bar is there instead.
            } else if floating {
                self.draw_floating_toolbar(ctx, viewport_rect);
            } else {
                egui::Panel::top("top_bar").show(ui, |ui| self.draw_toolbar(ui, ctx));
            }

            if dock_slider {
                egui::Panel::bottom("bottom_bar").show(ui, |ui| {
                    self.slider.dragging = self.draw_page_slider(ui);
                });
            }
        } else if !tool && ctx.input(|i| i.pointer.hover_pos().is_some_and(|pos| pos.y < 60.0)) {
            egui::Area::new(egui::Id::unique("show_hud_overlay"))
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-10.0, 10.0))
                .show(ctx, |ui| {
                    if ui
                        .button(tr("Show toolbar"))
                        .on_hover_text(tr(format!(
                            "Bring the buttons back ({})",
                            hotkeys::primary_label(Action::ToggleHud)
                        )))
                        .clicked()
                    {
                        self.chrome.hud = true;
                    }
                });
        }
    }

    pub(super) fn toggle_hud(&mut self) {
        self.chrome.hud = !self.chrome.hud;
        self.aids.rest.show_bar();
    }

    /// Hides the toolbar and the pointer while nothing moves. Says whether the toolbar lies
    /// over the page, which keeps its size while the bar comes and goes.
    pub(super) fn watch_rest(&mut self, ctx: &egui::Context, window: egui::Rect) -> bool {
        let reading = self.book.pages > 0 && !self.overview.is_open() && !self.library.is_open();
        if !self.settings.comfort.auto_hide || !reading {
            self.aids.rest = comfort::Rest::default();
            return false;
        }
        let hold = self.dialog_open()
            || self.settings_ui.open
            || self.slider.dragging
            || self.aids.thumb_menu.is_open()
            || self.pins.typing()
            || egui::Popup::is_any_open(ctx);
        let pointer = ctx.input(|i| comfort::Pointer {
            at: i.pointer.hover_pos(),
            acts: i.pointer.any_down()
                || i.pointer.any_released()
                || i.smooth_scroll_delta() != egui::Vec2::ZERO,
            hold,
        });
        let now = Self::now(ctx);
        let seconds = ctx.input(|i| i.stable_dt).min(0.05);
        let again =
            self.aids
                .rest
                .watch(now, seconds, &pointer, window.top(), self.aids.bar_height);
        if let Some(seconds) = again {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(seconds));
        }
        true
    }

    /// The toolbar over the page, as much of it as has slid in.
    pub(super) fn draw_floating_toolbar(&mut self, ctx: &egui::Context, window: egui::Rect) {
        let shown = self.aids.rest.shown();
        if shown <= 0.0 {
            return;
        }
        let corner = window.min - egui::vec2(0.0, self.aids.bar_height * (1.0 - shown));
        let bar = egui::Area::new(egui::Id::unique("floating_toolbar"))
            .fixed_pos(corner)
            .constrain(false)
            .show(ctx, |ui| {
                let frame = egui::Frame::side_top_panel(ui.style());
                frame.show(ui, |ui| {
                    ui.set_width(window.width() - frame.total_margin().sum().x);
                    self.draw_toolbar(ui, ctx);
                });
            });
        self.aids.bar_height = bar.response.rect.height();
    }

    pub(super) fn draw_thumb_menu(&mut self, ctx: &egui::Context, window: egui::Rect) {
        let mut menu = std::mem::take(&mut self.aids.thumb_menu);
        let pick = menu.show(ctx, window, |pick| match pick {
            comfort::Pick::Guided => self.guide.on,
            comfort::Pick::Translate => self.overlays.translation,
            comfort::Pick::Cover => self.covering(),
            comfort::Pick::Pin | comfort::Pick::Library => false,
            comfort::Pick::Toolbar => self.chrome.hud,
        });
        self.aids.thumb_menu = menu;
        let Some(pick) = pick else { return };
        match pick {
            comfort::Pick::Guided => self.toggle_guided(),
            comfort::Pick::Translate => self.overlays.translation = !self.overlays.translation,
            comfort::Pick::Cover => self.settings.cover_unread = !self.settings.cover_unread,
            comfort::Pick::Pin => self.ask_for_pin(),
            comfort::Pick::Library => self.open_library(ctx),
            comfort::Pick::Toolbar => self.toggle_hud(),
        }
        ctx.request_repaint();
    }

    /// One row that never wraps: every button keeps its place whatever is on. What does not fit
    /// in a narrow window is in the last menu.
    pub(super) fn draw_toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        /// Below this width there is no room for the name of the comic, for pinning, and for the
        /// guided view.
        const NAME_FROM: f32 = 1000.0;
        const PIN_FROM: f32 = 800.0;
        let mut clicks = Vec::new();
        let width = ui.available_width();
        self.slider.in_bar = self.book.pages > 0;
        let whole = egui::vec2(width, crate::theme::CONTROL);
        ui.allocate_ui_with_layout(
            whole,
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                crate::theme::make_bar(ui);
                if ui
                    .add(egui::Button::new(tr("Library")).selected(self.library.is_open()))
                    .on_hover_text(tr(format!(
                        "Covers of all comics in a folder ({})",
                        hotkeys::primary_label(Action::ToggleLibrary)
                    )))
                    .clicked()
                {
                    clicks.push(Click::Library);
                }
                self.draw_open_menu(ui, &mut clicks);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let room = (width >= PIN_FROM, width >= GUIDED_FROM);
                    self.draw_more_menu(ui, room.0, &mut clicks);
                    self.draw_view_menu(ui, room.1, &mut clicks);
                    if room.0 {
                        let button = egui::Button::new(menu_name("Pin"))
                            .selected(self.pick.tool == PickTool::Pin);
                        MenuButton::from_button(button)
                            .ui(ui, |ui| self.pin_entries(ui, &mut clicks))
                            .0
                            .on_hover_text(tr("Pin a picture of a panel, to come back to it"));
                    }
                    self.draw_translate_button(ui, &mut clicks);
                    if room.1 {
                        self.guided_button(ui, &mut clicks);
                    }
                    if self.book.pages > 0 {
                        ui.separator();
                        // Beside the page, and not once more over the drawing.
                        if let Some((panel, hint)) = self.panel_in_comic() {
                            ui.weak(tr(panel)).on_hover_text(tr(hint));
                        }
                        let label = self.page_label();
                        self.draw_page_number(ui, label);
                        if width >= NAME_FROM {
                            self.draw_comic_name(ui);
                        }
                    }
                });
            },
        );
        for click in clicks {
            self.click(ctx, click);
        }
    }

    /// What is being read, in the room that is left; and whether that is kept a secret.
    fn draw_comic_name(&self, ui: &mut egui::Ui) {
        let Some(path) = &self.book.path else { return };
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.separator();
            if self.incognito.on {
                let name = egui::RichText::new(tr("Incognito")).family(crate::theme::semibold());
                ui.label(name).on_hover_text(tr(INCOGNITO));
            }
            let name = crate::library::shown_name(&crate::library::title_of(&file));
            let name = egui::Label::new(egui::RichText::new(name).weak()).truncate();
            ui.add(name).on_hover_text(path.display().to_string());
        });
    }

    fn guided_button(&self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        let button = egui::Button::new(tr("Panel by panel")).selected(self.guide.on);
        if ui
            .add_enabled(self.has_comic(), button)
            .on_disabled_hover_text(tr(NO_COMIC))
            .on_hover_text(tr(format!(
                "Panel-by-panel guided view ({})",
                hotkeys::primary_label(Action::ToggleGuided)
            )))
            .clicked()
        {
            clicks.push(Click::Key(Action::ToggleGuided));
        }
    }

    /// Does what a toolbar button asks for, once the toolbar is drawn.
    fn click(&mut self, ctx: &egui::Context, click: Click) {
        match click {
            Click::Key(action) => self.do_action(ctx, action),
            Click::Library => {
                if self.library.is_open() {
                    self.library.close();
                } else {
                    self.open_library(ctx);
                }
            }
            Click::Layout(layout) => {
                if self.guide.on {
                    // Says what the guided view does with pages.
                    self.do_action(ctx, Action::ToggleSpread);
                    return;
                }
                while self.spread_mode != layout {
                    self.toggle_spread_mode();
                }
            }
            Click::Overview => {
                if self.overview.is_open() {
                    self.leave_overview(self.book.page);
                } else {
                    self.toggle_overview();
                }
            }
            Click::PinTool => self.toggle_pin_tool(),
            Click::Reel => self.start_reel(ctx),
            Click::CutPanels => self.toggle_cutting(Self::now(ctx)),
            Click::Cutouts => self.studios.cutouts.open = !self.studios.cutouts.open,
            Click::About => self.open_dialog(super::dialogs::Dialog::About),
            Click::ShowFile => {
                if let Some(path) = self.book.path.clone() {
                    self.show_file(&path);
                }
            }
            Click::Zoom(factor) => self.apply_zoom(factor),
            Click::ResetView => self.reset_view(),
            #[cfg(feature = "online")]
            Click::Online => self.open_dialog(super::dialogs::Dialog::Online),
        }
    }

    /// A file, the comics read last, incognito and reading online.
    fn draw_open_menu(&mut self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        lasting_menu(egui::Button::new(menu_name("Open")))
            .ui(ui, |ui| {
                let file = entry(ui, true, false, "Open a file...", Some(Action::Open));
                if file.clicked() {
                    clicks.push(Click::Key(Action::Open));
                    ui.close();
                }
                #[cfg(feature = "online")]
                if !crate::lock::is_locked()
                    && entry(ui, true, false, "Online...", None)
                        .on_hover_text(tr(
                            "Find manga through Aidoku sources and save chapters to read",
                        ))
                        .clicked()
                {
                    clicks.push(Click::Online);
                    ui.close();
                }
                if self.book.path.is_some() {
                    let action = Action::PreviousComic;
                    if entry(ui, true, false, "Previous comic", Some(action)).clicked() {
                        clicks.push(Click::Key(action));
                        ui.close();
                    }
                    if entry(ui, true, false, "Show in folder", None).clicked() {
                        clicks.push(Click::ShowFile);
                        ui.close();
                    }
                }
                let mut on = self.incognito.on;
                let key = Some(hotkeys::primary_label(Action::Incognito));
                if crate::theme::menu_check(ui, &mut on, "Incognito", key)
                    .on_hover_text(tr(INCOGNITO))
                    .changed()
                {
                    clicks.push(Click::Key(Action::Incognito));
                }
                ui.separator();
                ui.weak(tr("Recently read"));
                if self.history.recent().next().is_none() {
                    ui.label(tr("Comics you read will be listed here."));
                }
                // As far down as the window goes: a menu by itself scrolls much sooner.
                let below = ui.ctx().content_rect().bottom() - ui.cursor().top() - 24.0;
                let height = below.clamp(100.0, 420.0);
                let picked = egui::ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| self.draw_history(ui, MOST_LISTED));
                if picked.inner {
                    ui.close();
                }
            })
            .0
            .on_hover_text(tr("Open a comic, or go on with one you read"));
    }

    /// Translating on and off with one click, and a menu for the rest of it.
    fn draw_translate_button(&mut self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        // From right to left. The two halves touch.
        ui.spacing_mut().item_spacing.x = 0.0;
        lasting_menu(egui::Button::new(ARROW))
            .ui(ui, |ui| self.draw_translation_menu(ui))
            .0
            .on_hover_text(tr("Translate this page or the whole comic"));
        ui.spacing_mut().item_spacing.x = 4.0;
        let button = egui::Button::new(tr("Translate")).selected(self.overlays.translation);
        if ui
            .add_enabled(self.has_comic(), button)
            .on_disabled_hover_text(tr(NO_COMIC))
            .on_hover_text(tr(format!(
                "Overlay a translation of every balloon ({})",
                hotkeys::primary_label(Action::ToggleTranslation)
            )))
            .clicked()
        {
            clicks.push(Click::Key(Action::ToggleTranslation));
        }
    }

    fn pin_entries(&self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        let comic = self.has_comic();
        if entry(ui, comic, false, "Pin what is on screen", Some(Action::Pin)).clicked() {
            clicks.push(Click::Key(Action::Pin));
        }
        let picking = self.pick.tool == PickTool::Pin;
        if entry(ui, comic, picking, "Pick a panel to pin", None)
            .on_hover_text(tr("Click a panel, or drag over an area, to pin it"))
            .clicked()
        {
            clicks.push(Click::PinTool);
        }
        let board = match self.pins.len() {
            0 => "Pinboard".to_owned(),
            n => format!("Pinboard ({n})"),
        };
        if entry(ui, true, false, &board, Some(Action::TogglePinboard))
            .on_hover_text(tr(
                "Pictures of what you pinned, to jump back to, copy or share",
            ))
            .clicked()
        {
            clicks.push(Click::Key(Action::TogglePinboard));
        }
    }

    /// How pages lie side by side, their direction and size, and what is shown around them.
    fn draw_view_menu(&mut self, ui: &mut egui::Ui, has_guided: bool, clicks: &mut Vec<Click>) {
        let comic = self.has_comic();
        let shown = lasting_menu(egui::Button::new(menu_name("View"))).ui(ui, |ui| {
            if !self.comic.bookmarks.is_empty() {
                let contents = ui.menu_button(tr("Contents"), |ui| self.draw_contents(ui));
                contents
                    .response
                    .on_hover_text(tr("Chapters marked in this comic"));
                ui.separator();
            }
            if !has_guided {
                self.guided_button(ui, clicks);
            }
            ui.horizontal(|ui| {
                for (layout, name) in [
                    (SpreadMode::Single, "1 page"),
                    (SpreadMode::Double, "2 pages"),
                    (SpreadMode::Scroll, "Scroll"),
                ] {
                    let here = self.spread_mode == layout;
                    if ui.selectable_label(here, tr(name)).clicked() && !here {
                        clicks.push(Click::Layout(layout));
                    }
                }
                ui.weak(hotkeys::primary_label(Action::ToggleSpread));
            });
            ui.horizontal(|ui| {
                for (rtl, name) in [(false, "From the left"), (true, "From the right")] {
                    let here = self.direction.rtl() == rtl;
                    let button = ui.selectable_label(here, tr(name));
                    let about = "Which way the pages and panels go. Manga is read from the right";
                    if button.on_hover_text(tr(about)).clicked() && !here {
                        clicks.push(Click::Key(Action::ToggleRtl));
                    }
                }
                ui.weak(hotkeys::primary_label(Action::ToggleRtl));
            });
            ui.separator();
            self.draw_zoom_buttons(ui, clicks);
            ui.separator();
            let all = self.overview.is_open() || self.windows.overview.is_open();
            if entry(ui, comic, all, "All pages", Some(Action::ToggleOverview)).clicked()
                && self.book.pages > 0
            {
                clicks.push(Click::Overview);
                ui.close();
            }
            let map = self.overlays.panel_map;
            if entry(ui, comic, map, "Panel map", Some(Action::TogglePanelMap))
                .on_hover_text(tr("See the panels and click one to jump to it"))
                .clicked()
            {
                clicks.push(Click::Key(Action::TogglePanelMap));
            }
            let effects = egui::Button::selectable(self.settings.has_effects(), tr("Effects"))
                .right_text(egui::containers::menu::SubMenuButton::arrow_atom(None));
            egui::containers::menu::SubMenuButton::from_button(effects)
                .config(
                    egui::containers::menu::MenuConfig::new()
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                )
                .ui(ui, |ui| self.draw_effects_menu(ui));
            ui.separator();
            for (name, action) in [
                ("Full screen", Action::ToggleFullscreen),
                ("Hide the toolbar", Action::ToggleHud),
            ] {
                if entry(ui, true, false, name, Some(action)).clicked() {
                    clicks.push(Click::Key(action));
                    ui.close();
                }
            }
        });
        if shown.1.is_none() {
            self.chrome.contents_placed = false;
        }
        shown
            .0
            .on_hover_text(tr("Pages side by side, direction, size and effects"));
    }

    /// The tools that clicks on the page go to, and the windows of the program.
    fn draw_more_menu(&self, ui: &mut egui::Ui, has_pin: bool, clicks: &mut Vec<Click>) {
        let tools = [
            (
                PickTool::Extract,
                "Cut out objects",
                Action::ToggleExtract,
                "Click objects to cut them out and collect them in the cut-outs window",
            ),
            (
                PickTool::Card,
                "Make a card",
                Action::ToggleCard,
                "Click a balloon or panel, or drag over an area, to make a 16:9, 1:1 or 9:16 picture for social media",
            ),
            (
                PickTool::Clip,
                "Collect panels",
                Action::ToggleClip,
                "Click panels on several pages and save them as pictures, a GIF or a video",
            ),
            (
                PickTool::Xray,
                "X-ray",
                Action::ToggleXray,
                "Click anything in the picture, or drag over an area, to learn what it is",
            ),
        ];
        let comic = self.has_comic();
        let used = self.pick.is_on() && !(has_pin && self.pick.tool == PickTool::Pin);
        let button = egui::Button::new(menu_name("More")).selected(used);
        let menu = MenuButton::from_button(button).ui(ui, |ui| {
            if !has_pin {
                self.pin_entries(ui, clicks);
                ui.separator();
            }
            for (tool, name, action, about) in tools {
                let on = self.pick.tool == tool;
                if entry(ui, comic, on, name, Some(action))
                    .on_hover_text(tr(about))
                    .clicked()
                {
                    clicks.push(Click::Key(action));
                }
            }
            let about = "A 15 to 60 second video from this page on, with the camera \
                         going from panel to panel";
            if entry(ui, comic, false, "Panel reel...", None)
                .on_hover_text(tr(about))
                .clicked()
            {
                clicks.push(Click::Reel);
            }
            let about = "Where several panels were taken for one, cut them apart by hand";
            let cutting = self.pick.tool == PickTool::Cut;
            if entry(ui, comic, cutting, "Cut panels...", None)
                .on_hover_text(tr(about))
                .clicked()
            {
                clicks.push(Click::CutPanels);
            }
            // The cut-outs can be looked at without a comic too.
            let cutouts = &self.studios.cutouts;
            if !cutouts.items.is_empty() {
                let label = format!("Cut-outs ({})", cutouts.items.len());
                if entry(ui, true, cutouts.open, &label, None)
                    .on_hover_text(tr("Show the cut-outs window"))
                    .clicked()
                {
                    clicks.push(Click::Cutouts);
                }
            }
            ui.separator();
            for (name, action) in [
                ("Reading stats", Action::ToggleReading),
                ("Settings", Action::ToggleSettings),
                ("Shortcuts", Action::ToggleAbout),
            ] {
                if entry(ui, true, false, name, Some(action)).clicked() {
                    clicks.push(Click::Key(action));
                }
            }
            if entry(ui, true, false, "About Paneltrail", None).clicked() {
                clicks.push(Click::About);
            }
        });
        menu.0
            .on_hover_text(tr("Picture tools, stats, settings and shortcuts"));
    }

    /// Zoom out, reset, zoom in, and pages as wide as the window.
    fn draw_zoom_buttons(&self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        ui.horizontal(|ui| {
            let out = ui.button(tr("-")).on_hover_text(tr(format!(
                "Zoom out ({}, or {CTRL} + Scroll)",
                hotkeys::primary_label(Action::ZoomOut)
            )));
            if out.clicked() {
                clicks.push(Click::Zoom(0.8));
            }
            let percent = format!("{}%", (self.camera.zoom * 100.0).round() as u32);
            // Of one width, so that the button beside it stays under the pointer.
            let reset = egui::Button::new(percent).min_size(egui::vec2(56.0, 0.0));
            let reset = ui.add(reset).on_hover_text(tr(format!(
                "Reset zoom and pan ({} or {})",
                hotkeys::primary_label(Action::WholePage),
                hotkeys::primary_label(Action::Escape)
            )));
            if reset.clicked() {
                clicks.push(Click::ResetView);
            }
            let closer = ui.button(tr("+")).on_hover_text(tr(format!(
                "Zoom in ({}, or {CTRL} + Scroll)",
                hotkeys::primary_label(Action::ZoomIn)
            )));
            if closer.clicked() {
                clicks.push(Click::Zoom(1.25));
            }
        });
        let wide = self.settings.comfort.fit_width;
        if entry(ui, true, wide, "Fit to width", Some(Action::ToggleFit)).clicked() {
            clicks.push(Click::Key(Action::ToggleFit));
        }
    }
}

/// What a toolbar button asks for. Most do what their key does; the others are here.
enum Click {
    Key(Action),
    Library,
    Layout(SpreadMode),
    Overview,
    PinTool,
    Reel,
    CutPanels,
    Cutouts,
    About,
    ShowFile,
    Zoom(f32),
    ResetView,
    #[cfg(feature = "online")]
    Online,
}

/// Marks a button that opens a menu.
pub(crate) const ARROW: &str = "⏷";

/// The name of a menu, in the reader's language.
pub(crate) fn menu_name(name: &str) -> String {
    format!("{} {ARROW}", tr(name))
}

/// A line of a menu, with its key at the end.
pub(super) fn entry(
    ui: &mut egui::Ui,
    enabled: bool,
    selected: bool,
    name: &str,
    action: Option<Action>,
) -> egui::Response {
    let mut button = egui::Button::selectable(selected, tr(name));
    if let Some(action) = action {
        button = button.shortcut_text(hotkeys::primary_label(action));
    }
    ui.add_enabled(enabled, button)
}

/// Why a button about the pages is off.
const NO_COMIC: &str = "Open a comic first";

/// Comics in the menu of those read last. Those read earlier are found in the library.
const MOST_LISTED: usize = 200;

/// What incognito does, for the hints.
const INCOGNITO: &str = "What you read stays out of the history, the library's row of begun \
    comics and the stats. The page you stop at is still remembered.";

/// A menu that stays open while its fields and buttons are used.
fn lasting_menu(button: egui::Button<'_>) -> MenuButton<'_> {
    MenuButton::from_button(button).config(
        egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
    )
}
