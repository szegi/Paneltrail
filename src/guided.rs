//! Guided view: which parts of a page are shown one after another, what the reader sees between
//! them, and where the page has to be drawn so that one of them fills the window.

use crate::geometry::{self, NormRect};
use serde::{Deserialize, Serialize};

/// Boxes that share this much of what they cover are one panel, found twice.
const SAME_PANEL: f32 = 0.5;
/// Smaller boxes inside a panel (logos, signatures, credits) get no stop.
const INSET_AREA: f32 = 0.05;
/// A panel stays whole while the panels on it leave this much of it free.
const MOSTLY_FREE: f32 = 0.7;
/// Smallest part between other panels that is worth a stop: its area and its shorter side.
const FREE_AREA: f32 = 0.06;
const FREE_SIDE: f32 = 0.12;
/// When so few panels show less than this of the page, the rest of it matters: show it whole.
const FEW_PANELS: usize = 3;
const PAGE_SEEN: f32 = 0.5;
/// Space shown around a panel.
const STOP_PADDING: f32 = 0.015;
/// Keeps the zoom finite.
const SMALLEST_VIEW: f32 = 0.01;
pub const TRANSITION_SECONDS: f32 = 0.35;
/// How long the timed pacing shows the page before its first panel, and after its last one.
const OPENING_SECONDS: f64 = 1.2;
const CLOSING_SECONDS: f64 = 0.9;

// Small panels side by side that are read as one stop.
const GROUP_MAX_PANELS: usize = 3;
const GROUP_PANEL_AREA: f32 = 0.10;
const GROUP_AREA: f32 = 0.3;
const GROUP_EDGE_DRIFT: f32 = 0.05;
const GROUP_MAX_ASPECT: f32 = 2.8;
const GROUP_MAX_INTRUSION: f32 = 0.2;
// Tall panels, hardly bigger on screen than the whole page, that are read in two halves.
const SPLIT_HEIGHT: f32 = 0.6;
const SPLIT_ASPECT: f32 = 0.6;
/// Shown in both halves, so that lettering on the cut can be read in one of them.
const SPLIT_OVERLAP: f32 = 0.1;

/// What the guided view shows besides the panels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pacing {
    /// Straight from panel to panel.
    #[default]
    Panels,
    /// The whole page for a moment before its first panel and after its last one.
    TimedOverview,
    /// The same, but the whole page stays until the reader goes on.
    SteppedOverview,
}

impl Pacing {
    pub const ALL: [Self; 3] = [Self::Panels, Self::TimedOverview, Self::SteppedOverview];

    pub fn label(self) -> &'static str {
        match self {
            Self::Panels => "Panel to panel",
            Self::TimedOverview => "Overview, panels, overview (timed)",
            Self::SteppedOverview => "Overview, panels, overview (step by step)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Panels => "Goes straight from one panel to the next.",
            Self::TimedOverview => {
                "Shows the whole page for a moment, then the panels, then zooms back out before the \
                 page turns by itself."
            }
            Self::SteppedOverview => {
                "The same, but the whole page waits for your click or key each time."
            }
        }
    }

    pub fn has_overview(self) -> bool {
        self != Self::Panels
    }
}

/// Where the reader is on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The whole page, before its first panel.
    Opening,
    Panel(usize),
    /// The whole page, after its last panel.
    Closing,
}

impl Place {
    /// Where reading a page starts.
    pub fn first(pacing: Pacing, stops: &[NormRect]) -> Self {
        if overviewed(pacing, stops) {
            Self::Opening
        } else {
            Self::Panel(0)
        }
    }

    /// Where a page is entered when going back to it.
    pub fn last(pacing: Pacing, stops: &[NormRect]) -> Self {
        if pacing == Pacing::SteppedOverview && overviewed(pacing, stops) {
            Self::Closing
        } else {
            Self::Panel(stops.len().saturating_sub(1))
        }
    }

    /// The next place on the page, or `None` when it is time to turn it.
    pub fn next(self, pacing: Pacing, stops: &[NormRect]) -> Option<Self> {
        match self {
            Self::Opening => Some(Self::Panel(0)),
            Self::Panel(i) if i + 1 < stops.len() => Some(Self::Panel(i + 1)),
            Self::Panel(_) => overviewed(pacing, stops).then_some(Self::Closing),
            Self::Closing => None,
        }
    }

