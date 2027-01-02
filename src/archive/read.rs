// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Reading pages: all of them in a row, or one by one, with a cap on how large a page may be.

use super::unpacking::READ_AHEAD;
use super::{ArchiveBackend, ComicArchive, MAX_PREALLOC_BYTES, PageFile, RECENT_KEPT};
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, PoisonError};

impl ComicArchive {
    /// Hands over the files of all pages, packed as they are, until `visit` returns false. Zip
    /// archives start around the page `first`; the others are read once from start to end, as
    /// picking single files out of them is slow.
    pub fn read_all(
        path: &Path,
        first: usize,
        visit: &mut dyn FnMut(usize, PageFile) -> bool,
    ) -> Result<(), String> {
        let index_of = |names: &[String]| -> HashMap<String, usize> {
            names.iter().cloned().zip(0..).collect()
        };
        match Self::open(path)?.backend {
            ArchiveBackend::Zip(zip) => {
                let mut order: Vec<usize> = (0..zip.pages.len()).collect();
                order.sort_by_key(|page| page.abs_diff(first));
                for page in order {
                    // A damaged page is handed over empty, and does not decode.
                    let file = zip.file(page).unwrap_or(PageFile::Read(Vec::new()));
                    if !visit(page, file) {
                        break;
                    }
                }
            }
            ArchiveBackend::Streamed { folder, pages } => {
                // Only the pages that have arrived: this is not worth waiting for.
                let mut order: Vec<usize> = (0..pages).collect();
                order.sort_by_key(|page| page.abs_diff(first));
                for page in order {
                    let Ok(bytes) = std::fs::read(crate::streamed::page_path(&folder, page)) else {
                        continue;
                    };
                    if !visit(page, PageFile::Read(bytes)) {
                        break;
                    }
                }
            }
            ArchiveBackend::SevenZApart(apart) => {
                let mut order: Vec<usize> = (0..apart.names.len()).collect();
                order.sort_by_key(|page| page.abs_diff(first));
                for page in order {
                    let file = apart.file(page).unwrap_or(PageFile::Read(Vec::new()));
                    if !visit(page, file) {
                        break;
                    }
                }
            }
            ArchiveBackend::Pdf(pdf) => {
                let mut order: Vec<usize> = (0..pdf.len()).collect();
                order.sort_by_key(|page| page.abs_diff(first));
                for page in order {
                    if !visit(page, PageFile::ToDraw(pdf.clone(), page)) {
                        break;
                    }
                }
            }
            ArchiveBackend::SevenZCached { pages } => {
                for (page, bytes) in pages.into_iter().enumerate() {
                    if !visit(page, PageFile::Kept(bytes)) {
                        break;
                    }
                }
            }
            ArchiveBackend::SevenZStream { reader, names } => {
                let index = index_of(&names);
                let mut reader = reader.lock().unwrap_or_else(PoisonError::into_inner);
                reader
                    .for_each_entries(|entry, data| {
                        let Some(&page) = index.get(entry.name()) else {
                            return Ok(true);
                        };
                        let bytes = read_page(data, entry.size())?;
                        Ok(visit(page, PageFile::Read(bytes)))
                    })
                    .map_err(|e| format!("Failed to decompress 7Z/CB7 archive: {e}"))?;
            }
            ArchiveBackend::Rar { path, names } => {
                let index = index_of(&names);
                let mut archive = unrar::Archive::new(&path)
                    .open_for_processing()
                    .map_err(|e| format!("Failed to reopen RAR archive: {e}"))?;
                while let Some(header) = archive
                    .read_header()
                    .map_err(|e| format!("Failed to read RAR header: {e}"))?
                {
                    let name = header.entry().filename.to_string_lossy().into_owned();
                    archive = if let Some(&page) = index.get(&name) {
                        if header.entry().unpacked_size > MAX_PAGE_BYTES {
                            return Err(too_large(&name));
                        }
                        let (bytes, next) = header
                            .read()
                            .map_err(|e| format!("Failed to decompress '{name}': {e}"))?;
                        if !visit(page, PageFile::Read(bytes)) {
                            break;
                        }
                        next
                    } else {
                        header
                            .skip()
                            .map_err(|e| format!("Failed to skip RAR entry: {e}"))?
                    };
                }
            }
        }
        Ok(())
    }

    /// The image file of a page. Several threads can ask at once.
    /// Whether a page can be read without waiting for it to arrive.
    pub fn has_arrived(&self, index: usize) -> bool {
        match &self.backend {
            ArchiveBackend::Streamed { folder, .. } => crate::streamed::is_settled(folder, index),
            _ => true,
        }
    }

