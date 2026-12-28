// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The settings window and its tabs.

use super::dialogs::Dialog;
use crate::lang::tr;
use std::collections::HashMap;

use super::CbzApp;
use super::groups::StopTarget;
use super::losing::Lost;
use super::settings_models::{ModelList, model_picker};
use crate::analysis::Downloadable;
use crate::guided;
use crate::hotkeys::{self, Action, CTRL};
use crate::library;
use crate::options::{self, Item, Tab};
use crate::panels::DetectorKind;
use crate::state::{AppSettings, PageNavMode, PanMode, ResumeMode};
use crate::translate::{ModelSource, Reader};

impl CbzApp {
    /// Where the guided view has to be on for a change to show.
    fn draw_pacing_settings(&mut self, ui: &mut egui::Ui) {
        if self.book.pages > 0 && !self.guide.on {
            let start = format!(
                "Start the guided view to see the changes ({})",
                hotkeys::primary_label(Action::ToggleGuided)
            );
            if ui.button(tr(start)).clicked() {
                self.enter_guided();
            }
        }
        ui.label(tr("Pacing:"));
        let before = (self.settings.guided_pacing, self.settings.regroup_panels);
        for pacing in guided::Pacing::ALL {
            ui.radio_value(&mut self.settings.guided_pacing, pacing, tr(pacing.label()));
            ui.indent(("pacing", pacing as u8), |ui| {
                ui.label(egui::RichText::new(tr(pacing.description())).small().weak());
            });
        }
        ui.add_enabled(
            self.settings.guided_pacing.has_overview(),
            egui::Checkbox::new(
                &mut self.settings.regroup_panels,
                tr("Read small panels together and tall ones in two halves"),
            ),
        );
        if before != (self.settings.guided_pacing, self.settings.regroup_panels) {
            // The stops are different ones now.
            self.guide.pending_stop = Some(StopTarget::First);
        }
    }

    fn draw_detector_settings(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.detector;
        for kind in DetectorKind::ALL {
            ui.radio_value(&mut self.settings.detector, kind, tr(kind.label()));
            ui.indent(("detector", kind as u8), |ui| {
                ui.label(egui::RichText::new(tr(kind.description())).small().weak());
                let manga = self.direction.rtl();
                if let Some(rating) = crate::ratings::of_finder(kind, manga) {
                    let about = if manga { "Manga" } else { "Western comics" };
                    let text = format!("{}: {}", tr(about), rating.text());
                    ui.label(egui::RichText::new(text).small());
                }
                if let Some(pack) = kind.pack() {
                    if pack.is_installed() {
                        ui.label(egui::RichText::new(tr("Downloaded")).small());
                    } else {
                        self.draw_download_button(ui, Downloadable::Detector(kind));
                    }
                }
                if kind == DetectorKind::CustomYolo {
                    ui.horizontal(|ui| {
                        let label = self
                            .settings
                            .custom_model
                            .as_ref()
                            .map_or("No file chosen".to_string(), |p| p.display().to_string());
                        ui.add(egui::Label::new(egui::RichText::new(tr(label)).small()).truncate());
                        if ui.button(tr("Choose...")).clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("ONNX model", &["onnx", "ort"])
                                .pick_file()
                        {
                            self.settings.custom_model = Some(path);
                            self.comic
                                .analysis
                                .forget_detector(DetectorKind::CustomYolo);
                        }
                    });
                }
            });
        }
        if before != self.settings.detector {
            self.guide.pending_stop = Some(StopTarget::First);
        }
    }

