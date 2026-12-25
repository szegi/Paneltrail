//! A lock with a code for a computer that children read on. While it is on, nothing is looked up
//! or read online, and nothing is downloaded. It keeps a child from pressing the wrong button; it
//! is no protection against somebody who can delete the program's files.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

/// Digits or letters a code needs.
pub const SHORTEST: usize = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lock {
    /// A random part, so that the same code looks different on another computer.
    salt: String,
    /// The code as a checksum; empty while the lock is off.
    code: String,
}

/// For the places that do not have the settings at hand.
static LOCKED: AtomicBool = AtomicBool::new(false);

pub fn is_locked() -> bool {
    LOCKED.load(Ordering::Relaxed)
}

fn checksum(salt: &str, code: &str) -> String {
    let text = format!("{salt}\n{}", code.trim());
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

impl Lock {
    pub fn is_on(&self) -> bool {
        !self.code.is_empty()
    }

    /// Called every frame.
    pub fn apply(&self) {
        LOCKED.store(self.is_on(), Ordering::Relaxed);
    }

    /// Says whether the code is long enough.
    pub fn close(&mut self, code: &str) -> bool {
        if code.trim().chars().count() < SHORTEST {
            return false;
        }
        let mut random = [0; 16];
        // Without random numbers the lock works all the same.
        let _ = getrandom::fill(&mut random);
        self.salt = random.iter().map(|byte| format!("{byte:02x}")).collect();
        self.code = checksum(&self.salt, code);
        true
    }

    /// Says whether it was the right code.
    pub fn open(&mut self, code: &str) -> bool {
        let right = checksum(&self.salt, code) == self.code;
        if right {
            *self = Self::default();
        }
        right
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_code_opens_it() {
        let mut lock = Lock::default();
        assert!(!lock.is_on());
        assert!(!lock.close("12") && !lock.is_on());
        assert!(lock.close("1234") && lock.is_on());
        assert!(!lock.open("1235") && lock.is_on());
        assert!(lock.open(" 1234 ") && !lock.is_on());
    }
}
