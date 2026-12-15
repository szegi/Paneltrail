// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

use crate::accordion::{self, Accordion};
use crate::analysis::{AnalysisEvent, Analyzer, Downloadable};
use crate::archive::is_supported_archive;
use crate::cards;
use crate::comfort;
use crate::fog;
use crate::geometry::NormRect;
use crate::ghost;
use crate::guided;
use crate::hotkeys::{self, Action, CTRL};
use crate::identity;
use crate::library::{self, Library};
use crate::loader::{Event, Opened, PageId};
use crate::options::{self, Item, Tab};
use crate::panels::DetectorKind;
use crate::parallax;
use crate::pins;
use crate::pop;
use crate::scale;
use crate::shelf::{self, Place, Shelf};
use crate::state::{AppSettings, AppState, PageNavMode, PanMode, ResumeMode};
use crate::translate::{self, Engine, ModelSource, PageTranslation, Reader};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

const GITHUB_URL: &str = env!("CARGO_PKG_REPOSITORY");

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpreadMode {
    Single,
    Double,
    /// The pages one under another in a strip to scroll through, as webtoons are read.
    Scroll,
}

/// The widest the strip of the scroll view is drawn, before zooming.
const SCROLL_WIDTH: f32 = 800.0;

/// What a click on the panel map asks for.
#[derive(Clone, Copy)]
enum MapPick {
    Panel(usize),
    WholePage,
}

/// Which stop to land on once a page's panels are known.
#[derive(Clone, Copy, PartialEq)]
enum StopTarget {
    First,
    Last,
    /// The panel that fills this area.
    At(NormRect),
    Panel(usize),
}

/// An X-ray question about one spot on a page, and its answer once it arrives.
struct XrayPopup {
    request: u64,
    page: usize,
    target: crate::xray::Target,
    result: Option<Result<crate::xray::XrayResult, String>>,
}

enum XrayChoice {
    Retry,
    /// Move the answer to a window of its own, or back.
    Switch,
}

/// The answer about something in the picture. `own` is whether it has a window to itself.
fn draw_xray_answer(ui: &mut egui::Ui, popup: &XrayPopup, own: bool) -> Option<XrayChoice> {
    let mut choice = None;
    match &popup.result {
        None => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Looking at it...");
            });
        }
        Some(Err(message)) => {
            ui.colored_label(egui::Color32::LIGHT_RED, message);
            if ui.small_button("Retry").clicked() {
                choice = Some(XrayChoice::Retry);
            }
        }
        Some(Ok(found)) => {
            ui.heading(&found.name);
            ui.label(&found.description);
            if !found.details.is_empty() {
                ui.separator();
                if own {
                    ui.label(&found.details);
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(220.0)
                        .show(ui, |ui| ui.label(&found.details));
                }
            }
            if let Some(error) = &found.lookup_error {
                ui.label(
                    egui::RichText::new(error)
                        .small()
                        .color(egui::Color32::LIGHT_RED),
                );
            }
            for source in &found.sources {
                ui.hyperlink_to(egui::RichText::new(&source.title).small(), &source.url);
            }
            if !found.search_query.is_empty() {
                ui.hyperlink_to(
                    format!("Search Google for \"{}\"", found.search_query),
                    crate::xray::google_search_url(&found.search_query),
                );
            }
        }
    }
    ui.add_space(4.0);
    let (text, hint) = if own {
        (
            "Back to the page",
            "Show the answer beside the picture again",
        )
    } else {
        (
            "Own window",
            "Keep the answers in a window of their own, for example on a second monitor",
        )
    };
    if ui.small_button(text).on_hover_text(hint).clicked() {
        choice = Some(XrayChoice::Switch);
    }
    choice
}

enum ModelList {
    Loading,
    Ready(Vec<String>),
    Failed(String),
}

type ModelListReply = (ModelSource, Result<Vec<String>, String>);

enum DownloadState {
    Running { received: u64, total: u64 },
    Failed(String),
}

/// How close the middle mouse button brings a page.
const MIDDLE_ZOOM: f32 = 2.0;
const MIN_ZOOM: f32 = 0.25;
const DIM_OUTSIDE_STOP: egui::Color32 = egui::Color32::from_black_alpha(200);
const MAP_DIM: egui::Color32 = egui::Color32::from_black_alpha(140);
/// Height at the bottom of the window that the floating page slider reacts to and covers.
const SLIDER_OVERLAY_ZONE: f32 = 60.0;
const ACCENT: egui::Color32 = egui::Color32::from_rgb(255, 170, 40);

pub struct CbzApp {
    /// Loads pages and keeps those of other comics.
    shelf: Shelf,
    retoucher: Option<crate::retouch::Retoucher>,
    retouch_job: crate::retouch::Job,
    /// Pages that are finished, or that had nothing to do.
    retouched: HashSet<usize>,
    retouch_error: Option<String>,
    generation: u64,
    current_file: Option<PathBuf>,
    total_pages: usize,
    current_page: usize,
    spread_mode: SpreadMode,
    /// In the scroll view: how far below the top of the current page the window starts, in
    /// points as drawn.
    scroll_offset: f32,
    /// Pages the scroll view drew last.
    scroll_shown: Vec<usize>,
    /// Height of the reading area at the last frame, for scrolling by keys.
    scroll_view_height: f32,
    /// The scroll view was turned on because the comic is a long strip, and goes off again for
    /// one that is not.
    scroll_from_comic: bool,
    /// The shape of this comic's pages has been looked at for being a long strip.
    scroll_checked: bool,
    /// Pages scrolled up into before they were loaded, with the height taken for them, so the
    /// view can be set right when they come.
    scroll_guesses: HashMap<usize, f32>,
    rtl_mode: bool,
    /// Right to left was turned on because the comic says it is read so, and goes off again for
    /// one that does not.
    rtl_from_comic: bool,
    show_hud: bool,
    show_about: bool,
    settings: AppSettings,
    show_settings: bool,
    settings_tab: Tab,
    /// What is typed into the field of the settings window.
    settings_search: String,
    /// Where that window is, while it is open.
    settings_place: Option<egui::Rect>,
    reading: crate::reading::Tracker,
    habits: crate::habits::Window,
    overview: crate::overview::Overview,
    library: Library,
    /// Asked for where no egui context is at hand.
    open_overview: bool,
    dragging_slider: bool,
    accordion: Accordion,
    /// Escape was pressed while dragging along the strip.
    scrub_cancelled: bool,
    ghost: ghost::Renderer,
    /// What the reader asked for; `glide` is on its way there.
    zoom: f32,
    pan: egui::Vec2,
    glide: comfort::Glide,
    /// What was on screen when the page was drawn last: comic, page, two pages, and turned.
    glide_on: Option<(u64, usize, bool, u8)>,
    /// The page is being dragged along.
    panning: bool,
    jumps: comfort::Jumps,
    /// Where the plain slider was taken hold of.
    slid_from: Option<comfort::Spot>,
    /// The page chosen with the wheel over the slider, and where the pointer was.
    wheeled: Option<(f32, egui::Pos2)>,
    wheeled_part: f32,
    rest: comfort::Rest,
    bar_height: f32,
    thumb_menu: comfort::ThumbMenu,
    /// Quarter turns of pages, until the program is closed.
    turned: HashMap<PathBuf, HashMap<usize, u8>>,
    fullscreen_fallback: bool,
    status_msg: Option<String>,
    textures: HashMap<usize, egui::TextureHandle>,
    /// Pages the bird's-eye view shows in full size.
    sharp_pages: Vec<usize>,
    /// Where the pages are drawn.
    page_area: egui::Vec2,
    /// Pages whose texture is the improved one.
    improved: HashSet<usize>,
    /// The comic being opened and the page to start at.
    opening: Option<(PathBuf, usize)>,
    /// The next comic in the folder and the page to start at.
    next_comic: Option<(PathBuf, usize)>,
    /// The reader tried to go on after the last page.
    past_the_end: bool,
    /// Chapters marked in the comic's own description.
    bookmarks: Vec<(usize, String)>,
    pins: pins::Pinboard,
    overview_window: crate::side::Window,
    pins_window: crate::side::Window,
    xray_window: crate::side::Window,
    /// The page to pin as soon as it is known what is on screen.
    pin_asked: Option<usize>,
    /// The pin just jumped to, framed on the page for a moment, and since when it shows.
    pin_shown: Option<(Vec<pins::Part>, Option<f64>)>,
    /// The page the reader left for a pin.
    left_for_pin: Option<usize>,
    /// The window title to set.
    new_title: Option<String>,
    page_errors: HashMap<usize, String>,
    resume_target: Option<(PathBuf, usize)>,

    analyzer: Analyzer,
    guided: bool,
    guided_place: guided::Place,
    /// Since when an overview of the timed pacing has been fully on screen.
    overview_since: Option<f64>,
    /// Guided view zoomed out to the whole page, keeping its place among the panels.
    whole_page: bool,
    pending_stop: Option<StopTarget>,
    view_from: NormRect,
    view_to: NormRect,
    view_anim_start: f64,
    wheel: crate::wheel::Wheel,
    spread_before_guided: Option<SpreadMode>,
    show_panel_map: bool,
    panels: HashMap<(usize, DetectorKind), Result<Vec<NormRect>, String>>,
    panels_requested: HashSet<(usize, DetectorKind)>,
    show_translation: bool,
    translations: HashMap<(usize, String), Result<PageTranslation, String>>,
    translations_requested: HashSet<(usize, String)>,
    /// The comic's balloons without their lettering, one per bubble of a translation.
    balloons: HashMap<(usize, String), Vec<Option<BlankBalloon>>>,
    /// Pages whose translation is stored and only has to be loaded.
    translated: HashSet<(usize, String)>,
    /// Pages being translated right now.
    translating: HashSet<(usize, String)>,
    /// Pages the reader asked to translate again.
    retranslate: std::collections::VecDeque<usize>,
    /// Page number in the "Translate page again" field.
    retranslate_page: usize,
    translate_whole: bool,
    history: crate::history::History,
    /// The page last written to disk, and when the reader moved on from it.
    saved_place: (usize, Option<f64>),
    downloads: HashMap<Downloadable, DownloadState>,
    model_list: crate::downloads::Manager,
    extract_mode: bool,
    /// The extraction in flight: request id, page, clicks, and the object it refines.
    extract_pending: Option<(
        u64,
        usize,
        Vec<crate::extract::Prompt>,
        Option<u64>,
        egui::Pos2,
    )>,
    extract_error: Option<String>,
    cutouts: crate::cutouts::Board,
    card_mode: bool,
    /// The card being cut: its page and where it was asked for.
    card_pending: Option<(usize, egui::Pos2)>,
    card_error: Option<String>,
    card_studio: cards::Studio,
    /// Clicks on panels choose them for a clip.
    clip_mode: bool,
    clip_picks: Vec<(usize, cards::Pick)>,
    clip_studio: crate::clips::Studio,
    #[cfg(feature = "online")]
    online: crate::online::Online,
    /// Speech balloons of the pages seen in card mode.
    balloon_boxes: HashMap<usize, Result<Vec<NormRect>, String>>,
    balloon_boxes_requested: HashSet<usize>,
    /// For bubble pop: the balloons of `balloon_boxes` cut out along their outline, where
    /// possible, with their exact place.
    cut_balloons: HashMap<usize, Vec<Option<(egui::TextureHandle, NormRect)>>>,
    cut_balloons_requested: HashSet<usize>,
    pops: pop::Pops,
    /// Series and number from the comic itself, where it has them.
    comic_title: Option<String>,
    color_filters: crate::colorfilter::Renderer,
    /// How far the comic was read, for the spoiler cover.
    progress: fog::Progress,
    /// Whether the spoiler cover was on in the last frame.
    cover_on: bool,
    fog: fog::Renderer,
    /// Where the cover was wiped off, for the panels found by the detector.
    scratches: HashMap<(usize, DetectorKind), fog::Scratches>,
    /// The pointer is wiping; where it was in the last frame.
    wiping: Option<egui::Pos2>,
    /// The bare paper around the panels of the pages near the reader, for a cover that fits
    /// their shape; `None` for pages without gutters to trust.
    paper: HashMap<usize, Option<fog::PaperMap>>,
    paper_requested: HashSet<usize>,
    /// The pages cut along their paper for the panels found, with the panels they were cut
    /// for.
    regions: HashMap<usize, (RegionsCut, fog::Regions, egui::TextureHandle)>,
    /// Depth of the pages around the reader and when it was found.
    depths: HashMap<(usize, DetectorKind), Result<(egui::TextureHandle, f64), String>>,
    /// The page whose depth is being measured.
    depth_pending: Option<(usize, DetectorKind)>,
    parallax: parallax::Renderer,
    sway: parallax::Sway,
    /// When the filter was last changed with the key; its name shows for a moment.
    color_filter_changed: Option<f64>,
    xray_mode: bool,
    /// Where an area selection for X-ray or a card started (screen position), while dragging.
    area_start: Option<egui::Pos2>,
    xray_popup: Option<XrayPopup>,
    xray_requests: u64,
    model_lists: HashMap<ModelSource, ModelList>,
    model_list_tx: Sender<ModelListReply>,
    model_list_rx: Receiver<ModelListReply>,
}

impl CbzApp {
    pub fn new(ctx: egui::Context, initial_file: Option<PathBuf>) -> Self {
        install_lettering_font(&ctx);
        let state = AppState::load();
        let resume_mode = state.settings.resume_mode;
        let cover_on = state.settings.cover_unread;
        let resume_target = state.last_file.map(|path| (path, state.last_page));

        let cleanup = &state.settings.cleanup;
        crate::trim::set(cleanup.crop, cleanup.straighten);
        let shelf = Shelf::new(ctx.clone());
        let analyzer = Analyzer::spawn(ctx);
        let (model_list_tx, model_list_rx) = channel();
        let mut app = Self {
            shelf,
            retoucher: None,
            retouch_job: Default::default(),
            retouched: HashSet::new(),
            retouch_error: None,
            generation: 0,
            current_file: None,
            total_pages: 0,
            current_page: 0,
            resume_target: None,
            spread_mode: SpreadMode::Single,
            scroll_offset: 0.0,
            scroll_shown: Vec::new(),
            scroll_view_height: 600.0,
            scroll_from_comic: false,
            scroll_checked: false,
            scroll_guesses: HashMap::new(),
            rtl_mode: false,
            rtl_from_comic: false,
            show_hud: true,
            settings: state.settings,
            show_settings: false,
            settings_tab: Tab::default(),
            settings_search: String::new(),
            settings_place: None,
            reading: crate::reading::Tracker::load(),
            habits: crate::habits::Window::default(),
            overview: crate::overview::Overview::default(),
            library: Library::default(),
            open_overview: false,
            dragging_slider: false,
            accordion: Accordion::default(),
            scrub_cancelled: false,
            ghost: ghost::Renderer::default(),
            show_about: false,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            glide: comfort::Glide::default(),
            glide_on: None,
            panning: false,
            jumps: comfort::Jumps::default(),
            slid_from: None,
            wheeled: None,
            wheeled_part: 0.0,
            rest: comfort::Rest::default(),
            bar_height: 30.0,
            thumb_menu: comfort::ThumbMenu::default(),
            turned: HashMap::new(),
            fullscreen_fallback: false,
            status_msg: None,
            textures: HashMap::new(),
            sharp_pages: Vec::new(),
            page_area: egui::Vec2::ZERO,
            improved: HashSet::new(),
            opening: None,
            next_comic: None,
            past_the_end: false,
            bookmarks: Vec::new(),
            pins: pins::Pinboard::default(),
            overview_window: crate::side::Window::new(
                "overview",
                "Paneltrail: all pages",
                [1100.0, 800.0],
            ),
            pins_window: crate::side::Window::new("pins", "Paneltrail: pinboard", [900.0, 700.0]),
            xray_window: crate::side::Window::new("xray", "Paneltrail: X-ray", [420.0, 520.0]),
            pin_asked: None,
            pin_shown: None,
            left_for_pin: None,
            new_title: None,
            page_errors: HashMap::new(),
            analyzer,
            guided: false,
            guided_place: guided::Place::Panel(0),
            overview_since: None,
            whole_page: false,
            pending_stop: None,
            view_from: NormRect::FULL,
            view_to: NormRect::FULL,
            view_anim_start: 0.0,
            wheel: crate::wheel::Wheel::default(),
            spread_before_guided: None,
            show_panel_map: false,
            panels: HashMap::new(),
            panels_requested: HashSet::new(),
            show_translation: false,
            translations: HashMap::new(),
            translations_requested: HashSet::new(),
            balloons: HashMap::new(),
            translated: HashSet::new(),
            translating: HashSet::new(),
            retranslate: std::collections::VecDeque::new(),
            retranslate_page: 1,
            translate_whole: false,
            history: state.history,
            saved_place: (0, None),
            downloads: HashMap::new(),
            model_list: crate::downloads::Manager::default(),
            extract_mode: false,
            extract_pending: None,
            extract_error: None,
            cutouts: crate::cutouts::Board::default(),
            card_mode: false,
            card_pending: None,
            card_error: None,
            card_studio: cards::Studio::default(),
            clip_mode: false,
            clip_picks: Vec::new(),
            clip_studio: Default::default(),
            #[cfg(feature = "online")]
            online: Default::default(),
            balloon_boxes: HashMap::new(),
            balloon_boxes_requested: HashSet::new(),
            cut_balloons: HashMap::new(),
            cut_balloons_requested: HashSet::new(),
            pops: pop::Pops::default(),
            comic_title: None,
            color_filters: crate::colorfilter::Renderer::default(),
            color_filter_changed: None,
            progress: fog::Progress::default(),
            cover_on,
            fog: fog::Renderer::default(),
            scratches: HashMap::new(),
            paper: HashMap::new(),
            paper_requested: HashSet::new(),
            regions: HashMap::new(),
            wiping: None,
            depths: HashMap::new(),
            depth_pending: None,
            parallax: parallax::Renderer::default(),
            sway: parallax::Sway::default(),
            xray_mode: false,
            area_start: None,
            xray_popup: None,
            xray_requests: 0,
            model_lists: HashMap::new(),
            model_list_tx,
            model_list_rx,
        };

        let read = &app.history.entries;
        identity::start(
            (read.iter().map(|e| &e.id))
                .chain(app.reading.finished())
                .cloned(),
            read.iter().map(|e| e.path.clone()).collect(),
        );

        if let Some(path) = initial_file {
            app.open_file(path);
        } else if let Some((path, page)) = resume_target {
            match resume_mode {
                ResumeMode::Auto => app.open_file_at(path, page),
                ResumeMode::Prompt => app.resume_target = Some((path, page)),
                ResumeMode::Off => {}
            }
        }
        app
    }

    fn open_file(&mut self, path: PathBuf) {
        identity::meet(&path);
        let page = self.history.page_of(&path);
        self.open_file_at(path, page);
    }

    fn open_file_at(&mut self, path: PathBuf, start_page: usize) {
        if self.current_file.is_some() {
            self.save_state();
        }
        identity::meet(&path);
        self.library.close();
        self.generation = self.generation.wrapping_add(1);
        // What is on screen now stays at hand for going back.
        let visible = self.visible_pages();
        let mut left = std::mem::take(&mut self.textures);
        left.retain(|page, _| visible.contains(page));
        let left = self.current_file.as_deref().map(|path| {
            let comic = path.into();
            let page = self.current_page;
            (PageId { comic, page }, left)
        });
        let (textures, known) = self.shelf.open(&path, left);
        self.textures = textures;
        self.retouched.clear();
        self.improved.clear();
        self.sharp_pages.clear();
        self.accordion = Accordion::default();
        self.next_comic = None;
        self.past_the_end = false;
        self.bookmarks.clear();
        self.pins.turn_to(&path);
        self.xray_popup = None;
        self.pin_asked = None;
        self.pin_shown = None;
        self.left_for_pin = None;
        self.jumps = comfort::Jumps::default();
        self.slid_from = None;
        self.wheeled = None;
        self.thumb_menu.close();
        self.page_errors.clear();
        self.overview.clear();
        self.current_file = None;
        self.total_pages = 0;
        self.current_page = 0;
        self.status_msg = Some(format!("Loading {}...", path.display()));
        self.panels.clear();
        self.panels_requested.clear();
        self.depths.clear();
        self.depth_pending = None;
        self.card_pending = None;
        self.card_error = None;
        self.clip_picks.clear();
        self.balloon_boxes.clear();
        self.balloon_boxes_requested.clear();
        self.cut_balloons.clear();
        self.cut_balloons_requested.clear();
        self.pops.clear();
        self.comic_title = None;
        self.progress = fog::Progress::new(self.history.reached_of(&path));
        self.scratches.clear();
        self.wiping = None;
        self.paper.clear();
        self.paper_requested.clear();
        self.regions.clear();
        self.translations.clear();
        self.translations_requested.clear();
        self.balloons.clear();
        self.translated.clear();
        self.translating.clear();
        self.retranslate.clear();
        self.translate_whole = false;
        self.guided_place = guided::Place::Panel(0);
        self.whole_page = false;
        self.pending_stop = Some(StopTarget::First);
        self.view_from = NormRect::FULL;
        self.view_to = NormRect::FULL;
        self.analyzer.open(self.generation, path.clone());
        self.opening = Some((path, start_page));
        if let Some(comic) = known {
            self.show_opened(comic);
        }
    }

