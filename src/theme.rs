//! The colors and sizes of the interface, in one place: a light, a dark and a high-contrast set.
//! What is drawn over the pictures of a comic has colors of its own, see [`GLOW`].

use crate::lang::tr;
use eframe::egui;
use egui::{Color32, FontFamily, FontId, Stroke, TextStyle, vec2};
use std::sync::atomic::{AtomicBool, Ordering};

/// Marks what is chosen or being read, on pictures and on dark ground only.
pub const GLOW: Color32 = Color32::from_rgb(255, 170, 40);

/// Behind a picture that is being made into something: a card, a clip or a cut-out.
pub const TABLE: Color32 = Color32::from_gray(40);

/// How high a button is on a bar, so that it is easily hit.
pub const CONTROL: f32 = 28.0;

/// The same in a window.
pub const WINDOW_CONTROL: f32 = 32.0;

/// What the bar of a scrolled list takes from its width.
pub const SCROLL_STRIP: f32 = 14.0;

/// Between the toolbar and a window below it.
pub const WINDOW_GAP: f32 = 8.0;

/// How long a window or a message takes to appear.
pub const APPEARING: f32 = 0.12;

/// The width of the panel beside a picture that is being made into something.
const SIDE_PANEL: f32 = 280.0;

#[derive(Debug, PartialEq)]
pub struct Palette {
    /// Behind everything.
    pub ground: Color32,
    /// Windows, menus and cards.
    pub surface: Color32,
    /// Buttons.
    pub button: Color32,
    pub hovered: Color32,
    pub pressed: Color32,
    pub text: Color32,
    /// Explanations.
    pub quiet: Color32,
    /// Around fields, buttons and boxes to tick.
    pub outline: Color32,
    /// Between parts of a window, where nothing is clicked.
    pub line: Color32,
    /// The one color that stands out.
    pub accent: Color32,
    pub on_accent: Color32,
    /// The ground of what is chosen, and the text on it.
    pub chosen: Color32,
    pub on_chosen: Color32,
    pub error: Color32,
    pub warning: Color32,
    pub link: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const LIGHT: Palette = Palette {
    ground: rgb(0xF5F5F4),
    surface: rgb(0xFFFFFF),
    button: rgb(0xE7E7E5),
    hovered: rgb(0xD9D9D6),
    pressed: rgb(0xC6C6C2),
    text: rgb(0x1C1C1A),
    quiet: rgb(0x5A5A57),
    outline: rgb(0x7D7D79),
    line: rgb(0xD0D0CC),
    accent: rgb(0x9A5200),
    on_accent: rgb(0xFFFFFF),
    chosen: rgb(0xFFD08C),
    on_chosen: rgb(0x4A2800),
    error: rgb(0xB00000),
    warning: rgb(0x8C4600),
    link: rgb(0x00569E),
};

pub const DARK: Palette = Palette {
    ground: rgb(0x161616),
    surface: rgb(0x202020),
    button: rgb(0x303030),
    hovered: rgb(0x3E3E3D),
    pressed: rgb(0x4C4C4A),
    text: rgb(0xF0F0EE),
    quiet: rgb(0xADADA9),
    outline: rgb(0x7E7E7A),
    line: rgb(0x3C3C3A),
    accent: rgb(0xFFAA28),
    on_accent: rgb(0x1C1C1A),
    chosen: rgb(0x6B4700),
    on_chosen: rgb(0xFFE0B0),
    error: rgb(0xFF8080),
    warning: rgb(0xFFB366),
    link: rgb(0x7CC4FF),
};

/// White on black, and yellow for what is under the pointer or chosen.
pub const CONTRAST: Palette = Palette {
    ground: rgb(0x000000),
    surface: rgb(0x000000),
    button: rgb(0x1E1E1E),
    hovered: rgb(0x3C3C3C),
    pressed: rgb(0x4C4C4C),
    text: rgb(0xFFFFFF),
    quiet: rgb(0xE0E0E0),
    outline: rgb(0xFFFFFF),
    line: rgb(0xC8C8C8),
    accent: rgb(0xFFDD00),
    on_accent: rgb(0x000000),
    chosen: rgb(0xFFDD00),
    on_chosen: rgb(0x000000),
    error: rgb(0xFF8080),
    warning: rgb(0xFFDD00),
    link: rgb(0x78C8FF),
};

/// The colors that are on screen now.
pub fn of(visuals: &egui::Visuals) -> &'static Palette {
    if visuals.panel_fill == CONTRAST.ground {
        &CONTRAST
    } else if visuals.dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

static HAS_SEMIBOLD: AtomicBool = AtomicBool::new(false);

/// Called once the fonts are installed: without them egui knows no such family.
pub fn semibold_is_there() {
    HAS_SEMIBOLD.store(true, Ordering::Relaxed);
}

/// The letters of headings, names of parts and main buttons.
pub fn semibold() -> FontFamily {
    if HAS_SEMIBOLD.load(Ordering::Relaxed) {
        FontFamily::Name(crate::fonts::SEMIBOLD.into())
    } else {
        FontFamily::Proportional
    }
}

/// A word or a line that stands out from the text around it.
pub fn strong(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    ui.label(egui::RichText::new(text).family(semibold()))
}

/// What egui draws its buttons, windows and texts with.
pub fn visuals(colors: &Palette) -> egui::Visuals {
    let strong = *colors == CONTRAST;
    let dark = *colors != LIGHT;
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let thick = if strong { 1.5 } else { 1.0 };
    visuals.panel_fill = colors.ground;
    visuals.window_fill = colors.surface;
    visuals.window_stroke = Stroke::new(if strong { 2.0 } else { 1.0 }, colors.outline);
    visuals.extreme_bg_color = colors.surface;
    visuals.faint_bg_color = if strong {
        Color32::from_gray(24)
    } else {
        colors.button.gamma_multiply(0.5)
    };
    visuals.weak_text_color = Some(colors.quiet);
    visuals.hyperlink_color = colors.link;
    visuals.warn_fg_color = colors.warning;
    visuals.error_fg_color = colors.error;
    visuals.selection.bg_fill = colors.chosen;
    visuals.selection.stroke = Stroke::new(thick, colors.on_chosen);
    visuals.window_corner_radius = 10.into();
    visuals.menu_corner_radius = 6.into();
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = colors.surface;
    widgets.noninteractive.weak_bg_fill = colors.surface;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors.line);
    widgets.noninteractive.fg_stroke = Stroke::new(thick, colors.text);
    let edge = if strong { colors.accent } else { colors.quiet };
    let wide = if strong { 2.5 } else { 1.0 };
    for (state, fill, stroke) in [
        (
            &mut widgets.inactive,
            colors.button,
            (thick, colors.outline),
        ),
        (&mut widgets.hovered, colors.hovered, (wide, edge)),
        (&mut widgets.active, colors.pressed, (wide, edge)),
        (&mut widgets.open, colors.hovered, (thick, colors.outline)),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.fg_stroke = Stroke::new(thick, colors.text);
        state.bg_stroke = Stroke::new(stroke.0, stroke.1);
        state.corner_radius = 6.into();
        state.expansion = 0.0;
    }
    visuals
}

