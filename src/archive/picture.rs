//! Pictures of pages for the screen. A page of a PDF is drawn again, larger, where the usual size
//! would be blurred. The idea is from Komaz 0.3 (https://github.com/foxdie987/komaz).

use super::pdf::PdfPages;
use super::{ArchiveBackend, ComicArchive};
use crate::loader::guarded;
use crate::scale::{self, Fit, Picture, Reserve};
use crate::trim;
use image::DynamicImage;
use std::sync::Arc;

impl ComicArchive {
    /// A page in the size it is wanted in. `most` is the longest side the graphics card takes.
    pub fn picture(&self, index: usize, fit: Fit, most: usize) -> Result<Picture, String> {
        match &self.backend {
            ArchiveBackend::Pdf(pdf) => self.drawn(pdf, index, fit, most),
            // The analysis may want the same page; zooming wants it again in another size.
            _ => Ok(scale::picture(self.own_page(index)?, fit, most)),
        }
    }

    /// A copy of the page that is shared with the analysis and the cleanup.
    fn own_page(&self, index: usize) -> Result<DynamicImage, String> {
        self.shared_page(index).map(Arc::unwrap_or_clone)
    }

    fn drawn(&self, pdf: &PdfPages, page: usize, fit: Fit, most: usize) -> Result<Picture, String> {
        let (size, more) = pdf.sizes(page)?;
        // How much larger it has to be drawn, and how much larger it could be.
        let larger = |size: [usize; 2]| {
            let reserve = more.min(most as f32 / size[0].max(size[1]).max(1) as f32);
            (fit.enlargement(size).min(reserve), reserve)
        };
        let again = |times: f32| guarded(|| pdf.draw_larger(page, times).map(DynamicImage::from));

        let (times, reserve) = larger(size);
        if trim::code() == 0
            && scale::is_larger(times)
            && let Ok(image) = again(times)
        {
            return Ok(enlarged(image, times, reserve));
        }
        // What is shared has its borders cut off already.
        let image = if trim::code() == 0 {
            self.own_page(page)?
        } else {
            DynamicImage::from(pdf.draw(page)?)
        };
        // Looked at in the usual size only, or the page would move a little with every zoom.
        let trim = trim::look_at(&self.path, page, &image);
        let cut = |image| match &trim {
            Some(trim) => trim.cut(image),
            None => image,
        };
        let image = cut(image);
        let (times, reserve) = larger([image.width() as usize, image.height() as usize]);
        if scale::is_larger(times) {
            return Ok(match again(times) {
                Ok(larger) => enlarged(cut(larger), times, reserve),
                // Better a little blurred than not at all, and not tried again.
                Err(_) => scale::picture(image, Fit::FULL, most),
            });
        }
        let mut picture = scale::picture(image, fit, most);
        picture.reserve.most *= reserve.max(1.0);
        Ok(picture)
    }
}

/// A page drawn `times` larger than usual, of the `reserve` times that it could be.
fn enlarged(image: DynamicImage, times: f32, reserve: f32) -> Picture {
    let mut picture = scale::picture(image, Fit::FULL, usize::MAX);
    picture.reserve = Reserve {
        full: 1.0 / times,
        most: reserve / times,
    };
    picture
}

#[cfg(test)]
mod tests {
    use super::super::pdf::tests::{DRAWING, pdf_with};
    use super::*;

    /// A page of 100 by 200 points, made for each of the wishes.
    fn pictures(name: &str, content: &str, wishes: &[(Fit, usize)]) -> Vec<Picture> {
        let name = format!("paneltrail-{name}-{}.pdf", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, pdf_with(content)).unwrap();
        let comic = ComicArchive::open(&path);
        std::fs::remove_file(&path).unwrap();
        let comic = comic.unwrap();
        let picture = |&(fit, most)| {
            let picture = comic.picture(0, fit, most).unwrap();
            // Or it would be made again and again.
            let fits = scale::fits(picture.image.size, picture.reserve, fit);
            assert!(fits, "{fit:?} {:?}", picture.image.size);
            picture
        };
        wishes.iter().map(picture).collect()
    }

    #[test]
    fn a_page_is_drawn_larger_when_it_is_zoomed_in() {
        let room = |height| Fit::Room([9000, height]);
        let wishes = [
            (room(900), 8192),
            (Fit::FULL, 8192),
            (room(3000), 8192),
            (room(900).in_full(), 8192),
            (room(3000).in_full(), 8192),
            (room(3000), 2700),
            (room(3000), 2000),
        ];
        let made = pictures("larger", DRAWING, &wishes);
        let heights: Vec<usize> = made.iter().map(|p| p.image.size[1]).collect();
        for (height, wanted) in heights
            .iter()
            .zip([900, 2400, 3000, 2400, 3000, 2700, 2000])
        {
            assert!(height.abs_diff(wanted) <= 1, "{heights:?}");
        }
        // Black begins in the middle, from one line of pixels to the next.
        let sharp = &made[2].image;
        let line = |y: usize| sharp.pixels[y * sharp.size[0] + 700].r();
        assert!(line(1497) > 250 && line(1502) < 5);
        // The one for the usual size is not good enough any more, and the other way round.
        assert!(!scale::fits(
            made[1].image.size,
            made[1].reserve,
            room(3000)
        ));
        assert!(!scale::fits(sharp.size, made[2].reserve, room(900)));
        assert!(scale::fits(sharp.size, made[2].reserve, Fit::FULL));
    }

    #[test]
    fn a_scan_is_not_drawn_larger() {
        let scan = "q 100 0 0 200 0 0 cm /Im Do Q";
        let made = pictures("scan", scan, &[(Fit::Room([9000, 3000]), 8192)]);
        assert_eq!(made[0].image.size, [1200, 2400]);
    }
}
