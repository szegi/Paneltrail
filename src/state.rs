// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

use crate::history::History;
use crate::panels::DetectorKind;
use crate::translate::TranslationSettings;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock, PoisonError};

/// Numbers the saved states, so that an older one is not written over a newer one.
static SAVES: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanMode {
    CtrlDrag,
    Drag,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageNavMode {
    ClickZones,
    ArrowButtons,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResumeMode {
    Prompt,
    Auto,
    Off,
}

/// Pages translated in advance at most.
pub const MOST_AHEAD: usize = 200;

/// The window at the next start.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPlace {
    pub size: [f32; 2],
    pub maximized: bool,
    /// Asked for in the settings, and not what the window was like last.
    pub start_in_full_screen: bool,
}

impl WindowPlace {
    /// A smaller window is of no use.
    pub const LEAST: f32 = 200.0;
}

impl Default for WindowPlace {
    fn default() -> Self {
        Self {
            size: [1280.0, 900.0],
            maximized: false,
            start_in_full_screen: false,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub window: WindowPlace,
    pub zoom_sensitivity: f32,
    pub pan_mode: PanMode,
    pub page_nav_mode: PageNavMode,
    pub always_show_slider: bool,
    /// Fan the pages out over the page slider.
    pub accordion: bool,
    pub resume_mode: ResumeMode,
    /// Panel detector used by the guided view and the panel map.
    pub detector: DetectorKind,
    /// Whether the guided view shows the whole page around its panels.
    pub guided_pacing: crate::guided::Pacing,
    /// With the overviews: small panels read together, tall ones in two halves.
    pub regroup_panels: bool,
    /// Show the next panel faintly beside the current one.
    pub ghost_panel: bool,
    pub ghost_strength: f32,
    /// Model file for `DetectorKind::CustomYolo`.
    pub custom_model: Option<PathBuf>,
    pub translation: TranslationSettings,
    /// The last set-up of each way to translate, and the one put together by hand.
    pub translation_ways: [Option<crate::translate::SetUp>; 4],
    /// How many pages after the current one are translated in advance.
    pub translate_ahead: usize,
    /// X-ray view: describe and look up what the reader clicks.
    pub xray: crate::xray::XraySettings,
    /// Shortcuts other than the usual ones.
    pub keys: Vec<crate::hotkeys::OwnKey>,
    /// For a computer that children read on.
    pub lock: crate::lock::Lock,
    /// Count pages, finished comics and reading time.
    pub track_reading: bool,
    /// Tell whether the open comic can be finished before `bedtime`.
    pub bedtime_on: bool,
    /// Minutes since midnight.
    pub bedtime: u16,
    pub weekly_goal: crate::rewards::Goal,
    /// Daltonization and other colour changes to the pages.
    pub color_filter: crate::colorfilter::ColorFilter,
    /// 0 leaves the colours alone, 1 is the full filter.
    pub color_filter_strength: f32,
    /// Borders, crooked scans, noise, low resolution and missing colors.
    pub cleanup: crate::retouch::Cleanup,
    /// Cover the panels of a page that were not read yet.
    pub cover_unread: bool,
    pub cover: crate::fog::Cover,
    pub cover_strength: f32,
    /// Dragging wipes the cover off.
    pub cover_scratch: bool,
    /// A printed look for the cover.
    pub cover_style: crate::fog::Style,
    /// Panels clear up grain by grain, quickly, instead of fading.
    pub cover_dissolve: bool,
    /// The edge of the next covered panel glows softly.
    pub cover_pulse: bool,
    /// The cover follows the real shape of the panels and leaves the paper between them clear.
    pub cover_fit_shape: bool,
    /// With the shape, also what sticks out of a panel's frame, and its speech balloons.
    pub cover_bleed_guard: bool,
    /// The cover lifts in a circle around the pointer; a click opens the panel.
    pub cover_flashlight: bool,
    /// Shift near things in the pictures against far ones with the pointer.
    pub depth_effect: bool,
    pub depth_strength: f32,
    /// Off for the foil alone.
    pub depth_shift: bool,
    /// A soft light that follows the pointer glints over the shapes, like a foil cover.
    pub depth_foil: bool,
    pub foil_strength: f32,
    /// Enlarge the speech balloon under the pointer.
    pub bubble_pop: bool,
    pub pop_trigger: crate::pop::Trigger,
    pub pop_zoom: f32,
    /// Social-media cards.
    pub card: crate::cards::CardSettings,
    /// Panels as a GIF or a video.
    pub clip: crate::clips::ClipSettings,
    /// The video of the pages that goes from panel to panel.
    pub reel: crate::reel::ReelSettings,
    /// Covers of all comics in a folder.
    pub library: crate::library::LibrarySettings,
    /// Views with a window of their own.
    pub windows: crate::side::Places,
    pub comfort: crate::comfort::Comfort,
    /// Whole looks, and which comics have one of their own.
    pub wardrobe: crate::styles::Wardrobe,
    /// Reading balloons aloud.
    pub speech: crate::speech::SpeechSettings,
}

impl AppSettings {
    /// Numbers out of their range, or not numbers at all, from a file edited by hand or
    /// damaged, go back to what the settings allow, as in Komaz 0.3.3.
    fn sanitize(&mut self) {
        let usual = Self::default();
        let fit = |value: &mut f32, range: std::ops::RangeInclusive<f32>, usual: f32| {
            *value = if value.is_finite() {
                value.clamp(*range.start(), *range.end())
            } else {
                usual
            };
        };
        fit(
            &mut self.zoom_sensitivity,
            0.25..=3.0,
            usual.zoom_sensitivity,
        );
        fit(&mut self.ghost_strength, 0.0..=1.0, usual.ghost_strength);
        fit(
            &mut self.color_filter_strength,
            0.0..=1.0,
            usual.color_filter_strength,
        );
        fit(&mut self.cover_strength, 0.0..=1.0, usual.cover_strength);
        fit(&mut self.depth_strength, 0.0..=1.0, usual.depth_strength);
        fit(&mut self.foil_strength, 0.0..=1.0, usual.foil_strength);
        fit(&mut self.pop_zoom, crate::pop::ZOOM, usual.pop_zoom);
        fit(
            &mut self.comfort.dim,
            crate::comfort::DIM,
            usual.comfort.dim,
        );
        fit(&mut self.comfort.warmth, 0.0..=1.0, usual.comfort.warmth);
        for (side, usual) in self.window.size.iter_mut().zip(usual.window.size) {
            fit(side, WindowPlace::LEAST..=16_000.0, usual);
        }
        // The last minute of the day; later would put bedtime on another day.
        self.bedtime = self.bedtime.min(23 * 60 + 59);
        // As far as the settings let it be set.
        self.translate_ahead = self.translate_ahead.min(MOST_AHEAD);
    }
}

impl AppSettings {
    /// Leaves just the page as it was drawn. How each effect is set up stays for the next time.
    pub fn turn_effects_off(&mut self) {
        self.bubble_pop = false;
        self.speech.on = false;
        self.cover_unread = false;
        self.depth_effect = false;
        self.comfort.set_night(false);
        self.color_filter = crate::colorfilter::ColorFilter::Off;
        self.cleanup.colorize = false;
        self.cleanup.upscale = false;
        self.set_clean_scan(false);
        self.comfort.page_curl = false;
    }

    pub fn is_shifted(&self) -> bool {
        self.depth_effect && self.depth_shift && self.depth_strength > 0.0
    }

    pub fn is_foiled(&self) -> bool {
        self.depth_effect && self.depth_foil
    }

    /// Both need to know what is near, and are off together. Which of them were on stays.
    pub fn set_depth(&mut self, shift: bool, foil: bool) {
        self.depth_effect = shift || foil;
        if !self.depth_effect {
            return;
        }
        self.depth_shift = shift;
        self.depth_foil = foil;
        if shift && self.depth_strength <= 0.0 {
            self.depth_strength = Self::default().depth_strength;
        }
    }

    /// Whether any part of cleaning up poor scans is on.
    pub fn is_clean_scan(&self) -> bool {
        self.cleanup.crop || self.cleanup.straighten || self.cleanup.denoise
    }

    /// Turned on again, it has the parts it had before.
    pub fn set_clean_scan(&mut self, on: bool) {
        if on {
            let [crop, straighten, denoise] = self.comfort.clean_parts;
            self.cleanup.crop = crop;
            self.cleanup.straighten = straighten;
            self.cleanup.denoise = denoise;
        } else if self.is_clean_scan() {
            let cleanup = &mut self.cleanup;
            self.comfort.clean_parts = [cleanup.crop, cleanup.straighten, cleanup.denoise];
            cleanup.crop = false;
            cleanup.straighten = false;
            cleanup.denoise = false;
        }
    }

    /// Puts all options back. What the reader gave the program, and what it has already told
    /// them, are no options.
    pub fn reset(&mut self) {
        let old = std::mem::take(self);
        self.library.folders = old.library.folders;
        self.library.private = old.library.private;
        self.translation.keys = old.translation.keys;
        self.translation.target_language = old.translation.target_language;
        self.xray.brave_key = old.xray.brave_key;
        self.lock = old.lock;
        self.track_reading = old.track_reading;
        self.window.size = old.window.size;
        self.window.maximized = old.window.maximized;
        self.wardrobe.own = old.wardrobe.own;
        self.comfort.introduced = old.comfort.introduced;
        self.comfort.detector_offered = old.comfort.detector_offered;
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            window: WindowPlace::default(),
            zoom_sensitivity: 1.0,
            pan_mode: PanMode::CtrlDrag,
            page_nav_mode: PageNavMode::ClickZones,
            always_show_slider: false,
            accordion: true,
            resume_mode: ResumeMode::Prompt,
            detector: DetectorKind::Heuristic,
            guided_pacing: crate::guided::Pacing::Panels,
            regroup_panels: true,
            ghost_panel: true,
            ghost_strength: 0.5,
            custom_model: None,
            xray: crate::xray::XraySettings::default(),
            keys: Vec::new(),
            lock: Default::default(),
            translation: TranslationSettings::default(),
            translation_ways: Default::default(),
            translate_ahead: 10,
            track_reading: true,
            bedtime_on: false,
            bedtime: 23 * 60,
            weekly_goal: crate::rewards::Goal::default(),
            color_filter: crate::colorfilter::ColorFilter::Off,
            color_filter_strength: 1.0,
            cleanup: Default::default(),
            cover_unread: false,
            cover: crate::fog::Cover::Blur,
            cover_strength: 0.5,
            cover_scratch: false,
            cover_style: crate::fog::Style::Plain,
            cover_dissolve: false,
            cover_pulse: false,
            cover_fit_shape: false,
            cover_bleed_guard: false,
            cover_flashlight: false,
            depth_effect: false,
            depth_strength: 0.5,
            depth_shift: true,
            depth_foil: false,
            foil_strength: 0.6,
            bubble_pop: false,
            pop_trigger: crate::pop::Trigger::Hover,
            pop_zoom: 2.2,
            card: crate::cards::CardSettings::default(),
            clip: Default::default(),
            reel: Default::default(),
            library: crate::library::LibrarySettings::default(),
            windows: crate::side::Places::default(),
            comfort: crate::comfort::Comfort::default(),
            wardrobe: Default::default(),
            speech: crate::speech::SpeechSettings::default(),
        }
    }
}

/// The folder that holds `config` and `models`: the one of the program, so that it can be carried
/// along. On a Mac an app cannot keep files in itself, and on Linux the program may lie where the
/// user cannot write; then it is the folder the system has for this.
pub fn data_dir() -> &'static Path {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    FOLDER.get_or_init(|| {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        if cfg!(windows) && is_store_install(&beside) {
            // A program from the Microsoft Store cannot write where it is installed.
            if let Some(local) = std::env::var_os("LOCALAPPDATA") {
                return PathBuf::from(local).join("Paneltrail");
            }
        }
        if cfg!(windows) || (!is_in_app(&beside) && can_write(&beside)) {
            return beside;
        }
        let variable = |name| std::env::var_os(name).map(PathBuf::from);
        own_folder(variable("HOME"), variable("XDG_DATA_HOME")).unwrap_or(beside)
    })
}

