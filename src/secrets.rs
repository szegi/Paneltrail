//! API keys live in a file of their own in the user's profile, not in the settings beside the
//! program: a portable Paneltrail folder that is copied or shared does not carry them along.

use crate::state::AppSettings;
use crate::translate::ApiKeys;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Secrets {
    keys: ApiKeys,
    brave: String,
}

impl Secrets {
    fn of(settings: &AppSettings) -> Self {
        Self {
            keys: settings.translation.keys.clone(),
            brave: settings.xray.brave_key.clone(),
        }
    }
}

/// Set once the keys file could be read or written; until then keys stay in the settings.
static APART: AtomicBool = AtomicBool::new(false);

/// Whether the keys are left out of the settings file. For `skip_serializing_if`.
pub fn kept_apart<T>(_: &T) -> bool {
    APART.load(Ordering::Relaxed)
}

/// `keys.json` in the user's own folder for programs.
fn path() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    let variable = |name| std::env::var_os(name).map(PathBuf::from);
    folder(
        variable("APPDATA"),
        variable("HOME"),
        variable("XDG_CONFIG_HOME"),
    )
    .map(|folder| folder.join("keys.json"))
}

fn folder(
    app_data: Option<PathBuf>,
    home: Option<PathBuf>,
    config: Option<PathBuf>,
) -> Option<PathBuf> {
    let absolute = |folder: PathBuf| folder.is_absolute().then_some(folder);
    if cfg!(windows) {
        return Some(absolute(app_data?)?.join("Paneltrail"));
    }
    if cfg!(target_os = "macos") {
        return Some(absolute(home?)?.join("Library/Application Support/Paneltrail"));
    }
    let config = config.and_then(absolute);
    Some(
        config
            .or_else(|| Some(absolute(home?)?.join(".config")))?
            .join("paneltrail"),
    )
}

/// What was last read from or written to the file, so that unchanged keys are not written again.
static WRITTEN: Mutex<Option<Secrets>> = Mutex::new(None);

/// Older versions let every user of the computer read the file.
fn close_to_others(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Puts the stored keys into freshly loaded settings. Keys that older versions kept in the
/// settings are moved to the keys file.
pub fn fill(settings: &mut AppSettings) {
    let Some(path) = path() else { return };
    // A keys file that exists but cannot be read is put aside, not taken for no file.
    close_to_others(&path);
    let stored = crate::state::read_text(&path).and_then(|text| {
        let read = serde_json::from_str::<Secrets>(&text);
        if let Err(e) = &read {
            // Kept, so that the keys in it are not lost when the file is written again.
            crate::state::keep_damaged(&path, &e.to_string());
        }
        read.ok()
    });
    match stored {
        Some(secrets) => {
            settings.translation.keys = secrets.keys.clone();
            settings.xray.brave_key = secrets.brave.clone();
            *WRITTEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(secrets);
            APART.store(true, Ordering::Relaxed);
        }
        None => store(settings),
    }
}

/// Writes the keys of the settings to the keys file if they changed.
pub fn store(settings: &AppSettings) {
    let Some(path) = path() else { return };
    let secrets = Secrets::of(settings);
    let mut written = WRITTEN.lock().unwrap_or_else(PoisonError::into_inner);
    if written.as_ref() == Some(&secrets) && APART.load(Ordering::Relaxed) {
        return;
    }
    let Ok(text) = serde_json::to_string_pretty(&secrets) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    crate::state::write_private(&path, &text);
    // Only once the file really holds them are they left out of the settings.
    let holds = std::fs::read_to_string(&path).is_ok_and(|stored| stored == text);
    if holds {
        *written = Some(secrets);
        APART.store(true, Ordering::Relaxed);
    } else {
        eprintln!(
            "Cannot write {}; the keys stay in the settings",
            path.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn keys_go_to_the_users_own_folder() {
        let home = Some(PathBuf::from("/home/me"));
        assert_eq!(
            folder(None, home.clone(), None),
            Some("/home/me/.config/paneltrail".into())
        );
        assert_eq!(
            folder(None, home.clone(), Some("/cfg".into())),
            Some("/cfg/paneltrail".into())
        );
        assert_eq!(
            folder(None, home, Some("cfg".into())),
            Some("/home/me/.config/paneltrail".into())
        );
        assert_eq!(folder(None, None, None), None);
    }

    #[test]
    fn keys_stay_in_the_settings_until_they_are_kept_apart() {
        let mut settings = AppSettings::default();
        settings.translation.keys.claude = "secret".into();
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains("secret"));
    }
}