    fn draw_extraction_settings(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new(
                tr(format!("Press {} (or Extract) and click objects to cut them out with MobileSAM; they collect \
                 in the cut-outs window, where you can arrange, export, copy or open them in your \
                 image editor.", hotkeys::primary_label(Action::ToggleExtract))),
            )
            .small(),
        );
        let item = Downloadable::Segmenter;
        if item.is_installed() {
            ui.label(egui::RichText::new(tr("MobileSAM downloaded.")).small());
        } else {
            self.draw_download_button(ui, item);
        }
    }

    fn draw_library_folder_settings(&mut self, ui: &mut egui::Ui) {
        let mut outcome = library::Outcome::default();
        library::draw_folders(ui, &self.settings.library.folders, &mut outcome);
        self.change_library_folders(ui.ctx(), &outcome);
        if let Some(note) = &self.library.note {
            ui.colored_label(ui.visuals().warn_fg_color, tr(note));
        }
        let by_folder = &mut self.settings.library.by_folder;
        ui.radio_value(by_folder, false, tr("All comics at once"));
        ui.radio_value(by_folder, true, tr("Folder by folder"));
    }

    fn draw_series_settings(&mut self, ui: &mut egui::Ui) {
        let weak = |ui: &mut egui::Ui, text: &str| {
            ui.label(egui::RichText::new(tr(text)).small().weak());
        };
        let library = &mut self.settings.library;
        ui.checkbox(
            &mut library.stacks,
            tr("Put the comics of a series on one stack"),
        );
        weak(
            ui,
            "A series is what stands before the number in the file names, as in BIONICLE_01.",
        );
        if !library.stacks {
            return;
        }
        ui.checkbox(
            &mut library.join_names,
            tr("Join series whose names are written differently"),
        );
        weak(
            ui,
            "Black Hood and Black Hood Comics, Topix v2 and v4, CGR and Career Girl Romances. \
             Needs no model.",
        );
        let joins = library.join_names;
        ui.add_enabled_ui(joins, |ui| {
            ui.checkbox(
                &mut library.like_names,
                tr("Also join names that a small model finds alike"),
            );
        });
        weak(
            ui,
            "Asteriks and Asterix, The Smurfs and Les Schtroumpfs. Only series with a single comic are \
             compared, on this computer, and each name once. It can be wrong now and then.",
        );
        if joins && library.like_names {
            if Downloadable::SeriesNames.is_installed() {
                self.library.draw_comparing(ui);
            } else {
                self.draw_download_button(ui, Downloadable::SeriesNames);
            }
        }
        let library = &mut self.settings.library;
        ui.checkbox(
            &mut library.model_names,
            tr("Use series names that a large language model found"),
        );
        weak(
            ui,
            "For Ollama or an online service. The model gets only names from \
             the file names, and only when you press the button. One that runs on this computer, \
             as with Ollama, keeps them here. It can be wrong; \"Forget its names\" undoes it all.",
        );
        if !library.model_names {
            return;
        }
        let mut fetch = None;
        let keys = &mut self.settings.translation;
        let lists = &self.downloads.lists.lists;
        egui::Grid::new("series_grid")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| namer_rows(ui, library, keys, lists, &mut fetch));
        if let Some(source) = fetch {
            self.fetch_models(source, ui.ctx());
        }
        let settings = &self.settings;
        self.library
            .draw_asking(ui, &settings.library, &settings.translation);
    }

    fn draw_option(&mut self, ui: &mut egui::Ui, item: Item) {
        match item {
            Item::Keys => {
                ui.label(
                    egui::RichText::new(tr(format!(
                        "{} turns a page that was scanned on its side. {}+Left goes back to the \
                         page you jumped from.",
                        hotkeys::primary_label(Action::TurnPage),
                        hotkeys::ALT
                    )))
                    .small()
                    .weak(),
                );
                if ui.button(tr("See and change the shortcuts...")).clicked() {
                    self.open_dialog(Dialog::Shortcuts);
                }
            }
            Item::Colors => self.draw_color_filter_choice(ui, true),
            Item::Cleanup => self.draw_cleanup_settings(ui),
            Item::Colorize => self.draw_colorize_settings(ui),
            Item::Cover => self.draw_cover_settings(ui),
            Item::Depth => self.draw_depth_settings(ui),
            Item::BubblePop => self.draw_pop_settings(ui),
            Item::Pacing => self.draw_pacing_settings(ui),
            Item::Ghost => self.draw_ghost_settings(ui),
            Item::Detector => self.draw_detector_settings(ui),
            Item::Translation => self.draw_translation_settings(ui),
            Item::ReadAloud => self.draw_read_aloud_settings(ui),
            Item::LibraryFolder => self.draw_library_folder_settings(ui),
            Item::Series => self.draw_series_settings(ui),
            Item::Extraction => self.draw_extraction_settings(ui),
            Item::Xray => self.draw_xray_settings(ui),
            Item::Models => self.draw_model_list(ui),
            Item::Lock => self.draw_lock(ui),
            Item::Bedtime => crate::habits::draw_bedtime(ui, &mut self.settings),
            Item::WeeklyGoal => crate::habits::draw_goal(ui, &mut self.settings.weekly_goal),
            _ => plain_option(ui, &mut self.settings, item),
        }
    }

    /// The window stands beside the page, which shows every change at once.
    pub(super) fn draw_settings_window(&mut self, ctx: &egui::Context, window: egui::Rect) {
        if !self.settings_ui.open {
            // Closed by a key: the page gets its room back.
            self.settings_ui.search.clear();
            self.settings_ui.place = None;
            return;
        }

        self.settings_keys(ctx);
        const SIZE: egui::Vec2 = egui::vec2(600.0, 580.0);
        let mut open = self.settings_ui.open;
        let mut close_clicked = false;
        let free = crate::theme::room(ctx);
        let corner = egui::pos2(window.right() - SIZE.x - 30.0, free.top());
        let room = free.height() - 100.0;

        let shown = egui::Window::new(tr("Settings"))
            .open(&mut open)
            .collapsible(false)
            // Of one width on every tab.
            .resizable([false, true])
            .default_pos(corner.max(window.min))
            .constrain_to(free)
            .default_size(egui::vec2(SIZE.x, SIZE.y.min(room)))
            .min_size([420.0, 260.0])
            .max_height(room.max(260.0))
            .show(ctx, |ui| {
                let crossed = crate::theme::wide_cross(ui);
                egui::Panel::bottom("settings_buttons").show(ui, |ui| {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.menu_button(tr("Reset Defaults"), |ui| {
                            ui.label(tr("Every option goes back to what it was at first."));
                            ui.weak(tr(
                                "The folders of the library, your API keys and the language \
                                 comics are translated into stay. You can undo it afterwards.",
                            ));
                            if ui.button(tr("Yes, reset all options")).clicked() {
                                self.offer_undo(
                                    ctx,
                                    "All options are as they were at first.",
                                    Lost::Settings(Box::new(self.settings.clone())),
                                );
                                self.settings.reset();
                                ui.close();
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let close =
                                format!("Close ({})", hotkeys::primary_label(Action::Escape));
                            close_clicked = ui.button(tr(close)).clicked();
                        });
                    });
                });
                let searching = options::is_searching(&self.settings_ui.search);
                let found = options::search(&self.settings_ui.search);
                egui::Panel::left("settings_tabs")
                    .resizable(false)
                    .exact_size(156.0)
                    .show(ui, |ui| self.draw_settings_tabs(ui, searching, &found));
                let frame = egui::Frame::NONE.inner_margin(egui::Margin {
                    left: 10,
                    ..Default::default()
                });
                egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                    // Every tab keeps its own place.
                    let place = (!searching).then_some(self.settings_ui.tab as u8);
                    egui::ScrollArea::vertical()
                        .id_salt(("settings_options", place))
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            let tab = self.settings_ui.tab;
                            let shown = found.iter().filter(|e| searching || e.tab == tab);
                            self.draw_options(ui, shown.copied(), searching);
                            keep_focus_in_view(ui);
                        });
                });
                close_clicked |= crossed;
            });

        self.settings_ui.open &= open && !close_clicked;
        self.settings_ui.place = shown.map(|shown| shown.response.rect);
        if !self.settings_ui.open {
            self.settings_ui.search.clear();
            self.settings_ui.place = None;
        }
    }

    /// Keeps the page out from under the settings window, so that all of it shows the changes.
    pub(super) fn make_room_for_settings(&self, ui: &mut egui::Ui) {
        let reading = self.book.pages > 0 && !self.overview.is_open() && !self.library.is_open();
        let area = ui.available_rect_before_wrap();
        let Some((left, width)) = self
            .settings_ui
            .place
            .filter(|_| reading)
            .and_then(|place| room_beside(area, place))
        else {
            return;
        };
        let panel = if left {
            egui::Panel::left("room_for_settings")
        } else {
            egui::Panel::right("room_for_settings")
        };
        panel
            .resizable(false)
            .show_separator_line(false)
            .exact_size(width)
            .frame(egui::Frame::NONE.fill(self.settings.comfort.background()))
            .show(ui, |_| {});
    }

    fn draw_settings_tabs(
        &mut self,
        ui: &mut egui::Ui,
        searching: bool,
        found: &[&'static options::Entry],
    ) {
        let field = egui::TextEdit::singleline(&mut self.settings_ui.search)
            .id(super::settings_keys::search_id())
            .hint_text(tr("Search (Ctrl+F)"))
            .desired_width(f32::INFINITY);
        ui.add(field);
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for tab in Tab::ALL {
                let here = !searching && tab == self.settings_ui.tab;
                let count = found.iter().filter(|e| e.tab == tab).count();
                let label = if searching && count > 0 {
                    format!("{} ({count})", tab.label())
                } else {
                    tab.label().to_owned()
                };
                let mut label = egui::RichText::new(tr(label));
                if searching && count == 0 {
                    label = label.weak();
                }
                if ui.selectable_label(here, label).clicked() {
                    self.settings_ui.tab = tab;
                    self.settings_ui.search.clear();
                }
            }
        });
    }

    fn draw_options(
        &mut self,
        ui: &mut egui::Ui,
        entries: impl Iterator<Item = &'static options::Entry>,
        searching: bool,
    ) {
        let mut above = None;
        for entry in entries {
            if above != Some((entry.tab, entry.heading)) {
                if above.is_some() {
                    ui.add_space(12.0);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::theme::section_name(tr(entry.heading)));
                    if searching {
                        ui.weak(tr(format!("in {}", entry.tab.label())));
                    }
                });
                above = Some((entry.tab, entry.heading));
            }
            ui.push_id(entry.item as u8, |ui| self.draw_option(ui, entry.item));
            ui.add_space(4.0);
        }
        if above.is_none() {
            ui.weak(tr("No option fits. Try another word."));
        }
    }
}