/// Whether the program was installed from a package (MSIX), as from the Microsoft Store, which
/// puts it in the read-only `WindowsApps` folder.
fn is_store_install(folder: &Path) -> bool {
    folder
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("WindowsApps"))
}

fn is_in_app(folder: &Path) -> bool {
    folder.ends_with("Contents/MacOS")
}

fn can_write(folder: &Path) -> bool {
    let trial = folder.join(format!(".paneltrail-{}", std::process::id()));
    let written = fs::write(&trial, "").is_ok();
    let _ = fs::remove_file(&trial);
    written
}

fn own_folder(home: Option<PathBuf>, data: Option<PathBuf>) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return Some(home?.join("Library/Application Support/Paneltrail"));
    }
    // A relative path is to be ignored.
    let data = data.filter(|folder| folder.is_absolute());
    Some(
        data.or_else(|| Some(home?.join(".local/share")))?
            .join("paneltrail"),
    )
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    pub settings: AppSettings,
    #[serde(with = "crate::any_path::option")]
    pub last_file: Option<PathBuf>,
    pub last_page: usize,
    pub history: History,
}

impl AppState {
    /// `config/paneltrail_state.json` in the [`data_dir`].
    pub fn path() -> PathBuf {
        if cfg!(test) {
            // Tests of the whole program save like the program does, but not beside it.
            let folder = format!("paneltrail-tests-{}", std::process::id());
            return std::env::temp_dir()
                .join(folder)
                .join("paneltrail_state.json");
        }
        data_dir().join("config").join("paneltrail_state.json")
    }

