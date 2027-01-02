// Based on a file of Komaz (https://github.com/foxdie987/komaz) 0.3.0, changed for Paneltrail.
//! PDF files: a comic saved as a PDF is read like an archive of its pages. Each page is drawn
//! by hayro (pure Rust) into a picture, which goes on as any page of an archive does.

use super::pdf_detail;
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::hayro_syntax::page::Page;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use image::RgbImage;
use std::path::Path;
use std::sync::Arc;

/// The height in pixels a page is drawn at: as sharp as a good scan of a comic page.
const PAGE_HEIGHT: f32 = 2400.0;
/// No side of a drawn page is longer than this, the largest texture that is uploaded.
const LONGEST_SIDE: f32 = 8192.0;
/// No page is drawn with more pixels than this to be sharp when zoomed in, which take some
/// 170 MB of graphics memory.
const MOST_PIXELS: f32 = 32e6;
/// No PDF is larger than this; a larger file is not a comic.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;

pub struct PdfPages {
    pdf: Pdf,
}

impl PdfPages {
    pub(super) fn open(path: &Path) -> Result<Self, String> {
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        if size > MAX_FILE_BYTES {
            return Err("This PDF is too large to be a comic.".into());
        }
        let bytes = std::fs::read(path).map_err(|e| format!("Failed to read PDF file: {e}"))?;
        let pdf = Pdf::new(Arc::new(bytes))
            .map_err(|e| format!("Failed to open PDF (encrypted PDFs are not supported): {e:?}"))?;
        if pdf.pages().is_empty() {
            return Err("No pages found in this PDF.".into());
        }
        Ok(Self { pdf })
    }

    pub(super) fn len(&self) -> usize {
        self.pdf.pages().len()
    }

    fn page(&self, index: usize) -> Result<&Page<'_>, String> {
        let page = self.pdf.pages().get(index);
        page.ok_or_else(|| format!("Page index {index} out of bounds"))
    }

    /// The size in pixels a page is drawn at by [`Self::draw`], and how many times larger it
    /// can be drawn to show more.
    pub(super) fn sizes(&self, index: usize) -> Result<([usize; 2], f32), String> {
        let page = self.page(index)?;
        let (width, height) = page.render_dimensions();
        let scale = scale_for(width, height);
        let most = largest_scale(width, height, pdf_detail::finest(page));
        let side = |length: f32| (length * scale) as usize;
        Ok(([side(width), side(height)], (most / scale).max(1.0)))
    }

    /// A page drawn on white.
    pub(super) fn draw(&self, index: usize) -> Result<RgbImage, String> {
        self.draw_larger(index, 1.0)
    }

    /// A page drawn on white, so many times larger than usual.
    pub(super) fn draw_larger(&self, index: usize, times: f32) -> Result<RgbImage, String> {
        let page = self.page(index)?;
        let (width, height) = page.render_dimensions();
        let scale = scale_for(width, height) * times;
        let settings = PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        };
        let cache = RenderCache::new();
        let interpreter = InterpreterSettings::default();
        let pixmap = render(
            page,
            &cache,
            &interpreter,
            &RenderSettings::default(),
            &settings,
        );
        let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
        // On white everything is opaque, so the colours need no unpremultiplying.
        let mut page = RgbImage::new(width, height);
        let drawn = pixmap.data_as_u8_slice().chunks_exact(4);
        for (to, from) in page.chunks_exact_mut(3).zip(drawn) {
            to.copy_from_slice(&from[..3]);
        }
        Ok(page)
    }
}

/// How much a page of this size in points is enlarged to be drawn.
fn scale_for(width: f32, height: f32) -> f32 {
    let (width, height) = (width.max(1.0), height.max(1.0));
    let largest = (LONGEST_SIDE / width).min(LONGEST_SIDE / height).min(16.0);
    (PAGE_HEIGHT / height).max(0.1).min(largest)
}

/// The most a page is enlarged, where `finest` is the enlargement that shows all of its detail.
fn largest_scale(width: f32, height: f32, finest: Option<f32>) -> f32 {
    let (width, height) = (width.max(1.0), height.max(1.0));
    let sides = (LONGEST_SIDE / width).min(LONGEST_SIDE / height);
    let pixels = (MOST_PIXELS / (width * height)).sqrt();
    let limit = sides.min(pixels).min(16.0);
    finest.map_or(limit, |finest| limit.min(finest))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn a_page_is_drawn_about_as_high_as_a_scan() {
        // A4 in points.
        let scale = scale_for(595.0, 842.0);
        assert!((842.0 * scale - PAGE_HEIGHT).abs() < 1.0);
    }

    /// Black in the lower half of the page.
    pub(in crate::archive) const DRAWING: &str = "0 0 0 rg 0 0 100 100 re f";

    /// A PDF of one page, 100 by 200 points, black in its lower half.
    pub(in crate::archive) fn one_page_pdf() -> Vec<u8> {
        pdf_with(DRAWING)
    }

    /// A PDF of one page, 100 by 200 points, that can show a picture `Im` of 50 by 100 pixels.
    pub(in crate::archive) fn pdf_with(content: &str) -> Vec<u8> {
        let pixels = "7".repeat(50 * 100);
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 200] /Contents 4 0 R \
             /Resources << /XObject << /Im 5 0 R >> >> >>"
                .to_string(),
            format!(
                "<< /Length {} >>\nstream\n{content}\nendstream",
                content.len()
            ),
            format!(
                "<< /Type /XObject /Subtype /Image /Width 50 /Height 100 /ColorSpace /DeviceGray \
                 /BitsPerComponent 8 /Length {} >>\nstream\n{pixels}\nendstream",
                pixels.len()
            ),
        ];
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n{object}\nendobj\n", i + 1).bytes());
        }
        let xref = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
        for offset in offsets {
            pdf.extend(format!("{offset:010} 00000 n \n").bytes());
        }
        pdf.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .bytes(),
        );
        pdf
    }

    #[test]
    fn a_pdf_is_read_like_an_archive_of_its_pages() {
        let path = std::env::temp_dir().join(format!("paneltrail-{}.pdf", std::process::id()));
        std::fs::write(&path, one_page_pdf()).unwrap();
        assert!(super::super::is_supported_archive(&path));
        let comic = super::super::ComicArchive::open(&path).unwrap();
        assert_eq!(comic.page_count(), 1);
        let page = comic.load_page(0).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(page.height(), PAGE_HEIGHT as u32);
        assert_eq!(page.width(), PAGE_HEIGHT as u32 / 2);
        // White above, black below.
        assert!(page.get_pixel(600, 300).0[..3].iter().all(|c| *c > 240));
        assert!(page.get_pixel(600, 2100).0[..3].iter().all(|c| *c < 15));
    }

    #[test]
    fn a_page_is_not_enlarged_without_an_end() {
        // A4 at the largest zoom.
        let scale = largest_scale(595.0, 842.0, None);
        assert!(842.0 * scale > 6500.0 && 595.0 * 842.0 * scale * scale <= MOST_PIXELS * 1.001);
        assert_eq!(largest_scale(595.0, 842.0, Some(4.0)), 4.0);
        assert!(largest_scale(300.0, 9000.0, None) * 9000.0 <= LONGEST_SIDE + 0.5);
    }

    #[test]
    fn a_very_wide_page_stays_within_the_largest_texture() {
        let scale = scale_for(20_000.0, 500.0);
        assert!(20_000.0 * scale <= LONGEST_SIDE + 0.5);
    }
}
