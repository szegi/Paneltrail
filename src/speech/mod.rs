//! Reading balloons aloud: the voice of the system, or a downloaded model (Supertonic 3 for
//! 31 languages, Coqui VITS and MMS-TTS with a model for each language) run with ONNX. One worker thread makes the sound, so the
//! page never waits for it; a newer request replaces one still being prepared.

#[cfg(feature = "onnx")]
mod coqui;
#[cfg(feature = "onnx")]
mod mms;
mod play;
#[cfg(feature = "onnx")]
mod supertonic;
mod system;
mod wav;

use crate::models::{self, ModelPack};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What makes the voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Voice {
    /// The speech of the operating system: nothing to download, its own voices.
    System,
    /// Supertonic 3 (Supertone, OpenRAIL-M): 31 languages, ten voices.
    Supertonic,
    /// MMS-TTS (Meta, CC-BY-NC-4.0): a model for each language.
    #[serde(alias = "MmsPolish")]
    Mms,
    /// Coqui VITS (BSD-3-Clause): a model for each language.
    Coqui,
}

impl Voice {
    pub const ALL: [Self; 4] = [Self::System, Self::Supertonic, Self::Coqui, Self::Mms];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Voice of the system (nothing to download)",
            Self::Supertonic => "Supertonic 3 (400 MB, 31 languages)",
            Self::Coqui => "Coqui VITS (71 MB per language, 20 languages)",
            Self::Mms => "MMS-TTS (115 MB per language, 16 languages)",
        }
    }

    /// Its downloads: one, or one for each language.
    pub fn packs(self) -> Vec<Pack> {
        match self {
            Self::System => Vec::new(),
            Self::Supertonic => vec![Pack::Supertonic],
            Self::Mms => (0..models::MMS_TTS.len() as u8).map(Pack::Mms).collect(),
            Self::Coqui => (0..models::COQUI_VITS.len() as u8)
                .map(Pack::Coqui)
                .collect(),
        }
    }

    /// The download that speaks `language`, if there is one.
    pub fn pack_for(self, language: &str) -> Option<Pack> {
        self.packs().into_iter().find(|p| p.speaks(language))
    }
}

/// One download of a voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pack {
    Supertonic,
    /// Index into `models::MMS_TTS`.
    Mms(u8),
    /// Index into `models::COQUI_VITS`.
    Coqui(u8),
}

impl Pack {
    pub fn files(self) -> Vec<ModelPack> {
        match self {
            Self::Supertonic => models::SUPERTONIC.to_vec(),
            Self::Mms(i) => models::MMS_TTS[i as usize].1.to_vec(),
            Self::Coqui(i) => models::COQUI_VITS[i as usize].1.to_vec(),
        }
    }

    pub fn is_installed(self) -> bool {
        self.files().iter().all(ModelPack::is_installed)
    }

    /// The language of a one-language model; empty for Supertonic.
    pub fn language(self) -> &'static str {
        match self {
            Self::Supertonic => "",
            Self::Mms(i) => models::MMS_TTS[i as usize].0,
            Self::Coqui(i) => models::COQUI_VITS[i as usize].0,
        }
    }

    fn speaks(self, language: &str) -> bool {
        match self {
            Self::Supertonic => SUPERTONIC_LANGUAGES.contains(&language),
            _ => self.language() == language,
        }
    }

    pub fn voice(self) -> Voice {
        match self {
            Self::Supertonic => Voice::Supertonic,
            Self::Mms(_) => Voice::Mms,
            Self::Coqui(_) => Voice::Coqui,
        }
    }

    /// "Coqui VITS Polish", for lists of models.
    pub fn label(self) -> String {
        match self {
            Self::Supertonic => "Supertonic 3".into(),
            Self::Mms(_) => format!("MMS-TTS {}", language_name(self.language())),
            Self::Coqui(_) => format!("Coqui VITS {}", language_name(self.language())),
        }
    }
}

pub const SUPERTONIC_LANGUAGES: &[&str] = &[
    "en", "ko", "ja", "ar", "bg", "cs", "da", "de", "el", "es", "et", "fi", "fr", "hi", "hr", "hu",
    "id", "it", "lt", "lv", "nl", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "tr", "uk", "vi",
];

/// The ten speakers of Supertonic.
pub const SUPERTONIC_SPEAKERS: [&str; 10] =
    ["F1", "F2", "F3", "F4", "F5", "M1", "M2", "M3", "M4", "M5"];