    /// Loads state from disk, cleaning up `last_file` if resume is disabled. A file that is missing
    /// stays: it may lie on a drive that is not connected now.
    pub fn load() -> Self {
        let (mut state, _): (Self, _) = read_or_salvage(&Self::path());
        crate::secrets::fill(&mut state.settings);
        state.settings.sanitize();
        *known_settings() = Some(state.settings.clone());
        if state.settings.resume_mode == ResumeMode::Off
            && (state.last_file.is_some() || state.last_page != 0)
        {
            state.last_file = None;
            state.last_page = 0;
            state.clone().save();
        }
        // Who has read here before knows how.
        state.settings.comfort.introduced |= !state.history.entries.is_empty();
        // Saved before every comic had its own place.
        if state.history.entries.is_empty()
            && let Some(file) = &state.last_file
            && is_there(file)
        {
            state.history.visit(file, state.last_page, 0, false);
        }
        state
    }

    /// Reads a state file as [`load`](Self::load) does, without what that changes elsewhere.
    #[cfg(test)]
    pub(crate) fn read_at(path: &Path) -> Self {
        let (mut state, _): (Self, _) = read_or_salvage(path);
        state.settings.sanitize();
        state
    }

    /// Writes `paneltrail_state.json`, creating the `config/` directory if needed. Comics that
    /// another window added to the file meanwhile are kept, and so are settings it changed.
    pub fn save(self) {
        self.write(SAVES.fetch_add(1, Ordering::Relaxed));
    }