/// Scrolls to the option that Tab went to.
fn keep_focus_in_view(ui: &mut egui::Ui) {
    let id = egui::Id::unique("settings_focus_seen");
    let focused = ui.memory(|m| m.focused());
    let seen: Option<egui::Id> = ui.data(|d| d.get_temp(id));
    if focused == seen {
        return;
    }
    match focused {
        Some(focused) => {
            ui.data_mut(|d| d.insert_temp(id, focused));
            let here = |rect: egui::Rect| ui.min_rect().contains_rect(rect);
            let option = ui.ctx().read_response(focused).map(|option| option.rect);
            if let Some(rect) = option.filter(|rect| here(*rect)) {
                ui.scroll_to_rect(rect.expand(12.0), None);
            }
        }
        None => ui.data_mut(|d| d.remove::<egui::Id>(id)),
    }
}

/// On which side of `area` to leave how much free for a window at `place`: `true` is the left one.
/// Nothing where too little would be left for the page.
fn room_beside(area: egui::Rect, place: egui::Rect) -> Option<(bool, f32)> {
    const LEAST: f32 = 360.0;
    let left = place.center().x < area.center().x;
    let width = if left {
        place.right() - area.left()
    } else {
        area.right() - place.left()
    };
    (width > 0.0 && area.width() - width >= LEAST).then_some((left, width))
}

