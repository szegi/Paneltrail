//! The options for how the interface itself looks.

use crate::lang::tr;
use crate::options::Item;
use crate::state::AppSettings;

/// How large the interface is, and its high-contrast theme.
pub(super) fn interface_option(ui: &mut egui::Ui, settings: &mut AppSettings, item: Item) {
    let comfort = &mut settings.comfort;
    match item {
        Item::Background => background_option(ui, comfort),
        Item::Dim => {
            night_options(ui, comfort);
        }
        Item::Language => {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Language of the program:"));
                for language in crate::lang::Language::ALL {
                    ui.radio_value(&mut comfort.language, language, tr(language.label()));
                }
            });
        }
        Item::InterfaceSize => {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Interface size:"));
                // The slider would run away from under the pointer if the interface grew while
                // it is dragged.
                let held = ui.scope_id().with("interface_size_held");
                let waiting: Option<f32> = ui.data(|d| d.get_temp(held));
                let mut size = waiting.unwrap_or(comfort.ui_scale);
                let slider = ui.add(
                    egui::Slider::new(&mut size, crate::appearance::SCALES)
                        .step_by(0.05)
                        .custom_formatter(|size, _| format!("{:.0}%", size * 100.0))
                        .custom_parser(|text| {
                            let number = text.trim().trim_end_matches('%').trim();
                            Some(number.parse::<f64>().ok()? / 100.0)
                        }),
                );
                if slider.is_pointer_button_down_on() || slider.dragged() {
                    ui.data_mut(|d| d.insert_temp(held, size));
                } else {
                    ui.data_mut(|d| d.remove::<f32>(held));
                    comfort.ui_scale = size;
                }
                if ui.button(tr("Reset")).clicked() {
                    comfort.ui_scale = 1.0;
                }
            });
            ui.indent("interface_size_note", |ui| {
                ui.label(
                    egui::RichText::new(tr(
                        "Ctrl and + or -  change it too, Ctrl and 0 goes back.",
                    ))
                    .small()
                    .weak(),
                );
            });
        }
        Item::HighContrast => {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Menus and windows:"));
                for theme in crate::comfort::Theme::ALL {
                    if ui
                        .radio_value(&mut comfort.theme, theme, tr(theme.label()))
                        .changed()
                    {
                        // Chosen by hand: the end of the night does not change it.
                        comfort.theme_before_night = None;
                    }
                }
            });
            ui.checkbox(
                &mut comfort.high_contrast_ui,
                tr("High-contrast interface: white on black, thick outlines"),
            );
        }
        _ => {}
    }
}

/// Darker and warmer pages, together or each on its own.
pub(super) fn night_options(ui: &mut egui::Ui, comfort: &mut crate::comfort::Comfort) {
    let mut night = comfort.is_night();
    let switch = ui.checkbox(&mut night, tr("Night mode"));
    let about = "Darker and warmer pages, and dark menus";
    if switch.on_hover_text(tr(about)).changed() {
        comfort.set_night(night);
    }
    ui.add(dim_slider(comfort));
    ui.add(
        super::drawing::percent_slider(&mut comfort.warmth).text(tr("Warm the page (less blue)")),
    );
}

/// How much darker the pages are drawn.
pub(super) fn dim_slider(comfort: &mut crate::comfort::Comfort) -> egui::Slider<'_> {
    egui::Slider::new(&mut comfort.dim, crate::comfort::DIM)
        .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
        .custom_parser(|s| Some(s.trim_end_matches('%').trim().parse::<f64>().ok()? / 100.0))
        .text(tr("Dim the page"))
}

/// Colors that are chosen with one click.
const BACKGROUNDS: [(&str, [u8; 3]); 5] = [
    ("Dark gray", crate::comfort::USUAL_BACKGROUND),
    ("Black", [0; 3]),
    ("Gray", [96; 3]),
    ("Paper", [236, 226, 204]),
    ("White", [255; 3]),
];

/// The same as small plates, for a row with little room.
pub(super) fn background_swatches(ui: &mut egui::Ui, comfort: &mut crate::comfort::Comfort) {
    let colors = crate::theme::of(ui.visuals());
    for (name, color) in BACKGROUNDS {
        let size = egui::Vec2::splat(crate::theme::CONTROL);
        let (place, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let here = comfort.background == color;
        let (width, edge) = if here {
            (3.0, colors.accent)
        } else {
            (1.0, colors.outline)
        };
        let [red, green, blue] = color;
        let circle = place.center();
        ui.painter()
            .circle_filled(circle, 10.0, egui::Color32::from_rgb(red, green, blue));
        ui.painter()
            .circle_stroke(circle, 11.0, egui::Stroke::new(width, edge));
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, here, tr(name))
        });
        if response.on_hover_text(tr(name)).clicked() {
            comfort.background = color;
        }
    }
}

/// The color around the page: one of a few, or any other.
fn background_option(ui: &mut egui::Ui, comfort: &mut crate::comfort::Comfort) {
    ui.horizontal_wrapped(|ui| {
        for (name, color) in BACKGROUNDS {
            ui.radio_value(&mut comfort.background, color, tr(name));
        }
    });
    ui.horizontal(|ui| {
        ui.color_edit_button_srgb(&mut comfort.background);
        ui.label(tr("Another color"));
    });
}
