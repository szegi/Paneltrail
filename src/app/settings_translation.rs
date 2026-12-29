// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Settings for translation: the language, one question, and the translators of each answer.

use crate::lang::tr;
use crate::ratings;

use super::CbzApp;
use super::model_choice::{Line, choose, row};
use super::settings_models::{key_or_server_rows, model_rows};
use super::settings_notes::with_note;
use super::translation_ways::{self, Way, name_and_about};
use crate::analysis::Downloadable;
use crate::translate::offline::OfflinePack;
use crate::translate::{self, Engine, Kind, ModelSource, Reader, TranslationSettings};

impl CbzApp {
    pub(super) fn draw_translation_settings(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.translation.clone();
        let mut fetch = None;
        let language = &mut self.settings.translation.target_language;
        row(ui, "Translate into:", |ui| target_language(ui, language));
        ui.add_space(8.0);
        with_note(
            ui,
            "Free and local: Ollama with gemma3 or qwen2.5vl as the reader (or the offline \
             reader) and any of the offline translators, which handle many languages. The \
             Refresh button lists the models your key or server offers. Translations are \
             cached per comic, so each page is only sent once. Keys are kept in your own user \
             folder, not beside the program.",
            |ui| crate::theme::strong(ui, tr("How to translate?")),
        );
        let way = Way::of(&self.settings.translation);
        let settings = &self.settings;
        let own = translation_ways::has_own(&settings.translation, &settings.translation_ways);
        let mut ways = Way::ALL.map(Some).to_vec();
        ways.extend(own.then_some(None));
        for choice in ways {
            let t = &self.settings.translation;
            let (name, about) = match choice {
                Some(choice) => (choice.label(), tr(choice.about(t))),
                None => ("Own set-up", about_own(t)),
            };
            let radio = ui.radio(way == choice, tr(name));
            if way == choice {
                ui.indent(("way", name), |ui| {
                    ui.label(egui::RichText::new(about).small().weak());
                    self.draw_translator(ui, way, &mut fetch);
                });
            } else if radio.on_hover_text(about).clicked() {
                self.choose_way(choice);
            }
        }
        // The one that translates also reads there.
        if self.settings.translation.engine != Engine::SameAsReader {
            ui.add_space(8.0);
            self.draw_read_by(ui);
        }
        self.after_keys(ui.ctx(), &before, fetch);
    }

    /// The translator, what to expect of it, and what it needs: a download, or a key.
    fn draw_translator(
        &mut self,
        ui: &mut egui::Ui,
        way: Option<Way>,
        fetch: &mut Option<ModelSource>,
    ) {
        let t = &mut self.settings.translation;
        let mut chosen = (t.reader, t.engine);
        let lines = translators(way, t);
        if row(ui, "Translate with:", |ui| {
            choose(ui, "engine", &mut chosen, lines)
        }) {
            translation_ways::set_translator(t, chosen);
        }
        let same = t.engine == Engine::SameAsReader;
        if !same {
            with_note(ui, &about_translator(t), |ui| rating_line(ui, t));
        }
        key_or_server_rows(ui, t, same, true);
        let (source, suggested, model) = if same {
            let reader = t.reader;
            let model = &mut t.reader_model;
            (reader.model_source(), reader.suggested_models(), model)
        } else {
            let engine = t.engine;
            let model = &mut t.engine_model;
            (engine.model_source(), engine.suggested_models(), model)
        };
        if let Some(source) = source {
            let list = self.downloads.lists.lists.get(&source);
            if model_rows(ui, "engine_model", source, model, suggested, list) {
                *fetch = Some(source);
            }
        }
        self.draw_translator_downloads(ui, way);
    }

