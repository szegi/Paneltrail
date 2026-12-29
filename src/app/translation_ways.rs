//! The three usual ways to translate, one of which suits nearly everybody, in front of the long
//! lists of readers and translators.

use crate::analysis::Downloadable;
use crate::translate::offline::OfflinePack;
use crate::translate::{self, ApiKeys, Engine, Kind, Reader, SetUp, TranslationSettings};

/// An answer to "How to translate?".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Here,
    FreeWeb,
    OwnKey,
}

impl Way {
    pub(super) const ALL: [Self; 3] = [Self::Here, Self::FreeWeb, Self::OwnKey];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Here => "On this computer",
            Self::FreeWeb => "Free on the internet",
            Self::OwnKey => "With my own key",
        }
    }

    /// Where the pages and their text go, with the translator that is chosen if it is of this way.
    pub(super) fn about(self, t: &TranslationSettings) -> &'static str {
        match self {
            Self::Here => "Nothing leaves the computer. The models are downloaded once.",
            Self::FreeWeb => match t.engine {
                Engine::MicrosoftWeb => {
                    "The text of the balloons goes to Microsoft, the pictures stay here. One page ahead at most."
                }
                Engine::MyMemory => {
                    "The text of the balloons goes to MyMemory, the pictures stay here. One page ahead at most."
                }
                _ => {
                    "The text of the balloons goes to Google, the pictures stay here. One page ahead at most."
                }
            },
            Self::OwnKey if t.reader == Reader::LocalManga && t.engine.kind() == Kind::WithKey => {
                "The text of the balloons goes to the service or server you chose, the pictures stay here. It may cost money."
            }
            Self::OwnKey => "The pages go to the service whose key you have. It may cost money.",
        }
    }

    /// `None` is a set-up put together by hand.
    pub(super) fn of(t: &TranslationSettings) -> Option<Self> {
        match (t.reader, t.engine.kind()) {
            (Reader::LocalManga, Kind::Offline) => Some(Self::Here),
            (Reader::LocalManga, Kind::FreeWeb) => Some(Self::FreeWeb),
            (Reader::LocalManga, Kind::WithKey) | (_, Kind::SameAsReader) => Some(Self::OwnKey),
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

/// Whether there is a set-up put together by hand, now or to go back to.
pub(super) fn has_own(t: &TranslationSettings, kept: &[Option<SetUp>; 4]) -> bool {
    let is_own = |set_up: &SetUp| {
        let mut before = t.clone();
        set_up.clone().put(&mut before);
        Way::of(&before).is_none()
    };
    Way::of(t).is_none() || kept[Way::ALL.len()].as_ref().is_some_and(is_own)
}

/// Another translator, with the reader it works with.
pub(super) fn set_translator(t: &mut TranslationSettings, (reader, engine): (Reader, Engine)) {
    if t.reader != reader {
        t.reader = reader;
        t.reader_model = reader.default_model().into();
    }
    t.engine = engine;
    t.engine_model = engine.default_model().into();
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
    if t.engine == Engine::OpusMt {
        needed.extend(opus_packs(t).into_iter().map(Downloadable::Translator));
    }
    needed
}

/// The language pairs of OPUS-MT that lead from the comic's language to the reader's. A comic
/// whose language is not known is taken to be English, or Polish where English is wanted.
pub(super) fn opus_packs(t: &TranslationSettings) -> Vec<OfflinePack> {
    let to = translate::iso_code(&t.target_language).unwrap_or("en");
    let usual = if to == "en" { "pl" } else { "en" };
    let from = translate::iso_code(&t.source_language).unwrap_or(usual);
    Engine::opus_route(from, to).unwrap_or_default()
}

/// Whether the service that is chosen wants a key and has none. A server of one's own may need
/// none.
pub(super) fn is_keyless(t: &TranslationSettings) -> bool {
    let missing = |key: &str, env: &str| ApiKeys::resolve(key, env).is_empty();
    let uses = |reader, engine| {
        t.engine == engine || (t.engine == Engine::SameAsReader && t.reader == reader)
    };
    uses(Reader::Claude, Engine::Claude) && missing(&t.keys.claude, "ANTHROPIC_API_KEY")
        || uses(Reader::Gemini, Engine::Gemini) && missing(&t.keys.gemini, "GEMINI_API_KEY")
        || t.engine == Engine::DeepL && missing(&t.keys.deepl, "DEEPL_API_KEY")
        || t.engine == Engine::GoogleCloud && missing(&t.keys.google, "GOOGLE_TRANSLATE_API_KEY")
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

    fn with(reader: Reader, engine: Engine) -> TranslationSettings {
        TranslationSettings {
            reader,
            engine,
            ..TranslationSettings::default()
        }
    }

    #[test]
    fn every_translator_belongs_to_a_way() {
        for (engine, way) in [
            (Engine::OpusMt, Way::Here),
            (Engine::Phi4Mini, Way::Here),
            (Engine::MicrosoftWeb, Way::FreeWeb),
            (Engine::DeepL, Way::OwnKey),
            (Engine::Claude, Way::OwnKey),
        ] {
            assert_eq!(Way::of(&with(Reader::LocalManga, engine)), Some(way));
        }
    }

    #[test]
    fn a_service_that_reads_for_another_translator_is_a_set_up_by_hand() {
        let kept = Default::default();
        for engine in [Engine::DeepL, Engine::Nllb, Engine::GoogleWeb] {
            let settings = with(Reader::Claude, engine);
            assert_eq!(Way::of(&settings), None, "{engine:?}");
            assert!(has_own(&settings, &kept));
        }
        // One that was kept as such by an earlier version is of a way now.
        let mut kept: [Option<SetUp>; 4] = Default::default();
        kept[3] = Some(SetUp::of(&with(Reader::LocalManga, Engine::DeepL)));
        assert!(!has_own(&TranslationSettings::default(), &kept));
        kept[3] = Some(SetUp::of(&with(Reader::Gemini, Engine::DeepL)));
        assert!(has_own(&TranslationSettings::default(), &kept));
    }

    #[test]
    fn opus_needs_the_pairs_on_its_way() {
        let mut settings = with(Reader::LocalManga, Engine::OpusMt);
        settings.source_language = "Polish".into();
        settings.target_language = "German".into();
        assert_eq!(needed(&settings).len(), 3);
        settings.target_language = "English".into();
        assert_eq!(needed(&settings).len(), 2);
    }

    #[test]
    fn chosen_models_come_back_with_their_way() {
        let mut kept = Default::default();
        let mut settings = with(Reader::Claude, Engine::DeepL);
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
