//! Short rows for the settings: the name of an option, and what there is to say about it
//! behind a small sign at the end of the row.

use crate::lang::tr;
use egui::{Align, Layout, Response, Ui, vec2};

/// How wide the sign with the note is.
const SIGN: f32 = 24.0;

/// Room for the options of a row, and a sign at its end that tells more: where the pointer rests
/// on it, and also after a click, for fingers and keys.
pub(super) fn with_note<R>(ui: &mut Ui, note: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let room = ui.available_width() - SIGN - ui.spacing().item_spacing.x;
    ui.horizontal(|ui| {
        let inner = ui
            .vertical(|ui| {
                ui.set_width(room.max(0.0));
                add(ui)
            })
            .inner;
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| sign(ui, note));
        inner
    })
    .inner
}

fn sign(ui: &mut Ui, note: &str) {
    let note = tr(note);
    let height = ui.spacing().interact_size.y;
    let (place, response) = ui.allocate_exact_size(vec2(SIGN, height), egui::Sense::click());
    let colors = crate::theme::of(ui.visuals());
    let near = response.hovered() || response.has_focus();
    let ink = if near { colors.accent } else { colors.quiet };
    let circle = place.center();
    ui.painter()
        .circle_stroke(circle, 8.0, egui::Stroke::new(1.0, ink));
    let font = egui::FontId::proportional(12.0);
    ui.painter()
        .text(circle, egui::Align2::CENTER_CENTER, "?", font, ink);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("? {note}")));
    egui::Popup::menu(&response).show(|ui| {
        ui.set_max_width(300.0);
        // Menus stretch their lines from edge to edge.
        ui.with_layout(Layout::top_down(Align::Min), |ui| ui.label(note.as_str()));
    });
    if !egui::Popup::is_any_open(ui.ctx()) {
        response.on_hover_text(note.as_str());
    }
}

/// A box to tick, with a note at the end of its row.
pub(super) fn switch(ui: &mut Ui, on: &mut bool, name: &str, note: &str) -> Response {
    with_note(ui, note, |ui| ui.checkbox(on, tr(name)))
}

/// One of a few, side by side: beside the name where there is room, or else below it.
pub(super) fn choice<T: PartialEq + Copy>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    choices: impl IntoIterator<Item = (T, &'static str)>,
) -> bool {
    let choices: Vec<_> = choices
        .into_iter()
        .map(|(choice, name)| (choice, tr(name), String::new()))
        .collect();
    let font = egui::TextStyle::Button.resolve(ui.style());
    let width_of = |ui: &Ui, text: &str| {
        let text = text.to_owned();
        let galley = ui
            .painter()
            .layout_no_wrap(text, font.clone(), egui::Color32::WHITE);
        galley.size().x
    };
    let padding = 2.0 * ui.spacing().button_padding.x + 2.0;
    let buttons: f32 = choices
        .iter()
        .map(|(_, name, _)| width_of(ui, name) + padding)
        .sum();
    let buttons = buttons + 8.0;
    let name = tr(name);
    let free = ui.available_width() - width_of(ui, &name) - buttons;
    if free < 3.0 * ui.spacing().item_spacing.x {
        ui.label(name);
        return crate::theme::segments(ui, value, choices);
    }
    // As high as the plate, for the name to stand at the middle of it.
    let height = ui.spacing().interact_size.y + 6.0;
    ui.horizontal(|ui| {
        ui.set_min_height(height);
        ui.label(name);
        ui.add_space(ui.available_width() - buttons);
        crate::theme::segments(ui, value, choices)
    })
    .inner
}

/// What the chosen one of a list means. The others tell it where the pointer rests on them.
pub(super) fn about_choice(ui: &mut Ui, about: &str) {
    ui.indent(("about_choice", about), |ui| {
        ui.label(egui::RichText::new(tr(about)).small().weak());
    });
}
