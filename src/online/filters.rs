//! The filters a source offers for its search, such as the order and the genres, read from its
//! `filters.json` or asked of the source itself, and what the reader picked in them.

use super::types::FilterValue;
use serde_json::Value as Json;

#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    pub id: String,
    pub title: Option<String>,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text {
        placeholder: Option<String>,
    },
    Sort {
        can_ascend: bool,
        options: Vec<String>,
        default: Option<(i32, bool)>,
    },
    Check {
        name: Option<String>,
        can_exclude: bool,
        default: Option<bool>,
    },
    Select {
        options: Vec<String>,
        ids: Option<Vec<String>>,
        default: Option<String>,
    },
    MultiSelect {
        can_exclude: bool,
        options: Vec<String>,
        ids: Option<Vec<String>>,
        default_included: Vec<String>,
        default_excluded: Vec<String>,
    },
    Note(String),
    Range {
        min: Option<f32>,
        max: Option<f32>,
    },
}

impl Filter {
    fn name(&self) -> String {
        self.title.clone().unwrap_or_else(|| self.id.clone())
    }
}

/// What the id of an option is: its id when the source gives ids, its name otherwise.
fn option_id(options: &[String], ids: Option<&Vec<String>>, index: usize) -> Option<String> {
    match ids {
        Some(ids) => ids.get(index).cloned(),
        None => options.get(index).cloned(),
    }
}

fn option_index(options: &[String], ids: Option<&Vec<String>>, value: &str) -> Option<usize> {
    match ids {
        Some(ids) => ids.iter().position(|id| id == value),
        None => options.iter().position(|o| o == value),
    }
}

// ---- filters.json ----

fn strings(value: Option<&Json>) -> Option<Vec<String>> {
    let list = value?.as_array()?;
    Some(
        list.iter()
            .map(|v| match v {
                Json::String(s) => s.clone(),
                other => other.to_string(),
            })
            .collect(),
    )
}

fn text(value: Option<&Json>) -> Option<String> {
    value?.as_str().map(str::to_string)
}

fn flag(value: Option<&Json>) -> Option<bool> {
    value?.as_bool()
}

fn float(value: Option<&Json>) -> Option<f32> {
    value?.as_f64().map(|f| f as f32)
}

/// The filters in a source's `filters.json`. Filters of kinds not known here are left out.
pub fn from_json(bytes: &[u8]) -> Vec<Filter> {
    let Ok(Json::Array(items)) = serde_json::from_slice::<Json>(bytes) else {
        return Vec::new();
    };
    items.iter().filter_map(one_from_json).collect()
}

fn one_from_json(item: &Json) -> Option<Filter> {
    let get = |key: &str| item.get(key);
    let kind = match get("type")?.as_str()? {
        "text" => Kind::Text {
            placeholder: text(get("placeholder")),
        },
        "sort" => Kind::Sort {
            can_ascend: flag(get("canAscend")).unwrap_or(true),
            options: strings(get("options")).unwrap_or_default(),
            default: get("default").and_then(|d| {
                Some((
                    d.get("index")?.as_i64()? as i32,
                    d.get("ascending").and_then(Json::as_bool).unwrap_or(false),
                ))
            }),
        },
        "check" => Kind::Check {
            name: text(get("name")),
            can_exclude: flag(get("canExclude")).unwrap_or(false),
            default: flag(get("default")),
        },
        "select" => Kind::Select {
            options: strings(get("options")).unwrap_or_default(),
            ids: strings(get("ids")),
            default: text(get("default")),
        },
        "multi-select" => Kind::MultiSelect {
            can_exclude: flag(get("canExclude")).unwrap_or(false),
            options: strings(get("options")).unwrap_or_default(),
            ids: strings(get("ids")),
            default_included: strings(get("defaultIncluded")).unwrap_or_default(),
            default_excluded: strings(get("defaultExcluded")).unwrap_or_default(),
        },
        "note" => Kind::Note(text(get("text")).unwrap_or_default()),
        "range" => Kind::Range {
            min: float(get("min")),
            max: float(get("max")),
        },
        _ => return None,
    };
    Some(Filter {
        // As in Aidoku, a filter without an id goes by its title.
        id: text(get("id"))
            .or_else(|| text(get("title")))
            .unwrap_or_else(|| "note".into()),
        title: text(get("title")),
        kind,
    })
}

