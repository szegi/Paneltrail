//! The bar of the picture tool that is on, in place of the toolbar and as high as it, so that the
//! page stays where it is: what the tool is, what to do, and the way out.

use super::CbzApp;
use super::badges::Mode;
use super::tool::PickTool;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::theme;
use egui::{Color32, Stroke};
use std::time::Duration;

/// How long the bar is shown where the toolbar is hidden. The name stays after that.
const SECONDS: f64 = 3.0;

impl PickTool {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Extract => "Cut out objects",
            Self::Card => "Make a card",
            Self::Clip => "Collect panels",
            Self::Cut => "Cut panels",
            Self::Pin => "Pin",
            Self::Xray | Self::None => "X-ray",
        }
    }

    /// What to do, in no more than 60 letters.
    fn instruction(self) -> &'static str {
        match self {
            Self::Extract => "Click an object to cut it out. Shift+click adds to it",
            Self::Card => "Click a balloon or a panel, or drag over an area",
            Self::Clip => "Click panels in their order, on any pages",
            Self::Cut => "Click where one panel ends and the next begins",
            Self::Pin => "Click a panel, or drag over an area, to pin it",
            Self::Xray | Self::None => "Click anything, or drag over an area, to learn what it is",
        }
    }

    /// The rest of what the tool can do, a line for each.
    fn help(self) -> &'static [&'static str] {
        const KEYS: &str = "Tab and Enter choose a panel without a mouse.";
        match self {
            Self::Extract => &[
                "Rest the pointer on an object to see its outline.",
                "A right click takes a part away.",
                "Ctrl+Z takes the last step back.",
                KEYS,
            ],
            Self::Card => &["The card opens in a window of its own.", KEYS],
            Self::Clip => &[
                "Click a panel again to take it out.",
                "Drag over an area to take just that.",
                "The panels may come from several comics.",
                KEYS,
            ],
            Self::Cut => &[
                "A right click turns the line.",
                "The buttons below undo a cut or forget them all.",
            ],
            Self::Pin => &["The pins are on the pinboard, to jump back to.", KEYS],
            Self::Xray | Self::None => &["The answer opens beside the page.", KEYS],
        }
    }
}

impl CbzApp {
    /// Whether the bar of a tool takes the place of the toolbar.
    pub(super) fn has_tool_bar(&self) -> bool {
        self.pick.is_on()
            && self.book.pages > 0
            && !self.library.is_open()
            && !self.overview.is_open()
    }

    /// The bar of the tool: docked where the toolbar is, or else over the page for a moment, and
    /// then only the name of the tool in the corner.
    pub(super) fn draw_tool_bar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        window: egui::Rect,
        docked: bool,
    ) {
        let colors = theme::of(ui.visuals());
        let frame = egui::Frame::side_top_panel(ui.style()).fill(colors.chosen);
        if docked {
            egui::Panel::top("top_bar")
                .frame(frame)
                .show(ui, |ui| self.draw_tool_row(ui));
            return;
        }
        let now = Self::now(ctx);
        let tool = self.pick.tool;
        let since = match self.aids.tool_since {
            Some((known, since)) if known == tool => since,
            _ => now,
        };
        self.aids.tool_since = Some((tool, since));
        let left = since + SECONDS - now;
        // Hidden while the pointer rests, it slides in again near the upper edge.
        let called = self.chrome.hud && self.aids.rest.shown() > 0.0;
        let near = ctx.input(|i| {
            i.pointer
                .hover_pos()
                .is_some_and(|at| at.y < window.top() + 60.0)
        });
        if left > 0.0 || near || called || egui::Popup::is_any_open(ctx) {
            if left > 0.0 {
                ctx.request_repaint_after(Duration::from_secs_f64(left));
            }
            let bar = egui::Area::new(egui::Id::unique("floating_tool_bar"))
                .fixed_pos(window.min)
                .constrain(false)
                .show(ctx, |ui| {
                    frame.show(ui, |ui| {
                        ui.set_width(window.width() - frame.total_margin().sum().x);
                        self.draw_tool_row(ui);
                    });
                });
            self.aids.bar_height = bar.response.rect.height();
            return;
        }
        egui::Area::new(egui::Id::unique("tool_name"))
            .fixed_pos(window.left_top() + egui::vec2(16.0, 16.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(colors.chosen)
                    .corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        let name = egui::RichText::new(tr(tool.name()));
                        let name = name.family(theme::semibold()).color(colors.on_chosen);
                        ui.add(egui::Label::new(name).extend());
                    });
            });
    }

    /// The name, what to do, help and the way out.
    fn draw_tool_row(&mut self, ui: &mut egui::Ui) {
        let tool = self.pick.tool;
        let colors = theme::of(ui.visuals());
        let row = egui::vec2(ui.available_width(), theme::CONTROL);
        let left = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(row, left, |ui| {
            let ink = Stroke::new(1.0, colors.on_chosen);
            let visuals = ui.visuals_mut();
            visuals.override_text_color = Some(colors.on_chosen);
            let widgets = &mut visuals.widgets;
            for state in [
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
                &mut widgets.open,
            ] {
                state.weak_bg_fill = Color32::TRANSPARENT;
                state.fg_stroke = ink;
                state.bg_stroke = Stroke::new(1.0, colors.on_chosen);
            }
            widgets.inactive.bg_stroke = Stroke::NONE;
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            ui.label(egui::RichText::new(tr(tool.name())).family(theme::semibold()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let finish = format!("Finish ({})", hotkeys::primary_label(Action::Escape));
                let button = egui::Button::new(tr(finish)).stroke(ink);
                if ui.add(button).clicked() {
                    self.turn_off(Mode::Tool);
                }
                ui.menu_button(tr("Help"), |ui| {
                    ui.visuals_mut().override_text_color = None;
                    ui.set_max_width(320.0);
                    for line in tool.help() {
                        ui.add(egui::Label::new(tr(*line)).wrap());
                    }
                });
                let instruction = match tool {
                    PickTool::Cut => self.cutting_state(),
                    PickTool::Clip => self.collecting_state(),
                    _ => None,
                };
                let instruction = tr(instruction.unwrap_or(tool.instruction()));
                let place = ui.available_rect_before_wrap();
                let middle = egui::Layout::centered_and_justified(egui::Direction::LeftToRight);
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(place).layout(middle),
                    |ui| ui.add(egui::Label::new(instruction).truncate()),
                );
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instructions_are_short() {
        for tool in [
            PickTool::Xray,
            PickTool::Extract,
            PickTool::Card,
            PickTool::Clip,
            PickTool::Cut,
            PickTool::Pin,
        ] {
            assert!(tool.instruction().chars().count() <= 60, "{tool:?}");
            assert!(!tool.help().is_empty());
        }
    }
}
