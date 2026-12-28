// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! X-ray: asking about what is in the picture, and showing the answer.

use super::CbzApp;
use super::dialogs::Dialog;
use super::drawing::ACCENT;
use super::settings_models::model_picker;
use super::tool::PickTool;
use crate::analysis::PageIndex;
use crate::hotkeys::CTRL;
use crate::lang::tr;
use crate::translate::Reader;

/// An X-ray question about one spot on a page, and its answer once it arrives.
pub(super) struct XrayPopup {
    pub(super) request: u64,
    page: usize,
    target: crate::xray::Target,
    asked: std::time::Instant,
    pub(super) result: Option<Result<crate::xray::XrayResult, String>>,
}

/// After this long without an answer the reader is told why it may take so long.
const SLOW: std::time::Duration = std::time::Duration::from_secs(10);

enum XrayChoice {
    Retry,
    /// Stop waiting for the answer.
    Cancel,
    /// To the choice of the model.
    Settings,
    /// Move the answer to a window of its own, or back.
    Switch,
}

impl CbzApp {
    /// The answer goes away with the mode, but stays in a window of its own.
    pub(super) fn drop_xray_answer(&mut self) {
        if !self.settings.windows.xray.own {
            self.comic.picks.xray_popup = None;
        }
    }

    pub(super) fn toggle_xray(&mut self) {
        if crate::lock::is_locked() {
            self.chrome.notice = Some(super::locking::LOCKED.into());
            return;
        }
        if !self.pick.switch(PickTool::Xray) {
            self.drop_xray_answer();
        }
    }

    pub(super) fn start_xray(&mut self, page: usize, target: crate::xray::Target) {
        self.pick.xray_requests += 1;
        let point = match target {
            crate::xray::Target::Point(x, y) => (x, y),
            crate::xray::Target::Area(area) => area.center(),
        };
        let panel = match self
            .comic
            .analysis
            .panels
            .get(&(page, self.settings.detector))
        {
            Some(Ok(panels)) => panels
                .iter()
                .filter(|p| p.contains_point(point.0, point.1))
                .min_by(|a, b| a.area().total_cmp(&b.area()))
                .copied(),
            _ => None,
        };
        self.comic.picks.xray_popup = Some(XrayPopup {
            request: self.pick.xray_requests,
            page,
            target,
            asked: std::time::Instant::now(),
            result: None,
        });
        self.analyzer.xray(
            self.book.generation,
            self.pick.xray_requests,
            PageIndex::new(page),
            target,
            panel,
            self.settings.xray.clone(),
            self.settings.translation.clone(),
        );
    }

    /// The ring on the clicked spot and the answer card next to it.
    pub(super) fn draw_xray(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        drawn: &[(usize, egui::Rect)],
    ) {
        let Some(popup) = &self.comic.picks.xray_popup else {
            return;
        };
        if self.settings.windows.xray.own && self.pick.tool != PickTool::Xray {
            return;
        }
        let Some(&(_, page_rect)) = drawn.iter().find(|(p, _)| *p == popup.page) else {
            return;
        };
        let red = egui::Color32::from_rgb(255, 0, 40);
        let spot = match popup.target {
            crate::xray::Target::Point(x, y) => {
                let spot = egui::pos2(
                    page_rect.min.x + x * page_rect.width(),
                    page_rect.min.y + y * page_rect.height(),
                );
                painter.circle_stroke(spot, 14.0, egui::Stroke::new(3.0, red));
                painter.circle_stroke(spot, 17.0, egui::Stroke::new(1.0, egui::Color32::WHITE));
                spot
            }
            crate::xray::Target::Area(area) => {
                let rect = area.on_screen(page_rect);
                painter.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(2.0, red),
                    egui::StrokeKind::Outside,
                );
                // Put the card beside the selection, not on top of it.
                egui::pos2(rect.max.x - 10.0, rect.center().y)
            }
        };