// ---- filters the source gives itself, packed as aidoku-rs packs them ----

/// Reads values one after another out of packed bytes.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<T: serde::de::DeserializeOwned>(&mut self) -> Result<T, String> {
        let (value, rest) = postcard::take_from_bytes::<T>(self.0).map_err(|e| e.to_string())?;
        self.0 = rest;
        Ok(value)
    }
}

/// The filters a source gives from `get_filters`. aidoku-rs writes each one as its id, title,
/// whether it hides from the header, its kind by name, then the fields of that kind.
pub fn from_packed(bytes: &[u8]) -> Result<Vec<Filter>, String> {
    let mut r = Reader(bytes);
    let count: usize = r.take::<u32>()? as usize;
    let mut filters = Vec::with_capacity(count.min(256));
    for _ in 0..count {
        let id: Option<String> = r.take()?;
        let title: Option<String> = r.take()?;
        let _hide: Option<bool> = r.take()?;
        let kind_name: String = r.take()?;
        let kind = match kind_name.as_str() {
            "text" => Kind::Text {
                placeholder: r.take()?,
            },
            "sort" => {
                let can_ascend: Option<bool> = r.take()?;
                let options: Vec<String> = r.take()?;
                let default: Option<(i32, bool)> = r.take()?;
                Kind::Sort {
                    can_ascend: can_ascend.unwrap_or(true),
                    options,
                    default,
                }
            }
            "check" => {
                let name: Option<String> = r.take()?;
                let can_exclude: Option<bool> = r.take()?;
                let default: Option<bool> = r.take()?;
                Kind::Check {
                    name,
                    can_exclude: can_exclude.unwrap_or(false),
                    default,
                }
            }
            "select" => {
                let _is_genre: Option<bool> = r.take()?;
                let _tag_style: Option<bool> = r.take()?;
                Kind::Select {
                    options: r.take()?,
                    ids: r.take()?,
                    default: r.take()?,
                }
            }
            "multi-select" => {
                let _is_genre: Option<bool> = r.take()?;
                let can_exclude: Option<bool> = r.take()?;
                let _tag_style: Option<bool> = r.take()?;
                let options: Vec<String> = r.take()?;
                let ids: Option<Vec<String>> = r.take()?;
                let included: Option<Vec<String>> = r.take()?;
                let excluded: Option<Vec<String>> = r.take()?;
                Kind::MultiSelect {
                    can_exclude: can_exclude.unwrap_or(false),
                    options,
                    ids,
                    default_included: included.unwrap_or_default(),
                    default_excluded: excluded.unwrap_or_default(),
                }
            }
            "note" => Kind::Note(r.take()?),
            "range" => {
                let min: Option<f32> = r.take()?;
                let max: Option<f32> = r.take()?;
                let _decimal: Option<bool> = r.take()?;
                Kind::Range { min, max }
            }
            other => return Err(format!("A filter of an unknown kind: {other}")),
        };
        filters.push(Filter {
            id: id
                .or_else(|| title.clone())
                .unwrap_or_else(|| "note".into()),
            title,
            kind,
        });
    }
    Ok(filters)
}

/// Adds the filters of `more` whose ids are not taken yet.
pub fn merge(into: &mut Vec<Filter>, more: Vec<Filter>) {
    for filter in more {
        if matches!(filter.kind, Kind::Note(_)) || !into.iter().any(|f| f.id == filter.id) {
            into.push(filter);
        }
    }
}

// ---- what the reader picked ----

#[derive(Clone, Debug, PartialEq)]
enum Choice {
    Text(String),
    Sort {
        index: Option<usize>,
        ascending: bool,
    },
    /// Not set, included or excluded.
    Check(Option<bool>),
    Select(Option<usize>),
    /// For each option: not set, included or excluded.
    Multi(Vec<Option<bool>>),
    Range(String, String),
    Nothing,
}

