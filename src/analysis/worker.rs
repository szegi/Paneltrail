//! The worker thread's side: what it does with each command, and the pages it decodes for it.

use super::{
    AnalysisEvent, Cmd, DECODED_PAGES_KEPT, Decoded, Downloadable, Generation, PageIndex, Worker,
};
use crate::archive::ComicArchive;
use crate::geometry::NormRect;
use crate::lettering;
use crate::loader::guarded;
use crate::panels::DetectorKind;
use crate::translate::{self, TranslationCache, TranslationSettings};
use crate::trim;
use image::RgbaImage;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

impl Worker {
    fn send(&self, event: AnalysisEvent) {
        let _ = self.events.send(event);
        self.ctx.request_repaint();
    }

    pub(super) fn handle(&mut self, cmd: Cmd) {
        // Work for a comic that is no longer open is dropped.
        if cmd.generation().is_some_and(|g| g != self.generation) {
            return;
        }
        match cmd {
            Cmd::Open { generation, path } => self.open(generation, &path),
            Cmd::Detect {
                generation,
                page,
                kind,
                custom_model,
            } => {
                let result = guarded(|| {
                    let image = self.page(page.get())?;
                    self.detectors.detect(&image, kind, custom_model.as_ref())
                });
                self.send(AnalysisEvent::Panels {
                    generation,
                    page,
                    kind,
                    result,
                });
            }
            Cmd::Translate {
                generation,
                page,
                settings,
                rtl,
                refresh,
            } => self.translate(generation, page.get(), *settings, rtl, refresh),
            Cmd::LoadTranslation {
                generation,
                page,
                fingerprint,
            } => self.load_translation(generation, page.get(), fingerprint),
            Cmd::Download { item } => self.download(item),
            Cmd::Balloons { generation, page } => {
                let result = guarded(|| {
                    let image = self.page(page.get())?;
                    self.find_balloons(&image)
                });
                self.send(AnalysisEvent::Balloons {
                    generation,
                    page,
                    result,
                });
            }
            Cmd::Paper { generation, page } => {
                let map = guarded(|| {
                    let image = self.page(page.get())?;
                    Ok(crate::fog::PaperMap::find(&image))
                });
                let map = map.ok().flatten();
                self.send(AnalysisEvent::Paper {
                    generation,
                    page,
                    map,
                });
            }
            Cmd::CutBalloons {
                generation,
                page,
                balloons,
            } => {
                let Ok(image) = self.page(page.get()) else {
                    return;
                };
                self.in_background(move || {
                    let cut = crate::cards::cut_balloons(&image, &balloons);
                    AnalysisEvent::BalloonsCut {
                        generation,
                        page,
                        cut,
                    }
                });
            }
            Cmd::Card {
                generation,
                page,
                pick,
            } => {
                let result = guarded(|| {
                    let image = self.as_on_screen(page.get())?;
                    Ok(crate::cards::Source::cut(&image, page.get(), &pick))
                });
                self.send(AnalysisEvent::Card {
                    generation,
                    page,
                    result,
                });
            }
            Cmd::Depth {
                generation,
                page,
                kind,
                panels,
            } => self.measure_depth(generation, page.get(), kind, panels),
            Cmd::Extract {
                generation,
                request,
                page,
                prompts,
            } => {
                let result = guarded(|| {
                    let image = self.page(page.get())?;
                    self.segment(generation, page.get(), &image, &prompts)
                });
                self.send(AnalysisEvent::Extracted { request, result });
            }
            Cmd::Xray {
                request,
                page,
                target,
                panel,
                xray,
                translation,
                ..
            } => {
                let image = match self.page(page.get()) {
                    Ok(image) => image,
                    Err(e) => {
                        return self.send(AnalysisEvent::Xray {
                            request,
                            result: Err(e),
                        });
                    }
                };
                self.in_background(move || {
                    let result = guarded(|| {
                        crate::xray::inspect(&image, target, panel, &xray, &translation)
                    });
                    AnalysisEvent::Xray { request, result }
                });
            }
        }
    }

