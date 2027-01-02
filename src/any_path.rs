//! Writes paths to JSON. File names on Linux need not be text, and serde gives up on the whole
//! file at the first path that is not; such a path is written with its bytes spelled out.

use serde::{Deserialize, Deserializer, Serializer};
use std::path::{Path, PathBuf};

/// No path that is text begins like this: a zero byte cannot be in one.
const SPELLED_OUT: &str = "\0bytes:";

fn to_text(path: &Path) -> String {
    if let Some(text) = path.to_str() {
        return text.to_owned();
    }
    let bytes = path.as_os_str().as_encoded_bytes();
    let spelled: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{SPELLED_OUT}{spelled}")
}

fn from_text(text: String) -> PathBuf {
    let bytes = text.strip_prefix(SPELLED_OUT).and_then(|spelled| {
        let pairs = spelled.as_bytes().chunks(2);
        let byte = |pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
        pairs.map(byte).collect::<Option<Vec<u8>>>()
    });
    match bytes {
        #[cfg(unix)]
        Some(bytes) => {
            use std::os::unix::ffi::OsStringExt;
            std::ffi::OsString::from_vec(bytes).into()
        }
        #[cfg(not(unix))]
        Some(bytes) => String::from_utf8_lossy(&bytes).into_owned().into(),
        None => text.into(),
    }
}

pub fn serialize<S: Serializer>(path: &Path, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(&to_text(path))
}

pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<PathBuf, D::Error> {
    String::deserialize(from).map(from_text)
}

/// The same for a path that may be missing.
pub mod option {
    use super::{Deserialize, Deserializer, Path, PathBuf, Serializer, from_text, to_text};

    #[allow(clippy::ref_option)]
    pub fn serialize<S: Serializer>(path: &Option<PathBuf>, to: S) -> Result<S::Ok, S::Error> {
        match path.as_deref().map(Path::new) {
            Some(path) => to.serialize_some(&to_text(path)),
            None => to.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<PathBuf>, D::Error> {
        Ok(Option::<String>::deserialize(from)?.map(from_text))
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::state::AppState;
    use std::os::unix::ffi::OsStrExt;

    #[test]
    fn a_name_that_is_no_text_does_not_cost_the_state() {
        let odd = Path::new(std::ffi::OsStr::from_bytes(b"/comics/Caf\xe9.cbz"));
        let plain = Path::new("/comics/Caf\u{e9}.cbz");
        let mut state = AppState::default();
        state.history.visit(plain, 3, 20, false);
        state.history.visit(odd, 5, 20, false);
        state.last_file = Some(odd.to_owned());
        let text = serde_json::to_string(&state).unwrap();
        assert!(text.contains("\"/comics/Caf\u{e9}.cbz\""), "{text}");
        let again: AppState = serde_json::from_str(&text).unwrap();
        assert_eq!(again.last_file.as_deref(), Some(odd));
        assert_eq!(again.history.entries, state.history.entries);
    }
}