    /// Like [`save`](Self::save), on a thread of its own. Of states saved in quick succession
    /// only the last one is written.
    pub fn save_later(self) {
        static SAVER: OnceLock<Mutex<Sender<(u64, AppState)>>> = OnceLock::new();
        let number = SAVES.fetch_add(1, Ordering::Relaxed);
        let saver = SAVER.get_or_init(|| {
            let (sender, receiver) = std::sync::mpsc::channel::<(u64, AppState)>();
            std::thread::spawn(move || {
                while let Ok(mut latest) = receiver.recv() {
                    while let Ok(newer) = receiver.try_recv() {
                        latest = newer;
                    }
                    let (number, state) = latest;
                    state.write(number);
                }
            });
            Mutex::new(sender)
        });
        let sent = saver
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send((number, self));
        if let Err(unsent) = sent {
            let (number, state) = unsent.0;
            state.write(number);
        }
    }

    /// Writes the state unless a newer one was written already.
    fn write(mut self, number: u64) {
        static WRITTEN: Mutex<Option<u64>> = Mutex::new(None);
        let mut written = WRITTEN.lock().unwrap_or_else(PoisonError::into_inner);
        if written.is_some_and(|last| last > number) {
            return;
        }
        let path = Self::path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        crate::secrets::store(&self.settings);
        let (on_disk, whole): (Self, _) = read_or_salvage(&path);
        self.history.merge(on_disk.history, whole);
        let ours = self.settings.clone();
        let mut known = known_settings();
        if whole
            && let Some(known) = known.as_ref()
            && let Some(mut merged) = crate::merge::merge(&ours, known, &on_disk.settings)
        {
            merged.sanitize();
            self.settings = merged;
        }
        match serde_json::to_string_pretty(&self) {
            Ok(json) if write_file(&path, &json) => *known = Some(ours),
            Ok(_) => {}
            Err(e) => tell_unwritten(&path, &e.into()),
        }
        *written = Some(number);
    }
}

