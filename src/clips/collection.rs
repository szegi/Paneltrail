//! The panels the reader collected on the pages, from as many comics as they like.

use crate::cards::Pick;
use crate::identity::comic_id;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How many panels can be collected; all of them are in memory in full size.
pub const MOST_PANELS: usize = 48;

/// Where a panel comes from.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Comic {
    pub(super) path: PathBuf,
    /// Finds it if its file was renamed.
    pub(super) id: String,
    pub(super) name: String,
}

#[derive(Clone, PartialEq)]
pub(super) struct Picked {
    pub(super) comic: Arc<Comic>,
    pub(super) page: usize,
    /// On the page as it is in the file, so that it holds whatever the page cleanup does.
    pub(super) pick: Pick,
}

/// What was changed in the window for collected panels.
#[derive(Default)]
pub struct Reordered {
    pub(super) order: Vec<Picked>,
    pub(super) removed: Vec<Picked>,
}

/// In the order in which they were clicked. Stays when another comic is opened.
#[derive(Clone, Default, PartialEq)]
pub struct Collection(pub(super) Vec<Picked>);

impl Collection {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Takes over the order from the window for collected panels, and what was removed there.
    /// Panels it does not know, collected since, stay at the end.
    pub fn follow(&mut self, change: &Reordered) {
        let mut rest = std::mem::take(&mut self.0);
        for panel in &change.order {
            if let Some(at) = rest.iter().position(|known| known == panel) {
                self.0.push(rest.remove(at));
            }
        }
        rest.retain(|panel| !change.removed.contains(panel));
        self.0.extend(rest);
    }

    /// Brings in what another window wrote since. `known` is what this window read or wrote last
    /// in the file, and `theirs` is what the file holds now. May be more than [`MOST_PANELS`], as
    /// no window loses what was collected in it.
    pub(super) fn take_changes(&mut self, known: &Self, theirs: Self) {
        let taken_out = |panel: &Picked| known.has(panel) && !theirs.has(panel);
        self.0.retain(|panel| !taken_out(panel));
        for mut panel in theirs.0 {
            if known.has(&panel) || self.has(&panel) {
                continue;
            }
            let same = self.0.iter().find(|ours| ours.comic.id == panel.comic.id);
            if let Some(ours) = same {
                panel.comic = ours.comic.clone();
            }
            self.0.push(panel);
        }
    }

    /// Whether it holds this panel, wherever the file of its comic is.
    fn has(&self, panel: &Picked) -> bool {
        self.0.iter().any(|ours| {
            ours.comic.id == panel.comic.id
                && ours.page == panel.page
                && ours.pick.is_same(&panel.pick)
        })
    }

    /// How many comics the panels are from.
    pub fn comics(&self) -> usize {
        let first = |(i, panel): &(usize, &Picked)| {
            (self.0[..*i].iter()).all(|before| before.comic.path != panel.comic.path)
        };
        self.0.iter().enumerate().filter(first).count()
    }

    /// The panels of one comic: their places in the whole collection, their pages and where
    /// they are on them as they are shown.
    pub fn of<'a>(&'a self, comic: &'a Path) -> impl Iterator<Item = (usize, usize, Pick)> + 'a {
        (self.0.iter().enumerate())
            .filter(move |(_, panel)| panel.comic.path == comic)
            .map(move |(i, panel)| (i, panel.page, panel.pick.shown(comic, panel.page)))
    }

    /// The file of a comic is somewhere else than when its panels were collected.
    pub fn moved(&mut self, now: &Path) {
        let gone = |panel: &&Picked| panel.comic.path != now && !panel.comic.path.exists();
        if !self.0.iter().any(|panel| gone(&panel)) {
            return;
        }
        let id = comic_id(now);
        let old = self.0.iter().filter(gone).find(|p| p.comic.id == id);
        let Some(old) = old.map(|panel| panel.comic.clone()) else {
            return;
        };
        let comic = Arc::new(Comic {
            path: now.to_owned(),
            id,
            name: old.name.clone(),
        });
        for panel in self.0.iter_mut().filter(|panel| panel.comic == old) {
            panel.comic = comic.clone();
        }
    }

    fn find(&self, comic: &Path, page: usize, pick: &Pick) -> Option<usize> {
        let same = |panel: &Picked| {
            panel.comic.path == comic && panel.page == page && panel.pick.is_same(pick)
        };
        self.0.iter().position(same)
    }