    fn draw_translator_downloads(&mut self, ui: &mut egui::Ui, way: Option<Way>) {
        let mut needed = translation_ways::needed(&self.settings.translation);
        needed.retain(|item| !item.is_installed());
        let ready = needed.is_empty();
        let opus = self.settings.translation.engine == Engine::OpusMt;
        if opus {
            // They have a list of their own below.
            needed.retain(|item| !matches!(item, Downloadable::Translator(_)));
        }
        if ready && matches!(way, Some(Way::Here | Way::FreeWeb)) {
            ui.label(format!("✔ {}", tr("Ready")));
        } else if !needed.is_empty() && !self.draw_needed(ui, &needed) {
            self.draw_download_all(ui, &needed);
        }
        if opus {
            let wanted: Vec<_> = translation_ways::opus_packs(&self.settings.translation)
                .into_iter()
                .map(Downloadable::Translator)
                .collect();
            let packs = OfflinePack::all_opus()
                .map(|pack| (tr(pack.label()), Downloadable::Translator(pack)))
                .collect();
            self.draw_pack_choice(ui, "opus_pairs", "Languages:", packs, &wanted);
        }
    }
}

/// The translators to choose from in one of the ways, or all of them for a set-up by hand.
fn translators(way: Option<Way>, t: &TranslationSettings) -> Vec<Line<(Reader, Engine)>> {
    let of_kind = |kind: Kind, reader: Reader| -> Vec<_> {
        let engines = Engine::ALL.into_iter().filter(|e| e.kind() == kind);
        engines
            .map(|engine| translator(reader, engine, t))
            .collect()
    };
    let under = |heading: &str, mut lines: Vec<Line<(Reader, Engine)>>| {
        if let Some(line) = lines.first_mut() {
            line.heading = Some(tr(heading));
        }
        lines
    };
    match way {
        Some(Way::Here) => of_kind(Kind::Offline, Reader::LocalManga),
        Some(Way::FreeWeb) => of_kind(Kind::FreeWeb, Reader::LocalManga),
        Some(Way::OwnKey) => {
            let services = Reader::ALL.into_iter().filter(|r| r.has_model());
            let services = services.map(|reader| {
                Line::new((reader, Engine::SameAsReader), reader.label())
                    .fact(ratings::of_reader(reader).text())
            });
            let mut lines = under("Reads and translates the page", services.collect());
            let texts = of_kind(Kind::WithKey, Reader::LocalManga);
            lines.extend(under("Translates the text only", texts));
            lines
        }
        None => Kind::ALL
            .into_iter()
            .flat_map(|kind| under(kind.label(), of_kind(kind, t.reader)))
            .collect(),
    }
}

fn translator(reader: Reader, engine: Engine, t: &TranslationSettings) -> Line<(Reader, Engine)> {
    let (from, to) = (&t.source_language, &t.target_language);
    let mut line = Line::new((reader, engine), engine.label());
    let rating = ratings::of_translator(engine, from, to);
    line.facts.insert(0, rating.text());
    if let Some(pack) = engine.single_pack() {
        line = line.is_here(Downloadable::Translator(pack));
    }
    line.note(ratings::note_on_translator(engine, from, to))
}

/// Where the pages go in a set-up by hand.
fn about_own(t: &TranslationSettings) -> String {
    let name = tr(t.reader.label());
    tr(format!("The pages go to {}.", name_and_about(&name).0))
}

/// The language to translate into.
fn target_language(ui: &mut egui::Ui, language: &mut String) {
    egui::ComboBox::from_id_salt("target_language")
        .width(ui.available_width())
        .selected_text(tr(&*language))
        .show_ui(ui, |ui| {
            for (name, _, _) in translate::LANGUAGES {
                if translate::READ_ONLY_LANGUAGES.contains(name) {
                    continue;
                }
                ui.selectable_value(language, name.to_string(), tr(*name));
            }
        });
}

const HOW_TRIED: &str = "Tried on five balloons of an American comic from 1952, on a desktop \
     computer with 16 threads. Reading the page takes about 2 seconds more. An estimate was not \
     tried.";

