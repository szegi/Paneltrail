//! The arithmetic of the scroll view: where the window lies in a strip of pages, one under
//! another. It knows nothing of textures or windows, only how tall each page is drawn.

use std::ops::Range;

/// The widest the strip is drawn before zooming, unless it is fitted to the window.
const WIDEST: f32 = 800.0;

/// The width of the strip in a window with this much room, before zooming.
pub(super) fn width(room: f32, fit_width: bool) -> f32 {
    if fit_width { room } else { room.min(WIDEST) }
}

/// Where in the page the window starts after the strip was made wider or narrower: at the
/// same picture. `before` is `None` when nothing has been drawn yet.
pub(super) fn offset_at_width(offset: f32, before: Option<f32>, now: f32) -> f32 {
    match before {
        Some(before) if before > 0.0 => offset * now / before,
        _ => offset,
    }
}

/// Where the window starts: this far below the top of this page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) page: usize,
    pub(super) offset: f32,
}

/// Where scrolling ended.
#[derive(Debug, PartialEq)]
pub(super) struct Scrolled {
    pub(super) place: Place,
    /// Pages the window moved up into on the way, whose height may have been a guess.
    pub(super) entered: Range<usize>,
}

/// Scrolls by `by` points, moving on to other pages at their edges. The window never starts
/// above the first page, and the end of the strip rests at the bottom of the window at most,
/// even when the last pages together are shorter than the window.
pub(super) fn scroll(
    from: Place,
    by: f32,
    pages: usize,
    view_height: f32,
    height_of: impl Fn(usize) -> f32,
) -> Scrolled {
    let Place {
        mut page,
        mut offset,
    } = from;
    offset += by;
    while offset < 0.0 && page > 0 {
        page -= 1;
        offset += height_of(page);
    }
    let entered = page..from.page.max(page);
    offset = offset.max(0.0);
    loop {
        let height = height_of(page);
        if offset < height || page + 1 >= pages {
            break;
        }
        offset -= height;
        page += 1;
    }
    let place = keep_end_in_view(Place { page, offset }, pages, view_height, height_of);
    Scrolled { place, entered }
}

/// Moves the window up when it reaches past the end of the strip.
fn keep_end_in_view(
    place: Place,
    pages: usize,
    view_height: f32,
    height_of: impl Fn(usize) -> f32,
) -> Place {
    let Place {
        mut page,
        mut offset,
    } = place;
    let wanted = offset + view_height;
    let mut rest = 0.0;
    for p in page..pages {
        rest += height_of(p);
        if rest >= wanted {
            return place;
        }
    }
    offset = rest - view_height;
    while offset < 0.0 && page > 0 {
        page -= 1;
        offset += height_of(page);
    }
    Place {
        page,
        offset: offset.max(0.0),
    }
}