    /// The place before this one, or `None` when that is on the previous page. Going back, the
    /// timed pacing leaves the overviews out.
    pub fn previous(self, pacing: Pacing, stops: &[NormRect]) -> Option<Self> {
        match self {
            Self::Opening => None,
            Self::Panel(0) => (pacing == Pacing::SteppedOverview && overviewed(pacing, stops))
                .then_some(Self::Opening),
            Self::Panel(i) => Some(Self::Panel((i - 1).min(stops.len().saturating_sub(1)))),
            Self::Closing => Some(Self::Panel(stops.len().saturating_sub(1))),
        }
    }

    /// Seconds after which the timed pacing goes on by itself.
    pub fn seconds_shown(self, pacing: Pacing) -> Option<f64> {
        match self {
            _ if pacing != Pacing::TimedOverview => None,
            Self::Opening => Some(OPENING_SECONDS),
            Self::Closing => Some(CLOSING_SECONDS),
            Self::Panel(_) => None,
        }
    }

    pub fn view(self, stops: &[NormRect]) -> NormRect {
        match self {
            Self::Panel(i) => stops.get(i).copied().unwrap_or(NormRect::FULL),
            Self::Opening | Self::Closing => NormRect::FULL,
        }
    }
}

/// A page that is a single stop anyway needs no overview of its own.
fn overviewed(pacing: Pacing, stops: &[NormRect]) -> bool {
    pacing.has_overview() && stops != [NormRect::FULL]
}

/// Joins small neighbours into one stop and cuts tall panels in two. `page_aspect` is the page's
/// width divided by its height.
pub fn regrouped(stops: &[NormRect], page_aspect: f32) -> Vec<NormRect> {
    let aspect = |r: &NormRect| r.width() * page_aspect / r.height().max(SMALLEST_VIEW);
    let mut result = Vec::with_capacity(stops.len());
    let mut at = 0;
    while at < stops.len() {
        let mut group = stops[at];
        let mut count = 1;
        while count < GROUP_MAX_PANELS
            && let Some(next) = stops.get(at + count)
        {
            let joined = group.union(next);
            let others = stops[..at].iter().chain(&stops[at + count + 1..]);
            let fits = group.area() <= GROUP_PANEL_AREA * count as f32
                && next.area() <= GROUP_PANEL_AREA
                && (group.y0 - next.y0).abs() <= GROUP_EDGE_DRIFT
                && (group.y1 - next.y1).abs() <= GROUP_EDGE_DRIFT
                && joined.area() <= GROUP_AREA
                && aspect(&joined) <= GROUP_MAX_ASPECT
                && !others
                    .into_iter()
                    .any(|o| joined.intersection_area(o) > GROUP_MAX_INTRUSION * o.area());
            if !fits {
                break;
            }
            group = joined;
            count += 1;
        }
        at += count;
        if count == 1 && group.height() >= SPLIT_HEIGHT && aspect(&group) <= SPLIT_ASPECT {
            let half = (group.height() + SPLIT_OVERLAP) / 2.0;
            result.push(NormRect::new(group.x0, group.y0, group.x1, group.y0 + half));
            result.push(NormRect::new(group.x0, group.y1 - half, group.x1, group.y1));
        } else {
            result.push(group);
        }
    }
    result
}

/// The panels of a page in reading order, with a little space around each. A page without panels
/// worth going through is one stop, so there is always at least one.
pub fn stops(panels: &[NormRect], rtl: bool) -> Vec<NormRect> {
    let panels = distinct(panels);
    let shown: Vec<NormRect> = (0..panels.len())
        .filter_map(|i| shown_part(i, &panels))
        .collect();
    let seen = NormRect::FULL.covered_by(&shown);
    if shown.is_empty() || (shown.len() <= FEW_PANELS && seen < PAGE_SEEN) {
        return vec![NormRect::FULL];
    }
    let mut stops = geometry::reading_order(&shown, rtl);
    for stop in &mut stops {
        *stop = stop.inflate(STOP_PADDING);
    }
    stops
}

