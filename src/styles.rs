//! Whole looks of the page to put on with one click: light, colors, clean-up, the spoiler cover
//! and the effects together. The reader keeps their own, and one can be for a comic or a series
//! only. The layout and the words are no part of them.

use crate::colorfilter::ColorFilter;
use crate::fog;
use crate::state::AppSettings;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// How the spoiler cover looks and works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Covering {
    pub cover: fog::Cover,
    pub style: fog::Style,
    pub strength: f32,
    pub scratch: bool,
    pub flashlight: bool,
    pub dissolve: bool,
    pub pulse: bool,
}

impl Covering {
    pub fn of(settings: &AppSettings) -> Self {
        Self {
            cover: settings.cover,
            style: settings.cover_style,
            strength: settings.cover_strength,
            scratch: settings.cover_scratch,
            flashlight: settings.cover_flashlight,
            dissolve: settings.cover_dissolve,
            pulse: settings.cover_pulse,
        }
    }

    pub fn put(self, settings: &mut AppSettings) {
        settings.cover = self.cover;
        settings.cover_style = self.style;
        settings.cover_strength = self.strength.clamp(0.0, 1.0);
        settings.cover_scratch = self.scratch;
        settings.cover_flashlight = self.flashlight;
        settings.cover_dissolve = self.dissolve;
        settings.cover_pulse = self.pulse;
    }
}

/// What a style is made of. What is off says nothing of its strength, so that two looks that
/// are the same on the page are equal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Parts {
    pub dim: f32,
    pub warmth: f32,
    pub filter: Option<(ColorFilter, f32)>,
    pub covering: Option<Covering>,
    pub depth: Option<f32>,
    pub foil: Option<f32>,
    /// Cropping, straightening and removing noise.
    pub clean: [bool; 3],
    pub sharper: bool,
    pub colored: bool,
    pub paper: bool,
}

impl Parts {
    /// What is on now.
    pub fn of(settings: &AppSettings) -> Self {
        let cleanup = &settings.cleanup;
        let filters = settings.color_filter != ColorFilter::Off;
        Self {
            dim: settings.comfort.dim,
            warmth: settings.comfort.warmth,
            filter: filters.then_some((settings.color_filter, settings.color_filter_strength)),
            covering: settings.cover_unread.then(|| Covering::of(settings)),
            depth: settings.is_shifted().then_some(settings.depth_strength),
            foil: settings.is_foiled().then_some(settings.foil_strength),
            clean: [cleanup.crop, cleanup.straighten, cleanup.denoise],
            sharper: cleanup.upscale,
            colored: cleanup.colorize,
            paper: settings.comfort.page_curl,
        }
    }

    /// Turns on just this. How strong everything else was stays for the next time.
    pub fn put(&self, settings: &mut AppSettings) {
        self.put_light(settings);
        for (strength, kept) in [
            (self.depth, &mut settings.depth_strength),
            (self.foil, &mut settings.foil_strength),
        ] {
            if let Some(strength) = strength {
                *kept = strength.clamp(0.0, 1.0);
            }
        }
        settings.set_depth(self.depth.is_some(), self.foil.is_some());
        settings.set_clean_scan(false);
        let cleanup = &mut settings.cleanup;
        [cleanup.crop, cleanup.straighten, cleanup.denoise] = self.clean;
        cleanup.upscale = self.sharper;
        cleanup.colorize = self.colored;
        settings.comfort.page_curl = self.paper;
    }

    /// Only what the page shows at once: light, colors and the cover.
    pub fn put_light(&self, settings: &mut AppSettings) {
        let comfort = &mut settings.comfort;
        comfort.set_dim(self.dim.clamp(0.0, *crate::comfort::DIM.end()));
        comfort.warmth = self.warmth.clamp(0.0, 1.0);
        settings.color_filter = ColorFilter::Off;
        if let Some((filter, strength)) = self.filter {
            settings.color_filter = filter;
            settings.color_filter_strength = strength.clamp(0.0, 1.0);
        }
        settings.cover_unread = self.covering.is_some();
        if let Some(covering) = self.covering {
            covering.put(settings);
        }
    }
}