    pub fn page_file(&self, index: usize) -> Result<PageFile, String> {
        let recent = || self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        match &self.backend {
            ArchiveBackend::Zip(zip) => return zip.file(index),
            ArchiveBackend::SevenZApart(apart) => return apart.file(index),
            ArchiveBackend::Pdf(pdf) => {
                if index >= pdf.len() {
                    return Err(format!("Page index {index} out of bounds"));
                }
                return Ok(PageFile::ToDraw(pdf.clone(), index));
            }
            ArchiveBackend::SevenZCached { pages } => {
                return pages
                    .get(index)
                    .map(|bytes| PageFile::Kept(bytes.clone()))
                    .ok_or_else(|| format!("Page index {index} out of bounds"));
            }
            ArchiveBackend::Streamed { folder, pages } => {
                if index >= *pages {
                    return Err(format!("Page index {index} out of bounds"));
                }
                return crate::streamed::page(folder, index).map(PageFile::Read);
            }
            ArchiveBackend::SevenZStream { .. } | ArchiveBackend::Rar { .. } => {}
        }
        let kept = || {
            let recent = recent();
            let (_, bytes) = recent.iter().find(|(page, _)| *page == index)?;
            Some(bytes.clone())
        };
        let _run = match self.unpacking.wait_or_begin(index, kept) {
            Ok(bytes) => return Ok(PageFile::Kept(bytes)),
            Err(run) => run,
        };
        // Getting at a page of these means unpacking all before it, so the pages that are
        // probably read next are kept from the same pass.
        let pages = self.unpack_from(index)?;
        let mut found = None;
        let mut recent = recent();
        for (page, bytes) in pages.into_iter().rev() {
            let bytes = Arc::new(bytes);
            if page == index {
                found = Some(bytes.clone());
            }
            recent.retain(|(kept, _)| *kept != page);
            recent.push_front((page, bytes));
        }
        recent.truncate(RECENT_KEPT);
        found
            .map(PageFile::Kept)
            .ok_or_else(|| format!("Page {} was not found in the archive", index + 1))
    }

    /// The files of the page `first` and of the few after it, from one pass over the archive.
    fn unpack_from(&self, first: usize) -> Result<Vec<(usize, Vec<u8>)>, String> {
        let wanted = |names: &[String]| -> Result<HashMap<String, usize>, String> {
            if first >= names.len() {
                return Err(format!("Page index {first} out of bounds"));
            }
            let last = (first + READ_AHEAD).min(names.len());
            Ok((first..last)
                .map(|page| (names[page].clone(), page))
                .collect())
        };
        let mut pages = Vec::new();
        match &self.backend {
            ArchiveBackend::SevenZStream { reader, names } => {
                let wanted = wanted(names)?;
                let mut reader = reader.lock().unwrap_or_else(PoisonError::into_inner);
                reader
                    .for_each_entries(|entry, data| {
                        let Some(&page) = wanted.get(entry.name()) else {
                            return Ok(true);
                        };
                        let bytes = read_page(data, entry.size())?;
                        pages.push((page, bytes));
                        Ok(pages.len() < wanted.len())
                    })
                    .map_err(|e| format!("Failed to decompress 7Z/CB7 archive: {e}"))?;
            }
            ArchiveBackend::Rar { path, names } => {
                let wanted = wanted(names)?;
                let mut archive = unrar::Archive::new(path)
                    .open_for_processing()
                    .map_err(|e| format!("Failed to reopen RAR archive: {e}"))?;
                while pages.len() < wanted.len()
                    && let Some(header) = archive
                        .read_header()
                        .map_err(|e| format!("Failed to read RAR header: {e}"))?
                {
                    let entry = header.entry();
                    let name = entry.filename.to_string_lossy().into_owned();
                    archive = match wanted.get(&name) {
                        Some(&page) => {
                            if entry.unpacked_size > MAX_PAGE_BYTES {
                                return Err(too_large(&name));
                            }
                            let (bytes, next) = header
                                .read()
                                .map_err(|e| format!("Failed to decompress '{name}': {e}"))?;
                            pages.push((page, bytes));
                            next
                        }
                        None => header
                            .skip()
                            .map_err(|e| format!("Failed to skip RAR entry: {e}"))?,
                    };
                }
            }
            ArchiveBackend::Zip(_)
            | ArchiveBackend::SevenZApart(_)
            | ArchiveBackend::Pdf(_)
            | ArchiveBackend::SevenZCached { .. }
            | ArchiveBackend::Streamed { .. } => {
                return Err("These pages are read one by one".into());
            }
        }
        Ok(pages)
    }

    /// Straightened and without its borders, if that is wanted.
    pub fn decode_page(&self, index: usize) -> Result<image::DynamicImage, String> {
        let image = self
            .page_file(index)?
            .decode()
            .map_err(|e| format!("Failed to decode page {}: {e}", index + 1))?;
        Ok(crate::trim::apply(&self.path, index, image))
    }

    /// What one of the [`trim::code`](crate::trim::code)s does to a page.
    pub fn trim_of(&self, index: usize, code: u8) -> Option<crate::trim::Trim> {
        let image = self.page_file(index).ok()?.decode().ok()?;
        crate::trim::with_code(&image, code)
    }

    pub fn load_page(&self, index: usize) -> Result<image::RgbaImage, String> {
        Ok(self.decode_page(index)?.into_rgba8())
    }
}

/// No page of a comic is near this; a larger one is a broken or hostile file that would use up
/// the memory when unpacked.
pub(super) const MAX_PAGE_BYTES: u64 = 256 * 1024 * 1024;

pub(super) fn too_large(name: &str) -> String {
    format!("'{name}' is too large to be a page")
}

/// Unpacks a page, stopping at [`MAX_PAGE_BYTES`] whatever size the archive gives for it.
pub(super) fn read_page(data: &mut dyn Read, size: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(size.min(MAX_PREALLOC_BYTES) as usize);
    data.take(MAX_PAGE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PAGE_BYTES {
        return Err(std::io::Error::other("a page is too large"));
    }
    Ok(bytes)
}