    fn pick_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Comic Archives", &["cbz", "zip", "cb7", "7z", "cbr", "rar"])
            .pick_file()
        {
            self.open_file(path);
        }
    }

    fn step_size(&self) -> usize {
        match self.spread_mode {
            SpreadMode::Single | SpreadMode::Scroll => 1,
            SpreadMode::Double => 2,
        }
    }

    fn normalize_page(&self, page: usize) -> usize {
        if self.total_pages == 0 {
            return 0;
        }
        let clamped = page.min(self.total_pages - 1);
        match self.spread_mode {
            SpreadMode::Single | SpreadMode::Scroll => clamped,
            SpreadMode::Double => (clamped / 2) * 2,
        }
    }

    fn visible_pages(&self) -> Vec<usize> {
        if self.total_pages == 0 {
            return Vec::new();
        }
        if self.spread_mode == SpreadMode::Scroll && !self.guided {
            let mut pages = self.scroll_shown.clone();
            if !pages.contains(&self.current_page) {
                pages.insert(0, self.current_page);
            }
            return pages;
        }
        let mut pages = vec![self.current_page];
        if self.spread_mode == SpreadMode::Double && self.current_page + 1 < self.total_pages {
            pages.push(self.current_page + 1);
        }
        pages
    }

    fn toggle_spread_mode(&mut self) {
        self.spread_mode = match self.spread_mode {
            SpreadMode::Single => SpreadMode::Double,
            SpreadMode::Double => SpreadMode::Scroll,
            SpreadMode::Scroll => SpreadMode::Single,
        };
        // Chosen by the reader: it stays for the comics after this one too.
        self.scroll_from_comic = false;
        self.scroll_shown.clear();
        self.current_page = self.normalize_page(self.current_page);
        self.reset_view();
    }

    fn go_to_page(&mut self, page: usize) {
        if self.total_pages == 0 {
            return;
        }
        let target = self.normalize_page(page);
        self.past_the_end = false;
        if target != self.current_page {
            self.current_page = target;
            self.reset_view();
            self.guided_place = guided::Place::Panel(0);
            self.whole_page = false;
            self.pending_stop = Some(StopTarget::First);
            self.view_from = NormRect::FULL;
            self.view_to = NormRect::FULL;
        }
    }

    /// Goes to a page the reader picked, and remembers the way back.
    fn jump_to_page(&mut self, page: usize) {
        if self.total_pages > 0 && self.normalize_page(page) != self.current_page {
            self.jumps.leave(self.spot());
        }
        self.go_to_page(page);
    }

    /// Where the reader is.
    fn spot(&self) -> comfort::Spot {
        let panel = match self.guided_place {
            guided::Place::Panel(i) if self.guided && self.pending_stop.is_none() => Some(i),
            _ => None,
        };
        comfort::Spot {
            page: self.current_page,
            panel,
        }
    }

    fn jump_back(&mut self, onwards: bool) {
        let here = self.spot();
        let spot = if onwards {
            self.jumps.onwards(here)
        } else {
            self.jumps.back(here)
        };
        let Some(spot) = spot else { return };
        self.go_to_page(spot.page);
        if let Some(panel) = spot.panel.filter(|_| self.guided) {
            self.pending_stop = Some(StopTarget::Panel(panel));
        }
    }

    fn quarters(&self, page: usize) -> u8 {
        let comic = self.current_file.as_ref();
        let pages = comic.and_then(|comic| self.turned.get(comic));
        pages.and_then(|pages| pages.get(&page)).map_or(0, |q| *q)
    }

    /// Turns the page under the pointer, or else the current one.
    fn turn_page(&mut self, ctx: &egui::Context) {
        let Some(comic) = self.current_file.clone().filter(|_| self.total_pages > 0) else {
            return;
        };
        let mut page = self.current_page;
        let pages = self.visible_pages();
        if let (&[first, second], Some(at)) = (&pages[..], ctx.input(|i| i.pointer.hover_pos())) {
            let right = at.x > ctx.content_rect().center().x;
            page = if right != self.rtl_mode {
                second
            } else {
                first
            };
        }
        let quarters = self
            .turned
            .entry(comic)
            .or_default()
            .entry(page)
            .or_default();
        *quarters = (*quarters + 1) % 4;
        self.reset_view();
        if self.guided {
            self.guided_place = guided::Place::Panel(0);
            self.whole_page = false;
            self.pending_stop = Some(StopTarget::First);
            self.view_from = NormRect::FULL;
            self.view_to = NormRect::FULL;
        }
    }

    /// One frame of the way to the zoom and place asked for. Another page is there at once.
    fn glide(&mut self, ctx: &egui::Context) {
        let pages = self.visible_pages();
        let turns = pages
            .iter()
            .fold(0, |all, page| all * 4 + self.quarters(*page));
        let double = self.spread_mode == SpreadMode::Double;
        let on = Some((self.generation, self.current_page, double, turns));
        if self.glide_on != on || !self.settings.comfort.smooth {
            self.glide_on = on;
            self.glide.jump(self.zoom, self.pan);
            return;
        }
        let seconds = ctx.input(|i| i.stable_dt).min(0.05);
        if self.glide.step(self.zoom, self.pan, seconds) {
            ctx.request_repaint();
        }
    }

    fn next_page(&mut self) {
        let page = self.current_page;
        self.go_to_page(page.saturating_add(self.step_size()));
        self.past_the_end = self.total_pages > 0 && self.current_page == page;
    }

    fn prev_page(&mut self) {
        self.go_to_page(self.current_page.saturating_sub(self.step_size()));
    }

    fn can_navigate_sides(&self) -> (bool, bool) {
        let pacing = self.settings.guided_pacing;
        let stops = self
            .stops_for(self.current_page)
            .filter(|_| self.guided)
            .unwrap_or_default();
        let on_page = !stops.is_empty();
        let covered = !self.guided
            && self.covering()
            && self.progress.clone().step(&self.panels_on_screen()) == fog::Step::Uncovered;
        let can_prev = self.current_page > 0
            || (on_page && self.guided_place.previous(pacing, &stops).is_some());
        let can_next = covered
            || self.current_page + self.step_size() < self.total_pages
            || (on_page && self.guided_place.next(pacing, &stops).is_some());
        if self.rtl_mode {
            (can_next, can_prev)
        } else {
            (can_prev, can_next)
        }
    }

    fn navigate_left(&mut self, now: f64) {
        if self.rtl_mode {
            self.forward(now);
        } else {
            self.backward(now);
        }
    }

    fn navigate_right(&mut self, now: f64) {
        if self.rtl_mode {
            self.backward(now);
        } else {
            self.forward(now);
        }
    }

    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
        self.scroll_offset = 0.0;
    }

    /// The height a page takes in the scroll view at this width. A page not loaded yet is
    /// taken to be shaped like the nearest one that is.
    fn scroll_height(&self, page: usize, width: f32) -> f32 {
        let ratio = |p: usize| {
            self.textures.get(&p).map(|t| {
                let size = t.size_vec2();
                size.y / size.x.max(1.0)
            })
        };
        let guess = (1..8)
            .flat_map(|d| [page.checked_sub(d), Some(page + d)])
            .flatten()
            .find_map(ratio)
            .unwrap_or(1.45);
        width * ratio(page).unwrap_or(guess)
    }

    /// Turns the scroll view on once for a comic whose pages look like slices of one long
    /// strip: tall ones of different heights, or all much taller than wide.
    fn look_for_long_strip(&mut self) {
        if self.scroll_checked || self.spread_mode != SpreadMode::Single {
            return;
        }
        let page = self.current_page;
        let sizes: Vec<egui::Vec2> = (page..page + 3)
            .filter_map(|p| self.textures.get(&p).map(|t| t.size_vec2()))
            .collect();
        if sizes.len() < 3.min(self.total_pages.saturating_sub(page)) || sizes.is_empty() {
            return;
        }
        self.scroll_checked = true;
        // Pictures may be scaled to the window here, so their shapes are compared, not sizes.
        let ratios: Vec<f32> = sizes.iter().map(|s| s.y / s.x.max(1.0)).collect();
        let (low, high) = ratios
            .iter()
            .fold((f32::MAX, 0.0f32), |(l, h), r| (l.min(*r), h.max(*r)));
        let uneven = ratios.len() > 1 && high > low * 1.05 && high > 1.5;
        // Manga pages are about 1.4 times as tall as wide; webtoon slices are taller.
        let tall = low > 1.7;
        if uneven || tall {
            self.spread_mode = SpreadMode::Scroll;
            self.scroll_from_comic = true;
            self.scroll_offset = 0.0;
        }
    }

    /// Scrolls the strip by `by` points, moving on to other pages at their edges.
    fn scroll_by(&mut self, by: f32, width: f32) {
        self.scroll_offset += by;
        while self.scroll_offset < 0.0 && self.current_page > 0 {
            self.current_page -= 1;
            let height = self.scroll_height(self.current_page, width);
            if !self.textures.contains_key(&self.current_page) {
                self.scroll_guesses
                    .insert(self.current_page, height / width.max(1.0));
            }
            self.scroll_offset += height;
        }
        if self.scroll_offset < 0.0 {
            self.scroll_offset = 0.0;
        }
        loop {
            let height = self.scroll_height(self.current_page, width);
            if self.scroll_offset < height || self.current_page + 1 >= self.total_pages {
                break;
            }
            self.scroll_offset -= height;
            self.current_page += 1;
        }
        // The end of the strip stays at the bottom of the window at most, even when the
        // last pages together are shorter than the window.
        let wanted = self.scroll_offset + self.scroll_view_height;
        let mut rest = 0.0;
        for page in self.current_page..self.total_pages {
            rest += self.scroll_height(page, width);
            if rest >= wanted {
                return;
            }
        }
        self.scroll_offset = rest - self.scroll_view_height;
        while self.scroll_offset < 0.0 && self.current_page > 0 {
            self.current_page -= 1;
            self.scroll_offset += self.scroll_height(self.current_page, width);
        }
        self.scroll_offset = self.scroll_offset.max(0.0);
    }

    /// Width of the strip in the scroll view.
    fn scroll_width(&self, area: egui::Rect) -> f32 {
        area.width().min(SCROLL_WIDTH) * self.zoom
    }

    /// Moves the page so that what is drawn at `at` comes to the middle of `rect`, as far as
    /// the edges of the page allow.
    fn bring_to_middle(&mut self, at: egui::Pos2, rect: egui::Rect) {
        let off = (at - rect.center() - self.glide.pan()) / self.glide.zoom();
        self.pan = -off * self.zoom;
    }

    fn apply_zoom(&mut self, zoom_delta: f32) {
        let scaled = zoom_delta.powf(self.settings.zoom_sensitivity);
        if scaled < 1.0 && self.zoom <= MIN_ZOOM {
            // Even further away there are the other pages.
            self.open_overview = true;
            return;
        }
        self.zoom = (self.zoom * scaled).clamp(MIN_ZOOM, 5.0);
    }

    fn is_fullscreen(&self, ctx: &egui::Context) -> bool {
        ctx.input(|i| i.viewport().fullscreen)
            .unwrap_or(self.fullscreen_fallback)
    }

    fn set_fullscreen(&mut self, ctx: &egui::Context, fullscreen: bool) {
        self.fullscreen_fallback = fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(fullscreen));
    }

    fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        let next = !self.is_fullscreen(ctx);
        self.set_fullscreen(ctx, next);
    }

    // ---- Spoiler cover and depth -------------------------------------------------------

    /// The visible pages with their number of panels, as far as that is known.
    fn panels_on_screen(&self) -> Vec<(usize, Option<usize>)> {
        self.visible_pages()
            .into_iter()
            .map(|page| {
                let panels = if self.page_errors.contains_key(&page) {
                    Some(0)
                } else {
                    self.stops_for(page).map(|stops| stops.len())
                };
                (page, panels)
            })
            .collect()
    }

    /// Keeps track of what has been read, also while nothing is covered.
    fn watch_progress(&mut self) {
        if self.total_pages == 0 {
            return;
        }
        let page = self.current_page;
        if self.covering() && !self.cover_on {
            // Switched on just now: what comes next is to be hidden, even if it was opened
            // some time before.
            self.progress = fog::Progress::new(page);
            self.scratches.clear();
        }
        self.cover_on = self.covering();
        self.progress.visit(page, self.step_size());
        if !self.guided {
            // With the wiping, the first panel is a surprise as well.
            let free = !(self.covering() && self.settings.cover_scratch);
            self.progress.note(page, usize::from(free));
        } else if self.pending_stop.is_none() {
            match self.guided_place {
                guided::Place::Opening => {}
                guided::Place::Panel(i) => self.progress.note(page, i + 1),
                guided::Place::Closing => self.progress.note(page, usize::MAX),
            }
        }
    }

    /// Shows the next panel of the page faintly beside the one at `view`. Not the first one of
    /// the next page, which may be meant as a surprise.
    fn draw_ghost(
        &self,
        painter: &egui::Painter,
        canvas: egui::Rect,
        page_rect: egui::Rect,
        view: egui::Rect,
        now: f64,
    ) {
        if !self.settings.ghost_panel || self.covering() || self.whole_page {
            return;
        }
        let guided::Place::Panel(panel) = self.guided_place else {
            return;
        };
        let (Some(stops), Some(texture)) = (
            self.stops_for(self.current_page),
            self.textures.get(&self.current_page),
        ) else {
            return;
        };
        let Some(&next) = stops.get(panel + 1) else {
            return;
        };
        let Some(spot) = ghost::spot(view, page_rect, next, canvas, self.rtl_mode) else {
            return;
        };
        let since = now - self.view_anim_start - f64::from(guided::TRANSITION_SECONDS);
        let shown = (since / ghost::FADE_SECONDS).clamp(0.0, 1.0) as f32;
        if shown < 1.0 {
            painter.ctx().request_repaint();
        }
        self.ghost.apply(
            painter,
            spot,
            texture,
            self.settings.ghost_strength,
            guided::ease(shown),
        );
    }

    /// An arrow towards the next panel, where that is not the one beside or below.
    fn draw_next_arrow(
        &self,
        painter: &egui::Painter,
        canvas: egui::Rect,
        page_rect: egui::Rect,
        view: egui::Rect,
        now: f64,
    ) {
        if !self.settings.comfort.next_arrow || self.whole_page {
            return;
        }
        let (guided::Place::Panel(panel), Some(stops)) =
            (self.guided_place, self.stops_for(self.current_page))
        else {
            return;
        };
        if !comfort::is_unusual(&stops, panel, self.rtl_mode) {
            return;
        }
        let next = guided::core(&stops[panel + 1]).on_screen(page_rect);
        let since = now - self.view_anim_start - f64::from(guided::TRANSITION_SECONDS);
        let shown = (since / ghost::FADE_SECONDS).clamp(0.0, 1.0) as f32;
        if shown < 1.0 {
            painter.ctx().request_repaint();
        }
        comfort::draw_arrow(painter, canvas, view, next.center(), guided::ease(shown));
    }

    /// Whether the spoiler cover is at work. In the scroll view nothing comes into sight
    /// before you scroll to it, so there is nothing to hide there.
    fn covering(&self) -> bool {
        self.settings.cover_unread && !(self.spread_mode == SpreadMode::Scroll && !self.guided)
    }

    /// Covers the panels of a page that were not read yet.
    fn cover_unread(
        &self,
        painter: &egui::Painter,
        page: usize,
        page_rect: egui::Rect,
        light: Option<egui::Pos2>,
    ) {
        if !self.covering() {
            return;
        }
        let ctx = painter.ctx();
        let scratches = self.scratches.get(&(page, self.settings.detector));
        let seconds = if self.settings.cover_dissolve {
            fog::DISSOLVE_SECONDS
        } else {
            fog::FADE_SECONDS
        };
        let fade = |panel: usize, covered: bool| {
            let id = egui::Id::unique(("cover", self.generation, page, panel));
            ctx.animate_bool_with_time(id, covered, seconds)
        };
        let panels: Vec<(NormRect, f32)> = match self.stops_for(page) {
            Some(stops) => {
                let clear = self.progress.clear(page, stops.len());
                let wiped = |i: usize| scratches.is_some_and(|s| s.is_open(i));
                // Without their padding, so that no edge of a covered panel stays clear.
                let panels = stops.iter().map(guided::core).enumerate();
                let covered = |i: usize| i >= clear && !wiped(i);
                panels.map(|(i, r)| (r, fade(i, covered(i)))).collect()
            }
            // Until the panels are found, any of the page may be a spoiler.
            None if self.progress.clear(page, 1) == 0 || page >= self.progress.reached() => {
                for panel in 0..fog::MOST_PANELS {
                    fade(panel, true);
                }
                vec![(NormRect::FULL, 1.0)]
            }
            None => return,
        };
        let plain = self.quarters(page) == 0;
        let next = self
            .settings
            .cover_pulse
            .then(|| self.progress.next(&self.panels_on_screen()))
            .flatten()
            .filter(|(at, _)| *at == page && plain)
            .map(|(_, panel)| {
                // A slow pulse needs no more than a few frames a second.
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
                (panel, fog::pulse(ctx.input(|i| i.time)))
            });
        let paper = self
            .regions
            .get(&page)
            .filter(|_| self.settings.cover_fit_shape && plain)
            .map(|(.., texture)| texture.id());
        let look = fog::Look {
            style: self.settings.cover_style,
            dissolve: self.settings.cover_dissolve,
            next,
            light: light.filter(|_| plain),
            scratches: scratches
                .filter(|_| plain)
                .and_then(fog::Scratches::texture),
            paper,
            ..fog::Look::new(self.settings.cover, self.settings.cover_strength)
        };
        self.fog.apply(painter, page_rect, &panels, look);
    }

    /// Whether dragging over the pages wipes the cover off.
    fn can_wipe(&self) -> bool {
        self.covering()
            && self.settings.cover_scratch
            && !self.guided
            && !self.picking()
            && !self.overview.is_open()
            && self.total_pages > 0
            && self.visible_pages().into_iter().any(|page| {
                // The wiping does not know about turned pages.
                self.quarters(page) == 0
                    && self.stops_for(page).is_none_or(|stops| {
                        let scratches = self.scratches.get(&(page, self.settings.detector));
                        let open = |i: usize| scratches.is_some_and(|s| s.is_open(i));
                        (self.progress.clear(page, stops.len())..stops.len()).any(|i| !open(i))
                    })
            })
    }

    /// Wipes the cover off along the way of the pointer. A panel opens once most of it is clear.
    fn wipe(
        &mut self,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
    ) {
        let kind = self.settings.detector;
        // Two fingers zoom.
        let fingers = response.ctx.multi_touch().is_some();
        if let (Some(from), Some(to)) = (self.wiping, response.interact_pointer_pos())
            && !fingers
        {
            self.wiping = Some(to);
            for &(page, rect) in drawn {
                if !rect.expand(fog::FINGER).contains(to) && !rect.contains(from) {
                    continue;
                }
                let panels: Option<Vec<NormRect>> = self
                    .stops_for(page)
                    .map(|stops| stops.iter().map(guided::core).collect());
                let scratches = self
                    .scratches
                    .entry((page, kind))
                    .or_insert_with(|| fog::Scratches::new(rect.aspect_ratio()));
                let radius = fog::FINGER / rect.width().max(1.0);
                scratches.rub(to_page(from, rect), to_page(to, rect), radius);
                if let Some(panels) = panels {
                    scratches.open_wiped(&panels);
                }
                scratches.upload(&response.ctx, page);
            }
        } else if self.wiping.is_some() {
            self.wiping = None;
        }
        // Panels opened this way count as read once all before them are.
        for &(page, _) in drawn {
            let (Some(stops), Some(scratches)) =
                (self.stops_for(page), self.scratches.get(&(page, kind)))
            else {
                continue;
            };
            let mut clear = self.progress.clear(page, stops.len());
            while clear < stops.len() && scratches.is_open(clear) {
                clear += 1;
                self.progress.note(page, clear);
            }
        }
        if let Some(pointer) = response.hover_pos().or(self.wiping)
            && self.can_wipe()
            && drawn.iter().any(|(_, rect)| rect.contains(pointer))
        {
            let ring = egui::Stroke::new(1.5, egui::Color32::from_white_alpha(150));
            painter.circle_stroke(pointer, fog::FINGER, ring);
        }
    }

    /// Asks for the paper around the panels of the pages in view and the next one.
    fn request_paper(&mut self, wanted: &[usize]) {
        let near = self.current_page.saturating_sub(shelf::PAGES_BEHIND)
            ..=self.current_page + shelf::PAGES_AHEAD;
        self.paper.retain(|page, _| near.contains(page));
        self.paper_requested.retain(|page| near.contains(page));
        self.regions.retain(|page, _| near.contains(page));
        for &page in wanted {
            if self.paper_requested.insert(page) {
                self.analyzer.paper(self.generation, page);
            }
        }
    }

    /// Cuts the visible pages along their paper, for the panels found on them.
    fn cut_along_paper(&mut self, ctx: &egui::Context) {
        if !self.covering() || !self.settings.cover_fit_shape {
            return;
        }
        for page in self.visible_pages() {
            let (Some(Some(map)), Some(stops)) = (self.paper.get(&page), self.stops_for(page))
            else {
                continue;
            };
            let panels: Vec<NormRect> = stops.iter().map(guided::core).collect();
            let balloons =
                self.settings
                    .cover_bleed_guard
                    .then(|| match self.balloon_boxes.get(&page) {
                        Some(Ok(balloons)) => balloons.clone(),
                        _ => Vec::new(),
                    });
            let cut = RegionsCut { panels, balloons };
            if self.quarters(page) != 0
                || self.regions.get(&page).is_some_and(|(was, ..)| *was == cut)
            {
                continue;
            }
            let regions = map.regions(&cut.panels, cut.balloons.as_deref());
            let name = format!("regions_{page}");
            let texture = ctx.load_texture(name, regions.picture(), egui::TextureOptions::LINEAR);
            self.regions.insert(page, (cut, regions, texture));
        }
    }

    /// The panel at a point of a page, by its drawn shape where that is known; `None` on the
    /// paper between panels.
    fn panel_at(&self, page: usize, panels: &[NormRect], x: f32, y: f32) -> Option<usize> {
        let regions = self
            .regions
            .get(&page)
            .filter(|(cut, ..)| self.settings.cover_fit_shape && cut.panels == panels);
        match regions.map(|(_, regions, _)| regions.at(x, y)) {
            Some(fog::Region::Paper) => None,
            Some(fog::Region::Panel(panel)) => Some(panel),
            _ => fog::panel_at(panels, x, y),
        }
    }

    /// Where the flashlight shines: the pointer, while it is over a page whose cover it can
    /// lift.
    fn flashlight(&self, ctx: &egui::Context, over: egui::Rect) -> Option<egui::Pos2> {
        if !self.covering()
            || !self.settings.cover_flashlight
            || self.guided
            || self.picking()
            || self.overview.is_open()
            || self.dialog_open()
        {
            return None;
        }
        ctx.pointer_hover_pos().filter(|at| over.contains(*at))
    }

    /// With the flashlight, a click on a covered panel opens the whole panel. Whether it did.
    fn reveal_clicked(&mut self, response: &egui::Response, drawn: &[(usize, egui::Rect)]) -> bool {
        if !self.settings.cover_flashlight || !response.clicked() {
            return false;
        }
        let Some(at) = response.interact_pointer_pos() else {
            return false;
        };
        let Some(&(page, rect)) = drawn.iter().find(|(_, rect)| rect.contains(at)) else {
            return false;
        };
        let (x, y) = to_page(at, rect);
        let Some(stops) = self.stops_for(page) else {
            return false;
        };
        let panels: Vec<NormRect> = stops.iter().map(guided::core).collect();
        let Some(panel) = self.panel_at(page, &panels, x, y) else {
            return false;
        };
        let wiped = self
            .scratches
            .get(&(page, self.settings.detector))
            .is_some_and(|s| s.is_open(panel));
        if panel < self.progress.clear(page, panels.len()) || wiped {
            return false;
        }
        self.scratches
            .entry((page, self.settings.detector))
            .or_insert_with(|| fog::Scratches::new(rect.aspect_ratio()))
            .open(panel);
        // Counts as read once all before it are.
        let mut clear = self.progress.clear(page, panels.len());
        let scratches = &self.scratches[&(page, self.settings.detector)];
        while clear < panels.len() && scratches.is_open(clear) {
            clear += 1;
            self.progress.note(page, clear);
        }
        true
    }

    /// Asks for the depth of one page at a time: the visible ones, then the next.
    fn request_depth(&mut self, wanted: &[usize]) {
        let kind = self.settings.detector;
        let near = self.current_page.saturating_sub(shelf::PAGES_BEHIND)
            ..=self.current_page + shelf::PAGES_AHEAD;
        self.depths
            .retain(|(page, k), _| *k == kind && near.contains(page));
        if self.depth_pending.is_some() || !Downloadable::DepthModel.is_installed() {
            return;
        }
        for &page in wanted {
            if self.depths.contains_key(&(page, kind)) {
                continue;
            }
            let Some(found) = self.panels.get(&(page, kind)) else {
                return;
            };
            let panels = found.as_deref().unwrap_or_default();
            let panels = guided::stops(panels, self.rtl_mode);
            self.depth_pending = Some((page, kind));
            self.analyzer.depth(self.generation, page, kind, panels);
            return;
        }
    }

    /// Shifts the layers of a page that has just been drawn.
    fn shift_layers(&self, painter: &egui::Painter, page: usize, page_rect: egui::Rect, now: f64) {
        if !self.settings.depth_effect {
            return;
        }
        let key = (page, self.settings.detector);
        let Some(Ok((depth, since))) = self.depths.get(&key) else {
            return;
        };
        let started = ((now - since) / parallax::START_SECONDS).clamp(0.0, 1.0) as f32;
        if started < 1.0 {
            painter.ctx().request_repaint();
        }
        let strength = self.settings.depth_strength * guided::ease(started);
        self.parallax
            .apply(painter, page_rect, depth, &self.sway, strength);
    }

    fn draw_cover_settings(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(
            &mut self.settings.cover_unread,
            format!(
                "Hide panels until you step forward to them ({})",
                hotkeys::primary_label(Action::ToggleCover)
            ),
        );
        if self.spread_mode == SpreadMode::Scroll && !self.guided {
            ui.label("Off in the Scroll view: there you see nothing before you scroll to it.");
        }
        ui.label(
            egui::RichText::new(
                "The whole page stays in view. Space, a click, the wheel or the arrow uncovers the \
                 next panel, and then turns the page. Everything after the panel you are on is \
                 covered when you switch this on. Pages you read stay clear, and so does the \
                 bird's-eye view.",
            )
            .small()
            .weak(),
        );
        for cover in fog::Cover::ALL {
            ui.radio_value(&mut self.settings.cover, cover, cover.label())
                .on_hover_text(cover.description());
        }
        ui.add(percent_slider(&mut self.settings.cover_strength));
        ui.checkbox(&mut self.settings.cover_scratch, "Scratch to reveal")
            .on_hover_text(format!(
                "Wipe the cover off with a pen, a finger or the mouse. A click still uncovers the \
                 next panel. {CTRL} + drag moves the page. Not in the guided view."
            ));
        ui.horizontal(|ui| {
            ui.label("Look");
            egui::ComboBox::from_id_salt("cover_style")
                .selected_text(self.settings.cover_style.label())
                .show_ui(ui, |ui| {
                    for style in fog::Style::ALL {
                        ui.selectable_value(&mut self.settings.cover_style, style, style.label())
                            .on_hover_text(style.description());
                    }
                });
        })
        .response
        .on_hover_text(self.settings.cover_style.description());
        ui.checkbox(&mut self.settings.cover_dissolve, "Dissolve when uncovered")
            .on_hover_text("A panel clears up grain by grain in under a fifth of a second.");
        ui.checkbox(&mut self.settings.cover_pulse, "Glow around the next panel")
            .on_hover_text(
                "The edge of the panel that comes next pulses softly, so that the reading order \
                 is clear on unusual pages.",
            );
        ui.checkbox(
            &mut self.settings.cover_fit_shape,
            "Fit the cover to the panels' shape",
        )
        .on_hover_text(
            "Slanted and round panels are covered as they are drawn, and the paper between \
                 them stays clear. Only on pages with gutters of plain paper.",
        );
        ui.indent("bleed_guard", |ui| {
            ui.add_enabled(
                self.settings.cover_fit_shape,
                egui::Checkbox::new(
                    &mut self.settings.cover_bleed_guard,
                    "Keep what sticks out of the frame with its panel",
                ),
            )
            .on_hover_text(
                "Heads, hands and balloon tails that reach out of a panel over the paper are \
                 covered and uncovered with it. With the balloon finder from the translation \
                 settings, borderless balloons beside a panel are too.",
            );
        });
        ui.checkbox(
            &mut self.settings.cover_flashlight,
            "Flashlight under the pointer",
        )
        .on_hover_text(
            "The cover lifts in a soft circle around the pointer, to look around large pages. \
                 A click on a covered panel opens all of it. Not in the guided view.",
        );
        let passed = self.progress.reached();
        if self.total_pages > 0
            && ui
                .add_enabled(
                    passed > self.current_page,
                    egui::Button::new("Cover again from this page"),
                )
                .on_hover_text("Forget that the pages after this one were opened before")
                .clicked()
        {
            self.progress = fog::Progress::new(self.current_page);
            self.scratches.clear();
        }
        if let Some(error) = self.fog.error() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("The spoiler cover does not work on this computer: {error}"),
            );
        }
    }

    fn draw_depth_settings(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(
            &mut self.settings.depth_effect,
            format!(
                "Give the pictures depth ({})",
                hotkeys::primary_label(Action::ToggleDepth)
            ),
        );
        ui.label(
            egui::RichText::new(
                "Characters shift a little against the background as you move the mouse, inside each \
                 panel. With the mouse in the middle or outside the window the page is untouched. \
                 Depth Anything V2 Small finds out what is near, on this computer.",
            )
            .small()
            .weak(),
        );
        let item = Downloadable::DepthModel;
        if item.is_installed() {
            ui.label(egui::RichText::new("Depth Anything V2 Small downloaded.").small());
        } else {
            self.draw_download_button(ui, item);
        }
        ui.add(percent_slider(&mut self.settings.depth_strength));
        if self.settings.depth_effect && self.sway.has_tilt_sensor() {
            ui.label(egui::RichText::new("Also follows how you tilt this device.").small());
        }
        if let Some(error) = self.parallax.error() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("The depth effect does not work on this computer: {error}"),
            );
        }
    }

    // ---- Guided view -------------------------------------------------------------------

    fn toggle_guided(&mut self) {
        if self.guided {
            self.exit_guided();
        } else {
            self.enter_guided();
        }
    }

    fn enter_guided(&mut self) {
        if self.guided {
            return;
        }
        self.guided = true;
        if matches!(self.spread_mode, SpreadMode::Double | SpreadMode::Scroll) {
            self.spread_before_guided = Some(self.spread_mode);
            self.spread_mode = SpreadMode::Single;
        }
        self.guided_place = guided::Place::Panel(0);
        self.whole_page = false;
        self.pending_stop = Some(StopTarget::First);
        self.view_from = NormRect::FULL;
        self.view_to = NormRect::FULL;
        self.reset_view();
    }

    fn exit_guided(&mut self) {
        self.guided = false;
        if let Some(mode) = self.spread_before_guided.take() {
            self.spread_mode = mode;
            self.current_page = self.normalize_page(self.current_page);
        }
        self.reset_view();
    }

    /// Ordered guided stops for a page, or `None` while its panels are still being detected.
    /// A turned page is a single picture: its panels lie on their side.
    fn stops_for(&self, page: usize) -> Option<Vec<NormRect>> {
        if self.quarters(page) != 0 {
            return Some(vec![NormRect::FULL]);
        }
        let Ok(panels) = self.panels.get(&(page, self.settings.detector))? else {
            return Some(vec![NormRect::FULL]);
        };
        let stops = guided::stops(panels, self.rtl_mode);
        if !self.settings.guided_pacing.has_overview() || !self.settings.regroup_panels {
            return Some(stops);
        }
        // Needs the page's shape, so it has to be loaded.
        let size = self.textures.get(&page)?.size_vec2();
        Some(guided::regrouped(&stops, size.x / size.y.max(1.0)))
    }

    fn now(ctx: &egui::Context) -> f64 {
        ctx.input(|i| i.time)
    }

    fn animated_view(&self, now: f64) -> NormRect {
        let t = ((now - self.view_anim_start) as f32 / guided::TRANSITION_SECONDS).clamp(0.0, 1.0);
        self.view_from.lerp(&self.view_to, guided::ease(t))
    }

    fn is_animating(&self, now: f64) -> bool {
        (now - self.view_anim_start) < f64::from(guided::TRANSITION_SECONDS)
            && self.view_from != self.view_to
    }

    fn move_view_to(&mut self, target: NormRect, now: f64) {
        self.view_from = self.animated_view(now);
        self.view_to = target;
        self.view_anim_start = now;
        self.reset_view();
    }

    fn set_stop(&mut self, index: usize, now: f64) {
        self.set_place(guided::Place::Panel(index), now);
    }

    fn set_place(&mut self, place: guided::Place, now: f64) {
        let Some(stops) = self.stops_for(self.current_page) else {
            return;
        };
        self.guided_place = match place {
            guided::Place::Panel(i) => guided::Place::Panel(i.min(stops.len() - 1)),
            overview => overview,
        };
        self.whole_page = false;
        self.pending_stop = None;
        self.overview_since = None;
        self.move_view_to(self.guided_place.view(&stops), now);
    }

    /// Lands on the first or last stop of a page once its panels arrive.
    fn resolve_pending_stop(&mut self, now: f64) {
        let Some(target) = self.pending_stop else {
            return;
        };
        let Some(stops) = self.stops_for(self.current_page) else {
            return;
        };
        let pacing = self.settings.guided_pacing;
        let place = match target {
            StopTarget::At(area) => {
                let page = self.current_page;
                let area = self.part_on_page(&pins::Part { page, area });
                let fit = |i: &usize| pins::overlap(&guided::core(&stops[*i]), &area);
                let best = (0..stops.len()).max_by(|a, b| fit(a).total_cmp(&fit(b)));
                let best = best.unwrap_or(0);
                self.set_stop(best, now);
                if fit(&best) < 0.3 {
                    // What was pinned is not a panel.
                    self.show_whole_page(now);
                }
                return;
            }
            StopTarget::Panel(panel) => guided::Place::Panel(panel),
            StopTarget::First => guided::Place::first(pacing, &stops),
            StopTarget::Last => guided::Place::last(pacing, &stops),
        };
        self.set_place(place, now);
    }

    fn guided_next(&mut self, now: f64) {
        let next = self
            .stops_for(self.current_page)
            .filter(|_| self.pending_stop.is_none())
            .and_then(|stops| self.guided_place.next(self.settings.guided_pacing, &stops));
        if let Some(place) = next {
            self.set_place(place, now);
        } else if self.current_page + 1 < self.total_pages {
            self.go_to_page(self.current_page + 1);
        }
    }

    fn guided_prev(&mut self, now: f64) {
        let previous = self
            .stops_for(self.current_page)
            .filter(|_| self.pending_stop.is_none())
            .and_then(|stops| {
                self.guided_place
                    .previous(self.settings.guided_pacing, &stops)
            });
        if let Some(place) = previous {
            self.set_place(place, now);
        } else if self.current_page > 0 {
            self.go_to_page(self.current_page - 1);
            self.pending_stop = Some(StopTarget::Last);
        }
    }

    /// Moves on from an overview of the timed pacing once it has been seen for long enough.
    /// Looking closer, or doing something else with the page, keeps it there.
    fn pace_overview(&mut self, ctx: &egui::Context, now: f64) {
        let Some(seconds) = self.guided_place.seconds_shown(self.settings.guided_pacing) else {
            return;
        };
        let last_page = self.current_page + 1 >= self.total_pages;
        if self.pending_stop.is_some() || (last_page && self.guided_place == guided::Place::Closing)
        {
            return;
        }
        let busy = self.whole_page
            || self.is_animating(now)
            || self.zoom != 1.0
            || self.pan != egui::Vec2::ZERO
            || self.dialog_open()
            || self.picking()
            || (self.xray_popup.is_some() && !self.settings.windows.xray.own);
        if busy {
            self.overview_since = None;
            return;
        }
        let left = *self.overview_since.get_or_insert(now) + seconds - now;
        if left <= 0.0 {
            self.overview_since = None;
            self.guided_next(now);
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
    }

    /// Jumps to a stop picked on the panel map, entering the guided view if needed.
    fn pick_stop(&mut self, page: usize, index: usize, now: f64) {
        self.enter_guided();
        if page != self.current_page {
            self.jump_to_page(page);
        }
        self.set_stop(index, now);
    }

    /// Shows all of the current page. The guided view stays on: turning on from here
    /// continues with the panel after (or before) the last one read.
    fn show_whole_page(&mut self, now: f64) {
        if self.guided {
            self.pending_stop = None;
            self.whole_page = true;
            self.move_view_to(NormRect::FULL, now);
        } else {
            self.reset_view();
        }
    }

    // ---- Background analysis -----------------------------------------------------------

    fn request_analysis(&mut self) {
        if self.total_pages == 0 {
            return;
        }
        let visible = self.visible_pages();
        if self.guided
            || self.show_panel_map
            || self.covering()
            || self.settings.depth_effect
            || self.card_mode
            || self.clip_mode
        {
            let kind = self.settings.detector;
            let mut wanted = visible.clone();
            if let Some(&last) = visible.last()
                && last + 1 < self.total_pages
            {
                wanted.push(last + 1);
            }
            if self.settings.depth_effect {
                self.request_depth(&wanted);
            }
            if self.covering() && self.settings.cover_fit_shape {
                self.request_paper(&wanted);
                if self.settings.cover_bleed_guard && Downloadable::BalloonFinder.is_installed() {
                    for &page in &wanted {
                        if self.balloon_boxes_requested.insert(page) {
                            self.analyzer.balloons(self.generation, page);
                        }
                    }
                }
            }
            for page in wanted {
                if self.panels_requested.insert((page, kind)) {
                    self.analyzer.detect(
                        self.generation,
                        page,
                        kind,
                        self.settings.custom_model.clone(),
                    );
                }
            }
        }
        let pop = self.settings.bubble_pop;
        if (self.card_mode || pop) && Downloadable::BalloonFinder.is_installed() {
            let mut wanted = visible.clone();
            // The next page too, so that its balloons pop as soon as it is turned to.
            wanted.extend(
                visible
                    .last()
                    .map(|last| last + 1)
                    .filter(|next| pop && *next < self.total_pages),
            );
            for &page in &wanted {
                if self.balloon_boxes_requested.insert(page) {
                    self.analyzer.balloons(self.generation, page);
                }
            }
            if pop {
                self.request_cut_balloons(&wanted);
            }
        }
        if self.settings.translation.engine.is_free_web() {
            self.translate_whole = false;
        }
        if self.show_translation || self.translate_whole {
            self.request_translations(&visible);
        }
    }

    /// Has the balloons of `wanted` pages cut out, and forgets those of pages far away.
    fn request_cut_balloons(&mut self, wanted: &[usize]) {
        const KEPT_AROUND: usize = 3;
        let near = |page: &usize| page.abs_diff(self.current_page) <= KEPT_AROUND;
        self.cut_balloons.retain(|page, _| near(page));
        self.cut_balloons_requested.retain(near);
        for &page in wanted {
            if let Some(Ok(balloons)) = self.balloon_boxes.get(&page)
                && !balloons.is_empty()
                && self.cut_balloons_requested.insert(page)
            {
                self.analyzer
                    .cut_balloons(self.generation, page, balloons.clone());
            }
        }
    }

    /// Whether a place on a page lies under the spoiler cover.
    fn is_covered(&self, page: usize, place: &NormRect) -> bool {
        if !self.covering() {
            return false;
        }
        let Some(stops) = self.stops_for(page) else {
            return page >= self.progress.reached();
        };
        let panels: Vec<NormRect> = stops.iter().map(guided::core).collect();
        let (x, y) = place.center();
        let scratches = self.scratches.get(&(page, self.settings.detector));
        fog::panel_at(&panels, x, y).is_some_and(|panel| {
            panel >= self.progress.clear(page, panels.len())
                && !scratches.is_some_and(|s| s.is_open(panel))
        })
    }

    /// Whether a click on the page was about a balloon to enlarge.
    fn pop_clicked(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        if !self.settings.bubble_pop || self.picking() || !response.clicked() {
            return false;
        }
        let touch = ui.input(|i| {
            let touches = |e: &egui::Event| matches!(e, egui::Event::Touch { .. });
            i.any_touches() || i.events.iter().any(touches)
        });
        let pos = response.interact_pointer_pos();
        pos.is_some_and(|pos| self.pops.take_click(pos, touch, self.settings.pop_trigger))
    }

    /// Draws the speech balloon the reader points at enlarged over the page.
    fn draw_bubble_pop(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        now: f64,
    ) {
        if !self.settings.bubble_pop || self.picking() || self.dialog_open() {
            self.pops.clear();
            return;
        }
        if self.guided && self.is_animating(now) {
            self.pops.pause();
            return;
        }
        let canvas = response.rect;
        let mut targets = Vec::new();
        for &(page, page_rect) in drawn {
            let Some(Ok(balloons)) = self.balloon_boxes.get(&page) else {
                continue;
            };
            let cut = self.cut_balloons.get(&page);
            for (i, &found) in balloons.iter().enumerate() {
                let exact = cut.and_then(|c| c.get(i)?.as_ref());
                let area = exact.map_or(found, |(_, area)| *area);
                let mut so_far = targets.iter();
                if so_far.any(|t: &pop::Target| t.key.0 == page && t.area == area) {
                    continue; // Joined with one before it, and cut out together.
                }
                let (x, y) = area.center();
                // In the guided view only those of the panel being read.
                if (self.guided && !self.view_to.contains_point(x, y))
                    || self.is_covered(page, &area)
                {
                    continue;
                }
                let zoom = self.settings.pop_zoom;
                targets.extend(pop::Target::new((page, i), area, page_rect, zoom, canvas));
            }
        }
        if let Some(step) = self.pops.step(now) {
            self.step_to_balloon(ui.ctx(), step, &targets, drawn, canvas, now);
        }
        let pointer = response.hover_pos().filter(|_| !response.dragged());
        let trigger = self.settings.pop_trigger;
        let popped = self.pops.update(ui.ctx(), targets, pointer, trigger);
        let pages = drawn.iter().map(|&(_, r)| r).reduce(|a, b| a.union(b));
        for balloon in popped {
            let (page, i) = balloon.key;
            let Some(texture) = self.textures.get(&page) else {
                continue;
            };
            let cut = self.cut_balloons.get(&page);
            let cut = cut.and_then(|c| c.get(i)?.as_ref()).map(|(cut, _)| cut);
            pop::draw(painter, &balloon, cut, texture);
            if self.show_translation {
                let key = (page, self.settings.translation.fingerprint());
                self.write_translation(painter, &key, balloon.page, 6.0, Some(&balloon.area));
            }
            // The pages are filtered as a whole afterwards; this is for what sticks out.
            if let Some(pages) = pages {
                for part in around(balloon.rect, pages) {
                    self.filter_colors(painter, part);
                }
            }
        }
    }

    /// Goes on to the next balloon or the one before, over to another page (or panel) where
    /// this one has no more.
    fn step_to_balloon(
        &mut self,
        ctx: &egui::Context,
        step: pop::Step,
        targets: &[pop::Target],
        drawn: &[(usize, egui::Rect)],
        canvas: egui::Rect,
        now: f64,
    ) {
        ctx.request_repaint();
        let known = |(page, _): &(usize, egui::Rect)| self.balloon_boxes.contains_key(page);
        if drawn.is_empty() || !drawn.iter().all(known) {
            return; // They are still being looked for.
        }
        let mut pages: Vec<usize> = drawn.iter().map(|(page, _)| *page).collect();
        pages.sort_unstable();
        let mut in_order = Vec::new();
        for page in pages {
            let here: Vec<&pop::Target> = targets.iter().filter(|t| t.key.0 == page).collect();
            let areas: Vec<NormRect> = here.iter().map(|t| t.area).collect();
            let panels = self.panels.get(&(page, self.settings.detector));
            let panels = panels.and_then(|p| p.as_deref().ok()).unwrap_or_default();
            let order = pop::reading_order(&areas, panels, self.rtl_mode);
            in_order.extend(order.into_iter().map(|i| *here[i]));
        }
        match self.pops.take_step(&in_order) {
            Some(target) if !target.seen => self.bring_to_middle(target.from.center(), canvas),
            Some(_) => {}
            None if step.turned => {}
            None => {
                if step.back {
                    self.backward(now);
                } else {
                    self.forward(now);
                }
                self.pops.step_on(step.back, now);
            }
        }
    }

    /// Translates the visible pages first, then, one at a time, pages the reader asked for
    /// again and the ones coming up.
    fn request_translations(&mut self, visible: &[usize]) {
        /// A comic may have hundreds of pages; only those around the reader stay loaded.
        const KEPT_AROUND: usize = 2;
        /// Pages translated at once while the reader waits for one of them.
        const MOST_AT_ONCE: usize = 2;
        /// The same for offline engines, where pages the reader has left only wait their turn.
        const MOST_AT_ONCE_OFFLINE: usize = 6;

        translate::turns::show(self.generation, visible);
        let most_at_once = if self.settings.translation.engine.is_offline() {
            MOST_AT_ONCE_OFFLINE
        } else {
            MOST_AT_ONCE
        };

        let fingerprint = self.settings.translation.fingerprint();
        let key = |page: usize| (page, fingerprint.clone());
        let (Some(&first), Some(&last)) = (visible.first(), visible.last()) else {
            return;
        };
        let near = |key: &(usize, String)| {
            key.1 == fingerprint && key.0 + KEPT_AROUND >= first && key.0 <= last + KEPT_AROUND
        };
        self.translations
            .retain(|key, result| near(key) || (result.is_err() && key.1 == fingerprint));
        self.balloons.retain(|key, _| near(key));
        self.translations_requested.retain(|key| near(key));

        for page in first..=(last + 1).min(self.total_pages - 1) {
            if self.translated.contains(&key(page)) && self.translations_requested.insert(key(page))
            {
                self.analyzer
                    .load_translation(self.generation, page, fingerprint.clone());
            }
        }

        let settled = |app: &Self, page: usize| {
            let key = key(page);
            app.translated.contains(&key)
                || app.translating.contains(&key)
                || matches!(app.translations.get(&key), Some(Err(_)))
        };
        for &page in visible {
            if self.translating.len() < most_at_once && !settled(self, page) {
                // It may be waiting to be translated again; the stored text will not do then.
                let refresh = self.retranslate.contains(&page);
                self.retranslate.retain(|&waiting| waiting != page);
                self.start_translation(page, refresh);
            }
        }
        if !self.translating.is_empty() {
            return;
        }
        if let Some(page) = self.retranslate.pop_front() {
            self.start_translation(page, true);
        } else if !self.translating_ahead_paused() {
            let next = translate::ahead::next_page(
                last,
                self.total_pages,
                self.pages_ahead(),
                self.translate_whole,
                |page| settled(self, page),
            );
            if let Some(page) = next {
                self.start_translation(page, false);
            }
        }
    }

    fn start_translation(&mut self, page: usize, refresh: bool) {
        self.translating
            .insert((page, self.settings.translation.fingerprint()));
        self.analyzer.translate(
            self.generation,
            page,
            self.settings.translation.clone(),
            self.rtl_mode,
            refresh,
        );
    }

    /// Pages to translate in advance. The free web translators block heavy use, so with them
    /// only the next page is.
    fn pages_ahead(&self) -> usize {
        let most = if self.settings.translation.engine.is_free_web() {
            1
        } else {
            usize::MAX
        };
        self.settings.translate_ahead.min(most)
    }

    /// Several failed pages mean a wrong key, a missing model or a used-up quota: working
    /// through the rest of the comic would only repeat the error. The free web translators are
    /// left alone after the first one.
    fn translating_ahead_paused(&self) -> bool {
        let fingerprint = self.settings.translation.fingerprint();
        let enough = if self.settings.translation.engine.is_free_web() {
            1
        } else {
            3
        };
        self.translations
            .iter()
            .filter(|(key, result)| key.1 == fingerprint && result.is_err())
            .count()
            >= enough
    }

    /// Translates one page again, keeping all others.
    fn retry_translation(&mut self, page: usize) {
        let key = (page, self.settings.translation.fingerprint());
        if self.translating.contains(&key) || self.retranslate.contains(&page) {
            return;
        }
        self.translations.remove(&key);
        self.translations_requested.remove(&key);
        self.translated.remove(&key);
        if self.visible_pages().contains(&page) {
            self.start_translation(page, true);
        } else {
            self.retranslate.push_back(page);
        }
    }

    /// Lets pages that failed (e.g. for a missing key or model) be translated again.
    fn forget_failed_translations(&mut self) {
        self.translations.retain(|_, result| result.is_ok());
    }

    /// Pages of this comic translated with the current settings.
    fn translated_count(&self) -> usize {
        let fingerprint = self.settings.translation.fingerprint();
        self.translated
            .iter()
            .filter(|(page, f)| *page < self.total_pages && *f == fingerprint)
            .count()
    }

    fn fetch_models(&mut self, source: ModelSource, ctx: &egui::Context) {
        self.model_lists.insert(source, ModelList::Loading);
        let settings = self.settings.translation.clone();
        let tx = self.model_list_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send((source, translate::list_models(source, &settings)));
            ctx.request_repaint();
        });
    }

    fn redetect(&mut self, kind: DetectorKind) {
        self.panels.retain(|(_, k), _| *k != kind);
        self.panels_requested.retain(|(_, k)| *k != kind);
        self.depths.retain(|(_, k), _| *k != kind);
    }

    fn handle_analysis_events(&mut self, ctx: &egui::Context) {
        for (source, result) in self.model_list_rx.try_iter() {
            let list = match result {
                Ok(names) => ModelList::Ready(names),
                Err(message) => ModelList::Failed(message),
            };
            self.model_lists.insert(source, list);
        }
        self.cut_along_paper(ctx);
        for event in self.analyzer.poll_events() {
            match event {
                AnalysisEvent::Panels {
                    generation,
                    page,
                    kind,
                    result,
                } if generation == self.generation => {
                    self.panels.insert((page, kind), result);
                }
                AnalysisEvent::TranslationsKept { generation, pages }
                    if generation == self.generation =>
                {
                    self.translated.extend(pages);
                }
                AnalysisEvent::Translated {
                    generation,
                    page,
                    fingerprint,
                    result,
                } if generation == self.generation => {
                    let key = (page, fingerprint);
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
                AnalysisEvent::TranslationLoaded {
                    generation,
                    page,
                    fingerprint,
                    translation,
                    balloons,
                } if generation == self.generation => {
                    let key = (page, fingerprint);
                    // Asked to translate it again in the meantime: wait for the new one.
                    if self.translated.contains(&key) {
                        let blank = balloons
                            .into_iter()
                            .map(|balloon| balloon.map(|b| BlankBalloon::new(ctx, b)))
                            .collect();
                        self.balloons.insert(key.clone(), blank);
                        self.translations.insert(key, Ok(translation));
                    }
                }
                AnalysisEvent::Depth {
                    generation,
                    page,
                    kind,
                    result,
                } if generation == self.generation => {
                    self.depth_pending = None;
                    let now = Self::now(ctx);
                    let depth = result.map(|map| {
                        let name = format!("depth_{generation}_{page}");
                        let options = egui::TextureOptions::LINEAR;
                        (ctx.load_texture(name, map.image(), options), now)
                    });
                    self.depths.insert((page, kind), depth);
                }
                AnalysisEvent::Paper {
                    generation,
                    page,
                    map,
                } if generation == self.generation => {
                    self.paper.insert(page, map);
                }
                AnalysisEvent::Balloons {
                    generation,
                    page,
                    result,
                } if generation == self.generation => {
                    self.balloon_boxes.insert(page, result);
                }
                AnalysisEvent::BalloonsCut {
                    generation,
                    page,
                    cut,
                } if generation == self.generation => {
                    let textures = cut.into_iter().map(|cut| {
                        let (image, area) = cut?;
                        let size = [image.width() as usize, image.height() as usize];
                        let image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
                        let options = egui::TextureOptions::LINEAR;
                        Some((ctx.load_texture("cut_balloon", image, options), area))
                    });
                    self.cut_balloons.insert(page, textures.collect());
                }
                AnalysisEvent::Card {
                    generation,
                    page,
                    result,
                } if generation == self.generation => {
                    self.card_pending = None;
                    match result {
                        Ok(source) => {
                            let path = self.current_file.clone().unwrap_or_default();
                            let title = self.comic_title.as_deref();
                            let citation = cards::citation(title, &path, page);
                            self.card_studio.start(ctx, source, citation);
                        }
                        Err(message) => self.card_error = Some(message),
                    }
                }
                AnalysisEvent::Extracted { request, result } => {
                    if self
                        .extract_pending
                        .as_ref()
                        .is_some_and(|p| p.0 == request)
                        && let Some((_, page, prompts, replace, _)) = self.extract_pending.take()
                    {
                        match result {
                            Ok(cutout) => {
                                let path = self.current_file.clone().unwrap_or_default();
                                let title = self.comic_title.as_deref();
                                let citation = cards::citation(title, &path, page);
                                self.cutouts.put(page, prompts, cutout, replace, citation);
                            }
                            Err(message) => self.extract_error = Some(message),
                        }
                    }
                }
                AnalysisEvent::Xray { request, result } => {
                    if let Some(popup) = &mut self.xray_popup
                        && popup.request == request
                    {
                        popup.result = Some(result);
                    }
                }
                AnalysisEvent::DownloadProgress {
                    item,
                    received,
                    total,
                } => {
                    self.downloads
                        .insert(item, DownloadState::Running { received, total });
                }
                AnalysisEvent::Downloaded { item, result } => {
                    match result {
                        Ok(()) => {
                            self.downloads.remove(&item);
                        }
                        Err(message) => {
                            self.downloads.insert(item, DownloadState::Failed(message));
                        }
                    }
                    match item {
                        Downloadable::Detector(kind) => self.redetect(kind),
                        Downloadable::OfflineReader
                        | Downloadable::MangaReader
                        | Downloadable::Translator(_) => self.forget_failed_translations(),
                        Downloadable::Segmenter => self.extract_error = None,
                        Downloadable::DepthModel => self.depths.clear(),
                        Downloadable::SeriesNames => self.library.compare_again(),
                        // Noticed by `follow_cleanup`.
                        Downloadable::Upscaler | Downloadable::Colorizer => {}
                        Downloadable::BalloonFinder => self.balloon_boxes_requested.clear(),
                    }
                }
                _ => {}
            }
        }
    }

    /// Starts over with the pages if they are to look different.
    fn follow_cleanup(&mut self, ctx: &egui::Context) {
        let cleanup = &self.settings.cleanup;
        let reshaped = crate::trim::set(cleanup.crop, cleanup.straighten);
        let job = cleanup.job();
        if !reshaped && job == self.retouch_job {
            return;
        }
        self.retouch_job = job;
        self.retouch_error = None;
        self.retouched.clear();
        self.improved.clear();
        if let Some(retoucher) = &self.retoucher {
            retoucher.want(job, Vec::new());
        }
        self.textures.clear();
        self.page_errors.clear();
        self.shelf.renew(ctx);
        if reshaped {
            self.forget_places();
        }
    }

    /// Everything measured on the pages is out of date: they have another shape now.
    fn forget_places(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(path) = self.current_file.clone() {
            self.analyzer.open(self.generation, path);
        }
        self.overview.clear();
        self.xray_popup = None;
        self.panels.clear();
        self.panels_requested.clear();
        self.depths.clear();
        self.depth_pending = None;
        self.card_pending = None;
        self.clip_picks.clear();
        self.balloon_boxes.clear();
        self.balloon_boxes_requested.clear();
        self.cut_balloons.clear();
        self.cut_balloons_requested.clear();
        self.pops.clear();
        self.scratches.clear();
        self.wiping = None;
        self.paper.clear();
        self.paper_requested.clear();
        self.regions.clear();
        self.translations.clear();
        self.translations_requested.clear();
        self.balloons.clear();
        self.translated.clear();
        self.translating.clear();
        self.reset_view();
        self.pending_stop = Some(StopTarget::First);
    }

    /// Has the pages on screen and the next ones improved in the background.
    fn retouch_pages(&mut self, ctx: &egui::Context) {
        let Some(comic) = self.current_file.as_deref() else {
            return;
        };
        let comic: std::sync::Arc<std::path::Path> = comic.into();
        while let Some((id, job, result)) = self.retoucher.as_ref().and_then(|r| r.next()) {
            if id.comic != comic || job != self.retouch_job {
                continue;
            }
            // It was put away in the meantime, and is improved again when it is back.
            if !self.textures.contains_key(&id.page) {
                continue;
            }
            self.retouched.insert(id.page);
            match result {
                Ok(Some(image)) => {
                    self.improved.insert(id.page);
                    let texture = shelf::upload(ctx, &id, image);
                    self.textures.insert(id.page, texture);
                }
                Ok(None) => {}
                Err(message) => self.retouch_error = Some(message),
            }
        }
        self.retouched
            .retain(|page| self.textures.contains_key(page));
        self.improved.retain(|page| self.retouched.contains(page));
        if self.retouch_job.is_empty() {
            return;
        }
        let step = self.step_size();
        let pages = self.current_page..(self.current_page + 3 * step).min(self.total_pages);
        let pages: Vec<PageId> = pages
            .filter(|page| self.textures.contains_key(page) && !self.retouched.contains(page))
            .map(|page| PageId {
                comic: comic.clone(),
                page,
            })
            .collect();
        let retoucher = self
            .retoucher
            .get_or_insert_with(|| crate::retouch::Retoucher::spawn(ctx.clone()));
        retoucher.want(self.retouch_job, pages);
    }

    /// The room in which a page is drawn, so that it can be made in just that size.
    fn room_for(&self, page: usize, zoom: f32, pixels_per_point: f32) -> scale::Fit {
        // Parts of the page are enlarged there, each differently. Slices of a long strip are
        // seldom large, and are shown at the strip's width whatever their height.
        if self.guided || self.settings.bubble_pop || self.spread_mode == SpreadMode::Scroll {
            return None;
        }
        let mut area = self.page_area;
        if self.spread_mode == SpreadMode::Double && page + 1 - page % 2 < self.total_pages {
            area.x = (area.x - SPREAD_GAP) * 0.5;
        }
        if self.quarters(page) % 2 == 1 {
            area = area.yx();
        }
        scale::room(area, zoom, pixels_per_point)
    }

    /// Keeps the pages in graphics memory that can be needed next. See [`Shelf`].
    fn arrange_pages(&mut self, ctx: &egui::Context) {
        let density = ctx.pixels_per_point();
        let usual = self.room_for(self.current_page, 1.0, density);
        if let Some((path, page)) = &self.opening {
            self.shelf.want_first(path, *page, usual);
        } else if let Some(path) = &self.current_file {
            let place = Place {
                comic: path.as_path().into(),
                total: self.total_pages,
                page: self.current_page,
                // In the scroll view several pages are on screen at once, and a few below.
                step: if self.spread_mode == SpreadMode::Scroll && !self.guided {
                    self.scroll_shown.len().max(1)
                } else {
                    self.step_size()
                },
                sharp: if self.overview.is_open() || self.overview_window.is_open() {
                    self.sharp_pages.clone()
                } else {
                    Vec::new()
                },
                fits: self
                    .visible_pages()
                    .into_iter()
                    .map(|page| (page, self.room_for(page, self.zoom, density)))
                    .collect(),
                usual,
                improved: self.improved.clone(),
            };
            let next = self.next_comic.as_ref().map(|(_, page)| *page);
            self.shelf.arrange(
                ctx,
                Self::now(ctx),
                &place,
                next,
                &mut self.textures,
                &mut self.page_errors,
            );
        } else if let Some((path, page)) = &self.resume_target {
            self.shelf.want_first(path, *page, usual);
        }
    }

    fn handle_worker_events(&mut self, ctx: &egui::Context) {
        let open = match &self.opening {
            Some((path, _)) => Some(path.clone()),
            None => self.current_file.clone(),
        };
        let visible = self.visible_pages();
        let sharp = self.sharp_pages.clone();
        let first = self.opening.as_ref().map(|(_, page)| *page);
        let events = self.shelf.poll(ctx, open.as_deref(), |id| {
            open.as_deref() == Some(&*id.comic)
                && (first == Some(id.page)
                    || visible.contains(&id.page)
                    || sharp.contains(&id.page))
        });
        for event in events {
            match event {
                Event::Opened(path, comic) => {
                    if self.opening.as_ref().is_some_and(|(p, _)| **p == *path) {
                        self.show_opened(comic);
                    }
                }
                Event::OpenError(path, message) => {
                    if self.opening.as_ref().is_some_and(|(p, _)| **p == *path) {
                        self.opening = None;
                        self.status_msg = Some(message);
                    }
                }
                Event::Page(id, Ok(image)) => {
                    self.page_errors.remove(&id.page);
                    if self.improved.contains(&id.page) {
                        continue;
                    }
                    if !self.textures.contains_key(&id.page) {
                        self.retouched.remove(&id.page);
                    }
                    let texture = shelf::upload(ctx, &id, image);
                    self.textures.insert(id.page, texture);
                }
                Event::Page(id, Err(message)) => {
                    self.page_errors.insert(id.page, message);
                }
                Event::Following(..) => {}
            }
        }
        if let Some(title) = self.new_title.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                "{title} — Paneltrail"
            )));
        }
        if self.next_comic.is_none()
            && let Some(path) = &self.current_file
            && let Some(next) = self.shelf.following(path)
        {
            self.next_comic = Some((next.to_owned(), self.history.start_of(next)));
        }
    }

    /// The archive of the comic in `opening` is open.
    fn show_opened(&mut self, comic: Opened) {
        let Some((path, page)) = self.opening.take() else {
            return;
        };
        crate::translate::offline::forget_comic_language();
        self.comic_title = comic.info.as_ref().and_then(|info| info.header_label());
        let right_to_left = comic.info.as_ref().is_some_and(|info| info.right_to_left);
        if right_to_left && !self.rtl_mode {
            self.rtl_mode = true;
            self.rtl_from_comic = true;
        } else if !right_to_left && self.rtl_from_comic {
            self.rtl_mode = false;
            self.rtl_from_comic = false;
        }
        let long_strip = comic.info.as_ref().is_some_and(|info| info.long_strip);
        self.scroll_checked = long_strip;
        if long_strip && self.spread_mode != SpreadMode::Scroll {
            self.spread_mode = SpreadMode::Scroll;
            self.scroll_from_comic = true;
        } else if !long_strip && self.scroll_from_comic {
            self.spread_mode = SpreadMode::Single;
            self.scroll_from_comic = false;
        }
        self.scroll_shown.clear();
        self.scroll_guesses.clear();
        self.bookmarks = comic.info.map_or_else(Vec::new, |info| info.bookmarks);
        self.bookmarks.retain(|(page, _)| *page < comic.total_pages);
        self.new_title = self
            .comic_title
            .clone()
            .or_else(|| Some(path.file_name()?.to_string_lossy().into_owned()));
        self.current_file = Some(path);
        self.resume_target = None;
        self.total_pages = comic.total_pages;
        self.current_page = self.normalize_page(page);
        self.status_msg = None;
        self.save_state();
    }

    fn open_next_comic(&mut self) {
        if let Some((path, page)) = self.next_comic.clone() {
            self.open_file_at(path, page);
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        // Drag-and-drop a CBZ anywhere onto the window.
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(path) = dropped
            .into_iter()
            .map(|f| f.path().to_path_buf())
            .find(|p| is_supported_archive(p))
        {
            self.open_file(path);
        }

        if self.pins.typing() {
            // Keys are letters of a note.
            return;
        }
        let actions = hotkeys::poll_actions(ctx, self.rtl_mode);

        // If a dialog is open, let Esc close them and pause page hotkeys.
        if self.dialog_open() {
            if actions.contains(&Action::Escape) || actions.contains(&Action::TogglePinboard) {
                self.pins.close();
            }
            if actions.contains(&Action::Escape) || actions.contains(&Action::ToggleReading) {
                self.habits.open = false;
                self.pins.close();
            }
            if actions.contains(&Action::Escape) {
                self.show_about = false;
                self.show_settings = false;
                #[cfg(feature = "online")]
                {
                    self.online.open = false;
                }
            }
            if actions.contains(&Action::ToggleAbout) {
                self.show_about = !self.show_about;
                self.show_settings = false;
                self.habits.open = false;
                self.pins.close();
            }
            if actions.contains(&Action::ToggleSettings) {
                self.show_settings = !self.show_settings;
                self.show_about = false;
                self.habits.open = false;
                self.pins.close();
            }
            return;
        }
        if self.show_settings {
            if actions.contains(&Action::ToggleSettings) {
                self.show_settings = false;
                return;
            }
            if actions.contains(&Action::Escape) {
                if self.settings_search.is_empty() {
                    self.show_settings = false;
                } else {
                    self.settings_search.clear();
                }
                return;
            }
            if ctx.memory(|m| m.focused().is_some()) {
                // Keys are letters of a field, or move a slider.
                return;
            }
        }

        if self.library.is_open() {
            // Letters go to its filter; it looks after the other keys itself.
            for action in actions {
                match action {
                    Action::Open => self.pick_file(),
                    Action::ToggleSettings => self.show_settings = true,
                    Action::ToggleAbout => {
                        self.show_settings = false;
                        self.show_about = true;
                    }
                    Action::ToggleFullscreen if ctx.input(|i| i.key_pressed(egui::Key::F11)) => {
                        self.toggle_fullscreen(ctx);
                    }
                    _ => {}
                }
            }
            return;
        }

        if self.overview.is_open() {
            self.handle_overview_keys(ctx, &actions);
        } else if self.settings.bubble_pop
            && self.total_pages > 0
            && !self.picking()
            && !self.show_settings
            && ctx.memory(|m| m.focused().is_none())
        {
            let tab = |mods| ctx.input_mut(|i| i.consume_key(mods, egui::Key::Tab));
            let back = tab(egui::Modifiers::SHIFT);
            if back || tab(egui::Modifiers::NONE) {
                // Or else it would go to the buttons of the toolbar too.
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                self.pops.ask_step(back, Self::now(ctx));
            }
        }
        let in_overview = self.overview.is_open();
        let now = Self::now(ctx);
        for action in actions {
            // The rest is about the page being read.
            if in_overview
                && !matches!(
                    action,
                    Action::Open
                        | Action::ToggleRtl
                        | Action::ToggleHud
                        | Action::ToggleFullscreen
                        | Action::ToggleSettings
                        | Action::ToggleAbout
                        | Action::ToggleReading
                        | Action::TogglePinboard
                        | Action::ToggleLibrary
                        | Action::NextColorFilter
                )
            {
                continue;
            }
            match action {
                Action::Open => self.pick_file(),
                Action::NextPage => self.forward(now),
                Action::PrevPage => self.backward(now),
                Action::FirstPage => self.jump_to_page(0),
                Action::LastPage if self.total_pages > 0 => self.jump_to_page(self.total_pages - 1),
                Action::LastPage => {}
                Action::ToggleSpread if self.guided => {}
                Action::ToggleSpread => self.toggle_spread_mode(),
                Action::ToggleGuided => self.toggle_guided(),
                Action::TogglePanelMap => self.show_panel_map = !self.show_panel_map,
                Action::ToggleTranslation => self.show_translation = !self.show_translation,
                Action::ToggleXray => self.toggle_xray(),
                Action::ToggleExtract => self.toggle_extract(),
                Action::ToggleCard => self.toggle_card(),
                Action::ToggleClip => self.toggle_clip(),
                Action::NextColorFilter => {
                    self.settings.color_filter = self.settings.color_filter.next();
                    self.color_filter_changed = Some(now);
                }
                Action::ToggleCover => {
                    self.settings.cover_unread = !self.settings.cover_unread;
                }
                Action::ToggleBubblePop => {
                    self.settings.bubble_pop = !self.settings.bubble_pop;
                }
                Action::ToggleDepth => {
                    self.settings.depth_effect = !self.settings.depth_effect;
                }
                Action::ToggleRtl => {
                    self.rtl_mode = !self.rtl_mode;
                    self.rtl_from_comic = false;
                }
                Action::ToggleHud => self.toggle_hud(),
                Action::ToggleFullscreen => self.toggle_fullscreen(ctx),
                Action::ToggleSettings => {
                    self.show_settings = true;
                    self.show_about = false;
                }
                Action::ToggleAbout => {
                    self.show_settings = false;
                    self.show_about = true;
                }
                Action::ToggleReading => self.open_habits(),
                Action::ToggleOverview => self.toggle_overview(),
                Action::Pin => self.ask_for_pin(),
                Action::TogglePinboard => self.open_pinboard(),
                Action::ToggleLibrary => self.open_library(ctx),
                Action::NextComic => self.open_next_comic(),
                Action::TurnPage => self.turn_page(ctx),
                Action::JumpBack => self.jump_back(false),
                Action::JumpOnwards => self.jump_back(true),
                Action::Escape => {
                    if self.dragging_slider {
                        self.scrub_cancelled = true;
                    } else if self.pins.close_popup() {
                        // Only the question for a note goes away.
                    } else if self.thumb_menu.close() {
                        // Only the menu goes away.
                    } else if self.pops.close() {
                        // Only the balloon goes back.
                    } else if self.past_the_end {
                        self.past_the_end = false;
                    } else if self.xray_popup.is_some() && !self.settings.windows.xray.own {
                        self.xray_popup = None;
                    } else if self.card_mode {
                        self.card_mode = false;
                    } else if self.clip_mode {
                        self.clip_mode = false;
                    } else if self.extract_mode {
                        self.extract_mode = false;
                    } else if self.xray_mode {
                        self.xray_mode = false;
                    } else if self.is_fullscreen(ctx) {
                        self.set_fullscreen(ctx, false);
                    } else if let Some(id) = ctx.memory(|m| m.focused()) {
                        ctx.memory_mut(|m| m.surrender_focus(id));
                    } else if self.guided {
                        self.exit_guided();
                    } else {
                        self.reset_view();
                    }
                }
            }
        }

        let zoom_delta = ctx.input(|i| i.zoom_delta());
        if !in_overview && (zoom_delta - 1.0).abs() > f32::EPSILON {
            self.apply_zoom(zoom_delta);
        }
    }

    fn open_library(&mut self, ctx: &egui::Context) {
        self.pins.close_popup();
        self.library.enter(
            ctx,
            &self.settings.library.folders,
            self.current_file.as_deref(),
            &self.history,
        );
    }

    /// Adds folders to the library or takes one out, if that is asked for. A library that is
    /// open shows the change at once.
    fn change_library_folders(&mut self, ctx: &egui::Context, outcome: &library::Outcome) {
        let library = &mut self.settings.library;
        if let Some(folder) = &outcome.remove_folder {
            library.folders.retain(|known| known != folder);
            self.library.note = None;
        } else if outcome.add_folders {
            let mut window = rfd::FileDialog::new();
            if let Some(folder) = library.folders.last() {
                window = window.set_directory(folder);
            }
            let Some(folders) = window.pick_folders() else {
                return;
            };
            let folders = folders.into_iter();
            let notes: Vec<String> = folders.filter_map(|f| library.add_folder(f)).collect();
            self.library.note = (!notes.is_empty()).then(|| notes.join("\n"));
        } else {
            return;
        }
        self.save_state();
        if self.library.is_open() {
            self.open_library(ctx);
        }
    }

    fn draw_library(&mut self, ui: &mut egui::Ui) {
        let active = !self.dialog_open() && !self.show_settings;
        // Pages from inside a comic would be spoilers.
        let leaf = !self.covering();
        let row = self.settings.comfort.reading_row;
        let outcome = self.library.show(
            ui,
            &mut self.settings.library,
            &self.history,
            active,
            leaf,
            row,
        );
        if let Some(area) = outcome.area {
            self.filter_colors(&ui.painter_at(area), area);
        }
        self.change_library_folders(ui.ctx(), &outcome);
        #[cfg(feature = "online")]
        if outcome.online {
            self.online.open = true;
        }
        if let Some(path) = outcome.open {
            if self.current_file.as_ref() == Some(&path) {
                self.library.close();
            } else {
                identity::meet(&path);
                let page = self.history.start_of(&path);
                self.open_file_at(path, page);
            }
        } else if outcome.close {
            self.library.close();
            self.save_state();
        } else if let Some(path) = outcome.pointed {
            self.shelf.point_at(&path, self.history.start_of(&path));
        }
    }

    fn draw_canvas(&mut self, ui: &mut egui::Ui) {
        self.page_area = ui.max_rect().size();
        if self.library.is_open() {
            self.draw_library(ui);
            return;
        }
        if self.total_pages == 0 {
            self.open_overview = false;
            let rect = ui.max_rect();
            ui.vertical_centered(|ui| {
                ui.add_space((rect.height() * 0.42).max(20.0));
                let msg = self.status_msg.clone().unwrap_or_else(|| {
                    format!(
                        "Drop a comic archive (.cbz, .cbr, .cb7) here or press {CTRL}+O to open"
                    )
                });
                ui.label(
                    egui::RichText::new(msg)
                        .size(18.0)
                        .color(egui::Color32::LIGHT_GRAY),
                );

                if self.status_msg.is_none()
                    && self.settings.resume_mode != ResumeMode::Off
                    && let Some((path, page)) = self.resume_target.clone()
                {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("last comic");

                    ui.add_space(16.0);
                    let btn = egui::Button::new(
                        egui::RichText::new(format!(
                            "Continue reading: {name} (Page {})",
                            page + 1
                        ))
                        .size(15.0),
                    )
                    .min_size(egui::vec2(0.0, 34.0));

                    if ui
                        .add(btn)
                        .on_hover_text(path.display().to_string())
                        .clicked()
                    {
                        self.open_file_at(path, page);
                    }
                }
                ui.add_space(12.0);
                let library = format!(
                    "Library ({})",
                    hotkeys::primary_label(Action::ToggleLibrary)
                );
                if ui
                    .button(library)
                    .on_hover_text("Covers of all comics in your folders")
                    .clicked()
                {
                    self.open_library(ui.ctx());
                }
                #[cfg(feature = "online")]
                if ui
                    .button("Online...")
                    .on_hover_text("Find manga through Aidoku sources and save chapters to read")
                    .clicked()
                {
                    self.online.open = true;
                }
                if !self.history.entries.is_empty() {
                    ui.add_space(20.0);
                    ui.label(egui::RichText::new("Recently read").color(egui::Color32::GRAY));
                    // As wide as the longest name, so the list as a whole is centred.
                    let width_id = egui::Id::unique("recent_list_width");
                    let width = ui.data(|d| d.get_temp(width_id)).unwrap_or(400.0_f32);
                    let size = egui::vec2(width.min(rect.width()), 0.0);
                    let list = ui.allocate_ui_with_layout(
                        size,
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            self.draw_history(ui, 8);
                            ui.min_rect().width()
                        },
                    );
                    if (list.inner - width).abs() > 1.0 {
                        ui.data_mut(|d| d.insert_temp(width_id, list.inner));
                        ui.ctx().request_repaint();
                    }
                }
            });
            return;
        }

        if std::mem::take(&mut self.open_overview) {
            self.enter_overview(ui.ctx());
        }
        if self.overview.is_open() {
            self.draw_overview(ui);
            return;
        }

        // If any visible page failed to decode, display the error with a Retry button.
        let failed: Vec<usize> = self
            .visible_pages()
            .into_iter()
            .filter(|idx| self.page_errors.contains_key(idx))
            .collect();

        if !failed.is_empty() {
            let rect = ui.max_rect();
            ui.vertical_centered(|ui| {
                ui.add_space((rect.height() * 0.42).max(20.0));
                for &idx in &failed {
                    if let Some(err) = self.page_errors.get(&idx) {
                        ui.colored_label(
                            egui::Color32::LIGHT_RED,
                            format!("Page {}: {err}", idx + 1),
                        );
                    }
                }
                ui.add_space(8.0);
                if ui.button("Retry").clicked() {
                    for &idx in &failed {
                        self.page_errors.remove(&idx);
                    }
                }
            });
            self.handle_wheel(ui, rect, rect);
            self.draw_nav_arrows(ui, rect, !self.dialog_open());
            return;
        }

        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), egui::Sense::CLICK | egui::Sense::DRAG);

        if (response.clicked() || response.drag_started())
            && let Some(id) = ui.ctx().memory(|m| m.focused())
        {
            ui.ctx().memory_mut(|m| m.surrender_focus(id));
        }

        let ctrl_held = ui.input(|i| i.modifiers.command);
        // A finger resting on the page opens the menu around it, instead of going back.
        let thumb = self.settings.comfort.thumb_menu && !self.picking();
        if thumb
            && response.long_touched()
            && let Some(at) = response.interact_pointer_pos()
        {
            self.thumb_menu.open(at, Self::now(ui.ctx()));
        }
        let back_clicked = if thumb {
            response.clicked_by(egui::PointerButton::Secondary)
        } else {
            response.secondary_clicked()
        };
        let can_pan = match self.settings.pan_mode {
            _ if self.thumb_menu.is_open() => false,
            // In X-ray and card mode a plain drag selects an area, so panning needs Ctrl.
            _ if self.xray_mode || self.card_mode || self.clip_mode => ctrl_held,
            _ if self.wiping.is_some() => false,
            _ if self.can_wipe() => ctrl_held,
            PanMode::CtrlDrag => ctrl_held,
            PanMode::Drag => true,
        };
        if response.drag_started() && !can_pan && !self.thumb_menu.is_open() && self.can_wipe() {
            // From where it was pressed, not from where that became a drag.
            self.wiping = ui.input(|i| i.pointer.press_origin());
        }
        if response.dragged() && can_pan {
            if !self.panning {
                // Takes hold of a page that is still moving.
                self.pan = self.glide.pan();
            }
            self.panning = true;
            self.pan += response.drag_delta();
            self.glide.carry(response.drag_delta());
        }
        if self.settings.comfort.middle_zoom
            && response.clicked_by(egui::PointerButton::Middle)
            && !self.thumb_menu.is_open()
            && let Some(at) = response.interact_pointer_pos()
        {
            if self.zoom > 1.01 {
                self.reset_view();
            } else {
                self.zoom = MIDDLE_ZOOM;
                self.bring_to_middle(at, rect);
            }
        }
        self.glide(ui.ctx());
        let (zoom, pan) = (self.glide.zoom(), self.glide.pan());

        let painter = ui.painter_at(rect);
        let now = Self::now(ui.ctx());
        // The same for turned pages, which nothing but the cover can be drawn on.
        let mut drawn_turned: Vec<(usize, egui::Rect)> = Vec::new();
        // (page index, where the whole page is drawn on screen)
        let mut drawn: Vec<(usize, egui::Rect)> = Vec::new();
        if self.settings.depth_effect {
            // Clicks that cut something out have to hit what they point at.
            let hold = self.picking() || self.dialog_open();
            self.sway.follow(ui.ctx(), rect, hold);
        }

        let pop_clicked = self.pop_clicked(ui, &response);
        if self.guided {
            self.resolve_pending_stop(now);
            self.watch_progress();
            if let Some(tex) = self.textures.get(&self.current_page) {
                let view = self.animated_view(now);
                let quarters = self.quarters(self.current_page);
                let size = comfort::turned_size(tex.size_vec2(), quarters);
                let fitted = guided::page_rect_for_view(view, size, rect);
                let page_rect = egui::Rect::from_center_size(
                    rect.center() + (fitted.center() - rect.center()) * zoom + pan,
                    fitted.size() * zoom,
                );
                comfort::draw_page(&painter, tex, page_rect, quarters);
                let plain = quarters == 0;
                if self.show_translation && plain {
                    // Before the dimming, so balloons of other panels fade with them.
                    self.draw_translation_overlay(ui, &painter, &[(self.current_page, page_rect)]);
                }
                if plain {
                    self.shift_layers(&painter, self.current_page, page_rect, now);
                }
                self.cover_unread(&painter, self.current_page, page_rect, None);
                if self.is_animating(now) {
                    ui.ctx().request_repaint();
                } else {
                    let lit = match (self.guided_place, self.stops_for(self.current_page)) {
                        (guided::Place::Panel(i), Some(stops)) if stops.get(i) == Some(&view) => {
                            guided::lit(&stops, i)
                        }
                        _ => view,
                    };
                    let place = lit.on_screen(page_rect);
                    dim_outside(&painter, rect, place);
                    self.draw_ghost(&painter, rect, page_rect, place, now);
                    self.draw_next_arrow(&painter, rect, page_rect, place, now);
                }
                let pages = if plain { &mut drawn } else { &mut drawn_turned };
                pages.push((self.current_page, page_rect));
                if self.picking() || pop_clicked {
                    // Clicks ask about (or cut out) the picture instead of turning panels.
                } else if response.clicked() {
                    self.guided_next(now);
                } else if back_clicked {
                    self.guided_prev(now);
                }
                self.pace_overview(ui.ctx(), now);
            } else {
                draw_loading(&painter, rect);
            }
        } else {
            self.watch_progress();
            self.look_for_long_strip();
            match self.spread_mode {
                SpreadMode::Scroll => {
                    self.scroll_view_height = rect.height();
                    let width = self.scroll_width(rect);
                    // A drag moves the strip up and down; it stays in the middle sideways.
                    if self.pan.y != 0.0 {
                        let by = -self.pan.y;
                        self.pan.y = 0.0;
                        self.glide.jump(self.zoom, self.pan);
                        self.scroll_by(by, width);
                    }
                    self.pan.x = 0.0;
                    // A page above the window that came in taller or shorter than taken for
                    // it: the window stays on the same picture.
                    if let Some(ratio) = self.scroll_guesses.get(&self.current_page).copied()
                        && self.textures.contains_key(&self.current_page)
                    {
                        self.scroll_guesses.remove(&self.current_page);
                        let real = self.scroll_height(self.current_page, width);
                        self.scroll_offset =
                            (self.scroll_offset + real - ratio * width).clamp(0.0, real);
                    }
                    self.scroll_guesses
                        .retain(|page, _| *page <= self.current_page);
                    let left = rect.center().x - width * 0.5;
                    let mut top = rect.top() - self.scroll_offset;
                    let mut page = self.current_page;
                    let mut shown = Vec::new();
                    while page < self.total_pages && top < rect.bottom() {
                        let height = self.scroll_height(page, width);
                        let place = egui::Rect::from_min_size(
                            egui::pos2(left, top),
                            egui::vec2(width, height),
                        );
                        match self.textures.get(&page) {
                            Some(tex) => {
                                comfort::draw_page(&painter, tex, place, 0);
                                drawn.push((page, place));
                            }
                            None => draw_loading(&painter, place.intersect(rect)),
                        }
                        shown.push(page);
                        top += height;
                        page += 1;
                    }
                    // The next few are wanted too, so that scrolling does not wait for them.
                    shown.extend(page..(page + 3).min(self.total_pages));
                    self.scroll_shown = shown;
                }
                SpreadMode::Single => {
                    if let Some(tex) = self.textures.get(&self.current_page) {
                        let quarters = self.quarters(self.current_page);
                        let size = comfort::turned_size(tex.size_vec2(), quarters);
                        let fitted = fit_size(size, rect.size());
                        self.pan = clamp_pan(self.pan, fitted * self.zoom, rect.size());
                        let img_rect =
                            egui::Rect::from_center_size(rect.center() + pan, fitted * zoom);
                        comfort::draw_page(&painter, tex, img_rect, quarters);
                        let plain = quarters == 0;
                        let pages = if plain { &mut drawn } else { &mut drawn_turned };
                        pages.push((self.current_page, img_rect));
                    } else {
                        draw_loading(&painter, rect);
                    }
                }
                SpreadMode::Double => {
                    let first = self.textures.get(&self.current_page);
                    let second = self.textures.get(&(self.current_page + 1));

                    match (first, second) {
                        (Some(first_tex), Some(second_tex)) => {
                            let first_page = self.current_page;
                            let second_page = self.current_page + 1;
                            let ((l_tex, l_page), (r_tex, r_page)) = if self.rtl_mode {
                                ((second_tex, second_page), (first_tex, first_page))
                            } else {
                                ((first_tex, first_page), (second_tex, second_page))
                            };

                            let gap = SPREAD_GAP;
                            let (l_turns, r_turns) = (self.quarters(l_page), self.quarters(r_page));
                            let l_sz = comfort::turned_size(l_tex.size_vec2(), l_turns);
                            let r_sz = comfort::turned_size(r_tex.size_vec2(), r_turns);

                            let norm_l_w = l_sz.x / l_sz.y;
                            let norm_r_w = r_sz.x / r_sz.y;
                            let combined_aspect = norm_l_w + norm_r_w;

                            let avail = egui::vec2((rect.width() - gap).max(1.0), rect.height());
                            let fitted_h = (avail.y).min(avail.x / combined_aspect);
                            let base_h = fitted_h * zoom;
                            let l_draw = egui::vec2(norm_l_w * base_h, base_h);
                            let r_draw = egui::vec2(norm_r_w * base_h, base_h);
                            let total_w = l_draw.x + gap + r_draw.x;

                            let goal_h = fitted_h * self.zoom;
                            let goal = egui::vec2(combined_aspect * goal_h + gap, goal_h);
                            self.pan = clamp_pan(self.pan, goal, rect.size());
                            let center = rect.center() + pan;
                            let left_x = center.x - total_w * 0.5;
                            let top_y = center.y - base_h * 0.5;

                            let l_rect =
                                egui::Rect::from_min_size(egui::pos2(left_x, top_y), l_draw);
                            let r_rect = egui::Rect::from_min_size(
                                egui::pos2(left_x + l_draw.x + gap, top_y),
                                r_draw,
                            );

                            comfort::draw_page(&painter, l_tex, l_rect, l_turns);
                            comfort::draw_page(&painter, r_tex, r_rect, r_turns);
                            for (page, place, turns) in
                                [(l_page, l_rect, l_turns), (r_page, r_rect, r_turns)]
                            {
                                let plain = turns == 0;
                                let pages = if plain { &mut drawn } else { &mut drawn_turned };
                                pages.push((page, place));
                            }
                        }
                        (Some(first_tex), None) if self.current_page + 1 >= self.total_pages => {
                            let quarters = self.quarters(self.current_page);
                            let size = comfort::turned_size(first_tex.size_vec2(), quarters);
                            let fitted = fit_size(size, rect.size());
                            self.pan = clamp_pan(self.pan, fitted * self.zoom, rect.size());
                            let img_rect =
                                egui::Rect::from_center_size(rect.center() + pan, fitted * zoom);
                            comfort::draw_page(&painter, first_tex, img_rect, quarters);
                            let plain = quarters == 0;
                            let pages = if plain { &mut drawn } else { &mut drawn_turned };
                            pages.push((self.current_page, img_rect));
                        }
                        _ => draw_loading(&painter, rect),
                    }
                }
            }
        }

        if self.show_translation && !self.guided {
            self.draw_translation_overlay(ui, &painter, &drawn);
        }
        if !self.guided {
            let light = self.flashlight(ui.ctx(), rect);
            for &(page, page_rect) in &drawn {
                self.shift_layers(&painter, page, page_rect, now);
                self.cover_unread(&painter, page, page_rect, light);
            }
            for &(page, page_rect) in &drawn_turned {
                self.cover_unread(&painter, page, page_rect, None);
            }
            if self.settings.cover_scratch && self.covering() {
                self.wipe(&painter, &response, &drawn);
            }
            if self.covering() && !self.picking() && !pop_clicked {
                if self.reveal_clicked(&response, &drawn) {
                    // The flashlight opened the panel under it.
                } else if response.clicked() {
                    self.forward(now);
                } else if back_clicked {
                    self.backward(now);
                }
            }
        }
        // In the guided view and with the cover, a click anywhere goes on.
        let click_zones = self.settings.page_nav_mode == PageNavMode::ClickZones
            && !self.guided
            && !self.covering();
        if click_zones && !self.picking() && !pop_clicked {
            self.handle_click_zones(ui, rect, &response, ctrl_held);
        }
        if drawn.is_empty() {
            // A turned page is pinned whole.
            self.pin_turned(ui.ctx(), &drawn_turned);
        } else {
            self.pin_what_shows(ui.ctx(), rect, &drawn, now);
        }
        self.frame_pin(&painter, &drawn, now);
        self.draw_bubble_pop(ui, &painter, &response, &drawn, now);
        for (_, page_rect) in drawn.iter().chain(&drawn_turned) {
            self.filter_colors(&painter, *page_rect);
        }
        if !drawn_turned.is_empty() && (self.show_translation || self.picking()) {
            let galley = painter.layout_no_wrap(
                format!(
                    "Translation and the tools for pictures need a page that is not turned ({} turns it)",
                    hotkeys::primary_label(Action::TurnPage)
                ),
                egui::FontId::proportional(14.0),
                ACCENT,
            );
            let size = galley.size() + egui::vec2(16.0, 8.0);
            let place = egui::Align2::CENTER_BOTTOM.align_size_within_rect(size, rect.shrink(10.0));
            painter.rect_filled(place, 4.0, egui::Color32::from_black_alpha(200));
            painter.galley(place.min + egui::vec2(8.0, 4.0), galley, ACCENT);
        }
        self.draw_color_filter_name(&painter, rect, now);
        if self.xray_mode {
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            if response.clicked()
                && let Some(pos) = response.interact_pointer_pos()
                && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(pos))
            {
                let (x, y) = to_page(pos, page_rect);
                self.start_xray(page, crate::xray::Target::Point(x, y));
            }
            // Drag out an area to ask about everything inside it.
            if let Some(area) = self.drag_area(&painter, &response, can_pan)
                && let Some(&(page, page_rect)) =
                    drawn.iter().find(|(_, r)| r.contains(area.center()))
            {
                let (x0, y0) = to_page(area.min, page_rect);
                let (x1, y1) = to_page(area.max, page_rect);
                let area = NormRect::new(x0, y0, x1, y1);
                self.start_xray(page, crate::xray::Target::Area(area));
            }
        }
        self.draw_xray(ui, &painter, &drawn);
        if self.card_mode {
            self.handle_card_clicks(ui, &painter, &response, &drawn, can_pan);
        }
        if self.clip_mode {
            self.handle_clip_clicks(ui, &painter, &response, &drawn, can_pan);
        }
        if self.extract_mode {
            self.handle_extract_clicks(ui, &response, &drawn, can_pan);
            for &(page, page_rect) in &drawn {
                self.cutouts
                    .draw_on_page(ui.ctx(), &painter, page, page_rect);
            }
            if let Some((_, _, _, _, spot)) = self.extract_pending {
                painter.circle_filled(spot, 6.0, ACCENT);
                ui.ctx().request_repaint();
            }
            let hint = self.extract_error.clone().unwrap_or_else(|| {
                "Extract: click an object · Shift+click adds to it · right-click removes a part · Esc to stop".into()
            });
            painter.text(
                rect.center_top() + egui::vec2(0.0, 14.0),
                egui::Align2::CENTER_TOP,
                hint,
                egui::FontId::proportional(14.0),
                if self.extract_error.is_some() {
                    egui::Color32::LIGHT_RED
                } else {
                    ACCENT
                },
            );
        }
        let mut all = drawn.iter().chain(&drawn_turned);
        let content = if self.guided {
            // A panel still sliding in has no edges to scroll to yet.
            all.next()
                .filter(|_| !self.is_animating(now))
                .map(|&(_, page_rect)| self.view_to.on_screen(page_rect))
        } else {
            all.map(|&(_, r)| r).reduce(|a, b| a.union(b))
        };
        // Where it will have come to rest.
        let content = content.map(|now| {
            let grown = self.zoom / zoom;
            let center = rect.center() + (now.center() - rect.center() - pan) * grown + self.pan;
            egui::Rect::from_center_size(center, now.size() * grown)
        });
        if self.panning && !response.dragged() {
            self.panning = false;
            if self.settings.comfort.smooth
                && let Some(content) = content
            {
                let speed = ui.input(|i| i.pointer.velocity());
                let room = [
                    content.right() - rect.right(),
                    rect.left() - content.left(),
                    content.bottom() - rect.bottom(),
                    rect.top() - content.top(),
                ];
                self.pan += self.glide.let_go(speed, room);
                ui.ctx().request_repaint();
            }
        }
        self.handle_wheel(ui, rect, content.unwrap_or(rect));
        self.draw_reading_status(ui, rect);
        // Draw hover-only left/right navigation arrows on top of the canvas.
        if !click_zones {
            let still = !response.dragged() && !self.dialog_open() && !self.rest.is_asleep();
            self.draw_nav_arrows(ui, rect, still);
        }
    }

    fn handle_click_zones(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        response: &egui::Response,
        ctrl_held: bool,
    ) {
        if self.total_pages <= 1
            || self.dialog_open()
            || self.dragging_slider
            || ctrl_held
            || response.dragged()
            || response.drag_stopped()
        {
            return;
        }

        // Left 35% and right 35% flip pages; middle 30% stays neutral.
        let zone_w = rect.width() * 0.35;
        let (can_left, can_right) = self.can_navigate_sides();
        let in_left = |pos: egui::Pos2| can_left && pos.x <= rect.left() + zone_w;
        let in_right = |pos: egui::Pos2| can_right && pos.x >= rect.right() - zone_w;

        if response
            .hover_pos()
            .is_some_and(|pos| in_left(pos) || in_right(pos))
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            let now = Self::now(ui.ctx());
            if in_left(pos) {
                self.navigate_left(now);
            } else if in_right(pos) {
                self.navigate_right(now);
            }
        }
    }

    // ---- Bird's-eye view ---------------------------------------------------------------

    fn toggle_overview(&mut self) {
        if !self.settings.windows.overview.own {
            self.open_overview = true;
        } else if self.overview_window.is_open() {
            self.close_overview_window();
        } else {
            self.overview_window.open();
        }
    }

    fn close_overview_window(&mut self) {
        self.overview_window.close();
        self.overview.close();
        self.sharp_pages.clear();
    }

    /// Moves the sheet from the main window to its own one or back.
    fn switch_overview(&mut self) {
        let own = !self.settings.windows.overview.own;
        self.settings.windows.overview.own = own;
        if own {
            self.overview.close();
            self.overview_window.open();
        } else {
            self.close_overview_window();
            self.open_overview = self.total_pages > 0;
        }
    }

    fn draw_overview_window(&mut self, ctx: &egui::Context) {
        if !self.overview_window.is_open() {
            return;
        }
        if let Some(path) = &self.current_file {
            self.overview
                .prepare(ctx, path, self.total_pages, self.current_page);
        }
        // Taken out while they are drawn, which needs the rest of the program.
        let nothing = crate::side::Window::new("", "", [0.0; 2]);
        let mut window = std::mem::replace(&mut self.overview_window, nothing);
        let mut sheet = std::mem::take(&mut self.overview);
        let mut place = self.settings.windows.overview;
        let outcome = window.show(ctx, &mut place, true, |ui| {
            let pressed = |key| ui.input(|i| i.key_pressed(key));
            let close = pressed(egui::Key::Escape) || pressed(egui::Key::B);
            if self.total_pages == 0 {
                ui.centered_and_justified(|ui| ui.label("No comic is open."));
                return (crate::overview::Outcome::default(), close);
            }
            sheet.follow(self.current_page);
            let onwards = if self.rtl_mode { -1 } else { 1 };
            for (key, pages, rows) in [
                (egui::Key::ArrowLeft, -onwards, 0),
                (egui::Key::ArrowRight, onwards, 0),
                (egui::Key::ArrowUp, 0, -1),
                (egui::Key::ArrowDown, 0, 1),
            ] {
                if pressed(key) {
                    sheet.step(pages, rows);
                }
            }
            let enter = pressed(egui::Key::Enter).then(|| sheet.cursor());
            let (area, mut outcome) = sheet.show(
                ui,
                self.total_pages,
                self.current_page,
                self.rtl_mode,
                &self.textures,
                true,
            );
            self.filter_colors(&ui.painter_at(area), area);
            outcome.open = outcome.open.or(enter);
            if !ui.input(|i| i.pointer.has_pointer()) {
                // The page picked with the keys does not count while nobody is here.
                outcome.pointed = None;
            }
            (outcome, close)
        });
        self.overview = sheet;
        self.overview_window = window;
        self.settings.windows.overview = place;
        let Some((outcome, close)) = outcome else {
            self.close_overview_window();
            return;
        };
        if let Some(sharp) = outcome.sharp {
            self.sharp_pages = sharp;
        }
        if let (Some(page), Some(path)) = (outcome.pointed, &self.current_file) {
            self.shelf.point_at(path, self.normalize_page(page));
        }
        if let Some(page) = outcome.open {
            self.library.close();
            self.jump_to_page(page);
            crate::side::focus_reader(ctx);
        }
        if outcome.switch {
            self.switch_overview();
            crate::side::focus_reader(ctx);
        } else if close {
            self.close_overview_window();
        }
    }

    fn enter_overview(&mut self, ctx: &egui::Context) {
        let Some(path) = self.current_file.clone() else {
            return;
        };
        self.xray_mode = false;
        self.drop_xray_answer();
        self.extract_mode = false;
        self.card_mode = false;
        self.clip_mode = false;
        self.overview
            .enter(ctx, path, self.total_pages, self.current_page, self.zoom);
        self.reset_view();
    }

    fn leave_overview(&mut self, page: usize) {
        // Loads the page while the view is still zooming in on it.
        self.jump_to_page(page);
        self.overview.leave(page);
    }

    fn handle_overview_keys(&mut self, ctx: &egui::Context, actions: &[Action]) {
        for action in actions {
            match action {
                Action::Escape | Action::ToggleOverview => self.leave_overview(self.current_page),
                Action::NextPage => self.overview.step(1, 0),
                Action::PrevPage => self.overview.step(-1, 0),
                Action::FirstPage => self.overview.pick(0),
                Action::LastPage => self.overview.pick(self.total_pages.saturating_sub(1)),
                _ => {}
            }
        }
        let pressed = |key| ctx.input(|i| i.key_pressed(key));
        if pressed(egui::Key::ArrowUp) {
            self.overview.step(0, -1);
        }
        if pressed(egui::Key::ArrowDown) {
            self.overview.step(0, 1);
        }
        if pressed(egui::Key::Enter) {
            self.leave_overview(self.overview.cursor());
        }
    }

    fn draw_overview(&mut self, ui: &mut egui::Ui) {
        let now = Self::now(ui.ctx());
        let (area, outcome) = self.overview.show(
            ui,
            self.total_pages,
            self.current_page,
            self.rtl_mode,
            &self.textures,
            !self.dialog_open() && !self.show_settings,
        );
        // The page comes back as it is meant to be, without another way there.
        self.glide_on = None;
        let painter = ui.painter_at(area);
        self.filter_colors(&painter, area);
        self.draw_color_filter_name(&painter, area, now);
        if outcome.switch {
            self.switch_overview();
        } else if let Some(page) = outcome.open {
            self.leave_overview(page);
        } else {
            if let Some(sharp) = outcome.sharp {
                self.sharp_pages = sharp;
            }
            if let (Some(page), Some(path)) = (outcome.pointed, &self.current_file) {
                self.shelf.point_at(path, self.normalize_page(page));
            }
        }
    }

    /// Mouse wheel over the page: scrolls a zoomed-in page (or panel) up to its edge, then
    /// turns to the next or previous one. `content` is where that page or panel is drawn.
    fn handle_wheel(&mut self, ui: &egui::Ui, rect: egui::Rect, content: egui::Rect) {
        if self.dialog_open() || !ui.rect_contains_pointer(rect) {
            return;
        }
        let now = Self::now(ui.ctx());
        let smooth = ui.input(|i| i.smooth_scroll_delta().y);
        let lines = ui.input(|i| crate::wheel::lines(&i.events));
        if self.spread_mode == SpreadMode::Scroll && !self.guided {
            // The wheel only ever scrolls the strip; it never turns a page.
            if smooth != 0.0 {
                self.scroll_by(-smooth, self.scroll_width(rect));
                ui.ctx().request_repaint();
            }
            return;
        }
        let direction = if lines != 0.0 { lines } else { smooth };
        let room = if direction < 0.0 {
            content.bottom() - rect.bottom()
        } else {
            rect.top() - content.top()
        };
        if direction != 0.0 && room > 1.0 {
            self.pan.y += smooth.clamp(-room, room);
            if self.settings.comfort.edge_stop {
                self.wheel.hold_until_rest(now);
            } else {
                self.wheel.hold(now);
            }
            ui.ctx().request_repaint();
            return;
        }
        // Panels of a new page are still being found: wait instead of skipping the page.
        if self.guided && self.pending_stop.is_some() {
            return;
        }
        match self.wheel.turn(lines, now) {
            Some(crate::wheel::Turn::Next) => self.forward(now),
            Some(crate::wheel::Turn::Previous) => self.backward(now),
            None => {
                self.draw_edge_stop(ui, rect, content, now);
                return;
            }
        }
        ui.ctx().request_repaint();
    }

    /// Shows with a line at the edge of the window that scrolling was stopped there.
    fn draw_edge_stop(&self, ui: &egui::Ui, rect: egui::Rect, content: egui::Rect, now: f64) {
        const SECONDS: f64 = 0.5;
        let Some(since) = self.wheel.stopped().map(|at| now - at) else {
            return;
        };
        if since >= SECONDS {
            return;
        }
        let below = (content.bottom() - rect.bottom()).abs() < (content.top() - rect.top()).abs();
        let line = if below {
            rect.with_min_y(rect.bottom() - 4.0)
        } else {
            rect.with_max_y(rect.top() + 4.0)
        };
        let faded = (1.0 - since / SECONDS) as f32;
        ui.painter_at(rect)
            .rect_filled(line, 0.0, ACCENT.gamma_multiply(faded));
        ui.ctx().request_repaint();
    }

    fn toggle_extract(&mut self) {
        self.extract_mode = !self.extract_mode;
        self.extract_error = None;
        if self.extract_mode {
            self.xray_mode = false;
            self.drop_xray_answer();
            self.card_mode = false;
            self.clip_mode = false;
        }
    }

    /// Whether clicks pick something in the picture instead of turning pages.
    fn picking(&self) -> bool {
        self.xray_mode || self.extract_mode || self.card_mode || self.clip_mode
    }

    fn toggle_card(&mut self) {
        self.card_mode = !self.card_mode;
        self.card_error = None;
        if self.card_mode {
            self.xray_mode = false;
            self.drop_xray_answer();
            self.extract_mode = false;
            self.clip_mode = false;
        }
    }

    fn toggle_clip(&mut self) {
        self.clip_mode = !self.clip_mode;
        if self.clip_mode {
            self.xray_mode = false;
            self.drop_xray_answer();
            self.extract_mode = false;
            self.card_mode = false;
        }
    }

    /// Adds the panel under the pointer to the clip on a click, or takes it out again. An area
    /// can be dragged out by hand.
    fn handle_clip_clicks(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        can_pan: bool,
    ) {
        let mut picked = None;
        if let Some(pos) = response.hover_pos()
            && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(pos))
            && self.area_start.is_none()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            let (x, y) = to_page(pos, page_rect);
            let panels = self.panels.get(&(page, self.settings.detector));
            let panels = panels.and_then(|p| p.as_deref().ok()).unwrap_or_default();
            // What was picked already goes first, so that a drawn area can be taken out too.
            let known = self.clip_picks.iter().rev();
            let known = known
                .filter(|(p, pick)| *p == page && pick.rect().contains_point(x, y))
                .map(|(_, pick)| *pick)
                .next();
            let found = known.unwrap_or_else(|| cards::Pick::at(&[], panels, x, y));
            painter.rect_stroke(
                found.rect().on_screen(page_rect),
                4.0,
                egui::Stroke::new(3.0, ACCENT),
                egui::StrokeKind::Outside,
            );
            if response.clicked() {
                picked = Some((page, found));
            }
        }
        if let Some(area) = self.drag_area(painter, response, can_pan)
            && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(area.center()))
        {
            let (x0, y0) = to_page(area.min, page_rect);
            let (x1, y1) = to_page(area.max, page_rect);
            let area = NormRect::new(x0, y0, x1, y1).clamped();
            picked = Some((page, cards::Pick::Area(area)));
        }
        if let Some(pick) = picked {
            match self.clip_picks.iter().position(|known| *known == pick) {
                Some(at) => drop(self.clip_picks.remove(at)),
                None if self.clip_picks.len() < crate::clips::MOST_PANELS => {
                    self.clip_picks.push(pick);
                }
                None => {}
            }
        }
        for (i, (page, pick)) in self.clip_picks.iter().enumerate() {
            let Some((_, page_rect)) = drawn.iter().find(|(p, _)| p == page) else {
                continue;
            };
            let rect = pick.rect().on_screen(*page_rect);
            let stroke = egui::Stroke::new(2.0, ACCENT);
            painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);
            let middle = rect.center();
            painter.circle_filled(middle, 18.0, ACCENT);
            painter.text(
                middle,
                egui::Align2::CENTER_CENTER,
                i + 1,
                egui::FontId::proportional(20.0),
                egui::Color32::BLACK,
            );
        }
        self.draw_clip_bar(ui.ctx(), response.rect);
    }

    fn draw_clip_bar(&mut self, ctx: &egui::Context, page_area: egui::Rect) {
        let place = page_area.center_top() + egui::vec2(0.0, 8.0);
        egui::Area::new(egui::Id::unique("clip_bar"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(place)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let count = self.clip_picks.len();
                        ui.label("Clip: click panels in their order, on as many pages as you like");
                        let make = egui::Button::new(format!("Make the clip ({count})"));
                        if ui.add_enabled(count > 0, make).clicked()
                            && let Some(comic) = self.current_file.clone()
                        {
                            let title = self.comic_title.as_deref();
                            let name = cards::comic_name(title, &comic);
                            let picks = self.clip_picks.clone();
                            self.clip_studio
                                .start(ctx, comic, name, picks, self.rtl_mode);
                        }
                        if ui
                            .add_enabled(count > 0, egui::Button::new("Clear"))
                            .clicked()
                        {
                            self.clip_picks.clear();
                        }
                        if ui.button("Close").on_hover_text("Esc").clicked() {
                            self.clip_mode = false;
                        }
                    });
                });
            });
    }

    /// Marks what is under the pointer, and makes a card of it on a click or of an area
    /// dragged out by hand.
    fn handle_card_clicks(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        can_pan: bool,
    ) {
        let mut pick = None;
        if let Some(pos) = response.hover_pos()
            && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(pos))
            && self.area_start.is_none()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            let (x, y) = to_page(pos, page_rect);
            let panels = self.panels.get(&(page, self.settings.detector));
            let panels = panels.and_then(|p| p.as_deref().ok()).unwrap_or_default();
            let balloons = self.balloon_boxes.get(&page);
            let balloons = balloons.and_then(|b| b.as_deref().ok()).unwrap_or_default();
            let found = cards::Pick::at(balloons, panels, x, y);
            painter.rect_stroke(
                found.rect().on_screen(page_rect),
                4.0,
                egui::Stroke::new(3.0, ACCENT),
                egui::StrokeKind::Outside,
            );
            if response.clicked() {
                pick = Some((page, found, pos));
            }
        }
        if let Some(area) = self.drag_area(painter, response, can_pan)
            && let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(area.center()))
        {
            let (x0, y0) = to_page(area.min, page_rect);
            let (x1, y1) = to_page(area.max, page_rect);
            let area_on_page = cards::Pick::Area(NormRect::new(x0, y0, x1, y1));
            pick = Some((page, area_on_page, area.center()));
        }
        if let Some((page, pick, pos)) = pick {
            self.card_error = None;
            self.card_pending = Some((page, pos));
            self.analyzer.card(self.generation, page, pick);
        }
        if let Some((_, spot)) = self.card_pending {
            painter.circle_filled(spot, 6.0, ACCENT);
        }

        let failed = drawn
            .iter()
            .find_map(|(page, _)| self.balloon_boxes.get(page)?.as_ref().err());
        let error = self.card_error.as_ref().or(failed).cloned();
        let hint = "Card: click a balloon or a panel · drag over an area · Esc to stop";
        painter.text(
            response.rect.center_top() + egui::vec2(0.0, 14.0),
            egui::Align2::CENTER_TOP,
            error.as_deref().unwrap_or(hint),
            egui::FontId::proportional(14.0),
            if error.is_some() {
                egui::Color32::LIGHT_RED
            } else {
                ACCENT
            },
        );
    }

    /// Follows a drag over the page; returns the area once the button is let go.
    fn drag_area(
        &mut self,
        painter: &egui::Painter,
        response: &egui::Response,
        can_pan: bool,
    ) -> Option<egui::Rect> {
        if response.drag_started() && !can_pan {
            self.area_start = response.interact_pointer_pos();
        }
        let area = egui::Rect::from_two_pos(self.area_start?, response.interact_pointer_pos()?);
        if response.dragged() {
            painter.rect_filled(
                area,
                0.0,
                egui::Color32::from_rgba_unmultiplied(255, 170, 40, 30),
            );
            painter.rect_stroke(
                area,
                0.0,
                egui::Stroke::new(2.0, ACCENT),
                egui::StrokeKind::Outside,
            );
        }
        if !response.drag_stopped() {
            return None;
        }
        self.area_start = None;
        (area.width() >= 8.0 && area.height() >= 8.0).then_some(area)
    }

    fn handle_extract_clicks(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        can_pan: bool,
    ) {
        use crate::extract::Prompt;
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        let include = response.clicked();
        if !(include || response.secondary_clicked()) || (response.dragged() && can_pan) {
            return;
        }
        let Some(pos) = response.interact_pointer_pos() else {
            return;
        };
        let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(pos)) else {
            return;
        };
        let prompt = Prompt {
            x: (pos.x - page_rect.min.x) / page_rect.width(),
            y: (pos.y - page_rect.min.y) / page_rect.height(),
            include,
        };
        let refine = !include || ui.input(|i| i.modifiers.shift);
        let (prompts, replace) = match self.cutouts.last_on_page(page) {
            Some(last) if refine => {
                let mut prompts = last.prompts.clone();
                prompts.push(prompt);
                (prompts, Some(last.id))
            }
            None if !include => return,
            _ => (vec![prompt], None),
        };
        self.xray_requests += 1;
        self.extract_error = None;
        self.extract_pending = Some((self.xray_requests, page, prompts.clone(), replace, pos));
        self.analyzer
            .extract(self.generation, self.xray_requests, page, prompts);
    }

    /// The answer goes away with the mode, but stays in a window of its own.
    fn drop_xray_answer(&mut self) {
        if !self.settings.windows.xray.own {
            self.xray_popup = None;
        }
    }

    fn toggle_xray(&mut self) {
        self.xray_mode = !self.xray_mode;
        if self.xray_mode {
            self.extract_mode = false;
            self.card_mode = false;
            self.clip_mode = false;
        }
        if !self.xray_mode {
            self.drop_xray_answer();
        }
    }

    fn start_xray(&mut self, page: usize, target: crate::xray::Target) {
        self.xray_requests += 1;
        let point = match target {
            crate::xray::Target::Point(x, y) => (x, y),
            crate::xray::Target::Area(area) => area.center(),
        };
        let panel = match self.panels.get(&(page, self.settings.detector)) {
            Some(Ok(panels)) => panels
                .iter()
                .filter(|p| p.contains_point(point.0, point.1))
                .min_by(|a, b| a.area().total_cmp(&b.area()))
                .copied(),
            _ => None,
        };
        self.xray_popup = Some(XrayPopup {
            request: self.xray_requests,
            page,
            target,
            result: None,
        });
        self.analyzer.xray(
            self.generation,
            self.xray_requests,
            page,
            target,
            panel,
            self.settings.xray.clone(),
            self.settings.translation.clone(),
        );
    }

    /// The ring on the clicked spot and the answer card next to it.
    fn draw_xray(&mut self, ui: &egui::Ui, painter: &egui::Painter, drawn: &[(usize, egui::Rect)]) {
        let Some(popup) = &self.xray_popup else {
            return;
        };
        if self.settings.windows.xray.own && !self.xray_mode {
            return;
        }
        let Some(&(_, page_rect)) = drawn.iter().find(|(p, _)| *p == popup.page) else {
            return;
        };
        let red = egui::Color32::from_rgb(255, 0, 40);
        let spot = match popup.target {
            crate::xray::Target::Point(x, y) => {
                let spot = egui::pos2(
                    page_rect.min.x + x * page_rect.width(),
                    page_rect.min.y + y * page_rect.height(),
                );
                painter.circle_stroke(spot, 14.0, egui::Stroke::new(3.0, red));
                painter.circle_stroke(spot, 17.0, egui::Stroke::new(1.0, egui::Color32::WHITE));
                spot
            }
            crate::xray::Target::Area(area) => {
                let rect = area.on_screen(page_rect);
                painter.rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(2.0, red),
                    egui::StrokeKind::Outside,
                );
                // Put the card beside the selection, not on top of it.
                egui::pos2(rect.max.x - 10.0, rect.center().y)
            }
        };

        if self.settings.windows.xray.own {
            return;
        }
        let screen = painter.clip_rect();
        let width = 340.0;
        let x = if spot.x + 24.0 + width < screen.max.x {
            spot.x + 24.0
        } else {
            (spot.x - 24.0 - width).max(screen.min.x + 8.0)
        };
        let y = (spot.y - 40.0).clamp(
            screen.min.y + 8.0,
            (screen.max.y - 200.0).max(screen.min.y + 8.0),
        );
        let mut close = false;
        let mut choice = None;
        egui::Area::new(egui::Id::unique("xray_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(x, y))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("X-ray").small().color(ACCENT));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("x").on_hover_text("Close (Esc)").clicked() {
                                close = true;
                            }
                        });
                    });
                    choice = draw_xray_answer(ui, popup, false);
                });
            });
        if close {
            self.xray_popup = None;
        } else if let Some(choice) = choice {
            self.act_on_xray(choice);
        }
    }

    fn act_on_xray(&mut self, choice: XrayChoice) {
        match choice {
            XrayChoice::Retry => {
                if let Some(popup) = &self.xray_popup {
                    let (page, target) = (popup.page, popup.target);
                    self.start_xray(page, target);
                }
            }
            XrayChoice::Switch => {
                self.settings.windows.xray.own = !self.settings.windows.xray.own;
                self.xray_window.close();
            }
        }
    }

    fn draw_xray_window(&mut self, ctx: &egui::Context) {
        let own = self.settings.windows.xray.own;
        let Some(popup) = self.xray_popup.as_ref().filter(|_| own) else {
            self.xray_window.close();
            return;
        };
        self.xray_window.open();
        let place = &mut self.settings.windows.xray;
        // Opens without taking the keys away from the page.
        let answer = self.xray_window.show(ctx, place, false, |ui| {
            let margin = egui::Frame::new().inner_margin(12.0);
            let scroll = egui::ScrollArea::vertical().auto_shrink(false);
            let answer = margin.show(ui, |ui| {
                scroll
                    .show(ui, |ui| draw_xray_answer(ui, popup, true))
                    .inner
            });
            let close = ui.input(|i| i.key_pressed(egui::Key::Escape));
            (answer.inner, close)
        });
        match answer {
            None | Some((_, true)) => {
                self.xray_popup = None;
                self.xray_window.close();
            }
            Some((Some(choice), _)) => self.act_on_xray(choice),
            Some((None, _)) => {}
        }
    }

    fn forward(&mut self, now: f64) {
        if self.spread_mode == SpreadMode::Scroll && !self.guided {
            let width =
                self.scroll_width(egui::Rect::from_min_size(egui::Pos2::ZERO, self.page_area));
            let before = (self.current_page, self.scroll_offset);
            self.scroll_by(self.scroll_view_height * 0.85, width);
            self.past_the_end = before == (self.current_page, self.scroll_offset)
                && self.current_page + 1 >= self.total_pages;
            return;
        }
        if self.guided {
            self.guided_next(now);
        } else if !self.covering()
            || self.progress.step(&self.panels_on_screen()) == fog::Step::Turn
        {
            self.next_page();
        }
    }

    fn backward(&mut self, now: f64) {
        if self.spread_mode == SpreadMode::Scroll && !self.guided {
            let width =
                self.scroll_width(egui::Rect::from_min_size(egui::Pos2::ZERO, self.page_area));
            self.scroll_by(-self.scroll_view_height * 0.85, width);
            return;
        }
        if self.guided {
            self.guided_prev(now);
        } else {
            self.prev_page();
        }
    }

    fn draw_nav_arrows(&mut self, ui: &mut egui::Ui, rect: egui::Rect, allow_hover: bool) {
        if !allow_hover || self.total_pages <= 1 {
            return;
        }
        let Some(pos) = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()))
        else {
            return;
        };
        if !rect.contains(pos) {
            return;
        }

        let zone_w = 90.0_f32.min(rect.width() * 0.2);
        let now = Self::now(ui.ctx());
        let (can_left, can_right) = self.can_navigate_sides();

        // Left edge hover zone
        if can_left && pos.x <= rect.left() + zone_w {
            let center = egui::pos2(rect.left() + 36.0, rect.center().y);
            if draw_arrow_button(ui.ctx(), center, true, "nav_left_overlay") {
                self.navigate_left(now);
            }
        }

        // Right edge hover zone
        if can_right && pos.x >= rect.right() - zone_w {
            let center = egui::pos2(rect.right() - 36.0, rect.center().y);
            if draw_arrow_button(ui.ctx(), center, false, "nav_right_overlay") {
                self.navigate_right(now);
            }
        }
    }

    // ---- Translation overlay, status chip and panel map ------------------------------

    fn draw_translation_overlay(
        &self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        drawn: &[(usize, egui::Rect)],
    ) {
        for &(page, page_rect) in drawn {
            self.draw_page_translation(painter, page, page_rect, 6.0);
            if self.settings.bubble_pop {
                continue; // The tooltip would hide the enlarged balloon.
            }
            let key = (page, self.settings.translation.fingerprint());
            let Some(Ok(translation)) = self.translations.get(&key) else {
                continue;
            };
            for (i, bubble) in translation.bubbles.iter().enumerate() {
                let r = bubble
                    .rect
                    .on_screen(page_rect)
                    .intersect(painter.clip_rect());
                if bubble.translation.is_empty() || !r.is_positive() {
                    continue;
                }
                let id = ui.scope_id().with(("bubble", page, i));
                ui.interact(r, id, egui::Sense::hover())
                    .on_hover_text(&bubble.original);
            }
        }
    }

    /// Writes a page's translation into its balloons, or into plain boxes over text that is
    /// not in a balloon.
    fn draw_page_translation(
        &self,
        painter: &egui::Painter,
        page: usize,
        page_rect: egui::Rect,
        smallest_font: f32,
    ) {
        let key = (page, self.settings.translation.fingerprint());
        self.write_translation(painter, &key, page_rect, smallest_font, None);
    }

    /// Writes the translation over the page at `page_rect`: all of it, or what is `within`.
    fn write_translation(
        &self,
        painter: &egui::Painter,
        key: &(usize, String),
        page_rect: egui::Rect,
        smallest_font: f32,
        within: Option<&NormRect>,
    ) {
        let Some(Ok(translation)) = self.translations.get(key) else {
            return;
        };
        let balloons = self.balloons.get(key);
        for (i, bubble) in translation.bubbles.iter().enumerate() {
            let (x, y) = bubble.rect.center();
            if within.is_some_and(|area| !area.contains_point(x, y)) {
                continue;
            }
            let text = &bubble.translation;
            let r = bubble.rect.on_screen(page_rect);
            if text.is_empty() || !painter.clip_rect().intersects(r) {
                continue;
            }
            let balloon = balloons.and_then(|b| b.get(i)).and_then(Option::as_ref);
            if !balloon.is_some_and(|b| b.write(painter, text, page_rect)) {
                paint_balloon(painter, r, text, smallest_font, smallest_font);
            }
        }
    }

    fn draw_reading_status(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let depth = self.settings.depth_effect && !self.picking();
        let kind = self.settings.detector;
        let depth_model = Downloadable::DepthModel.is_installed();
        let mut pages = self.visible_pages().into_iter();
        let depth_failed = pages.find_map(|page| self.depths.get(&(page, kind))?.as_ref().err());
        let depth_failed = depth_failed.filter(|_| depth).cloned();
        let measuring = depth
            && depth_model
            && self
                .visible_pages()
                .iter()
                .any(|page| !self.depths.contains_key(&(*page, kind)));
        let depth_news = measuring || (depth && !depth_model) || depth_failed.is_some();
        let cover = self.covering() && !self.guided;
        let pop = self.settings.bubble_pop;
        let balloon_model_missing =
            (self.card_mode || pop) && !Downloadable::BalloonFinder.is_installed();
        let pop_failed = self.visible_pages().into_iter().find_map(|page| {
            let failed = self.balloon_boxes.get(&page).filter(|_| pop)?;
            failed.as_ref().err().cloned()
        });
        if !self.guided
            && !self.show_translation
            && !self.translate_whole
            && !cover
            && !depth_news
            && !balloon_model_missing
            && pop_failed.is_none()
        {
            return;
        }
        let mut retry_page = None;
        let mut open_settings = None;
        // The floating page slider pops up over the bottom of the window; stay clear of it so the
        // buttons here can be clicked.
        let window_bottom = ui.ctx().content_rect().bottom();
        let bottom_gap = (SLIDER_OVERLAY_ZONE + 12.0 - (window_bottom - rect.bottom())).max(12.0);
        egui::Area::new(egui::Id::unique("reading_status"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.left_bottom() + egui::vec2(12.0, -bottom_gap))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width((rect.width() - 40.0).clamp(160.0, 560.0));
                    if self.guided {
                        ui.horizontal(|ui| match self.stops_for(self.current_page) {
                            None => {
                                ui.spinner();
                                ui.label(format!(
                                    "Detecting panels ({})...",
                                    self.settings.detector.label()
                                ));
                            }
                            Some(stops) => {
                                ui.label(match self.guided_place {
                                    guided::Place::Panel(i) if !self.whole_page => format!(
                                        "Panel {} / {}",
                                        (i + 1).min(stops.len()),
                                        stops.len()
                                    ),
                                    _ => "Whole page".to_owned(),
                                });
                                if let Some(Err(message)) = self
                                    .panels
                                    .get(&(self.current_page, self.settings.detector))
                                {
                                    ui.colored_label(egui::Color32::LIGHT_RED, message)
                                        .on_hover_text("Reading the page whole instead");
                                }
                            }
                        });
                    }
                    if cover {
                        self.draw_cover_status(ui);
                    }
                    if balloon_model_missing {
                        ui.label("Finding speech balloons needs a small model, once:");
                        self.draw_download_button(ui, Downloadable::BalloonFinder);
                    } else if let Some(message) = &pop_failed {
                        ui.colored_label(egui::Color32::LIGHT_RED, message);
                    }
                    if let Some(message) = depth_failed {
                        ui.colored_label(egui::Color32::LIGHT_RED, message);
                    } else if depth && !depth_model {
                        ui.label("The depth effect needs a small model, once:");
                        self.draw_download_button(ui, Downloadable::DepthModel);
                    } else if measuring {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Finding out what is near and far...");
                        });
                    }
                    if self.show_translation {
                        let fingerprint = self.settings.translation.fingerprint();
                        let pages = self.visible_pages();
                        // The scroll view can show many slices at once: one line for them all,
                        // and a row only for a slice that failed.
                        let compact = self.spread_mode == SpreadMode::Scroll
                            && !self.guided
                            && pages.len() > 1;
                        let mut rows = pages.clone();
                        if compact {
                            let mut waiting = 0;
                            let mut balloons = 0;
                            let mut untouched = 0;
                            let mut failed = None;
                            for &page in &pages {
                                match self.translations.get(&(page, fingerprint.clone())) {
                                    None => waiting += 1,
                                    Some(Ok(t)) => {
                                        balloons += t.bubbles.len();
                                        untouched += usize::from(t.untouched);
                                    }
                                    Some(Err(_)) => failed = failed.or(Some(page)),
                                }
                            }
                            ui.horizontal(|ui| {
                                if waiting > 0 {
                                    ui.spinner();
                                    ui.label(format!(
                                        "Translating {waiting} of {} pages in view...",
                                        pages.len()
                                    ));
                                } else if untouched == pages.len() {
                                    ui.label(format!(
                                        "Already in {}",
                                        self.settings.translation.target_language
                                    ));
                                } else {
                                    ui.label(format!(
                                        "{balloons} balloon{} translated to {}",
                                        if balloons == 1 { "" } else { "s" },
                                        self.settings.translation.target_language
                                    ));
                                }
                            });
                            rows = failed.into_iter().collect();
                        }
                        for page in rows {
                            ui.horizontal(|ui| {
                                match self.translations.get(&(page, fingerprint.clone())) {
                                    None => {
                                        ui.spinner();
                                        ui.label(format!("Translating page {}...", page + 1));
                                    }
                                    Some(Ok(t)) if t.untouched => {
                                        ui.label(format!(
                                            "Page {}: already in {}",
                                            page + 1,
                                            self.settings.translation.target_language
                                        ));
                                    }
                                    Some(Ok(t)) => {
                                        ui.label(format!(
                                            "Page {}: {} balloon{} translated to {}",
                                            page + 1,
                                            t.bubbles.len(),
                                            if t.bubbles.len() == 1 { "" } else { "s" },
                                            self.settings.translation.target_language
                                        ));
                                        if ui
                                            .small_button("Retranslate")
                                            .on_hover_text("Translate only this page again")
                                            .clicked()
                                        {
                                            retry_page = Some(page);
                                        }
                                    }
                                    Some(Err(message)) => {
                                        // First, so a long message cannot push it out of reach.
                                        if ui.small_button("Retry").clicked() {
                                            retry_page = Some(page);
                                        }
                                        // The fix is nearly always a setting: one click away.
                                        if message.contains("Settings")
                                            && ui
                                                .small_button("Open Settings")
                                                .on_hover_text(
                                                    "Open the settings this message names",
                                                )
                                                .clicked()
                                        {
                                            open_settings =
                                                Some(if message.contains("Settings > Models") {
                                                    crate::options::Tab::Models
                                                } else {
                                                    crate::options::Tab::Translation
                                                });
                                        }
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(format!(
                                                    "Page {}: {message}",
                                                    page + 1
                                                ))
                                                .color(egui::Color32::LIGHT_RED),
                                            )
                                            .wrap(),
                                        );
                                    }
                                }
                            });
                        }
                    }
                    if self.show_translation || self.translate_whole {
                        self.draw_translation_progress(ui);
                    }
                });
            });
        if let Some(page) = retry_page {
            self.retry_translation(page);
        }
        if let Some(tab) = open_settings {
            self.settings_tab = tab;
            self.show_settings = true;
        }
    }

    /// How many panels of the visible pages are clear.
    fn draw_cover_status(&self, ui: &mut egui::Ui) {
        let (mut clear, mut all) = (0, 0);
        for (page, panels) in self.panels_on_screen() {
            let Some(panels) = panels else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!(
                        "Detecting panels ({})...",
                        self.settings.detector.label()
                    ));
                });
                return;
            };
            clear += self.progress.clear(page, panels);
            all += panels;
        }
        ui.label(format!("Panel {clear} / {all}"));
    }

    /// How far translating ahead (or the whole comic) has come.
    fn draw_translation_progress(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let visible = self.visible_pages();
            let working = self
                .translating
                .iter()
                .map(|(page, _)| *page)
                .find(|page| !visible.contains(page));
            let paused = self.translating_ahead_paused();
            let text = match working {
                _ if paused => " · paused after errors".to_owned(),
                Some(page) => format!(" · working on page {}", page + 1),
                None => String::new(),
            };
            ui.weak(format!(
                "{} of {} pages translated{text}",
                self.translated_count(),
                self.total_pages
            ));
            if !paused {
                self.draw_whole_comic_button(ui);
            } else if ui.small_button("Continue").clicked() {
                self.forget_failed_translations();
            }
        });
    }

    fn draw_whole_comic_button(&mut self, ui: &mut egui::Ui) {
        if self.settings.translation.engine.is_free_web() {
            // These services block whoever sends them entire comics.
            return;
        }
        if self.translated_count() >= self.total_pages {
            self.translate_whole = false;
        } else if self.translate_whole {
            if ui
                .small_button("Stop")
                .on_hover_text("Stop translating the whole comic; finished pages are kept")
                .clicked()
            {
                self.translate_whole = false;
            }
        } else if ui
            .small_button("Translate whole comic")
            .on_hover_text("Works through every page in the background and keeps the result")
            .clicked()
        {
            self.translate_whole = true;
        }
    }

    /// Toolbar menu next to "Translate".
    fn draw_translation_menu(&mut self, ui: &mut egui::Ui) {
        let total = self.total_pages;
        if total == 0 {
            ui.label("Open a comic to translate it.");
        } else {
            ui.label(format!(
                "{} of {total} pages translated to {}",
                self.translated_count(),
                self.settings.translation.target_language
            ));
            self.draw_whole_comic_button(ui);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Translate page");
                self.retranslate_page = self.retranslate_page.clamp(1, total);
                ui.add(egui::DragValue::new(&mut self.retranslate_page).range(1..=total));
                if ui
                    .button("again")
                    .on_hover_text("All other pages keep their translation")
                    .clicked()
                {
                    self.show_translation = true;
                    self.retry_translation(self.retranslate_page - 1);
                    ui.close();
                }
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label("Pages to translate ahead:");
            ui.add(egui::DragValue::new(&mut self.settings.translate_ahead).range(0..=200));
        });
        if self.settings.translation.engine.is_free_web() {
            ui.weak("The free web translators work one page ahead at most.");
        }
    }

    /// Recently read comics; a click reopens one where reading stopped (and returns true).
    fn draw_history(&mut self, ui: &mut egui::Ui, most: usize) -> bool {
        let mut open = None;
        let mut forget = None;
        for (i, entry) in self.history.entries.iter().take(most).enumerate() {
            ui.horizontal(|ui| {
                let is_open = self.current_file.as_ref() == Some(&entry.path);
                if ui
                    .add_enabled(!is_open, egui::Button::new("x").small())
                    .on_hover_text("Remove from the history")
                    .clicked()
                {
                    forget = Some(i);
                }
                let mut label = format!("{}   (page {}", entry.name(), entry.page + 1);
                if entry.total_pages > 0 {
                    label += &format!(" of {}", entry.total_pages);
                }
                label.push(')');
                let button = ui
                    .button(label)
                    .on_hover_text(entry.path.display().to_string());
                if button.hovered() && !is_open {
                    self.shelf.point_at(&entry.path, entry.page);
                }
                if button.clicked() {
                    let renamed = (!entry.path.exists())
                        .then(|| identity::renamed_to(&entry.path, &entry.id))
                        .flatten();
                    open = Some((renamed.unwrap_or_else(|| entry.path.clone()), entry.page));
                }
            });
        }
        if let Some(i) = forget {
            self.history.forget(i);
            self.save_state();
        }
        let Some((path, page)) = open else {
            return false;
        };
        if self.current_file.as_ref() != Some(&path) {
            self.open_file_at(path, page);
        }
        true
    }

    /// The chapters marked in the comic; a click goes there.
    fn draw_contents(&mut self, ui: &mut egui::Ui) {
        let mut target = None;
        egui::ScrollArea::vertical()
            .max_height(400.0)
            .show(ui, |ui| {
                for (page, name) in &self.bookmarks {
                    let entry = ui.button(format!("{name}   (page {})", page + 1));
                    if entry.hovered()
                        && let Some(path) = &self.current_file
                    {
                        self.shelf.point_at(path, self.normalize_page(*page));
                    }
                    if entry.clicked() {
                        target = Some(*page);
                    }
                }
            });
        if let Some(page) = target {
            self.turn_to_page(page);
        }
    }

    /// Offers the next comic once the reader tries to go on after the last page.
    fn draw_end_note(&mut self, ctx: &egui::Context) {
        if !self.past_the_end
            || self.overview.is_open()
            || self.library.is_open()
            || self.dialog_open()
        {
            return;
        }
        let mut open = false;
        egui::Area::new(egui::Id::unique("end_of_comic"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -70.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let Some((path, _)) = &self.next_comic else {
                            ui.label("This is the last page.");
                            return;
                        };
                        let name = path.file_stem().unwrap_or_default().to_string_lossy();
                        ui.label("This is the last page.");
                        open = ui
                            .button(format!(
                                "Next: {name} ({})",
                                hotkeys::primary_label(Action::NextComic)
                            ))
                            .clicked();
                    });
                });
            });
        if open {
            self.open_next_comic();
        }
    }

    fn draw_panel_map(&mut self, ui: &mut egui::Ui) {
        let now = Self::now(ui.ctx());
        ui.horizontal(|ui| {
            ui.strong("Panel map");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("x")
                    .on_hover_text("Hide panel map (P)")
                    .clicked()
                {
                    self.show_panel_map = false;
                }
            });
        });
        let mut detector = self.settings.detector;
        egui::ComboBox::from_id_salt("map_detector")
            .selected_text(detector.label())
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for kind in DetectorKind::ALL {
                    ui.selectable_value(&mut detector, kind, kind.label())
                        .on_hover_text(kind.description());
                }
            });
        if detector != self.settings.detector {
            self.settings.detector = detector;
            self.pending_stop = Some(StopTarget::First);
        }
        if let Some(pack) = detector.pack()
            && !pack.is_installed()
        {
            self.draw_download_button(ui, Downloadable::Detector(detector));
        }
        ui.label(
            egui::RichText::new(
                "Click a panel to read it, or outside the panels for the whole page.",
            )
            .small()
            .weak(),
        );
        ui.separator();

        let pages = if self.guided {
            vec![self.current_page]
        } else {
            self.visible_pages()
        };
        let mut picked = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for page in pages {
                if let Some(pick) = self.draw_map_page(ui, page) {
                    picked = Some((page, pick));
                }
                ui.add_space(8.0);
            }
        });
        // The empty space under the map counts as outside the panels too.
        let below = ui.available_size();
        if below.y > 1.0
            && ui
                .allocate_response(below, egui::Sense::click())
                .on_hover_text("Show the whole page")
                .clicked()
        {
            picked = Some((self.current_page, MapPick::WholePage));
        }
        match picked {
            Some((page, MapPick::Panel(stop))) => self.pick_stop(page, stop, now),
            Some((_, MapPick::WholePage)) => self.show_whole_page(now),
            None => {}
        }
    }

    /// Puts the chosen colour filter over what has been painted in `area`.
    fn filter_colors(&self, painter: &egui::Painter, area: egui::Rect) {
        self.color_filters.apply(
            painter,
            area,
            self.settings.color_filter,
            self.settings.color_filter_strength,
        );
    }

    /// Names the filter for a moment after the key changed it.
    fn draw_color_filter_name(&mut self, painter: &egui::Painter, rect: egui::Rect, now: f64) {
        const SHOWN_SECONDS: f64 = 1.5;
        let Some(changed) = self.color_filter_changed else {
            return;
        };
        let left = changed + SHOWN_SECONDS - now;
        if left <= 0.0 {
            self.color_filter_changed = None;
            return;
        }
        let galley = painter.layout_no_wrap(
            self.settings.color_filter.label().to_owned(),
            egui::FontId::proportional(18.0),
            egui::Color32::WHITE,
        );
        let label = egui::Align2::CENTER_TOP
            .anchor_size(rect.center_top() + egui::vec2(0.0, 24.0), galley.size());
        painter.rect_filled(
            label.expand2(egui::vec2(12.0, 6.0)),
            6.0,
            egui::Color32::from_black_alpha(200),
        );
        painter.galley(label.min, galley, egui::Color32::WHITE);
        painter
            .ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(left));
    }

    /// The choice of colour filter, in Settings (with descriptions) and in the toolbar menu.
    fn draw_color_filter_choice(&mut self, ui: &mut egui::Ui, describe: bool) {
        use crate::colorfilter::ColorFilter;
        for filter in ColorFilter::ALL {
            let choice = ui.radio_value(&mut self.settings.color_filter, filter, filter.label());
            if describe {
                ui.indent(("color_filter", filter as u8), |ui| {
                    ui.label(egui::RichText::new(filter.description()).small().weak());
                });
            } else {
                choice.on_hover_text(filter.description());
            }
        }
        ui.add_enabled(
            self.settings.color_filter != ColorFilter::Off,
            percent_slider(&mut self.settings.color_filter_strength),
        );
        if let Some(error) = self.color_filters.error() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Color filters do not work on this computer: {error}"),
            );
        }
    }

    fn draw_pop_settings(&mut self, ui: &mut egui::Ui) {
        let settings = &mut self.settings;
        ui.checkbox(
            &mut settings.bubble_pop,
            format!(
                "Enlarge single speech balloons ({})",
                hotkeys::primary_label(Action::ToggleBubblePop)
            ),
        );
        ui.label(
            egui::RichText::new(
                "The page stays as it is, only the balloon comes forward. On a touch screen a tap \
                 does it, and another tap puts it back. Tab and Shift+Tab go from balloon to \
                 balloon in reading order.",
            )
            .small()
            .weak(),
        );
        ui.add_enabled_ui(settings.bubble_pop, |ui| {
            for trigger in pop::Trigger::ALL {
                ui.radio_value(&mut settings.pop_trigger, trigger, trigger.label());
            }
            ui.add(
                egui::Slider::new(&mut settings.pop_zoom, pop::ZOOM)
                    .fixed_decimals(1)
                    .suffix("x")
                    .text("Size"),
            );
        });
        if !Downloadable::BalloonFinder.is_installed() {
            ui.label("Needs a small model, once:");
            self.draw_download_button(ui, Downloadable::BalloonFinder);
        }
    }

    fn draw_ghost_settings(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(
            &mut self.settings.ghost_panel,
            "Show the next panel faintly beside the current one",
        );
        ui.indent("ghost", |ui| {
            let note = if self.covering() {
                "Off while the spoiler cover is on."
            } else {
                "Grey, in the empty space beside panels that are narrower than the window."
            };
            ui.label(egui::RichText::new(note).small().weak());
            ui.add_enabled(
                self.settings.ghost_panel,
                percent_slider(&mut self.settings.ghost_strength),
            );
        });
    }

    fn draw_cleanup_settings(&mut self, ui: &mut egui::Ui) {
        let note = |ui: &mut egui::Ui, text: &str| {
            ui.indent(text, |ui| {
                ui.label(egui::RichText::new(text).small().weak());
            });
        };
        let cleanup = &mut self.settings.cleanup;
        ui.checkbox(&mut cleanup.crop, "Cut off white borders");
        note(
            ui,
            "Only empty paper goes. Page numbers and dark borders stay.",
        );
        ui.checkbox(&mut cleanup.straighten, "Straighten crooked scans");
        note(
            ui,
            "Up to 3 degrees, by the frames of the panels and the lines of text.",
        );
        ui.checkbox(&mut cleanup.denoise, "Remove noise");
        note(
            ui,
            "Evens out grain and JPEG compression, but not across lines.",
        );
        ui.checkbox(&mut cleanup.upscale, "Enlarge pages with a low resolution");
        note(
            ui,
            "Pages less than 1100 pixels wide get sharper lines and lettering from a small model. \
             The files stay as they are.",
        );
        if cleanup.upscale && !Downloadable::Upscaler.is_installed() {
            self.draw_download_button(ui, Downloadable::Upscaler);
        }
        self.draw_retouch_error(ui);
    }

    fn draw_colorize_settings(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(
            &mut self.settings.cleanup.colorize,
            "Color black-and-white pages",
        );
        ui.label(
            egui::RichText::new(
                "A model on this computer guesses the colors, so the same coat can be blue on \
                 one page and red on the next. Pages with colors stay as they are.",
            )
            .small()
            .weak(),
        );
        if self.settings.cleanup.colorize && !Downloadable::Colorizer.is_installed() {
            self.draw_download_button(ui, Downloadable::Colorizer);
        }
        self.draw_retouch_error(ui);
    }

    fn draw_retouch_error(&self, ui: &mut egui::Ui) {
        if let Some(message) = &self.retouch_error {
            ui.colored_label(egui::Color32::LIGHT_RED, message);
        }
    }

    fn draw_effects_menu(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.settings.bubble_pop, "Bubble pop")
            .on_hover_text(format!(
                "Enlarges the speech balloon you point at or tap ({})",
                hotkeys::primary_label(Action::ToggleBubblePop)
            ));
        ui.checkbox(&mut self.settings.cover_unread, "Spoiler cover")
            .on_hover_text(
                "Keep the page whole, but hide panels until you step forward to them. \
                 Off in the Scroll view.",
            );
        ui.checkbox(&mut self.settings.depth_effect, "Depth effect")
            .on_hover_text("Characters shift against the background as you move the mouse");
        if Downloadable::Colorizer.is_installed() {
            ui.checkbox(
                &mut self.settings.cleanup.colorize,
                "Color black-and-white pages",
            );
        }
        ui.separator();
        if ui
            .selectable_label(self.clip_mode, "Make a clip...")
            .on_hover_text(format!(
                "Click a few panels to make an animated GIF or a video of them ({})",
                hotkeys::primary_label(Action::ToggleClip)
            ))
            .clicked()
        {
            self.toggle_clip();
            ui.close();
        }
        ui.separator();
        self.draw_color_filter_choice(ui, false);
    }

    /// Draws one page with its numbered stops; returns what the user clicked.
    fn draw_map_page(&self, ui: &mut egui::Ui, page: usize) -> Option<MapPick> {
        let Some(tex) = self.textures.get(&page) else {
            ui.label(format!("Page {}: loading...", page + 1));
            return None;
        };
        let width = ui.available_width();
        let size = fit_size(tex.size_vec2(), egui::vec2(width, width * 2.0));
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let painter = ui.painter_at(rect);
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(tex.id(), rect, uv, egui::Color32::WHITE);
        if self.show_translation {
            self.draw_page_translation(&painter, page, rect, 2.0);
        }
        self.cover_unread(&painter, page, rect, None);
        self.filter_colors(&painter, rect);

        let Some(stops) = self.stops_for(page) else {
            painter.rect_filled(rect, 0.0, MAP_DIM);
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Detecting panels...",
                egui::FontId::proportional(14.0),
                egui::Color32::WHITE,
            );
            return None;
        };

        let pointer = response.hover_pos();
        let to_page = |pos: egui::Pos2| {
            (
                (pos.x - rect.left()) / rect.width(),
                (pos.y - rect.top()) / rect.height(),
            )
        };
        let hovered = pointer.and_then(|p| {
            let (x, y) = to_page(p);
            guided::stop_at(&stops, x, y)
        });
        let active = match self.guided_place {
            guided::Place::Panel(i)
                if self.guided && !self.whole_page && page == self.current_page =>
            {
                Some(i)
            }
            _ => None,
        };

        if let Some(active) = active.and_then(|i| stops.get(i)) {
            dim_outside(&painter, rect, active.on_screen(rect));
        }
        for (i, stop) in stops.iter().enumerate() {
            let r = stop.on_screen(rect).shrink(1.0);
            if hovered == Some(i) {
                painter.rect_filled(
                    r,
                    0.0,
                    egui::Color32::from_rgba_unmultiplied(255, 170, 40, 50),
                );
            }
            painter.rect_stroke(
                r,
                0.0,
                egui::Stroke::new(3.0, egui::Color32::BLACK),
                egui::StrokeKind::Inside,
            );
            painter.rect_stroke(
                r,
                0.0,
                egui::Stroke::new(1.5, egui::Color32::WHITE),
                egui::StrokeKind::Inside,
            );
            let badge = r.left_top() + egui::vec2(11.0, 11.0);
            painter.circle_filled(badge, 9.0, egui::Color32::from_black_alpha(200));
            painter.text(
                badge,
                egui::Align2::CENTER_CENTER,
                (i + 1).to_string(),
                egui::FontId::proportional(11.0),
                egui::Color32::WHITE,
            );
        }
        if let Some(active) = active.and_then(|i| stops.get(i)) {
            painter.rect_stroke(
                active.on_screen(rect),
                0.0,
                egui::Stroke::new(3.0, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        let (pick, hint) = match hovered {
            Some(i) => (
                MapPick::Panel(i),
                format!("Page {}, panel {}", page + 1, i + 1),
            ),
            None => (MapPick::WholePage, "Show the whole page".to_owned()),
        };
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(hint)
            .clicked()
            .then_some(pick)
    }

    /// Download buttons for the offline translator chosen in Settings.
    fn draw_offline_translator_downloads(&mut self, ui: &mut egui::Ui) {
        use crate::translate::offline::OfflinePack;
        let engine = self.settings.translation.engine;
        if !engine.is_offline() {
            return;
        }
        let packs: Vec<OfflinePack> = match engine.single_pack() {
            Some(pack) => vec![pack],
            None => OfflinePack::all_opus().collect(),
        };
        let note = match engine {
            Engine::OpusMt => {
                "OPUS-MT: one small model per language pair, the fastest and the most literal. Other pairs \
                 go through English (Polish to German uses pl-en, then en-de)."
            }
            Engine::Nllb => {
                "NLLB-200 (Meta, non-commercial licence): 200 languages in any direction."
            }
            Engine::M2m100 => "M2M100 (Meta, MIT): 100 languages in any direction.",
            Engine::EuroLlm => {
                "EuroLLM: a small LLM for the EU languages, run with the built-in llama.cpp."
            }
            Engine::Gemma3Local => {
                "Gemma 3 1B: Google's smallest Gemma, any language, built-in llama.cpp. Google's \
                 Gemma terms of use apply."
            }
            _ => "Hy-MT2 (Tencent): a translation model for 33 languages, built-in llama.cpp.",
        };
        ui.label(egui::RichText::new(note).small());
        egui::Grid::new("offline_translators")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for pack in packs {
                    ui.label(pack.label());
                    let item = Downloadable::Translator(pack);
                    if item.is_installed() {
                        ui.label(egui::RichText::new("Downloaded").small().weak());
                    } else {
                        self.draw_download_button(ui, item);
                    }
                    ui.end_row();
                }
            });
    }

    fn draw_download_button(&mut self, ui: &mut egui::Ui, item: Downloadable) {
        let megabytes = item.megabytes();
        match self.downloads.get(&item) {
            Some(DownloadState::Running { received, total }) => {
                ui.add(
                    egui::ProgressBar::new(*received as f32 / (*total).max(1) as f32)
                        .text(format!("Downloading {megabytes} MB..."))
                        .animate(true),
                );
            }
            state => {
                if let Some(DownloadState::Failed(message)) = state {
                    ui.colored_label(egui::Color32::LIGHT_RED, message);
                }
                let sources: Vec<String> = item.packs().iter().map(|p| p.url()).collect();
                if ui
                    .button(format!("Download ({megabytes} MB)"))
                    .on_hover_text(sources.join("\n"))
                    .clicked()
                {
                    self.start_download(item);
                }
            }
        }
    }

    fn start_download(&mut self, item: Downloadable) {
        self.downloads.insert(
            item,
            DownloadState::Running {
                received: 0,
                total: item.bytes(),
            },
        );
        self.analyzer.download(item);
    }

    fn draw_model_list(&mut self, ui: &mut egui::Ui) {
        let running = |state: &DownloadState| matches!(state, DownloadState::Running { .. });
        let busy = self.downloads.values().any(running);
        if let Some(item) = self.model_list.show(ui, &self.settings, busy) {
            self.start_download(item);
        }
        let active: Vec<Downloadable> = self.downloads.keys().copied().collect();
        for item in active {
            self.draw_download_button(ui, item);
        }
    }

    fn draw_xray_settings(&mut self, ui: &mut egui::Ui) {
        use crate::xray::Lookup;
        let mut fetch = None;
        let lists = &self.model_lists;
        let x = &mut self.settings.xray;
        let t = &mut self.settings.translation;
        egui::Grid::new("xray_grid")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label("Describe with:")
                    .on_hover_text("A vision model names and describes what you clicked.");
                let before = x.describer;
                egui::ComboBox::from_id_salt("xray_describer")
                    .width(250.0)
                    .truncate()
                    .selected_text(x.describer.label())
                    .show_ui(ui, |ui| {
                        for reader in Reader::ALL.into_iter().filter(|r| r.has_model()) {
                            ui.selectable_value(&mut x.describer, reader, reader.label());
                        }
                    });
                if before != x.describer {
                    x.model = x.describer.default_model().into();
                }
                ui.end_row();

                if let Some(source) = x.describer.model_source() {
                    ui.label("Model:");
                    if model_picker(
                        ui,
                        "xray_model",
                        &mut x.model,
                        x.describer.suggested_models(),
                        lists.get(&source),
                    ) {
                        fetch = Some(source);
                    }
                    ui.end_row();
                }

                ui.label("Look it up on:");
                egui::ComboBox::from_id_salt("xray_lookup")
                    .selected_text(x.lookup.label())
                    .show_ui(ui, |ui| {
                        for lookup in Lookup::ALL {
                            ui.selectable_value(&mut x.lookup, lookup, lookup.label());
                        }
                    });
                ui.end_row();

                if x.describer == Reader::OpenAiCompatible {
                    ui.label("Server URL:");
                    ui.add(egui::TextEdit::singleline(&mut t.openai_base_url).desired_width(260.0))
                        .on_hover_text("Shared with the translation settings.");
                    ui.end_row();
                }
                let key_row = |ui: &mut egui::Ui, label: &str, key: &mut String, env: &str| {
                    ui.label(label);
                    ui.add(
                        egui::TextEdit::singleline(key)
                            .password(true)
                            .hint_text(format!("or set {env}")),
                    );
                    ui.end_row();
                };
                if x.describer == Reader::Claude || x.lookup == Lookup::ClaudeWebSearch {
                    key_row(
                        ui,
                        "Anthropic API key:",
                        &mut t.keys.claude,
                        "ANTHROPIC_API_KEY",
                    );
                }
                if x.describer == Reader::Gemini || x.lookup == Lookup::GoogleViaGemini {
                    key_row(ui, "Gemini API key:", &mut t.keys.gemini, "GEMINI_API_KEY");
                }
                if x.lookup == Lookup::Brave {
                    key_row(
                        ui,
                        "Brave Search key:",
                        &mut x.brave_key,
                        "BRAVE_SEARCH_API_KEY",
                    );
                }
            });
        if let Some(source) = fetch {
            self.fetch_models(source, ui.ctx());
        }
        ui.label(
            egui::RichText::new(format!(
                "Press X (or the X-ray button), then click anything in the picture, or drag over an area to ask about everything in it ({CTRL}+drag pans). Free and local: Ollama \
                 with a vision model (gemma3, qwen2.5vl) plus Wikipedia. Google's own search API no longer \
                 takes new users, so Google results come through Gemini's Google Search tool. The card \
                 always has a link that opens the search in your browser. Keys are shared with Translation.",
            ))
            .small()
            .weak(),
        );
    }

    fn draw_translation_settings(&mut self, ui: &mut egui::Ui) {
        let mut fetch = None;
        let base_url_before = self.settings.translation.openai_base_url.clone();
        let t = &mut self.settings.translation;
        let lists = &self.model_lists;
        egui::Grid::new("translation_grid")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label("Translate into:");
                egui::ComboBox::from_id_salt("target_language")
                    .selected_text(&t.target_language)
                    .show_ui(ui, |ui| {
                        for (name, _, _) in translate::LANGUAGES {
                            if translate::READ_ONLY_LANGUAGES.contains(name) {
                                continue;
                            }
                            ui.selectable_value(&mut t.target_language, name.to_string(), *name);
                        }
                    });
                ui.end_row();

                ui.label("Read balloons with:")
                    .on_hover_text("Finds each balloon and transcribes its text.");
                let before = t.reader;
                egui::ComboBox::from_id_salt("reader")
.width(250.0)
.truncate()
                    .selected_text(t.reader.label())
                    .show_ui(ui, |ui| {
                        for reader in Reader::ALL {
                            ui.selectable_value(&mut t.reader, reader, reader.label());
                        }
                    });
                if before != t.reader {
                    t.reader_model = t.reader.default_model().into();
                    if t.reader == Reader::LocalManga && t.engine == Engine::SameAsReader {
                        t.engine = Engine::OpenAiCompatible;
                        t.engine_model = Engine::OpenAiCompatible.default_model().into();
                    }
                }
                ui.end_row();

                if let Some(source) = t.reader.model_source() {
                    ui.label("Reader model:");
                    if model_picker(
                        ui,
                        "reader_model",
                        &mut t.reader_model,
                        t.reader.suggested_models(),
                        lists.get(&source),
                    ) {
                        fetch = Some(source);
                    }
                    ui.end_row();
                }

                ui.label("Translate with:");
                let before = t.engine;
                egui::ComboBox::from_id_salt("engine")
.width(250.0)
.truncate()
                    .selected_text(t.engine.label())
                    .show_ui(ui, |ui| {
                        for engine in Engine::ALL {
                            if engine == Engine::SameAsReader && t.reader == Reader::LocalManga {
                                continue;
                            }
                            ui.selectable_value(&mut t.engine, engine, engine.label());
                        }
                    });
                if before != t.engine {
                    t.engine_model = t.engine.default_model().into();
                }
                ui.end_row();

                if t.needs_source_language() {
                    ui.label("Comic language:")
                        .on_hover_text("The offline reader and translators use it. Set it if detection gets it wrong.");
                    let auto = "Detect automatically";
                    let selected = if translate::iso_code(&t.source_language).is_some() {
                        t.source_language.clone()
                    } else {
                        auto.to_string()
                    };
                    egui::ComboBox::from_id_salt("source_language")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut t.source_language, String::new(), auto);
                            for (name, _, _) in translate::LANGUAGES {
                                ui.selectable_value(
                                    &mut t.source_language,
                                    name.to_string(),
                                    *name,
                                );
                            }
                        });
                    ui.end_row();
                }

                if let Some(source) = t.engine.model_source() {
                    ui.label("Translation model:");
                    if model_picker(
                        ui,
                        "engine_model",
                        &mut t.engine_model,
                        t.engine.suggested_models(),
                        lists.get(&source),
                    ) {
                        fetch = Some(source);
                    }
                    ui.end_row();
                }

                let uses = |r: Reader, e: Engine| t.reader == r || t.engine == e;
                if uses(Reader::OpenAiCompatible, Engine::OpenAiCompatible) {
                    ui.label("Server URL:");
                    ui.vertical(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut t.openai_base_url).desired_width(260.0),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.set_max_width(300.0);
                            for (name, url) in translate::OPENAI_COMPATIBLE_PRESETS {
                                if ui.small_button(*name).on_hover_text(*url).clicked() {
                                    t.openai_base_url = url.to_string();
                                }
                            }
                        });
                    });
                    ui.end_row();
                }
                if t.engine == Engine::LibreTranslate {
                    ui.label("LibreTranslate URL:");
                    ui.add(
                        egui::TextEdit::singleline(&mut t.libretranslate_url).desired_width(260.0),
                    );
                    ui.end_row();
                }
                let key_row = |ui: &mut egui::Ui, label: &str, key: &mut String, env: &str| {
                    ui.label(label);
                    ui.add(
                        egui::TextEdit::singleline(key)
                            .password(true)
                            .hint_text(format!("or set {env}")),
                    );
                    ui.end_row();
                };
                if uses(Reader::Claude, Engine::Claude) {
                    key_row(
                        ui,
                        "Anthropic API key:",
                        &mut t.keys.claude,
                        "ANTHROPIC_API_KEY",
                    );
                }
                if uses(Reader::Gemini, Engine::Gemini) {
                    key_row(ui, "Gemini API key:", &mut t.keys.gemini, "GEMINI_API_KEY");
                }
                if uses(Reader::OpenAiCompatible, Engine::OpenAiCompatible) {
                    key_row(
                        ui,
                        "Server API key:",
                        &mut t.keys.openai,
                        "OPENAI_API_KEY for api.openai.com",
                    );
                }
                if t.engine == Engine::DeepL {
                    key_row(ui, "DeepL API key:", &mut t.keys.deepl, "DEEPL_API_KEY");
                }
                if t.engine == Engine::GoogleCloud {
                    key_row(
                        ui,
                        "Google Cloud API key:",
                        &mut t.keys.google,
                        "GOOGLE_TRANSLATE_API_KEY",
                    );
                }
                if t.engine == Engine::LibreTranslate {
                    key_row(
                        ui,
                        "LibreTranslate key (optional):",
                        &mut t.keys.libretranslate,
                        "LIBRETRANSLATE_API_KEY",
                    );
                }
            });

        if self.settings.translation.engine.is_free_web() {
            let note = if self.settings.translation.engine == Engine::MyMemory {
                "Sends the balloons' text to MyMemory, which translates about 5,000 characters a day \
                 for free."
            } else {
                "Sends the balloons' text to the service the browser's page translation uses. It is \
                 unofficial: it can stop working or refuse requests for a while."
            };
            ui.weak(format!(
                "{note} To stay within its limits, only the page you read and the next one are translated."
            ));
        }
        if self.settings.translation.reader == Reader::LocalManga {
            for (item, name, note) in [
                (
                    Downloadable::OfflineReader,
                    "Offline reader",
                    "Polish, English, German, French and other Latin-script languages, Russian, \
                     Ukrainian, Korean and Chinese (PaddleOCR).",
                ),
                (
                    Downloadable::MangaReader,
                    "Japanese add-on",
                    "Only needed for comics in Japanese (Manga OCR).",
                ),
            ] {
                let installed = item.is_installed();
                let state = if installed { " (downloaded)" } else { "" };
                ui.label(egui::RichText::new(format!("{name}{state}: {note}")).small());
                if !installed {
                    self.draw_download_button(ui, item);
                }
            }
        }
        self.draw_offline_translator_downloads(ui);
        if self.settings.translation.openai_base_url != base_url_before {
            self.model_lists.remove(&ModelSource::OpenAiCompatible);
        }
        if let Some(source) = fetch {
            self.fetch_models(source, ui.ctx());
        }
        ui.label(
            egui::RichText::new(
                "Free and local: Ollama with gemma3 or qwen2.5vl as the reader (or the offline \
                 reader) and any of the offline translators, which handle \
                 many languages. The Refresh \
                 button lists the models your key or server offers. Translations are cached per comic, \
                 so each page is only sent once. Keys are stored in config/paneltrail_state.json.",
            )
            .small()
            .weak(),
        );
    }

    /// Where the guided view has to be on for a change to show.
    fn draw_pacing_settings(&mut self, ui: &mut egui::Ui) {
        if self.total_pages > 0 && !self.guided {
            let start = format!(
                "Start the guided view to see the changes ({})",
                hotkeys::primary_label(Action::ToggleGuided)
            );
            if ui.button(start).clicked() {
                self.enter_guided();
            }
        }
        ui.label("Pacing:");
        let before = (self.settings.guided_pacing, self.settings.regroup_panels);
        for pacing in guided::Pacing::ALL {
            ui.radio_value(&mut self.settings.guided_pacing, pacing, pacing.label());
            ui.indent(("pacing", pacing as u8), |ui| {
                ui.label(egui::RichText::new(pacing.description()).small().weak());
            });
        }
        ui.add_enabled(
            self.settings.guided_pacing.has_overview(),
            egui::Checkbox::new(
                &mut self.settings.regroup_panels,
                "Read small panels together and tall ones in two halves",
            ),
        );
        if before != (self.settings.guided_pacing, self.settings.regroup_panels) {
            // The stops are different ones now.
            self.pending_stop = Some(StopTarget::First);
        }
    }

    fn draw_detector_settings(&mut self, ui: &mut egui::Ui) {
        let before = self.settings.detector;
        for kind in DetectorKind::ALL {
            ui.radio_value(&mut self.settings.detector, kind, kind.label());
            ui.indent(("detector", kind as u8), |ui| {
                ui.label(egui::RichText::new(kind.description()).small().weak());
                if let Some(pack) = kind.pack() {
                    if pack.is_installed() {
                        ui.label(egui::RichText::new("Downloaded").small());
                    } else {
                        self.draw_download_button(ui, Downloadable::Detector(kind));
                    }
                }
                if kind == DetectorKind::CustomYolo {
                    ui.horizontal(|ui| {
                        let label = self
                            .settings
                            .custom_model
                            .as_ref()
                            .map_or("No file chosen".to_string(), |p| p.display().to_string());
                        ui.label(egui::RichText::new(label).small());
                        if ui.small_button("Choose...").clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("ONNX model", &["onnx", "ort"])
                                .pick_file()
                        {
                            self.settings.custom_model = Some(path);
                            self.redetect(DetectorKind::CustomYolo);
                        }
                    });
                }
            });
        }
        if before != self.settings.detector {
            self.pending_stop = Some(StopTarget::First);
        }
    }

    fn draw_extraction_settings(&mut self, ui: &mut egui::Ui) {
        ui.label(
            egui::RichText::new(
                "Press E (or Extract) and click objects to cut them out with MobileSAM; they collect \
                 in the cut-outs window, where you can arrange, export, copy or open them in your \
                 image editor.",
            )
            .small(),
        );
        let item = Downloadable::Segmenter;
        if item.is_installed() {
            ui.label(egui::RichText::new("MobileSAM downloaded.").small());
        } else {
            self.draw_download_button(ui, item);
        }
    }

    fn draw_library_folder_settings(&mut self, ui: &mut egui::Ui) {
        let mut outcome = library::Outcome::default();
        library::draw_folders(ui, &self.settings.library.folders, &mut outcome);
        self.change_library_folders(ui.ctx(), &outcome);
        if let Some(note) = &self.library.note {
            ui.colored_label(ui.visuals().warn_fg_color, note);
        }
        let by_folder = &mut self.settings.library.by_folder;
        ui.radio_value(by_folder, false, "All comics at once");
        ui.radio_value(by_folder, true, "Folder by folder");
    }

    fn draw_series_settings(&mut self, ui: &mut egui::Ui) {
        let weak = |ui: &mut egui::Ui, text: &str| {
            ui.label(egui::RichText::new(text).small().weak());
        };
        let library = &mut self.settings.library;
        ui.checkbox(
            &mut library.stacks,
            "Put the comics of a series on one stack",
        );
        weak(
            ui,
            "A series is what stands before the number in the file names, as in BIONICLE_01.",
        );
        if !library.stacks {
            return;
        }
        ui.checkbox(
            &mut library.join_names,
            "Join series whose names are written differently",
        );
        weak(
            ui,
            "Black Hood and Black Hood Comics, Topix v2 and v4, CGR and Career Girl Romances. \
             Needs no model.",
        );
        let joins = library.join_names;
        ui.add_enabled_ui(joins, |ui| {
            ui.checkbox(
                &mut library.like_names,
                "Also join names that a small model finds alike",
            );
        });
        weak(
            ui,
            "Asteriks and Asterix, The Smurfs and Les Schtroumpfs. Only series with a single comic are \
             compared, on this computer, and each name once. It can be wrong now and then.",
        );
        if joins && library.like_names {
            if Downloadable::SeriesNames.is_installed() {
                self.library.draw_comparing(ui);
            } else {
                self.draw_download_button(ui, Downloadable::SeriesNames);
            }
        }
        let library = &mut self.settings.library;
        ui.checkbox(
            &mut library.model_names,
            "Use series names that a large language model found",
        );
        weak(
            ui,
            "For Ollama or an online service. The model gets only names from \
             the file names, and only when you press the button. One that runs on this computer, \
             as with Ollama, keeps them here. It can be wrong; \"Forget its names\" undoes it all.",
        );
        if !library.model_names {
            return;
        }
        let mut fetch = None;
        let keys = &mut self.settings.translation;
        egui::Grid::new("series_grid")
            .num_columns(2)
            .spacing([12.0, 8.0])
            .show(ui, |ui| {
                ui.label("Ask:");
                let before = library.namer;
                egui::ComboBox::from_id_salt("series_namer")
                    .width(250.0)
                    .truncate()
                    .selected_text(library.namer.label())
                    .show_ui(ui, |ui| {
                        for reader in Reader::ALL.into_iter().filter(|r| r.has_model()) {
                            ui.selectable_value(&mut library.namer, reader, reader.label());
                        }
                    });
                if before != library.namer {
                    library.namer_model = library.namer.default_model().into();
                }
                ui.end_row();
                if let Some(source) = library.namer.model_source() {
                    ui.label("Model:");
                    if model_picker(
                        ui,
                        "series_model",
                        &mut library.namer_model,
                        library.namer.suggested_models(),
                        self.model_lists.get(&source),
                    ) {
                        fetch = Some(source);
                    }
                    ui.end_row();
                }
                let (label, key) = match library.namer {
                    Reader::Claude => ("Anthropic API key:", &mut keys.keys.claude),
                    Reader::Gemini => ("Gemini API key:", &mut keys.keys.gemini),
                    _ => {
                        ui.label("Server URL:");
                        let url = &mut keys.openai_base_url;
                        ui.add(egui::TextEdit::singleline(url).desired_width(260.0));
                        ui.end_row();
                        ("Server API key:", &mut keys.keys.openai)
                    }
                };
                ui.label(label);
                ui.add(egui::TextEdit::singleline(key).password(true))
                    .on_hover_text("Shared with the translation settings.");
                ui.end_row();
            });
        if let Some(source) = fetch {
            self.fetch_models(source, ui.ctx());
        }
        let settings = &self.settings;
        self.library
            .draw_asking(ui, &settings.library, &settings.translation);
    }

    fn draw_option(&mut self, ui: &mut egui::Ui, item: Item) {
        let settings = &mut self.settings;
        let comfort = &mut settings.comfort;
        let note = |ui: &mut egui::Ui, text: &str| {
            ui.indent(("option_note", item as u8), |ui| {
                ui.label(egui::RichText::new(text).small().weak());
            });
        };
        match item {
            Item::Resume => {
                let mode = &mut settings.resume_mode;
                ui.radio_value(mode, ResumeMode::Prompt, "Ask whether to go on reading");
                ui.radio_value(mode, ResumeMode::Auto, "Open the last comic");
                ui.radio_value(mode, ResumeMode::Off, "Start empty");
            }
            Item::Navigation => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Turn pages with:");
                    let mode = &mut settings.page_nav_mode;
                    ui.radio_value(mode, PageNavMode::ClickZones, "Click zones");
                    ui.radio_value(mode, PageNavMode::ArrowButtons, "Arrow buttons");
                });
            }
            Item::Zoom => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Zoom sensitivity:");
                    ui.add(
                        egui::Slider::new(&mut settings.zoom_sensitivity, 0.25..=3.0)
                            .step_by(0.05)
                            .suffix("x"),
                    );
                });
            }
            Item::Pan => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Move the page with:");
                    let mode = &mut settings.pan_mode;
                    ui.radio_value(mode, PanMode::CtrlDrag, format!("{CTRL} + mouse drag"));
                    ui.radio_value(mode, PanMode::Drag, "Mouse drag");
                });
            }
            Item::Glide => {
                ui.checkbox(
                    &mut comfort.smooth,
                    "Moving and zooming a page slows down softly",
                );
            }
            Item::EdgeStop => {
                ui.checkbox(
                    &mut comfort.edge_stop,
                    "Scrolling stops at the edge of a zoomed-in page",
                );
                note(
                    ui,
                    "Rest the wheel for a moment, then scroll on to turn the page.",
                );
            }
            Item::MiddleZoom => {
                ui.checkbox(
                    &mut comfort.middle_zoom,
                    "The middle mouse button zooms in on a spot, and back out",
                );
            }
            Item::Slider => {
                ui.checkbox(&mut settings.always_show_slider, "Always show the slider");
                ui.checkbox(
                    &mut settings.accordion,
                    "Fan the pages out like a deck of cards",
                );
            }
            Item::SliderWheel => {
                ui.checkbox(
                    &mut comfort.slider_wheel,
                    "The wheel over the slider moves by single pages",
                );
                note(ui, "A click opens the page that was picked with the wheel.");
            }
            Item::AutoHide => {
                ui.checkbox(
                    &mut comfort.auto_hide,
                    "Hide the toolbar and the pointer after 2 seconds of rest",
                );
                note(
                    ui,
                    "Once this window is closed. The toolbar slides in when the pointer nears the \
                     upper edge.",
                );
            }
            Item::ThumbMenu => {
                ui.checkbox(
                    &mut comfort.thumb_menu,
                    "Holding a finger on the page opens a menu around it",
                );
                note(ui, "Off, it goes back by one panel in the guided view.");
            }
            Item::Keys => {
                ui.label(
                    egui::RichText::new(format!(
                        "{} turns a page that was scanned on its side. {}+Left goes back to the \
                         page you jumped from.",
                        hotkeys::primary_label(Action::TurnPage),
                        hotkeys::ALT
                    ))
                    .small()
                    .weak(),
                );
                if ui.button("All shortcuts...").clicked() {
                    self.show_settings = false;
                    self.show_about = true;
                }
            }
            Item::Colors => self.draw_color_filter_choice(ui, true),
            Item::Cleanup => self.draw_cleanup_settings(ui),
            Item::Colorize => self.draw_colorize_settings(ui),
            Item::Cover => self.draw_cover_settings(ui),
            Item::Depth => self.draw_depth_settings(ui),
            Item::BubblePop => self.draw_pop_settings(ui),
            Item::Pacing => self.draw_pacing_settings(ui),
            Item::Ghost => self.draw_ghost_settings(ui),
            Item::NextArrow => {
                ui.checkbox(
                    &mut comfort.next_arrow,
                    "Arrow to the next panel in unusual layouts",
                );
                note(
                    ui,
                    "Where the next panel is not the one beside or the first below.",
                );
            }
            Item::Detector => self.draw_detector_settings(ui),
            Item::Translation => self.draw_translation_settings(ui),
            Item::LibraryFolder => self.draw_library_folder_settings(ui),
            Item::Series => self.draw_series_settings(ui),
            Item::ReadingRow => {
                ui.checkbox(
                    &mut comfort.reading_row,
                    "Show them at the top of the library",
                );
                note(ui, "Up to five that were begun but not finished.");
            }
            Item::Extraction => self.draw_extraction_settings(ui),
            Item::Xray => self.draw_xray_settings(ui),
            Item::Models => self.draw_model_list(ui),
        }
    }

    /// The window stands beside the page, which shows every change at once.
    fn draw_settings_window(&mut self, ctx: &egui::Context, window: egui::Rect) {
        if !self.show_settings {
            // Closed by a key: the page gets its room back.
            self.settings_search.clear();
            self.settings_place = None;
            return;
        }

        const SIZE: egui::Vec2 = egui::vec2(540.0, 560.0);
        let mut open = self.show_settings;
        let mut close_clicked = false;
        let corner = egui::pos2(window.right() - SIZE.x - 30.0, window.top() + 60.0);
        let room = window.height() - 150.0;

        let shown = egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_pos(corner.max(window.min))
            .default_size(egui::vec2(SIZE.x, SIZE.y.min(room)))
            .min_size([420.0, 260.0])
            .max_height(room.max(260.0))
            .show(ctx, |ui| {
                egui::Panel::bottom("settings_buttons").show(ui, |ui| {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Reset Defaults").clicked() {
                            self.settings = AppSettings::default();
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let close =
                                format!("Close ({})", hotkeys::primary_label(Action::Escape));
                            close_clicked = ui.button(close).clicked();
                        });
                    });
                });
                let searching = options::is_searching(&self.settings_search);
                let found = options::search(&self.settings_search);
                egui::Panel::left("settings_tabs")
                    .resizable(false)
                    .exact_size(124.0)
                    .show(ui, |ui| self.draw_settings_tabs(ui, searching, &found));
                let frame = egui::Frame::NONE.inner_margin(egui::Margin {
                    left: 10,
                    ..Default::default()
                });
                egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                    // Every tab keeps its own place.
                    let place = (!searching).then_some(self.settings_tab as u8);
                    egui::ScrollArea::vertical()
                        .id_salt(("settings_options", place))
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            let tab = self.settings_tab;
                            let shown = found.iter().filter(|e| searching || e.tab == tab);
                            self.draw_options(ui, shown.copied(), searching);
                        });
                });
            });

        self.show_settings &= open && !close_clicked;
        self.settings_place = shown.map(|shown| shown.response.rect);
        if !self.show_settings {
            self.settings_search.clear();
            self.settings_place = None;
        }
    }

    /// Keeps the page out from under the settings window, so that all of it shows the changes.
    fn make_room_for_settings(&self, ui: &mut egui::Ui) {
        let reading = self.total_pages > 0 && !self.overview.is_open() && !self.library.is_open();
        let area = ui.available_rect_before_wrap();
        let Some((left, width)) = self
            .settings_place
            .filter(|_| reading)
            .and_then(|place| room_beside(area, place))
        else {
            return;
        };
        let panel = if left {
            egui::Panel::left("room_for_settings")
        } else {
            egui::Panel::right("room_for_settings")
        };
        panel
            .resizable(false)
            .show_separator_line(false)
            .exact_size(width)
            .frame(egui::Frame::NONE.fill(egui::Color32::from_gray(20)))
            .show(ui, |_| {});
    }

    fn draw_settings_tabs(
        &mut self,
        ui: &mut egui::Ui,
        searching: bool,
        found: &[&'static options::Entry],
    ) {
        let field = egui::TextEdit::singleline(&mut self.settings_search)
            .hint_text("Search")
            .desired_width(f32::INFINITY);
        ui.add(field);
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
            for tab in Tab::ALL {
                let here = !searching && tab == self.settings_tab;
                let count = found.iter().filter(|e| e.tab == tab).count();
                let label = if searching && count > 0 {
                    format!("{} ({count})", tab.label())
                } else {
                    tab.label().to_owned()
                };
                let mut label = egui::RichText::new(label);
                if searching && count == 0 {
                    label = label.weak();
                }
                if ui.selectable_label(here, label).clicked() {
                    self.settings_tab = tab;
                    self.settings_search.clear();
                }
            }
        });
    }

    fn draw_options(
        &mut self,
        ui: &mut egui::Ui,
        entries: impl Iterator<Item = &'static options::Entry>,
        searching: bool,
    ) {
        let mut above = None;
        for entry in entries {
            if above != Some((entry.tab, entry.heading)) {
                if above.is_some() {
                    ui.add_space(14.0);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(entry.heading).strong().size(15.0));
                    if searching {
                        ui.weak(format!("in {}", entry.tab.label()));
                    }
                });
                above = Some((entry.tab, entry.heading));
            }
            ui.push_id(entry.item as u8, |ui| self.draw_option(ui, entry.item));
            ui.add_space(4.0);
        }
        if above.is_none() {
            ui.weak("No option fits. Try another word.");
        }
    }

    fn draw_about_window(&mut self, ctx: &egui::Context) {
        if !self.show_about {
            return;
        }

        let mut open = self.show_about;
        let mut close_clicked = false;

        egui::Window::new("About Paneltrail")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.heading("Paneltrail");
                ui.horizontal(|ui| {
                    ui.strong(format!("Version {}", env!("CARGO_PKG_VERSION")));
                });
                ui.add_space(4.0);
                ui.label(
                    "A lightweight, native comic reader (CBZ / CBR / CB7) built with Rust and egui.",
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label("Find Paneltrail useful? Consider leaving a star on");
                    ui.hyperlink_to("GitHub", GITHUB_URL);
                    ui.label("!");
                });
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label("Based on");
                    ui.hyperlink_to("Komaz", "https://github.com/foxdie987/komaz");
                    ui.label("by foxdie987, changed and extended. An independent project under the");
                    ui.hyperlink_to("Apache License 2.0", format!("{GITHUB_URL}/blob/main/LICENSE"));
                    ui.label("without any warranty.");
                    ui.label("Opens RAR archives with UnRAR by Alexander Roshal.");
                    ui.hyperlink_to(
                        "All libraries and licences",
                        format!("{GITHUB_URL}/blob/main/THIRD-PARTY-LICENSES.md"),
                    );
                });

                ui.separator();
                ui.strong("Hotkeys");
                ui.add_space(4.0);

                // The rest of the window needs about this much.
                let height = (ui.ctx().content_rect().height() - 290.0).max(120.0);
                egui::ScrollArea::vertical().max_height(height).show(ui, |ui| {
                egui::Grid::new("about_hotkeys")
                    .num_columns(2)
                    .striped(true)
                    .spacing([20.0, 6.0])
                    .show(ui, |ui| {
                        let ctrl_pan = self.settings.pan_mode == PanMode::CtrlDrag;
                        let click_zones =
                            self.settings.page_nav_mode == PageNavMode::ClickZones;
                        for (key, desc) in hotkeys::about_rows(ctrl_pan, click_zones) {
                            ui.monospace(key);
                            ui.label(desc);
                            ui.end_row();
                        }
                    });
                });

                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(format!(
                            "Close ({})",
                            hotkeys::primary_label(Action::Escape)
                        ))
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });

        self.show_about = open && !close_clicked;
    }

    fn draw_page_slider(&mut self, ui: &mut egui::Ui) -> bool {
        ui.horizontal(|ui| {
            let time_left = self
                .reading
                .estimate()
                .map(|e| crate::habits::short_text(&e, &self.settings));
            let text_width = time_left.as_ref().map_or(0.0, |text| {
                let font = egui::TextStyle::Body.resolve(ui.style());
                let galley = ui
                    .painter()
                    .layout_no_wrap(text.clone(), font, egui::Color32::WHITE);
                galley.size().x + ui.spacing().item_spacing.x
            });
            let width = (ui.available_width() - 130.0 - text_width).max(80.0);
            let dragged = if self.settings.accordion {
                self.draw_scrubber(ui, width)
            } else {
                self.draw_plain_slider(ui, width)
            };
            let page_label = match self.spread_mode {
                SpreadMode::Double if self.current_page + 1 < self.total_pages => {
                    format!(
                        "{}-{} / {}",
                        self.current_page + 1,
                        self.current_page + 2,
                        self.total_pages
                    )
                }
                _ => format!("{} / {}", self.current_page + 1, self.total_pages),
            };
            ui.label(page_label);
            if let Some(text) = time_left {
                ui.weak(text)
                    .on_hover_text("At your current pace. Stats has the details.");
                // The clock goes on while nothing else happens.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(20));
            }
            dragged
        })
        .inner
    }

    fn draw_plain_slider(&mut self, ui: &mut egui::Ui, width: f32) -> bool {
        ui.spacing_mut().slider_width = width;
        let mut shown = self.current_page + 1;
        let slider = egui::Slider::new(&mut shown, 1..=self.total_pages).show_value(false);
        let resp = ui.add(slider);
        if resp.drag_started() {
            self.slid_from = Some(self.spot());
        }
        if resp.changed() {
            self.go_to_page(shown - 1);
        }
        if resp.drag_stopped()
            && let Some(from) = self.slid_from.take()
            && from.page != self.current_page
        {
            self.jumps.leave(from);
        }
        if resp.contains_pointer()
            && let Some(steps) = self.slider_steps(ui)
        {
            self.go_to_page(stepped(self.current_page, steps, self.total_pages));
        }
        if resp.changed() {
            // The page is there already.
        } else if let Some(pos) = resp.hover_pos()
            && let Some(path) = &self.current_file
        {
            // A click here would jump to this page.
            let ends = resp.rect.x_range().shrink(resp.rect.height() / 2.5);
            let last = (self.total_pages - 1) as f32;
            let page = egui::remap_clamp(pos.x, ends, 0.0..=last).round() as usize;
            self.shelf.point_at(path, self.normalize_page(page));
        }
        resp.dragged()
    }

    /// The strip that fans the pages out. Pages turn when the button is let go, not before.
    fn draw_scrubber(&mut self, ui: &mut egui::Ui, width: f32) -> bool {
        let size = egui::vec2(width, ui.spacing().interact_size.y);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        // Reaches down to the edge of the window, where the pointer is easily thrown.
        let edge = ui.ctx().content_rect().bottom().max(rect.bottom());
        let reach = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), edge));
        let layer = ui.layer_id();
        let resp = ui
            .scope(|ui| {
                ui.set_clip_rect(reach);
                let id = egui::Id::unique(("scrubber", layer));
                ui.interact(reach, id, egui::Sense::click_and_drag())
            })
            .inner;

        let line = rect.x_range().shrink(8.0);
        let last = (self.total_pages - 1) as f32;
        let rtl = self.rtl_mode;
        let x_of = |page: f32| {
            let part = if last > 0.0 { page / last } else { 0.0 };
            let part = if rtl { 1.0 - part } else { part };
            egui::lerp(line.min..=line.max, part)
        };
        let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
        let page_at = |pos: egui::Pos2| {
            let part = egui::remap_clamp(pos.x, line, 0.0..=1.0);
            last * if rtl { 1.0 - part } else { part }
        };
        // A choice made with the wheel holds until the pointer moves.
        let moved = |from: egui::Pos2| pointer.is_none_or(|pos| pos.distance(from) > 3.0);
        if self.wheeled.is_some_and(|(_, from)| moved(from)) {
            self.wheeled = None;
        }
        let wheeled = self.wheeled;
        if let Some(pos) = pointer
            && !self.dialog_open()
            && let Some(steps) = self.slider_steps(ui)
        {
            let jumped = self.just_jumped(&resp);
            let from = match wheeled {
                Some((page, _)) => page.round() as usize,
                None if jumped => self.current_page,
                None => page_at(pos).round() as usize,
            };
            let page = stepped(from, steps, self.total_pages);
            self.wheeled = Some((page as f32, wheeled.map_or(pos, |(_, from)| from)));
            ui.data_mut(|data| data.remove::<egui::Pos2>(resp.id.with("jumped_at")));
        }
        let pointed = pointer.map(|pos| {
            let at = self.wheeled.map_or_else(|| page_at(pos), |(page, _)| page);
            (at, pos.x.clamp(line.min, line.max))
        });

        let painter = ui.painter();
        let y = rect.center().y;
        let start = x_of(0.0);
        let here = x_of(self.current_page as f32);
        let weak = ui.visuals().widgets.inactive.bg_fill;
        painter.line_segment(
            [egui::pos2(line.min, y), egui::pos2(line.max, y)],
            egui::Stroke::new(4.0, weak),
        );
        painter.line_segment(
            [egui::pos2(start, y), egui::pos2(here, y)],
            egui::Stroke::new(4.0, ACCENT),
        );
        for (page, _) in &self.bookmarks {
            let x = x_of(*page as f32);
            painter.circle_filled(egui::pos2(x, y), 3.5, ui.visuals().weak_text_color());
        }
        let marks = self.slider_marks();
        let page_width = line.span() / last.max(1.0);
        for &page in &marks.spreads {
            // Two small pages side by side, above the line.
            for side in [-2.5, 2.5] {
                let center = egui::pos2(x_of(page as f32) + side, y - 7.0);
                let size = egui::vec2(4.0, 5.0);
                let half = egui::Rect::from_center_size(center, size);
                painter.rect_filled(half, 0.0, ui.visuals().weak_text_color());
            }
        }
        for &page in &marks.other_edges {
            // Neighbours grow together into one bar below the line.
            let size = egui::vec2(page_width.max(3.0), 3.0);
            let center = egui::pos2(x_of(page as f32), y + 6.0);
            let bar = egui::Rect::from_center_size(center, size);
            painter.rect_filled(bar, 0.0, crate::overview::MARK);
        }
        for page in self.pins.pages() {
            let (x, top) = (x_of(page as f32), y - 9.0);
            let points = [(-4.0, 0.0), (4.0, 0.0), (0.0, 7.0)];
            let points = points.map(|(dx, dy)| egui::pos2(x + dx, top + dy));
            let edge = egui::Stroke::new(1.0, egui::Color32::from_black_alpha(160));
            painter.add(egui::Shape::convex_polygon(points.to_vec(), ACCENT, edge));
        }
        painter.circle_filled(egui::pos2(here, y), 6.0, ACCENT);

        let (held, let_go) = ui.input(|i| (i.pointer.any_down(), i.pointer.any_released()));
        if !held && !let_go {
            self.scrub_cancelled = false;
        }
        if let Some((at, x)) = pointed
            && !self.dialog_open()
        {
            let page = self.normalize_page(at.round() as usize);
            if resp.clicked() || resp.drag_stopped() {
                if !self.scrub_cancelled {
                    self.accordion.release(at.round() as usize);
                    self.jump_to_page(page);
                }
                self.wheeled = None;
                if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                    let id = resp.id.with("jumped_at");
                    ui.data_mut(|data| data.insert_temp(id, pos));
                }
            } else if !self.scrub_cancelled && !self.just_jumped(&resp) {
                // The cards end above the frame around the strip.
                let docked = self.show_hud
                    && self.settings.always_show_slider
                    && !self.settings.comfort.auto_hide;
                let top = rect.top() - if docked { 2.0 } else { 7.0 };
                let aim = accordion::Aim { at, x, top };
                self.accordion.point(aim, self.rtl_mode);
                if let Some(path) = &self.current_file {
                    self.shelf.point_at(path, page);
                }
            }
        }
        resp.dragged()
    }

    /// How many pages the wheel goes on over the slider; every notch is one.
    fn slider_steps(&mut self, ui: &egui::Ui) -> Option<isize> {
        if !self.settings.comfort.slider_wheel {
            return None;
        }
        let lines = ui.input(|i| crate::wheel::lines(&i.events));
        if lines * self.wheeled_part < 0.0 {
            self.wheeled_part = 0.0;
        }
        self.wheeled_part += lines;
        // Notches do not always add up to exactly one.
        let steps = (self.wheeled_part + self.wheeled_part.signum() * 0.01).trunc();
        self.wheeled_part -= steps;
        (steps != 0.0).then_some(-steps as isize)
    }

    /// The pages to mark on the slider. What is still hidden as a spoiler gets no mark.
    fn slider_marks(&self) -> crate::overview::Landmarks {
        let mut marks = self
            .overview
            .landmarks(self.total_pages)
            .unwrap_or_default();
        if self.covering() {
            marks.spreads.retain(|page| self.progress.opened(*page));
            let opened = |page: &usize| self.progress.opened(*page);
            marks.other_edges.retain(opened);
        }
        marks
    }

    /// After a jump the cards stay folded until the pointer moves again, so that the page can
    /// be seen.
    fn just_jumped(&mut self, resp: &egui::Response) -> bool {
        let id = resp.id.with("jumped_at");
        let pointer = resp.hover_pos();
        resp.ctx.data_mut(|data| {
            let at: Option<egui::Pos2> = data.get_temp(id);
            let still = at.is_some() && at == pointer;
            if !still {
                data.remove::<egui::Pos2>(id);
            }
            still
        })
    }

    /// Draws the fanned-out pages over everything else.
    fn draw_accordion(&mut self, ctx: &egui::Context, window: egui::Rect) {
        if !self.accordion.is_visible() || self.total_pages == 0 {
            return;
        }
        if let Some(path) = &self.current_file {
            self.overview
                .prepare(ctx, path, self.total_pages, self.current_page);
        }
        let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("accordion"));
        let painter = ctx.layer_painter(layer);
        let picture = |page: usize| {
            let small = self.overview.picture(page);
            small.or_else(|| self.textures.get(&page))
        };
        let aspect = picture(self.current_page).map_or(0.7, |texture| {
            let size = texture.size_vec2();
            size.x / size.y.max(1.0)
        });
        let covered = self.covering();
        let filtered = self.settings.color_filter != crate::colorfilter::ColorFilter::Off;
        let area = self.accordion.draw(
            &painter,
            window,
            self.total_pages,
            aspect,
            filtered,
            |page| {
                if covered && !self.progress.opened(page) {
                    return accordion::Face::Back;
                }
                picture(page).map_or(accordion::Face::Empty, |texture| {
                    accordion::Face::Picture(texture.id(), texture.size_vec2())
                })
            },
        );
        if let Some(area) = area {
            // What shows through at the top has been filtered already.
            let solid = area.with_min_y(area.top() + area.height() * 0.25);
            self.filter_colors(&painter, solid);
        }
        if let Some((page, center)) = self.accordion.label() {
            let page = page.min(self.total_pages - 1);
            let mut text = format!("Page {}", page + 1);
            if let Some((_, chapter)) = self.bookmarks.iter().rev().find(|(at, _)| *at <= page) {
                text += &format!(" · {chapter}");
            }
            let marks = self.slider_marks();
            if marks.spreads.contains(&page) {
                text += " · two pages in one";
            }
            if marks.other_edges.contains(&page) {
                let color = if marks.black { "black" } else { "white" };
                text += &format!(" · {color} edges");
            }
            if self.pins.pages().any(|pinned| pinned == page) {
                text += " · pinned";
            }
            let shown = self.accordion.opening();
            let font = egui::FontId::proportional(15.0);
            let color = egui::Color32::WHITE.gamma_multiply(shown);
            let galley = painter.layout_no_wrap(text, font, color);
            let half = galley.size().x / 2.0 + 10.0;
            let x = center
                .x
                .max(window.left() + half)
                .min(window.right() - half);
            let corner = egui::pos2(x, center.y) - galley.size() / 2.0;
            painter.galley(corner, galley, color);
        }
    }

    // ---- Pinboard ----------------------------------------------------------------------

    fn ask_for_pin(&mut self) {
        if self.total_pages > 0 && !self.overview.is_open() {
            self.pin_asked = Some(self.current_page);
        }
    }

    fn open_pinboard(&mut self) {
        if self.settings.windows.pins.own {
            if self.pins_window.is_open() {
                self.close_pins_window();
            } else {
                self.pins_window.open();
                self.pins.set_outside(true);
            }
            return;
        }
        if self.total_pages > 0 && !self.pins.is_open() {
            self.show_settings = false;
            self.show_about = false;
            self.habits.open = false;
            self.pins.open();
        }
    }

    /// Pins what is on screen, if that was asked for: the panel in the guided view, else the
    /// visible part of the pages. `drawn` are the pages and where they are.
    fn pin_what_shows(
        &mut self,
        ctx: &egui::Context,
        canvas: egui::Rect,
        drawn: &[(usize, egui::Rect)],
        now: f64,
    ) {
        let Some(asked) = self.pin_asked else { return };
        if asked != self.current_page {
            self.pin_asked = None;
            return;
        }
        if drawn.is_empty() || (self.guided && self.pending_stop.is_some()) {
            return;
        }
        let Some(parts) = self.parts_on_screen(canvas, drawn, now) else {
            return;
        };
        self.pin_asked = None;
        // Width by height, with the heights made equal.
        let shape: f32 = parts
            .iter()
            .filter_map(|part| {
                let size = self.textures.get(&part.page)?.size_vec2();
                Some(part.area.width() * size.x / (part.area.height() * size.y))
            })
            .sum();
        if shape.is_finite() && shape > 0.0 {
            let parts = parts.into_iter().map(|part| self.part_in_file(part));
            self.pins.add(ctx, parts.collect(), shape);
        }
    }

    fn pin_turned(&mut self, ctx: &egui::Context, turned: &[(usize, egui::Rect)]) {
        let Some(&(page, _)) = turned.first() else {
            return;
        };
        if self.pin_asked.take() != Some(self.current_page) {
            return;
        }
        let read = !self.covering() || self.progress.clear(page, 1) > 0;
        if let Some(texture) = self.textures.get(&page).filter(|_| read) {
            let size = texture.size_vec2();
            let area = NormRect::FULL;
            let part = pins::Part { page, area };
            self.pins.add(ctx, vec![part], size.x / size.y.max(1.0));
        }
    }

    /// Pins are kept as they are on the page in the file.
    fn part_in_file(&self, mut part: pins::Part) -> pins::Part {
        if let Some(comic) = &self.current_file {
            part.area = crate::trim::in_file(comic, part.page, part.area);
        }
        part
    }

    fn part_on_page(&self, part: &pins::Part) -> NormRect {
        match &self.current_file {
            Some(comic) => crate::trim::shown(comic, part.page, part.area),
            None => part.area,
        }
    }

    /// None while it is not known yet.
    fn parts_on_screen(
        &self,
        canvas: egui::Rect,
        drawn: &[(usize, egui::Rect)],
        now: f64,
    ) -> Option<Vec<pins::Part>> {
        if self.covering() {
            // A pin must not show what is still covered: it takes the panel read last.
            let mut covered = false;
            let mut last = None;
            let mut pages: Vec<usize> = drawn.iter().map(|(page, _)| *page).collect();
            pages.sort_unstable();
            for page in pages {
                let stops = self.stops_for(page)?;
                let clear = self.progress.clear(page, stops.len());
                covered |= clear < stops.len();
                if clear > 0 {
                    let area = guided::lit(&stops, clear - 1);
                    last = Some(pins::Part { page, area });
                }
            }
            if covered {
                return Some(last.into_iter().collect());
            }
        }
        let close_up = self.zoom != 1.0 || self.pan != egui::Vec2::ZERO;
        let mut parts = Vec::new();
        for &(page, page_rect) in drawn {
            let visible = page_rect.intersect(canvas);
            if !visible.is_positive() {
                continue;
            }
            let (x0, y0) = to_page(visible.min, page_rect);
            let (x1, y1) = to_page(visible.max, page_rect);
            let visible = NormRect::new(x0, y0, x1, y1).clamped();
            let area = if self.guided {
                let panel = match (self.guided_place, self.stops_for(page)) {
                    (guided::Place::Panel(i), Some(stops)) if !self.whole_page => {
                        guided::lit(&stops, i)
                    }
                    _ => NormRect::FULL,
                };
                let shared = panel.intersection_area(&visible);
                if close_up && !self.is_animating(now) && shared > 0.0 {
                    NormRect::new(
                        panel.x0.max(visible.x0),
                        panel.y0.max(visible.y0),
                        panel.x1.min(visible.x1),
                        panel.y1.min(visible.y1),
                    )
                } else {
                    panel
                }
            } else {
                visible
            };
            if area.width() > 0.01 && area.height() > 0.01 {
                parts.push(pins::Part { page, area });
            }
        }
        Some(parts)
    }

    fn jump_to_pin(&mut self, pin: &pins::Pin) {
        let page = pin.page().min(self.total_pages.saturating_sub(1));
        if self.normalize_page(page) != self.current_page {
            self.left_for_pin = Some(self.current_page);
        }
        self.turn_to_page(page);
        self.reset_view();
        if !self.guided {
            self.pin_shown = Some((pin.parts.clone(), None));
        } else if let Some(part) = pin.parts.iter().find(|part| part.page == page) {
            self.pending_stop = Some(StopTarget::At(part.area));
        }
    }

    /// Turns to a page, also from the bird's-eye view.
    fn turn_to_page(&mut self, page: usize) {
        if self.overview.is_open() {
            self.leave_overview(page);
        } else {
            self.jump_to_page(page);
        }
    }

    /// Frames the pin the reader jumped to for a moment.
    fn frame_pin(&mut self, painter: &egui::Painter, drawn: &[(usize, egui::Rect)], now: f64) {
        const SHOWN_SECONDS: f64 = 1.6;
        const FADE_SECONDS: f64 = 0.5;
        let shown = self.pin_shown.as_ref();
        let areas: Vec<NormRect> = shown.map_or_else(Vec::new, |(parts, _)| {
            parts.iter().map(|part| self.part_on_page(part)).collect()
        });
        let Some((parts, since)) = &mut self.pin_shown else {
            return;
        };
        if drawn.is_empty() {
            return;
        }
        let left = *since.get_or_insert(now) + SHOWN_SECONDS - now;
        let color = ACCENT.gamma_multiply((left / FADE_SECONDS).clamp(0.0, 1.0) as f32);
        let mut there = false;
        for (part, area) in parts.iter().zip(areas) {
            let Some((_, page_rect)) = drawn.iter().find(|(page, _)| *page == part.page) else {
                continue;
            };
            there = true;
            // A frame around the whole page would say nothing.
            if area.area() < 0.9 {
                let place = area.on_screen(*page_rect);
                let stroke = egui::Stroke::new(5.0, color);
                painter.rect_stroke(place, 3.0, stroke, egui::StrokeKind::Outside);
            }
        }
        if left <= 0.0 || !there {
            self.pin_shown = None;
        } else {
            painter.ctx().request_repaint();
        }
    }

    fn draw_pins(&mut self, ctx: &egui::Context) {
        let mut board = std::mem::take(&mut self.pins);
        let filter = |painter: &egui::Painter, area| self.filter_colors(painter, area);
        let top = if self.show_hud { 34.0 } else { 0.0 };
        board.show_popup(ctx, top, &filter);
        let choice = board.show(ctx, !self.overview.is_open(), self.left_for_pin, &filter);
        self.pins = board;
        self.act_on_pins(choice);
    }

    fn close_pins_window(&mut self) {
        self.pins_window.close();
        self.pins.set_outside(false);
    }

    fn draw_pins_window(&mut self, ctx: &egui::Context) {
        if !self.pins_window.is_open() {
            return;
        }
        // Taken out while they are drawn, which needs the rest of the program.
        let nothing = crate::side::Window::new("", "", [0.0; 2]);
        let mut window = std::mem::replace(&mut self.pins_window, nothing);
        let mut board = std::mem::take(&mut self.pins);
        let mut place = self.settings.windows.pins;
        let can_add = self.total_pages > 0 && !self.overview.is_open() && !self.library.is_open();
        let shown = window.show(ctx, &mut place, true, |ui| {
            let typing = board.typing_outside();
            let filter = |painter: &egui::Painter, area| self.filter_colors(painter, area);
            let choice = board.show_outside(ui, can_add, self.left_for_pin, &filter);
            let pressed = |key| ui.input(|i| i.key_pressed(key));
            let close = pressed(egui::Key::Escape) || pressed(egui::Key::J);
            (choice, close && !typing && !board.typing_outside())
        });
        self.pins = board;
        self.pins_window = window;
        self.settings.windows.pins = place;
        match shown {
            None | Some((None, true)) => self.close_pins_window(),
            Some((None, false)) => {}
            Some((choice, _)) => {
                self.library.close();
                self.act_on_pins(choice);
                crate::side::focus_reader(ctx);
            }
        }
    }

    fn act_on_pins(&mut self, choice: Option<pins::Choice>) {
        match choice {
            Some(pins::Choice::Switch) => {
                let own = !self.settings.windows.pins.own;
                // Closes the one it is in.
                self.close_pins_window();
                self.settings.windows.pins.own = own;
                self.open_pinboard();
            }
            Some(pins::Choice::Jump(pin)) => self.jump_to_pin(&pin),
            Some(pins::Choice::Add) => self.ask_for_pin(),
            Some(pins::Choice::Back) => {
                if let Some(page) = self.left_for_pin.take() {
                    self.turn_to_page(page);
                }
            }
            None => {}
        }
    }

    /// Whether a window that stops page turning is open. The settings do not: the page beside
    /// them shows what they change.
    fn dialog_open(&self) -> bool {
        self.show_about || self.habits.open || self.pins.is_open() || self.online_open()
    }

    #[cfg(feature = "online")]
    fn online_open(&self) -> bool {
        self.online.open
    }

    #[cfg(not(feature = "online"))]
    fn online_open(&self) -> bool {
        false
    }

    /// The window for reading online. A chapter saved there joins the library, and one asked
    /// for is opened.
    #[cfg(feature = "online")]
    fn show_online(&mut self, ctx: &egui::Context) {
        let outcome = self.online.show_window(ctx);
        if let Some(folder) = outcome.saved_into {
            let _ = self.settings.library.add_folder(folder);
        }
        if let Some(path) = outcome.open {
            self.online.open = false;
            self.open_file(path);
        }
    }

    fn open_habits(&mut self) {
        let bedtime = self.settings.bedtime_on.then_some(self.settings.bedtime);
        self.habits.news = self
            .reading
            .look_back(bedtime, chrono::Local::now().naive_local());
        self.pins.close();
        self.habits.open = true;
        self.show_settings = false;
        self.show_about = false;
    }

    /// Counts the pages on screen and the time spent on them.
    fn watch_reading(&mut self, ctx: &egui::Context) {
        let pages = self.visible_pages();
        let (focused, input) = ctx.input(|i| (i.focused, !i.events.is_empty()));
        let readable = focused
            && !self.dialog_open()
            && !self.show_settings
            && !self.overview.is_open()
            && !self.library.is_open()
            && pages.iter().all(|p| self.textures.contains_key(p));
        let fingerprint = self.settings.translation.fingerprint();
        let translated = self.show_translation
            && pages.iter().any(|p| {
                let result = self.translations.get(&(*p, fingerprint.clone()));
                matches!(result, Some(Ok(t)) if !t.bubbles.is_empty())
            });
        let shown = self
            .current_file
            .as_deref()
            .filter(|_| self.settings.track_reading && !pages.is_empty())
            .map(|path| crate::reading::Shown {
                path,
                pages,
                total: self.total_pages,
                readable,
                by_panel: self.guided || self.show_panel_map,
                translated,
            });
        let now = Self::now(ctx);
        let clock = chrono::Local::now().naive_local();
        if let Some(seconds) = self.reading.tick(now, clock, shown, input) {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(seconds));
        }
    }

    /// Writes the reading place a moment after a page turn, so it survives a crash.
    fn save_place(&mut self, ctx: &egui::Context) {
        const DELAY: f64 = 1.5;
        if self.current_file.is_none() || self.current_page == self.saved_place.0 {
            self.saved_place.1 = None;
            return;
        }
        let now = Self::now(ctx);
        let since = *self.saved_place.1.get_or_insert(now);
        if now - since >= DELAY {
            self.save_state();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(DELAY));
        }
    }

    /// Saves in the background, so that writing the file does not hold up the window.
    fn save_state(&mut self) {
        self.state_to_save().save_later();
    }

    fn state_to_save(&mut self) -> AppState {
        if let Some(file) = &self.current_file {
            self.history
                .visit(file, self.current_page, self.total_pages);
            self.history.set_reached(file, self.progress.reached());
        }
        self.saved_place = (self.current_page, None);
        let (last_file, last_page) = if self.settings.resume_mode == ResumeMode::Off {
            (None, 0)
        } else if let Some(ref file) = self.current_file {
            (Some(file.clone()), self.current_page)
        } else if let Some((ref file, page)) = self.resume_target {
            (Some(file.clone()), page)
        } else {
            (None, 0)
        };

        AppState {
            settings: self.settings.clone(),
            last_file,
            last_page,
            history: self.history.clone(),
        }
    }
}

