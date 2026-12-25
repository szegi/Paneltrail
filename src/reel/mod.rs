//! The panel reel: a short video that films pages the way the guided view reads them. The
//! camera rests on a panel and slowly comes closer, glides on to the next one, and fades over to
//! the next page. The depth effect can let near things sway against far ones while it does.

use crate::geometry::NormRect;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

mod camera;
mod film;
mod render;
mod studio;

pub use camera::View;
pub use studio::{Job, Studio};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shape {
    #[default]
    Tall,
    Wide,
}

impl Shape {
    pub const ALL: [(Self, &'static str, &'static str); 2] = [
        (Self::Tall, "9:16", "For Shorts, Reels and TikTok"),
        (Self::Wide, "16:9", "For YouTube and screens"),
    ];

    pub fn size(self) -> [u32; 2] {
        match self {
            Self::Tall => [1080, 1920],
            Self::Wide => [1920, 1080],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Container {
    /// H.264, which plays everywhere.
    #[default]
    Mp4,
    /// VP9, written by `ffmpeg`.
    Webm,
}

impl Container {
    pub fn ending(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Webm => "webm",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4 video",
            Self::Webm => "WebM video",
        }
    }
}

/// Lengths that can be picked, in seconds.
pub const LENGTHS: [u32; 3] = [15, 30, 60];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReelSettings {
    pub shape: Shape,
    pub container: Container,
    /// How long the reel is meant to be.
    pub seconds: u32,
    /// Shows each page whole before the camera goes to its first panel.
    pub overview: bool,
    /// Near things sway against far ones (needs the depth model).
    pub depth: bool,
    /// Writes the comic and the pages on the reel.
    pub citation: bool,
}

impl Default for ReelSettings {
    fn default() -> Self {
        Self {
            shape: Shape::Tall,
            container: Container::Mp4,
            seconds: 30,
            overview: true,
            depth: false,
            citation: true,
        }
    }
}

/// One place the camera rests at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// Index into the loaded pages.
    pub page: usize,
    pub stop: NormRect,
}

/// The places to rest at, page after page: the whole page first if wanted, then its stops.
pub fn shots(stops_of_pages: &[Vec<NormRect>], overview: bool) -> Vec<Shot> {
    let mut shots = Vec::new();
    for (page, stops) in stops_of_pages.iter().enumerate() {
        let whole = stops.is_empty() || stops.as_slice() == [NormRect::FULL];
        if whole || overview {
            shots.push(Shot {
                page,
                stop: NormRect::FULL,
            });
        }
        if !whole {
            shots.extend(stops.iter().map(|&stop| Shot { page, stop }));
        }
    }
    shots
}

/// Where a reel of `seconds` can be made to end: the shots that fit into it, without the wholes of
/// pages that it goes on into.
pub fn ends(shots: &[Shot], seconds: f32) -> Vec<Shot> {
    let opens = |i: usize| {
        let next = shots.get(i + 1);
        shots[i].stop == NormRect::FULL && next.is_some_and(|next| next.page == shots[i].page)
    };
    let most = shots.len().min(most_shots(seconds));
    let ends = (0..most).filter(|i| !opens(*i));
    ends.map(|i| shots[i]).collect()
}

/// The same without what the reader left out, given as page and number of the stop on it. A page
/// that nothing is left of is not shown whole either.
pub fn chosen_shots(
    stops_of_pages: &[Vec<NormRect>],
    skipped: &HashSet<(usize, usize)>,
    overview: bool,
) -> Vec<Shot> {
    let mut left = Vec::new();
    for (page, stops) in stops_of_pages.iter().enumerate() {
        // A page without panels is one stop.
        let count = stops.len().max(1);
        if (0..count).all(|i| skipped.contains(&(page, i))) {
            continue;
        }
        let kept = (stops.iter().enumerate())
            .filter(|(i, _)| !skipped.contains(&(page, *i)))
            .map(|(_, &stop)| stop)
            .collect();
        let on_page = shots(&[kept], overview);
        left.extend(on_page.into_iter().map(|shot| Shot { page, ..shot }));
    }
    left
}

/// At most this many shots fit into a reel of `seconds`.
pub fn most_shots(seconds: f32) -> usize {
    (((seconds + camera::MOVE_SECONDS) / (camera::SHORTEST_REST + camera::MOVE_SECONDS)) as usize)
        .max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_can_be_left_out() {
        let top = NormRect::new(0.0, 0.0, 1.0, 0.5);
        let bottom = NormRect::new(0.0, 0.5, 1.0, 1.0);
        let pages = vec![vec![top, bottom], Vec::new(), vec![top, bottom]];
        let places = |skipped: &[(usize, usize)]| {
            let skipped = skipped.iter().copied().collect();
            let shots = chosen_shots(&pages, &skipped, true);
            shots.iter().map(|s| (s.page, s.stop)).collect::<Vec<_>>()
        };
        let all = shots(&pages, true)
            .iter()
            .map(|s| (s.page, s.stop))
            .collect::<Vec<_>>();
        assert_eq!(places(&[]), all);
        let full = NormRect::FULL;
        assert_eq!(
            places(&[(0, 0), (1, 0), (2, 0), (2, 1)]),
            [(0, full), (0, bottom)]
        );
    }
}