/// Whether pages with these heights (as multiples of their widths) look like slices of one
/// long strip: tall ones of different heights, or all much taller than wide.
pub(super) fn looks_like_slices(ratios: &[f32]) -> bool {
    let (low, high) = ratios
        .iter()
        .fold((f32::MAX, 0.0f32), |(l, h), r| (l.min(*r), h.max(*r)));
    let uneven = ratios.len() > 1 && high > low * 1.05 && high > 1.8;
    // Manga pages are about 1.4 times as tall as wide; webtoon slices are taller.
    let tall = low > 1.7;
    uneven || tall
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten pages, each 100 points tall, in a window of 250.
    const PAGES: usize = 10;
    const VIEW: f32 = 250.0;

    fn even(_: usize) -> f32 {
        100.0
    }

    fn at(page: usize, offset: f32) -> Place {
        Place { page, offset }
    }

    fn go(from: Place, by: f32) -> Scrolled {
        scroll(from, by, PAGES, VIEW, even)
    }

    #[test]
    fn stays_on_the_page_inside_it() {
        let moved = go(at(2, 10.0), 50.0);
        assert_eq!(moved.place, at(2, 60.0));
        assert!(moved.entered.is_empty());
    }

    #[test]
    fn moves_on_to_the_next_page_at_its_edge() {
        assert_eq!(go(at(2, 90.0), 30.0).place, at(3, 20.0));
    }

    #[test]
    fn crosses_several_pages_at_once() {
        assert_eq!(go(at(0, 0.0), 350.0).place, at(3, 50.0));
    }

    #[test]
    fn moves_back_to_the_page_above_and_tells_which() {
        let moved = go(at(4, 10.0), -30.0);
        assert_eq!(moved.place, at(3, 80.0));
        assert_eq!(moved.entered, 3..4);
    }

    #[test]
    fn tells_every_page_it_went_up_through() {
        let moved = go(at(5, 0.0), -250.0);
        assert_eq!(moved.place, at(2, 50.0));
        assert_eq!(moved.entered, 2..5);
    }

    #[test]
    fn does_not_go_above_the_first_page() {
        let moved = go(at(1, 20.0), -5000.0);
        assert_eq!(moved.place, at(0, 0.0));
        assert_eq!(moved.entered, 0..1);
    }

    #[test]
    fn the_end_rests_at_the_bottom_of_the_window() {
        let moved = go(at(8, 0.0), 5000.0);
        assert_eq!(moved.place, at(7, 50.0));
        // What is left of the strip from the window's top is exactly the window.
        let left = (100.0 - moved.place.offset) + 2.0 * 100.0;
        assert_eq!(left, VIEW);
    }

    #[test]
    fn scrolling_down_from_the_end_changes_nothing() {
        let end = go(at(0, 0.0), 5000.0).place;
        assert_eq!(go(end, 40.0).place, end);
    }

    #[test]
    fn a_strip_shorter_than_the_window_stays_at_the_top() {
        let moved = scroll(at(0, 0.0), 80.0, 2, VIEW, even);
        assert_eq!(moved.place, at(0, 0.0));
    }

    #[test]
    fn pages_of_different_heights_are_added_up() {
        let heights = |p: usize| [300.0, 50.0, 700.0, 120.0][p];
        let moved = scroll(at(0, 0.0), 360.0, 4, VIEW, heights);
        assert_eq!(moved.place, at(2, 10.0));
        let back = scroll(moved.place, -20.0, 4, VIEW, heights);
        assert_eq!(back.place, at(1, 40.0));
    }

    #[test]
    fn a_single_page_scrolls_inside_itself() {
        let moved = scroll(at(0, 0.0), 120.0, 1, VIEW, |_| 900.0);
        assert_eq!(moved.place, at(0, 120.0));
        let end = scroll(at(0, 0.0), 5000.0, 1, VIEW, |_| 900.0);
        assert_eq!(end.place, at(0, 650.0));
    }

    #[test]
    fn a_comic_without_pages_does_not_loop() {
        assert_eq!(scroll(at(0, 0.0), 10.0, 0, VIEW, even).place, at(0, 0.0));
    }

    #[test]
    fn fitting_to_the_width_fills_a_wide_window() {
        assert_eq!(width(1900.0, false), WIDEST);
        assert_eq!(width(1900.0, true), 1900.0);
        assert_eq!(width(500.0, false), 500.0);
        assert_eq!(width(500.0, true), 500.0);
    }

    #[test]
    fn a_wider_strip_stays_at_the_same_picture() {
        assert_eq!(offset_at_width(300.0, Some(800.0), 1600.0), 600.0);
        assert_eq!(offset_at_width(600.0, Some(1600.0), 800.0), 300.0);
        assert_eq!(offset_at_width(300.0, None, 1600.0), 300.0);
    }

    #[test]
    fn print_pages_are_not_a_strip() {
        assert!(!looks_like_slices(&[1.45, 1.45, 1.46]));
        assert!(!looks_like_slices(&[1.4]));
    }

    #[test]
    fn tall_pages_are_a_strip_even_when_even() {
        assert!(looks_like_slices(&[2.5, 2.5, 2.5]));
        assert!(looks_like_slices(&[3.0]));
    }

    #[test]
    fn uneven_tall_pages_are_a_strip() {
        assert!(looks_like_slices(&[1.6, 2.4, 1.6]));
    }

    #[test]
    fn uneven_pages_that_are_not_tall_are_not() {
        assert!(!looks_like_slices(&[1.1, 1.4]));
        assert!(!looks_like_slices(&[1.45, 1.49]));
        // Scans of a printed comic, some cut a little longer than others.
        assert!(!looks_like_slices(&[1.38, 1.42, 1.55, 1.62]));
    }
}
