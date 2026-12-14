//! Selectable panel detectors for the guided view and the panel map.

pub mod heuristic;
#[cfg(feature = "onnx")]
pub mod onnx;

use crate::geometry::{self, NormRect};
use crate::models::{self, ModelPack};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DetectorKind {
    /// Gutter-based XY-cut, built in, no download.
    Heuristic,
    InkwellYolov8,
    RfDetrMedium,
    Yolo26Manga,
    Yolo13PanelsBubbles,
    RtDetrPanels,
    Yolov8Manga109,
    RfDetrSegLayout,
    /// A YOLO export chosen by the user (end-to-end `[N, 6]` or classic `[4 + classes, anchors]`).
    CustomYolo,
}

/// How a model's input is prepared and its output decoded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Architecture {
    /// Letterboxed RGB/255; `[1, 4 + classes, anchors]` = cx, cy, w, h, class scores; NMS needed.
    YoloAnchors {
        side: u32,
        class: usize,
        confidence: f32,
    },
    /// Letterboxed RGB/255; `[1, N, 6]` = x1, y1, x2, y2, score, class; NMS-free.
    YoloEndToEnd {
        side: u32,
        class: f32,
        confidence: f32,
    },
    /// Hugging Face RT-DETR export: stretched RGB/255, `logits` + `pred_boxes` (normalised cx, cy, w, h).
    HfRtDetr {
        side: u32,
        class: usize,
        confidence: f32,
    },
    /// Roboflow RF-DETR export: stretched ImageNet-normalised input, `dets` + `labels` logits.
    RfDetr {
        side: u32,
        logit: usize,
        confidence: f32,
    },
}

pub struct DetectorInfo {
    pub label: &'static str,
    pub description: &'static str,
    pub pack: Option<ModelPack>,
    #[cfg_attr(not(feature = "onnx"), allow(dead_code))]
    pub architecture: Option<Architecture>,
}

impl DetectorKind {
    pub const ALL: [Self; 9] = [
        Self::Heuristic,
        Self::Yolo26Manga,
        Self::InkwellYolov8,
        Self::Yolo13PanelsBubbles,
        Self::RfDetrMedium,
        Self::RtDetrPanels,
        Self::Yolov8Manga109,
        Self::RfDetrSegLayout,
        Self::CustomYolo,
    ];

    pub fn info(self) -> DetectorInfo {
        use Architecture::*;
        let (label, description, pack, architecture) = match self {
            Self::Heuristic => (
                "Built-in (gutter heuristic)",
                "Instant, no download. Best on pages with clear white or black gutters.",
                None,
                None,
            ),
            Self::Yolo26Manga => (
                "YOLO26n manga",
                "Trained on Manga109, run at 1024 px. Small and fast.",
                Some(models::YOLO26_MANGA),
                Some(YoloEndToEnd {
                    side: 1024,
                    class: 0.0,
                    confidence: 0.35,
                }),
            ),
            Self::InkwellYolov8 => (
                "Inkwell YOLOv8n",
                "Small, fast model trained on Western comics and manga. The model is under the AGPL-3.0.",
                Some(models::INKWELL),
                Some(YoloAnchors {
                    side: 640,
                    class: 0,
                    confidence: 0.35,
                }),
            ),
            Self::Yolo13PanelsBubbles => (
                "YOLOv13n bande dessinée",
                "Trained on European comics (panels and balloons), run at 1024 px. Good on Western pages.",
                Some(models::YOLO13_PANELS_BUBBLES),
                Some(YoloAnchors {
                    side: 1024,
                    class: 0,
                    confidence: 0.35,
                }),
            ),
            Self::RfDetrMedium => (
                "RF-DETR Medium (manga)",
                "Transformer detector trained on manga panels. Accurate, slower.",
                Some(models::RF_DETR_MEDIUM),
                Some(RfDetr {
                    side: 576,
                    logit: 1,
                    confidence: 0.40,
                }),
            ),
            Self::RtDetrPanels => (
                "RT-DETRv2 panels",
                "Transformer panel detector at 960 px. Licence not stated by its author.",
                Some(models::RT_DETR_PANELS),
                Some(HfRtDetr {
                    side: 960,
                    class: 0,
                    confidence: 0.45,
                }),
            ),
            Self::Yolov8Manga109 => (
                "YOLOv8m Manga109 frames",
                "Medium YOLOv8 trained on Manga109 frames. Licence not stated by its author.",
                Some(models::YOLOV8_MANGA109),
                Some(YoloAnchors {
                    side: 640,
                    class: 0,
                    confidence: 0.35,
                }),
            ),
            Self::RfDetrSegLayout => (
                "RF-DETR-Seg 2XL comic layout",
                "Largest and slowest (several seconds per page on CPU); trained on 30k manga, webtoon and Western pages. Non-commercial licence.",
                Some(models::RF_DETR_SEG_LAYOUT),
                Some(RfDetr {
                    side: 1056,
                    logit: 3,
                    confidence: 0.45,
                }),
            ),
            Self::CustomYolo => (
                "Custom YOLO model file",
                "Your own YOLO .onnx/.ort export (class 0 = panel). Both end-to-end [N, 6] and classic outputs work.",
                None,
                None,
            ),
        };
        DetectorInfo {
            label,
            description,
            pack,
            architecture,
        }
    }

