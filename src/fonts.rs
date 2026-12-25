//! Fonts of the system for the scripts egui's own fonts lack, such as Arabic, Hebrew, Thai,
//! Chinese, Japanese and Korean, so that titles and names in them are not drawn as boxes.

use std::path::PathBuf;
use std::sync::Arc;

/// The family for the letters of speech balloons, which the window installs.
pub const LETTERING: &str = "lettering";

/// Files tried on each system, in order; every one that is there is added. A collection
/// (`.ttc`) is read at its first font.
fn candidates() -> Vec<PathBuf> {
    let mut list = Vec::new();
    if cfg!(windows) {
        let dir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Fonts");
        for name in [
            "segoeui.ttf",  // Latin, Greek, Cyrillic, Arabic, Hebrew
            "Nirmala.ttc",  // Indian scripts
            "LeelawUI.ttf", // Thai, Lao, Khmer
            "YuGothM.ttc",  // Japanese
            "msyh.ttc",     // Chinese
            "malgun.ttf",   // Korean
            "seguisym.ttf", // symbols
            "seguiemj.ttf", // emoji, in one color
        ] {
            list.push(dir.join(name));
        }
    } else if cfg!(target_os = "macos") {
        for path in [
            "/System/Library/Fonts/GeezaPro.ttc",
            "/System/Library/Fonts/SFHebrew.ttf",
            "/System/Library/Fonts/Supplemental/Ayuthaya.ttf",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        ] {
            list.push(PathBuf::from(path));
        }
    } else {
        for path in [
            "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansHebrew-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ] {
            list.push(PathBuf::from(path));
        }
    }
    list
}

/// Adds the fonts that are there behind egui's own, for both proportional and monospace text.
pub fn add_fallbacks(fonts: &mut egui::FontDefinitions) {
    for (number, path) in candidates().into_iter().enumerate() {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let name = format!("fallback-{number}");
        fonts
            .font_data
            .insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            if let Some(list) = fonts.families.get_mut(&family) {
                list.push(name.clone());
            }
        }
    }
}
