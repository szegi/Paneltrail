// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The toolbar, at the top or floating, and hiding it while reading.

use super::CbzApp;
use super::groups::SpreadMode;
use super::tool::PickTool;
use crate::comfort;
use crate::hotkeys::{self, Action, CTRL};
use crate::lang::tr;

impl CbzApp {
    /// The toolbar, docked or floating, the docked slider, or a button to bring them back.
    pub(super) fn draw_hud(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        viewport_rect: egui::Rect,
        floating: bool,
        dock_slider: bool,
    ) {
        if self.chrome.hud {
            if floating {
                self.draw_floating_toolbar(ctx, viewport_rect);
            } else {
                egui::Panel::top("top_bar").show(ui, |ui| self.draw_toolbar(ui, ctx));
            }

            if dock_slider {
                egui::Panel::bottom("bottom_bar").show(ui, |ui| {
                    self.slider.dragging = self.draw_page_slider(ui);
                });
            }
        } else if ctx.input(|i| i.pointer.hover_pos().is_some_and(|pos| pos.y < 60.0)) {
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

    pub(super) fn draw_toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut clicks = Vec::new();
        ui.horizontal_wrapped(|ui| {
            // Keeps all the buttons on one row in a window of the usual size.
            ui.spacing_mut().item_spacing.x = 4.0;
            // A button without room goes to the next row whole.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            self.draw_comic_buttons(ui, &mut clicks);
            ui.separator();
            self.draw_view_buttons(ui, &mut clicks);
            self.draw_tool_buttons(ui, &mut clicks);
            ui.separator();
            self.draw_zoom_buttons(ui, &mut clicks);
            ui.separator();
            draw_window_buttons(ui, &mut clicks);

            /* if let Some(name) = self
                .book.path
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
            {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(tr(name));
                });
            } */
        });
        for click in clicks {
            self.click(ctx, click);
        }
    }

    /// Does what a toolbar button asks for, once the toolbar is drawn.
    fn click(&mut self, ctx: &egui::Context, click: Click) {
        match click {
            Click::Key(action) => self.do_action(ctx, action, Self::now(ctx)),
            Click::Library => {
                if self.library.is_open() {
                    self.library.close();
                } else {
                    self.open_library(ctx);
                }
            }
            // As its key, which tells what the guided view does with pages.
            Click::Spread => self.do_action(ctx, Action::ToggleSpread, Self::now(ctx)),
            Click::Overview => {
                if self.overview.is_open() {
                    self.leave_overview(self.book.page);
                } else {
                    self.toggle_overview();
                }
            }
            Click::Retranslate => self.overlays.retranslate_page = self.book.page + 1,
            Click::PinTool => self.toggle_pin_tool(),
            Click::Reel => self.start_reel(ctx),
            Click::CutPanels => self.toggle_cutting(Self::now(ctx)),
            Click::Cutouts => self.studios.cutouts.open = !self.studios.cutouts.open,
            Click::Zoom(factor) => self.apply_zoom(factor),
            Click::ResetView => self.reset_view(),
        }
    }

    /// Opening comics, the library, history, contents, pins and stats.
    fn draw_comic_buttons(&mut self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        if ui
            .button(tr("Open"))
            .on_hover_text(tr(format!(
                "Open comic archive ({})",
                hotkeys::primary_label(Action::Open)
            )))
            .clicked()
        {
            clicks.push(Click::Key(Action::Open));
        }
        if ui
            .selectable_label(self.library.is_open(), tr("Library"))
            .on_hover_text(tr(format!(
                "Covers of all comics in a folder ({})",
                hotkeys::primary_label(Action::ToggleLibrary)
            )))
            .clicked()
        {
            clicks.push(Click::Library);
        }
        // Named so while it is on, so that it is not forgotten. A button more would not fit.
        let private = self.incognito.on;
        let name = if private { "Incognito" } else { "History" };
        lasting_menu(egui::Button::new(tr(name)).selected(private))
            .ui(ui, |ui| {
                let mut on = private;
                let label = format!("Incognito ({})", hotkeys::primary_label(Action::Incognito));
                if ui
                    .checkbox(&mut on, tr(label))
                    .on_hover_text(tr(INCOGNITO))
                    .changed()
                {
                    clicks.push(Click::Key(Action::Incognito));
                }
                ui.separator();
                if self.history.recent().next().is_none() {
                    ui.label(tr("Comics you read will be listed here."));
                }
                let picked = egui::ScrollArea::vertical()
                    .max_height(400.0)
                    .show(ui, |ui| self.draw_history(ui, MOST_LISTED));
                if picked.inner {
                    ui.close();
                }
            })
            .0
            .on_hover_text(tr("Comics you read and where you stopped"));
        if !self.comic.bookmarks.is_empty() {
            let (button, list) = egui::containers::menu::MenuButton::new(tr("Contents"))
                .ui(ui, |ui| self.draw_contents(ui));
            button.on_hover_text(tr("Chapters marked in this comic"));
            if list.is_none() {
                self.chrome.contents_placed = false;
            }
        }

        {
            let label = match self.pins.len() {
                0 => "Pins".into(),
                n => format!("Pins ({n})"),
            };
            if ui
                .button(tr(label))
                .on_hover_text(tr(format!(
                    "Pictures of what you pinned, to jump back to, copy or share ({})",
                    hotkeys::primary_label(Action::TogglePinboard)
                )))
                .clicked()
            {
                clicks.push(Click::Key(Action::TogglePinboard));
            }
        }

        if ui
            .button(tr("Stats"))
            .on_hover_text(tr(format!(
                "Time left, bedtime and reading calendar ({})",
                hotkeys::primary_label(Action::ToggleReading)
            )))
            .clicked()
        {
            clicks.push(Click::Key(Action::ToggleReading));
        }
    }

    /// How the pages are shown: spread, reading direction, guided view, overview and panel map.
    fn draw_view_buttons(&mut self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        let comic = self.has_comic();
        let spread_label = match self.spread_mode {
            SpreadMode::Single => "1 Page",
            SpreadMode::Double => "2 Pages",
            SpreadMode::Scroll => "Scroll",
        };
        if ui
            .button(tr(spread_label))
            .on_hover_text(tr(format!(
                "One page, two pages side by side, or all pages in one strip to \
                 scroll through, as webtoons are read ({})",
                hotkeys::primary_label(Action::ToggleSpread)
            )))
            .clicked()
        {
            clicks.push(Click::Spread);
        }

        let rtl_label = if self.direction.rtl() { "RTL" } else { "LTR" };
        if ui
            .button(tr(rtl_label))
            .on_hover_text(tr(format!(
                "Toggle Manga Right-to-Left ({})",
                hotkeys::primary_label(Action::ToggleRtl)
            )))
            .clicked()
        {
            clicks.push(Click::Key(Action::ToggleRtl));
        }

        if ui
            .add_enabled(comic, egui::Button::selectable(self.guide.on, tr("Guided")))
            .on_disabled_hover_text(tr(NO_COMIC))
            .on_hover_text(tr(format!(
                "Panel-by-panel guided view ({})",
                hotkeys::primary_label(Action::ToggleGuided)
            )))
            .clicked()
        {
            clicks.push(Click::Key(Action::ToggleGuided));
        }
        if ui
            .add_enabled(
                comic,
                egui::Button::selectable(
                    self.overview.is_open() || self.windows.overview.is_open(),
                    tr("Overview"),
                ),
            )
            .on_disabled_hover_text(tr(NO_COMIC))
            .on_hover_text(tr(format!(
                "Bird's-eye view of all pages ({})",
                hotkeys::primary_label(Action::ToggleOverview)
            )))
            .clicked()
            && self.book.pages > 0
        {
            clicks.push(Click::Overview);
        }
        if ui
            .add_enabled(
                comic,
                egui::Button::selectable(self.overlays.panel_map, tr("Panels")),
            )
            .on_disabled_hover_text(tr(NO_COMIC))
            .on_hover_text(tr(format!(
                "Panel map: see the panels and click one to jump to it ({})",
                hotkeys::primary_label(Action::TogglePanelMap)
            )))
            .clicked()
        {
            clicks.push(Click::Key(Action::TogglePanelMap));
        }
    }

    /// Translation, the picture tools and the effects.
    fn draw_tool_buttons(&mut self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        let comic = self.has_comic();
        if ui
            .add_enabled(
                comic,
                egui::Button::selectable(self.overlays.translation, tr("Translate")),
            )
            .on_disabled_hover_text(tr(NO_COMIC))
            .on_hover_text(tr(format!(
                "Overlay a translation of every balloon ({})",
                hotkeys::primary_label(Action::ToggleTranslation)
            )))
            .clicked()
        {
            clicks.push(Click::Key(Action::ToggleTranslation));
        }
        let menu =
            lasting_menu(egui::Button::new(tr("..."))).ui(ui, |ui| self.draw_translation_menu(ui));
        if menu
            .0
            .on_hover_text(tr("Translate the whole comic or one page again"))
            .clicked()
        {
            clicks.push(Click::Retranslate);
        }
        self.draw_picture_tools(ui, clicks);
        lasting_menu(egui::Button::new(tr("Effects")).selected(self.settings.has_effects()))
            .ui(ui, |ui| self.draw_effects_menu(ui))
            .0
            .on_hover_text(tr(format!(
                "Spoiler cover ({}), depth effect ({}) and color filters ({})",
                hotkeys::primary_label(Action::ToggleCover),
                hotkeys::primary_label(Action::ToggleDepth),
                hotkeys::primary_label(Action::NextColorFilter)
            )));
        // Only while there is something to turn off, so that nobody wonders what changed the page.
        if comic && !self.is_plain() {
            let about = format!(
                "Something changes the page or what a click does. Turn it all off ({})",
                hotkeys::primary_label(Action::PlainReading)
            );
            if ui
                .button(tr("Just the page"))
                .on_hover_text(tr(about))
                .clicked()
            {
                clicks.push(Click::Key(Action::PlainReading));
            }
        }
    }

    /// The tools that clicks on the page go to, in a menu named after the one that is on.
    fn draw_picture_tools(&self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        let tools = [
            (
                PickTool::Extract,
                "Extract",
                Action::ToggleExtract,
                "Click objects to cut them out and collect them in the cut-outs window",
            ),
            (
                PickTool::Card,
                "Card",
                Action::ToggleCard,
                "Click a balloon or panel, or drag over an area, to make a 16:9, 1:1 or 9:16 picture for social media",
            ),
            (
                PickTool::Clip,
                "Collect",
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
        let on = tools.iter().find(|(tool, ..)| *tool == self.pick.tool);
        let cutting = self.pick.tool == PickTool::Cut;
        let otherwise = match self.pick.tool {
            PickTool::Cut => "Cut panels",
            PickTool::Pin => "Pin",
            _ => "Tools",
        };
        let name = on.map_or(otherwise, |(_, name, ..)| name);
        let button = egui::Button::new(tr(name)).selected(self.pick.is_on());
        let cutouts = &self.studios.cutouts;
        // The cut-outs and what else was made can be looked at without a comic too.
        if !self.has_comic() && cutouts.items.is_empty() {
            ui.add_enabled(false, button)
                .on_disabled_hover_text(tr(NO_COMIC));
            return;
        }
        {
            egui::containers::menu::MenuButton::from_button(button)
                .ui(ui, |ui| {
                    for (tool, name, action, about) in tools {
                        let label = format!("{name} ({})", hotkeys::primary_label(action));
                        let entry = egui::Button::selectable(self.pick.tool == tool, tr(label));
                        let entry = ui.add_enabled(self.has_comic(), entry);
                        if entry.on_hover_text(tr(about)).clicked() {
                            clicks.push(Click::Key(action));
                        }
                    }
                    let pin = egui::Button::selectable(self.pick.tool == PickTool::Pin, tr("Pin"));
                    let about = "Click a panel, or drag over an area, to pin it";
                    let pin = ui.add_enabled(self.has_comic(), pin);
                    if pin.on_hover_text(tr(about)).clicked() {
                        clicks.push(Click::PinTool);
                    }
                    let reel =
                        ui.add_enabled(self.has_comic(), egui::Button::new(tr("Panel reel...")));
                    let about = "A 15 to 60 second video from this page on, with the camera \
                                 going from panel to panel";
                    if reel.on_hover_text(tr(about)).clicked() {
                        clicks.push(Click::Reel);
                    }
                    let cut = egui::Button::selectable(cutting, tr("Cut panels..."));
                    let about = "Where several panels were taken for one, cut them apart by hand";
                    let cut = ui.add_enabled(self.has_comic(), cut);
                    if cut.on_hover_text(tr(about)).clicked() {
                        clicks.push(Click::CutPanels);
                    }
                    if !cutouts.items.is_empty() {
                        ui.separator();
                        let label = format!("Cut-outs ({})", cutouts.items.len());
                        let entry = ui.selectable_label(cutouts.open, tr(label));
                        if entry
                            .on_hover_text(tr("Show the cut-outs window"))
                            .clicked()
                        {
                            clicks.push(Click::Cutouts);
                        }
                    }
                })
                .0
                .on_hover_text(tr(
                    "Cut out objects, make cards and clips, or ask what is in the picture",
                ));
        }
    }

    /// Zoom out, reset, zoom in.
    fn draw_zoom_buttons(&self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        if ui
            .button(tr("-"))
            .on_hover_text(tr(format!(
                "Zoom out ({}, or {CTRL} + Scroll)",
                hotkeys::primary_label(Action::ZoomOut)
            )))
            .clicked()
        {
            clicks.push(Click::Zoom(0.8));
        }
        let zoom_pct = format!("{}%", (self.camera.zoom * 100.0).round() as u32);
        if ui
            .button(tr(zoom_pct))
            .on_hover_text(tr(format!(
                "Reset zoom and pan ({} or {})",
                hotkeys::primary_label(Action::WholePage),
                hotkeys::primary_label(Action::Escape)
            )))
            .clicked()
        {
            clicks.push(Click::ResetView);
        }
        if ui
            .button(tr("+"))
            .on_hover_text(tr(format!(
                "Zoom in ({}, or {CTRL} + Scroll)",
                hotkeys::primary_label(Action::ZoomIn)
            )))
            .clicked()
        {
            clicks.push(Click::Zoom(1.25));
        }
        if ui
            .selectable_label(self.settings.comfort.fit_width, tr("Width"))
            .on_hover_text(tr(format!(
                "Fit pages to the width of the window ({})",
                hotkeys::primary_label(Action::ToggleFit)
            )))
            .clicked()
        {
            clicks.push(Click::Key(Action::ToggleFit));
        }
    }
}

/// What a toolbar button asks for. Most do what their key does; the others are here.
enum Click {
    Key(Action),
    Library,
    Spread,
    Overview,
    Retranslate,
    PinTool,
    Reel,
    CutPanels,
    Cutouts,
    Zoom(f32),
    ResetView,
}

/// Full screen, hiding the toolbar, Settings and About.
fn draw_window_buttons(ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
    if ui
        .button(tr("Full"))
        .on_hover_text(tr(format!(
            "Toggle fullscreen ({})",
            hotkeys::primary_label(Action::ToggleFullscreen)
        )))
        .clicked()
    {
        clicks.push(Click::Key(Action::ToggleFullscreen));
    }

    if ui
        .button(tr("Hide"))
        .on_hover_text(tr(format!(
            "Hide toolbar ({})",
            hotkeys::primary_label(Action::ToggleHud)
        )))
        .clicked()
    {
        clicks.push(Click::Key(Action::ToggleHud));
    }

    if ui
        .button(tr("Settings"))
        .on_hover_text(tr(format!(
            "Open settings ({})",
            hotkeys::primary_label(Action::ToggleSettings)
        )))
        .clicked()
    {
        clicks.push(Click::Key(Action::ToggleSettings));
    }

    if ui
        .button(tr("About"))
        .on_hover_text(tr(format!(
            "About Paneltrail & hotkeys ({})",
            hotkeys::primary_label(Action::ToggleAbout)
        )))
        .clicked()
    {
        clicks.push(Click::Key(Action::ToggleAbout));
    }
}

/// Why a button about the pages is off.
const NO_COMIC: &str = "Open a comic first";

/// Comics in the history menu. Those read earlier are found in the library.
const MOST_LISTED: usize = 200;

/// What incognito does, for the hints.
const INCOGNITO: &str = "What you read stays out of the history, the library's row of begun \
    comics and the stats. The page you stop at is still remembered.";

/// A menu that stays open while its fields and buttons are used.
fn lasting_menu(button: egui::Button<'_>) -> egui::containers::menu::MenuButton<'_> {
    egui::containers::menu::MenuButton::from_button(button).config(
        egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
    )
}
