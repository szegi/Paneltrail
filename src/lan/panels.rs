//! The guided view for other devices: where it stops on a page, found the way that is chosen in
//! the settings.

use crate::geometry::NormRect;
use crate::guided::{self, Pacing};
use crate::panels::{DetectorKind, PanelDetectors};
use crate::state::AppSettings;
use image::DynamicImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Pages whose panels are kept.
const MOST_KNOWN: usize = 2000;

/// The settings of the guided view.
#[derive(Clone, Debug, PartialEq)]
pub struct Guiding {
    detector: DetectorKind,
    custom_model: Option<PathBuf>,
    pacing: Pacing,
    regroup: bool,
}

impl Guiding {
    pub fn of(settings: &AppSettings) -> Self {
        Self {
            detector: settings.detector,
            custom_model: settings.custom_model.clone(),
            pacing: settings.guided_pacing,
            regroup: settings.regroup_panels,
        }
    }
}

/// The panels of a page, its width by its height, and what went wrong.
#[derive(Clone)]
struct Found {
    panels: Vec<NormRect>,
    shape: f32,
    problem: Option<String>,
}

#[derive(PartialEq, Eq, Hash)]
struct Key {
    comic: PathBuf,
    page: usize,
    trim: u8,
    detector: DetectorKind,
    custom_model: Option<PathBuf>,
}

/// Finds panels, on one page at a time. Its models are loaded when they are first needed.
#[derive(Default)]
pub(super) struct Finder {
    known: Mutex<HashMap<Key, Found>>,
    detectors: Mutex<Option<PanelDetectors>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Finder {
    /// The stops on a page in reading order, and why they were not found the chosen way.
    /// `read` gives the page if it has to be looked at.
    pub(super) fn stops(
        &self,
        comic: &Path,
        page: usize,
        guiding: &Guiding,
        rtl: bool,
        read: impl FnOnce() -> Result<Arc<DynamicImage>, String>,
    ) -> Result<(Vec<NormRect>, Option<String>), String> {
        let key = Key {
            comic: comic.to_owned(),
            page,
            trim: crate::trim::code(),
            detector: guiding.detector,
            custom_model: guiding.custom_model.clone(),
        };
        let known = |key: &Key| lock(&self.known).get(key).cloned();
        let found = match known(&key) {
            Some(found) => found,
            None => {
                let mut detectors = lock(&self.detectors);
                // Another device may have asked for the same page meanwhile.
                match known(&key) {
                    Some(found) => found,
                    None => {
                        let image = read()?;
                        let detectors = detectors.get_or_insert_with(PanelDetectors::new);
                        let found = look(detectors, &image, guiding)?;
                        let mut known = lock(&self.known);
                        // A model that is missing may be downloaded any moment.
                        if found.problem.is_none() {
                            if known.len() >= MOST_KNOWN {
                                known.clear();
                            }
                            known.insert(key, found.clone());
                        }
                        found
                    }
                }
            }
        };
        let stops = match crate::cuts::on(comic, page) {
            Some(panels) => {
                let found = Found {
                    panels,
                    ..found.clone()
                };
                // What was cut by hand is not joined again.
                let guiding = Guiding {
                    regroup: false,
                    ..guiding.clone()
                };
                arranged(&found, &guiding, rtl)
            }
            None => arranged(&found, guiding, rtl),
        };
        Ok((stops, found.problem))
    }
}

/// Without its model the simple way still finds most panels.
fn look(
    detectors: &mut PanelDetectors,
    image: &DynamicImage,
    guiding: &Guiding,
) -> Result<Found, String> {
    let page = image.to_rgba8();
    let mut detect = |kind| detectors.detect(&page, kind, guiding.custom_model.as_ref());
    let (panels, problem) = match detect(guiding.detector) {
        Ok(panels) => (panels, None),
        Err(message) => (detect(DetectorKind::Heuristic)?, Some(message)),
    };
    Ok(Found {
        panels,
        shape: page.width() as f32 / page.height().max(1) as f32,
        problem,
    })
}

/// The same stops as on this computer. An overview is a stop of its own: a device goes on only
/// when it is asked to.
fn arranged(found: &Found, guiding: &Guiding, rtl: bool) -> Vec<NormRect> {
    let stops = guided::stops(&found.panels, rtl);
    if !guiding.pacing.has_overview() || stops == [NormRect::FULL] {
        return stops;
    }
    let mut stops = if guiding.regroup {
        guided::regrouped(&stops, found.shape)
    } else {
        stops
    };
    stops.insert(0, NormRect::FULL);
    if guiding.pacing == Pacing::SteppedOverview {
        stops.push(NormRect::FULL);
    }
    stops
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    /// Two rows of two panels.
    fn page() -> DynamicImage {
        let page = RgbImage::from_fn(800, 1200, |x, y| {
            let inside = |v: u32, side: u32| (30..side - 30).contains(&(v % side));
            let drawn = inside(x, 400) && inside(y, 600);
            Rgb(if drawn { [60, 90, 140] } else { [255; 3] })
        });
        DynamicImage::ImageRgb8(page)
    }

    fn guiding(pacing: Pacing) -> Guiding {
        Guiding {
            detector: DetectorKind::Heuristic,
            custom_model: None,
            pacing,
            regroup: false,
        }
    }

    fn stops(finder: &Finder, guiding: &Guiding, rtl: bool) -> Vec<NormRect> {
        let read = || Ok(Arc::new(page()));
        let found = finder.stops(Path::new("a.cbz"), 0, guiding, rtl, read);
        found.unwrap().0
    }

    #[test]
    fn panels_come_in_reading_order() {
        let finder = Finder::default();
        let panels = guiding(Pacing::Panels);
        let left = |stop: &NormRect| stop.center().0 < 0.5;
        let there = stops(&finder, &panels, false);
        let sides: Vec<bool> = there.iter().map(left).collect();
        assert_eq!(sides, [true, false, true, false]);
        let sides: Vec<bool> = stops(&finder, &panels, true).iter().map(left).collect();
        assert_eq!(sides, [false, true, false, true]);
        // The page is looked at once.
        let read = || Err("asked again".into());
        let again = finder.stops(Path::new("a.cbz"), 0, &panels, false, read);
        assert_eq!(again.unwrap().0, there);
    }

    #[test]
    fn overviews_are_stops_too() {
        let finder = Finder::default();
        let stepped = stops(&finder, &guiding(Pacing::SteppedOverview), false);
        assert_eq!(stepped.len(), 6);
        assert_eq!((stepped[0], stepped[5]), (NormRect::FULL, NormRect::FULL));
        assert_eq!(
            stops(&finder, &guiding(Pacing::TimedOverview), false).len(),
            5
        );
    }

    #[test]
    fn without_its_model_the_simple_way_is_used() {
        let custom = Guiding {
            detector: DetectorKind::CustomYolo,
            ..guiding(Pacing::Panels)
        };
        let read = || Ok(Arc::new(page()));
        let found = Finder::default().stops(Path::new("a.cbz"), 0, &custom, false, read);
        let (stops, problem) = found.unwrap();
        assert_eq!(stops.len(), 4);
        assert!(problem.is_some());
    }
}