/// Letters and rows large enough to be read and hit.
pub fn set_sizes(style: &mut egui::Style) {
    let font = |size| FontId::new(size, FontFamily::Proportional);
    style.text_styles = [
        (TextStyle::Small, font(12.0)),
        (TextStyle::Body, font(14.0)),
        (TextStyle::Button, font(14.0)),
        (TextStyle::Heading, FontId::new(20.0, semibold())),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
    ]
    .into();
    let spacing = &mut style.spacing;
    spacing.interact_size = vec2(40.0, CONTROL);
    spacing.button_padding = vec2(8.0, 4.0);
    spacing.item_spacing = vec2(8.0, 8.0);
    // A list that opens may be as high as it asks to be.
    spacing.default_area_size.y = 900.0;
    spacing.icon_width = 16.0;
    spacing.icon_width_inner = 10.0;
    spacing.icon_spacing = 6.0;
    spacing.window_margin = 16.into();
    spacing.menu_margin = 6.into();
    // The bar has a strip of its own beside what it scrolls, and never lies on top of it.
    let scroll = &mut spacing.scroll;
    scroll.bar_width = 8.0;
    scroll.floating_width = 4.0;
    scroll.floating_allocated_width = SCROLL_STRIP;
    scroll.dormant_handle_opacity = 0.3;
}

