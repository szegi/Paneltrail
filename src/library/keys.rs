//! Moving through the covers with the keyboard: arrows by a cover or a row, `PageUp` and
//! `PageDown` by three rows, `Home` and `End` to the first and the last.

use egui::Key;

/// Where a key sends the choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Move {
    By(isize),
    Rows(isize),
    First,
    Last,
}

/// The keys that move the choice, and what each does.
const KEYS: [(Key, Move); 8] = [
    (Key::ArrowLeft, Move::By(-1)),
    (Key::ArrowRight, Move::By(1)),
    (Key::ArrowUp, Move::Rows(-1)),
    (Key::ArrowDown, Move::Rows(1)),
    (Key::PageUp, Move::Rows(-3)),
    (Key::PageDown, Move::Rows(3)),
    (Key::Home, Move::First),
    (Key::End, Move::Last),
];

/// The moves asked for by the keys pressed this frame. The keys are taken, so the filter field
/// does not see them.
pub(super) fn pressed(ui: &egui::Ui, active: bool) -> Vec<Move> {
    KEYS.iter()
        .filter(|(key, _)| active && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, *key)))
        .map(|(_, step)| *step)
        .collect()
}

/// The cover chosen after a move, among `count` covers laid out `columns` to a row.
pub(super) fn moved(selected: usize, step: Move, columns: usize, count: usize) -> usize {
    let last = count.saturating_sub(1);
    let by = match step {
        Move::By(n) => n,
        Move::Rows(rows) => rows * columns.max(1) as isize,
        Move::First => return 0,
        Move::Last => return last,
    };
    (selected as isize + by).clamp(0, last as isize) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_move_by_a_cover_or_a_row() {
        assert_eq!(moved(5, Move::By(1), 4, 20), 6);
        assert_eq!(moved(5, Move::By(-1), 4, 20), 4);
        assert_eq!(moved(5, Move::Rows(1), 4, 20), 9);
        assert_eq!(moved(5, Move::Rows(-1), 4, 20), 1);
    }

    #[test]
    fn page_keys_move_by_three_rows() {
        assert_eq!(moved(2, Move::Rows(3), 4, 40), 14);
        assert_eq!(moved(30, Move::Rows(-3), 4, 40), 18);
    }

    #[test]
    fn the_choice_stops_at_both_ends() {
        assert_eq!(moved(0, Move::By(-1), 4, 20), 0);
        assert_eq!(moved(1, Move::Rows(-1), 4, 20), 0);
        assert_eq!(moved(19, Move::By(1), 4, 20), 19);
        assert_eq!(moved(17, Move::Rows(3), 4, 20), 19);
    }

    #[test]
    fn home_and_end_go_to_the_first_and_the_last() {
        assert_eq!(moved(7, Move::First, 4, 20), 0);
        assert_eq!(moved(7, Move::Last, 4, 20), 19);
    }

    #[test]
    fn an_empty_sheet_has_nothing_to_choose() {
        assert_eq!(moved(0, Move::Last, 4, 0), 0);
        assert_eq!(moved(0, Move::By(1), 4, 0), 0);
    }

    #[test]
    fn a_sheet_with_no_columns_yet_moves_by_single_covers() {
        assert_eq!(moved(3, Move::Rows(1), 0, 10), 4);
    }
}
