//! Where panels go when they stand together on one sheet: in rows, one below the other or side
//! by side.

use super::pages::Frame;
use super::pictures::Arrangement;

/// The gap between panels and around them, as a share of the width of the sheet.
pub(super) const GAP: f32 = 0.014;
/// How tall a row is before it is stretched to the full width, as a share of that width.
const ROW: f32 = 0.42;
/// A panel in a column is at most this much taller than the sheet is wide.
const TALLEST: f32 = 1.5;
/// A strip is as tall as a frame in a row, so its gaps and letters go by this share of its height.
pub(super) const STRIP: f32 = 1.0 / ROW;

/// Where the panels are on a sheet that is 1 wide, and how tall it is.
pub(super) struct Plan {
    pub(super) frames: Vec<Frame>,
    pub(super) height: f32,
}

impl Plan {
    /// `shapes` are the widths of the panels by their heights.
    pub(super) fn new(shapes: &[f32], arrangement: Arrangement, rtl: bool) -> Self {
        match arrangement {
            Arrangement::Column => Self::column(shapes),
            Arrangement::Strip => Self::strip(shapes, rtl),
            Arrangement::Rows | Arrangement::Page | Arrangement::Files => Self::rows(shapes, rtl),
        }
    }

    fn column(shapes: &[f32]) -> Self {
        let mut top = GAP;
        let mut frames = Vec::with_capacity(shapes.len());
        for shape in shapes {
            let width = (1.0 - 2.0 * GAP).min(TALLEST * shape);
            frames.push([(1.0 - width) / 2.0, top, width, width / shape]);
            top += width / shape + GAP;
        }
        Self {
            frames,
            height: top,
        }
    }

    fn strip(shapes: &[f32], rtl: bool) -> Self {
        // Measured by the height of the panels first.
        let gap = GAP * STRIP;
        let wide = shapes.iter().sum::<f32>() + gap * (shapes.len() + 1) as f32;
        let mut left = gap;
        let frames = shapes.iter().map(|shape| {
            let x = if rtl { wide - left - shape } else { left };
            left += shape + gap;
            [x / wide, gap / wide, shape / wide, 1.0 / wide]
        });
        Self {
            frames: frames.collect(),
            height: (1.0 + 2.0 * gap) / wide,
        }
    }

    fn rows(shapes: &[f32], rtl: bool) -> Self {
        let room = |panels: usize| 1.0 - GAP * (panels + 1) as f32;
        let mut frames = Vec::with_capacity(shapes.len());
        let (mut top, mut start) = (GAP, 0);
        while start < shapes.len() {
            let (mut end, mut sum) = (start, 0.0);
            while end < shapes.len() && (end == start || sum * ROW < room(end - start)) {
                sum += shapes[end];
                end += 1;
            }
            let mut height = room(end - start) / sum;
            // Rather a taller row than one that is much too low because of its last panel.
            if height < ROW * 0.75 && end - start > 1 {
                end -= 1;
                sum -= shapes[end];
                height = room(end - start) / sum;
            }
            // A row that is not full stays in the middle instead of getting very tall.
            let height = height.min(ROW * 1.6);
            let wide = sum * height + GAP * (end - start - 1) as f32;
            let mut left = (1.0 - wide) / 2.0;
            for shape in &shapes[start..end] {
                let width = shape * height;
                let x = if rtl { 1.0 - left - width } else { left };
                frames.push([x, top, width, height]);
                left += width + GAP;
            }
            top += height + GAP;
            start = end;
        }
        Self {
            frames,
            height: top,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHAPES: [f32; 9] = [1.0, 0.7, 2.5, 0.65, 1.4, 1.0, 3.2, 0.62, 0.3];

    #[test]
    fn panels_keep_their_shape_and_do_not_overlap() {
        for arrangement in [Arrangement::Rows, Arrangement::Column, Arrangement::Strip] {
            for rtl in [false, true] {
                for count in 1..=SHAPES.len() {
                    let plan = Plan::new(&SHAPES[..count], arrangement, rtl);
                    assert_eq!(plan.frames.len(), count);
                    for (i, [x, y, w, h]) in plan.frames.iter().enumerate() {
                        assert!((w / h - SHAPES[i]).abs() < 0.01);
                        assert!(*x > 0.0 && x + w < 1.0 && y + h < plan.height);
                        let apart = |[a, b, c, d]: &Frame| {
                            a + c <= *x || x + w <= *a || b + d <= *y || y + h <= *b
                        };
                        assert!(plan.frames[..i].iter().all(apart));
                    }
                }
            }
        }
    }
}