fn starting_choice(filter: &Filter) -> Choice {
    match &filter.kind {
        Kind::Text { .. } => Choice::Text(String::new()),
        Kind::Sort { default, .. } => Choice::Sort {
            index: default.map(|(i, _)| i.max(0) as usize),
            ascending: default.is_some_and(|(_, a)| a),
        },
        Kind::Check { default, .. } => Choice::Check(default.filter(|on| *on)),
        Kind::Select {
            options,
            ids,
            default,
        } => Choice::Select(
            default
                .as_deref()
                .and_then(|d| option_index(options, ids.as_ref(), d)),
        ),
        Kind::MultiSelect {
            options,
            ids,
            default_included,
            default_excluded,
            ..
        } => Choice::Multi(
            (0..options.len())
                .map(|i| {
                    let id = option_id(options, ids.as_ref(), i).unwrap_or_default();
                    if default_included.contains(&id) {
                        Some(true)
                    } else if default_excluded.contains(&id) {
                        Some(false)
                    } else {
                        None
                    }
                })
                .collect(),
        ),
        Kind::Range { .. } => Choice::Range(String::new(), String::new()),
        Kind::Note(_) => Choice::Nothing,
    }
}

/// A source's filters with what the reader picked in each.
#[derive(Clone, Debug, Default)]
pub struct Filters {
    list: Vec<Filter>,
    choices: Vec<Choice>,
}

impl Filters {
    pub fn new(list: Vec<Filter>) -> Self {
        let choices = list.iter().map(starting_choice).collect();
        Self { list, choices }
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn reset(&mut self) {
        self.choices = self.list.iter().map(starting_choice).collect();
    }

    /// How many filters differ from how they start.
    pub fn changed(&self) -> usize {
        self.list
            .iter()
            .zip(&self.choices)
            .filter(|(f, c)| starting_choice(f) != **c)
            .count()
    }

    /// The values to send to the source: the filters that are set.
    pub fn values(&self) -> Vec<FilterValue> {
        let mut values = Vec::new();
        for (filter, choice) in self.list.iter().zip(&self.choices) {
            let id = filter.id.clone();
            match (&filter.kind, choice) {
                (Kind::Text { .. }, Choice::Text(value)) if !value.trim().is_empty() => values
                    .push(FilterValue::Text {
                        id,
                        value: value.trim().to_string(),
                    }),
                (
                    Kind::Sort { .. },
                    Choice::Sort {
                        index: Some(index),
                        ascending,
                    },
                ) => values.push(FilterValue::Sort {
                    id,
                    index: *index as i32,
                    ascending: *ascending,
                }),
                (Kind::Check { .. }, Choice::Check(Some(on))) => values.push(FilterValue::Check {
                    id,
                    value: i32::from(*on),
                }),
                (Kind::Select { options, ids, .. }, Choice::Select(Some(index))) => {
                    if let Some(value) = option_id(options, ids.as_ref(), *index) {
                        values.push(FilterValue::Select { id, value });
                    }
                }
                (Kind::MultiSelect { options, ids, .. }, Choice::Multi(states)) => {
                    let pick = |want: bool| -> Vec<String> {
                        states
                            .iter()
                            .enumerate()
                            .filter(|(_, s)| **s == Some(want))
                            .filter_map(|(i, _)| option_id(options, ids.as_ref(), i))
                            .collect()
                    };
                    let (included, excluded) = (pick(true), pick(false));
                    if !included.is_empty() || !excluded.is_empty() {
                        values.push(FilterValue::MultiSelect {
                            id,
                            included,
                            excluded,
                        });
                    }
                }
                (Kind::Range { .. }, Choice::Range(from, to)) => {
                    let from = from.trim().replace(',', ".").parse::<f32>().ok();
                    let to = to.trim().replace(',', ".").parse::<f32>().ok();
                    if from.is_some() || to.is_some() {
                        values.push(FilterValue::Range { id, from, to });
                    }
                }
                _ => {}
            }
        }
        values
    }

    /// Draws the filters. Answers true when the reader asks to search with them.
    pub fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        let mut search = false;
        for (index, (filter, choice)) in self.list.iter().zip(&mut self.choices).enumerate() {
            ui.push_id(("online_filter", index), |ui| {
                search |= draw_one(ui, filter, choice);
            });
        }
        search
    }
}

