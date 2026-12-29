//! The three usual ways to translate, one of which suits nearly everybody, in front of the long
//! lists of readers and translators.

use super::settings_models::{ModelList, model_picker};
use super::settings_translation::server_rows;
use crate::analysis::Downloadable;
use crate::lang::tr;
use crate::translate::{Engine, ModelSource, Reader, SetUp, TranslationSettings};
use std::collections::HashMap;

/// An answer to "How to translate?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Here,
    FreeWeb,
    OwnKey,
}

/// The services that read and translate a page in one request.
const SERVICES: [(Reader, &str); 3] = [
    (Reader::Claude, "Claude"),
    (Reader::Gemini, "Gemini"),
    (Reader::OpenAiCompatible, "OpenAI or own server"),
];

impl Way {
    pub(super) const ALL: [Self; 3] = [Self::Here, Self::FreeWeb, Self::OwnKey];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Here => "On this computer",
            Self::FreeWeb => "Free on the internet",
            Self::OwnKey => "With my own key",
        }
    }

    pub(super) fn about(self) -> &'static str {
        match self {
            Self::Here => "Nothing leaves the computer. The models are downloaded once.",
            Self::FreeWeb => {
                "The text of the balloons goes to Google, the pictures stay here. One page ahead at most."
            }
            Self::OwnKey => "The pages go to the service whose key you have. It may cost money.",
        }
    }

    /// `None` is a set-up put together by hand.
    pub(super) fn of(t: &TranslationSettings) -> Option<Self> {
        match (t.reader, t.engine) {
            // OPUS-MT needs another model for each pair of languages, which the details list.
            (Reader::LocalManga, engine) if engine.single_pack().is_some() => Some(Self::Here),
            (Reader::LocalManga, Engine::GoogleWeb) => Some(Self::FreeWeb),
            (Reader::LocalManga, _) => None,
            (_, Engine::SameAsReader) => Some(Self::OwnKey),
            _ => None,
        }
    }

    pub(super) fn set(self, t: &mut TranslationSettings) {
        match self {
            Self::Here | Self::FreeWeb => {
                t.reader = Reader::LocalManga;
                t.reader_model.clear();
                t.engine = if self == Self::Here {
                    Engine::Nllb
                } else {
                    Engine::GoogleWeb
                };
            }
            Self::OwnKey => {
                // The one there is a key for already.
                let reader = if t.keys.claude.is_empty() && !t.keys.gemini.is_empty() {
                    Reader::Gemini
                } else if t.keys.claude.is_empty() && !t.keys.openai.is_empty() {
                    Reader::OpenAiCompatible
                } else {
                    Reader::Claude
                };
                choose_service(t, reader);
            }
        }
        t.engine_model.clear();
    }
}

/// Goes over to another way, `None` being the set-up put together by hand. Models that were
/// chosen for a way are there again when one comes back to it.
pub(super) fn choose(way: Option<Way>, t: &mut TranslationSettings, kept: &mut [Option<SetUp>; 4]) {
    let place = |way: Option<Way>| way.map_or(Way::ALL.len(), |way| way as usize);
    let now = Way::of(t);
    if now == way {
        return;
    }
    kept[place(now)] = Some(SetUp::of(t));
    match (kept[place(way)].clone(), way) {
        (Some(before), _) => before.put(t),
        (None, Some(way)) => way.set(t),
        (None, None) => {}
    }
}

fn choose_service(t: &mut TranslationSettings, reader: Reader) {
    t.reader = reader;
    t.reader_model = reader.default_model().into();
    t.engine = Engine::SameAsReader;
}

/// The models that translating on this computer takes, with those that are there already.
pub(super) fn needed(t: &TranslationSettings) -> Vec<Downloadable> {
    let mut needed = Vec::new();
    if t.reader == Reader::LocalManga {
        needed.push(Downloadable::OfflineReader);
        if t.source_language == "Japanese" {
            needed.push(Downloadable::MangaReader);
        }
    }
    needed.extend(t.engine.single_pack().map(Downloadable::Translator));
    needed
}