/// Whether a file is there, without waiting for a drive that does not answer.
pub fn is_there(file: &Path) -> bool {
    let file = file.to_owned();
    let answer = crate::patient::ask(move || file.is_file(), || ());
    answer.recv_timeout(crate::patient::MOMENT) == Ok(true)
}

/// The settings of this window when they were last read or written, to tell its own changes from
/// those of another window.
fn known_settings() -> std::sync::MutexGuard<'static, Option<AppSettings>> {
    static KNOWN: Mutex<Option<AppSettings>> = Mutex::new(None);
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The files of Komaz that Paneltrail goes on with, without their first word.
const CARRIED_OVER: [&str; 3] = ["state.json", "reading.json", "web.json"];

/// Takes over settings and reading stats when Paneltrail is started for the first time where
/// Komaz was used. The files are copied, so that the old program goes on working.
pub fn carry_over_from_komaz() {
    if let Some(folder) = AppState::path().parent() {
        carry_over(folder);
    }
}

fn carry_over(folder: &Path) {
    for name in CARRIED_OVER {
        let (old, new) = (
            folder.join(format!("komaz_{name}")),
            folder.join(format!("paneltrail_{name}")),
        );
        if old.is_file()
            && !new.exists()
            && let Err(e) = fs::copy(&old, &new)
        {
            eprintln!("Cannot take over {}: {e}", old.display());
        }
    }
}

/// Reads a text file. `None` when there is none, and also when it cannot be read: then it is
/// put aside with [`keep_damaged`] first, as a file locked by another program or one that is
/// not text is not the same as no file, and must not be written over.
pub fn read_text(path: &Path) -> Option<String> {
    match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            keep_damaged(path, &e.to_string());
            None
        }
    }
}

/// Reads a JSON file, or gives the default when there is none. A file that cannot be read is
/// moved aside to `*.damaged.json` first, so that the next save does not write over what it
/// still holds.
pub fn read_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    let Some(text) = read_text(path) else {
        return T::default();
    };
    match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(e) => {
            keep_damaged(path, &e.to_string());
            T::default()
        }
    }
}

/// Like [`read_json`], but keeps those parts of a damaged file that can still be read. Also tells
/// whether there was a file and all of it could be read.
fn read_or_salvage<T: serde::de::DeserializeOwned + Serialize + Default>(path: &Path) -> (T, bool) {
    match read_text(path) {
        Some(text) => parse_or_salvage(path, &text),
        None => (T::default(), false),
    }
}

/// [`read_or_salvage`] for the text that was read from `path`.
pub fn parse_or_salvage<T: serde::de::DeserializeOwned + Serialize + Default>(
    path: &Path,
    text: &str,
) -> (T, bool) {
    let read = serde_json::from_str(text).map(|read| (read, true));
    read.unwrap_or_else(|e| {
        let kept = crate::salvage::salvage(text);
        let then = match kept {
            Some(_) => "what could still be read is used",
            None => STARTS_OVER,
        };
        put_aside(path, &e.to_string(), then);
        (kept.unwrap_or_default(), false)
    })
}

const STARTS_OVER: &str = "it starts over empty";