        if self.settings.windows.xray.own {
            return;
        }
        let screen = painter.clip_rect();
        let width = 340.0;
        let x = if spot.x + 24.0 + width < screen.max.x {
            spot.x + 24.0
        } else {
            (spot.x - 24.0 - width).max(screen.min.x + 8.0)
        };
        let y = (spot.y - 40.0).clamp(
            screen.min.y + 8.0,
            (screen.max.y - 200.0).max(screen.min.y + 8.0),
        );
        let mut close = false;
        let mut choice = None;
        egui::Area::new(egui::Id::unique("xray_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(x, y))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(tr("X-ray")).small().color(ACCENT));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(tr("x"))
                                .on_hover_text(tr("Close (Esc)"))
                                .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    choice = draw_xray_answer(ui, popup, false);
                });
            });
        if close {
            self.comic.picks.xray_popup = None;
        } else if let Some(choice) = choice {
            self.act_on_xray(choice);
        }
    }

    fn act_on_xray(&mut self, choice: XrayChoice) {
        match choice {
            XrayChoice::Retry => {
                if let Some(popup) = &self.comic.picks.xray_popup {
                    let (page, target) = (popup.page, popup.target);
                    self.start_xray(page, target);
                }
            }
            XrayChoice::Cancel => self.comic.picks.xray_popup = None,
            XrayChoice::Settings => {
                self.open_dialog(Dialog::Settings);
                self.settings_ui.tab = crate::options::Tab::Advanced;
                // What stands above it there is about other tools.
                self.settings_ui.search = "x-ray".into();
            }
            XrayChoice::Switch => {
                self.settings.windows.xray.own = !self.settings.windows.xray.own;
                self.windows.xray.close();
            }
        }
    }

    pub(super) fn draw_xray_window(&mut self, ctx: &egui::Context) {
        let own = self.settings.windows.xray.own;
        let Some(popup) = self.comic.picks.xray_popup.as_ref().filter(|_| own) else {
            self.windows.xray.close();
            return;
        };
        self.windows.xray.open();
        let place = &mut self.settings.windows.xray;
        // Opens without taking the keys away from the page.
        let answer = self.windows.xray.show(ctx, place, false, |ui| {
            let margin = egui::Frame::new().inner_margin(12.0);
            let scroll = egui::ScrollArea::vertical().auto_shrink(false);
            let answer = margin.show(ui, |ui| {
                scroll
                    .show(ui, |ui| draw_xray_answer(ui, popup, true))
                    .inner
            });
            let close = ui.input(|i| i.key_pressed(egui::Key::Escape));
            (answer.inner, close)
        });
        match answer {
            None | Some((_, true)) => {
                self.comic.picks.xray_popup = None;
                self.windows.xray.close();
            }
            Some((Some(choice), _)) => self.act_on_xray(choice),
            Some((None, _)) => {}
        }
    }

    pub(super) fn draw_xray_settings(&mut self, ui: &mut egui::Ui) {
        use crate::xray::Lookup;
        let note = format!(
            "Press X (or the X-ray button), then click anything in the picture, or drag over an area to ask about everything in it ({CTRL}+drag pans). Free and local: Ollama \
                 with a vision model (gemma3, qwen2.5vl) plus Wikipedia. Google's own search API no longer \
                 takes new users, so Google results come through Gemini's Google Search tool. The card \
                 always has a link that opens the search in your browser. Keys are shared with Translation."
        );
        super::settings_notes::with_note(ui, &note, |ui| {
            ui.label(tr("Tells what is in the picture"));
        });
        let mut fetch = None;
        let lists = &self.downloads.lists.lists;
        let x = &mut self.settings.xray;
        let t = &mut self.settings.translation;
        egui::Grid::new("xray_grid")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label(tr("Describe with:"))
                    .on_hover_text(tr("A vision model names and describes what you clicked."));
                let before = x.describer;
                egui::ComboBox::from_id_salt("xray_describer")
                    .width(250.0)
                    .truncate()
                    .selected_text(tr(x.describer.label()))
                    .show_ui(ui, |ui| {
                        for reader in Reader::ALL.into_iter().filter(|r| r.has_model()) {
                            ui.selectable_value(&mut x.describer, reader, tr(reader.label()));
                        }
                    });
                if before != x.describer {
                    x.model = x.describer.default_model().into();
                }
                ui.end_row();

                if let Some(source) = x.describer.model_source() {
                    ui.label(tr("Model:"));
                    if model_picker(
                        ui,
                        "xray_model",
                        &mut x.model,
                        x.describer.suggested_models(),
                        lists.get(&source),
                    ) {
                        fetch = Some(source);
                    }
                    ui.end_row();
                }

                ui.label(tr("Look it up on:"));
                egui::ComboBox::from_id_salt("xray_lookup")
                    .selected_text(tr(x.lookup.label()))
                    .show_ui(ui, |ui| {
                        for lookup in Lookup::ALL {
                            ui.selectable_value(&mut x.lookup, lookup, tr(lookup.label()));
                        }
                    });
                ui.end_row();

                if x.describer == Reader::OpenAiCompatible {
                    ui.label(tr("Server URL:"));
                    ui.add(egui::TextEdit::singleline(&mut t.openai_base_url).desired_width(260.0))
                        .on_hover_text(tr("Shared with the translation settings."));
                    ui.end_row();
                }
                let key_row = |ui: &mut egui::Ui, label: &str, key: &mut String, env: &str| {
                    ui.label(tr(label));
                    ui.add(
                        egui::TextEdit::singleline(key)
                            .password(true)
                            .hint_text(tr(format!("or set {env}"))),
                    );
                    ui.end_row();
                };
                if x.describer == Reader::Claude || x.lookup == Lookup::ClaudeWebSearch {
                    key_row(
                        ui,
                        "Anthropic API key:",
                        &mut t.keys.claude,
                        "ANTHROPIC_API_KEY",
                    );
                }
                if x.describer == Reader::Gemini || x.lookup == Lookup::GoogleViaGemini {
                    key_row(ui, "Gemini API key:", &mut t.keys.gemini, "GEMINI_API_KEY");
                }
                if x.lookup == Lookup::Brave {
                    key_row(
                        ui,
                        "Brave Search key:",
                        &mut x.brave_key,
                        "BRAVE_SEARCH_API_KEY",
                    );
                }
            });
        if let Some(source) = fetch {
            self.fetch_models(source, ui.ctx());
        }
    }
}

