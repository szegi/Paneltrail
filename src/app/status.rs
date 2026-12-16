// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The line of reading status, the note at the end of a comic and the color filters.

use super::drawing::percent_slider;
use super::tool::PickTool;
use super::{CbzApp, SLIDER_OVERLAY_ZONE, SpreadMode};
use crate::analysis::Downloadable;
use crate::guided;
use crate::hotkeys::{self, Action};

impl CbzApp {
    pub(super) fn draw_reading_status(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let depth = self.settings.depth_effect && !self.picking();
        let kind = self.settings.detector;
        let depth_model = Downloadable::DepthModel.is_installed();
        let mut pages = self.visible_pages().into_iter();
        let depth_failed = pages.find_map(|page| {
            self.comic
                .analysis
                .depths
                .get(&(page, kind))?
                .as_ref()
                .err()
        });
        let depth_failed = depth_failed.filter(|_| depth).cloned();
        let measuring = depth
            && depth_model
            && self
                .visible_pages()
                .iter()
                .any(|page| !self.comic.analysis.depths.contains_key(&(*page, kind)));
        let depth_news = measuring || (depth && !depth_model) || depth_failed.is_some();
        let cover = self.covering() && !self.guided;
        let pop = self.settings.bubble_pop;
        let balloon_model_missing =
            (self.tool == PickTool::Card || pop) && !Downloadable::BalloonFinder.is_installed();
        let pop_failed = self.visible_pages().into_iter().find_map(|page| {
            let failed = self
                .comic
                .analysis
                .balloon_boxes
                .get(&page)
                .filter(|_| pop)?;
            failed.as_ref().err().cloned()
        });
        if !self.guided
            && !self.show_translation
            && !self.comic.translate_whole
            && !cover
            && !depth_news
            && !balloon_model_missing
            && pop_failed.is_none()
        {
            return;
        }
        let mut retry_page = None;
        let mut open_settings = None;
        // The floating page slider pops up over the bottom of the window; stay clear of it so the
        // buttons here can be clicked.
        let window_bottom = ui.ctx().content_rect().bottom();
        let bottom_gap = (SLIDER_OVERLAY_ZONE + 12.0 - (window_bottom - rect.bottom())).max(12.0);
        egui::Area::new(egui::Id::unique("reading_status"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.left_bottom() + egui::vec2(12.0, -bottom_gap))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width((rect.width() - 40.0).clamp(160.0, 560.0));
                    if self.guided {
                        ui.horizontal(|ui| match self.stops_for(self.current_page) {
                            None => {
                                ui.spinner();
                                ui.label(format!(
                                    "Detecting panels ({})...",
                                    self.settings.detector.label()
                                ));
                            }
                            Some(stops) => {
                                ui.label(match self.guided_place {
                                    guided::Place::Panel(i) if !self.whole_page => format!(
                                        "Panel {} / {}",
                                        (i + 1).min(stops.len()),
                                        stops.len()
                                    ),
                                    _ => "Whole page".to_owned(),
                                });
                                if let Some(Err(message)) = self
                                    .comic
                                    .analysis
                                    .panels
                                    .get(&(self.current_page, self.settings.detector))
                                {
                                    ui.colored_label(egui::Color32::LIGHT_RED, message)
                                        .on_hover_text("Reading the page whole instead");
                                }
                            }
                        });
                    }
                    if cover {
                        self.draw_cover_status(ui);
                    }
                    if balloon_model_missing {
                        ui.label("Finding speech balloons needs a small model, once:");
                        self.draw_download_button(ui, Downloadable::BalloonFinder);
                    } else if let Some(message) = &pop_failed {
                        ui.colored_label(egui::Color32::LIGHT_RED, message);
                    }
                    if let Some(message) = depth_failed {
                        ui.colored_label(egui::Color32::LIGHT_RED, message);
                    } else if depth && !depth_model {
                        ui.label("The depth effect needs a small model, once:");
                        self.draw_download_button(ui, Downloadable::DepthModel);
                    } else if measuring {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Finding out what is near and far...");
                        });
                    }
                    if self.show_translation {
                        let fingerprint = self.settings.translation.fingerprint();
                        let pages = self.visible_pages();
                        // The scroll view can show many slices at once: one line for them all,
                        // and a row only for a slice that failed.
                        let compact = self.spread_mode == SpreadMode::Scroll
                            && !self.guided
                            && pages.len() > 1;
                        let mut rows = pages.clone();
                        if compact {
                            let mut waiting = 0;
                            let mut balloons = 0;
                            let mut untouched = 0;
                            let mut failed = None;
                            for &page in &pages {
                                match self
                                    .comic
                                    .analysis
                                    .translations
                                    .get(&(page, fingerprint.clone()))
                                {
                                    None => waiting += 1,
                                    Some(Ok(t)) => {
                                        balloons += t.bubbles.len();
                                        untouched += usize::from(t.untouched);
                                    }
                                    Some(Err(_)) => failed = failed.or(Some(page)),
                                }
                            }
                            ui.horizontal(|ui| {
                                if waiting > 0 {
                                    ui.spinner();
                                    ui.label(format!(
                                        "Translating {waiting} of {} pages in view...",
                                        pages.len()
                                    ));
                                } else if untouched == pages.len() {
                                    ui.label(format!(
                                        "Already in {}",
                                        self.settings.translation.target_language
                                    ));
                                } else {
                                    ui.label(format!(
                                        "{balloons} balloon{} translated to {}",
                                        if balloons == 1 { "" } else { "s" },
                                        self.settings.translation.target_language
                                    ));
                                }
                            });
                            rows = failed.into_iter().collect();
                        }
                        for page in rows {
                            ui.horizontal(|ui| {
                                match self
                                    .comic
                                    .analysis
                                    .translations
                                    .get(&(page, fingerprint.clone()))
                                {
                                    None => {
                                        ui.spinner();
                                        ui.label(format!("Translating page {}...", page + 1));
                                    }
                                    Some(Ok(t)) if t.untouched => {
                                        ui.label(format!(
                                            "Page {}: already in {}",
                                            page + 1,
                                            self.settings.translation.target_language
                                        ));
                                    }
                                    Some(Ok(t)) => {
                                        ui.label(format!(
                                            "Page {}: {} balloon{} translated to {}",
                                            page + 1,
                                            t.bubbles.len(),
                                            if t.bubbles.len() == 1 { "" } else { "s" },
                                            self.settings.translation.target_language
                                        ));
                                        if ui
                                            .small_button("Retranslate")
                                            .on_hover_text("Translate only this page again")
                                            .clicked()
                                        {
                                            retry_page = Some(page);
                                        }
                                    }
                                    Some(Err(message)) => {
                                        // First, so a long message cannot push it out of reach.
                                        if ui.small_button("Retry").clicked() {
                                            retry_page = Some(page);
                                        }
                                        // The fix is nearly always a setting: one click away.
                                        if message.contains("Settings")
                                            && ui
                                                .small_button("Open Settings")
                                                .on_hover_text(
                                                    "Open the settings this message names",
                                                )
                                                .clicked()
                                        {
                                            open_settings =
                                                Some(if message.contains("Settings > Models") {
                                                    crate::options::Tab::Models
                                                } else {
                                                    crate::options::Tab::Translation
                                                });
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(format!(
                                                    "Page {}: {message}",
                                                    page + 1
                                                ))
                                                .color(egui::Color32::LIGHT_RED),
                                            )
                                            .wrap(),
                                        );
                                    }
                                }
                            });
                        }
                    }
                    if self.show_translation || self.comic.translate_whole {
                        self.draw_translation_progress(ui);
                    }
                });
            });
        if let Some(page) = retry_page {
            self.retry_translation(page);
        }
        if let Some(tab) = open_settings {
            self.settings_tab = tab;
            self.show_settings = true;
        }
    }

    /// How many panels of the visible pages are clear.
    fn draw_cover_status(&self, ui: &mut egui::Ui) {
        let (mut clear, mut all) = (0, 0);
        for (page, panels) in self.panels_on_screen() {
            let Some(panels) = panels else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!(
                        "Detecting panels ({})...",
                        self.settings.detector.label()
                    ));
                });
                return;
            };
            clear += self.comic.progress.clear(page, panels);
            all += panels;
        }
        ui.label(format!("Panel {clear} / {all}"));
    }

    /// Offers the next comic once the reader tries to go on after the last page.
    pub(super) fn draw_end_note(&mut self, ctx: &egui::Context) {
        if !self.comic.past_the_end
            || self.overview.is_open()
            || self.library.is_open()
            || self.dialog_open()
        {
            return;
        }
        let mut open = false;
        egui::Area::new(egui::Id::unique("end_of_comic"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -70.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let Some((path, _)) = &self.comic.next_comic else {
                            ui.label("This is the last page.");
                            return;
                        };
                        let name = path.file_stem().unwrap_or_default().to_string_lossy();
                        ui.label("This is the last page.");
                        open = ui
                            .button(format!(
                                "Next: {name} ({})",
                                hotkeys::primary_label(Action::NextComic)
                            ))
                            .clicked();
                    });
                });
            });
        if open {
            self.open_next_comic();
        }
    }

    /// Puts the chosen colour filter over what has been painted in `area`.
    pub(super) fn filter_colors(&self, painter: &egui::Painter, area: egui::Rect) {
        self.color_filters.apply(
            painter,
            area,
            self.settings.color_filter,
            self.settings.color_filter_strength,
        );
    }

    /// Names the filter for a moment after the key changed it.
    pub(super) fn draw_color_filter_name(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        now: f64,
    ) {
        const SHOWN_SECONDS: f64 = 1.5;
        let Some(changed) = self.color_filter_changed else {
            return;
        };
        let left = changed + SHOWN_SECONDS - now;
        if left <= 0.0 {
            self.color_filter_changed = None;
            return;
        }
        let galley = painter.layout_no_wrap(
            self.settings.color_filter.label().to_owned(),
            egui::FontId::proportional(18.0),
            egui::Color32::WHITE,
        );
        let label = egui::Align2::CENTER_TOP
            .anchor_size(rect.center_top() + egui::vec2(0.0, 24.0), galley.size());
        painter.rect_filled(
            label.expand2(egui::vec2(12.0, 6.0)),
            6.0,
            egui::Color32::from_black_alpha(200),
        );
        painter.galley(label.min, galley, egui::Color32::WHITE);
        painter
            .ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
    }

    /// The choice of colour filter, in Settings (with descriptions) and in the toolbar menu.
    pub(super) fn draw_color_filter_choice(&mut self, ui: &mut egui::Ui, describe: bool) {
        use crate::colorfilter::ColorFilter;
        for filter in ColorFilter::ALL {
            let choice = ui.radio_value(&mut self.settings.color_filter, filter, filter.label());
            if describe {
                ui.indent(("color_filter", filter as u8), |ui| {
                    ui.label(egui::RichText::new(filter.description()).small().weak());
                });
            } else {
                choice.on_hover_text(filter.description());
            }
        }
        ui.add_enabled(
            self.settings.color_filter != ColorFilter::Off,
            percent_slider(&mut self.settings.color_filter_strength),
        );
        if let Some(error) = self.color_filters.error() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Color filters do not work on this computer: {error}"),
            );
        }
    }
}