/// The boxes on the page, with those that show the same panel joined.
fn distinct(panels: &[NormRect]) -> Vec<NormRect> {
    let mut result: Vec<NormRect> = Vec::with_capacity(panels.len());
    for panel in panels {
        let mut panel = panel.clamped();
        if panel.area() <= 0.0 {
            continue;
        }
        // A joined box can in turn match another one.
        while let Some(i) = result.iter().position(|r| r.iou(&panel) >= SAME_PANEL) {
            panel = panel.union(&result.swap_remove(i));
        }
        result.push(panel);
    }
    result
}

/// What to show of a panel: all of it, or only the part that other panels on it leave free.
fn shown_part(index: usize, panels: &[NormRect]) -> Option<NormRect> {
    let panel = panels[index];
    let inset = panels.iter().any(|p| panel.is_part_of(p));
    if inset && panel.area() < INSET_AREA {
        return None;
    }
    let inside: Vec<NormRect> = panels
        .iter()
        .filter(|p| p.is_part_of(&panel) && p.area() >= INSET_AREA)
        .copied()
        .collect();
    if inside.is_empty() || 1.0 - panel.covered_by(&inside) >= MOSTLY_FREE {
        return Some(panel);
    }
    let free = largest_free_part(&panel, &inside);
    let worth_it = free.area() >= FREE_AREA && free.width().min(free.height()) >= FREE_SIDE;
    worth_it.then_some(free)
}

/// The biggest rectangle in `panel` that touches none of `taken`. Each of its sides lies on a
/// side of one of them, so only those have to be tried.
fn largest_free_part(panel: &NormRect, taken: &[NormRect]) -> NormRect {
    let lines = |own: [f32; 2], sides: fn(&NormRect) -> [f32; 2]| {
        let mut lines: Vec<f32> = taken
            .iter()
            .flat_map(sides)
            .filter(|v| *v > own[0] && *v < own[1])
            .chain(own)
            .collect();
        lines.sort_by(f32::total_cmp);
        lines
    };
    let xs = lines([panel.x0, panel.x1], |r| [r.x0, r.x1]);
    let ys = lines([panel.y0, panel.y1], |r| [r.y0, r.y1]);
    let mut best = NormRect::new(panel.x0, panel.y0, panel.x0, panel.y0);
    for (i, &x0) in xs.iter().enumerate() {
        for &x1 in &xs[i + 1..] {
            for (j, &y0) in ys.iter().enumerate() {
                for &y1 in &ys[j + 1..] {
                    let part = NormRect::new(x0, y0, x1, y1);
                    if part.area() > best.area()
                        && taken.iter().all(|t| t.intersection_area(&part) <= 0.0)
                    {
                        best = part;
                    }
                }
            }
        }
    }
    best
}

/// Starts and ends a movement gently: 0..1 in, 0..1 out, along half a cosine wave.
pub fn ease(t: f32) -> f32 {
    (1.0 - (t.clamp(0.0, 1.0) * std::f32::consts::PI).cos()) / 2.0
}

/// Where the whole page goes so that `view` is in the middle of `canvas`, as big as it fits.
pub fn page_rect_for_view(view: NormRect, page: egui::Vec2, canvas: egui::Rect) -> egui::Rect {
    let part = egui::vec2(view.width(), view.height()).max(egui::Vec2::splat(SMALLEST_VIEW));
    let zoom = (canvas.size() / (part * page).max(egui::Vec2::splat(1.0))).min_elem();
    let size = page * zoom;
    let (x, y) = view.center();
    // The page's own middle is off by as much as the view is away from it.
    egui::Rect::from_center_size(
        canvas.center() + (egui::vec2(0.5 - x, 0.5 - y)) * size,
        size,
    )
}

/// A stop without the space added around its panel.
pub fn core(stop: &NormRect) -> NormRect {
    let by = STOP_PADDING
        .min(stop.width() / 4.0)
        .min(stop.height() / 4.0);
    stop.inflate(-by)
}