/// Which text of a balloon is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Text {
    /// The translation while it is shown, the original otherwise.
    AsShown,
    Original,
    Translation,
}

impl Text {
    pub const ALL: [Self; 3] = [Self::AsShown, Self::Original, Self::Translation];

    pub fn label(self) -> &'static str {
        match self {
            Self::AsShown => "What is on the page (translation when it is shown)",
            Self::Original => "The original text",
            Self::Translation => "The translation",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechSettings {
    /// Ctrl+click on a balloon reads it aloud.
    pub on: bool,
    pub voice: Voice,
    /// One of `SUPERTONIC_SPEAKERS`.
    pub speaker: String,
    /// 1 is the model's own pace.
    pub speed: f32,
    pub text: Text,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            on: false,
            voice: Voice::System,
            speaker: "F1".into(),
            speed: 1.0,
            text: Text::AsShown,
        }
    }
}

/// What the reader hears now.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Quiet,
    /// The model is working on the sound.
    Preparing,
    /// Playing; until about then.
    Speaking(Instant),
    Failed(String),
}

enum Job {
    Say {
        text: String,
        language: &'static str,
        settings: SpeechSettings,
    },
    Stop,
}

/// Hands balloons to the worker that speaks them.
pub struct Speaker {
    jobs: Option<Sender<Job>>,
    state: Arc<Mutex<State>>,
    repaint: Option<egui::Context>,
}

impl Default for Speaker {
    fn default() -> Self {
        Self {
            jobs: None,
            state: Arc::new(Mutex::new(State::Quiet)),
            repaint: None,
        }
    }
}

impl Speaker {
    /// Reads `text`, in the language with the ISO 639-1 code `language`, instead of anything
    /// read before.
    pub fn say(
        &mut self,
        ctx: &egui::Context,
        text: &str,
        language: &'static str,
        settings: &SpeechSettings,
    ) {
        self.repaint = Some(ctx.clone());
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return;
        }
        self.set(State::Preparing);
        self.send(Job::Say {
            text,
            language,
            settings: settings.clone(),
        });
    }

    pub fn stop(&mut self) {
        if self.jobs.is_some() {
            self.send(Job::Stop);
        }
        self.set(State::Quiet);
    }

    pub fn state(&self) -> State {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match state {
            State::Speaking(until) if Instant::now() > until => State::Quiet,
            other => other,
        }
    }

    pub fn is_speaking(&self) -> bool {
        matches!(self.state(), State::Preparing | State::Speaking(_))
    }

    /// Shows an error without speaking.
    pub fn fail(&mut self, message: String) {
        self.set(State::Failed(message));
    }

    pub fn forget_error(&mut self) {
        if matches!(self.state(), State::Failed(_)) {
            self.set(State::Quiet);
        }
    }

    fn set(&self, state: State) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = state;
    }

    fn send(&mut self, job: Job) {
        let jobs = self.jobs.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let state = self.state.clone();
            let ctx = self.repaint.clone();
            std::thread::Builder::new()
                .name("speech".into())
                .spawn(move || work(rx, state, ctx))
                .expect("cannot start the speech thread");
            tx
        });
        if let Err(mpsc::SendError(job)) = jobs.send(job) {
            // The worker died (a model may have panicked): start a new one.
            self.jobs = None;
            self.send(job);
        }
    }
}

/// The worker: models stay loaded between balloons, one of each kind at most.
fn work(jobs: Receiver<Job>, state: Arc<Mutex<State>>, ctx: Option<egui::Context>) {
    let set = |s: State| {
        *state.lock().unwrap_or_else(|e| e.into_inner()) = s;
        if let Some(ctx) = &ctx {
            ctx.request_repaint();
        }
    };
    let mut voices = Voices::default();
    let mut next = None;
    loop {
        let job = match next.take() {
            Some(job) => job,
            None => match jobs.recv() {
                Ok(job) => job,
                Err(_) => break,
            },
        };
        // Only the latest request counts.
        let job = jobs.try_iter().last().unwrap_or(job);
        match job {
            Job::Stop => {
                play::stop();
                system::stop(&mut voices.system);
            }
            Job::Say {
                text,
                language,
                settings,
            } => {
                play::stop();
                system::stop(&mut voices.system);
                let result = voices.speak(&text, language, &settings);
                // Something newer came while the sound was being made: that one instead.
                if let Some(newer) = jobs.try_iter().last() {
                    next = Some(newer);
                    continue;
                }
                match result {
                    Ok(Sound::Played(length)) => set(State::Speaking(Instant::now() + length)),
                    Ok(Sound::Wave(samples, rate)) => {
                        let length = Duration::from_secs_f32(samples.len() as f32 / rate as f32);
                        match play::start(&wav::encode(&samples, rate)) {
                            Ok(()) => set(State::Speaking(Instant::now() + length)),
                            Err(e) => set(State::Failed(e)),
                        }
                    }
                    Err(e) => set(State::Failed(e)),
                }
            }
        }
    }
    play::stop();
}

