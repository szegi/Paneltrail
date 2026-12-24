//! Panels cut apart by hand, where the finders take several panels for one. They are kept for each
//! comic, measured on the page as it is in the file, and take the place of what a finder says.

use crate::geometry::NormRect;
use crate::identity::comic_id;
use crate::state::{self, AppState};
use crate::trim;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Neither part of a cut panel gets smaller than this share of the page.
const SMALLEST_PART: f32 = 0.03;
/// How far a stop reaches over a finder's panel at most and is still the same.
const SAME: f32 = 0.6;

/// The pages with panels cut by hand, by the id of their comic.
#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
struct Cuts(BTreeMap<String, BTreeMap<usize, Vec<NormRect>>>);

impl Cuts {
    fn set(&mut self, comic: String, page: usize, panels: Option<Vec<NormRect>>) {
        let pages = self.0.entry(comic).or_default();
        match panels {
            Some(panels) => {
                pages.insert(page, panels);
            }
            None => {
                pages.remove(&page);
            }
        }
        self.0.retain(|_, pages| !pages.is_empty());
    }
}

fn file() -> PathBuf {
    AppState::path().with_file_name("paneltrail_cuts.json")
}

/// Read when it is first needed.
fn known() -> MutexGuard<'static, Option<Cuts>> {
    static KNOWN: Mutex<Option<Cuts>> = Mutex::new(None);
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The panels of a page as the reader cut them, measured on the page as it is shown.
pub fn on(comic: &Path, page: usize) -> Option<Vec<NormRect>> {
    let mut known = known();
    let cuts = known.get_or_insert_with(|| state::read_json(&file()));
    if cuts.0.is_empty() {
        return None;
    }
    let panels = cuts.0.get(&comic_id(comic))?.get(&page)?;
    let shown = |panel: &NormRect| trim::shown(comic, page, *panel);
    Some(panels.iter().map(shown).collect())
}

/// Keeps the panels of a page, or forgets them, so that the finder's count again.
pub fn set(comic: &Path, page: usize, panels: Option<&[NormRect]>) {
    let in_file = |panel: &NormRect| trim::in_file(comic, page, *panel);
    let panels = panels.map(|panels| panels.iter().map(in_file).collect());
    let mut known = known();
    // Another window may have cut something meanwhile.
    let mut cuts: Cuts = state::read_json(&file());
    cuts.set(comic_id(comic), page, panels);
    if let Ok(text) = serde_json::to_string(&cuts) {
        if let Some(folder) = file().parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        state::write_file(&file(), &text);
    }
    *known = Some(cuts);
}

/// Which way a panel is cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    /// From left to right: one part lies above the other.
    #[default]
    Across,
    /// From top to bottom: the parts lie side by side.
    Down,
}

impl Way {
    pub fn other(self) -> Self {
        match self {
            Self::Across => Self::Down,
            Self::Down => Self::Across,
        }
    }
}

/// The panel a cut at a point goes through. `panels` are those of the finder, and `stops` what the
/// guided view makes of them: a page it shows whole is one panel, whatever was found on it.
pub fn panel_at(panels: &[NormRect], stops: &[NormRect], (x, y): (f32, f32)) -> Option<NormRect> {
    let smallest = |rects: &[NormRect]| {
        let there = rects.iter().filter(|rect| rect.contains_point(x, y));
        there.min_by(|a, b| a.area().total_cmp(&b.area())).copied()
    };
    if let [only] = stops {
        return only.contains_point(x, y).then_some(*only);
    }
    smallest(panels).or_else(|| smallest(stops))
}

/// The panels of the page after the one at a point is cut there in two. Nothing if a part would
/// be too small to be a panel.
pub fn cut(
    panels: &[NormRect],
    stops: &[NormRect],
    at: (f32, f32),
    way: Way,
) -> Option<Vec<NormRect>> {
    let panel = panel_at(panels, stops, at)?;
    let NormRect { x0, y0, x1, y1 } = panel;
    let (x, y) = at;
    let parts = match way {
        Way::Across => [NormRect::new(x0, y0, x1, y), NormRect::new(x0, y, x1, y1)],
        Way::Down => [NormRect::new(x0, y0, x, y1), NormRect::new(x, y0, x1, y1)],
    };
    let too_small = |part: &NormRect| part.width().min(part.height()) < SMALLEST_PART;
    if parts.iter().any(too_small) {
        return None;
    }
    let mut result: Vec<NormRect> = match stops {
        [_] => Vec::new(),
        _ => (panels.iter().copied())
            .filter(|other| *other != panel && other.iou(&panel) < SAME)
            .collect(),
    };
    result.extend(parts);
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guided;

    #[test]
    fn a_page_taken_for_one_panel_is_cut_step_by_step() {
        let found = [NormRect::new(0.1, 0.1, 0.4, 0.3)];
        let stops = guided::stops(&found, false);
        assert_eq!(stops, [NormRect::FULL]);
        let two = cut(&found, &stops, (0.5, 0.4), Way::Across).unwrap();
        let stops = guided::stops(&two, false);
        assert_eq!(stops.len(), 2);
        // The upper part, side by side.
        let three = cut(&two, &stops, (0.5, 0.2), Way::Down).unwrap();
        let stops = guided::stops(&three, false);
        assert_eq!(stops.len(), 3);
        assert!(stops[0].x1 < 0.6 && stops[1].x0 > 0.4 && stops[2].y0 > 0.3);
    }

    #[test]
    fn the_other_panels_stay_and_slivers_are_not_cut_off() {
        let found = [
            NormRect::new(0.0, 0.0, 1.0, 0.5),
            NormRect::new(0.0, 0.52, 0.48, 1.0),
            NormRect::new(0.52, 0.52, 1.0, 1.0),
        ];
        let stops = guided::stops(&found, false);
        let cut_there = |at, way| cut(&found, &stops, at, way);
        let after = cut_there((0.5, 0.25), Way::Down).unwrap();
        assert_eq!(after.len(), 4);
        assert!(after.contains(&found[1]) && after.contains(&found[2]));
        assert!(cut_there((0.5, 0.01), Way::Across).is_none());
    }

    #[test]
    fn pages_as_found_are_not_kept() {
        let mut cuts = Cuts::default();
        cuts.set("a".into(), 3, Some(vec![NormRect::FULL]));
        let text = serde_json::to_string(&cuts).unwrap();
        let mut again: Cuts = serde_json::from_str(&text).unwrap();
        assert_eq!(again.0["a"][&3], [NormRect::FULL]);
        again.set("a".into(), 3, None);
        assert!(again.0.is_empty());
    }
}
