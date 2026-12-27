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

/// The family for headings and the main buttons.
pub const SEMIBOLD: &str = "semibold";

/// The usual letters and heavier ones of the same kind, the first pair that is there. Those of
/// egui are thin, and there is only one weight of them.
fn faces() -> Option<(Vec<u8>, Vec<u8>)> {
    let pairs: Vec<(PathBuf, PathBuf)> = if cfg!(windows) {
        let dir = std::env::var_os("WINDIR").map(PathBuf::from);
        let dir = dir.unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let dir = dir.join("Fonts");
        vec![(dir.join("segoeui.ttf"), dir.join("seguisb.ttf"))]
    } else if cfg!(target_os = "macos") {
        let dir = PathBuf::from("/System/Library/Fonts/Supplemental");
        vec![(dir.join("Arial.ttf"), dir.join("Arial Bold.ttf"))]
    } else {
        [
            ("noto/NotoSans-Regular.ttf", "noto/NotoSans-SemiBold.ttf"),
            ("noto/NotoSans-Regular.ttf", "noto/NotoSans-Bold.ttf"),
            ("ubuntu/Ubuntu-R.ttf", "ubuntu/Ubuntu-M.ttf"),
            ("dejavu/DejaVuSans.ttf", "dejavu/DejaVuSans-Bold.ttf"),
        ]
        .map(|(regular, heavy)| {
            let dir = PathBuf::from("/usr/share/fonts/truetype");
            (dir.join(regular), dir.join(heavy))
        })
        .into()
    };
    let read = |(regular, heavy)| Some((std::fs::read(regular).ok()?, std::fs::read(heavy).ok()?));
    pairs.into_iter().find_map(read)
}

/// Puts the letters of the system before those of egui, and adds the heavier family.
pub fn add_faces(fonts: &mut egui::FontDefinitions) {
    let mut heavy_family = fonts.families[&egui::FontFamily::Proportional].clone();
    if let Some((regular, heavy)) = faces() {
        for (name, bytes, family) in [
            ("text", regular, None),
            (SEMIBOLD, heavy, Some(&mut heavy_family)),
        ] {
            let data = Arc::new(egui::FontData::from_owned(bytes));
            fonts.font_data.insert(name.to_owned(), data);
            let usual = fonts.families.get_mut(&egui::FontFamily::Proportional);
            if let Some(family) = family.or(usual) {
                family.insert(0, name.to_owned());
            }
        }
    }
    let family = egui::FontFamily::Name(SEMIBOLD.into());
    fonts.families.insert(family, heavy_family);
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