enum Sound {
    /// Mono samples between -1 and 1, at a rate.
    Wave(Vec<f32>, u32),
    /// The system speaks it by itself, for about this long.
    Played(Duration),
}

#[derive(Default)]
struct Voices {
    system: system::System,
}

/// The downloaded voices in memory, outside the worker, so that deleting their files can let
/// go of them first (Windows does not delete a file that is open).
#[cfg(feature = "onnx")]
#[derive(Default)]
struct Loaded {
    supertonic: Option<supertonic::Model>,
    mms: Option<(Pack, mms::Model)>,
    coqui: Option<(Pack, coqui::Model)>,
}

#[cfg(feature = "onnx")]
static LOADED: Mutex<Loaded> = Mutex::new(Loaded {
    supertonic: None,
    mms: None,
    coqui: None,
});

/// Lets go of the voice a model file belongs to, which could not be deleted otherwise.
pub fn unload(path: &std::path::Path) {
    #[cfg(feature = "onnx")]
    {
        let of = |pack: Pack| pack.files().iter().any(|f| f.path() == path);
        let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        if of(Pack::Supertonic) {
            loaded.supertonic = None;
        }
        if loaded.mms.as_ref().is_some_and(|(pack, _)| of(*pack)) {
            loaded.mms = None;
        }
        if loaded.coqui.as_ref().is_some_and(|(pack, _)| of(*pack)) {
            loaded.coqui = None;
        }
    }
    #[cfg(not(feature = "onnx"))]
    let _ = path;
}

impl Voices {
    fn speak(
        &mut self,
        text: &str,
        language: &str,
        settings: &SpeechSettings,
    ) -> Result<Sound, String> {
        let voice = settings.voice;
        let pack = match voice {
            Voice::System => None,
            _ => Some(voice.pack_for(language).ok_or_else(|| {
                format!(
                    "{} cannot speak {}; choose another voice in Settings > Translation and voice.",
                    short_name(voice),
                    language_name(language)
                )
            })?),
        };
        if let Some(pack) = pack.filter(|p| !p.is_installed()) {
            return Err(format!(
                "{} is not downloaded yet; download it in Settings > Translation and voice.",
                pack.label()
            ));
        }
        let text = crate::translate::offline::sentence_case(text);
        match pack {
            None => self
                .system
                .speak(&text, language, settings.speed)
                .map(Sound::Played),
            #[cfg(feature = "onnx")]
            Some(Pack::Supertonic) => {
                let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
                let model = match &mut loaded.supertonic {
                    Some(model) => model,
                    slot => slot.insert(supertonic::Model::open(&models::SUPERTONIC)?),
                };
                let samples = model.speak(&text, language, &settings.speaker, settings.speed)?;
                Ok(Sound::Wave(samples, model.sample_rate()))
            }
            #[cfg(feature = "onnx")]
            Some(pack @ Pack::Mms(_)) => {
                let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
                // One language in memory at a time.
                if loaded.mms.as_ref().is_none_or(|(p, _)| *p != pack) {
                    loaded.mms = None;
                    loaded.mms = Some((pack, mms::Model::open(&pack.files())?));
                }
                let (_, model) = loaded.mms.as_mut().expect("just loaded");
                let samples = model.speak(&text)?;
                Ok(Sound::Wave(samples, mms::SAMPLE_RATE))
            }
            #[cfg(feature = "onnx")]
            Some(pack @ Pack::Coqui(_)) => {
                let mut loaded = LOADED.lock().unwrap_or_else(|e| e.into_inner());
                if loaded.coqui.as_ref().is_none_or(|(p, _)| *p != pack) {
                    loaded.coqui = None;
                    loaded.coqui = Some((pack, coqui::Model::open(&pack.files())?));
                }
                let (_, model) = loaded.coqui.as_mut().expect("just loaded");
                let samples = model.speak(&text, settings.speed)?;
                Ok(Sound::Wave(samples, model.sample_rate()))
            }
            #[cfg(not(feature = "onnx"))]
            Some(_) => {
                Err("The downloaded voices need Paneltrail built with the `onnx` feature.".into())
            }
        }
    }
}

