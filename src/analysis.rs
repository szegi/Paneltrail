//! Background worker for page analysis: panel detection, translation and model
//! downloads. It opens its own handle on the archive so it never competes with
//! the page loader that feeds the screen. Slow network work (translation,
//! downloads) runs on short-lived threads so detection stays responsive.

use crate::archive::ComicArchive;
use crate::geometry::NormRect;
use crate::lettering::{self, Balloon};
use crate::panels::{DetectorKind, PanelDetectors};
use crate::translate::{self, PageTranslation, TranslationCache, TranslationSettings};
use crate::trim;
use image::RgbaImage;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

const DECODED_PAGES_KEPT: usize = 3;

enum Cmd {
    Open {
        generation: u64,
        path: PathBuf,
    },
    Detect {
        generation: u64,
        page: usize,
        kind: DetectorKind,
        custom_model: Option<PathBuf>,
    },
    Translate {
        generation: u64,
        page: usize,
        settings: Box<TranslationSettings>,
        rtl: bool,
        refresh: bool,
    },
    /// Fetches a translation that is already there, with the page's blank balloons.
    LoadTranslation {
        generation: u64,
        page: usize,
        fingerprint: String,
    },
    Download {
        item: Downloadable,
    },
    Depth {
        generation: u64,
        page: usize,
        kind: DetectorKind,
        panels: Vec<NormRect>,
    },
    Balloons {
        generation: u64,
        page: usize,
    },
    /// Find the bare paper around the panels of a page.
    Paper {
        generation: u64,
        page: usize,
    },
    /// Cut the balloons of a page out of it.
    CutBalloons {
        generation: u64,
        page: usize,
        balloons: Vec<NormRect>,
    },
    Card {
        generation: u64,
        page: usize,
        pick: crate::cards::Pick,
    },
    Extract {
        generation: u64,
        request: u64,
        page: usize,
        prompts: Vec<crate::extract::Prompt>,
    },
    Xray {
        generation: u64,
        request: u64,
        page: usize,
        target: crate::xray::Target,
        panel: Option<NormRect>,
        xray: Box<crate::xray::XraySettings>,
        translation: Box<TranslationSettings>,
    },
}

/// Something the user can download from Settings: a detector or the offline manga reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Downloadable {
    Detector(DetectorKind),
    OfflineReader,
    MangaReader,
    Segmenter,
    DepthModel,
    SeriesNames,
    Upscaler,
    Colorizer,
    BalloonFinder,
    Translator(crate::translate::offline::OfflinePack),
}

impl Downloadable {
    pub fn packs(self) -> Vec<crate::models::ModelPack> {
        match self {
            Self::Detector(kind) => kind.pack().into_iter().collect(),
            Self::OfflineReader => crate::models::OFFLINE_READER.to_vec(),
            Self::MangaReader => crate::models::LOCAL_MANGA_READER.to_vec(),
            Self::Segmenter => crate::models::SEGMENTER.to_vec(),
            Self::Upscaler => vec![crate::models::UPSCALER],
            Self::Colorizer => vec![crate::models::COLORIZER],
            Self::SeriesNames => crate::models::SERIES_NAMES.to_vec(),
            Self::DepthModel => vec![crate::models::DEPTH_ANYTHING],
            Self::BalloonFinder => vec![crate::models::COMIC_TEXT_DETECTOR],
            Self::Translator(pack) => pack.packs(),
        }
    }

    /// What is left to download: a part added later is all a reader who has the rest gets.
    pub fn megabytes(self) -> u64 {
        let missing: Vec<_> = self
            .packs()
            .into_iter()
            .filter(|p| !p.is_installed())
            .collect();
        if missing.is_empty() {
            crate::models::total_megabytes(&self.packs())
        } else {
            crate::models::total_megabytes(&missing)
        }
    }

    pub fn bytes(self) -> u64 {
        self.packs().iter().map(|p| p.bytes).sum()
    }

    pub fn is_installed(self) -> bool {
        self.packs().iter().all(|p| p.is_installed())
    }
}

