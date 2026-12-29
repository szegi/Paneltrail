//! Settings for reading the text of the balloons, which translation and reading aloud share.

use super::CbzApp;
use super::model_choice::{Line, choose, row};
use super::settings_models::{key_or_server_rows, model_rows};
use super::settings_notes::with_note;
use super::translation_ways::name_and_about;
use crate::analysis::Downloadable;
use crate::lang::tr;
use crate::options::Tab;
use crate::ratings;
use crate::translate::{self, Engine, Kind, Reader, TranslationSettings};

impl CbzApp {
    pub(super) fn draw_reader_settings(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.translation.clone();
        let mut fetch = None;
        let t = &mut self.settings.translation;
        let mut reader = t.reader;
        with_note(ui, "Used by translation and reading aloud.", |ui| {
            row(ui, "Read with:", |ui| {
                choose(ui, "reader", &mut reader, readers())
            });
        });
        if reader != t.reader {
            set_reader(t, reader);
        }
        if t.reader == Reader::LocalManga {
            if !Downloadable::OfflineReader.is_installed() {
                self.draw_download_button(ui, Downloadable::OfflineReader);
            }
        } else {
            let name = tr(t.reader.label());
            let name = name_and_about(&name).0;
            ui.weak(tr(format!("The pages go to {name}.")));
            key_or_server_rows(ui, t, true, false);
            if let Some(source) = t.reader.model_source() {
                let suggested = t.reader.suggested_models();
                let list = self.downloads.lists.lists.get(&source);
                let model = &mut t.reader_model;
                if model_rows(ui, "reader_model", source, model, suggested, list) {
                    fetch = Some(source);
                }
            }
            if t.engine == Engine::SameAsReader {
                ui.weak(tr("This model also translates."));
            }
        }
        let t = &mut self.settings.translation;
        if t.needs_source_language() {
            row(ui, "Comic language:", |ui| {
                source_language(ui, &mut t.source_language);
            });
        }
        if t.reader == Reader::LocalManga {
            self.draw_japanese(ui);
        }
        self.after_keys(ui.ctx(), &before, fetch);
    }

    fn draw_japanese(&mut self, ui: &mut egui::Ui) {
        let item = Downloadable::MangaReader;
        let mut about = tr("Japanese add-on");
        if item.is_installed() {
            about += &format!(" ({})", tr("downloaded"));
        }
        let note = "Only needed for comics in Japanese (Manga OCR).";
        with_note(ui, note, |ui| ui.label(about));
        if !item.is_installed() {
            self.draw_download_button(ui, item);
        }
    }

    /// Who reads the balloons, on the tabs of what is done with their text.
    pub(super) fn draw_read_by(&mut self, ui: &mut egui::Ui) {
        let name = tr(self.settings.translation.reader.label());
        row(ui, "Balloons read by:", |ui| {
            ui.label(name_and_about(&name).0);
            if ui.button(tr("Change")).clicked() {
                self.go_to_tab(Tab::Balloons);
            }
        });
    }
}

fn readers() -> Vec<Line<Reader>> {
    let mut lines = Vec::new();
    for kind in Kind::ALL {
        let first = lines.len();
        for reader in Reader::ALL.into_iter().filter(|r| r.kind() == kind) {
            let line = Line::new(reader, reader.label()).fact(ratings::of_reader(reader).text());
            lines.push(if reader == Reader::LocalManga {
                line.is_here(Downloadable::OfflineReader)
            } else {
                line
            });
        }
        if let Some(line) = lines.get_mut(first) {
            line.heading = Some(tr(kind.label()));
        }
    }
    lines
}

/// Another reader. The offline one cannot translate as well, so the service that did both goes
/// on translating.
fn set_reader(t: &mut TranslationSettings, reader: Reader) {
    if reader == Reader::LocalManga && t.engine == Engine::SameAsReader {
        t.engine = match t.reader {
            Reader::Claude => Engine::Claude,
            Reader::Gemini => Engine::Gemini,
            _ => Engine::OpenAiCompatible,
        };
        t.engine_model = std::mem::take(&mut t.reader_model);
    }
    t.reader = reader;
    t.reader_model = reader.default_model().into();
}

/// The language of the comic, found out or set by hand.
fn source_language(ui: &mut egui::Ui, language: &mut String) {
    let auto = "Detect automatically";
    let selected = if translate::iso_code(language).is_some() {
        language.clone()
    } else {
        auto.to_string()
    };
    egui::ComboBox::from_id_salt("source_language")
        .width(ui.available_width())
        .selected_text(tr(selected))
        .show_ui(ui, |ui| {
            ui.selectable_value(language, String::new(), tr(auto));
            for (name, _, _) in translate::LANGUAGES {
                ui.selectable_value(language, name.to_string(), tr(*name));
            }
        })
        .response
        .on_hover_text(tr(
            "The offline reader and translators use it. Set it if detection gets it wrong.",
        ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_that_read_too_goes_on_translating() {
        let mut t = TranslationSettings {
            reader: Reader::Gemini,
            reader_model: "mine".into(),
            engine: Engine::SameAsReader,
            ..TranslationSettings::default()
        };
        set_reader(&mut t, Reader::LocalManga);
        assert_eq!(
            (t.engine, t.engine_model.as_str()),
            (Engine::Gemini, "mine")
        );
        assert!(t.reader_model.is_empty());
        t.engine = Engine::Nllb;
        set_reader(&mut t, Reader::Claude);
        assert_eq!(t.engine, Engine::Nllb);
    }
}
