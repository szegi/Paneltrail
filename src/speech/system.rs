//! The voices of the operating system: SAPI on Windows, `say` on a Mac and Speech Dispatcher
//! (`spd-say`) on Linux. Nothing to download, but each computer has its own voices.

use std::time::Duration;

/// How long speech of `text` takes, about: the system does not say.
fn about(text: &str, speed: f32) -> Duration {
    let chars = text.chars().count() as f32;
    Duration::from_secs_f32((0.5 + chars / 14.0) / speed.max(0.3))
}

#[cfg(windows)]
mod imp {
    use super::about;
    use std::time::Duration;
    use windows::Win32::Media::Speech::{
        IEnumSpObjectTokens, ISpObjectToken, ISpObjectTokenCategory, ISpVoice, SPCAT_VOICES,
        SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SpObjectTokenCategory, SpVoice,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::core::{HSTRING, PCWSTR};

    #[derive(Default)]
    pub struct System {
        voice: Option<ISpVoice>,
        /// The language whose voice is set.
        language: Option<String>,
    }

    /// Windows language numbers (in hexadecimal, as SAPI wants them), any of which will do.
    fn language_ids(code: &str) -> Option<&'static str> {
        Some(match code {
            "pl" => "415",
            "en" => "409;809;C09;1009",
            "de" => "407;C07;807",
            "fr" => "40C;C0C;80C;100C",
            "es" => "C0A;80A;40A",
            "it" => "410",
            "pt" => "416;816",
            "nl" => "413;813",
            "cs" => "405",
            "sk" => "41B",
            "uk" => "422",
            "ru" => "419",
            "ja" => "411",
            "ko" => "412",
            "zh" => "804;404;C04",
            "sv" => "41D",
            "da" => "406",
            "nb" | "no" => "414",
            "fi" => "40B",
            "tr" => "41F",
            "ar" => "401",
            "hu" => "40E",
            "ro" => "418",
            "el" => "408",
            "bg" => "402",
            "hr" => "41A",
            "sl" => "424",
            "he" => "40D",
            "hi" => "439",
            "id" => "421",
            "vi" => "42A",
            "th" => "41E",
            "ca" => "403",
            _ => return None,
        })
    }

    pub(super) fn voice_for(code: &str) -> windows::core::Result<Option<ISpObjectToken>> {
        let Some(ids) = language_ids(code) else {
            return Ok(None);
        };
        // SAFETY: plain COM calls on objects this thread made.
        unsafe {
            let category: ISpObjectTokenCategory =
                CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL)?;
            category.SetId(SPCAT_VOICES, false)?;
            // One number at a time: several in one question must all match.
            for id in ids.split(';') {
                let wanted = HSTRING::from(format!("Language={id}"));
                let tokens: IEnumSpObjectTokens = category.EnumTokens(&wanted, PCWSTR::null())?;
                let mut found = None;
                tokens.Next(1, &mut found, None)?;
                if found.is_some() {
                    return Ok(found);
                }
            }
            Ok(None)
        }
    }

    impl System {
        pub fn speak(
            &mut self,
            text: &str,
            language: &str,
            speed: f32,
        ) -> Result<Duration, String> {
            let failed =
                |e: windows::core::Error| format!("Windows speech failed: {}", e.message());
            let voice = match &self.voice {
                Some(voice) => voice.clone(),
                None => {
                    // SAFETY: this thread speaks with its own COM objects only.
                    let voice: ISpVoice = unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                        CoCreateInstance(&SpVoice, None, CLSCTX_ALL).map_err(failed)?
                    };
                    self.voice.insert(voice).clone()
                }
            };
            if self.language.as_deref() != Some(language) {
                let token = voice_for(language).map_err(failed)?.ok_or_else(|| {
                    format!(
                        "Windows has no voice for this language ({language}). Add one in Windows \
                         Settings > Time & language > Speech, or choose a downloaded voice."
                    )
                })?;
                // SAFETY: as above.
                unsafe { voice.SetVoice(&token) }.map_err(failed)?;
                self.language = Some(language.to_string());
            }
            // SAPI goes from -10 to 10; 10 is about three times as fast.
            let rate = (speed.max(0.1).log(3.0) * 10.0).round().clamp(-10.0, 10.0) as i32;
            let words = HSTRING::from(text);
            let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32;
            // SAFETY: as above; SAPI copies the text before Speak returns.
            unsafe {
                voice.SetRate(rate).map_err(failed)?;
                voice.Speak(&words, flags, None).map_err(failed)?;
            }
            Ok(about(text, speed))
        }
    }

    pub fn stop(system: &mut System) {
        if let Some(voice) = &system.voice {
            let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
            // SAFETY: as above; an empty text with "purge" only stops what is being said.
            unsafe {
                let _ = voice.Speak(&HSTRING::new(), flags, None);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::about;
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    #[derive(Default)]
    pub struct System {
        child: Option<Child>,
    }

    impl System {
        pub fn speak(
            &mut self,
            text: &str,
            language: &str,
            speed: f32,
        ) -> Result<Duration, String> {
            let mut command = if cfg!(target_os = "macos") {
                let mut c = Command::new("say");
                c.arg("-r").arg(format!("{}", (175.0 * speed).round()));
                c.arg("--").arg(text);
                c
            } else {
                let mut c = Command::new("spd-say");
                let rate = ((speed - 1.0) * 100.0).round().clamp(-100.0, 100.0);
                c.arg("-l").arg(language).arg("-r").arg(format!("{rate}"));
                c.arg("--").arg(text);
                c
            };
            let child = command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| {
                    let program = if cfg!(target_os = "macos") {
                        "say"
                    } else {
                        "spd-say (Speech Dispatcher)"
                    };
                    format!("Cannot start {program}: {e}")
                })?;
            self.child = Some(child);
            Ok(about(text, speed))
        }
    }

    pub fn stop(system: &mut System) {
        let Some(mut child) = system.child.take() else {
            return; // The system was not asked to speak.
        };
        let _ = child.kill();
        let _ = child.wait();
        if !cfg!(target_os = "macos") {
            // spd-say only hands the text to a service, which goes on speaking.
            let _ = Command::new("spd-say")
                .arg("-C")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

pub use imp::{System, stop};

#[cfg(all(test, windows))]
mod tests {
    /// Looks for the voices of this computer, without speaking.
    /// `cargo test windows_voices -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn windows_voices() {
        // SAFETY: COM for this test thread.
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
        }
        for language in ["pl", "en", "de", "xx"] {
            let found = super::imp::voice_for(language).map(|v| v.is_some());
            println!("{language}: {found:?}");
        }
    }
}