impl CbzApp {
    fn toggle_hud(&mut self) {
        self.show_hud = !self.show_hud;
        self.rest.show_bar();
    }

    /// Hides the toolbar and the pointer while nothing moves. Says whether the toolbar lies
    /// over the page, which keeps its size while the bar comes and goes.
    fn watch_rest(&mut self, ctx: &egui::Context, window: egui::Rect) -> bool {
        let reading = self.total_pages > 0 && !self.overview.is_open() && !self.library.is_open();
        if !self.settings.comfort.auto_hide || !reading {
            self.rest = comfort::Rest::default();
            return false;
        }
        let hold = self.dialog_open()
            || self.show_settings
            || self.dragging_slider
            || self.thumb_menu.is_open()
            || self.pins.typing()
            || egui::Popup::is_any_open(ctx);
        let pointer = ctx.input(|i| comfort::Pointer {
            at: i.pointer.hover_pos(),
            acts: i.pointer.any_down()
                || i.pointer.any_released()
                || i.smooth_scroll_delta() != egui::Vec2::ZERO,
            hold,
        });
        let now = Self::now(ctx);
        let seconds = ctx.input(|i| i.stable_dt).min(0.05);
        let again = self
            .rest
            .watch(now, seconds, &pointer, window.top(), self.bar_height);
        if let Some(seconds) = again {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(seconds));
        }
        true
    }

    /// The toolbar over the page, as much of it as has slid in.
    fn draw_floating_toolbar(&mut self, ctx: &egui::Context, window: egui::Rect) {
        let shown = self.rest.shown();
        if shown <= 0.0 {
            return;
        }
        let corner = window.min - egui::vec2(0.0, self.bar_height * (1.0 - shown));
        let bar = egui::Area::new(egui::Id::unique("floating_toolbar"))
            .fixed_pos(corner)
            .constrain(false)
            .show(ctx, |ui| {
                let frame = egui::Frame::side_top_panel(ui.style());
                frame.show(ui, |ui| {
                    ui.set_width(window.width() - frame.total_margin().sum().x);
                    self.draw_toolbar(ui, ctx);
                });
            });
        self.bar_height = bar.response.rect.height();
    }

    fn draw_thumb_menu(&mut self, ctx: &egui::Context, window: egui::Rect) {
        let mut menu = std::mem::take(&mut self.thumb_menu);
        let pick = menu.show(ctx, window, |pick| match pick {
            comfort::Pick::Guided => self.guided,
            comfort::Pick::Translate => self.show_translation,
            comfort::Pick::Cover => self.covering(),
            comfort::Pick::Pin | comfort::Pick::Library => false,
            comfort::Pick::Toolbar => self.show_hud,
        });
        self.thumb_menu = menu;
        let Some(pick) = pick else { return };
        match pick {
            comfort::Pick::Guided => self.toggle_guided(),
            comfort::Pick::Translate => self.show_translation = !self.show_translation,
            comfort::Pick::Cover => self.settings.cover_unread = !self.settings.cover_unread,
            comfort::Pick::Pin => self.ask_for_pin(),
            comfort::Pick::Library => self.open_library(ctx),
            comfort::Pick::Toolbar => self.toggle_hud(),
        }
        ctx.request_repaint();
    }

    fn draw_toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
                    // Keeps all the buttons on one row in a window of the usual size.
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if ui
                        .button("Open")
                        .on_hover_text(format!(
                            "Open comic archive ({})",
                            hotkeys::primary_label(Action::Open)
                        ))
                        .clicked()
                    {
                        self.pick_file();
                    }
                    if ui
                        .selectable_label(self.library.is_open(), "Library")
                        .on_hover_text(format!(
                            "Covers of all comics in a folder ({})",
                            hotkeys::primary_label(Action::ToggleLibrary)
                        ))
                        .clicked()
                    {
                        if self.library.is_open() {
                            self.library.close();
                        } else {
                            self.open_library(ctx);
                        }
                    }
                    lasting_menu("History").ui(ui, |ui| {
                        if self.history.entries.is_empty() {
                            ui.label("Comics you read will be listed here.");
                        }
                        let picked = egui::ScrollArea::vertical()
                            .max_height(400.0)
                            .show(ui, |ui| self.draw_history(ui, usize::MAX));
                        if picked.inner {
                            ui.close();
                        }
                    })
                    .0
                    .on_hover_text("Comics you read and where you stopped");
                    if !self.bookmarks.is_empty() {
                        egui::containers::menu::MenuButton::new("Contents")
                            .ui(ui, |ui| self.draw_contents(ui))
                            .0
                            .on_hover_text("Chapters marked in this comic");
                    }

                    if self.total_pages > 0 {
                        let label = match self.pins.len() {
                            0 => "Pins".into(),
                            n => format!("Pins ({n})"),
                        };
                        if ui
                            .button(label)
                            .on_hover_text(format!(
                                "Pictures of what you pinned in this comic, to jump back to ({}). \
                                 {} pins the panel or view on screen",
                                hotkeys::primary_label(Action::TogglePinboard),
                                hotkeys::primary_label(Action::Pin)
                            ))
                            .clicked()
                        {
                            self.open_pinboard();
                        }
                    }

                    if ui
                        .button("Stats")
                        .on_hover_text(format!(
                            "Time left, bedtime and reading calendar ({})",
                            hotkeys::primary_label(Action::ToggleReading)
                        ))
                        .clicked()
                    {
                        if self.habits.open {
                            self.habits.open = false;
self.pins.close();
                        } else {
                            self.open_habits();
                        }
                    }

                    ui.separator();

                    let spread_label = match self.spread_mode {
                        SpreadMode::Single => "1 Page",
                        SpreadMode::Double => "2 Pages",
                        SpreadMode::Scroll => "Scroll",
                    };
                    if ui
                        .button(spread_label)
                        .on_hover_text(format!(
                            "One page, two pages side by side, or all pages in one strip to \
                             scroll through, as webtoons are read ({})",
                            hotkeys::primary_label(Action::ToggleSpread)
                        ))
                        .clicked()
                    {
                        self.toggle_spread_mode();
                    }

                    let rtl_label = if self.rtl_mode { "RTL" } else { "LTR" };
                    if ui
                        .button(rtl_label)
                        .on_hover_text(format!(
                            "Toggle Manga Right-to-Left ({})",
                            hotkeys::primary_label(Action::ToggleRtl)
                        ))
                        .clicked()
                    {
                        self.rtl_mode = !self.rtl_mode;
                    }

                    if ui
                        .selectable_label(self.guided, "Guided")
                        .on_hover_text(format!(
                            "Panel-by-panel guided view ({})",
                            hotkeys::primary_label(Action::ToggleGuided)
                        ))
                        .clicked()
                    {
                        self.toggle_guided();
                    }
                    if ui
                        .selectable_label(
                            self.overview.is_open() || self.overview_window.is_open(),
                            "Overview",
                        )
                        .on_hover_text(format!(
                            "Bird's-eye view of all pages ({})",
                            hotkeys::primary_label(Action::ToggleOverview)
                        ))
                        .clicked()
                        && self.total_pages > 0
                    {
                        if self.overview.is_open() {
                            self.leave_overview(self.current_page);
                        } else {
                            self.toggle_overview();
                        }
                    }
                    if ui
                        .selectable_label(self.show_panel_map, "Panels")
                        .on_hover_text(format!(
                            "Panel map: see the panels and click one to jump to it ({})",
                            hotkeys::primary_label(Action::TogglePanelMap)
                        ))
                        .clicked()
                    {
                        self.show_panel_map = !self.show_panel_map;
                    }
                    if ui
                        .selectable_label(self.show_translation, "Translate")
                        .on_hover_text(format!(
                            "Overlay a translation of every balloon ({})",
                            hotkeys::primary_label(Action::ToggleTranslation)
                        ))
                        .clicked()
                    {
                        self.show_translation = !self.show_translation;
                    }
                    let menu = lasting_menu("...").ui(ui, |ui| self.draw_translation_menu(ui));
                    if menu
                        .0
                        .on_hover_text("Translate the whole comic or one page again")
                        .clicked()
                    {
                        self.retranslate_page = self.current_page + 1;
                    }
                    if ui
                        .selectable_label(self.extract_mode, "Extract")
                        .on_hover_text(format!(
                            "Click objects to cut them out and collect them in the cut-outs window ({})",
                            hotkeys::primary_label(Action::ToggleExtract)
                        ))
                        .clicked()
                    {
                        self.toggle_extract();
                    }
                    if !self.cutouts.items.is_empty()
                        && ui
                            .selectable_label(self.cutouts.open, format!("Cut-outs ({})", self.cutouts.items.len()))
                            .on_hover_text("Show the cut-outs window")
                            .clicked()
                    {
                        self.cutouts.open = !self.cutouts.open;
                    }
                    if ui
                        .selectable_label(self.card_mode, "Card")
                        .on_hover_text(format!(
                            "Click a balloon or panel, or drag over an area, to make a 16:9 or 9:16 picture for social media ({})",
                            hotkeys::primary_label(Action::ToggleCard)
                        ))
                        .clicked()
                    {
                        self.toggle_card();
                    }
                    if ui
                        .selectable_label(self.xray_mode, "X-ray")
                        .on_hover_text(format!(
                            "Click anything in the picture, or drag over an area, to learn what it is ({})",
                            hotkeys::primary_label(Action::ToggleXray)
                        ))
                        .clicked()
                    {
                        self.toggle_xray();
                    }
                    lasting_menu("Effects")
                        .ui(ui, |ui| self.draw_effects_menu(ui))
                        .0
                        .on_hover_text(format!(
                            "Spoiler cover ({}), depth effect ({}) and color filters ({})",
                            hotkeys::primary_label(Action::ToggleCover),
                            hotkeys::primary_label(Action::ToggleDepth),
                            hotkeys::primary_label(Action::NextColorFilter)
                        ));

                    ui.separator();

                    if ui
                        .button("-")
                        .on_hover_text(format!("Zoom out ({CTRL} + Scroll)"))
                        .clicked()
                    {
                        self.apply_zoom(0.8);
                    }
                    let zoom_pct = format!("{}%", (self.zoom * 100.0).round() as u32);
                    if ui
                        .button(zoom_pct)
                        .on_hover_text(format!(
                            "Reset zoom and pan ({})",
                            hotkeys::primary_label(Action::Escape)
                        ))
                        .clicked()
                    {
                        self.reset_view();
                    }
                    if ui
                        .button("+")
                        .on_hover_text(format!("Zoom in ({CTRL} + Scroll)"))
                        .clicked()
                    {
                        self.apply_zoom(1.25);
                    }

                    ui.separator();

                    if ui
                        .button("Full")
                        .on_hover_text(format!(
                            "Toggle fullscreen ({})",
                            hotkeys::primary_label(Action::ToggleFullscreen)
                        ))
                        .clicked()
                    {
                        self.toggle_fullscreen(ctx);
                    }

                    if ui
                        .button("Hide")
                        .on_hover_text(format!(
                            "Hide toolbar ({})",
                            hotkeys::primary_label(Action::ToggleHud)
                        ))
                        .clicked()
                    {
                        self.show_hud = false;
                    }

                    if ui
                        .button("Settings")
                        .on_hover_text(format!(
                            "Open settings ({})",
                            hotkeys::primary_label(Action::ToggleSettings)
                        ))
                        .clicked()
                    {
                        self.show_settings = !self.show_settings;
                        if self.show_settings {
                            self.show_about = false;
                            self.habits.open = false;
self.pins.close();
                        }
                    }

                    if ui
                        .button("About")
                        .on_hover_text(format!(
                            "About Paneltrail & hotkeys ({})",
                            hotkeys::primary_label(Action::ToggleAbout)
                        ))
                        .clicked()
                    {
                        self.show_about = !self.show_about;
                        if self.show_about {
                            self.show_settings = false;
                            self.habits.open = false;
self.pins.close();
                        }
                    }

                    /* if let Some(name) = self
                        .current_file
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                    {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(name);
                        });
                    } */
                });
    }
}

