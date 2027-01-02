// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The toolbar, at the top or floating, and hiding it while reading.

use super::CbzApp;
use super::tool::PickTool;
use crate::comfort;
use crate::hotkeys::{self, Action, CTRL};
use crate::lang::tr;
use egui::containers::menu::MenuButton;

/// Below this width the guided view has its button in a menu.
const GUIDED_FROM: f32 = 640.0;

impl CbzApp {
    /// Whether the toolbar says which panel is read.
    pub(super) fn toolbar_counts(&self) -> bool {
        self.chrome.hud
            && !self.settings.comfort.auto_hide
            && !self.has_tool_bar()
            && self.chrome.counter_fits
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
        /// Below this width there is no room for the name of the comic, for pinning and
        /// finding, and for the guided view.
        const NAME_FROM: f32 = 1060.0;
        const PIN_FROM: f32 = 860.0;
        /// Below this, the page number stands over the page instead.
        const NUMBER_FROM: f32 = 520.0;
        let mut clicks = Vec::new();
        let width = ui.available_width();
        self.chrome.counter_fits = width >= NUMBER_FROM;
        // Or else the field to type a page into is beside the slider.
        self.slider.in_bar = self.book.pages > 0 && self.chrome.counter_fits;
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
                    self.draw_tools_menu(ui, room.0, &mut clicks);
                    if room.0 {
                        self.find_button(ui, &mut clicks);
                    }
                    self.look_button(ui);
                    if room.0 {
                        let button = egui::Button::new(menu_name("Pin"))
                            .selected(self.pick.tool == PickTool::Pin);
                        MenuButton::from_button(button)
                            .ui(ui, |ui| self.pin_entries(ui, &mut clicks))
                            .0
                            .on_hover_text(tr("Pin a picture of a panel, to come back to it"));
                    }
                    // In a narrower window it is among the looks.
                    if self.chrome.counter_fits {
                        self.draw_translate_button(ui, &mut clicks);
                    }
                    if room.1 {
                        self.guided_button(ui, &mut clicks);
                    }
                    if self.book.pages > 0 && self.chrome.counter_fits {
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
    pub(super) fn click(&mut self, ctx: &egui::Context, click: Click) {
        match click {
            Click::Key(action) => self.do_action(ctx, action),
            Click::Library => {
                if self.library.is_open() {
                    self.library.close();
                } else {
                    self.open_library(ctx);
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
                            "Find comics through Aidoku sources and save chapters to read",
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

    pub(super) fn pin_entries(&self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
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

    /// Opens the sheet with every look of the page, and says how many are on.
    fn look_button(&mut self, ui: &mut egui::Ui) {
        let on = self.on_now();
        let colors = crate::theme::of(ui.visuals());
        let name = tr("Look");
        let font = egui::TextStyle::Button.resolve(ui.style());
        let text = ui.painter().layout_no_wrap(name.clone(), font, colors.text);
        // There is room for the number all the time, so that the bar keeps still.
        let room = 26.0;
        let width = text.size().x + 2.0 * ui.spacing().button_padding.x + room;
        let button = egui::Button::new(name)
            .right_text("")
            .min_size(egui::vec2(width, 0.0))
            .selected(self.looks.open);
        let about = "How the page looks: size, light, words, clean-up and effects";
        let mut hint = tr(about);
        if !on.is_empty() {
            let names: Vec<String> = on.iter().map(|&on| self.name_of_on(on)).collect();
            hint += &format!("\n{}: {}", tr("On now"), names.join(", "));
        }
        let button = ui
            .add_enabled(self.book.pages > 0, button)
            .on_disabled_hover_text(tr(NO_COMIC))
            .on_hover_text(hint);
        if !on.is_empty() && self.book.pages > 0 {
            let place = button.rect;
            let middle = egui::pos2(place.right() - 16.0, place.center().y);
            let pill = egui::Rect::from_center_size(middle, egui::vec2(20.0, 18.0));
            ui.painter().rect_filled(pill, 9.0, colors.accent);
            let font = egui::FontId::new(12.0, crate::theme::semibold());
            let align = egui::Align2::CENTER_CENTER;
            let number = on.len().to_string();
            ui.painter()
                .text(middle, align, number, font, colors.on_accent);
        }
        if button.clicked() {
            self.toggle_looks();
        }
    }

    fn find_button(&self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        let button = egui::Button::new(tr("Find")).selected(self.finder.open);
        let key = hotkeys::primary_label(Action::Find);
        let about = format!("Say what you need, and it is done or shown ({key})");
        if ui.add(button).on_hover_text(tr(about)).clicked() {
            clicks.push(Click::Key(Action::Find));
        }
    }

    /// Zoom out, reset and zoom in.
    pub(super) fn draw_zoom_buttons(&self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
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
    }
}

/// What a toolbar button asks for. Most do what their key does; the others are here.
pub(super) enum Click {
    Key(Action),
    Library,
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
pub(super) const NO_COMIC: &str = "Open a comic first";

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
