//! Which pages lie side by side: two and two, but the cover alone, as in a printed comic, and
//! pages that are as wide as two alone as well.

use std::collections::BTreeSet;

/// Pages at least this much wider than high were drawn across two.
const WIDE: f32 = 1.2;

/// Whether a page of this width and height takes the room of two.
pub fn is_wide(width: f32, height: f32) -> bool {
    width > height * WIDE
}

/// The pages that stand alone. All others are paired from the start of the comic on, or from the
/// last page that stands alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pairs {
    alone: BTreeSet<usize>,
}

impl Pairs {
    /// `moved` are the pages at which the reader moved the pairs on by one page. On the first
    /// page this turns around what `cover_alone` says.
    pub fn new(wide: &BTreeSet<usize>, moved: &BTreeSet<usize>, cover_alone: bool) -> Self {
        let mut alone: BTreeSet<usize> = wide.union(moved).copied().collect();
        if !wide.contains(&0) && cover_alone == moved.contains(&0) {
            alone.remove(&0);
        } else {
            alone.insert(0);
        }
        Self { alone }
    }

    /// The first page of the pair that `page` is in.
    pub fn start_of(&self, page: usize) -> usize {
        match self.alone.range(..=page).next_back() {
            Some(alone) if *alone == page => page,
            Some(alone) => page - (page - alone - 1) % 2,
            None => page - page % 2,
        }
    }

    /// How many pages are shown at once from `page` on, in a comic of `total` pages.
    pub fn pages_at(&self, page: usize, total: usize) -> usize {
        let next = page + 1;
        if next >= total || self.alone.contains(&page) || self.alone.contains(&next) {
            1
        } else {
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pages as they are turned from the first one on.
    fn turned(wide: &[usize], moved: &[usize], cover_alone: bool, total: usize) -> Vec<Vec<usize>> {
        let set = |pages: &[usize]| pages.iter().copied().collect();
        let pairs = Pairs::new(&set(wide), &set(moved), cover_alone);
        let mut shown = Vec::new();
        let mut page = 0;
        while page < total {
            assert_eq!(pairs.start_of(page), page);
            let count = pairs.pages_at(page, total);
            assert!((page..page + count).all(|p| pairs.start_of(p) == page));
            shown.push((page..page + count).collect());
            page += count;
        }
        shown
    }

    #[test]
    fn the_cover_stands_alone() {
        assert_eq!(turned(&[], &[], true, 4), [vec![0], vec![1, 2], vec![3]]);
        assert_eq!(turned(&[], &[], false, 4), [vec![0, 1], vec![2, 3]]);
    }

    #[test]
    fn wide_pages_stand_alone_and_the_pairs_go_on_after_them() {
        let shown = turned(&[3, 6], &[], true, 9);
        let right = [
            vec![0],
            vec![1, 2],
            vec![3],
            vec![4, 5],
            vec![6],
            vec![7, 8],
        ];
        assert_eq!(shown, right);
        // One beside a page that has no other to go with.
        let shown = turned(&[2], &[], true, 5);
        assert_eq!(shown, [vec![0], vec![1], vec![2], vec![3, 4]]);
        assert_eq!(turned(&[0], &[], false, 3), [vec![0], vec![1, 2]]);
        assert_eq!(turned(&[0], &[0], true, 3), [vec![0], vec![1, 2]]);
    }

    #[test]
    fn pairs_can_be_moved_by_a_page() {
        let shown = turned(&[], &[3], true, 7);
        assert_eq!(shown, [vec![0], vec![1, 2], vec![3], vec![4, 5], vec![6]]);
        assert_eq!(turned(&[], &[0], true, 4), [vec![0, 1], vec![2, 3]]);
        assert_eq!(turned(&[], &[0], false, 4), [vec![0], vec![1, 2], vec![3]]);
    }

    #[test]
    fn only_really_wide_pages_count() {
        assert!(is_wide(2000.0, 1500.0));
        assert!(!is_wide(1000.0, 1500.0));
        assert!(!is_wide(1050.0, 1000.0));
    }
}
