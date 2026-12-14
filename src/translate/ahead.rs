//! Chooses which page to translate next while the reader is busy with another.

/// The next page worth translating in the background, or `None` when there is nothing left.
/// Pages just after the visible ones come first; with `whole`, the rest of the comic follows,
/// from here to the end and then from the start. `settled` tells which pages need no work.
pub fn next_page(
    last_visible: usize,
    total: usize,
    ahead: usize,
    whole: bool,
    settled: impl Fn(usize) -> bool,
) -> Option<usize> {
    let start = last_visible + 1;
    let end = if whole {
        total
    } else {
        start.saturating_add(ahead).min(total)
    };
    let before = if whole { start.min(total) } else { 0 };
    (start..end).chain(0..before).find(|&page| !settled(page))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_reader() {
        assert_eq!(next_page(3, 40, 10, false, |_| false), Some(4));
        assert_eq!(next_page(3, 40, 10, false, |p| p < 9), Some(9));
        assert_eq!(next_page(3, 40, 10, false, |p| p <= 13), None);
        // After a jump the pages there come first.
        assert_eq!(next_page(25, 40, 10, false, |p| p <= 13), Some(26));
        assert_eq!(next_page(39, 40, 10, false, |_| false), None);
    }

    #[test]
    fn whole_comic_wraps_around() {
        assert_eq!(next_page(20, 40, 10, true, |p| p >= 20), Some(0));
        assert_eq!(next_page(20, 40, 10, true, |p| p < 35), Some(35));
        assert_eq!(next_page(39, 40, 10, true, |_| true), None);
    }
}