/// Files that could not be read or written since the last [`take_damaged`], for the user to see.
static DAMAGED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static ANY_DAMAGED: AtomicBool = AtomicBool::new(false);
/// Files that could neither be read nor put aside: [`write_file`] leaves them as they are until
/// the program is started again.
static LEFT_ALONE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Puts a file that cannot be read aside, so that writing the file again does not lose what is
/// in it. Each one gets a name of its own, as `pins.damaged-1765871234.json`, so an earlier one is
/// never replaced. The user is told through [`take_damaged`].
pub fn keep_damaged(path: &Path, why: &str) {
    put_aside(path, why, STARTS_OVER);
}

/// `then` tells the user what happens without the file.
fn put_aside(path: &Path, why: &str, then: &str) {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    eprintln!("Cannot read {}: {why}", path.display());
    let kept = damaged_name(path, |p| p.exists())
        .filter(|aside| fs::rename(path, aside).is_ok() || fs::copy(path, aside).is_ok());
    let note = match kept {
        Some(aside) => {
            let aside = aside
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            format!("{name} could not be read and was kept as {aside}; {then}.")
        }
        None => {
            LEFT_ALONE
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(path.to_path_buf());
            format!(
                "{name} could not be read, nor put aside: it is left as it is, and changes to it \
                 are not saved until Paneltrail is started again."
            )
        }
    };
    tell(note);
}

/// A name beside `path` that is not taken yet.
fn damaged_name(path: &Path, taken: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_string_lossy();
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy())
        .unwrap_or_default();
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (0..1000)
        .map(|n| match n {
            0 => format!("{stem}.damaged-{seconds}.{extension}"),
            n => format!("{stem}.damaged-{seconds}-{n}.{extension}"),
        })
        .map(|name| path.with_file_name(name))
        .find(|aside| !taken(aside))
}

/// What was put aside or could not be written since the last call, one line per file.
pub fn take_damaged() -> Option<String> {
    if !ANY_DAMAGED.swap(false, Ordering::Relaxed) {
        return None;
    }
    let notes = std::mem::take(&mut *DAMAGED.lock().unwrap_or_else(PoisonError::into_inner));
    (!notes.is_empty()).then(|| notes.join("\n"))
}

/// Files that could not be written, which the user was told.
static UNWRITTEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Tells the user that a file cannot be written, once for each until the program is started again.
fn tell_unwritten(path: &Path, why: &std::io::Error) {
    let mut told = UNWRITTEN.lock().unwrap_or_else(PoisonError::into_inner);
    if told.iter().any(|p| p == path) {
        return;
    }
    told.push(path.to_path_buf());
    tell(format!(
        "Changes are not saved: {} cannot be written ({why}).",
        path.display()
    ));
}

fn tell(note: String) {
    DAMAGED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(note);
    ANY_DAMAGED.store(true, Ordering::Relaxed);
}

/// Replaces a file in one step, so an interrupted write cannot leave half of it behind. Whether
/// it was written; if not, the user is told.
pub fn write_file(path: &Path, text: &str) -> bool {
    write_for(path, text, false)
}

/// The same for what only the user of the computer may read.
pub fn write_private(path: &Path, text: &str) -> bool {
    write_for(path, text, true)
}