/// The part of a stop to light up: its padding ends halfway to the neighbouring panels, so that
/// nothing of them shows.
pub fn lit(stops: &[NormRect], index: usize) -> NormRect {
    let Some(stop) = stops.get(index) else {
        return NormRect::FULL;
    };
    let (mut lit, own) = (*stop, core(stop));
    for (_, other) in stops.iter().enumerate().filter(|(i, _)| *i != index) {
        let other = core(other);
        if stop.intersection_area(&other) <= 0.0 {
            continue;
        }
        let gaps = [
            other.x0 - own.x1,
            own.x0 - other.x1,
            other.y0 - own.y1,
            own.y0 - other.y1,
        ];
        let widest = (0..4).max_by(|a, b| gaps[*a].total_cmp(&gaps[*b]));
        match widest {
            // Panels that really overlap, such as insets and halves of a tall panel.
            Some(side) if gaps[side] < -STOP_PADDING => {}
            Some(0) => lit.x1 = lit.x1.min((own.x1 + other.x0) / 2.0),
            Some(1) => lit.x0 = lit.x0.max((own.x0 + other.x1) / 2.0),
            Some(2) => lit.y1 = lit.y1.min((own.y1 + other.y0) / 2.0),
            _ => lit.y0 = lit.y0.max((own.y0 + other.y1) / 2.0),
        }
    }
    lit
}