pub fn short_name(voice: Voice) -> &'static str {
    match voice {
        Voice::System => "The voice of the system",
        Voice::Supertonic => "Supertonic 3",
        Voice::Mms => "MMS-TTS",
        Voice::Coqui => "Coqui VITS",
    }
}

pub fn language_name(code: &str) -> String {
    if let Some((name, _, _)) = crate::translate::LANGUAGES
        .iter()
        .find(|(_, _, c)| *c == code)
    {
        return name.to_string();
    }
    let name = match code {
        "bg" => "Bulgarian",
        "da" => "Danish",
        "el" => "Greek",
        "et" => "Estonian",
        "fi" => "Finnish",
        "hi" => "Hindi",
        "hr" => "Croatian",
        "hu" => "Hungarian",
        "lt" => "Lithuanian",
        "lv" => "Latvian",
        "ro" => "Romanian",
        "sk" => "Slovak",
        "sl" => "Slovenian",
        "sv" => "Swedish",
        "th" => "Thai",
        "vi" => "Vietnamese",
        other => other,
    };
    name.to_string()
}

/// The language of a text to read: `chosen` when there is one, else guessed from the text.
pub fn language_of(text: &str, chosen: Option<&'static str>) -> &'static str {
    chosen
        .or_else(|| crate::translate::offline::guess_language(text))
        .unwrap_or("en")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_for_every_voice_file() {
        for voice in Voice::ALL {
            for pack in voice.packs() {
                for file in pack.files() {
                    assert_eq!(file.sha256().len(), 64, "{}", file.local_name);
                }
            }
        }
    }

    #[test]
    fn each_language_has_its_model() {
        assert_eq!(Voice::Coqui.pack_for("pl").map(Pack::language), Some("pl"));
        assert_eq!(Voice::Mms.pack_for("en").map(Pack::language), Some("en"));
        assert_eq!(Voice::Supertonic.pack_for("pl"), Some(Pack::Supertonic));
        assert_eq!(Voice::Coqui.pack_for("ja"), None);
        let settings = SpeechSettings {
            voice: Voice::Coqui,
            ..SpeechSettings::default()
        };
        let error = Voices::default().speak("こんにちは", "ja", &settings).err();
        assert!(error.is_some_and(|e| e.contains("cannot speak")));
    }

    #[test]
    fn old_settings_keep_the_polish_mms() {
        let old: SpeechSettings = serde_json::from_str(r#"{"voice":"MmsPolish"}"#).unwrap();
        assert_eq!(old.voice, Voice::Mms);
    }

    /// `PANELTRAIL_MODELS_DIR=... cargo test voices_speak -- --ignored --nocapture`
    /// writes one WAV per voice into the temporary folder, to listen to.
    #[test]
    #[ignore]
    fn voices_speak() {
        let lines = [
            (
                "pl",
                "Nie wierzę! Ten park jest naprawdę ogromny. Szybko, zanim nas zobaczą!",
            ),
            (
                "en",
                "I can't believe it! This park is huge. Quick, before they see us!",
            ),
            (
                "de",
                "Ich glaube es nicht! Dieser Park ist riesig. Schnell, bevor sie uns sehen!",
            ),
        ];
        let mut voices = Voices::default();
        for voice in [Voice::Supertonic, Voice::Mms, Voice::Coqui] {
            for (language, text) in lines {
                let settings = SpeechSettings {
                    voice,
                    ..SpeechSettings::default()
                };
                let started = Instant::now();
                match voices.speak(text, language, &settings) {
                    Ok(Sound::Wave(samples, rate)) => {
                        let path = std::env::temp_dir()
                            .join(format!("paneltrail-{voice:?}-{language}.wav"));
                        std::fs::write(&path, wav::encode(&samples, rate)).unwrap();
                        let peak = samples.iter().fold(0f32, |a, s| a.max(s.abs()));
                        println!(
                            "{voice:?} {language}: {:.1} s of sound in {:?}, peak {peak:.2}, {}",
                            samples.len() as f32 / rate as f32,
                            started.elapsed(),
                            path.display()
                        );
                    }
                    Ok(Sound::Played(_)) => unreachable!(),
                    Err(e) => println!("{voice:?} {language}: {e}"),
                }
            }
        }
    }
}
