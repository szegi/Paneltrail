//! How good and how fast a model is likely to be for what it is about to be used for: the
//! language comics are translated into, or the kind of comic that is open.
//!
//! The times were measured on a desktop computer with 16 threads, for a page with five balloons
//! of an American comic from 1952. The quality is what those translations read like. What was
//! not tried is an estimate and says so.

use crate::lang::tr;
use crate::panels::DetectorKind;
use crate::translate::{self, Engine, Reader};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Good,
    Fair,
    Weak,
    /// Depends on the model or server the reader chooses.
    Varies,
    /// It has no model for these languages.
    Not,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Speed {
    /// Seconds for a page on this computer.
    Here(f32),
    /// As fast as the internet and the service are.
    Service,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rating {
    pub quality: Quality,
    pub speed: Speed,
    /// Or else it is an estimate.
    pub tried: bool,
}

const fn tried(quality: Quality, seconds: f32) -> Rating {
    Rating {
        quality,
        speed: Speed::Here(seconds),
        tried: true,
    }
}

const fn guess(quality: Quality, seconds: f32) -> Rating {
    Rating {
        tried: false,
        ..tried(quality, seconds)
    }
}

const fn service(quality: Quality, tried: bool) -> Rating {
    Rating {
        quality,
        speed: Speed::Service,
        tried,
    }
}

/// How many times slower than where it was measured, by the threads there are.
fn slower() -> f32 {
    const THERE: f32 = 16.0;
    let here = std::thread::available_parallelism().map_or(THERE, |n| n.get() as f32);
    (THERE / here).max(1.0)
}

impl Quality {
    fn label(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Fair => "fair",
            Self::Weak => "weak",
            Self::Varies => "depends on the model",
            Self::Not => "not for these languages",
        }
    }
}

impl Rating {
    /// "good, about 5 s a page", in the reader's language.
    pub fn text(self) -> String {
        let quality = tr(self.quality.label());
        if self.quality == Quality::Not {
            return quality;
        }
        let speed = match self.speed {
            Speed::Service => tr("as fast as your internet"),
            Speed::Here(seconds) => {
                let seconds = seconds * slower();
                if seconds < 1.0 {
                    tr("under 1 s a page")
                } else {
                    tr(format!("about {} s a page", seconds.round()))
                }
            }
        };
        if self.tried {
            format!("{quality}, {speed}")
        } else {
            format!("{quality}, {speed} ({})", tr("estimate"))
        }
    }
}

/// `from` and `to` are the names of languages in the settings; `from` may be left to be found
/// out, and is taken to be English then, or Polish where English is what is wanted.
pub fn of_translator(engine: Engine, from: &str, to: &str) -> Rating {
    use Quality::{Fair, Good, Not, Varies, Weak};
    let to = translate::iso_code(to).unwrap_or("en");
    let usual = if to == "en" { "pl" } else { "en" };
    let from = translate::iso_code(from).unwrap_or(usual);
    let english = to == "en";
    match engine {
        Engine::OpusMt => match Engine::opus_route(from, to) {
            Err(_) => tried(Not, 0.0),
            Ok(models) if models.len() > 1 => guess(Fair, 2.0),
            Ok(_) if from == "pl" && english => tried(Good, 0.6),
            Ok(_) if from == "en" && to == "de" => tried(Fair, 1.1),
            Ok(_) => guess(Fair, 1.1),
        },
        Engine::Nllb if english => tried(Good, 3.0),
        Engine::Nllb => Rating {
            tried: matches!(to, "pl" | "de"),
            ..tried(Fair, 5.0)
        },
        Engine::M2m100 if english => tried(Fair, 2.0),
        Engine::M2m100 => Rating {
            tried: matches!(to, "pl" | "de"),
            ..tried(Weak, 4.0)
        },
        Engine::EuroLlm if english => tried(Good, 3.0),
        Engine::EuroLlm if matches!(to, "pl" | "de") => tried(Good, 4.0),
        Engine::EuroLlm if matches!(to, "ja" | "ko" | "zh" | "tr" | "ru" | "uk") => {
            guess(Fair, 4.0)
        }
        // Not among the languages it learnt.
        Engine::EuroLlm if to == "id" => guess(Weak, 4.0),
        Engine::EuroLlm => guess(Good, 4.0),
        Engine::Gemma3Local if english => tried(Fair, 2.5),
        Engine::Gemma3Local => Rating {
            tried: matches!(to, "pl" | "de"),
            ..tried(Weak, 4.0)
        },
        Engine::HyMt if english => tried(Good, 3.0),
        Engine::HyMt => Rating {
            tried: matches!(to, "pl" | "de"),
            ..tried(Good, 6.0)
        },
        Engine::Lfm2Small => Rating {
            tried: to == "pl",
            ..tried(Weak, 2.0)
        },
        Engine::Lfm2 if matches!(to, "en" | "es" | "de" | "fr" | "ja" | "ko" | "zh") => {
            guess(Fair, 3.0)
        }
        Engine::Lfm2 => guess(Weak, 3.0),
        Engine::SmolLm2Small => guess(Weak, 2.0),
        Engine::SmolLm2 => guess(Weak, 4.0),
        Engine::Phi4Mini => guess(Fair, 10.0),
        Engine::GoogleWeb | Engine::MicrosoftWeb => service(Good, true),
        Engine::MyMemory => service(Fair, true),
        Engine::DeepL | Engine::GoogleCloud | Engine::Claude | Engine::Gemini => {
            service(Good, false)
        }
        Engine::LibreTranslate => service(Fair, false),
        Engine::SameAsReader | Engine::OpenAiCompatible => service(Varies, false),
    }
}

