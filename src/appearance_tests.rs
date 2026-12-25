use super::*;

/// How well `a` stands out against `b`, from 1 (not at all) to 21 (black on white), as the
/// Web Content Accessibility Guidelines work it out. 4.5 is their minimum for text, 7 the
/// level they call enhanced.
pub fn contrast_ratio(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    let (light, dark) = if a > b { (a, b) } else { (b, a) };
    (light + 0.05) / (dark + 0.05)
}

fn luminance(color: Color32) -> f32 {
    let linear = |channel: u8| {
        let c = f32::from(channel) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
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

#[test]
fn messages_can_be_read_in_both_usual_themes() {
    for visuals in [dark_visuals(), light_visuals()] {
        for ground in [visuals.panel_fill, visuals.window_fill] {
            for color in [visuals.error_fg_color, visuals.warn_fg_color] {
                let ratio = contrast_ratio(color, ground);
                assert!(ratio >= 4.5, "{color:?} on {ground:?}: {ratio:.1}");
            }
        }
    }
}