pub enum AnalysisEvent {
    /// Where the speech balloons of a page are.
    Balloons {
        generation: u64,
        page: usize,
        result: Result<Vec<NormRect>, String>,
    },
    /// The balloons of a page without what is around them, and where exactly they are; `None`
    /// for those without a closed outline.
    BalloonsCut {
        generation: u64,
        page: usize,
        cut: Vec<Option<(RgbaImage, NormRect)>>,
    },
    /// The pictures for a card.
    Card {
        generation: u64,
        page: usize,
        result: Result<crate::cards::Source, String>,
    },
    /// How near everything on a page is; `kind` found the panels it was measured in.
    Depth {
        generation: u64,
        page: usize,
        kind: DetectorKind,
        result: Result<crate::depth::DepthMap, String>,
    },
    Extracted {
        request: u64,
        result: Result<crate::extract::Cutout, String>,
    },
    Xray {
        request: u64,
        result: Result<crate::xray::XrayResult, String>,
    },
    Panels {
        generation: u64,
        page: usize,
        kind: DetectorKind,
        result: Result<Vec<NormRect>, String>,
    },
    /// The bare paper around the panels of a page; `None` when it has none to trust.
    Paper {
        generation: u64,
        page: usize,
        map: Option<crate::fog::PaperMap>,
    },
    /// Pages translated on earlier occasions, with the settings they were translated with.
    TranslationsKept {
        generation: u64,
        pages: Vec<(usize, String)>,
    },
    /// A page went through the translator; the result waits to be loaded.
    Translated {
        generation: u64,
        page: usize,
        fingerprint: String,
        result: Result<(), String>,
    },
    TranslationLoaded {
        generation: u64,
        page: usize,
        fingerprint: String,
        translation: PageTranslation,
        /// The balloon around each translated bubble, where one was found.
        balloons: Vec<Option<Balloon>>,
    },
    DownloadProgress {
        item: Downloadable,
        received: u64,
        total: u64,
    },
    Downloaded {
        item: Downloadable,
        result: Result<(), String>,
    },
}

pub struct Analyzer {
    tx: Sender<Cmd>,
    rx: Receiver<AnalysisEvent>,
}

struct Worker {
    ctx: egui::Context,
    events: Sender<AnalysisEvent>,
    archive: Option<ComicArchive>,
    comic: PathBuf,
    generation: u64,
    decoded: VecDeque<(usize, Arc<RgbaImage>)>,
    detectors: PanelDetectors,
    #[cfg(feature = "onnx")]
    segmenter: crate::extract::Segmenter,
    /// Shared with the thread that measures, so panels are still found in the meantime.
    #[cfg(feature = "onnx")]
    depth: Arc<Mutex<crate::depth::Model>>,
    #[cfg(feature = "onnx")]
    balloon_finder: std::collections::HashMap<PathBuf, ort::session::Session>,
    cache: Option<Arc<Mutex<TranslationCache>>>,
}

