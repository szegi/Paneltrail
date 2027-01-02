//! Keeps the collected panels until the next start.

use super::collection::{Collection, Comic, MOST_PANELS, Picked};
use crate::archive::ComicArchive;
use crate::cards::Pick;
use crate::state::{self, AppState};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    /// How the pages were cut and turned when the panels were measured on them. Since 0.18.2
    /// they are measured on the pages in the files, which is 0.
    trim: u8,
    panels: Vec<KeptPanel>,
}

#[derive(Serialize, Deserialize)]
struct KeptPanel {
    path: PathBuf,
    id: String,
    name: String,
    page: usize,
    pick: Pick,
}

fn file() -> PathBuf {
    AppState::path().with_file_name("paneltrail_collected.json")
}

impl Kept {
    fn of(collection: &Collection, is_hidden: impl Fn(&str) -> bool) -> Self {
        let panels = collection.0.iter();
        let panels = panels.filter(|panel| !is_hidden(&panel.comic.id));
        let panels = panels.map(|Picked { comic, page, pick }| KeptPanel {
            path: comic.path.clone(),
            id: comic.id.clone(),
            name: comic.name.clone(),
            page: *page,
            pick: *pick,
        });
        Self {
            trim: 0,
            panels: panels.collect(),
        }
    }

    fn collection(self, place_of: impl Fn(&str) -> Option<PathBuf>) -> Collection {
        let mut all: Vec<Picked> = Vec::new();
        let mut open: Option<(String, Option<ComicArchive>)> = None;
        for panel in self.panels.into_iter().take(MOST_PANELS) {
            let known = all.iter().find(|known| known.comic.id == panel.id);
            let comic = known.map(|known| known.comic.clone());
            let comic = comic.unwrap_or_else(|| {
                Arc::new(Comic {
                    path: place_of(&panel.id).unwrap_or(panel.path),
                    id: panel.id,
                    name: panel.name,
                })
            });
            let (page, mut pick) = (panel.page, panel.pick);
            if self.trim != 0 {
                let known = open.take().filter(|(id, _)| *id == comic.id);
                let (id, archive) = known.unwrap_or_else(|| {
                    let there = Some(&comic.path).filter(|path| state::is_there(path));
                    let archive = there.and_then(|path| ComicArchive::open(path).ok());
                    (comic.id.clone(), archive)
                });
                let trim = archive.as_ref().and_then(|a| a.trim_of(page, self.trim));
                pick = pick.map(|rect| trim.map_or(rect, |trim| trim.in_file(rect)));
                open = Some((id, archive));
            }
            all.push(Picked { comic, page, pick });
        }
        Collection(all)
    }
}

impl Collection {
    /// The panels collected before the last end. `place_of` knows where a comic, given by its id,
    /// was read last: its file may have been moved.
    pub fn load(place_of: impl Fn(&str) -> Option<PathBuf>) -> Self {
        state::read_json::<Kept>(&file()).collection(place_of)
    }

    /// Writes them, but not those of comics read incognito.
    pub fn save(&self, is_hidden: impl Fn(&str) -> bool) {
        if let Ok(text) = serde_json::to_string(&Kept::of(self, is_hidden)) {
            if let Some(folder) = file().parent() {
                let _ = std::fs::create_dir_all(folder);
            }
            state::write_file(&file(), &text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::NormRect;
    use std::path::Path;

    #[test]
    fn collected_panels_come_back_but_not_those_read_incognito() {
        let mut all = Collection::default();
        let (one, two) = (Path::new("one.cbz"), Path::new("two.cbz"));
        let area = Pick::Area(NormRect::new(0.1, 0.2, 0.3, 0.4));
        all.toggle(one, || "One".into(), 3, area);
        all.toggle(two, || "Two".into(), 4, area);
        all.toggle(one, || unreachable!(), 5, Pick::Panel(NormRect::FULL));
        let secret = crate::identity::comic_id(two);
        let text = serde_json::to_string(&Kept::of(&all, |id| id == secret)).unwrap();
        let kept: Kept = serde_json::from_str(&text).unwrap();
        let moved = Path::new("elsewhere/one.cbz");
        let again = kept.collection(|_| Some(moved.to_owned()));
        let pages: Vec<_> = again
            .of(moved)
            .map(|(_, page, pick)| (page, pick))
            .collect();
        assert_eq!(pages, [(3, area), (5, Pick::Panel(NormRect::FULL))]);
        assert_eq!(again.len(), 2);
    }
}
