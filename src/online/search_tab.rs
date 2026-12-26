//! Searching all sources at once, and the language of the sources.

use super::{GLOBAL_SHOWN, Online, bidi, source};
use crate::lang::tr;

impl Online {
    pub(super) fn draw_search_all(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.installed.is_empty() {
            ui.label(tr("Install a source first, from the Sources tab."));
            return;
        }
        let mut go = false;
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.global_query)
                    .hint_text(tr("A title, in every installed source"))
                    .desired_width(320.0),
            );
            go |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            go |= ui.button(tr("Search all")).clicked();
            if self.global_running {
                ui.spinner();
                let done = self.global.iter().filter(|(_, r)| r.is_some()).count();
                ui.label(tr(format!("{done} of {} sources", self.global.len())));
            }
        });
        if go {
            self.search_all(ctx);
        }
        ui.separator();
        let mut open = None;
        egui::ScrollArea::vertical()
            .id_salt("online_search_all")
            .show(ui, |ui| {
                // Sources that found something first, then the rest.
                let mut order: Vec<usize> = (0..self.global.len()).collect();
                order.sort_by_key(|&i| match &self.global[i].1 {
                    Some(Ok(found)) if !found.entries.is_empty() => 0,
                    None => 1,
                    _ => 2,
                });
                for index in order {
                    let (id, result) = &self.global[index];
                    let Some(source) = self.installed.iter().find(|s| &s.info.id == id) else {
                        continue;
                    };
                    let headers = source::plain_request(&source.info, "").headers;
                    let languages = source.info.languages.iter().take(3).cloned();
                    let languages: Vec<String> = languages.collect();
                    ui.horizontal(|ui| {
                        crate::theme::strong(ui, tr(&source.info.name));
                        ui.label(egui::RichText::new(tr(languages.join(", "))).weak());
                        match result {
                            None => {
                                ui.spinner();
                            }
                            Some(Ok(found)) => {
                                let more = if found.has_next_page { "+" } else { "" };
                                ui.label(tr(format!("{}{more} found", found.entries.len())));
                            }
                            Some(Err(e)) => {
                                ui.label(egui::RichText::new(tr(e.to_string())).weak());
                            }
                        }
                    });
                    if let Some(Ok(found)) = result {
                        ui.horizontal_wrapped(|ui| {
                            for manga in found.entries.iter().take(GLOBAL_SHOWN) {
                                let clicked = ui
                                    .vertical(|ui| {
                                        ui.set_width(84.0);
                                        let cover = self.covers.show(
                                            ui,
                                            ctx,
                                            manga.cover.as_deref(),
                                            &headers,
                                            egui::vec2(84.0, 120.0),
                                        );
                                        let title = ui.add(
                                            egui::Label::new(bidi::text(
                                                ui,
                                                &manga.title,
                                                egui::TextStyle::Small,
                                                ui.visuals().text_color(),
                                            ))
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        );
                                        cover.clicked() || title.clicked()
                                    })
                                    .inner;
                                if clicked {
                                    open = Some((id.clone(), manga.clone()));
                                }
                            }
                        });
                    }
                    ui.add_space(8.0);
                }
            });
        if let Some((id, manga)) = open {
            self.open_found(ctx, id, manga);
        }
    }

    /// The language a source with several shows its manga in.
    pub(super) fn draw_language(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(source) = self.current_source() else {
            return;
        };
        let Some(key) = source.info.language_key() else {
            return;
        };
        let settings = self.settings_of(&source);
        let now = match settings.get(key) {
            Some(serde_json::Value::String(one)) => one.clone(),
            Some(serde_json::Value::Array(many)) => many
                .first()
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            _ => String::new(),
        };
        let mut picked = None;
        egui::ComboBox::from_id_salt("online_language")
            .selected_text(tr(&now))
            .show_ui(ui, |ui| {
                for language in &source.info.languages {
                    if ui
                        .selectable_label(*language == now, tr(language))
                        .clicked()
                    {
                        picked = Some(language.clone());
                    }
                }
            });
        if let Some(language) = picked
            && language != now
        {
            let value = if key == "language" {
                serde_json::Value::String(language)
            } else {
                serde_json::json!([language])
            };
            self.config
                .settings
                .entry(source.info.id.clone())
                .or_default()
                .insert(key.to_string(), value);
            self.config.save();
            let id = source.info.id.clone();
            self.choose_source(ctx, id);
        }
    }
}
