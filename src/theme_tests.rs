use super::*;
use crate::appearance::contrast::ratio;

#[test]
fn texts_are_legible_on_every_ground() {
    for colors in [&LIGHT, &DARK, &CONTRAST] {
        let grounds = [colors.ground, colors.surface, colors.button];
        for ground in grounds {
            for text in [colors.text, colors.quiet, colors.error, colors.warning] {
                let found = ratio(text, ground);
                assert!(found >= 4.5, "{text:?} on {ground:?}: {found:.1}");
            }
        }
        for (text, ground) in [
            (colors.on_accent, colors.accent),
            (colors.on_chosen, colors.chosen),
            (colors.link, colors.ground),
            (colors.text, colors.hovered),
            (colors.text, colors.pressed),
        ] {
            let found = ratio(text, ground);
            assert!(found >= 4.5, "{text:?} on {ground:?}: {found:.1}");
        }
    }
}

#[test]
fn boxes_and_buttons_have_an_outline_that_shows() {
    for colors in [&LIGHT, &DARK, &CONTRAST] {
        for ground in [colors.ground, colors.surface] {
            for edge in [colors.outline, colors.accent] {
                let found = ratio(edge, ground);
                assert!(found >= 3.0, "{edge:?} on {ground:?}: {found:.1}");
            }
        }
    }
}

#[test]
fn the_colors_on_screen_are_known_from_the_visuals() {
    for colors in [&LIGHT, &DARK, &CONTRAST] {
        assert_eq!(of(&visuals(colors)), colors);
    }
}

#[test]
fn boxes_in_a_menu_keep_their_outline() {
    for colors in [&LIGHT, &DARK, &CONTRAST] {
        let ctx = egui::Context::default();
        ctx.set_visuals_of(egui::Theme::Dark, visuals(colors));
        ctx.set_visuals_of(egui::Theme::Light, visuals(colors));
        let mut seen = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::containers::menu::menu_style(ui.style_mut());
            let bare = ui.visuals().widgets.inactive.bg_stroke;
            assert_eq!(bare, Stroke::NONE);
            seen = Some(outlined(ui, |ui| ui.visuals().widgets.inactive.bg_stroke));
            assert_eq!(ui.visuals().widgets.inactive.bg_stroke, bare);
        });
        output.textures_delta.clear();
        let edge = seen.expect("the frame was drawn");
        assert!(edge.width >= 1.0);
        assert!(ratio(edge.color, colors.surface) >= 3.0);
    }
}
