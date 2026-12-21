// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accordion;
mod analysis;
mod app;
mod appearance;
mod archive;
mod cards;
mod clips;
mod colorfilter;
mod comfort;
mod cutouts;
mod depth;
mod downloads;
mod dragout;
mod extract;
mod fog;
mod fonts;
mod geometry;
mod ghost;
mod gpu;
mod guided;
mod habits;
mod history;
mod hotkeys;
mod http;
mod identity;
mod lettering;
mod library;
mod likeness;
mod loader;
mod models;
#[cfg(feature = "online")]
mod online;
mod options;
mod overview;
mod panels;
mod parallax;
mod pins;
mod pop;
mod reading;
mod reel;
mod retouch;
mod rewards;
mod riffle;
mod scale;
mod secrets;
mod series;
mod shelf;
mod side;
mod speech;
mod state;
mod streamed;
mod thumbs;
mod tilt;
mod translate;
mod trim;
mod wheel;
mod xray;

use std::path::PathBuf;

fn main() -> eframe::Result {
    state::carry_over_from_komaz();
    // Support opening a CBZ via CLI or Windows "Open with" / drag-onto-exe.
    let initial_file = std::env::args_os().nth(1).map(PathBuf::from);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Paneltrail")
            .with_inner_size([1280.0, 900.0])
            .with_icon(icon())
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "Paneltrail",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::CbzApp::new(
                cc.egui_ctx.clone(),
                initial_file,
            )))
        }),
    )
}

/// The picture of the window and the taskbar.
fn icon() -> egui::IconData {
    let png = include_bytes!("../assets/icon/paneltrail-256.png");
    match image::load_from_memory_with_format(png, image::ImageFormat::Png) {
        Ok(picture) => {
            let picture = picture.into_rgba8();
            let (width, height) = picture.dimensions();
            egui::IconData {
                rgba: picture.into_raw(),
                width,
                height,
            }
        }
        Err(_) => egui::IconData::default(),
    }
}