/// The service, its key, and a button that tries it.
pub(super) fn draw_own_key(
    ui: &mut egui::Ui,
    t: &mut TranslationSettings,
    lists: &HashMap<ModelSource, ModelList>,
    fetch: &mut Option<ModelSource>,
) {
    let mut reader = t.reader;
    let choices = SERVICES.map(|(reader, name)| (reader, tr(name), String::new()));
    if crate::theme::segments(ui, &mut reader, choices) {
        choose_service(t, reader);
    }
    server_rows(ui, t);
    let Some(source) = t.reader.model_source() else {
        return;
    };
    let list = lists.get(&source);
    if t.reader == Reader::OpenAiCompatible {
        // Every server has models of its own.
        let suggested = t.reader.suggested_models();
        let model = &mut t.reader_model;
        if super::model_choice::row(ui, "Model:", |ui| {
            model_picker(ui, "own_model", model, suggested, list)
        }) {
            *fetch = Some(source);
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let loading = matches!(list, Some(ModelList::Loading));
        let check = ui.add_enabled(!loading, egui::Button::new(tr("Check the key")));
        if check.clicked() {
            *fetch = Some(source);
        }
        match list {
            Some(ModelList::Loading) => {
                ui.spinner();
            }
            Some(ModelList::Ready(_)) => {
                ui.label(format!("✔ {}", tr("The key works")));
            }
            Some(ModelList::Failed(message)) => {
                ui.colored_label(ui.visuals().error_fg_color, tr(message));
            }
            None => {}
        }
    });
}

/// "NLLB-200" and "910 MB, 200 languages" of "NLLB-200 (910 MB, 200 languages)".
pub(super) fn name_and_about(label: &str) -> (&str, &str) {
    label
        .strip_suffix(')')
        .and_then(|label| label.split_once(" ("))
        .unwrap_or((label, ""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_answer_is_known_again() {
        for way in Way::ALL {
            let mut settings = TranslationSettings::default();
            way.set(&mut settings);
            assert_eq!(Way::of(&settings), Some(way));
        }
        assert_eq!(Way::of(&TranslationSettings::default()), Some(Way::Here));
    }

    #[test]
    fn a_set_up_by_hand_is_none_of_them() {
        for (reader, engine) in [
            (Reader::LocalManga, Engine::DeepL),
            (Reader::LocalManga, Engine::OpusMt),
            (Reader::LocalManga, Engine::MicrosoftWeb),
            (Reader::Claude, Engine::DeepL),
        ] {
            let settings = TranslationSettings {
                reader,
                engine,
                ..TranslationSettings::default()
            };
            assert_eq!(Way::of(&settings), None, "{reader:?} {engine:?}");
        }
    }

    #[test]
    fn chosen_models_come_back_with_their_way() {
        let mut kept = Default::default();
        let mut settings = TranslationSettings {
            engine: Engine::DeepL,
            ..TranslationSettings::default()
        };
        let by_hand = settings.clone();
        choose(Some(Way::Here), &mut settings, &mut kept);
        assert_eq!(settings.engine, Engine::Nllb);
        settings.engine = Engine::Lfm2;
        choose(Some(Way::FreeWeb), &mut settings, &mut kept);
        assert_eq!(settings.engine, Engine::GoogleWeb);
        choose(Some(Way::Here), &mut settings, &mut kept);
        assert_eq!(settings.engine, Engine::Lfm2);
        choose(None, &mut settings, &mut kept);
        assert_eq!(settings, by_hand);
    }

    #[test]
    fn the_service_with_a_key_is_taken() {
        let mut settings = TranslationSettings::default();
        settings.keys.gemini = "key".into();
        Way::OwnKey.set(&mut settings);
        assert_eq!(settings.reader, Reader::Gemini);
        assert!(!settings.reader_model.is_empty());
    }

    #[test]
    fn a_comic_in_japanese_needs_the_add_on() {
        let mut settings = TranslationSettings::default();
        assert!(!needed(&settings).contains(&Downloadable::MangaReader));
        settings.source_language = "Japanese".into();
        assert_eq!(needed(&settings).len(), 3);
    }

    #[test]
    fn brackets_go_below_the_name() {
        let label = Engine::Nllb.label();
        let parts = ("Offline: NLLB-200", "910 MB, 200 languages");
        assert_eq!(name_and_about(label), parts);
        assert_eq!(name_and_about("DeepL"), ("DeepL", ""));
    }
}
