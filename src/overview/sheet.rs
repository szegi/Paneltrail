//! Where the pages lie on the sheet of the bird's-eye view, the part of it on screen, and the
//! strip below.

use super::{FIT_MARGIN, FOOTER, GAP_X, GAP_Y};
use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// Where each page lies on the sheet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layout {
    pub(super) pages: usize,
    pub(super) columns: usize,
    pub(super) rtl: bool,
    /// Width of a usual page.
    pub(super) aspect: f32,
}

impl Layout {
    /// Picks the number of columns that shows the pages as large as possible in `room`.
    pub(super) fn for_room(pages: usize, aspect: f32, rtl: bool, room: Vec2) -> Self {
        let with = |columns| Self {
            pages,
            columns,
            rtl,
            aspect,
        };
        let scale = |l: &Self| (room.x / l.size().x).min(room.y / l.size().y);
        (1..=pages.max(1))
            .map(with)
            .max_by(|a, b| scale(a).total_cmp(&scale(b)))
            .unwrap_or_else(|| with(1))
    }

    fn cell(&self) -> Vec2 {
        vec2(self.aspect + GAP_X, 1.0 + GAP_Y)
    }

    pub(super) fn size(&self) -> Vec2 {
        let rows = self.pages.div_ceil(self.columns).max(1);
        self.cell() * vec2(self.columns as f32, rows as f32)
    }

    /// The place for a page, without the gaps around it.
    pub(super) fn place(&self, page: usize) -> Rect {
        let (row, mut column) = (page / self.columns, page % self.columns);
        if self.rtl {
            column = self.columns - 1 - column;
        }
        let corner = self.cell() * vec2(column as f32, row as f32);
        Rect::from_min_size(
            (corner + vec2(GAP_X / 2.0, 0.0)).to_pos2(),
            vec2(self.aspect, 1.0),
        )
    }

    /// Where a page of any shape is drawn within its place.
    pub(super) fn page(&self, page: usize, aspect: f32) -> Rect {
        let place = self.place(page);
        let height = (self.aspect / aspect.max(0.01)).min(1.0);
        Rect::from_center_size(place.center(), vec2(height * aspect, height))
    }

    pub(super) fn page_at(&self, point: Pos2) -> Option<usize> {
        let cell = self.cell();
        let (column, row) = ((point.x / cell.x).floor(), (point.y / cell.y).floor());
        if column < 0.0 || row < 0.0 || column >= self.columns as f32 {
            return None;
        }
        let mut column = column as usize;
        if self.rtl {
            column = self.columns - 1 - column;
        }
        let page = row as usize * self.columns + column;
        (page < self.pages).then_some(page)
    }
}

/// The part of the sheet that is on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Camera {
    pub(super) center: Pos2,
    /// How much of the sheet's height the window shows.
    pub(super) height: f32,
}

impl Camera {
    /// All of the sheet, above the strip at the bottom.
    pub(super) fn whole(layout: &Layout, window: Vec2) -> Self {
        let size = layout.size();
        let room = vec2(window.x, (window.y - FOOTER).max(1.0));
        let scale = (room.x / size.x).min(room.y / size.y) / FIT_MARGIN;
        Self {
            center: pos2(size.x / 2.0, size.y / 2.0 + FOOTER / 2.0 / scale),
            height: window.y / scale,
        }
    }

    /// One page as large as the reader shows it.
    pub(super) fn on_page(page: Rect, window: Vec2) -> Self {
        Self {
            center: page.center(),
            height: page.height().max(page.width() * window.y / window.x),
        }
    }

    pub(super) fn scale(&self, window: Rect) -> f32 {
        window.height() / self.height
    }

    pub(super) fn to_screen(self, rect: Rect, window: Rect) -> Rect {
        let scale = self.scale(window);
        let at = |p: Pos2| window.center() + (p - self.center) * scale;
        Rect::from_min_max(at(rect.min), at(rect.max))
    }

    pub(super) fn to_sheet(self, point: Pos2, window: Rect) -> Pos2 {
        self.center + (point - window.center()) / self.scale(window)
    }

    /// Zooms while the spot under `point` stays where it is.
    pub(super) fn zoomed(self, height: f32, point: Pos2, window: Rect) -> Self {
        let fixed = self.to_sheet(point, window);
        Self {
            center: fixed + (self.center - fixed) * (height / self.height),
            height,
        }
    }

    /// A step towards `goal`, zooming evenly and along a straight line.
    pub(super) fn towards(self, goal: Self, step: f32) -> Self {
        let height = self.height * (goal.height / self.height).powf(step);
        let span = self.height - goal.height;
        // While zooming, the way to go shrinks together with the view.
        let left = if span.abs() > 0.02 * goal.height {
            (height - goal.height) / span
        } else {
            1.0 - step
        };
        Self {
            center: goal.center + (self.center - goal.center) * left,
            height,
        }
    }

    pub(super) fn is_near(&self, other: &Self) -> bool {
        (self.height / other.height).ln().abs() < 0.002
            && (self.center - other.center).length() < 0.001 * other.height
    }
}

/// The strip at the bottom, one column for each page.
pub(super) struct Strip {
    pub(super) rect: Rect,
    pub(super) total: usize,
    pub(super) rtl: bool,
}

impl Strip {
    pub(super) fn width(&self) -> f32 {
        self.rect.width() / self.total.max(1) as f32
    }

    pub(super) fn left(&self, page: usize) -> f32 {
        let column = if self.rtl {
            self.total - 1 - page
        } else {
            page
        };
        self.rect.left() + column as f32 * self.width()
    }

    pub(super) fn page_under(&self, p: Pos2) -> usize {
        let column = ((p.x - self.rect.left()) / self.width()).max(0.0) as usize;
        let column = column.min(self.total.saturating_sub(1));
        if self.rtl {
            self.total - 1 - column
        } else {
            column
        }
    }
}