/// The options that are a switch or two and a note, with nothing to download.
fn plain_option(ui: &mut egui::Ui, settings: &mut AppSettings, item: Item) {
    match item {
        Item::Resume | Item::Navigation | Item::Zoom | Item::Pan => {
            movement_option(ui, settings, item);
        }
        Item::Language
        | Item::InterfaceSize
        | Item::HighContrast
        | Item::Background
        | Item::Dim => {
            super::settings_interface::interface_option(ui, settings, item);
        }
        _ => comfort_option(ui, settings, item),
    }
}

/// How a comic opens, how pages turn and how the page moves and zooms.
fn movement_option(ui: &mut egui::Ui, settings: &mut AppSettings, item: Item) {
    match item {
        Item::Resume => {
            let mode = &mut settings.resume_mode;
            ui.radio_value(mode, ResumeMode::Prompt, tr("Show the library"));
            ui.radio_value(mode, ResumeMode::Auto, tr("Open the last comic"));
            ui.radio_value(mode, ResumeMode::Off, tr("Start empty"));
            ui.checkbox(
                &mut settings.window.start_in_full_screen,
                tr("Start in full screen"),
            );
        }
        Item::Navigation => {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Turn pages with:"));
                let mode = &mut settings.page_nav_mode;
                ui.radio_value(mode, PageNavMode::ClickZones, tr("Click zones"));
                ui.radio_value(mode, PageNavMode::ArrowButtons, tr("Arrow buttons"));
            });
            ui.checkbox(
                &mut settings.comfort.escape_to_library,
                tr("Esc goes back to the library"),
            )
            .on_hover_text(tr(
                "First it closes what is open over the page, leaves full screen and the guided \
                 view, and zooms back out",
            ));
            // With no key to tell them apart, every right click opens the menu.
            let apart = settings.comfort.menu_key.name().is_some();
            ui.add_enabled(
                apart,
                egui::Checkbox::new(
                    &mut settings.comfort.right_click_back,
                    tr("In the guided view and under the spoiler cover, a right click goes back"),
                ),
            );
            menu_key_option(ui, &mut settings.comfort);
        }
        Item::Zoom => {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Zoom sensitivity:"));
                ui.add(
                    egui::Slider::new(&mut settings.zoom_sensitivity, 0.25..=3.0)
                        .step_by(0.05)
                        .suffix("x"),
                );
            });
        }
        Item::Pan => {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Move the page with:"));
                let mode = &mut settings.pan_mode;
                ui.radio_value(mode, PanMode::CtrlDrag, tr(format!("{CTRL} + mouse drag")));
                ui.radio_value(mode, PanMode::Drag, tr("Mouse drag"));
            });
        }
        _ => {}
    }
}

