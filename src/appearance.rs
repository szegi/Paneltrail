//! How the interface itself looks, apart from the pages: its size, and a theme with strong
//! contrast. The size follows egui's own keys for it (`Ctrl` and `+`, `-`, `0`) as well as the
//! setting, so what the reader chose with the keys is kept for the next start.

use crate::comfort::Comfort;
use eframe::egui;
use egui::{Color32, Stroke};
use std::ops::RangeInclusive;

/// How much larger or smaller than usual the interface may be made.
pub const SCALES: RangeInclusive<f32> = 0.75..=2.0;

/// Sizes closer than this are the same.
const SAME: f32 = 0.001;

/// What is on screen of the settings here.
pub struct Appearance {
    scale: f32,
    /// `None` until the first theme is set.
    high_contrast: Option<bool>,
    theme: Option<crate::comfort::Theme>,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            scale: 1.0,
            high_contrast: None,
            theme: None,
        }
    }
}

/// What to do about the size of the interface.
#[derive(Debug, PartialEq)]
pub enum Scale {
    Keep,
    /// The reader changed it with the keys: the setting follows.
    Adopt(f32),
    /// The setting changed: the interface follows.
    Apply(f32),
}

/// Compares the size on screen (`actual`) with the one last put there (`applied`) and the one
/// the setting asks for (`wanted`).
pub fn next_scale(applied: f32, actual: f32, wanted: f32) -> Scale {
    let allowed = |size: f32| {
        if size.is_finite() {
            size.clamp(*SCALES.start(), *SCALES.end())
        } else {
            1.0
        }
    };
    if (actual - applied).abs() > SAME {
        let kept = allowed(actual);
        return if (kept - actual).abs() > SAME {
            Scale::Apply(kept)
        } else {
            Scale::Adopt(kept)
        };
    }
    let wanted = allowed(wanted);
    if (wanted - applied).abs() > SAME {
        Scale::Apply(wanted)
    } else {
        Scale::Keep
    }
}

impl Appearance {
    /// Called every frame: brings the interface to what the settings say.
    pub fn update(&mut self, ctx: &egui::Context, comfort: &mut Comfort) {
        match next_scale(self.scale, ctx.zoom_factor(), comfort.ui_scale) {
            Scale::Keep => {}
            Scale::Adopt(size) => {
                comfort.ui_scale = size;
                self.scale = size;
            }
            Scale::Apply(size) => {
                ctx.set_zoom_factor(size);
                comfort.ui_scale = size;
                self.scale = size;
            }
        }
        if self.high_contrast != Some(comfort.high_contrast_ui) {
            self.high_contrast = Some(comfort.high_contrast_ui);
            set_theme(ctx, comfort.high_contrast_ui);
        }
        if self.theme != Some(comfort.theme) {
            self.theme = Some(comfort.theme);
            ctx.set_theme(match comfort.theme {
                crate::comfort::Theme::System => egui::ThemePreference::System,
                crate::comfort::Theme::Light => egui::ThemePreference::Light,
                crate::comfort::Theme::Dark => egui::ThemePreference::Dark,
            });
        }
    }
}

fn set_theme(ctx: &egui::Context, high_contrast: bool) {
    let (dark, light) = if high_contrast {
        (high_contrast_visuals(), high_contrast_visuals())
    } else {
        (dark_visuals(), light_visuals())
    };
    ctx.set_visuals_of(egui::Theme::Dark, dark);
    ctx.set_visuals_of(egui::Theme::Light, light);
}

/// egui's own, with messages that can be read.
fn dark_visuals() -> egui::Visuals {
    egui::Visuals {
        error_fg_color: Color32::from_rgb(255, 128, 128),
        ..egui::Visuals::dark()
    }
}

fn light_visuals() -> egui::Visuals {
    egui::Visuals {
        error_fg_color: Color32::from_rgb(176, 0, 0),
        warn_fg_color: Color32::from_rgb(140, 70, 0),
        ..egui::Visuals::light()
    }
}

const BLACK: Color32 = Color32::BLACK;
const WHITE: Color32 = Color32::WHITE;
const YELLOW: Color32 = Color32::from_rgb(255, 221, 0);

/// White on black with thick outlines, and yellow for what is under the pointer or chosen.
pub fn high_contrast_visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BLACK;
    visuals.window_fill = BLACK;
    visuals.extreme_bg_color = BLACK;
    visuals.faint_bg_color = Color32::from_gray(24);
    visuals.window_stroke = Stroke::new(2.0, WHITE);
    visuals.hyperlink_color = Color32::from_rgb(120, 200, 255);
    visuals.warn_fg_color = YELLOW;
    visuals.error_fg_color = Color32::from_rgb(255, 120, 120);
    visuals.selection.bg_fill = YELLOW;
    visuals.selection.stroke = Stroke::new(2.0, BLACK);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_gray(200));
    widgets.noninteractive.fg_stroke = Stroke::new(1.5, WHITE);
    for (state, fill) in [
        (&mut widgets.inactive, 30),
        (&mut widgets.hovered, 60),
        (&mut widgets.active, 76),
        (&mut widgets.open, 60),
    ] {
        state.weak_bg_fill = Color32::from_gray(fill);
        state.bg_fill = Color32::from_gray(fill);
        state.fg_stroke = Stroke::new(1.5, WHITE);
        state.bg_stroke = Stroke::new(1.5, WHITE);
    }
    for state in [&mut widgets.hovered, &mut widgets.active] {
        state.bg_stroke = Stroke::new(2.5, YELLOW);
    }
    visuals
}

#[cfg(test)]
#[path = "appearance_tests.rs"]
mod tests;
