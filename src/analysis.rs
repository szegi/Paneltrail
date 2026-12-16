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
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

const DECODED_PAGES_KEPT: usize = 3;

/// Counts the comics opened, so that work for one that is closed again can be told apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Generation(u64);

impl Generation {
    /// The one for the next comic.
    pub fn next(self) -> Self {
        Self(self.0.wrapping_add(1))
    }
}

impl std::fmt::Display for Generation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// A page of the open comic, counted from 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PageIndex(usize);

impl PageIndex {
    pub fn new(page: usize) -> Self {
        Self(page)
    }

    pub fn get(self) -> usize {
        self.0
    }
}

impl std::fmt::Display for PageIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

enum Cmd {
    Open {
        generation: Generation,
        path: PathBuf,
    },
    Detect {
        generation: Generation,
        page: PageIndex,
        kind: DetectorKind,
        custom_model: Option<PathBuf>,
    },
    Translate {
        generation: Generation,
        page: PageIndex,
        settings: Box<TranslationSettings>,
        rtl: bool,
        refresh: bool,
    },
    /// Fetches a translation that is already there, with the page's blank balloons.
    LoadTranslation {
        generation: Generation,
        page: PageIndex,
        fingerprint: String,
    },
    Download {
        item: Downloadable,
    },
    Depth {
        generation: Generation,
        page: PageIndex,
        kind: DetectorKind,
        panels: Vec<NormRect>,
    },
    Balloons {
        generation: Generation,
        page: PageIndex,
    },
    /// Find the bare paper around the panels of a page.
    Paper {
        generation: Generation,
        page: PageIndex,
    },
    /// Cut the balloons of a page out of it.
    CutBalloons {
        generation: Generation,
        page: PageIndex,
        balloons: Vec<NormRect>,
    },
    Card {
        generation: Generation,
        page: PageIndex,
        pick: crate::cards::Pick,
    },
    Extract {
        generation: Generation,
        request: u64,
        page: PageIndex,
        prompts: Vec<crate::extract::Prompt>,
    },
    Xray {
        generation: Generation,
        request: u64,
        page: PageIndex,
        target: crate::xray::Target,
        panel: Option<NormRect>,
        xray: Box<crate::xray::XraySettings>,
        translation: Box<TranslationSettings>,
    },
}

/// Something the user can download from Settings: a detector or the offline manga reader.
impl Cmd {
    /// The comic the command is about, for commands that go stale when another one opens.
    fn generation(&self) -> Option<Generation> {
        match self {
            Self::Open { .. } | Self::Download { .. } => None,
            Self::Detect { generation, .. }
            | Self::Translate { generation, .. }
            | Self::LoadTranslation { generation, .. }
            | Self::Depth { generation, .. }
            | Self::Balloons { generation, .. }
            | Self::Paper { generation, .. }
            | Self::CutBalloons { generation, .. }
            | Self::Card { generation, .. }
            | Self::Extract { generation, .. }
            | Self::Xray { generation, .. } => Some(*generation),
        }
    }
}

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
        generation: Generation,
        page: PageIndex,
        result: Result<Vec<NormRect>, String>,
    },
    /// The balloons of a page without what is around them, and where exactly they are; `None`
    /// for those without a closed outline.
    BalloonsCut {
        generation: Generation,
        page: PageIndex,
        cut: Vec<Option<(RgbaImage, NormRect)>>,
    },
    /// The pictures for a card.
    Card {
        generation: Generation,
        page: PageIndex,
        result: Result<crate::cards::Source, String>,
    },
    /// How near everything on a page is; `kind` found the panels it was measured in.
    Depth {
        generation: Generation,
        page: PageIndex,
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
        generation: Generation,
        page: PageIndex,
        kind: DetectorKind,
        result: Result<Vec<NormRect>, String>,
    },
    /// The bare paper around the panels of a page; `None` when it has none to trust.
    Paper {
        generation: Generation,
        page: PageIndex,
        map: Option<crate::fog::PaperMap>,
    },
    /// Pages translated on earlier occasions, with the settings they were translated with.
    TranslationsKept {
        generation: Generation,
        pages: Vec<(PageIndex, String)>,
    },
    /// A page went through the translator; the result waits to be loaded.
    Translated {
        generation: Generation,
        page: PageIndex,
        fingerprint: String,
        result: Result<(), String>,
    },
    TranslationLoaded {
        generation: Generation,
        page: PageIndex,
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
    generation: Generation,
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
                generation: Generation::default(),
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

    pub fn open(&self, generation: Generation, path: PathBuf) {
        let _ = self.tx.send(Cmd::Open { generation, path });
    }

    pub fn detect(
        &self,
        generation: Generation,
        page: PageIndex,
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
        generation: Generation,
        page: PageIndex,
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

    pub fn load_translation(&self, generation: Generation, page: PageIndex, fingerprint: String) {
        let _ = self.tx.send(Cmd::LoadTranslation {
            generation,
            page,
            fingerprint,
        });
    }

    pub fn download(&self, item: Downloadable) {
        let _ = self.tx.send(Cmd::Download { item });
    }

    pub fn paper(&self, generation: Generation, page: PageIndex) {
        let _ = self.tx.send(Cmd::Paper { generation, page });
    }

    pub fn balloons(&self, generation: Generation, page: PageIndex) {
        let _ = self.tx.send(Cmd::Balloons { generation, page });
    }

    pub fn cut_balloons(&self, generation: Generation, page: PageIndex, balloons: Vec<NormRect>) {
        let _ = self.tx.send(Cmd::CutBalloons {
            generation,
            page,
            balloons,
        });
    }

    pub fn card(&self, generation: Generation, page: PageIndex, pick: crate::cards::Pick) {
        let _ = self.tx.send(Cmd::Card {
            generation,
            page,
            pick,
        });
    }

    pub fn depth(
        &self,
        generation: Generation,
        page: PageIndex,
        kind: DetectorKind,
        panels: Vec<NormRect>,
    ) {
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
        generation: Generation,
        request: u64,
        page: PageIndex,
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
        generation: Generation,
        request: u64,
        page: PageIndex,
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
                let result = self
                    .page(page.get())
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
            } => self.translate(generation, page.get(), *settings, rtl, refresh),
            Cmd::LoadTranslation {
                generation,
                page,
                fingerprint,
            } => self.load_translation(generation, page.get(), fingerprint),
            Cmd::Download { item } => self.download(item),
            Cmd::Balloons { generation, page } => {
                let result = self
                    .page(page.get())
                    .and_then(|image| self.find_balloons(&image));
                self.send(AnalysisEvent::Balloons {
                    generation,
                    page,
                    result,
                });
            }
            Cmd::Paper { generation, page } => {
                let map = self
                    .page(page.get())
                    .ok()
                    .and_then(|image| crate::fog::PaperMap::find(&image));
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
                let result = self
                    .as_on_screen(page.get())
                    .map(|image| crate::cards::Source::cut(&image, page.get(), &pick));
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
                let result = self
                    .page(page.get())
                    .and_then(|image| self.segment(generation, page.get(), &image, &prompts));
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
                    let result = crate::xray::inspect(&image, target, panel, &xray, &translation);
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
