// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! What belongs to the open comic. Opening another comic starts a new `ComicSession`, and a
//! change of the page cleanup, which moves the panels, starts a new `PageAnalysis` and
//! `PagePicks`, so no field can be left behind by a list of resets.

use super::balloon_text::BlankBalloon;
use super::cover::RegionsCut;
use super::xray_view::XrayPopup;
use crate::fog;
use crate::geometry::NormRect;
use crate::pairs::Pairs;
use crate::panels::DetectorKind;
use crate::pop;
use crate::translate::PageTranslation;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

/// The open comic.
#[derive(Default)]
pub(super) struct ComicSession {
    pub(super) textures: HashMap<usize, egui::TextureHandle>,
    pub(super) page_errors: HashMap<usize, String>,
    /// Which pages lie side by side, by the pages known to be `wide`.
    pub(super) pairs: Pairs,
    pub(super) wide: BTreeSet<usize>,
    /// The shape of every page was looked at.
    pub(super) shapes_known: bool,
    /// Chapters marked in the comic's own description.
    pub(super) bookmarks: Vec<(usize, String)>,
    /// Series and number from the comic itself, where it has them.
    pub(super) title: Option<String>,
    /// The same, before what the reader wrote about it.
    pub(super) file_title: Option<String>,
    /// How far the comic was read, for the spoiler cover.
    pub(super) progress: fog::Progress,
    /// Pages that are finished, or that had nothing to do.
    pub(super) retouched: HashSet<usize>,
    /// Pages whose texture is the improved one.
    pub(super) improved: HashSet<usize>,
    /// The same pages before that, to compare.
    pub(super) unimproved: HashMap<usize, egui::TextureHandle>,
    /// Pages the bird's-eye view shows in full size.
    pub(super) sharp_pages: Vec<usize>,
    /// The next comic in the folder and the page to start at.
    pub(super) next_comic: Option<(PathBuf, usize)>,
    /// The reader tried to go on after the last page.
    pub(super) past_the_end: bool,
    pub(super) card_error: Option<String>,
    /// Errors and offers the reader closed.
    pub(super) closed: std::collections::HashSet<String>,
    /// Pages the reader asked to translate again.
    pub(super) retranslate: std::collections::VecDeque<usize>,
    pub(super) translate_whole: bool,
    pub(super) analysis: PageAnalysis,
    pub(super) picks: PagePicks,
}

/// What the workers found on the pages: panels, balloons, paper, depth and translations,
/// with what was asked for and not answered yet.
#[derive(Default)]
pub(super) struct PageAnalysis {
    pub(super) panels: HashMap<(usize, DetectorKind), Result<Vec<NormRect>, String>>,
    pub(super) panels_requested: HashSet<(usize, DetectorKind)>,
    /// Pages whose panels were cut by hand.
    pub(super) by_hand: HashSet<usize>,
    /// Depth of the pages around the reader and when it was found.
    pub(super) depths: HashMap<(usize, DetectorKind), Result<(egui::TextureHandle, f64), String>>,
    /// The page whose depth is being measured.
    pub(super) depth_pending: Option<(usize, DetectorKind)>,
    /// Speech balloons of the pages seen in card mode.
    pub(super) balloon_boxes: HashMap<usize, Result<Vec<NormRect>, String>>,
    pub(super) balloon_boxes_requested: HashSet<usize>,
    /// For bubble pop: the balloons of `balloon_boxes` cut out along their outline, where
    /// possible, with their exact place.
    pub(super) cut_balloons: HashMap<usize, Vec<Option<(egui::TextureHandle, NormRect)>>>,
    pub(super) cut_balloons_requested: HashSet<usize>,
    /// The bare paper around the panels of the pages near the reader, for a cover that fits
    /// their shape; `None` for pages without gutters to trust.
    pub(super) paper: HashMap<usize, Option<fog::PaperMap>>,
    pub(super) paper_requested: HashSet<usize>,
    /// The pages cut along their paper for the panels found, with the panels they were cut
    /// for.
    pub(super) regions: HashMap<usize, (RegionsCut, fog::Regions, egui::TextureHandle)>,
    pub(super) translations: HashMap<(usize, String), Result<PageTranslation, String>>,
    pub(super) translations_requested: HashSet<(usize, String)>,
    /// The comic's balloons without their lettering, one per bubble of a translation.
    pub(super) balloons: HashMap<(usize, String), Vec<Option<BlankBalloon>>>,
    /// Pages whose translation is stored and only has to be loaded.
    pub(super) translated: HashSet<(usize, String)>,
    /// Pages being translated right now.
    pub(super) translating: HashSet<(usize, String)>,
}

