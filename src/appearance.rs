//! How the interface itself looks, apart from the pages: its size, and a theme with strong
//! contrast. The size follows egui's own keys for it (`Ctrl` and `+`, `-`, `0`) as well as the
//! setting, so what the reader chose with the keys is kept for the next start.

use crate::comfort::Comfort;
use crate::theme;
use eframe::egui;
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
    /// Whether the bar with the name of the window got its colors since the window shows.
    title_bar: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            scale: 1.0,
            high_contrast: None,
            theme: None,
            title_bar: false,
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
        if self.high_contrast.is_none() {
            ctx.on_end_pass("typing", std::sync::Arc::new(|ui| mark_typing(ui)));
        }
        if self.high_contrast != Some(comfort.high_contrast_ui) {
            self.high_contrast = Some(comfort.high_contrast_ui);
            set_theme(ctx, comfort.high_contrast_ui);
        }
        // Only their opacity changes: nothing moves.
        let appearing = if comfort.smooth {
            theme::APPEARING
        } else {
            0.0
        };
        if ctx.global_style().animation_time != appearing {
            ctx.all_styles_mut(|style| style.animation_time = appearing);
        }
        if self.theme != Some(comfort.theme) {
            self.theme = Some(comfort.theme);
            ctx.set_theme(match comfort.theme {
                crate::comfort::Theme::System => egui::ThemePreference::System,
                crate::comfort::Theme::Light => egui::ThemePreference::Light,
                crate::comfort::Theme::Dark => egui::ThemePreference::Dark,
            });
        }
        if cfg!(windows) && !self.title_bar {
            self.title_bar = ctx.cumulative_frame_nr() >= SHOWN;
            if self.title_bar {
                color_title_bar(ctx);
            } else {
                ctx.request_repaint();
            }
        }
    }
}

/// The first frame in which the window shows.
const SHOWN: u64 = 2;

/// Tells Windows the theme once more. egui does so in the first frame, while the window is
/// still hidden, and then only the letters of its name change: white ones on a white bar.
fn color_title_bar(ctx: &egui::Context) {
    let theme = match ctx.options(|options| options.theme_preference) {
        egui::ThemePreference::System => egui::SystemTheme::SystemDefault,
        egui::ThemePreference::Light => egui::SystemTheme::Light,
        egui::ThemePreference::Dark => egui::SystemTheme::Dark,
    };
    ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(theme));
}

/// With strong contrast, draws a bright outline around the field that is typed in. egui gives it
/// the color of chosen words, which is black there.
fn mark_typing(ui: &egui::Ui) {
    let colors = theme::of(ui.visuals());
    let ctx = ui.ctx();
    if *colors != theme::CONTRAST || !ctx.text_edit_focused() {
        return;
    }
    let field = ctx.memory(|m| m.focused());
    if let Some(field) = field.and_then(|id| ctx.read_response(id)) {
        let painter =
            egui::Painter::new(ctx.clone(), field.layer_id, field.interact_rect.expand(2.0));
        let line = egui::Stroke::new(2.0, colors.accent);
        painter.rect_stroke(field.rect, 6.0, line, egui::StrokeKind::Inside);
    }
}

fn set_theme(ctx: &egui::Context, high_contrast: bool) {
    let (dark, light) = if high_contrast {
        (&theme::CONTRAST, &theme::CONTRAST)
    } else {
        (&theme::DARK, &theme::LIGHT)
    };
    ctx.set_visuals_of(egui::Theme::Dark, theme::visuals(dark));
    ctx.set_visuals_of(egui::Theme::Light, theme::visuals(light));
    ctx.all_styles_mut(theme::set_sizes);
}

#[cfg(test)]
pub mod contrast;

#[cfg(test)]
#[path = "appearance_tests.rs"]
mod tests;