/// The styles the program comes with.
pub fn ready() -> [(&'static str, Parts); 5] {
    let plain = Parts::default();
    [
        ("Original", plain),
        (
            "Evening",
            Parts {
                dim: crate::comfort::NIGHT_DIM,
                warmth: crate::comfort::NIGHT_WARMTH,
                ..plain
            },
        ),
        (
            "Old issue",
            Parts {
                warmth: 0.4,
                filter: Some((ColorFilter::LowSaturation, 0.8)),
                ..plain
            },
        ),
        (
            "Crisp",
            Parts {
                filter: Some((ColorFilter::HighContrast, 0.8)),
                ..plain
            },
        ),
        (
            "No spoilers",
            Parts {
                covering: Some(Covering {
                    strength: 0.5,
                    ..Covering::default()
                }),
                ..plain
            },
        ),
    ]
}

/// A style of the reader's own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub name: String,
    pub parts: Parts,
}

/// Comics that have a look of their own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    /// By its id, so that it may be moved or renamed.
    Comic(String),
    /// The comics of one series in a folder.
    Series { folder: PathBuf, key: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Worn {
    pub place: Place,
    pub parts: Parts,
}

/// Where the look that is on belongs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Comic,
    Series,
    Everywhere,
}

/// Looks of single comics that are remembered at most.
const MOST_WORN: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wardrobe {
    pub own: Vec<Own>,
    /// The looks of comics and series that have one, the newest last.
    pub worn: Vec<Worn>,
    /// Set while the look that is on is only for some comics: which ones, and the look of all
    /// others meanwhile.
    pub narrow: Option<Worn>,
    /// The sheet with the looks shows the styles and not the single effects.
    pub open: bool,
}

impl Wardrobe {
    pub fn scope(&self) -> Scope {
        match self.narrow.as_ref().map(|narrow| &narrow.place) {
            None => Scope::Everywhere,
            Some(Place::Comic(_)) => Scope::Comic,
            Some(Place::Series { .. }) => Scope::Series,
        }
    }

    fn worn_in(&self, place: &Place) -> Option<Parts> {
        let worn = self.worn.iter().find(|worn| worn.place == *place);
        worn.map(|worn| worn.parts)
    }

    fn forget(&mut self, place: &Place) {
        self.worn.retain(|worn| worn.place != *place);
    }
}

impl AppSettings {
    /// Notes the look that is on for the comics it belongs to.
    pub fn keep_worn(&mut self) {
        let parts = Parts::of(self);
        let wardrobe = &mut self.wardrobe;
        let Some(place) = wardrobe.narrow.as_ref().map(|narrow| narrow.place.clone()) else {
            return;
        };
        if let Some(worn) = wardrobe.worn.iter_mut().find(|worn| worn.place == place) {
            worn.parts = parts;
            return;
        }
        wardrobe.worn.push(Worn { place, parts });
        let extra = wardrobe.worn.len().saturating_sub(MOST_WORN);
        wardrobe.worn.drain(..extra);
    }

    /// Another comic is opened: puts on its own look, or that of its series, or the usual one.
    /// `places` go from the comic to the series.
    pub fn dress_for(&mut self, places: &[Place]) {
        self.keep_worn();
        let usual = match self.wardrobe.narrow.take() {
            Some(narrow) => narrow.parts,
            None => Parts::of(self),
        };
        let own = places
            .iter()
            .find_map(|place| Some((place, self.wardrobe.worn_in(place)?)));
        let Some((place, parts)) = own else {
            usual.put(self);
            return;
        };
        self.wardrobe.narrow = Some(Worn {
            place: place.clone(),
            parts: usual,
        });
        parts.put(self);
    }