impl eframe::App for CbzApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let viewport_rect = ui.max_rect();
        self.follow_cleanup(&ctx);
        self.handle_worker_events(&ctx);
        self.retouch_pages(&ctx);
        self.handle_analysis_events(&ctx);
        self.handle_input(&ctx);
        self.request_analysis();
        self.save_place(&ctx);
        if let Some(item) = self.cutouts.show_window(&ctx, self.card_studio.open) {
            self.card_studio.add_cutout(&ctx, item);
        }
        self.card_studio
            .show_window(&ctx, &mut self.settings.card, &mut self.cutouts);
        self.clip_studio.show_window(&ctx, &mut self.settings.clip);
        #[cfg(feature = "online")]
        self.show_online(&ctx);

        // The bird's-eye view has its own strip to slide along.
        let has_slider =
            self.total_pages > 0 && !self.overview.is_open() && !self.library.is_open();
        let floating = self.watch_rest(&ctx, viewport_rect);
        let dock_slider =
            self.show_hud && self.settings.always_show_slider && has_slider && !floating;

        if self.show_hud {
            if floating {
                self.draw_floating_toolbar(&ctx, viewport_rect);
            } else {
                egui::Panel::top("top_bar").show(ui, |ui| self.draw_toolbar(ui, &ctx));
            }

            if dock_slider {
                egui::Panel::bottom("bottom_bar").show(ui, |ui| {
                    self.dragging_slider = self.draw_page_slider(ui);
                });
            }
        } else if ctx.input(|i| i.pointer.hover_pos().is_some_and(|pos| pos.y < 60.0)) {
            egui::Area::new(egui::Id::unique("show_hud_overlay"))
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-10.0, 10.0))
                .show(&ctx, |ui| {
                    if ui
                        .button("Show HUD")
                        .on_hover_text(format!(
                            "Show toolbar ({})",
                            hotkeys::primary_label(Action::ToggleHud)
                        ))
                        .clicked()
                    {
                        self.show_hud = true;
                    }
                });
        }

        if self.show_panel_map && self.total_pages > 0 && !self.library.is_open() {
            egui::Panel::right("panel_map")
                .resizable(true)
                .default_size(300.0)
                .show(ui, |ui| self.draw_panel_map(ui));
        }

        self.make_room_for_settings(ui);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_gray(20)))
            .show(ui, |ui| {
                self.draw_canvas(ui);
            });

        if has_slider && !dock_slider {
            let hover_bottom = !self.dialog_open()
                && ctx.input(|i| {
                    i.pointer
                        .hover_pos()
                        .is_some_and(|pos| pos.y >= viewport_rect.bottom() - SLIDER_OVERLAY_ZONE)
                });

            if hover_bottom || self.dragging_slider {
                egui::Area::new(egui::Id::unique("bottom_slider_overlay"))
                    .order(egui::Order::Foreground)
                    .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -10.0))
                    .constrain(false)
                    .show(&ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.set_width((viewport_rect.width() - 40.0).max(200.0));
                            self.dragging_slider = self.draw_page_slider(ui);
                        });
                    });
            } else {
                self.dragging_slider = false;
            }
        }

        self.draw_accordion(&ctx, viewport_rect);
        self.draw_thumb_menu(&ctx, viewport_rect);

        self.draw_settings_window(&ctx, viewport_rect);
        self.draw_about_window(&ctx);
        let name = self
            .current_file
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy());
        let comic = name.as_deref().map(|n| (n, self.reading.estimate()));
        self.habits
            .show(&ctx, &self.reading.log, comic, &mut self.settings);
        self.draw_pins(&ctx);
        self.draw_overview_window(&ctx);
        self.draw_pins_window(&ctx);
        self.draw_xray_window(&ctx);
        self.watch_reading(&ctx);
        self.draw_end_note(&ctx);
        self.arrange_pages(&ctx);
        if self.rest.is_asleep() {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            self.color_filters.destroy(gl);
            self.fog.destroy(gl);
            self.parallax.destroy(gl);
            self.ghost.destroy(gl);
        }
        self.pins.set_outside(false);
        self.pins.close();
        self.reading.end_visit();
        // At once: the program ends right after this.
        self.state_to_save().save();
    }
}