/// Which key opens the menu of the page together with a right click.
fn menu_key_option(ui: &mut egui::Ui, comfort: &mut crate::comfort::Comfort) {
    use crate::comfort::MenuKey;
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Right click opens the menu of the page with:"));
        for key in MenuKey::ALL {
            ui.radio_value(&mut comfort.menu_key, key, tr(key.label()));
        }
    });
    let note = match (comfort.menu_key, comfort.right_click_back) {
        (MenuKey::None, _) => "Every right click on the page opens its menu, and none goes back.",
        (_, true) => {
            "With the key it opens everywhere. Without it, a right click goes back where \
                      it can and opens the menu elsewhere."
        }
        (_, false) => "A right click without the key opens it too, unless it goes back.",
    };
    ui.indent("menu_key_note", |ui| {
        ui.label(egui::RichText::new(tr(note)).small().weak());
    });
}

/// The switches of the comfort settings, each with a short note.
fn comfort_option(ui: &mut egui::Ui, settings: &mut AppSettings, item: Item) {
    let comfort = &mut settings.comfort;
    let note = |ui: &mut egui::Ui, text: &str| {
        ui.indent(("option_note", item as u8), |ui| {
            ui.label(egui::RichText::new(tr(text)).small().weak());
        });
    };
    match item {
        Item::Glide => {
            ui.checkbox(
                &mut comfort.smooth,
                tr("Moving and zooming a page slows down softly"),
            );
        }
        Item::Pairs => {
            ui.checkbox(
                &mut comfort.cover_alone,
                tr("With two pages side by side, the cover stands alone"),
            );
            note(
                ui,
                &format!(
                    "Pages as wide as two always do. {} moves the pairs by one page.",
                    hotkeys::primary_label(Action::MovePairs)
                ),
            );
        }
        Item::Fit => {
            ui.checkbox(
                &mut comfort.fit_width,
                tr("Fit pages to the width of the window"),
            );
            ui.checkbox(
                &mut comfort.keep_zoom,
                tr("The next page is zoomed in as much as this one"),
            );
        }
        Item::EdgeStop => {
            ui.checkbox(
                &mut comfort.edge_stop,
                tr("Scrolling stops at the edge of a zoomed-in page"),
            );
            note(
                ui,
                "Rest the wheel for a moment, then scroll on to turn the page.",
            );
        }
        Item::Riffle => {
            ui.checkbox(
                &mut comfort.riffle,
                tr("Hold PageDown, PageUp, Shift and an arrow, or the mouse button on a side of the page to riffle"),
            );
            note(
                ui,
                "Pages go by faster the longer it is held, and stop for a moment at chapters, \
                 pins and spreads. A short press turns one page.",
            );
        }
        Item::PageCurl => {
            ui.checkbox(&mut comfort.page_curl, tr("Pages curl over like paper"));
            note(
                ui,
                "When one page is turned. You can also drag it over with the mouse. Jumps and riffling go straight to the page, and so do \
                 the guided view, the scroll view and pages under the spoiler cover.",
            );
        }
        Item::MiddleZoom => {
            ui.checkbox(
                &mut comfort.middle_zoom,
                tr("The middle mouse button zooms in on a spot, and back out"),
            );
        }
        Item::Slider => {
            ui.checkbox(
                &mut settings.always_show_slider,
                tr("Always show the slider"),
            );
            ui.checkbox(
                &mut comfort.page_number,
                tr("Show the page number in the corner, in full screen too"),
            );
            ui.checkbox(
                &mut settings.accordion,
                tr("Fan the pages out like a deck of cards"),
            );
        }
        Item::SliderWheel => {
            ui.checkbox(
                &mut comfort.slider_wheel,
                tr("The wheel over the slider moves by single pages"),
            );
            note(ui, "A click opens the page that was picked with the wheel.");
        }
        Item::AutoHide => {
            ui.checkbox(
                &mut comfort.auto_hide,
                tr("Hide the toolbar and the pointer after 2 seconds of rest"),
            );
            note(
                ui,
                "Once this window is closed. The toolbar slides in when the pointer nears the \
                 upper edge.",
            );
        }
        Item::ThumbMenu => {
            ui.checkbox(
                &mut comfort.thumb_menu,
                tr("Holding a finger on the page opens a menu around it"),
            );
            note(ui, "Off, it goes back by one panel in the guided view.");
        }
        Item::NextArrow => {
            ui.checkbox(
                &mut comfort.next_arrow,
                tr("Arrow to the next panel in unusual layouts"),
            );
            note(
                ui,
                "Where the next panel is not the one beside or the first below.",
            );
        }
        Item::ReadingRow => {
            ui.checkbox(
                &mut comfort.reading_row,
                tr("Show them at the top of the library"),
            );
            note(
                ui,
                "Up to five that were begun but not finished, or come next in their series.",
            );
        }
        _ => {}
    }
}