    /// The look that is on is from now on for `place`, or for all comics. `places` are those of
    /// the open comic, from the comic to the series.
    pub fn wear_in(&mut self, place: Option<&Place>, places: &[Place]) {
        self.keep_worn();
        let usual = match self.wardrobe.narrow.take() {
            Some(narrow) => narrow.parts,
            None => Parts::of(self),
        };
        // A narrower look would hide the wider one.
        for narrower in places.iter().take_while(|other| Some(*other) != place) {
            self.wardrobe.forget(narrower);
        }
        self.wardrobe.narrow = place.map(|place| Worn {
            place: place.clone(),
            parts: usual,
        });
        self.keep_worn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(comic: &str, series: &str) -> [Place; 2] {
        let folder = PathBuf::from("comics");
        let key = series.to_owned();
        [
            Place::Comic(comic.to_owned()),
            Place::Series { folder, key },
        ]
    }

    #[test]
    fn a_style_is_recognised_after_it_was_put_on() {
        let mut settings = AppSettings::default();
        assert_eq!(Parts::of(&settings), Parts::default());
        for (name, parts) in ready() {
            parts.put(&mut settings);
            assert_eq!(Parts::of(&settings), parts, "{name}");
        }
        let all = Parts {
            depth: Some(0.3),
            foil: Some(0.4),
            clean: [false, true, true],
            sharper: true,
            colored: true,
            paper: true,
            ..Default::default()
        };
        all.put(&mut settings);
        assert_eq!(Parts::of(&settings), all);
        let saved = serde_json::to_string(&all).unwrap();
        assert_eq!(serde_json::from_str::<Parts>(&saved).unwrap(), all);
    }

    #[test]
    fn no_two_ready_styles_are_the_same() {
        let ready = ready();
        for (i, (name, parts)) in ready.iter().enumerate() {
            let same = |(_, other): &&(&str, Parts)| other == parts;
            assert_eq!(ready.iter().filter(same).count(), 1, "{i} {name}");
        }
    }

    #[test]
    fn the_original_leaves_strengths_for_the_next_time() {
        let mut settings = AppSettings {
            color_filter: ColorFilter::HighContrast,
            color_filter_strength: 0.7,
            cover_unread: true,
            cover_strength: 0.9,
            ..Default::default()
        };
        Parts::default().put(&mut settings);
        assert!(!settings.cover_unread && settings.color_filter == ColorFilter::Off);
        assert_eq!(settings.color_filter_strength, 0.7);
        assert_eq!(settings.cover_strength, 0.9);
    }

    #[test]
    fn a_comic_and_a_series_have_looks_of_their_own() {
        let [first, second] = [places("one", "eerie"), places("two", "eerie")];
        let other = places("three", "heroes");
        let mut settings = AppSettings::default();
        let warmth = |s: &AppSettings| s.comfort.warmth;
        settings.comfort.warmth = 0.1;
        settings.dress_for(&first);
        settings.wear_in(Some(&first[1]), &first);
        settings.comfort.warmth = 0.5;
        settings.dress_for(&second);
        assert_eq!(warmth(&settings), 0.5);
        settings.wear_in(Some(&second[0]), &second);
        settings.comfort.warmth = 0.9;
        settings.dress_for(&other);
        assert_eq!(warmth(&settings), 0.1);
        assert_eq!(settings.wardrobe.scope(), Scope::Everywhere);
        settings.dress_for(&first);
        assert_eq!(warmth(&settings), 0.5);
        assert_eq!(settings.wardrobe.scope(), Scope::Series);
        settings.dress_for(&second);
        assert_eq!(warmth(&settings), 0.9);
        // Everywhere: also in the series, and for the comic itself.
        settings.wear_in(None, &second);
        for comic in [&first, &other, &second] {
            settings.dress_for(comic);
            assert_eq!(warmth(&settings), 0.9);
        }
        assert!(settings.wardrobe.worn.is_empty());
    }
}
