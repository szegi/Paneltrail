//! Reading aloud: with the mode on, Ctrl+click on a balloon speaks its text. The text comes
//! from reading the page for the translation; a page not read yet is read first.

use super::CbzApp;
use super::model_choice::{Line, choose, row};
use super::settings_notes::{choice, switch, with_note};
use crate::analysis::Downloadable;
use crate::lang::tr;
use crate::speech::{self, Speaker, Text};
use crate::translate;

#[derive(Default)]
pub(super) struct ReadAloud {
    pub(super) speaker: Speaker,
    /// A page clicked before its text was there, and where on it (0 to 1).
    pub(super) waiting: Option<(usize, (f32, f32))>,
    /// The language of the last text sent to be spoken.
    pub(super) language: Option<&'static str>,
}

/// A line to try a voice with, in its language.
fn sample(language: &str) -> Option<&'static str> {
    Some(match language {
        "pl" => "Szybko, zanim nas zobaczą! Ten park jest naprawdę ogromny.",
        "en" => "Quick, before they see us! This park is really huge.",
        "de" => "Schnell, bevor sie uns sehen! Dieser Park ist wirklich riesig.",
        "es" => "¡Rápido, antes de que nos vean! Este parque es enorme.",
        "fr" => "Vite, avant qu'ils nous voient ! Ce parc est vraiment immense.",
        "it" => "Presto, prima che ci vedano! Questo parco è davvero enorme.",
        "pt" => "Rápido, antes que nos vejam! Este parque é mesmo enorme.",
        "nl" => "Snel, voordat ze ons zien! Dit park is echt enorm.",
        "cs" => "Rychle, než nás uvidí! Ten park je opravdu obrovský.",
        "sk" => "Rýchlo, kým nás uvidia! Ten park je naozaj obrovský.",
        "uk" => "Швидко, поки нас не побачили! Цей парк справді величезний.",
        "ru" => "Быстрее, пока нас не увидели! Этот парк действительно огромный.",
        "tr" => "Çabuk, bizi görmeden önce! Bu park gerçekten çok büyük.",
        "sv" => "Snabbt, innan de ser oss! Den här parken är verkligen enorm.",
        "da" => "Hurtigt, før de ser os! Denne park er virkelig enorm.",
        "fi" => "Nopeasti, ennen kuin he näkevät meidät! Tämä puisto on todella valtava.",
        "hu" => "Gyorsan, mielőtt meglátnak minket! Ez a park tényleg hatalmas.",
        "ro" => "Repede, înainte să ne vadă! Parcul acesta este uriaș.",
        "hr" => "Brzo, prije nego što nas vide! Ovaj park je stvarno ogroman.",
        "id" => "Cepat, sebelum mereka melihat kita! Taman ini sangat besar.",
        _ => return None,
    })
}

impl CbzApp {
    /// Whether this click is one to read a balloon aloud; then nothing else uses it.
    pub(super) fn read_aloud_clicked(&self, ui: &egui::Ui, response: &egui::Response) -> bool {
        self.settings.speech.on
            && !self.pick.is_on()
            && response.clicked()
            && ui.input(|i| i.modifiers.command)
    }

    pub(super) fn toggle_read_aloud(&mut self) {
        self.settings.speech.on = !self.settings.speech.on;
        if !self.settings.speech.on {
            self.speech.speaker.stop();
            self.speech.waiting = None;
        }
    }

    /// Speaks the balloon clicked on, now or once its page has been read.
    pub(super) fn read_aloud(
        &mut self,
        ctx: &egui::Context,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        clicked: bool,
    ) {
        if !self.settings.speech.on {
            return;
        }
        if clicked && let Some(pos) = response.interact_pointer_pos() {
            self.speech.waiting = None;
            self.speech.speaker.stop();
            let page = drawn.iter().find(|(_, rect)| rect.contains(pos));
            if let Some(&(page, rect)) = page {
                let at = (
                    (pos.x - rect.left()) / rect.width(),
                    (pos.y - rect.top()) / rect.height(),
                );
                self.speech.waiting = Some((page, at));
                let key = (page, self.settings.translation.fingerprint());
                let known = self.comic.analysis.translations.contains_key(&key)
                    || self.comic.analysis.translated.contains(&key)
                    || self.comic.analysis.translating.contains(&key);
                if !known {
                    self.start_translation(page, false);
                }
            }
        }
        let Some((page, (x, y))) = self.speech.waiting else {
            return;
        };
        let key = (page, self.settings.translation.fingerprint());
        let found = match self.comic.analysis.translations.get(&key) {
            None => {
                // Still being read, or read before the program was started.
                self.load_translation(page);
                return;
            }
            Some(Err(message)) => Err(message.clone()),
            Some(Ok(text)) => Ok(text
                .bubbles
                .iter()
                .filter(|b| b.rect.contains_point(x, y))
                // The smallest of nested ones.
                .min_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
                .cloned()),
        };
        self.speech.waiting = None;
        match found {
            Err(message) => self.speech.speaker.fail(message),
            Ok(None) => {} // Not on a balloon: only stops the speech.
            Ok(Some(bubble)) => {
                let settings = &self.settings.speech;
                let translated = match settings.text {
                    Text::AsShown => self.overlays.translation,
                    Text::Translation => true,
                    Text::Original => false,
                };
                let target = translate::iso_code(&self.settings.translation.target_language);
                let (text, language) = if translated && !bubble.translation.trim().is_empty() {
                    let language = speech::language_of(&bubble.translation, target);
                    (bubble.translation, language)
                } else {
                    let source = translate::iso_code(&self.settings.translation.source_language);
                    let language = speech::language_of(&bubble.original, source);
                    (bubble.original, language)
                };
                self.say_aloud(ctx, &text, language);
            }
        }
    }