/// The stop at a point of the page; of several, the one with the least around it.
pub fn stop_at(stops: &[NormRect], x: f32, y: f32) -> Option<usize> {
    let mut best = None;
    for (i, stop) in stops.iter().enumerate() {
        if stop.contains_point(x, y) && best.is_none_or(|b: usize| stop.area() < stops[b].area()) {
            best = Some(i);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_without_panels_is_shown_whole() {
        assert_eq!(stops(&[], false), [NormRect::FULL]);
        // One small panel on a page full of art without borders.
        let lonely = NormRect::new(0.1, 0.1, 0.4, 0.4);
        assert_eq!(stops(&[lonely], false), [NormRect::FULL]);
    }

    #[test]
    fn a_panel_found_twice_is_one_stop() {
        let top = NormRect::new(0.0, 0.0, 1.0, 0.48);
        let again = NormRect::new(0.01, 0.0, 0.97, 0.5);
        let bottom = NormRect::new(0.0, 0.52, 1.0, 1.0);
        assert_eq!(stops(&[top, again, bottom], false).len(), 2);
    }

    #[test]
    fn frames_and_specks_get_no_stop() {
        let frame = NormRect::new(0.0, 0.0, 1.0, 0.5);
        let parts = [
            NormRect::new(0.0, 0.0, 0.49, 0.5),
            NormRect::new(0.51, 0.0, 1.0, 0.5),
        ];
        let picture = NormRect::new(0.0, 0.52, 1.0, 1.0);
        let speck = NormRect::new(0.8, 0.9, 0.9, 0.98);
        let inset = NormRect::new(0.0, 0.52, 0.4, 0.7);
        let stops = stops(&[frame, parts[0], parts[1], picture, speck, inset], false);
        let expected = [parts[0], parts[1], picture, inset].map(|p| p.inflate(STOP_PADDING));
        assert_eq!(stops, expected);
    }

    #[test]
    fn of_a_panel_under_others_only_the_free_part_is_shown() {
        let column = NormRect::new(0.5, 0.0, 1.0, 1.0);
        let below = NormRect::new(0.5, 0.6, 1.0, 1.0);
        let left = NormRect::new(0.0, 0.0, 0.48, 1.0);
        let stops = stops(&[column, below, left], false);
        let free = NormRect::new(0.5, 0.0, 1.0, 0.6);
        assert_eq!(stops, [left, free, below].map(|p| p.inflate(STOP_PADDING)));
    }

    #[test]
    fn the_smallest_stop_under_the_pointer_is_meant() {
        let stops = [NormRect::FULL, NormRect::new(0.2, 0.2, 0.4, 0.4)];
        assert_eq!(stop_at(&stops, 0.3, 0.3), Some(1));
        assert_eq!(stop_at(&stops, 0.9, 0.3), Some(0));
        assert_eq!(stop_at(&stops[1..], 0.9, 0.3), None);
    }

    #[test]
    fn easing_starts_and_ends_at_rest() {
        assert_eq!((ease(0.0), ease(1.0), ease(2.0)), (0.0, 1.0, 1.0));
        assert!((ease(0.5) - 0.5).abs() < 1e-5 && ease(0.1) < 0.1 && ease(0.9) > 0.9);
    }

    fn walk(pacing: Pacing, stops: &[NormRect]) -> Vec<Place> {
        std::iter::successors(Some(Place::first(pacing, stops)), |p| p.next(pacing, stops))
            .collect()
    }

    fn walk_back(pacing: Pacing, stops: &[NormRect]) -> Vec<Place> {
        std::iter::successors(Some(Place::last(pacing, stops)), |p| {
            p.previous(pacing, stops)
        })
        .collect()
    }

    #[test]
    fn overview_frames_the_panels() {
        use Place::{Closing, Opening, Panel};
        let two = [
            NormRect::new(0.0, 0.0, 1.0, 0.5),
            NormRect::new(0.0, 0.5, 1.0, 1.0),
        ];
        assert_eq!(walk(Pacing::Panels, &two), [Panel(0), Panel(1)]);
        for pacing in [Pacing::TimedOverview, Pacing::SteppedOverview] {
            assert_eq!(walk(pacing, &two), [Opening, Panel(0), Panel(1), Closing]);
        }
        assert_eq!(
            walk_back(Pacing::SteppedOverview, &two),
            [Closing, Panel(1), Panel(0), Opening]
        );
        // Going back would otherwise fight the timer.
        assert_eq!(walk_back(Pacing::TimedOverview, &two), [Panel(1), Panel(0)]);
        assert_eq!(Opening.view(&two), NormRect::FULL);
        assert!(Opening.seconds_shown(Pacing::TimedOverview).is_some());
        assert_eq!(Opening.seconds_shown(Pacing::SteppedOverview), None);
    }

    #[test]
    fn a_splash_page_is_shown_once() {
        for pacing in Pacing::ALL {
            assert_eq!(walk(pacing, &[NormRect::FULL]), [Place::Panel(0)]);
        }
    }

    #[test]
    fn small_neighbours_are_grouped() {
        let small = |x: f32| NormRect::new(x, 0.0, x + 0.3, 0.25);
        let wide = NormRect::new(0.0, 0.3, 1.0, 1.0);
        let stops = [small(0.0), small(0.33), small(0.66), wide];
        let grouped = regrouped(&stops, 0.65);
        assert_eq!(grouped.len(), 2);
        assert!((grouped[0].width() - 0.96).abs() < 0.01);
        assert_eq!(grouped[1], wide);
        // Not in the same row.
        let stacked = [small(0.0), NormRect::new(0.33, 0.3, 0.63, 0.55)];
        assert_eq!(regrouped(&stacked, 0.65), stacked);
    }

    #[test]
    fn tall_panels_are_split() {
        let tall = NormRect::new(0.0, 0.0, 0.4, 1.0);
        let halves = regrouped(&[tall], 0.65);
        assert_eq!(halves.len(), 2);
        assert!(halves[0].y1 > halves[1].y0, "the halves overlap");
        assert_eq!(halves[0].union(&halves[1]), tall);
        assert_eq!(regrouped(&[NormRect::FULL], 0.65), [NormRect::FULL]);
    }

    #[test]
    fn nothing_of_the_neighbours_is_lit() {
        let panels = [
            NormRect::new(0.05, 0.05, 0.30, 0.95),
            NormRect::new(0.31, 0.05, 0.60, 0.95),
            NormRect::new(0.605, 0.05, 0.95, 0.95),
        ];
        let stops = panels.map(|p| p.inflate(STOP_PADDING));
        let middle = lit(&stops, 1);
        assert!((middle.x0 - 0.305).abs() < 1e-4 && (middle.x1 - 0.6025).abs() < 1e-4);
        assert_eq!((middle.y0, middle.y1), (stops[1].y0, stops[1].y1));
        // The halves of a tall panel share a part, which stays lit.
        let halves = [
            NormRect::new(0.1, 0.0, 0.4, 0.55),
            NormRect::new(0.1, 0.45, 0.4, 1.0),
        ];
        assert_eq!(lit(&halves, 0), halves[0]);
    }

    #[test]
    fn a_view_fills_the_window_and_is_centred() {
        let window = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(900.0, 500.0));
        let view = NormRect::new(0.5, 0.25, 1.0, 0.5);
        let page = page_rect_for_view(view, egui::vec2(800.0, 1200.0), window);
        let shown = view.on_screen(page);
        assert!((shown.height() - 500.0).abs() < 0.1 && shown.width() < 900.0);
        assert!((shown.center() - window.center()).length() < 0.1);
        assert!((page.aspect_ratio() - 800.0 / 1200.0).abs() < 1e-3);
    }
}