/// Whether a request failed because there is no server at the other end.
fn no_answer(message: &str) -> bool {
    let message = message.to_lowercase();
    let signs = ["refused", "os error 10061", "os error 111", "os error 61"];
    signs.iter().any(|sign| message.contains(sign))
}

/// The answer about something in the picture. `own` is whether it has a window to itself.
fn draw_xray_answer(ui: &mut egui::Ui, popup: &XrayPopup, own: bool) -> Option<XrayChoice> {
    let mut choice = None;
    match &popup.result {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Looking at it..."));
                if ui.button(tr("Cancel")).clicked() {
                    choice = Some(XrayChoice::Cancel);
                }
            });
            match SLOW.checked_sub(popup.asked.elapsed()) {
                Some(left) => ui.ctx().request_repaint_after(left),
                None => {
                    ui.weak(tr(
                        "It takes long. The model may still be loading, or be too large for this \
                         computer.",
                    ));
                }
            }
        }
        Some(Err(message)) => {
            if no_answer(message) {
                ui.label(tr(
                    "X-ray asks a model that can see pictures, and none answers. Start Ollama \
                     with one, or choose an online model in the settings.",
                ));
                ui.weak(tr(message));
            } else {
                ui.colored_label(ui.visuals().error_fg_color, tr(message));
            }
            ui.horizontal(|ui| {
                if ui.button(tr("X-ray settings...")).clicked() {
                    choice = Some(XrayChoice::Settings);
                }
                if ui.button(tr("Retry")).clicked() {
                    choice = Some(XrayChoice::Retry);
                }
            });
        }
        Some(Ok(found)) => {
            ui.heading(&found.name);
            ui.label(tr(&found.description));
            if !found.details.is_empty() {
                ui.separator();
                if own {
                    ui.label(tr(&found.details));
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .show(ui, |ui| ui.label(tr(&found.details)));
                }
            }
            if let Some(error) = &found.lookup_error {
                ui.label(
                    egui::RichText::new(tr(error))
                        .small()
                        .color(ui.visuals().error_fg_color),
                );
            }
            for source in &found.sources {
                ui.hyperlink_to(egui::RichText::new(&source.title).small(), &source.url);
            }
            if !found.search_query.is_empty() {
                ui.hyperlink_to(
                    tr(format!("Search Google for \"{}\"", found.search_query)),
                    crate::xray::google_search_url(&found.search_query),
                );
            }
        }
    }
    ui.add_space(4.0);
    let (text, hint) = if own {
        (
            "Back to the page",
            "Show the answer beside the picture again",
        )
    } else {
        (
            "Own window",
            "Keep the answers in a window of their own, for example on a second monitor",
        )
    };
    if ui.button(tr(text)).on_hover_text(tr(hint)).clicked() {
        choice = Some(XrayChoice::Switch);
    }
    choice
}

#[cfg(test)]
mod tests {
    use super::no_answer;

    #[test]
    fn a_missing_server_is_told_from_other_errors() {
        assert!(no_answer("io: Connection refused (os error 111)"));
        assert!(no_answer(
            "io: No connection could be made (os error 10061)"
        ));
        assert!(!no_answer("The model could not tell what is there"));
    }
}
