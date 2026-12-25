// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The line of reading status, the note at the end of a comic and the color filters.

use super::CbzApp;
use super::dialogs::Dialog;
use super::drawing::percent_slider;
use super::slider::SLIDER_OVERLAY_ZONE;
use super::tool::PickTool;
use crate::analysis::Downloadable;
use crate::guided;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::options::Tab;
use crate::panels::DetectorKind;
use std::time::{Duration, Instant};

impl CbzApp {
    /// Says for a moment that something was done.
    pub(super) fn say_briefly(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        const SHOWN: Duration = Duration::from_millis(1500);
        // Not the clock of the frame: a file dialog may have been open since that began.
        self.chrome.toast = Some((tr(text.into()), Instant::now() + SHOWN));
        ctx.request_repaint();
    }

    fn draw_toast(&mut self, ctx: &egui::Context) {
        let Some((text, until)) = &self.chrome.toast else {
            return;
        };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.chrome.toast = None;
            return;
        }
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Tooltip)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -80.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(tr(text)).size(15.0).strong())
                            .extend(),
                    );
                });
            });
        ctx.request_repaint_after(left);
    }

    /// A notice over everything, also over an open comic, until it is closed.
    pub(super) fn draw_notice(&mut self, ctx: &egui::Context) {
        self.draw_toast(ctx);
        let Some(notice) = &self.chrome.notice else {
            return;
        };
        let closed = egui::Area::new(egui::Id::unique("notice"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 60.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .show(ui, |ui| {
                        ui.set_max_width((ctx.content_rect().width() - 40.0).clamp(160.0, 560.0));
                        ui.label(tr(notice));
                        ui.button(tr("OK")).clicked()
                    })
                    .inner
            })
            .inner;
        if closed {
            self.chrome.notice = None;
        }
    }

    pub(super) fn draw_reading_status(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let depth = self.settings.depth_effect && !self.pick.is_on();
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
        let cover = self.covering() && !self.guide.on;
        let pop = self.settings.bubble_pop;
        let balloon_model_missing = (self.pick.tool == PickTool::Card || pop)
            && !self.chrome.no_finder_wanted
            && !Downloadable::BalloonFinder.is_installed();
        let pop_failed = self.visible_pages().into_iter().find_map(|page| {
            let failed = self
                .comic
                .analysis
                .balloon_boxes
                .get(&page)
                .filter(|_| pop)?;
            failed.as_ref().err().cloned()
        });
        // It would lie over the pinboard.
        if self.dialog_open() {
            return;
        }
        if !self.guide.on
            && !self.overlays.translation
            && !self.comic.translate_whole
            && !cover
            && !depth_news
            && !balloon_model_missing
            && pop_failed.is_none()
            && !self.has_speech_news()
        {
            return;
        }
        let mut retry_page = None;
        let mut open_settings = None;
        let mut cut_panels = false;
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
                    if self.guide.on {
                        self.draw_guided_status(ui, &mut open_settings, &mut cut_panels);
                    }
                    if cover {
                        self.draw_cover_status(ui);
                    }
                    if self.guide.on || cover {
                        self.draw_missing_detector(ui, &mut open_settings);
                    }
                    if balloon_model_missing {
                        ui.label(tr("Finding speech balloons needs a small model, once:"));
                        ui.horizontal_wrapped(|ui| {
                            self.draw_download_button(ui, Downloadable::BalloonFinder);
                            if ui.button(tr("Not now")).clicked() {
                                self.settings.bubble_pop = false;
                                self.chrome.no_finder_wanted = true;
                            }
                        });
                    } else if let Some(message) = &pop_failed {
                        ui.colored_label(ui.visuals().error_fg_color, tr(message));
                    }
                    if let Some(message) = depth_failed {
                        ui.colored_label(ui.visuals().error_fg_color, tr(message));
                    } else if depth && !depth_model {
                        ui.label(tr("The depth effect needs a small model, once:"));
                        ui.horizontal_wrapped(|ui| {
                            self.draw_download_button(ui, Downloadable::DepthModel);
                            let off = ui.button(tr("Not now"));
                            if off
                                .on_hover_text(tr("Turns the depth effect off"))
                                .clicked()
                            {
                                self.settings.depth_effect = false;
                            }
                        });
                    } else if measuring {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(tr("Finding out what is near and far..."));
                        });
                    }
                    if self.overlays.translation {
                        self.draw_translation_status(ui, &mut retry_page, &mut open_settings);
                    }
                    if self.overlays.translation || self.comic.translate_whole {
                        self.draw_translation_progress(ui);
                    }
                    if self.has_speech_news() {
                        self.draw_speech_status(ui);
                    }
                });
            });
        if let Some(page) = retry_page {
            self.retry_translation(page);
        }
        if let Some(tab) = open_settings {
            self.settings_ui.tab = tab;
            self.open_dialog(Dialog::Settings);
        }
        if cut_panels {
            self.toggle_cutting(Self::now(ui.ctx()));
        }
    }
    /// Which panel of the page the guided view is on, or that it is still looking for them.
    fn draw_guided_status(
        &self,
        ui: &mut egui::Ui,
        open_settings: &mut Option<Tab>,
        cut_panels: &mut bool,
    ) {
        ui.horizontal(|ui| match self.stops_for(self.book.page) {
            None => {
                ui.spinner();
                ui.label(tr(format!(
                    "Detecting panels ({})...",
                    self.settings.detector.label()
                )));
            }
            Some(stops) => {
                let page = self.book.page + 1;
                ui.label(tr(match self.guide.place {
                    guided::Place::Panel(i) if !self.guide.whole_page => {
                        let panel = (i + 1).min(stops.len());
                        format!("Page {page} · Panel {panel} / {}", stops.len())
                    }
                    _ => format!("Page {page} · Whole page"),
                }));
                // Panels that touch or lie at an angle are often taken for one.
                let one = stops.len() == 1
                    && self.quarters(self.book.page) == 0
                    && self.pick.tool != PickTool::Cut;
                if one
                    && self.settings.detector == DetectorKind::Heuristic
                    && ui
                        .small_button(tr("Another finder..."))
                        .on_hover_text(tr(
                            "No separate panels were found on this page. The finders in the \
                             settings may see them",
                        ))
                        .clicked()
                {
                    *open_settings = Some(Tab::Panels);
                }
                if one
                    && ui
                        .small_button(tr("Cut panels..."))
                        .on_hover_text(tr("Cut the page into its panels by hand"))
                        .clicked()
                {
                    *cut_panels = true;
                }
                if let Some(Err(message)) = self
                    .comic
                    .analysis
                    .panels
                    .get(&(self.book.page, self.settings.detector))
                {
                    ui.colored_label(ui.visuals().error_fg_color, tr(message))
                        .on_hover_text(tr("Reading the page whole instead"));
                }
            }
        });
    }

    /// One line per visible page on how its translation went, with a way to retry it.
    fn draw_translation_status(
        &self,
        ui: &mut egui::Ui,
        retry_page: &mut Option<usize>,
        open_settings: &mut Option<crate::options::Tab>,
    ) {
        let pages = self.visible_pages();
        // The scroll view can show many slices at once: one line for them all,
        // and a row only for a slice that failed.
        let compact = self.in_strip() && pages.len() > 1;
        let rows = if compact {
            self.draw_translation_summary(ui, &pages)
        } else {
            pages
        };
        for page in rows {
            self.draw_translation_row(ui, page, retry_page, open_settings);
        }
    }

    /// One line for all the pages in view; returns the first page that failed.
    fn draw_translation_summary(&self, ui: &mut egui::Ui, pages: &[usize]) -> Vec<usize> {
        let fingerprint = self.settings.translation.fingerprint();
        let mut waiting = 0;
        let mut balloons = 0;
        let mut untouched = 0;
        let mut failed = None;
        for &page in pages {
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
                ui.label(tr(format!(
                    "Translating {waiting} of {} pages in view...",
                    pages.len()
                )));
            } else if untouched == pages.len() {
                ui.label(tr(format!(
                    "Already in {}",
                    self.settings.translation.target_language
                )));
            } else {
                ui.label(tr(format!(
                    "{balloons} balloon{} translated to {}",
                    if balloons == 1 { "" } else { "s" },
                    self.settings.translation.target_language
                )));
            }
        });
        failed.into_iter().collect()
    }

    fn draw_translation_row(
        &self,
        ui: &mut egui::Ui,
        page: usize,
        retry_page: &mut Option<usize>,
        open_settings: &mut Option<crate::options::Tab>,
    ) {
        let fingerprint = self.settings.translation.fingerprint();
        ui.horizontal(|ui| {
            match self
                .comic
                .analysis
                .translations
                .get(&(page, fingerprint.clone()))
            {
                None => {
                    ui.spinner();
                    ui.label(tr(format!("Translating page {}...", page + 1)));
                }
                Some(Ok(t)) if t.untouched => {
                    ui.label(tr(format!(
                        "Page {}: already in {}",
                        page + 1,
                        self.settings.translation.target_language
                    )));
                }
                Some(Ok(t)) => {
                    ui.label(tr(format!(
                        "Page {}: {} balloon{} translated to {}",
                        page + 1,
                        t.bubbles.len(),
                        if t.bubbles.len() == 1 { "" } else { "s" },
                        self.settings.translation.target_language
                    )));
                    if ui
                        .small_button(tr("Retranslate"))
                        .on_hover_text(tr("Translate only this page again"))
                        .clicked()
                    {
                        *retry_page = Some(page);
                    }
                }
                Some(Err(message)) => {
                    // First, so a long message cannot push it out of reach.
                    if ui.small_button(tr("Retry")).clicked() {
                        *retry_page = Some(page);
                    }
                    // The fix is nearly always a setting: one click away.
                    if message.contains("Settings")
                        && ui
                            .small_button(tr("Open Settings"))
                            .on_hover_text(tr("Open the settings this message names"))
                            .clicked()
                    {
                        *open_settings = Some(if message.contains("Settings > Models") {
                            crate::options::Tab::Models
                        } else {
                            crate::options::Tab::Translation
                        });
                    }
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(tr(format!("Page {}: {message}", page + 1)))
                                .color(ui.visuals().error_fg_color),
                        )
                        .wrap(),
                    );
                }
            }
        });
    }

    /// Without the chosen finder of panels every page counts as one panel. Says so, with a way
    /// to get it.
    fn draw_missing_detector(&mut self, ui: &mut egui::Ui, open_settings: &mut Option<Tab>) {
        let kind = self.settings.detector;
        let failed = self.visible_pages().into_iter().any(|page| {
            let panels = self.comic.analysis.panels.get(&(page, kind));
            matches!(panels, Some(Err(_)))
        });
        let missing = kind.pack().is_some() && !Downloadable::Detector(kind).is_installed();
        if !failed || !missing {
            return;
        }
        ui.label(tr(format!(
            "{} is not downloaded, so every page counts as one panel.",
            kind.label()
        )));
        ui.horizontal_wrapped(|ui| {
            self.draw_download_button(ui, Downloadable::Detector(kind));
            if ui.button(tr("Another finder...")).clicked() {
                *open_settings = Some(Tab::Panels);
            }
        });
    }

    /// How many panels of the visible pages are clear.
    fn draw_cover_status(&self, ui: &mut egui::Ui) {
        let (mut clear, mut all) = (0, 0);
        for (page, panels) in self.panels_on_screen() {
            let Some(panels) = panels else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr(format!(
                        "Detecting panels ({})...",
                        self.settings.detector.label()
                    )));
                });
                return;
            };
            clear += self.comic.progress.clear(page, panels);
            all += panels;
        }
        ui.label(tr(format!("Panel {clear} / {all}")));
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
        let (mut open, mut library) = (false, false);
        egui::Area::new(egui::Id::unique("end_of_comic"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -70.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width((ctx.content_rect().width() - 40.0).max(160.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(tr(if self.comic.next_comic.is_some() {
                            "This is the last page. Press once more to go on."
                        } else {
                            "This is the last page."
                        }));
                        if let Some((path, _)) = &self.comic.next_comic {
                            const MOST_LETTERS: usize = 45;
                            let name = path.file_stem().unwrap_or_default().to_string_lossy();
                            let mut name: String = name.into_owned();
                            if let Some((end, _)) = name.char_indices().nth(MOST_LETTERS) {
                                name.truncate(end);
                                name.push('…');
                            }
                            let key = hotkeys::primary_label(Action::NextComic);
                            open = ui.button(tr(format!("Next: {name} ({key})"))).clicked();
                        }
                        let key = hotkeys::primary_label(Action::ToggleLibrary);
                        library = ui.button(tr(format!("Library ({key})"))).clicked();
                    });
                });
            });
        if open {
            self.open_next_comic();
        } else if library {
            self.open_library(ctx);
        }
    }

    /// Puts the chosen colour filter over what has been painted in `area`.
    pub(super) fn filter_colors(&self, painter: &egui::Painter, area: egui::Rect) {
        self.effects.color_filters.apply(
            painter,
            area,
            self.settings.color_filter,
            self.settings.color_filter_strength,
            self.settings.comfort.warmth,
        );
    }

    /// Makes what has been painted in `area` darker, for reading at night.
    pub(super) fn dim(&self, painter: &egui::Painter, area: egui::Rect) {
        let dim = self.settings.comfort.dim;
        if dim > 0.0 {
            let black = egui::Color32::from_black_alpha((dim * 255.0) as u8);
            painter.rect_filled(area, 0.0, black);
        }
    }

    /// Names the filter for a moment after the key changed it.
    pub(super) fn draw_color_filter_name(
        &mut self,
        painter: &egui::Painter,
        rect: egui::Rect,
        now: f64,
    ) {
        const SHOWN_SECONDS: f64 = 1.5;
        let Some(changed) = self.effects.filter_changed else {
            return;
        };
        let left = changed + SHOWN_SECONDS - now;
        if left <= 0.0 {
            self.effects.filter_changed = None;
            return;
        }
        let galley = painter.layout_no_wrap(
            tr(self.settings.color_filter.label()),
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
            let choice =
                ui.radio_value(&mut self.settings.color_filter, filter, tr(filter.label()));
            if describe {
                ui.indent(("color_filter", filter as u8), |ui| {
                    ui.label(egui::RichText::new(tr(filter.description())).small().weak());
                });
            } else {
                choice.on_hover_text(tr(filter.description()));
            }
        }
        ui.add_enabled(
            self.settings.color_filter != ColorFilter::Off,
            percent_slider(&mut self.settings.color_filter_strength),
        );
        if let Some(error) = self.effects.color_filters.error() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr(format!(
                    "Color filters do not work on this computer: {error}"
                )),
            );
        }
    }
}
