//! How much there is to see on a page of a PDF when it is enlarged. Drawings and lettering are
//! sharp at any size, but many comics are scans: a page is one picture, and drawing it larger
//! than that takes time and memory and shows nothing new.

use hayro::hayro_syntax::content::ops::TypedInstruction as Op;
use hayro::hayro_syntax::object::Name;
use hayro::hayro_syntax::page::Page;

/// Text that is only there to be searched, as scanners put it under the picture.
const INVISIBLE: i64 = 3;

/// The matrix that places what is drawn, as far as it matters for its size.
#[derive(Clone, Copy)]
struct Matrix([f64; 4]);

impl Matrix {
    /// This one inside of `outer`.
    fn within(self, outer: Self) -> Self {
        let ([a, b, c, d], [e, f, g, h]) = (self.0, outer.0);
        Self([a * e + b * g, a * f + b * h, c * e + d * g, c * f + d * h])
    }
}

/// How many times a page has to be enlarged to show all pixels of its pictures. Nothing if there
/// is more on it than pictures, so that it gets sharper without an end.
pub(super) fn finest(page: &Page<'_>) -> Option<f32> {
    let mut matrix = Matrix([1.0, 0.0, 0.0, 1.0]);
    let mut text = 0;
    let mut saved = Vec::new();
    let mut finest: Option<f64> = None;
    let mut ops = page.typed_operations();
    while let Some(op) = ops.next() {
        match op {
            Op::SaveState(_) => saved.push((matrix, text)),
            Op::RestoreState(_) => {
                if let Some(state) = saved.pop() {
                    (matrix, text) = state;
                }
            }
            Op::Transform(m) => {
                let inner = [m.0, m.1, m.2, m.3].map(|number| number.as_f64());
                matrix = Matrix(inner).within(matrix);
            }
            Op::TextRenderingMode(mode) => text = mode.0.as_i64(),
            Op::XObject(name) => {
                let density = density(page, name.0, matrix)?;
                finest = Some(finest.map_or(density, |other| other.max(density)));
            }
            Op::ShowText(_)
            | Op::NextLineAndShowText(_)
            | Op::ShowTextWithParameters(_)
            | Op::ShowTexts(_)
                if text == INVISIBLE => {}
            Op::ShowText(_)
            | Op::NextLineAndShowText(_)
            | Op::ShowTextWithParameters(_)
            | Op::ShowTexts(_)
            | Op::StrokePath(_)
            | Op::CloseAndStrokePath(_)
            | Op::FillPathNonZero(_)
            | Op::FillPathNonZeroCompatibility(_)
            | Op::FillPathEvenOdd(_)
            | Op::FillAndStrokeNonZero(_)
            | Op::FillAndStrokeEvenOdd(_)
            | Op::CloseFillAndStrokeNonZero(_)
            | Op::CloseFillAndStrokeEvenOdd(_)
            | Op::Shading(_)
            | Op::InlineImage(_) => return None,
            _ => {}
        }
    }
    finest.map(|finest| finest as f32)
}

/// Pixels of a picture for each point of the page. Nothing if it is not a picture.
fn density(page: &Page<'_>, name: &Name<'_>, Matrix([a, b, c, d]): Matrix) -> Option<f64> {
    let object = page.resources().get_x_object(name)?;
    let object = object.dict();
    if object.get::<Name<'_>>("Subtype")?.as_ref() != b"Image" {
        return None;
    }
    let side = |key: &str, x: f64, y: f64| {
        let pixels = object.get::<f64>(key)?;
        // A picture fills the square from 0 to 1.
        let density = pixels / x.hypot(y);
        density.is_finite().then_some(density)
    };
    Some(side("Width", a, b)?.max(side("Height", c, d)?))
}

#[cfg(test)]
mod tests {
    use super::super::pdf::tests::{DRAWING, pdf_with};
    use super::*;
    use hayro::hayro_syntax::Pdf;
    use std::sync::Arc;

    fn finest_of(content: &str) -> Option<f32> {
        let pdf = Pdf::new(Arc::new(pdf_with(content))).unwrap();
        finest(&pdf.pages()[0])
    }

    #[test]
    fn a_scan_has_no_more_detail_than_its_picture() {
        // The picture has 50 by 100 pixels, the page 100 by 200 points.
        assert_eq!(finest_of("q 100 0 0 200 0 0 cm /Im Do Q"), Some(0.5));
        // Placed in two steps, on its side, on a quarter of the page.
        let side = finest_of("q .5 0 0 .5 0 0 cm 0 200 -100 0 100 0 cm /Im Do Q");
        assert!((side.unwrap() - 2.0).abs() < 1e-6, "{side:?}");
        // Words that are only there for searching.
        let words = "q 100 0 0 200 0 0 cm /Im Do Q BT 3 Tr (word) Tj ET";
        assert_eq!(finest_of(words), Some(0.5));
    }

    #[test]
    fn drawings_and_lettering_are_sharp_at_any_size() {
        assert_eq!(finest_of(DRAWING), None);
        assert_eq!(finest_of("q /Im Do Q BT (word) Tj ET"), None);
        assert_eq!(finest_of("/Missing Do"), None);
        assert_eq!(finest_of(""), None);
    }
}
