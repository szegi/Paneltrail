//! Undoing on the cut-outs board. The board is compared with how it was when it last stood
//! still, so every kind of change can be taken back without being told of.

use super::{Background, Board, Item};
use egui::{Pos2, Vec2};

/// Steps that can be taken back.
const MOST_STEPS: usize = 60;
/// A change has ended when nothing moved for this long, in seconds.
const REST: f64 = 0.4;

/// The board at one moment. Pictures are shared, not copied.
#[derive(Clone)]
pub(super) struct Moment {
    items: Vec<Item>,
    active: Option<u64>,
    canvas: [u32; 2],
    background: Background,
}

/// All that can be changed about one object.
type Mark = (u64, u64, Pos2, [f32; 3], bool, bool);

impl Moment {
    fn marks(&self) -> impl Iterator<Item = Mark> {
        self.items.iter().map(Item::mark)
    }

    fn is_same(&self, other: &Self) -> bool {
        self.canvas == other.canvas
            && self.background == other.background
            && self.marks().eq(other.marks())
    }
}

#[derive(Default)]
pub(super) struct History {
    /// The board as it last stood still.
    settled: Option<Moment>,
    past: Vec<Moment>,
    future: Vec<Moment>,
    /// How it looked in the last frame, and since when.
    moving: Option<(Moment, f64)>,
}

impl Item {
    fn mark(&self) -> Mark {
        let look = [self.scale, self.angle, self.rim];
        (
            self.id,
            self.revision,
            self.pos,
            look,
            self.flipped,
            self.on_canvas,
        )
    }

    /// Moves the object; part of the board's undoing.
    pub(super) fn shift(&mut self, by: Vec2) {
        self.pos += by;
    }
}

impl Board {
    fn moment(&self) -> Moment {
        Moment {
            items: self.items.clone(),
            active: self.active,
            canvas: self.canvas,
            background: self.background,
        }
    }

    /// Notes a change as one step. To be called before and after what is done at once.
    pub(super) fn settle(&mut self) {
        let now = self.moment();
        self.history.moving = None;
        match &self.history.settled {
            None => self.history.settled = Some(now),
            Some(settled) if settled.is_same(&now) => {}
            Some(_) => {
                let before = self.history.settled.replace(now);
                self.history.past.extend(before);
                if self.history.past.len() > MOST_STEPS {
                    self.history.past.remove(0);
                }
                self.history.future.clear();
                self.unsaved = true;
            }
        }
    }

    /// Watches for changes that go on for a while: dragging, scrolling and sliders.
    pub(super) fn watch(&mut self, ctx: &egui::Context) {
        let (now, held) = ctx.input(|i| (i.time, i.pointer.any_down()));
        let same = |a: Option<&Moment>, b: &Moment| a.is_some_and(|a| a.is_same(b));
        let current = self.moment();
        if same(self.history.settled.as_ref(), &current) {
            self.history.moving = None;
            return;
        }
        if self.history.settled.is_none() {
            self.history.settled = Some(current);
            return;
        }
        match &self.history.moving {
            Some((last, since)) if last.is_same(&current) => {
                if !held && now - since >= REST {
                    self.settle();
                } else {
                    ctx.request_repaint_after(std::time::Duration::from_secs_f64(REST));
                }
            }
            _ => {
                self.history.moving = Some((current, now));
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(REST));
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.history.past.is_empty() || self.history.moving.is_some()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.history.future.is_empty()
    }

    pub fn undo(&mut self) {
        self.settle();
        if let Some(before) = self.history.past.pop() {
            self.history.future.push(self.moment());
            self.go_to(before);
            self.message = Some("Undone.".into());
        }
    }

    pub fn redo(&mut self) {
        self.settle();
        if let Some(after) = self.history.future.pop() {
            self.history.past.push(self.moment());
            self.go_to(after);
            self.message = Some("Done again.".into());
        }
    }

    fn go_to(&mut self, moment: Moment) {
        self.items.clone_from(&moment.items);
        // What is selected stays so, if it is still there.
        let there = |id: &u64| moment.items.iter().any(|item| item.id == *id);
        self.active = self.active.filter(there).or(moment.active);
        self.canvas = moment.canvas;
        self.background = moment.background;
        self.clearing = false;
        self.unsaved = true;
        self.history.settled = Some(moment);
    }

    /// The board came from the disk: that is not a change to take back.
    pub(super) fn start_afresh(&mut self) {
        self.history = History {
            settled: Some(self.moment()),
            ..History::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{cut, put};
    use super::*;

    #[test]
    fn everything_can_be_taken_back() {
        let mut board = Board::default();
        put(&mut board, 0, cut(5), None);
        put(&mut board, 0, cut(6), None);
        let ids = |board: &Board| board.items.iter().map(|i| i.id).collect::<Vec<_>>();
        assert_eq!(ids(&board), [1, 2]);

        // One more click on an object.
        put(&mut board, 0, cut(9), Some(1));
        let width = |board: &Board| board.items[0].cutout.image.width();
        assert_eq!(width(&board), 9);
        board.undo();
        assert_eq!(width(&board), 5);
        board.redo();
        assert_eq!(width(&board), 9);

        // Two removed one after the other are two steps.
        board.remove(1);
        board.remove(2);
        assert!(board.items.is_empty() && !board.can_redo());
        board.undo();
        assert_eq!(ids(&board), [2]);
        board.undo();
        assert_eq!(ids(&board), [1, 2]);

        // A new change ends what could be done again.
        board.items[0].shift(egui::vec2(5.0, 0.0));
        board.settle();
        assert!(!board.can_redo());
        for _ in 0..9 {
            board.undo();
        }
        assert!(board.items.is_empty() && !board.can_undo());
    }

    #[test]
    fn a_drag_is_one_step() {
        let ctx = egui::Context::default();
        let mut board = Board::default();
        put(&mut board, 0, cut(5), None);
        let from = board.items[0].pos;
        let frame = |board: &mut Board, time: f64| {
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| board.watch(ui.ctx()));
            // Nothing paints here, which egui checks in debug builds.
            output.textures_delta.clear();
        };
        for step in 0..10 {
            board.items[0].shift(egui::vec2(3.0, 0.0));
            frame(&mut board, f64::from(step) * 0.05);
        }
        frame(&mut board, 2.0);
        board.undo();
        assert_eq!(board.items[0].pos, from);
    }
}