/// The one button of a window that does what it is for.
pub fn primary(ui: &mut egui::Ui, text: impl Into<String>) -> egui::Response {
    let button = primary_button(ui, text);
    ui.add(button)
}

pub fn primary_button(ui: &egui::Ui, text: impl Into<String>) -> egui::Button<'static> {
    let colors = of(ui.visuals());
    let text = egui::RichText::new(text)
        .family(semibold())
        .color(colors.on_accent);
    egui::Button::new(text)
        .fill(colors.accent)
        .min_size(vec2(0.0, WINDOW_CONTROL))
}

/// Where in the panel beside a picture something is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// What can be chosen. It scrolls where there is no room for all of it.
    Options,
    /// What the window is for: the main button, and beside it the rest.
    Foot,
}

/// The panel beside a picture that is being made into something, the same in every such window.
pub fn side_panel(ui: &mut egui::Ui, name: &str, mut draw: impl FnMut(&mut egui::Ui, Part)) {
    let colors = of(ui.visuals());
    let frame = egui::Frame::new().fill(colors.ground).inner_margin(12.0);
    egui::Panel::right(egui::Id::unique(name))
        .resizable(false)
        .exact_size(SIDE_PANEL)
        .frame(frame)
        .show(ui, |ui| {
            egui::Panel::bottom(egui::Id::unique((name, "foot")))
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    ui.add_space(8.0);
                    draw(ui, Part::Foot);
                });
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            ui.spacing_mut().slider_width = 110.0;
                            draw(ui, Part::Options);
                        });
                });
        });
}

pub fn section_name(name: impl Into<String>) -> egui::RichText {
    egui::RichText::new(name).family(semibold()).size(16.0)
}

/// The name of a group of options in such a panel.
pub fn section(ui: &mut egui::Ui, name: &str) {
    if ui.cursor().top() > ui.max_rect().top() + 1.0 {
        ui.add_space(24.0 - ui.spacing().item_spacing.y);
    }
    ui.label(section_name(tr(name)));
}

/// A choice of one of a few, side by side on one plate.
pub fn segments<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    choices: impl IntoIterator<Item = (T, String, String)>,
) -> bool {
    let colors = of(ui.visuals());
    let mut changed = false;
    egui::Frame::new()
        .fill(colors.button)
        .stroke(Stroke::new(1.0, colors.outline))
        .corner_radius(6)
        .inner_margin(2.0)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            ui.horizontal_wrapped(|ui| {
                make_bar(ui);
                for (choice, name, about) in choices {
                    let button = ui.selectable_value(value, choice, name);
                    changed |= button.changed();
                    if !about.is_empty() {
                        button.on_hover_text(about);
                    }
                }
            });
        });
    changed
}

/// Boxes and circles to tick keep their outline in a menu, where buttons have none.
pub fn outlined<R>(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let colors = of(ui.visuals());
    let width = if *colors == CONTRAST { 1.5 } else { 1.0 };
    let before = ui.visuals().widgets.clone();
    let widgets = &mut ui.visuals_mut().widgets;
    for state in [
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
    ] {
        state.bg_stroke = Stroke::new(width, colors.outline);
    }
    let drawn = draw(ui);
    ui.visuals_mut().widgets = before;
    drawn
}

/// A box to tick in a menu, with its key at the end of the line like that of any other entry.
pub fn menu_check(
    ui: &mut egui::Ui,
    on: &mut bool,
    name: &str,
    key: Option<String>,
) -> egui::Response {
    let mut atoms = egui::Atoms::new(tr(name));
    if let Some(key) = key {
        atoms.push_right(egui::Atom::grow());
        atoms.push_right(egui::RichText::new(key).weak());
    }
    outlined(ui, |ui| ui.add(egui::Checkbox::new(on, atoms)))
}

