// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The color filters, and dimming the page at night.

use super::CbzApp;
use super::drawing::percent_slider;
use crate::lang::tr;

impl CbzApp {
    /// Puts the chosen colour filter over what has been painted in `area`.
    pub(super) fn filter_colors(&self, painter: &egui::Painter, area: egui::Rect) {
        self.effects.color_filters.apply(
            painter,
            area,
            self.settings.color_filter,
            self.settings.color_filter_strength,
            self.settings.comfort.warmth,
        );
    }

    /// Makes what has been painted in `area` darker, for reading at night.
    pub(super) fn dim(&self, painter: &egui::Painter, area: egui::Rect) {
        let dim = self.settings.comfort.dim;
        if dim > 0.0 {
            let black = egui::Color32::from_black_alpha((dim * 255.0) as u8);
            painter.rect_filled(area, 0.0, black);
        }
    }

    /// The choice of colour filter, in Settings (with descriptions) and in the toolbar menu.
    pub(super) fn draw_color_filter_choice(&mut self, ui: &mut egui::Ui, describe: bool) {
        use crate::colorfilter::ColorFilter;
        let filter = &mut self.settings.color_filter;
        let mut pick = |ui: &mut egui::Ui, choice: ColorFilter| {
            ui.radio_value(filter, choice, tr(choice.label()))
                .on_hover_text(tr(choice.description()));
        };
        if describe {
            egui::Grid::new("color_filters")
                .num_columns(2)
                .spacing([24.0, 4.0])
                .show(ui, |ui| {
                    for pair in ColorFilter::ALL.chunks(2) {
                        pair.iter().for_each(|choice| pick(ui, *choice));
                        ui.end_row();
                    }
                });
            super::settings_notes::about_choice(ui, filter.description());
        } else {
            for choice in ColorFilter::ALL {
                pick(ui, choice);
            }
        }
        let on = self.settings.color_filter != ColorFilter::Off;
        // In the menu only once there is something to set.
        if on || describe {
            ui.add_enabled(on, percent_slider(&mut self.settings.color_filter_strength));
        }
        if let Some(error) = self.effects.color_filters.error() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr(format!(
                    "Color filters do not work on this computer: {error}"
                )),
            );
        }
    }
}