    pub(super) fn draw_read_aloud_settings(&mut self, ui: &mut egui::Ui) {
        let was_on = self.settings.speech.on;
        switch(
            ui,
            &mut self.settings.speech.on,
            &format!(
                "Ctrl+click a balloon to hear it ({})",
                crate::hotkeys::primary_label(crate::hotkeys::Action::ToggleReadAloud)
            ),
            "The text comes from translating the page, so the reader of balloons and the \
             translator have to work. Ctrl+click beside the balloons, or Esc, stops the voice.",
        );
        if was_on && !self.settings.speech.on {
            self.settings.speech.on = true;
            self.toggle_read_aloud();
        }
        let settings = &mut self.settings.speech;
        let lines = speech::Voice::ALL.map(|voice| {
            let line = Line::new(voice, voice.label()).note(about_voice(voice));
            match voice.packs().as_slice() {
                [pack] => line.is_here(Downloadable::Voice(*pack)),
                _ => line,
            }
        });
        with_note(ui, about_voice(settings.voice), |ui| {
            row(ui, "Voice", |ui| {
                choose(ui, "voice", &mut settings.voice, lines.into())
            });
        });
        let voice = settings.voice;
        self.draw_voice_downloads(ui, voice);
        let settings = &mut self.settings.speech;
        if voice == speech::Voice::Supertonic {
            let speakers = speech::SUPERTONIC_SPEAKERS.map(|speaker| {
                let woman = speaker.starts_with('F');
                let name = if woman { "woman" } else { "man" };
                Line::new(speaker.to_string(), &format!("{speaker} ({name})"))
            });
            row(ui, "Speaker", |ui| {
                choose(ui, "speaker", &mut settings.speaker, speakers.into())
            });
        }
        if voice != speech::Voice::Mms {
            ui.add(
                egui::Slider::new(&mut settings.speed, 0.5..=2.0)
                    .fixed_decimals(2)
                    .suffix("x")
                    .text(tr("Pace")),
            );
        }
        let texts = Text::ALL.map(|text| (text, text.label()));
        choice(ui, "What to read", &mut settings.text, texts);
        let target = translate::iso_code(&self.settings.translation.target_language);
        let installed = voice.packs().into_iter().filter(|p| p.is_installed());
        let language = match voice {
            speech::Voice::System => target.or(Some("en")),
            _ => target
                .filter(|t| voice.pack_for(t).is_some_and(speech::Pack::is_installed))
                .or_else(|| installed.map(speech::Pack::language).next()),
        };
        let language = language.map(|l| {
            if l.is_empty() {
                target.unwrap_or("en")
            } else {
                l
            }
        });
        let sample = language.and_then(|l| Some((l, sample(l)?)));
        if let Some((language, sample)) = sample
            && ui.button(tr("Try the voice")).clicked()
        {
            self.say_aloud(ui.ctx(), sample, language);
        }
        self.draw_read_by(ui);
    }

    /// Download buttons for the files of a voice: one, or one for each language.
    fn draw_voice_downloads(&mut self, ui: &mut egui::Ui, voice: speech::Voice) {
        let packs = voice.packs();
        match packs.as_slice() {
            [] => {}
            [pack] => {
                if !pack.is_installed() {
                    self.draw_download_button(ui, Downloadable::Voice(*pack));
                }
            }
            _ => {
                let t = &self.settings.translation;
                let wanted: Vec<_> = [&t.target_language, &t.source_language]
                    .into_iter()
                    .filter_map(|language| voice.pack_for(translate::iso_code(language)?))
                    .map(Downloadable::Voice)
                    .collect();
                let packs = packs
                    .iter()
                    .map(|pack| {
                        let name = tr(speech::language_name(pack.language()));
                        (name, Downloadable::Voice(*pack))
                    })
                    .collect();
                self.draw_pack_choice(ui, "voice_languages", "Languages:", packs, &wanted);
            }
        }
    }

    /// Speaks, and remembers the language for a download button if the voice lacks it.
    fn say_aloud(&mut self, ctx: &egui::Context, text: &str, language: &'static str) {
        self.speech.language = Some(language);
        self.speech
            .speaker
            .say(ctx, text, language, &self.settings.speech);
    }
}

/// What a voice is, its licence and what it needs.
fn about_voice(voice: speech::Voice) -> &'static str {
    match voice {
        speech::Voice::System => {
            "The voices installed on this computer. On Windows a language without a voice \
         can be added in Settings > Time & language > Speech."
        }
        speech::Voice::Supertonic => {
            "Supertonic 3 (Supertone, OpenRAIL-M licence): natural voices in 31 languages; \
         about a second for a balloon on a usual processor."
        }
        speech::Voice::Coqui => {
            "Coqui VITS (BSD licence): one small model for each language; download the \
         languages you read. Quick on any processor."
        }
        speech::Voice::Mms => {
            "MMS-TTS (Meta, non-commercial licence): one model for each language; download \
         the languages you read. Its pace cannot be changed."
        }
    }
}
