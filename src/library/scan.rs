//! Finding the comics and folders under the library folders.

use super::{Comic, fold, names_of};
use crate::archive::is_supported_archive;
use crate::identity::comic_id_of;
use crate::series;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

/// What was found, and which folders of the library could not be read.
#[derive(Debug, Default)]
pub(super) struct Found {
    pub(super) comics: Vec<Comic>,
    pub(super) problems: Vec<String>,
}

/// File names often have dots or underscores for spaces.
pub fn title_of(name: &str) -> String {
    let stem = Path::new(name).file_stem().unwrap_or_default();
    let stem = stem.to_string_lossy();
    if stem.contains(' ') {
        return stem.into_owned();
    }
    stem.replace(['.', '_'], " ").trim().to_owned()
}

/// The title without what scanners add to it: "Eerie 007 (1952)" of "Eerie 007 (Avon) (1952)
/// (c2c)", and of "Eerie_007__Avon_1952.06__c2c", where signs stand for the brackets.
pub fn shown_name(title: &str) -> String {
    let plain = || title.split_whitespace().collect::<Vec<_>>().join(" ");
    let is_year = |part: &str| {
        part.len() == 4 && part.parse::<u16>().is_ok_and(|n| (1900..2100).contains(&n))
    };
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let (mut name, mut year) = (String::new(), None);
    let mut depth = 0_usize;
    let mut part = String::new();
    let mut take = |part: &mut String, inside: bool| {
        // Several signs in a row stood around a note.
        for (at, words) in part.split("  ").map(str::trim).enumerate() {
            if is_year(words) && (inside || at > 0) {
                year.get_or_insert_with(|| words.to_owned());
            } else if !inside && (at == 0 || words.starts_with(['#', '-']) || is_number(words)) {
                name.push(' ');
                name.push_str(words);
            }
        }
        part.clear();
    };
    for c in title.chars() {
        match c {
            '(' | '[' | '{' => {
                take(&mut part, depth > 0);
                depth += 1;
            }
            ')' | ']' | '}' => {
                take(&mut part, depth > 0);
                depth = depth.saturating_sub(1);
            }
            _ => part.push(c),
        }
    }
    take(&mut part, depth > 0);
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches([' ', '-', ',']);
    if !name.chars().any(char::is_alphabetic) {
        return plain();
    }
    match year {
        Some(year) => format!("{name} ({year})"),
        None => name.to_owned(),
    }
}

/// All comics in the folders of the library and the folders inside them, each file once. Fails
/// if none of them can be read.
pub(super) fn scan(roots: &[PathBuf]) -> Result<Found, String> {
    let mut comics: Vec<Comic> = Vec::new();
    let mut problems = Vec::new();
    let mut place: HashMap<String, usize> = HashMap::new();
    // Each with its place within the library.
    let mut folders: VecDeque<(PathBuf, PathBuf)> = match roots {
        [root] => VecDeque::from([(root.clone(), PathBuf::new())]),
        _ => {
            let names = names_of(roots).into_iter().map(PathBuf::from);
            roots.iter().cloned().zip(names).collect()
        }
    };
    while let Some((folder, within)) = folders.pop_front() {
        let files = match std::fs::read_dir(&folder) {
            Ok(files) => files,
            Err(e) if roots.contains(&folder) => {
                problems.push(format!("Cannot read {}: {e}", folder.display()));
                continue;
            }
            Err(_) => continue,
        };
        let within_key = fold(&within.to_string_lossy());
        for file in files.flatten() {
            // Links are not followed: they may lead in a circle.
            let Ok(kind) = file.file_type() else { continue };
            let path = file.path();
            if kind.is_dir() {
                folders.push_back((path, within.join(file.file_name())));
                continue;
            }
            if !kind.is_file() || !is_supported_archive(&path) {
                continue;
            }
            let Ok(data) = file.metadata() else { continue };
            let name = file.file_name().to_string_lossy().into_owned();
            let id = comic_id_of(&path, &name, data.len());
            if let Some(&at) = place.get(&id) {
                comics[at].copies.push((path, within.clone()));
                // Found by either of its names.
                comics[at].key += &format!(" {} {within_key}", fold(&title_of(&name)));
                continue;
            }
            place.insert(id.clone(), comics.len());
            let title = title_of(&name);
            let extension = path.extension().unwrap_or_default().to_string_lossy();
            comics.push(Comic {
                key: format!("{} {within_key}", fold(&title)),
                unsure: !extension.to_ascii_lowercase().starts_with("cb"),
                path,
                id,
                // Both are found below, when all titles are known.
                stem: String::new(),
                series: None,
                title,
                folder: within.clone(),
                size: data.len(),
                changed: data.modified().ok(),
                added: data.created().or_else(|_| data.modified()).ok(),
                copies: Vec::new(),
            });
        }
    }
    if !problems.is_empty() && problems.len() == roots.len() {
        return Err(problems.join("\n"));
    }
    let titles: Vec<&str> = comics.iter().map(|comic| comic.title.as_str()).collect();
    let names = series::names_of(&titles);
    for (comic, series) in comics.iter_mut().zip(names) {
        comic.stem = series::key_of(series.as_ref().unwrap_or(&comic.title));
        comic.series = series;
    }
    comics.sort_by(|a, b| natord::compare_ignore_case(&a.title, &b.title));
    Ok(Found { comics, problems })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_of_scanners_are_not_shown() {
        for (file, shown) in [
            (
                "Black_Hood_Comics_09__1943_.cbr",
                "Black Hood Comics 09 (1943)",
            ),
            ("Eerie 007 (Avon) (1952) (c2c).cbz", "Eerie 007 (1952)"),
            ("Some_Comic__03.cbz", "Some Comic 03"),
            ("Naruto - 12.cbz", "Naruto - 12"),
            ("(2019).cbz", "(2019)"),
            ("1984.cbz", "1984"),
        ] {
            assert_eq!(shown_name(&title_of(file)), shown, "{file}");
        }
    }
}
