use super::contrast::ratio as contrast_ratio;
use super::*;
use egui::Color32;

const WHITE: Color32 = Color32::WHITE;
const BLACK: Color32 = Color32::BLACK;
const YELLOW: Color32 = theme::CONTRAST.accent;

fn high_contrast_visuals() -> egui::Visuals {
    theme::visuals(&theme::CONTRAST)
}

#[test]
fn black_on_white_is_the_highest_contrast() {
    let ratio = contrast_ratio(Color32::BLACK, Color32::WHITE);
    assert!((ratio - 21.0).abs() < 0.01, "{ratio}");
    assert_eq!(contrast_ratio(WHITE, WHITE), 1.0);
    assert_eq!(
        contrast_ratio(BLACK, YELLOW),
        contrast_ratio(YELLOW, BLACK),
        "it does not matter which is on top"
    );
}

#[test]
fn every_text_of_the_high_contrast_theme_reaches_the_enhanced_level() {
    const ENHANCED: f32 = 7.0;
    let visuals = high_contrast_visuals();
    let widgets = &visuals.widgets;
    let mut pairs = vec![
        ("text on panels", WHITE, visuals.panel_fill),
        ("text on windows", WHITE, visuals.window_fill),
        ("text in fields", WHITE, visuals.extreme_bg_color),
        ("text on stripes", WHITE, visuals.faint_bg_color),
        (
            "chosen text",
            visuals.selection.stroke.color,
            visuals.selection.bg_fill,
        ),
        ("links", visuals.hyperlink_color, visuals.panel_fill),
        ("warnings", visuals.warn_fg_color, visuals.panel_fill),
        ("errors", visuals.error_fg_color, visuals.panel_fill),
    ];
    for (name, state) in [
        ("quiet", &widgets.noninteractive),
        ("idle", &widgets.inactive),
        ("hovered", &widgets.hovered),
        ("pressed", &widgets.active),
        ("open", &widgets.open),
    ] {
        pairs.push((name, state.fg_stroke.color, state.bg_fill));
        pairs.push((name, state.fg_stroke.color, state.weak_bg_fill));
    }
    for (name, text, background) in pairs {
        let ratio = contrast_ratio(text, background);
        assert!(ratio >= ENHANCED, "{name}: {ratio:.1}");
    }
}

#[test]
fn outlines_of_buttons_stand_out_from_the_panel() {
    let visuals = high_contrast_visuals();
    for state in [
        &visuals.widgets.inactive,
        &visuals.widgets.hovered,
        &visuals.widgets.active,
    ] {
        assert!(contrast_ratio(state.bg_stroke.color, visuals.panel_fill) >= 3.0);
        assert!(state.bg_stroke.width >= 1.5);
    }
}

#[test]
fn nothing_changes_while_everything_agrees() {
    assert_eq!(next_scale(1.0, 1.0, 1.0), Scale::Keep);
    assert_eq!(next_scale(1.5, 1.5, 1.5), Scale::Keep);
}

#[test]
fn the_setting_changes_the_interface() {
    assert_eq!(next_scale(1.0, 1.0, 1.5), Scale::Apply(1.5));
}

#[test]
fn the_keys_change_the_setting() {
    assert_eq!(next_scale(1.0, 1.2, 1.0), Scale::Adopt(1.2));
}

#[test]
fn the_keys_win_when_both_changed_at_once() {
    assert_eq!(next_scale(1.0, 1.2, 1.8), Scale::Adopt(1.2));
}

#[test]
fn sizes_outside_the_range_are_brought_back_into_it() {
    assert_eq!(next_scale(1.0, 1.0, 5.0), Scale::Apply(2.0));
    assert_eq!(next_scale(1.0, 1.0, 0.1), Scale::Apply(0.75));
    assert_eq!(
        next_scale(1.0, 4.0, 1.0),
        Scale::Apply(2.0),
        "keys went too far"
    );
    assert_eq!(next_scale(1.0, 1.0, f32::NAN), Scale::Keep);
}

#[test]
fn a_saved_size_is_applied_at_the_start() {
    // The interface starts at 1.0, the setting was saved as 1.25.
    assert_eq!(next_scale(1.0, 1.0, 1.25), Scale::Apply(1.25));
}
