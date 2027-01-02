//! Who may read: the code, the key in the QR code, and the devices that were let in.

use crate::state::{AppState, read_json, write_file};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(super) const PORT: u16 = 8420;
/// Wrong codes before everybody has to wait.
const MOST_GUESSES: u32 = 5;
const WAIT: Duration = Duration::from_secs(30);
/// Devices remembered; the first one is forgotten for one more.
const MOST_DEVICES: usize = 30;

/// Kept on disk, so that a TV that was let in once can come back to its bookmark.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Access {
    pub(super) port: u16,
    /// Typed on devices without a camera.
    pub(super) code: String,
    /// In the QR code instead, too long to be guessed.
    pub(super) key: String,
    /// Keys of the devices that were let in.
    pub(super) devices: Vec<String>,
}

impl Default for Access {
    fn default() -> Self {
        Self {
            port: PORT,
            code: new_code(),
            key: new_key(),
            devices: Vec::new(),
        }
    }
}

impl Access {
    fn path() -> PathBuf {
        AppState::path().with_file_name("paneltrail_lan.json")
    }

    pub(super) fn load() -> Self {
        let mut access: Self = read_json(&Self::path());
        if access.repair() {
            access.save();
        }
        access
    }

    /// A file edited by hand or damaged must not open the door: an empty or short code or key
    /// is easily guessed, and an empty key of a device is sent by any browser. What does not
    /// look as it is made here is made anew; devices with such keys have to pair again.
    /// Says whether anything changed.
    fn repair(&mut self) -> bool {
        let made_here = |text: &str, length: usize, digits: u32| {
            text.len() == length && text.chars().all(|c| c.is_digit(digits))
        };
        let mut changed = false;
        if !made_here(&self.code, 6, 10) {
            self.code = new_code();
            changed = true;
        }
        if !made_here(&self.key, 32, 16) {
            self.key = new_key();
            changed = true;
        }
        let known = self.devices.len();
        self.devices.retain(|key| made_here(key, 32, 16));
        self.devices.truncate(MOST_DEVICES);
        changed || self.devices.len() != known
    }

    pub(super) fn save(&self) {
        let path = Self::path();
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            write_file(&path, &json);
        }
    }

    pub(super) fn knows(&self, device: &str) -> bool {
        !device.is_empty() && self.devices.iter().any(|known| known == device)
    }

    /// Lets a device in and gives it a key of its own.
    pub(super) fn let_in(&mut self) -> String {
        let key = new_key();
        self.devices.push(key.clone());
        if self.devices.len() > MOST_DEVICES {
            self.devices.remove(0);
        }
        key
    }

    /// Locks out every device until it gives the new code.
    pub(super) fn renew(&mut self) {
        self.code = new_code();
        self.key = new_key();
        self.devices.clear();
    }
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    bytes
}

fn new_code() -> String {
    format!("{:06}", u64::from_le_bytes(random()) % 1_000_000)
}

fn new_key() -> String {
    random::<16>().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Right,
    Wrong,
    /// Too many wrong ones came before it.
    Wait,
}

/// Counts wrong codes, so that trying them all takes forever.
#[derive(Default)]
pub(super) struct Guesses {
    wrong: u32,
    wait_until: Option<Instant>,
}

impl Guesses {
    pub(super) fn check(&mut self, access: &Access, given: &str, now: Instant) -> Answer {
        // Nothing is never right, whatever the file says; it counts as a wrong guess.
        let is = |answer: &str| !given.is_empty() && given == answer;
        // Whoever has seen the QR code does not guess, and is not held up by one who does.
        if is(&access.key) {
            return Answer::Right;
        }
        if self.wait_until.is_some_and(|until| now < until) {
            return Answer::Wait;
        }
        if is(&access.code) {
            *self = Self::default();
            return Answer::Right;
        }
        self.wrong += 1;
        if self.wrong >= MOST_GUESSES {
            self.wrong = 0;
            self.wait_until = Some(now + WAIT);
        }
        Answer::Wrong
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guessing_the_code_takes_forever() {
        let access = Access {
            code: "123456".into(),
            ..Access::default()
        };
        let mut guesses = Guesses::default();
        let now = Instant::now();
        assert_eq!(guesses.check(&access, "123456", now), Answer::Right);
        for _ in 0..MOST_GUESSES {
            assert_eq!(guesses.check(&access, "", now), Answer::Wrong);
        }
        assert_eq!(guesses.check(&access, "123456", now), Answer::Wait);
        assert_eq!(guesses.check(&access, &access.key, now), Answer::Right);
        assert_eq!(guesses.check(&access, "123456", now + WAIT), Answer::Right);
    }

    #[test]
    fn a_new_code_locks_everybody_out() {
        let mut access = Access::default();
        let device = access.let_in();
        assert!(access.knows(&device) && !access.knows(""));
        let old = access.clone();
        access.renew();
        assert!(!access.knows(&device));
        assert_ne!(old.key, access.key);
        assert_eq!((access.code.len(), access.key.len()), (6, 32));
        for _ in 0..=MOST_DEVICES {
            access.let_in();
        }
        assert_eq!(access.devices.len(), MOST_DEVICES);
    }

    #[test]
    fn a_file_that_opens_the_door_is_repaired() {
        let device = new_key();
        let mut access: Access = serde_json::from_str(&format!(
            r#"{{"code": "", "key": "1", "devices": ["", "x", "{device}"]}}"#
        ))
        .unwrap();
        assert!(access.repair());
        assert_eq!((access.code.len(), access.key.len()), (6, 32));
        assert_eq!(access.devices, std::slice::from_ref(&device));
        assert!(!access.repair(), "what is made here stays");
        assert!(!access.knows(""));
        let mut guesses = Guesses::default();
        let now = Instant::now();
        let open = Access {
            code: String::new(),
            key: String::new(),
            devices: vec![String::new()],
            ..Access::default()
        };
        assert_eq!(guesses.check(&open, "", now), Answer::Wrong);
        assert!(!open.knows(""));
    }
}
