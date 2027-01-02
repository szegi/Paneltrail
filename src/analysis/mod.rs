//! Background worker for page analysis: panel detection, translation and model
//! downloads. It opens its own handle on the archive so it never competes with
//! the page loader that feeds the screen. Slow network work (translation,
//! downloads) runs on short-lived threads so detection stays responsive.

use crate::archive::ComicArchive;
use crate::geometry::NormRect;
use crate::lettering::Balloon;
use crate::loader::guarded;
use crate::panels::{DetectorKind, PanelDetectors};
use crate::translate::{PageTranslation, TranslationCache, TranslationSettings};
use image::RgbaImage;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

mod worker;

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

    /// How long the command can wait while the reader looks at `page`. What is looked for on
    /// every page by itself comes later the farther away the page is; pages flipped past must
    /// not hold up the one on screen.
    fn wait(&self, page: usize) -> usize {
        match self {
            Self::Detect { page: its, .. }
            | Self::Balloons { page: its, .. }
            | Self::Paper { page: its, .. } => its.get().abs_diff(page),
            _ => 0,
        }
    }
}

/// Takes the command to carry out next; of those that can wait equally long, the oldest.
fn next_command(pending: &mut VecDeque<Cmd>, page: usize) -> Option<Cmd> {
    let waits = pending.iter().map(|cmd| cmd.wait(page)).enumerate();
    let (at, _) = waits.min_by_key(|(_, wait)| *wait)?;
    pending.remove(at)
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
    /// A voice for reading balloons aloud.
    Voice(crate::speech::Pack),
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
            Self::Voice(pack) => pack.files(),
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
    /// The page the reader looks at.
    looking_at: Arc<AtomicUsize>,
}

/// A page as it is shown, and what was done to it for that.
#[derive(Clone)]
struct Decoded {
    image: Arc<RgbaImage>,
    trim: Option<crate::trim::Trim>,
}

struct Worker {
    ctx: egui::Context,
    events: Sender<AnalysisEvent>,
    archive: Option<ComicArchive>,
    comic: PathBuf,
    generation: Generation,
    decoded: VecDeque<(usize, Decoded)>,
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
        let looking_at = Arc::new(AtomicUsize::new(0));
        let page = looking_at.clone();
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
                if let Some(cmd) = next_command(&mut pending, page.load(Ordering::Relaxed)) {
                    // The thread has to outlive a page that something cannot cope with.
                    let _ = guarded(|| {
                        worker.handle(cmd);
                        Ok(())
                    });
                }
            }
        });
        Self { tx, rx, looking_at }
    }

    /// Pages near this one are looked through first.
    pub fn look_at(&self, page: PageIndex) {
        self.looking_at.store(page.get(), Ordering::Relaxed);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_on_screen_comes_before_those_flipped_past() {
        let generation = Generation::default();
        let page = PageIndex::new;
        let balloons = |at| Cmd::Balloons {
            generation,
            page: page(at),
        };
        let paper = |at| Cmd::Paper {
            generation,
            page: page(at),
        };
        let mut pending = VecDeque::from([
            Cmd::Open {
                generation,
                path: PathBuf::new(),
            },
            balloons(3),
            paper(3),
            balloons(4),
            balloons(10),
            Cmd::CutBalloons {
                generation,
                page: page(3),
                balloons: Vec::new(),
            },
            balloons(9),
            paper(9),
        ]);
        let mut order = Vec::new();
        while let Some(cmd) = next_command(&mut pending, 9) {
            order.push(match cmd {
                Cmd::Open { .. } => "open".to_owned(),
                Cmd::CutBalloons { page, .. } => format!("cut {page}"),
                Cmd::Balloons { page, .. } => format!("balloons {page}"),
                Cmd::Paper { page, .. } => format!("paper {page}"),
                _ => unreachable!(),
            });
        }
        let nearest_first = [
            "open",
            "cut 3",
            "balloons 9",
            "paper 9",
            "balloons 10",
            "balloons 4",
            "balloons 3",
            "paper 3",
        ];
        assert_eq!(order, nearest_first);
    }
}
