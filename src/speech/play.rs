//! Plays a WAV made in memory. Windows plays it from memory itself; elsewhere it goes to a
//! temporary file and the player every system has (`afplay` on a Mac, PulseAudio's `paplay` or
//! ALSA's `aplay` on Linux).

use std::sync::Mutex;

#[cfg(windows)]
mod imp {
    use super::Mutex;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    use windows::core::PCWSTR;

    /// Windows reads the sound from here while it plays, so it stays until the next one.
    static PLAYING: Mutex<Option<Vec<u8>>> = Mutex::new(None);

    pub fn start(wav: &[u8]) -> Result<(), String> {
        let mut playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
        stop_locked();
        let sound = playing.insert(wav.to_vec());
        // SAFETY: with SND_MEMORY the "name" is the WAV itself, which stays in `PLAYING` until
        // `stop_locked` has ended the sound.
        let ok = unsafe {
            PlaySoundW(
                PCWSTR(sound.as_ptr().cast()),
                None,
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            )
        };
        if ok.as_bool() {
            Ok(())
        } else {
            *playing = None;
            Err("Windows could not play the sound; is a speaker or headphones connected?".into())
        }
    }

    fn stop_locked() {
        // SAFETY: no sound named; this only stops the one playing.
        unsafe {
            let _ = PlaySoundW(PCWSTR::null(), None, Default::default());
        }
    }

    pub fn stop() {
        let mut playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
        stop_locked();
        *playing = None;
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Mutex;
    use std::process::{Child, Command, Stdio};

    static PLAYER: Mutex<Option<Child>> = Mutex::new(None);

    pub fn start(wav: &[u8]) -> Result<(), String> {
        stop();
        let path =
            std::env::temp_dir().join(format!("paneltrail-speech-{}.wav", std::process::id()));
        std::fs::write(&path, wav).map_err(|e| format!("Cannot write the sound: {e}"))?;
        let players: &[&str] = if cfg!(target_os = "macos") {
            &["afplay"]
        } else {
            &["paplay", "pw-play", "aplay"]
        };
        for player in players {
            let started = Command::new(player)
                .arg(&path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if let Ok(child) = started {
                *PLAYER.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
                return Ok(());
            }
        }
        Err(format!(
            "No program to play sound was found (tried {}).",
            players.join(", ")
        ))
    }

    pub fn stop() {
        if let Some(mut child) = PLAYER.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub use imp::{start, stop};