/// What to expect of the chosen translator in the chosen language.
pub(super) fn translator_rating(ui: &mut egui::Ui, t: &TranslationSettings) {
    rating_line(ui, t).on_hover_text(tr(HOW_TRIED));
    let note = ratings::note_on_translator(t.engine, &t.source_language, &t.target_language);
    if !note.is_empty() {
        ui.label(egui::RichText::new(tr(note)).small().weak());
    }
}

fn rating_line(ui: &mut egui::Ui, t: &TranslationSettings) -> egui::Response {
    let rating = ratings::of_translator(t.engine, &t.source_language, &t.target_language);
    let text = format!("{}: {}", tr(t.target_language.as_str()), rating.text());
    let text = egui::RichText::new(text).family(crate::theme::semibold());
    ui.label(text.size(12.0))
}

/// All there is to say about the chosen translator, in the reader's language.
fn about_translator(t: &TranslationSettings) -> String {
    let note = ratings::note_on_translator(t.engine, &t.source_language, &t.target_language);
    let model = about_model(t.engine);
    let free = t.engine.is_free_web().then(|| free_web_note(t.engine));
    let parts = [note, model, free.as_deref().unwrap_or_default(), HOW_TRIED];
    let parts: Vec<String> = parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .map(tr)
        .collect();
    parts.join("\n\n")
}

/// Whose an offline translator is, and its licence.
fn about_model(engine: Engine) -> &'static str {
    match engine {
        Engine::OpusMt => {
            "OPUS-MT: one small model per language pair, the fastest and the most literal. Other pairs \
             go through English (Polish to German uses pl-en, then en-de)."
        }
        Engine::Nllb => "NLLB-200 (Meta, non-commercial licence): 200 languages in any direction.",
        Engine::M2m100 => "M2M100 (Meta, MIT): 100 languages in any direction.",
        Engine::EuroLlm => {
            "EuroLLM: a small LLM for the EU languages, run with the built-in llama.cpp."
        }
        Engine::Gemma3Local => {
            "Gemma 3 1B: Google's smallest Gemma, any language, built-in llama.cpp. Google's \
             Gemma terms of use apply."
        }
        Engine::Lfm2Small | Engine::Lfm2 => {
            "LFM2 (Liquid AI, LFM Open License: free below 10 million USD revenue): tiny models \
             that run on any PC, built-in llama.cpp. The 350M one is only good for short lines."
        }
        Engine::SmolLm2Small | Engine::SmolLm2 => {
            "SmolLM2 (Hugging Face, Apache-2.0): tiny general models, built-in llama.cpp. They \
             know English best; the 360M one is a last resort for very weak PCs."
        }
        Engine::Phi4Mini => {
            "Phi-4-mini 3.8B (Microsoft, MIT): the largest offline model here; needs about 3 GB \
             of memory and is slow on a CPU."
        }
        Engine::HyMt => {
            "Hy-MT2 (Tencent): a translation model for 33 languages, built-in llama.cpp."
        }
        _ => "",
    }
}

/// What a free web translator does with the text, and its limits.
fn free_web_note(engine: Engine) -> String {
    let note = if engine == Engine::MyMemory {
        "Sends the balloons' text to MyMemory, which translates about 5,000 characters a day \
             for free."
    } else {
        "Sends the balloons' text to the service the browser's page translation uses. It is \
             unofficial: it can stop working or refuse requests for a while."
    };
    format!(
        "{note} To stay within its limits, only the page you read and the next one are translated."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_translator_is_in_the_list_of_its_way() {
        let t = TranslationSettings::default();
        let mut listed = Vec::new();
        for way in Way::ALL {
            for line in translators(Some(way), &t) {
                let mut chosen = t.clone();
                translation_ways::set_translator(&mut chosen, line.value);
                assert_eq!(Way::of(&chosen), Some(way), "{:?}", line.value);
                listed.push(line.value.1);
            }
        }
        for engine in Engine::ALL {
            assert!(listed.contains(&engine), "{engine:?}");
        }
        assert_eq!(translators(None, &t).len(), Engine::ALL.len());
    }
}