fn bar_id() -> egui::Id {
    egui::Id::unique("lower_edge_of_the_bar")
}

/// Where the toolbar ends, or the bar that stands in its place.
pub fn set_bar_bottom(ctx: &egui::Context, bottom: f32) {
    ctx.data_mut(|d| d.insert_temp(bar_id(), bottom));
}

/// The room for windows: all below the toolbar, whose names they would cut in half.
pub fn room(ctx: &egui::Context) -> egui::Rect {
    let all = ctx.content_rect();
    let bar = ctx.data(|d| d.get_temp::<f32>(bar_id()));
    let bar = bar.unwrap_or(all.top());
    all.with_min_y((bar + WINDOW_GAP).clamp(all.top(), all.bottom()))
}

/// The bar with the name of the window that `ui` is the inside of, without its cross.
/// Taken before anything is drawn in the window, as it is measured from its top.
pub fn header(ui: &egui::Ui) -> egui::Rect {
    let margin = f32::from(ui.spacing().window_margin.top);
    let row = ui.text_style_height(&TextStyle::Heading);
    let inside = ui.max_rect();
    let bottom = ui.cursor().top() - margin;
    egui::Rect::from_min_max(
        egui::pos2(inside.left(), bottom - row - 2.0 * margin),
        egui::pos2(inside.right(), bottom),
    )
}

/// Makes the cross of a window as large to hit as any other button. Says whether it was hit.
/// Called before anything is drawn in the window.
pub fn wide_cross(ui: &mut egui::Ui) -> bool {
    let header = header(ui);
    let row = ui.text_style_height(&TextStyle::Heading);
    let at = egui::pos2(header.right() - row / 2.0, header.center().y);
    let place = egui::Rect::from_center_size(at, vec2(WINDOW_CONTROL, WINDOW_CONTROL));
    let mut over = ui.new_child(egui::UiBuilder::new().max_rect(place));
    over.set_clip_rect(ui.ctx().content_rect());
    let id = ui.scope_id().with("wide_cross");
    over.interact(place, id, egui::Sense::click())
        .on_hover_text(tr("Close"))
        .clicked()
}

/// Whether what shows under the pointer has to be there all the time, as a finger never hovers.
pub fn is_touched(ui: &egui::Ui) -> bool {
    ui.input(|i| i.has_touch_screen() && i.pointer.hover_pos().is_none())
}

/// Buttons that show once the pointer or the keyboard is at the thing they belong to. They
/// take no clicks before that, so that nobody hits one unseen. `draw` says whether to keep them.
pub fn on_demand(
    ui: &mut egui::Ui,
    id: egui::Id,
    wanted: bool,
    draw: impl FnOnce(&mut egui::Ui) -> bool,
) {
    let kept = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let shown = wanted || kept || is_touched(ui);
    let keep = ui
        .scope(|ui| {
            if !shown {
                ui.disable();
                ui.set_opacity(0.0);
            }
            draw(ui)
        })
        .inner;
    // One frame longer than wanted: in the frame of a Tab the thing has lost the focus already,
    // and only what is enabled can get it.
    let keep = wanted || (keep && shown);
    ui.data_mut(|d| d.insert_temp(id, keep));
    if kept && !keep {
        ui.ctx().request_repaint();
    }
}

/// The menu with everything that is needed less often.
pub fn rest_menu(ui: &mut egui::Ui, draw: impl FnOnce(&mut egui::Ui)) {
    ui.menu_button("⋯", draw).response.on_hover_text(tr("More"));
}

/// Buttons side by side on a bar need no outline: they show one under the pointer and when on.
pub fn make_bar(ui: &mut egui::Ui) {
    let strong = *of(ui.visuals()) == CONTRAST;
    let inactive = &mut ui.visuals_mut().widgets.inactive;
    if !strong {
        inactive.bg_stroke = Stroke::NONE;
        inactive.weak_bg_fill = Color32::TRANSPARENT;
    }
}

#[cfg(test)]
#[path = "theme_tests.rs"]
mod tests;