fn percent_slider(value: &mut f32) -> egui::Slider<'_> {
    egui::Slider::new(value, 0.0..=1.0)
        .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
        .custom_parser(|s| Some(s.trim_end_matches('%').trim().parse::<f64>().ok()? / 100.0))
        .text("Strength")
}

/// On which side of `area` to leave how much free for a window at `place`: `true` is the left one.
/// Nothing where too little would be left for the page.
fn room_beside(area: egui::Rect, place: egui::Rect) -> Option<(bool, f32)> {
    const LEAST: f32 = 360.0;
    let left = place.center().x < area.center().x;
    let width = if left {
        place.right() - area.left()
    } else {
        area.right() - place.left()
    };
    (width > 0.0 && area.width() - width >= LEAST).then_some((left, width))
}

/// The page so many steps from `page`, within the comic.
fn stepped(page: usize, steps: isize, total: usize) -> usize {
    page.saturating_add_signed(steps)
        .min(total.saturating_sub(1))
}

/// A point on screen in coordinates of the page drawn at `page_rect`.
/// What a page was cut into regions for.
#[derive(PartialEq)]
struct RegionsCut {
    panels: Vec<NormRect>,
    /// With the bleed guard, the balloons found on the page.
    balloons: Option<Vec<NormRect>>,
}