/// Which model names the series, and the key or server it needs.
fn namer_rows(
    ui: &mut egui::Ui,
    library: &mut library::LibrarySettings,
    keys: &mut crate::translate::TranslationSettings,
    lists: &HashMap<ModelSource, ModelList>,
    fetch: &mut Option<ModelSource>,
) {
    ui.label(tr("Ask:"));
    let before = library.namer;
    egui::ComboBox::from_id_salt("series_namer")
        .width(250.0)
        .truncate()
        .selected_text(tr(library.namer.label()))
        .show_ui(ui, |ui| {
            for reader in Reader::ALL.into_iter().filter(|r| r.has_model()) {
                ui.selectable_value(&mut library.namer, reader, tr(reader.label()));
            }
        });
    if before != library.namer {
        library.namer_model = library.namer.default_model().into();
    }
    ui.end_row();
    if let Some(source) = library.namer.model_source() {
        ui.label(tr("Model:"));
        if model_picker(
            ui,
            "series_model",
            &mut library.namer_model,
            library.namer.suggested_models(),
            lists.get(&source),
        ) {
            *fetch = Some(source);
        }
        ui.end_row();
    }
    let (label, key) = match library.namer {
        Reader::Claude => ("Anthropic API key:", &mut keys.keys.claude),
        Reader::Gemini => ("Gemini API key:", &mut keys.keys.gemini),
        _ => {
            ui.label(tr("Server URL:"));
            let url = &mut keys.openai_base_url;
            ui.add(egui::TextEdit::singleline(url).desired_width(260.0));
            ui.end_row();
            ("Server API key:", &mut keys.keys.openai)
        }
    };
    ui.label(tr(label));
    ui.add(egui::TextEdit::singleline(key).password(true))
        .on_hover_text(tr("Shared with the translation settings."));
    ui.end_row();
}

#[cfg(test)]
mod room_tests {
    use super::*;

    #[test]
    fn the_page_goes_beside_the_settings_where_there_is_room() {
        let rect = |x0: f32, x1: f32| {
            egui::Rect::from_min_max(egui::pos2(x0, 50.0), egui::pos2(x1, 600.0))
        };
        let area = rect(0.0, 1200.0);
        assert_eq!(room_beside(area, rect(650.0, 1180.0)), Some((false, 550.0)));
        assert_eq!(room_beside(area, rect(20.0, 560.0)), Some((true, 560.0)));
        assert_eq!(room_beside(area, rect(330.0, 870.0)), None);
        assert_eq!(room_beside(rect(0.0, 700.0), rect(150.0, 690.0)), None);
    }
}
