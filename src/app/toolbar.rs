// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The toolbar, at the top or floating, and hiding it while reading.

use super::tool::PickTool;
use super::{CbzApp, SpreadMode};
use crate::comfort;
use crate::hotkeys::{self, Action, CTRL};

impl CbzApp {
    pub(super) fn toggle_hud(&mut self) {
        self.show_hud = !self.show_hud;
        self.rest.show_bar();
    }

    /// Hides the toolbar and the pointer while nothing moves. Says whether the toolbar lies
    /// over the page, which keeps its size while the bar comes and goes.
    pub(super) fn watch_rest(&mut self, ctx: &egui::Context, window: egui::Rect) -> bool {
        let reading = self.total_pages > 0 && !self.overview.is_open() && !self.library.is_open();
        if !self.settings.comfort.auto_hide || !reading {
            self.rest = comfort::Rest::default();
            return false;
        }
        let hold = self.dialog_open()
            || self.show_settings
            || self.dragging_slider
            || self.thumb_menu.is_open()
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
        let again = self
            .rest
            .watch(now, seconds, &pointer, window.top(), self.bar_height);
        if let Some(seconds) = again {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(seconds));
        }
        true
    }

    /// The toolbar over the page, as much of it as has slid in.
    pub(super) fn draw_floating_toolbar(&mut self, ctx: &egui::Context, window: egui::Rect) {
        let shown = self.rest.shown();
        if shown <= 0.0 {
            return;
        }
        let corner = window.min - egui::vec2(0.0, self.bar_height * (1.0 - shown));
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
        self.bar_height = bar.response.rect.height();
    }

    pub(super) fn draw_thumb_menu(&mut self, ctx: &egui::Context, window: egui::Rect) {
        let mut menu = std::mem::take(&mut self.thumb_menu);
        let pick = menu.show(ctx, window, |pick| match pick {
            comfort::Pick::Guided => self.guided,
            comfort::Pick::Translate => self.show_translation,
            comfort::Pick::Cover => self.covering(),
            comfort::Pick::Pin | comfort::Pick::Library => false,
            comfort::Pick::Toolbar => self.show_hud,
        });
        self.thumb_menu = menu;
        let Some(pick) = pick else { return };
        match pick {
            comfort::Pick::Guided => self.toggle_guided(),
            comfort::Pick::Translate => self.show_translation = !self.show_translation,
            comfort::Pick::Cover => self.settings.cover_unread = !self.settings.cover_unread,
            comfort::Pick::Pin => self.ask_for_pin(),
            comfort::Pick::Library => self.open_library(ctx),
            comfort::Pick::Toolbar => self.toggle_hud(),
        }
        ctx.request_repaint();
    }

    pub(super) fn draw_toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
                    // Keeps all the buttons on one row in a window of the usual size.
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui
                        .button("Open")
                        .on_hover_text(format!(
                            "Open comic archive ({})",
                            hotkeys::primary_label(Action::Open)
                        ))
                        .clicked()
                    {
                        self.pick_file();
                    }
                    if ui
                        .selectable_label(self.library.is_open(), "Library")
                        .on_hover_text(format!(
                            "Covers of all comics in a folder ({})",
                            hotkeys::primary_label(Action::ToggleLibrary)
                        ))
                        .clicked()
                    {
                        if self.library.is_open() {
                            self.library.close();
                        } else {
                            self.open_library(ctx);
                        }
                    }
                    lasting_menu("History").ui(ui, |ui| {
                        if self.history.entries.is_empty() {
                            ui.label("Comics you read will be listed here.");
                        }
                        let picked = egui::ScrollArea::vertical()
                            .max_height(400.0)
                            .show(ui, |ui| self.draw_history(ui, usize::MAX));
                        if picked.inner {
                            ui.close();
                        }
                    })
                    .0
                    .on_hover_text("Comics you read and where you stopped");
                    if !self.comic.bookmarks.is_empty() {
                        egui::containers::menu::MenuButton::new("Contents")
                            .ui(ui, |ui| self.draw_contents(ui))
                            .0
                            .on_hover_text("Chapters marked in this comic");
                    }

                    if self.total_pages > 0 {
                        let label = match self.pins.len() {
                            0 => "Pins".into(),
                            n => format!("Pins ({n})"),
                        };
                        if ui
                            .button(label)
                            .on_hover_text(format!(
                                "Pictures of what you pinned in this comic, to jump back to ({}). \
                                 {} pins the panel or view on screen",
                                hotkeys::primary_label(Action::TogglePinboard),
                                hotkeys::primary_label(Action::Pin)
                            ))
                            .clicked()
                        {
                            self.open_pinboard();
                        }
                    }

                    if ui
                        .button("Stats")
                        .on_hover_text(format!(
                            "Time left, bedtime and reading calendar ({})",
                            hotkeys::primary_label(Action::ToggleReading)
                        ))
                        .clicked()
                    {
                        if self.habits.open {
                            self.habits.open = false;
self.pins.close();
                        } else {
                            self.open_habits();
                        }
                    }

                    ui.separator();

                    let spread_label = match self.spread_mode {
                        SpreadMode::Single => "1 Page",
                        SpreadMode::Double => "2 Pages",
                        SpreadMode::Scroll => "Scroll",
                    };
                    if ui
                        .button(spread_label)
                        .on_hover_text(format!(
                            "One page, two pages side by side, or all pages in one strip to \
                             scroll through, as webtoons are read ({})",
                            hotkeys::primary_label(Action::ToggleSpread)
                        ))
                        .clicked()
                    {
                        self.toggle_spread_mode();
                    }

                    let rtl_label = if self.rtl_mode { "RTL" } else { "LTR" };
                    if ui
                        .button(rtl_label)
                        .on_hover_text(format!(
                            "Toggle Manga Right-to-Left ({})",
                            hotkeys::primary_label(Action::ToggleRtl)
                        ))
                        .clicked()
                    {
                        self.rtl_mode = !self.rtl_mode;
                    }

                    if ui
                        .selectable_label(self.guided, "Guided")
                        .on_hover_text(format!(
                            "Panel-by-panel guided view ({})",
                            hotkeys::primary_label(Action::ToggleGuided)
                        ))
                        .clicked()
                    {
                        self.toggle_guided();
                    }
                    if ui
                        .selectable_label(
                            self.overview.is_open() || self.overview_window.is_open(),
                            "Overview",
                        )
                        .on_hover_text(format!(
                            "Bird's-eye view of all pages ({})",
                            hotkeys::primary_label(Action::ToggleOverview)
                        ))
                        .clicked()
                        && self.total_pages > 0
                    {
                        if self.overview.is_open() {
                            self.leave_overview(self.current_page);
                        } else {
                            self.toggle_overview();
                        }
                    }
                    if ui
                        .selectable_label(self.show_panel_map, "Panels")
                        .on_hover_text(format!(
                            "Panel map: see the panels and click one to jump to it ({})",
                            hotkeys::primary_label(Action::TogglePanelMap)
                        ))
                        .clicked()
                    {
                        self.show_panel_map = !self.show_panel_map;
                    }
                    if ui
                        .selectable_label(self.show_translation, "Translate")
                        .on_hover_text(format!(
                            "Overlay a translation of every balloon ({})",
                            hotkeys::primary_label(Action::ToggleTranslation)
                        ))
                        .clicked()
                    {
                        self.show_translation = !self.show_translation;
                    }
                    let menu = lasting_menu("...").ui(ui, |ui| self.draw_translation_menu(ui));
                    if menu
                        .0
                        .on_hover_text("Translate the whole comic or one page again")
                        .clicked()
                    {
                        self.retranslate_page = self.current_page + 1;
                    }
                    if ui
                        .selectable_label(self.tool == PickTool::Extract, "Extract")
                        .on_hover_text(format!(
                            "Click objects to cut them out and collect them in the cut-outs window ({})",
                            hotkeys::primary_label(Action::ToggleExtract)
                        ))
                        .clicked()
                    {
                        self.toggle_extract();
                    }
                    if !self.cutouts.items.is_empty()
                        && ui
                            .selectable_label(self.cutouts.open, format!("Cut-outs ({})", self.cutouts.items.len()))
                            .on_hover_text("Show the cut-outs window")
                            .clicked()
                    {
                        self.cutouts.open = !self.cutouts.open;
                    }
                    if ui
                        .selectable_label(self.tool == PickTool::Card, "Card")
                        .on_hover_text(format!(
                            "Click a balloon or panel, or drag over an area, to make a 16:9 or 9:16 picture for social media ({})",
                            hotkeys::primary_label(Action::ToggleCard)
                        ))
                        .clicked()
                    {
                        self.toggle_card();
                    }
                    if ui
                        .selectable_label(self.tool == PickTool::Xray, "X-ray")
                        .on_hover_text(format!(
                            "Click anything in the picture, or drag over an area, to learn what it is ({})",
                            hotkeys::primary_label(Action::ToggleXray)
                        ))
                        .clicked()
                    {
                        self.toggle_xray();
                    }
                    lasting_menu("Effects")
                        .ui(ui, |ui| self.draw_effects_menu(ui))
                        .0
                        .on_hover_text(format!(
                            "Spoiler cover ({}), depth effect ({}) and color filters ({})",
                            hotkeys::primary_label(Action::ToggleCover),
                            hotkeys::primary_label(Action::ToggleDepth),
                            hotkeys::primary_label(Action::NextColorFilter)
                        ));

                    ui.separator();

                    if ui
                        .button("-")
                        .on_hover_text(format!("Zoom out ({CTRL} + Scroll)"))
                        .clicked()
                    {
                        self.apply_zoom(0.8);
                    }
                    let zoom_pct = format!("{}%", (self.zoom * 100.0).round() as u32);
                    if ui
                        .button(zoom_pct)
                        .on_hover_text(format!(
                            "Reset zoom and pan ({})",
                            hotkeys::primary_label(Action::Escape)
                        ))
                        .clicked()
                    {
                        self.reset_view();
                    }
                    if ui
                        .button("+")
                        .on_hover_text(format!("Zoom in ({CTRL} + Scroll)"))
                        .clicked()
                    {
                        self.apply_zoom(1.25);
                    }

                    ui.separator();

                    if ui
                        .button("Full")
                        .on_hover_text(format!(
                            "Toggle fullscreen ({})",
                            hotkeys::primary_label(Action::ToggleFullscreen)
                        ))
                        .clicked()
                    {
                        self.toggle_fullscreen(ctx);
                    }

                    if ui
                        .button("Hide")
                        .on_hover_text(format!(
                            "Hide toolbar ({})",
                            hotkeys::primary_label(Action::ToggleHud)
                        ))
                        .clicked()
                    {
                        self.show_hud = false;
                    }

                    if ui
                        .button("Settings")
                        .on_hover_text(format!(
                            "Open settings ({})",
                            hotkeys::primary_label(Action::ToggleSettings)
                        ))
                        .clicked()
                    {
                        self.show_settings = !self.show_settings;
                        if self.show_settings {
                            self.show_about = false;
                            self.habits.open = false;
self.pins.close();
                        }
                    }

                    if ui
                        .button("About")
                        .on_hover_text(format!(
                            "About Paneltrail & hotkeys ({})",
                            hotkeys::primary_label(Action::ToggleAbout)
                        ))
                        .clicked()
                    {
                        self.show_about = !self.show_about;
                        if self.show_about {
                            self.show_settings = false;
                            self.habits.open = false;
self.pins.close();
                        }
                    }

                    /* if let Some(name) = self
                        .current_file
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                    {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(name);
                        });
                    } */
                });
    }
}

/// A menu that stays open while its fields and buttons are used.
fn lasting_menu(label: &str) -> egui::containers::menu::MenuButton<'_> {
    egui::containers::menu::MenuButton::new(label).config(
        egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
    )
}
