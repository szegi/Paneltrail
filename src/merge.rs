//! Settings of two windows: each saves its own changes and keeps those of the other.

use crate::state::AppSettings;
use serde_json::Value;

/// `ours` with everything that did not change here since `known` taken from `theirs`.
pub fn merge(ours: &AppSettings, known: &AppSettings, theirs: &AppSettings) -> Option<AppSettings> {
    let value = |settings| serde_json::to_value(settings).ok();
    let mut merged = value(ours)?;
    take_changes(&mut merged, &value(known)?, &value(theirs)?);
    serde_json::from_value(merged).ok()
}

pub fn take_changes(ours: &mut Value, known: &Value, theirs: &Value) {
    if let (Value::Object(ours), Value::Object(known), Value::Object(theirs)) =
        (&mut *ours, known, theirs)
    {
        for (name, ours) in ours.iter_mut() {
            if let (Some(known), Some(theirs)) = (known.get(name), theirs.get(name)) {
                take_changes(ours, known, theirs);
            }
        }
        for (name, theirs) in theirs {
            if !known.contains_key(name) && !ours.contains_key(name) {
                ours.insert(name.clone(), theirs.clone());
            }
        }
    } else if ours == known {
        ours.clone_from(theirs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_of_both_windows_are_kept() {
        let mut known = AppSettings::default();
        known.library.folders = vec!["/comics".into()];
        let (mut ours, mut theirs) = (known.clone(), known.clone());
        ours.cover_unread = true;
        ours.comfort.ui_scale = 1.5;
        theirs.color_filter = theirs.color_filter.next();
        theirs.comfort.auto_hide = true;
        theirs.library.folders.push("/more".into());
        // Changed in both: the one that saves last.
        ours.pop_zoom = 3.0;
        theirs.pop_zoom = 2.0;

        let merged = merge(&ours, &known, &theirs).unwrap();
        assert!(merged.cover_unread && merged.comfort.auto_hide);
        assert_eq!(merged.comfort.ui_scale, 1.5);
        assert!(merged.color_filter == theirs.color_filter);
        assert_eq!(merged.library.folders, theirs.library.folders);
        assert_eq!(merged.pop_zoom, 3.0);
    }

    #[test]
    fn a_setting_put_back_is_put_back() {
        let usual = AppSettings::default();
        let mut known = usual.clone();
        known.cover_unread = true;
        let merged = merge(&usual, &known, &known).unwrap();
        assert!(!merged.cover_unread);
    }
}
