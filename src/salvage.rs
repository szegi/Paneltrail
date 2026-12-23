//! Keeping what can still be understood of a file that cannot be read as a whole.
//!
//! One setting that this version does not know, as after going back to an older version, must not
//! cost all the others and the reading history with them.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// The defaults with everything put in that can be read. `None` if the text is not JSON at all,
/// or nothing in it can be used.
pub fn salvage<T: Default + Serialize + DeserializeOwned>(text: &str) -> Option<T> {
    let file: Value = serde_json::from_str(text).ok()?;
    let defaults = serde_json::to_value(T::default()).ok()?;
    let fits = |path: &[String], value: &Value| {
        let mut whole = defaults.clone();
        put(&mut whole, path, value.clone());
        serde_json::from_value::<T>(whole).is_ok()
    };
    let Value::Object(_) = file else { return None };
    let mut found = Vec::new();
    collect(file, &mut Vec::new(), &fits, &mut found);
    if found.is_empty() {
        return None;
    }
    let mut whole = defaults.clone();
    for (path, value) in found {
        put(&mut whole, &path, value);
    }
    serde_json::from_value(whole).ok()
}

/// Finds the largest parts that fit, each tried on its own.
fn collect(
    value: Value,
    path: &mut Vec<String>,
    fits: &impl Fn(&[String], &Value) -> bool,
    found: &mut Vec<(Vec<String>, Value)>,
) {
    if !path.is_empty() && fits(path, &value) {
        found.push((path.clone(), value));
        return;
    }
    match value {
        Value::Object(fields) => {
            for (name, field) in fields {
                path.push(name);
                collect(field, path, fits, found);
                path.pop();
            }
        }
        Value::Array(items) => {
            let mut good = items;
            good.retain(|item| fits(path, &Value::Array(vec![item.clone()])));
            if !good.is_empty() {
                found.push((path.clone(), Value::Array(good)));
            }
        }
        _ => {}
    }
}

fn put(whole: &mut Value, path: &[String], value: Value) {
    let mut place = whole;
    for name in path {
        // Something that is not there by default, or is no object: made into one.
        if !place.is_object() {
            *place = Value::Object(serde_json::Map::new());
        }
        let Value::Object(fields) = place else { return };
        place = fields.entry(name.clone()).or_insert(Value::Null);
    }
    *place = value;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{AppState, ResumeMode};
    use serde_json::json;

    #[test]
    fn one_unknown_setting_does_not_cost_the_rest() {
        let mut state = AppState::default();
        state.settings.zoom_sensitivity = 2.5;
        state.settings.library.folders = vec!["/comics".into()];
        state.last_page = 7;
        state.history.visit("/comics/a.cbz".as_ref(), 7, 20, false);
        state.history.visit("/comics/b.cbz".as_ref(), 1, 20, false);
        let mut file = serde_json::to_value(&state).unwrap();
        file["settings"]["resume_mode"] = json!("FromTheFuture");
        file["settings"]["library"]["order"] = json!(12);
        file["history"][0]["page"] = json!("one");
        let text = file.to_string();
        assert!(serde_json::from_str::<AppState>(&text).is_err());

        let kept: AppState = salvage(&text).unwrap();
        assert!(kept.settings.resume_mode == ResumeMode::Prompt);
        assert_eq!(kept.settings.zoom_sensitivity, 2.5);
        assert_eq!(
            kept.settings.library.folders,
            state.settings.library.folders
        );
        assert_eq!(kept.last_page, 7);
        assert_eq!(kept.history.entries.len(), 1);
    }

    #[test]
    fn what_is_no_settings_file_gives_nothing() {
        for text in ["", "{", "12", "[1]", "{}", r#"{"settings": 3}"#] {
            assert!(salvage::<AppState>(text).is_none(), "{text}");
        }
    }
}
