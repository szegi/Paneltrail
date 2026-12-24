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
    pub(super) pick: Pick,
}

/// What was changed in the window for collected panels.
#[derive(Default)]
pub struct Reordered {
    pub(super) order: Vec<Picked>,
    pub(super) removed: Vec<Picked>,
}

/// In the order in which they were clicked. Stays when another comic is opened.
#[derive(Default)]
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

    /// How many comics the panels are from.
    pub fn comics(&self) -> usize {
        let first = |(i, panel): &(usize, &Picked)| {
            (self.0[..*i].iter()).all(|before| before.comic.path != panel.comic.path)
        };
        self.0.iter().enumerate().filter(first).count()
    }

    /// The panels of one comic: their places in the whole collection, their pages and where
    /// they are on them.
    pub fn of<'a>(&'a self, comic: &'a Path) -> impl Iterator<Item = (usize, usize, Pick)> + 'a {
        (self.0.iter().enumerate())
            .filter(move |(_, panel)| panel.comic.path == comic)
            .map(|(i, panel)| (i, panel.page, panel.pick))
    }

    /// Collects a panel, if there is room, or takes it out again.
    pub fn toggle(&mut self, comic: &Path, name: impl FnOnce() -> String, page: usize, pick: Pick) {
        let known = self.of(comic).find(|(_, p, k)| *p == page && *k == pick);
        if let Some((at, ..)) = known {
            self.0.remove(at);
        } else if self.0.len() < MOST_PANELS {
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