fn write_for(path: &Path, text: &str, private: bool) -> bool {
    let left_alone = LEFT_ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    if left_alone.iter().any(|p| p == path) {
        eprintln!("Not writing {}: it could not be read", path.display());
        return false;
    }
    drop(left_alone);
    // Of its own, so that two windows or threads writing at once do not mix their drafts.
    static DRAFTS: AtomicU64 = AtomicU64::new(0);
    let number = DRAFTS.fetch_add(1, Ordering::Relaxed);
    let draft = path.with_extension(format!("{}-{number}.tmp", std::process::id()));
    // On the disk before it takes the place of the old file, or a power cut could leave it empty.
    let put_down = || {
        let mut options = fs::File::options();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if private {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        // Folders of a user are closed to others on Windows.
        #[cfg(not(unix))]
        let _ = private;
        let mut file = options.open(&draft)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()
    };
    if let Err(e) = put_down().and_then(|()| fs::rename(&draft, path)) {
        eprintln!("Cannot write {}: {e}", path.display());
        let _ = fs::remove_file(&draft);
        tell_unwritten(path, &e);
        return false;
    }
    true
}

#[cfg(test)]
mod damaged_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_closed_to_others() {
        use std::os::unix::fs::PermissionsExt;
        let name = format!("paneltrail-private-{}.json", std::process::id());
        let path = std::env::temp_dir().join(name);
        assert!(write_private(&path, "{}"));
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        let _ = fs::remove_file(&path);
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn an_earlier_damaged_file_is_not_replaced() {
        let path = Path::new("/config/pins.json");
        let first = damaged_name(path, |_| false).unwrap();
        let name = first.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("pins.damaged-") && name.ends_with(".json"),
            "{name}"
        );
        let second = damaged_name(path, |p| p == first).unwrap();
        assert_ne!(first, second);
        assert_eq!(second.parent(), Some(Path::new("/config")));
    }

    #[test]
    fn an_unreadable_file_is_kept_and_reported() {
        let dir = std::env::temp_dir().join(format!("paneltrail-damaged-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        for _ in 0..2 {
            fs::write(&path, "{ not json").unwrap();
            let read: std::collections::BTreeMap<String, u32> = read_json(&path);
            assert!(read.is_empty());
            assert!(!path.exists());
        }
        let kept = fs::read_dir(&dir).unwrap().count();
        assert_eq!(kept, 2, "both damaged files are kept");
        assert!(take_damaged().is_some_and(|note| note.contains("state.json")));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_is_not_text_is_kept_too() {
        let dir = std::env::temp_dir().join(format!("paneltrail-not-text-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("keys.json");
        fs::write(&path, [0xff, 0xfe, b'{']).unwrap();
        assert_eq!(read_text(&path), None);
        assert!(!path.exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "kept aside");
        assert_eq!(read_text(&dir.join("none.json")), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_written_is_told_once() {
        let dir = std::env::temp_dir().join(format!("paneltrail-unwritten-{}", std::process::id()));
        // A folder in its place.
        let path = dir.join("unwritten.json");
        fs::create_dir_all(path.join("inside")).unwrap();
        write_file(&path, "new");
        write_file(&path, "newer");
        let told = UNWRITTEN.lock().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(told.iter().filter(|told| **told == path).count(), 1);
        drop(told);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no draft is left");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_left_alone_is_not_written() {
        let dir =
            std::env::temp_dir().join(format!("paneltrail-left-alone-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        fs::write(&path, "kept").unwrap();
        LEFT_ALONE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(path.clone());
        write_file(&path, "new");
        assert_eq!(fs::read_to_string(&path).unwrap(), "kept");
        fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod data_dir_tests {
    use super::*;

    #[test]
    fn apps_keep_their_files_outside() {
        assert!(is_in_app(Path::new(
            "/Applications/Paneltrail.app/Contents/MacOS"
        )));
        assert!(!is_in_app(Path::new("/home/me/Paneltrail")));
        assert!(is_store_install(Path::new(
            "/Program Files/WindowsApps/Paneltrail_0.3.0.0_x64__abc"
        )));
        assert!(is_store_install(Path::new(
            "/Program Files/windowsapps/Paneltrail"
        )));
        assert!(!is_store_install(Path::new(
            "/IDEAProjects/paneltrail/target/release"
        )));
        assert!(can_write(&std::env::temp_dir()));
        assert!(!can_write(Path::new("/no/such/folder")));
    }

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn linux_has_a_folder_for_files_of_programs() {
        let own = |data: &str| own_folder(Some("/home/me".into()), Some(data.into()));
        assert_eq!(own("/data"), Some("/data/paneltrail".into()));
        assert_eq!(own("data"), Some("/home/me/.local/share/paneltrail".into()));
        assert_eq!(own_folder(None, None), None);
    }
}

#[cfg(test)]
mod carry_over_tests {
    use super::*;

    #[test]
    fn old_files_are_copied_once() {
        let folder =
            std::env::temp_dir().join(format!("paneltrail-carry-over-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("komaz_state.json"), "old").unwrap();
        fs::write(folder.join("komaz_reading.json"), "old").unwrap();
        fs::write(folder.join("paneltrail_reading.json"), "new").unwrap();
        carry_over(&folder);
        let read = |name: &str| fs::read_to_string(folder.join(name)).ok();
        assert_eq!(read("paneltrail_state.json").as_deref(), Some("old"));
        assert_eq!(read("paneltrail_reading.json").as_deref(), Some("new"));
        assert_eq!(read("komaz_state.json").as_deref(), Some("old"));
        assert_eq!(read("paneltrail_web.json"), None);
        fs::remove_dir_all(&folder).unwrap();
    }
}

#[cfg(test)]
mod sanitize_tests {
    use super::AppSettings;

    #[test]
    fn numbers_out_of_range_or_not_numbers_go_back_within_range() {
        let mut settings = AppSettings {
            zoom_sensitivity: 0.0,
            ghost_strength: f32::NAN,
            pop_zoom: 99.0,
            depth_strength: -1.0,
            bedtime: u16::MAX,
            translate_ahead: usize::MAX,
            ..AppSettings::default()
        };
        settings.sanitize();
        assert_eq!(settings.zoom_sensitivity, 0.25);
        assert_eq!(
            settings.ghost_strength,
            AppSettings::default().ghost_strength
        );
        assert_eq!(settings.pop_zoom, *crate::pop::ZOOM.end());
        assert_eq!(settings.depth_strength, 0.0);
        assert_eq!(settings.bedtime, 23 * 60 + 59);
        assert_eq!(settings.translate_ahead, super::MOST_AHEAD);
    }
}

#[cfg(test)]
mod reset_tests {
    use super::*;

    #[test]
    fn a_reset_keeps_the_folders_of_the_library() {
        let mut settings = AppSettings::default();
        settings.library.folders = vec![PathBuf::from("Comics")];
        settings.comfort.introduced = true;
        settings.accordion = !settings.accordion;
        settings.xray.brave_key = "key".into();
        settings.reset();
        assert_eq!(settings.xray.brave_key, "key");
        assert_eq!(settings.library.folders, [PathBuf::from("Comics")]);
        assert!(settings.comfort.introduced);
        assert_eq!(settings.accordion, AppSettings::default().accordion);
    }
}

#[cfg(test)]
mod effect_tests {
    use super::*;

    #[test]
    fn turning_effects_off_leaves_none_on() {
        let mut settings = AppSettings {
            bubble_pop: true,
            cover_unread: true,
            depth_effect: true,
            color_filter: crate::colorfilter::ColorFilter::HighContrast,
            ..Default::default()
        };
        settings.speech.on = true;
        settings.comfort.set_night(true);
        settings.comfort.page_curl = true;
        settings.cleanup.colorize = true;
        settings.cleanup.upscale = true;
        settings.cleanup.straighten = true;
        settings.turn_effects_off();
        assert!(!settings.bubble_pop && !settings.cover_unread && !settings.depth_effect);
        assert!(!settings.speech.on && !settings.comfort.is_night());
        assert!(!settings.comfort.page_curl && !settings.is_clean_scan());
        assert!(!settings.cleanup.colorize && !settings.cleanup.upscale);
        assert_eq!(settings.color_filter, crate::colorfilter::ColorFilter::Off);
    }

    #[test]
    fn depth_and_foil_go_on_and_off_by_themselves() {
        let mut settings = AppSettings {
            depth_strength: 0.0,
            ..AppSettings::default()
        };
        settings.set_depth(false, true);
        assert!(settings.is_foiled() && !settings.is_shifted());
        settings.set_depth(true, true);
        assert!(settings.is_foiled() && settings.is_shifted());
        settings.set_depth(false, false);
        assert!(!settings.is_foiled() && !settings.is_shifted());
        // The key brings back what there was.
        settings.depth_effect = true;
        assert!(settings.is_foiled() && settings.is_shifted());
    }

    #[test]
    fn a_clean_scan_comes_back_with_the_parts_it_had() {
        let mut settings = AppSettings::default();
        settings.set_clean_scan(false);
        settings.set_clean_scan(true);
        let parts = |s: &AppSettings| (s.cleanup.crop, s.cleanup.straighten, s.cleanup.denoise);
        assert_eq!(parts(&settings), (true, true, true));
        settings.cleanup.crop = false;
        settings.set_clean_scan(false);
        assert_eq!(parts(&settings), (false, false, false));
        settings.set_clean_scan(true);
        assert_eq!(parts(&settings), (false, true, true));
    }
}