    fn open(&mut self, generation: Generation, path: &Path) {
        self.generation = generation;
        self.decoded.clear();
        self.archive = ComicArchive::open(path).ok();
        self.comic = path.to_path_buf();
        let cache = TranslationCache::for_comic(path);
        self.send(AnalysisEvent::TranslationsKept {
            generation,
            pages: (cache.pages().into_iter())
                .map(|(page, how)| (PageIndex::new(page), how))
                .collect(),
        });
        self.cache = Some(Arc::new(Mutex::new(cache)));
    }

    /// Does `work` on a thread of its own, and sends what it returns.
    fn in_background(&self, work: impl FnOnce() -> AnalysisEvent + Send + 'static) {
        let events = self.events.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let _ = events.send(work());
            ctx.request_repaint();
        });
    }

    /// The page as it is on screen, with its colors.
    fn as_on_screen(&mut self, page: usize) -> Result<Arc<image::RgbaImage>, String> {
        match crate::retouch::finished(&self.comic, page) {
            Some(image) => {
                let image = image::DynamicImage::ImageRgb8(image);
                Ok(Arc::new(image.into_rgba8()))
            }
            None => self.page(page),
        }
    }

    #[cfg(feature = "onnx")]
    fn find_balloons(&mut self, image: &RgbaImage) -> Result<Vec<NormRect>, String> {
        translate::find_balloons(&mut self.balloon_finder, image)
    }

    #[cfg(not(feature = "onnx"))]
    fn find_balloons(&mut self, _image: &RgbaImage) -> Result<Vec<NormRect>, String> {
        Err("Finding balloons needs Paneltrail built with the `onnx` feature.".into())
    }

    fn measure_depth(
        &mut self,
        generation: Generation,
        page: usize,
        kind: DetectorKind,
        panels: Vec<NormRect>,
    ) {
        let image = self.page(page);
        #[cfg(feature = "onnx")]
        let depth = self.depth.clone();
        let events = self.events.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            #[cfg(feature = "onnx")]
            let result = guarded(|| {
                let mut depth = depth.lock().unwrap_or_else(|e| e.into_inner());
                let image = image?;
                depth.measure(&image, &panels)
            });
            #[cfg(not(feature = "onnx"))]
            let result = image.and_then(|_| {
                let _ = panels;
                Err("The depth effect needs Paneltrail built with the `onnx` feature.".into())
            });
            let _ = events.send(AnalysisEvent::Depth {
                generation,
                page: PageIndex::new(page),
                kind,
                result,
            });
            ctx.request_repaint();
        });
    }

    #[cfg(feature = "onnx")]
    fn segment(
        &mut self,
        generation: Generation,
        page: usize,
        image: &RgbaImage,
        prompts: &[crate::extract::Prompt],
    ) -> Result<crate::extract::Cutout, String> {
        self.segmenter.segment((generation, page), image, prompts)
    }

    #[cfg(not(feature = "onnx"))]
    fn segment(
        &mut self,
        _generation: Generation,
        _page: usize,
        _image: &RgbaImage,
        _prompts: &[crate::extract::Prompt],
    ) -> Result<crate::extract::Cutout, String> {
        Err("Object extraction needs Paneltrail built with the `onnx` feature.".into())
    }

    fn translate(
        &mut self,
        generation: Generation,
        page: usize,
        settings: TranslationSettings,
        rtl: bool,
        refresh: bool,
    ) {
        let fingerprint = settings.fingerprint();
        let Some(cache) = self.cache.clone() else {
            return;
        };
        let done = |result| AnalysisEvent::Translated {
            generation,
            page: PageIndex::new(page),
            fingerprint: fingerprint.clone(),
            result,
        };
        let known = cache
            .lock()
            .is_ok_and(|cache| cache.get(page, &fingerprint).is_some());
        if known && !refresh {
            return self.send(done(Ok(())));
        }
        // The page cleanup may be changed before the answer is there.
        let Decoded { image, trim } = match self.decoded(page) {
            Ok(decoded) => decoded,
            Err(message) => return self.send(done(Err(message))),
        };
        let events = self.events.clone();
        let ctx = self.ctx.clone();
        let turn = translate::turns::Turn::new(generation, page);
        thread::spawn(move || {
            let result = guarded(|| translate::translate_page(&image, &settings, rtl, &turn)).map(
                |mut translation| {
                    for bubble in &mut translation.bubbles {
                        bubble.rect = trim.map_or(bubble.rect, |trim| trim.in_file(bubble.rect));
                    }
                    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                    cache.put(page, &fingerprint, translation);
                },
            );
            let _ = events.send(AnalysisEvent::Translated {
                generation,
                page: PageIndex::new(page),
                fingerprint,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn load_translation(&mut self, generation: Generation, page: usize, fingerprint: String) {
        let translation = self
            .cache
            .as_ref()
            .and_then(|cache| cache.lock().ok()?.get(page, &fingerprint));
        let Some(mut translation) = translation else {
            return;
        };
        // Without the picture the translation still shows, in plain boxes.
        let image = self.page(page).ok();
        for bubble in &mut translation.bubbles {
            bubble.rect = trim::shown(&self.comic, page, bubble.rect);
        }
        let events = self.events.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let balloons = image.map_or_else(Vec::new, |image| {
                let bubbles = translation.bubbles.iter();
                bubbles
                    .map(|bubble| lettering::blank_balloon(&image, &bubble.rect))
                    .collect()
            });
            let _ = events.send(AnalysisEvent::TranslationLoaded {
                generation,
                page: PageIndex::new(page),
                fingerprint,
                translation,
                balloons,
            });
            ctx.request_repaint();
        });
    }

    fn download(&self, item: Downloadable) {
        let events = self.events.clone();
        let ctx = self.ctx.clone();
        thread::spawn(move || {
            let total = item.bytes();
            let mut done = 0u64;
            let mut last_reported = 0u64;
            let mut result = Ok(());
            for pack in item.packs().into_iter().filter(|p| !p.is_installed()) {
                let step = crate::models::download(pack, |received, _| {
                    let received = done + received;
                    if received - last_reported >= total / 100 {
                        last_reported = received;
                        let _ = events.send(AnalysisEvent::DownloadProgress {
                            item,
                            received,
                            total,
                        });
                        ctx.request_repaint();
                    }
                });
                done += pack.bytes;
                if let Err(e) = step {
                    result = Err(e);
                    break;
                }
            }
            let _ = events.send(AnalysisEvent::Downloaded { item, result });
            ctx.request_repaint();
        });
    }

    fn page(&mut self, index: usize) -> Result<Arc<RgbaImage>, String> {
        self.decoded(index).map(|decoded| decoded.image)
    }

    fn decoded(&mut self, index: usize) -> Result<Decoded, String> {
        if let Some((_, decoded)) = self.decoded.iter().find(|(i, _)| *i == index) {
            return Ok(decoded.clone());
        }
        let archive = self
            .archive
            .as_ref()
            .ok_or("The comic could not be opened for analysis")?;
        // Most often the reader has just decoded the very page.
        let wanted = trim::code();
        let image = Arc::new(archive.shared_page(index)?.to_rgba8());
        let trim = trim::of(&self.comic, index);
        if trim::code() != wanted {
            return Err("The page cleanup was changed meanwhile".into());
        }
        let decoded = Decoded { image, trim };
        self.decoded.push_back((index, decoded.clone()));
        if self.decoded.len() > DECODED_PAGES_KEPT {
            self.decoded.pop_front();
        }
        Ok(decoded)
    }
}