impl Analyzer {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (tx, cmd_rx) = mpsc::channel::<Cmd>();
        let (event_tx, rx) = mpsc::channel::<AnalysisEvent>();
        thread::spawn(move || {
            let mut worker = Worker {
                ctx,
                events: event_tx,
                archive: None,
                comic: PathBuf::new(),
                generation: 0,
                decoded: VecDeque::new(),
                detectors: PanelDetectors::new(),
                #[cfg(feature = "onnx")]
                segmenter: crate::extract::Segmenter::default(),
                #[cfg(feature = "onnx")]
                depth: Arc::default(),
                #[cfg(feature = "onnx")]
                balloon_finder: Default::default(),
                cache: None,
            };
            let mut pending: VecDeque<Cmd> = VecDeque::new();
            loop {
                if pending.is_empty() {
                    match cmd_rx.recv() {
                        Ok(cmd) => pending.push_back(cmd),
                        Err(_) => break,
                    }
                }
                pending.extend(cmd_rx.try_iter());
                // Drop queued work for older archives; downloads do not depend on the archive.
                if let Some(last_open) = pending.iter().rposition(|c| matches!(c, Cmd::Open { .. }))
                {
                    let mut position = 0;
                    pending.retain(|cmd| {
                        let keep = position >= last_open || matches!(cmd, Cmd::Download { .. });
                        position += 1;
                        keep
                    });
                }
                if let Some(cmd) = pending.pop_front() {
                    worker.handle(cmd);
                }
            }
        });
        Self { tx, rx }
    }

    pub fn open(&self, generation: u64, path: PathBuf) {
        let _ = self.tx.send(Cmd::Open { generation, path });
    }

    pub fn detect(
        &self,
        generation: u64,
        page: usize,
        kind: DetectorKind,
        custom_model: Option<PathBuf>,
    ) {
        let _ = self.tx.send(Cmd::Detect {
            generation,
            page,
            kind,
            custom_model,
        });
    }

    pub fn translate(
        &self,
        generation: u64,
        page: usize,
        settings: TranslationSettings,
        rtl: bool,
        refresh: bool,
    ) {
        let _ = self.tx.send(Cmd::Translate {
            generation,
            page,
            settings: Box::new(settings),
            rtl,
            refresh,
        });
    }

    pub fn load_translation(&self, generation: u64, page: usize, fingerprint: String) {
        let _ = self.tx.send(Cmd::LoadTranslation {
            generation,
            page,
            fingerprint,
        });
    }

    pub fn download(&self, item: Downloadable) {
        let _ = self.tx.send(Cmd::Download { item });
    }

    pub fn paper(&self, generation: u64, page: usize) {
        let _ = self.tx.send(Cmd::Paper { generation, page });
    }

    pub fn balloons(&self, generation: u64, page: usize) {
        let _ = self.tx.send(Cmd::Balloons { generation, page });
    }

    pub fn cut_balloons(&self, generation: u64, page: usize, balloons: Vec<NormRect>) {
        let _ = self.tx.send(Cmd::CutBalloons {
            generation,
            page,
            balloons,
        });
    }

    pub fn card(&self, generation: u64, page: usize, pick: crate::cards::Pick) {
        let _ = self.tx.send(Cmd::Card {
            generation,
            page,
            pick,
        });
    }

    pub fn depth(&self, generation: u64, page: usize, kind: DetectorKind, panels: Vec<NormRect>) {
        let _ = self.tx.send(Cmd::Depth {
            generation,
            page,
            kind,
            panels,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn xray(
        &self,
        generation: u64,
        request: u64,
        page: usize,
        target: crate::xray::Target,
        panel: Option<NormRect>,
        xray: crate::xray::XraySettings,
        translation: TranslationSettings,
    ) {
        let _ = self.tx.send(Cmd::Xray {
            generation,
            request,
            page,
            target,
            panel,
            xray: Box::new(xray),
            translation: Box::new(translation),
        });
    }

    pub fn extract(
        &self,
        generation: u64,
        request: u64,
        page: usize,
        prompts: Vec<crate::extract::Prompt>,
    ) {
        let _ = self.tx.send(Cmd::Extract {
            generation,
            request,
            page,
            prompts,
        });
    }

    pub fn poll_events(&self) -> Vec<AnalysisEvent> {
        self.rx.try_iter().collect()
    }
}

impl Worker {
    fn send(&self, event: AnalysisEvent) {
        let _ = self.events.send(event);
        self.ctx.request_repaint();
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Open { generation, path } => {
                self.generation = generation;
                self.decoded.clear();
                self.archive = ComicArchive::open(&path).ok();
                self.comic.clone_from(&path);
                let cache = TranslationCache::for_comic(&path);
                self.send(AnalysisEvent::TranslationsKept {
                    generation,
                    pages: cache.pages(),
                });
                self.cache = Some(Arc::new(Mutex::new(cache)));
            }
            Cmd::Detect {
                generation,
                page,
                kind,
                custom_model,
            } => {
                if generation != self.generation {
                    return;
                }
                let result = self
                    .page(page)
                    .and_then(|image| self.detectors.detect(&image, kind, custom_model.as_ref()));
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
            } => {
                if generation != self.generation {
                    return;
                }
                self.translate(generation, page, *settings, rtl, refresh);
            }
            Cmd::LoadTranslation {
                generation,
                page,
                fingerprint,
            } => {
                if generation == self.generation {
                    self.load_translation(generation, page, fingerprint);
                }
            }
            Cmd::Download { item } => self.download(item),
            Cmd::Balloons { generation, page } => {
                if generation == self.generation {
                    let result = self.page(page).and_then(|image| self.find_balloons(&image));
                    self.send(AnalysisEvent::Balloons {
                        generation,
                        page,
                        result,
                    });
                }
            }
            Cmd::Paper { generation, page } => {
                if generation == self.generation {
                    let map = self
                        .page(page)
                        .ok()
                        .and_then(|image| crate::fog::PaperMap::find(&image));
                    self.send(AnalysisEvent::Paper {
                        generation,
                        page,
                        map,
                    });
                }
            }
            Cmd::CutBalloons {
                generation,
                page,
                balloons,
            } => {
                if generation != self.generation {
                    return;
                }
                let Ok(image) = self.page(page) else { return };
                let events = self.events.clone();
                let ctx = self.ctx.clone();
                thread::spawn(move || {
                    let cut = crate::cards::cut_balloons(&image, &balloons);
                    let _ = events.send(AnalysisEvent::BalloonsCut {
                        generation,
                        page,
                        cut,
                    });
                    ctx.request_repaint();
                });
            }
            Cmd::Card {
                generation,
                page,
                pick,
            } => {
                if generation == self.generation {
                    // As it is on screen, with its colors.
                    let image = match crate::retouch::finished(&self.comic, page) {
                        Some(image) => {
                            let image = image::DynamicImage::ImageRgb8(image);
                            Ok(Arc::new(image.into_rgba8()))
                        }
                        None => self.page(page),
                    };
                    let result = image.map(|image| crate::cards::Source::cut(&image, page, &pick));
                    self.send(AnalysisEvent::Card {
                        generation,
                        page,
                        result,
                    });
                }
            }
            Cmd::Depth {
                generation,
                page,
                kind,
                panels,
            } => {
                if generation == self.generation {
                    self.measure_depth(generation, page, kind, panels);
                }
            }
            Cmd::Extract {
                generation,
                request,
                page,
                prompts,
            } => {
                if generation != self.generation {
                    return;
                }
                let result = self
                    .page(page)
                    .and_then(|image| self.segment(generation, page, &image, &prompts));
                self.send(AnalysisEvent::Extracted { request, result });
            }
            Cmd::Xray {
                generation,
                request,
                page,
                target,
                panel,
                xray,
                translation,
            } => {
                if generation != self.generation {
                    return;
                }
                let image = match self.page(page) {
                    Ok(image) => image,
                    Err(e) => {
                        return self.send(AnalysisEvent::Xray {
                            request,
                            result: Err(e),
                        });
                    }
                };
                let events = self.events.clone();
                let ctx = self.ctx.clone();
                thread::spawn(move || {
                    let result = crate::xray::inspect(&image, target, panel, &xray, &translation);
                    let _ = events.send(AnalysisEvent::Xray { request, result });
                    ctx.request_repaint();
                });
            }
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
        generation: u64,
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
            let result = image.and_then(|image| {
                let mut depth = depth.lock().unwrap_or_else(|e| e.into_inner());
                depth.measure(&image, &panels)
            });
            #[cfg(not(feature = "onnx"))]
            let result = image.and_then(|_| {
                let _ = panels;
                Err("The depth effect needs Paneltrail built with the `onnx` feature.".into())
            });
            let _ = events.send(AnalysisEvent::Depth {
                generation,
                page,
                kind,
                result,
            });
            ctx.request_repaint();
        });
    }

    #[cfg(feature = "onnx")]
    fn segment(
        &mut self,
        generation: u64,
        page: usize,
        image: &RgbaImage,
        prompts: &[crate::extract::Prompt],
    ) -> Result<crate::extract::Cutout, String> {
        self.segmenter.segment((generation, page), image, prompts)
    }

    #[cfg(not(feature = "onnx"))]
    fn segment(
        &mut self,
        _generation: u64,
        _page: usize,
        _image: &RgbaImage,
        _prompts: &[crate::extract::Prompt],
    ) -> Result<crate::extract::Cutout, String> {
        Err("Object extraction needs Paneltrail built with the `onnx` feature.".into())
    }

    fn translate(
        &mut self,
        generation: u64,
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
            page,
            fingerprint: fingerprint.clone(),
            result,
        };
        let comic = self.comic.clone();
        let known = cache
            .lock()
            .is_ok_and(|cache| cache.get(page, &fingerprint).is_some());
        if known && !refresh {
            return self.send(done(Ok(())));
        }
        let image = match self.page(page) {
            Ok(image) => image,
            Err(message) => return self.send(done(Err(message))),
        };
        let events = self.events.clone();
        let ctx = self.ctx.clone();
        let turn = translate::turns::Turn::new(generation, page);
        thread::spawn(move || {
            let result =
                translate::translate_page(&image, &settings, rtl, &turn).map(|mut translation| {
                    for bubble in &mut translation.bubbles {
                        bubble.rect = trim::in_file(&comic, page, bubble.rect);
                    }
                    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                    cache.put(page, &fingerprint, translation);
                });
            let _ = events.send(AnalysisEvent::Translated {
                generation,
                page,
                fingerprint,
                result,
            });
            ctx.request_repaint();
        });
    }

    fn load_translation(&mut self, generation: u64, page: usize, fingerprint: String) {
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
                page,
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
        if let Some((_, image)) = self.decoded.iter().find(|(i, _)| *i == index) {
            return Ok(image.clone());
        }
        let archive = self
            .archive
            .as_ref()
            .ok_or("The comic could not be opened for analysis")?;
        let image = Arc::new(archive.load_page(index)?);
        self.decoded.push_back((index, image.clone()));
        if self.decoded.len() > DECODED_PAGES_KEPT {
            self.decoded.pop_front();
        }
        Ok(image)
    }
}
