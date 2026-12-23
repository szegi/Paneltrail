//! Keeping made pictures as JPEG files, so that they need not be made again.

use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;
use std::path::Path;

/// Saves a picture under another name first, so that a file cut off halfway is never taken for a
/// whole one. The encoder hands out a few bytes at a time, and writing each to the disk would take
/// far longer than making the picture; so it is all put together before.
pub fn keep(picture: &RgbImage, file: &Path, quality: u8) -> Result<(), String> {
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode_image(picture)
        .map_err(|e| e.to_string())?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    }
    let draft = file.with_extension("tmp");
    let written = std::fs::write(&draft, bytes).and_then(|()| std::fs::rename(&draft, file));
    written.map_err(|e| {
        let _ = std::fs::remove_file(&draft);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_kept_whole_and_leaves_no_draft() {
        let folder = std::env::temp_dir().join(format!("paneltrail-jpeg-{}", std::process::id()));
        let file = folder.join("covers").join("one.jpg");
        let picture = RgbImage::from_pixel(30, 20, image::Rgb([200, 10, 10]));
        keep(&picture, &file, 90).unwrap();
        keep(&picture, &file, 90).unwrap();
        assert_eq!(image::image_dimensions(&file).unwrap(), (30, 20));
        assert_eq!(
            std::fs::read_dir(file.parent().unwrap()).unwrap().count(),
            1
        );

        // A folder in its place: it cannot be saved, and nothing is left behind.
        let taken = folder.join("taken.jpg");
        std::fs::create_dir_all(taken.join("inside")).unwrap();
        assert!(keep(&picture, &taken, 90).is_err());
        assert!(!folder.join("taken.tmp").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
