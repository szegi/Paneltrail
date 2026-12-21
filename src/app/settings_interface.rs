//! The options for how the interface itself looks.

use crate::options::Item;
use crate::state::AppSettings;

/// How large the interface is, and its high-contrast theme.
pub(super) fn interface_option(ui: &mut egui::Ui, settings: &mut AppSettings, item: Item) {
    let comfort = &mut settings.comfort;
    match item {
        Item::InterfaceSize => {
            ui.horizontal_wrapped(|ui| {
                ui.label("Interface size:");
                ui.add(
                    egui::Slider::new(&mut comfort.ui_scale, crate::appearance::SCALES)
                        .step_by(0.05)
                        .custom_formatter(|size, _| format!("{:.0}%", size * 100.0)),
                );
                if ui.small_button("100%").clicked() {
                    comfort.ui_scale = 1.0;
                }
            });
            ui.indent("interface_size_note", |ui| {
                ui.label(
                    egui::RichText::new("Ctrl and + or -  change it too, Ctrl and 0 goes back.")
                        .small()
                        .weak(),
                );
            });
        }
        Item::HighContrast => {
            ui.checkbox(
                &mut comfort.high_contrast_ui,
                "High-contrast interface: white on black, thick outlines",
            );
        }
        _ => {}
    }
}