fn to_page(pos: egui::Pos2, page_rect: egui::Rect) -> (f32, f32) {
    (
        ((pos.x - page_rect.min.x) / page_rect.width()).clamp(0.0, 1.0),
        ((pos.y - page_rect.min.y) / page_rect.height()).clamp(0.0, 1.0),
    )
}

/// A menu that stays open while its fields and buttons are used.
fn lasting_menu(label: &str) -> egui::containers::menu::MenuButton<'_> {
    egui::containers::menu::MenuButton::new(label).config(
        egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
    )
}

/// Between two pages next to each other, in points.
const SPREAD_GAP: f32 = 6.0;

fn fit_size(image_size: egui::Vec2, viewport: egui::Vec2) -> egui::Vec2 {
    if image_size.x <= 0.0 || image_size.y <= 0.0 {
        return egui::Vec2::ZERO;
    }
    let scale = (viewport.x / image_size.x).min(viewport.y / image_size.y);
    image_size * scale
}

fn clamp_pan(pan: egui::Vec2, content_size: egui::Vec2, viewport: egui::Vec2) -> egui::Vec2 {
    let max_x = ((content_size.x + viewport.x) * 0.5 - 60.0).max(0.0);
    let max_y = ((content_size.y + viewport.y) * 0.5 - 60.0).max(0.0);
    egui::vec2(pan.x.clamp(-max_x, max_x), pan.y.clamp(-max_y, max_y))
}

