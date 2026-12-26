//! How well colors stand out against each other, for the tests.

use eframe::egui::Color32;

/// How well `a` stands out against `b`, from 1 (not at all) to 21 (black on white), as the
/// Web Content Accessibility Guidelines work it out. 4.5 is their minimum for text, 7 the
/// level they call enhanced.
pub fn ratio(a: Color32, b: Color32) -> f32 {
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