/// What the numbers do not tell of a translator; empty where there is nothing to add.
pub fn note_on_translator(engine: Engine, from: &str, to: &str) -> &'static str {
    match engine {
        Engine::OpusMt if of_translator(engine, from, to).quality == Quality::Not => {
            "It has no model for these two languages. EuroLLM, Hy-MT2 and NLLB-200 can do it."
        }
        Engine::OpusMt => "The fastest here, and very literal: idioms come out word for word.",
        Engine::Nllb => {
            "Dependable in any language. It trips over shouts and slang, and guesses who speaks."
        }
        Engine::M2m100 => "It takes much word for word. Good enough to follow the story.",
        Engine::EuroLlm => "Natural sentences in European languages, a little faster than Hy-MT2.",
        Engine::HyMt => "The most natural of the offline ones that were tried, also with slang.",
        Engine::Gemma3Local => "It sometimes invents words. Better into English than out of it.",
        Engine::Lfm2Small => "For very weak computers. Into Polish it rambles.",
        Engine::Lfm2 => "Polish and Czech are not among the languages it learnt.",
        Engine::SmolLm2Small | Engine::SmolLm2 => {
            "It learnt mostly English, so other languages come out poorly."
        }
        Engine::Phi4Mini => "The largest one, and the slowest without a fast processor.",
        Engine::GoogleWeb | Engine::MicrosoftWeb => {
            "Good for nearly every language. The translator is not downloaded, only the small reader of balloons."
        }
        Engine::MyMemory => "Uneven: some lines were translated by people, others by a machine.",
        Engine::DeepL => "Known for natural European languages.",
        Engine::Claude | Engine::Gemini => {
            "It sees the whole page at once, so jokes and who speaks come out best."
        }
        Engine::GoogleCloud
        | Engine::LibreTranslate
        | Engine::SameAsReader
        | Engine::OpenAiCompatible => "",
    }
}

pub fn of_reader(reader: Reader) -> Rating {
    match reader {
        Reader::LocalManga => tried(Quality::Good, 2.0),
        Reader::Claude | Reader::Gemini => service(Quality::Good, false),
        Reader::OpenAiCompatible => service(Quality::Varies, false),
    }
}

/// How a finder of panels does on manga, or on an American or European comic. For manga it is
/// told from what it was trained on.
pub fn of_finder(kind: DetectorKind, manga: bool) -> Option<Rating> {
    use Quality::{Fair, Good, Weak};
    let (western, on_manga, seconds) = match kind {
        DetectorKind::Heuristic => (Fair, Fair, 0.03),
        DetectorKind::Yolo26Manga => (Fair, Good, 0.13),
        DetectorKind::InkwellYolov8 => (Good, Good, 0.06),
        DetectorKind::Yolo13PanelsBubbles => (Good, Fair, 0.25),
        DetectorKind::RfDetrMedium => (Good, Good, 0.34),
        DetectorKind::RtDetrPanels => (Weak, Fair, 0.45),
        DetectorKind::Yolov8Manga109 => (Weak, Good, 0.25),
        DetectorKind::RfDetrSegLayout => (Good, Good, 4.0),
        DetectorKind::CustomYolo => return None,
    };
    Some(if manga {
        guess(on_manga, seconds)
    } else {
        tried(western, seconds)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_rated_for_the_language_it_is_used_for() {
        let quality = |engine, from, to| of_translator(engine, from, to).quality;
        assert_eq!(quality(Engine::OpusMt, "", "Polish"), Quality::Not);
        assert_eq!(quality(Engine::OpusMt, "Polish", "English"), Quality::Good);
        assert_eq!(quality(Engine::EuroLlm, "", "Polish"), Quality::Good);
        assert_eq!(quality(Engine::Lfm2, "", "Polish"), Quality::Weak);
        assert_eq!(quality(Engine::Lfm2, "", "German"), Quality::Fair);
    }

    #[test]
    fn every_translator_has_a_rating_in_every_language() {
        for engine in Engine::ALL {
            for (to, ..) in translate::LANGUAGES {
                assert!(!of_translator(engine, "", to).text().is_empty());
            }
        }
    }

    #[test]
    fn what_was_not_tried_says_so() {
        assert!(guess(Quality::Fair, 3.0).text().contains("estimate"));
        assert!(!tried(Quality::Fair, 3.0).text().contains("estimate"));
        for kind in DetectorKind::ALL {
            let manga = of_finder(kind, true);
            assert!(manga.is_none_or(|rating| !rating.tried), "{kind:?}");
        }
    }
}
