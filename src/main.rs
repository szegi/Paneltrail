// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accordion;
mod analysis;
mod any_path;
mod app;
mod appearance;
mod archive;
mod cards;
#[cfg(test)]
mod chaos;
mod clips;
mod colorfilter;
mod comfort;
mod curl;
mod cutouts;
mod cuts;
mod depth;
mod downloads;
mod dragout;
mod extract;
mod find;
mod fog;
mod foil;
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
mod jpeg;
mod lan;
mod lang;
mod leave;
mod lettering;
mod library;
mod likeness;
mod loader;
mod lock;
mod merge;
mod models;
mod naming;
#[cfg(feature = "online")]
mod online;
mod options;
mod overview;
mod own_details;
mod pairs;
mod panels;
mod parallax;
mod patient;
mod pins;
mod pop;
mod ratings;
mod reading;
#[cfg(test)]
mod reading_speed;
mod reel;
mod retouch;
mod rewards;
mod riffle;
mod salvage;
mod scale;
mod secrets;
mod series;
mod shelf;
mod side;
mod speech;
mod state;
mod streamed;
mod styles;
mod theme;
mod thumbs;
mod tiles;
mod tilt;
mod translate;
mod trim;
mod wheel;
mod xray;

use std::path::PathBuf;

/// The picture of the program for its window and the taskbar.
fn icon() -> egui::IconData {
    let picture = image::load_from_memory(include_bytes!("../assets/paneltrail-256.png"))
        .expect("the icon is a PNG")
        .into_rgba8();
    egui::IconData {
        width: picture.width(),
        height: picture.height(),
        rgba: picture.into_raw(),
    }
}

fn main() -> eframe::Result {
    state::carry_over_from_komaz();
    // Support opening a CBZ via CLI or Windows "Open with" / drag-onto-exe.
    let initial_file = std::env::args_os().nth(1).map(PathBuf::from);

    let state = state::AppState::load();
    let window = state.settings.window;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Paneltrail")
            .with_inner_size(window.size)
            .with_maximized(window.maximized)
            .with_fullscreen(window.start_in_full_screen)
            .with_drag_and_drop(true)
            .with_icon(icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Paneltrail",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::CbzApp::new(
                cc.egui_ctx.clone(),
                initial_file,
                state,
            )))
        }),
    )
}