    pub fn label(self) -> &'static str {
        self.info().label
    }

    pub fn description(self) -> &'static str {
        self.info().description
    }

    pub fn pack(self) -> Option<ModelPack> {
        self.info().pack
    }
}

/// Loads and runs detectors; ML sessions are created lazily and kept for reuse.
pub struct PanelDetectors {
    #[cfg(feature = "onnx")]
    sessions: onnx::Sessions,
}

impl PanelDetectors {
    pub fn new() -> Self {
        Self {
            #[cfg(feature = "onnx")]
            sessions: onnx::Sessions::default(),
        }
    }

    /// Detects panels (unordered; the guided view orders them for the reading direction).
    /// An empty list means "read the page whole".
    pub fn detect(
        &mut self,
        page: &RgbaImage,
        kind: DetectorKind,
        custom_model: Option<&PathBuf>,
    ) -> Result<Vec<NormRect>, String> {
        let heuristic = heuristic::detect(page);
        Ok(match kind {
            DetectorKind::Heuristic => heuristic,
            _ => {
                let found = self.detect_ml(page, kind, custom_model)?;
                geometry::with_missed_panels(found, &heuristic)
            }
        })
    }

    #[cfg(feature = "onnx")]
    fn detect_ml(
        &mut self,
        page: &RgbaImage,
        kind: DetectorKind,
        custom_model: Option<&PathBuf>,
    ) -> Result<Vec<NormRect>, String> {
        let path = match (kind.pack(), custom_model) {
            (Some(pack), _) if pack.is_installed() => pack.path(),
            (Some(pack), _) => {
                return Err(format!(
                    "{} is not downloaded yet ({} MB). Download it in Settings.",
                    kind.label(),
                    pack.megabytes()
                ));
            }
            (None, Some(path)) if path.is_file() => path.clone(),
            (None, _) => return Err("Choose a custom YOLO model file in Settings.".into()),
        };
        self.sessions
            .detect(page, kind, kind.info().architecture, &path)
    }

    #[cfg(not(feature = "onnx"))]
    fn detect_ml(
        &mut self,
        _page: &RgbaImage,
        kind: DetectorKind,
        _custom_model: Option<&PathBuf>,
    ) -> Result<Vec<NormRect>, String> {
        Err(format!(
            "{} needs Paneltrail built with the `onnx` feature.",
            kind.label()
        ))
    }
}

/// Manual end-to-end check on a real comic, downloading the models:
/// `PANELTRAIL_TEST_COMIC=path/to/comic.cbz cargo test detectors_on_real_comic -- --ignored --nocapture`
#[cfg(all(test, feature = "onnx"))]
mod real_comic {
    use super::*;

    #[test]
    #[ignore]
    fn detectors_on_real_comic() {
        let Ok(comic) = std::env::var("PANELTRAIL_TEST_COMIC") else {
            return;
        };
        let archive = crate::archive::ComicArchive::open(std::path::Path::new(&comic)).unwrap();
        for kind in DetectorKind::ALL {
            if let Some(pack) = kind.pack()
                && !pack.is_installed()
            {
                models::download(pack, |_, _| {}).unwrap();
            }
        }
        let mut detectors = PanelDetectors::new();
        let pages = archive.page_count().min(6);
        for index in 0..pages {
            let page = archive.load_page(index).unwrap();
            for kind in DetectorKind::ALL
                .into_iter()
                .filter(|k| *k != DetectorKind::CustomYolo)
            {
                let started = std::time::Instant::now();
                let raw = match kind {
                    DetectorKind::Heuristic => heuristic::detect(&page).len(),
                    _ => detectors.detect_ml(&page, kind, None).unwrap().len(),
                };
                let elapsed = started.elapsed();
                let panels = detectors.detect(&page, kind, None).unwrap();
                let stops = crate::guided::stops(&panels, false);
                println!(
                    "page {index} {:>30}: model {raw:>2}, with gaps filled {:>2} -> {:>2} stops, {elapsed:?}",
                    kind.label(),
                    panels.len(),
                    stops.len(),
                );
            }
        }
    }
}