/// A state of a check or of a genre: not set, then included, then excluded if it can be.
fn next_state(state: Option<bool>, can_exclude: bool) -> Option<bool> {
    match state {
        None => Some(true),
        Some(true) if can_exclude => Some(false),
        _ => None,
    }
}

fn state_text(name: &str, state: Option<bool>) -> egui::RichText {
    match state {
        None => egui::RichText::new(name),
        Some(true) => egui::RichText::new(format!("✔ {name}")).strong(),
        Some(false) => egui::RichText::new(format!("✖ {name}")).strikethrough(),
    }
}

fn draw_one(ui: &mut egui::Ui, filter: &Filter, choice: &mut Choice) -> bool {
    let mut search = false;
    match (&filter.kind, choice) {
        (Kind::Note(text), _) => {
            ui.label(egui::RichText::new(text).weak());
        }
        (Kind::Text { placeholder }, Choice::Text(value)) => {
            ui.horizontal(|ui| {
                ui.label(filter.name());
                let field = ui.add(
                    egui::TextEdit::singleline(value)
                        .hint_text(placeholder.as_deref().unwrap_or_default())
                        .desired_width(180.0),
                );
                search = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
        }
        (
            Kind::Sort {
                can_ascend,
                options,
                ..
            },
            Choice::Sort { index, ascending },
        ) => {
            ui.horizontal(|ui| {
                ui.label(filter.name());
                let shown = index
                    .and_then(|i| options.get(i).cloned())
                    .unwrap_or_else(|| "Default".into());
                egui::ComboBox::from_id_salt("sort")
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(index, None, "Default");
                        for (i, option) in options.iter().enumerate() {
                            ui.selectable_value(index, Some(i), option);
                        }
                    });
                if *can_ascend && index.is_some() {
                    ui.checkbox(ascending, "Ascending");
                }
            });
        }
        (
            Kind::Check {
                name, can_exclude, ..
            },
            Choice::Check(state),
        ) => {
            let label = name.clone().unwrap_or_else(|| filter.name());
            if ui.button(state_text(&label, *state)).clicked() {
                *state = next_state(*state, *can_exclude);
            }
        }
        (Kind::Select { options, .. }, Choice::Select(index)) => {
            ui.horizontal(|ui| {
                ui.label(filter.name());
                let shown = index
                    .and_then(|i| options.get(i).cloned())
                    .unwrap_or_else(|| "Any".into());
                egui::ComboBox::from_id_salt("select")
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(index, None, "Any");
                        for (i, option) in options.iter().enumerate() {
                            ui.selectable_value(index, Some(i), option);
                        }
                    });
            });
        }
        (
            Kind::MultiSelect {
                can_exclude,
                options,
                ..
            },
            Choice::Multi(states),
        ) => {
            let set = states.iter().filter(|s| s.is_some()).count();
            let heading = if set > 0 {
                format!("{} ({set})", filter.name())
            } else {
                filter.name()
            };
            egui::CollapsingHeader::new(heading)
                .id_salt("multi")
                .show(ui, |ui| {
                    if *can_exclude {
                        ui.label(
                            egui::RichText::new("Click once to include, twice to exclude.").weak(),
                        );
                    }
                    ui.horizontal_wrapped(|ui| {
                        for (option, state) in options.iter().zip(states.iter_mut()) {
                            if ui
                                .selectable_label(state.is_some(), state_text(option, *state))
                                .clicked()
                            {
                                *state = next_state(*state, *can_exclude);
                            }
                        }
                    });
                });
        }
        (Kind::Range { min, max }, Choice::Range(from, to)) => {
            ui.horizontal(|ui| {
                ui.label(filter.name());
                let hint = |v: &Option<f32>| v.map(|v| v.to_string()).unwrap_or_default();
                ui.add(
                    egui::TextEdit::singleline(from)
                        .hint_text(hint(min))
                        .desired_width(60.0),
                );
                ui.label("to");
                ui.add(
                    egui::TextEdit::singleline(to)
                        .hint_text(hint(max))
                        .desired_width(60.0),
                );
            });
        }
        _ => {}
    }
    search
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"[
        {"type": "text", "id": "author", "title": "Author"},
        {"type": "sort", "id": "order", "title": "Order", "canAscend": false,
         "options": ["Latest", "Popular"], "default": {"index": 1, "ascending": false}},
        {"type": "select", "id": "status", "title": "Status",
         "options": ["Any", "Ongoing"], "ids": ["", "on"]},
        {"type": "multi-select", "id": "genre[]", "title": "Genres", "canExclude": true,
         "options": ["Action", "Drama"], "ids": ["1", "2"]},
        {"type": "note", "text": "Hello"},
        {"type": "unknown"}
    ]"#;

    #[test]
    fn filters_json_is_read() {
        let filters = from_json(JSON.as_bytes());
        assert_eq!(filters.len(), 5);
        assert!(matches!(
            filters[1].kind,
            Kind::Sort {
                can_ascend: false,
                default: Some((1, false)),
                ..
            }
        ));
    }

    #[test]
    fn only_set_filters_are_sent() {
        let mut filters = Filters::new(from_json(JSON.as_bytes()));
        // The sort has a default, so it goes out from the start.
        assert_eq!(
            filters.values(),
            vec![FilterValue::Sort {
                id: "order".into(),
                index: 1,
                ascending: false
            }]
        );
        assert_eq!(filters.changed(), 0);
        filters.choices[0] = Choice::Text(" Oda ".into());
        filters.choices[2] = Choice::Select(Some(1));
        filters.choices[3] = Choice::Multi(vec![Some(true), Some(false)]);
        let values = filters.values();
        assert!(values.contains(&FilterValue::Text {
            id: "author".into(),
            value: "Oda".into()
        }));
        assert!(values.contains(&FilterValue::Select {
            id: "status".into(),
            value: "on".into()
        }));
        assert!(values.contains(&FilterValue::MultiSelect {
            id: "genre[]".into(),
            included: vec!["1".into()],
            excluded: vec!["2".into()]
        }));
        assert_eq!(filters.changed(), 3);
        filters.reset();
        assert_eq!(filters.changed(), 0);
    }

    #[test]
    fn packed_filters_are_read() {
        // Packed the way aidoku-rs packs a sort filter and a note.
        let mut bytes = postcard::to_allocvec(&2u32).unwrap();
        let mut put = |b: Vec<u8>| bytes.extend(b);
        put(postcard::to_allocvec(&Some("order")).unwrap());
        put(postcard::to_allocvec(&Some("Order")).unwrap());
        put(postcard::to_allocvec(&None::<bool>).unwrap());
        put(postcard::to_allocvec("sort").unwrap());
        put(postcard::to_allocvec(&Some(true)).unwrap());
        put(postcard::to_allocvec(&vec!["New", "Old"]).unwrap());
        put(postcard::to_allocvec(&Some((0i32, true))).unwrap());
        put(postcard::to_allocvec(&Some("note")).unwrap());
        put(postcard::to_allocvec(&None::<String>).unwrap());
        put(postcard::to_allocvec(&None::<bool>).unwrap());
        put(postcard::to_allocvec("note").unwrap());
        put(postcard::to_allocvec("Hi").unwrap());
        let filters = from_packed(&bytes).unwrap();
        assert_eq!(filters.len(), 2);
        assert_eq!(
            filters[0].kind,
            Kind::Sort {
                can_ascend: true,
                options: vec!["New".into(), "Old".into()],
                default: Some((0, true))
            }
        );
        assert_eq!(filters[1].kind, Kind::Note("Hi".into()));
    }

    #[test]
    fn every_community_filter_file_is_read() {
        // Optional: runs over unpacked filters.json files when PANELTRAIL_FILTERS_DIR is set.
        let Ok(dir) = std::env::var("PANELTRAIL_FILTERS_DIR") else {
            return;
        };
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let bytes = std::fs::read(&path).unwrap();
            let raw: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
            let read = from_json(&bytes);
            assert_eq!(read.len(), raw.len(), "{}", path.display());
            let _ = Filters::new(read).values();
        }
    }
}