/// What the reader started on the pages, which depends on where the panels are: cards
/// being cut, balloons popped, the cover wiped, an X-ray answer and a cutout on its way.
#[derive(Default)]
pub(super) struct PagePicks {
    /// The card being cut: its page and where it was asked for.
    pub(super) card_pending: Option<(usize, egui::Pos2)>,
    /// The note of the pin the card is made from.
    pub(super) card_note: String,
    pub(super) pops: pop::Pops,
    /// Where the cover was wiped off, for the panels found by the detector.
    pub(super) scratches: HashMap<(usize, DetectorKind), fog::Scratches>,
    /// The pointer is wiping; where it was in the last frame.
    pub(super) wiping: Option<egui::Pos2>,
    pub(super) xray_popup: Option<XrayPopup>,
    /// In the order of the clicks.
    pub(super) extract_pending: Vec<Extracting>,
}

/// An extraction in flight.
pub(super) struct Extracting {
    pub(super) request: u64,
    pub(super) page: usize,
    /// The clicks so far.
    pub(super) prompts: Vec<crate::extract::Prompt>,
    pub(super) target: Target,
    /// Where the last click was, marked until the cutout arrives.
    pub(super) spot: egui::Pos2,
}

/// What the picture of an extraction becomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    New,
    /// It refines an object on the board.
    Item(u64),
    /// It refines the object that an earlier request is still working on.
    Request(u64),
}

impl PagePicks {
    /// An extraction came to its end: what waited for it learns which object that was, if any.
    pub(super) fn extracted(&mut self, request: u64, item: Option<u64>) {
        let target = item.map_or(Target::New, Target::Item);
        for waiting in &mut self.extract_pending {
            if waiting.target == Target::Request(request) {
                waiting.target = target;
            }
        }
    }
}

impl PageAnalysis {
    /// Forgets what the detector `kind` found, so that it looks again.
    pub(super) fn forget_detector(&mut self, kind: DetectorKind) {
        self.panels.retain(|(_, k), _| *k != kind);
        self.panels_requested.retain(|(_, k)| *k != kind);
        self.depths.retain(|(_, k), _| *k != kind);
    }

    /// A page was translated and stored, or could not be.
    pub(super) fn page_translated(&mut self, key: (usize, String), result: Result<(), String>) {
        self.translating.remove(&key);
        match result {
            Ok(()) => {
                self.translated.insert(key);
            }
            Err(message) => {
                self.translations.insert(key, Err(message));
            }
        }
    }

    /// Lets pages that failed (e.g. for a missing key or model) be translated again.
    pub(super) fn forget_failed_translations(&mut self) {
        self.translations.retain(|_, result| result.is_ok());
    }
}

impl ComicSession {
    /// The panels moved (the page cleanup changed): what was found on the pages, and what
    /// depends on it, has to be found again.
    pub(super) fn forget_places(&mut self) {
        self.analysis = PageAnalysis::default();
        self.picks = PagePicks::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cutout_on_its_way_is_forgotten_with_the_places() {
        let mut comic = ComicSession::default();
        let spot = egui::pos2(10.0, 20.0);
        comic.picks.extract_pending.push(Extracting {
            request: 7,
            page: 3,
            prompts: Vec::new(),
            target: Target::New,
            spot,
        });
        comic
            .analysis
            .panels_requested
            .insert((3, DetectorKind::Heuristic));
        comic.title = Some("Kept".into());
        comic.forget_places();
        assert!(comic.picks.extract_pending.is_empty());
        assert!(comic.analysis.panels_requested.is_empty());
        assert_eq!(comic.title.as_deref(), Some("Kept"));
    }

    #[test]
    fn clicks_that_were_too_quick_find_their_object() {
        let waiting = |request, target| Extracting {
            request,
            page: 0,
            prompts: Vec::new(),
            target,
            spot: egui::Pos2::ZERO,
        };
        let mut picks = PagePicks {
            extract_pending: vec![
                waiting(2, Target::Request(1)),
                waiting(3, Target::New),
                waiting(4, Target::Request(3)),
            ],
            ..PagePicks::default()
        };
        picks.extracted(1, Some(9));
        picks.extracted(3, None);
        let targets: Vec<Target> = picks.extract_pending.iter().map(|e| e.target).collect();
        assert_eq!(targets, [Target::Item(9), Target::New, Target::New]);
    }

    #[test]
    fn another_detector_looks_again_and_the_rest_is_kept() {
        let mut analysis = PageAnalysis::default();
        analysis
            .panels
            .insert((1, DetectorKind::Heuristic), Ok(Vec::new()));
        analysis
            .panels_requested
            .insert((1, DetectorKind::Heuristic));
        analysis
            .panels_requested
            .insert((2, DetectorKind::InkwellYolov8));
        analysis.forget_detector(DetectorKind::Heuristic);
        assert!(analysis.panels.is_empty());
        assert_eq!(analysis.panels_requested.len(), 1);
    }
}