    /// Collects a panel of the page as it is shown, if there is room, or takes it out again.
    pub fn toggle(&mut self, comic: &Path, name: impl FnOnce() -> String, page: usize, pick: Pick) {
        let pick = pick.in_file(comic, page);
        match self.find(comic, page, &pick) {
            Some(at) => {
                self.0.remove(at);
            }
            None => self.add(comic, name, page, pick),
        }
    }

    /// Collects a panel of the page in the file, if there is room and it is not there yet.
    pub fn add(&mut self, comic: &Path, name: impl FnOnce() -> String, page: usize, pick: Pick) {
        if self.0.len() < MOST_PANELS && self.find(comic, page, &pick).is_none() {
            let same = self.0.iter().find(|panel| panel.comic.path == comic);
            let comic = same.map(|panel| panel.comic.clone()).unwrap_or_else(|| {
                Arc::new(Comic {
                    path: comic.to_owned(),
                    id: comic_id(comic),
                    name: name(),
                })
            });
            self.0.push(Picked { comic, page, pick });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::NormRect;

    #[test]
    fn a_panel_stays_where_it_is_when_borders_are_cut_off_later() {
        let comic = Path::new("collected/cropped.cbz");
        let mut all = Collection::default();
        let panel = NormRect::new(0.2, 0.2, 0.4, 0.4);
        all.toggle(comic, || "Cropped".into(), 1, Pick::Panel(panel));
        assert_eq!(all.of(comic).next().unwrap().2, Pick::Panel(panel));
        // Now the page is shown without its borders, and everything on it is somewhere else.
        crate::trim::crop_for_test(comic, 1, NormRect::new(0.1, 0.1, 0.9, 0.9));
        let (_, _, shown) = all.of(comic).next().unwrap();
        let rect = shown.rect();
        assert!(
            (rect.x0 - 0.125).abs() < 1e-3 && (rect.x1 - 0.375).abs() < 1e-3,
            "{rect:?}"
        );
        // A click on it as it is shown takes it out.
        all.toggle(comic, || "Cropped".into(), 1, shown);
        assert_eq!(all.len(), 0);
    }

    #[test]
    fn panels_of_several_comics_are_kept_apart() {
        let mut all = Collection::default();
        let (one, two) = (Path::new("one.cbz"), Path::new("two.cbz"));
        let whole = Pick::Panel(NormRect::FULL);
        all.toggle(one, || "One".into(), 3, whole);
        all.toggle(two, || "Two".into(), 3, whole);
        all.toggle(one, || unreachable!(), 5, whole);
        assert_eq!((all.len(), all.comics()), (3, 2));
        let places: Vec<_> = all.of(one).map(|(at, page, _)| (at, page)).collect();
        assert_eq!(places, [(0, 3), (2, 5)]);
        // The same place in the other comic is another panel.
        all.toggle(two, || unreachable!(), 3, whole);
        assert_eq!((all.len(), all.comics()), (2, 1));
        for page in 10..100 {
            all.toggle(two, || "Two".into(), page, whole);
        }
        assert_eq!(all.len(), MOST_PANELS);
        all.toggle(one, || unreachable!(), 3, whole);
        assert_eq!(all.len(), MOST_PANELS - 1);
    }

    #[test]
    fn panels_follow_a_renamed_comic() {
        let folder = std::env::temp_dir().join(format!("paneltrail-moved-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (old, new) = (folder.join("old.cbz"), folder.join("new.cbz"));
        std::fs::write(&old, b"a comic").unwrap();
        crate::identity::meet(&old);
        let mut all = Collection::default();
        let whole = Pick::Panel(NormRect::FULL);
        all.toggle(&old, || "Old".into(), 3, whole);
        std::fs::copy(&old, &new).unwrap();
        all.moved(&new);
        assert_eq!(all.of(&new).count(), 0, "a copy is another comic");
        std::fs::remove_file(&old).unwrap();
        all.moved(&new);
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(all.of(&new).count(), 1);
    }

    #[test]
    fn the_order_of_the_window_is_taken_over() {
        let mut all = Collection::default();
        let comic = Path::new("one.cbz");
        let whole = Pick::Panel(NormRect::FULL);
        for page in 1..=4 {
            all.toggle(comic, || "One".into(), page, whole);
        }
        let known = all.0[..3].to_vec();
        all.follow(&Reordered {
            order: vec![known[2].clone(), known[0].clone()],
            removed: vec![known[1].clone()],
        });
        let pages: Vec<usize> = all.of(comic).map(|(_, page, _)| page).collect();
        assert_eq!(pages, [3, 1, 4], "the fourth was collected since");
    }
}
