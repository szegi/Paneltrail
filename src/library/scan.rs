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