fn draw_loading(painter: &egui::Painter, rect: egui::Rect) {
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "Loading page...",
        egui::FontId::proportional(16.0),
        egui::Color32::GRAY,
    );
}

fn draw_arrow_button(ctx: &egui::Context, center: egui::Pos2, point_left: bool, id: &str) -> bool {
    let radius = 24.0;
    let top_left = egui::pos2(center.x - radius, center.y - radius);

    egui::Area::new(egui::Id::unique(id))
        .order(egui::Order::Foreground)
        .fixed_pos(top_left)
        .show(ctx, |ui| {
            let (btn_rect, resp) = ui
                .allocate_exact_size(egui::vec2(radius * 2.0, radius * 2.0), egui::Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let c = btn_rect.center();

            let bg = if resp.hovered() {
                egui::Color32::from_black_alpha(200)
            } else {
                egui::Color32::from_black_alpha(130)
            };
            let fg = egui::Color32::from_gray(235);

            let painter = ui.painter();
            painter.circle_filled(c, radius, bg);

            // Draw a crisp vector chevron (< or >)
            let dir = if point_left { -1.0 } else { 1.0 };
            let tip = egui::pos2(c.x + dir * 5.0, c.y);
            let top = egui::pos2(c.x - dir * 4.0, c.y - 9.0);
            let bot = egui::pos2(c.x - dir * 4.0, c.y + 9.0);
            let stroke = egui::Stroke::new(2.5, fg);

            painter.line_segment([top, tip], stroke);
            painter.line_segment([tip, bot], stroke);

            resp.clicked()
        })
        .inner
}

/// Darkens everything in `area` outside `keep`, spotlighting the current panel.
fn dim_outside(painter: &egui::Painter, area: egui::Rect, keep: egui::Rect) {
    let color = if area.width() > 600.0 {
        DIM_OUTSIDE_STOP
    } else {
        MAP_DIM
    };
    for band in around(area, keep) {
        painter.rect_filled(band, 0.0, color);
    }
}

/// The parts of `area` outside `keep`.
fn around(area: egui::Rect, keep: egui::Rect) -> impl Iterator<Item = egui::Rect> {
    let keep = keep.intersect(area);
    let bands = [
        egui::Rect::from_min_max(area.min, egui::pos2(area.max.x, keep.min.y)),
        egui::Rect::from_min_max(egui::pos2(area.min.x, keep.max.y), area.max),
        egui::Rect::from_min_max(
            egui::pos2(area.min.x, keep.min.y),
            egui::pos2(keep.min.x, keep.max.y),
        ),
        egui::Rect::from_min_max(
            egui::pos2(keep.max.x, keep.min.y),
            egui::pos2(area.max.x, keep.max.y),
        ),
    ];
    bands.into_iter().filter(egui::Rect::is_positive)
}

/// Name of the font family used inside balloons.
const LETTERING_FONT: &str = "lettering";

/// Letters balloons with the system's Comic Sans where there is one, else egui's own font.
fn install_lettering_font(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    crate::fonts::add_fallbacks(&mut fonts);
    let mut family = fonts.families[&egui::FontFamily::Proportional].clone();
    let file = std::env::var_os("WINDIR")
        .map(|dir| std::path::Path::new(&dir).join("Fonts").join("comic.ttf"))
        .and_then(|path| std::fs::read(path).ok());
    if let Some(file) = file {
        let font = std::sync::Arc::new(egui::FontData::from_owned(file));
        fonts.font_data.insert(LETTERING_FONT.into(), font);
        family.insert(0, LETTERING_FONT.into());
    }
    fonts
        .families
        .insert(egui::FontFamily::Name(LETTERING_FONT.into()), family);
    ctx.set_fonts(fonts);
}

/// A balloon of the comic with its lettering removed.
struct BlankBalloon {
    patch: egui::TextureHandle,
    area: NormRect,
    shape: crate::lettering::Shape,
    dark: bool,
}

impl BlankBalloon {
    fn new(ctx: &egui::Context, balloon: crate::lettering::Balloon) -> Self {
        let size = [
            balloon.patch.width() as usize,
            balloon.patch.height() as usize,
        ];
        Self {
            patch: ctx.load_texture(
                "balloon",
                egui::ColorImage::from_rgba_unmultiplied(size, balloon.patch.as_raw()),
                egui::TextureOptions::LINEAR,
            ),
            area: balloon.area,
            shape: balloon.shape,
            dark: balloon.dark,
        }
    }

    /// Replaces the old lettering with `text`; false (drawing nothing) if it cannot fit.
    fn write(&self, painter: &egui::Painter, text: &str, page_rect: egui::Rect) -> bool {
        /// Text is measured once at this size, then scaled.
        const MEASURED_AT: f32 = 32.0;
        let font = |size| egui::FontId::new(size, egui::FontFamily::Name(LETTERING_FONT.into()));
        let ink = if self.dark {
            egui::Color32::WHITE
        } else {
            egui::Color32::BLACK
        };
        let measure = |text: &str| {
            let galley = painter.layout_no_wrap(text.to_owned(), font(MEASURED_AT), ink);
            galley.size() / MEASURED_AT
        };
        let pieces = crate::lettering::pieces(text);
        let measured = crate::lettering::Measured {
            pieces: pieces.iter().map(|(p, gap)| (measure(p).x, *gap)).collect(),
            space: measure("a a").x - measure("aa").x,
            line_height: measure("A").y * 0.9,
        };
        let r = self.area.on_screen(page_rect);
        let Some((size, lines)) = self.shape.fit(&measured, r.width(), r.height()) else {
            return false;
        };
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(self.patch.id(), r, uv, egui::Color32::WHITE);
        for line in lines {
            let mut words = String::new();
            for (piece, gap) in &pieces[line.pieces] {
                if *gap && !words.is_empty() {
                    words.push(' ');
                }
                words.push_str(piece);
            }
            let top = r.min + egui::vec2(line.center_x, line.top);
            painter.text(top, egui::Align2::CENTER_TOP, words, font(size), ink);
        }
        true
    }
}

/// Covers text that is not in a plain balloon with a box holding its translation.
fn paint_balloon(
    painter: &egui::Painter,
    rect: egui::Rect,
    text: &str,
    corner: f32,
    smallest_font: f32,
) {
    painter.rect_filled(
        rect,
        corner,
        egui::Color32::from_rgba_unmultiplied(255, 255, 255, 245),
    );
    painter.rect_stroke(
        rect,
        corner,
        egui::Stroke::new(1.0, egui::Color32::from_gray(160)),
        egui::StrokeKind::Inside,
    );
    let galley = fitted_galley(painter, text, rect, smallest_font);
    painter.galley(
        rect.center() - galley.rect.center().to_vec2(),
        galley,
        egui::Color32::BLACK,
    );
}

/// Lays out `text` at the largest font size that fits inside a balloon.
fn fitted_galley(
    painter: &egui::Painter,
    text: &str,
    rect: egui::Rect,
    smallest: f32,
) -> std::sync::Arc<egui::Galley> {
    let wrap = (rect.width() - 6.0).max(8.0);
    let height = (rect.height() - 4.0).max(6.0);
    let layout = |size: f32| {
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            egui::FontId::proportional(size),
            egui::Color32::BLACK,
            wrap,
        );
        job.halign = egui::Align::Center;
        painter.layout_job(job)
    };
    let (mut low, mut high) = (smallest, 32.0f32);
    for _ in 0..7 {
        let mid = (low + high) * 0.5;
        let galley = layout(mid);
        if galley.size().y <= height && galley.size().x <= wrap + 1.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    layout(low)
}

/// A model name field with a pick list (fetched from the provider when available) and a
/// refresh button. Returns true when the user asks to fetch the provider's list.
fn model_picker(
    ui: &mut egui::Ui,
    id: &str,
    model: &mut String,
    suggested: &[&str],
    fetched: Option<&ModelList>,
) -> bool {
    let mut fetch = false;
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(model).desired_width(220.0));
            ui.menu_button("...", |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(id)
                    .max_height(320.0)
                    .show(ui, |ui| {
                        let names: Vec<&str> = match fetched {
                            Some(ModelList::Ready(names)) => {
                                names.iter().map(String::as_str).collect()
                            }
                            _ => suggested.to_vec(),
                        };
                        for name in names {
                            if ui.selectable_label(model == name, name).clicked() {
                                *model = name.to_string();
                                ui.close();
                            }
                        }
                    });
            })
            .response
            .on_hover_text("Pick a model");
            fetch = ui
                .small_button("Refresh")
                .on_hover_text("Ask the provider which models are available")
                .clicked();
        });
        match fetched {
            Some(ModelList::Loading) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(egui::RichText::new("Fetching models...").small());
                });
            }
            Some(ModelList::Ready(names)) => {
                ui.label(
                    egui::RichText::new(format!("{} models available", names.len()))
                        .small()
                        .weak(),
                );
            }
            Some(ModelList::Failed(message)) => {
                ui.colored_label(
                    egui::Color32::LIGHT_RED,
                    egui::RichText::new(message).small(),
                );
            }
            None => {}
        }
    });
    fetch
}

#[cfg(test)]
mod room_tests {
    use super::*;

    #[test]
    fn the_page_goes_beside_the_settings_where_there_is_room() {
        let rect = |x0: f32, x1: f32| {
            egui::Rect::from_min_max(egui::pos2(x0, 50.0), egui::pos2(x1, 600.0))
        };
        let area = rect(0.0, 1200.0);
        assert_eq!(room_beside(area, rect(650.0, 1180.0)), Some((false, 550.0)));
        assert_eq!(room_beside(area, rect(20.0, 560.0)), Some((true, 560.0)));
        assert_eq!(room_beside(area, rect(330.0, 870.0)), None);
        assert_eq!(room_beside(rect(0.0, 700.0), rect(150.0, 690.0)), None);
    }
}
