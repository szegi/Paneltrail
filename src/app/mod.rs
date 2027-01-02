// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

use crate::accordion::Accordion;
use crate::analysis::Analyzer;
use crate::identity;
use crate::lang::tr;
use crate::library::Library;
use crate::pins;
use crate::shelf::Shelf;
use crate::state::{AppSettings, AppState, ResumeMode};
use balloon_text::{enlarge_small_text, install_lettering_font};
use groups::{
    Book, Chrome, Direction, Downloads, Effects, GuidedView, Incognito, Overlays, Picking, PinJump,
    ReadingAids, Retouching, ScrollView, SettingsWindow, SideWindows, SliderHold, SpreadMode,
    Studios, ViewMove, ZoomPan,
};
use session::ComicSession;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

mod arrival;
mod background;
mod balloon_text;
mod birds_eye;
mod bubble_pop;
mod canvas;
mod compare;
mod cover;
mod cutting;
mod devices;
mod dialogs;
mod drawing;
mod find;
mod first_steps;
mod going_on;
mod groups;
mod guided_view;
mod input;
mod locking;
mod look;
mod look_pictures;
mod look_strength;
mod look_styles;
mod losing;
mod messages;
mod model_choice;
mod navigation;
mod objects;
mod on_now;
mod over_page;
mod page_curl;
mod page_layout;
mod page_menu;
mod panel_map;
mod picking;
mod pinboard;
mod read_aloud;
mod recall;
mod riffle;
mod saving;
mod session;
mod settings;
mod settings_balloons;
mod settings_effects;
mod settings_interface;
mod settings_keys;
mod settings_models;
mod settings_notes;
mod settings_translation;
mod shortcuts;
mod slider;
mod status;
mod strip;
mod studio;
mod tool;
mod tool_bar;
mod toolbar;
mod tools;
mod translate_menu;
mod translation;
mod translation_ways;
mod windows;
mod xray_view;

#[cfg(test)]
mod whole_tests;

pub(crate) use toolbar::menu_name;

pub struct CbzApp {
    /// For threads to have the window drawn again when they are done.
    waker: egui::Context,
    /// Loads pages and keeps those of other comics.
    shelf: Shelf,
    /// Cleaning up and coloring pages: the worker, the job it is on, and what went wrong.
    retouch: Retouching,
    /// Which comic is open, how many pages it has, and where the reader is in it.
    book: Book,
    spread_mode: SpreadMode,
    /// Where the scroll view is, and what it knows of the pages.
    scroll: ScrollView,
    direction: Direction,
    /// Around the pages: the toolbar, the about window, the status line and the window title.
    chrome: Chrome,
    settings: AppSettings,
    /// The settings window: open or not, its tab, what is typed into its search field, and where it is.
    settings_ui: SettingsWindow,
    reading: crate::reading::Tracker,
    habits: crate::habits::Window,
    overview: crate::overview::Overview,
    library: Library,
    /// Reading on other devices in the home network.
    lan: crate::lan::Window,
    /// Asked for where no egui context is at hand.
    open_overview: bool,
    /// What the page slider is doing: dragged, scrubbed, or moved with the wheel.
    slider: SliderHold,
    accordion: Accordion,
    /// What is drawn over or instead of the plain page: the ghost of the next page, color filters, the spoiler cover and depth.
    effects: Effects,
    /// Zoom and pan of the page, and the glide towards them.
    camera: ZoomPan,
    /// Help while reading: jumps back, reminders to rest, and the menu under the thumb.
    aids: ReadingAids,
    /// Quarter turns of pages, until the program is closed.
    turned: HashMap<PathBuf, HashMap<usize, u8>>,
    /// Pages at which the reader moved the pairs on, until the program is closed.
    pairs_moved: HashMap<PathBuf, BTreeSet<usize>>,
    /// Where the pages are drawn.
    page_area: egui::Vec2,
    /// The middle of that area on screen.
    page_middle: Option<egui::Pos2>,
    page_menu: page_menu::PageMenu,
    pins: pins::Pinboard,
    /// Views that can move to windows of their own.
    windows: SideWindows,
    /// Jumping to a pin and back.
    pin_jump: PinJump,

    /// The comic that is open, and what was found on its pages.
    comic: ComicSession,
    analyzer: Analyzer,
    /// The guided view: on or not, where it is among the panels, and where it stops.
    guide: GuidedView,
    /// The guided view moving from one part of the page to the next.
    view: ViewMove,
    wheel: crate::wheel::Wheel,
    /// Pages going by while a key or the mouse button is held.
    riffle: crate::riffle::Riffle,
    /// What is shown over the pages: the panel map and the translation, with the page to translate again.
    overlays: Overlays,
    history: crate::history::History,
    incognito: Incognito,
    /// Models: what is being downloaded, the list of those on disk, and what each service offers.
    downloads: Downloads,
    /// Clicking on the page to pick something: the tool, an area being dragged, and the requests it made.
    pick: Picking,
    /// The windows that make something to share: cut-outs, cards and clips.
    studios: Studios,
    /// Ctrl+click on a balloon reads it aloud.
    speech: read_aloud::ReadAloud,
    /// The field that finds everything the program can do.
    finder: find::Finder,
    looks: look::Sheet,
    #[cfg(feature = "online")]
    online: crate::online::Online,
    /// Whether the spoiler cover was on in the last frame.
    cover_on: bool,
}

impl CbzApp {
    pub fn new(ctx: egui::Context, initial_file: Option<PathBuf>, state: AppState) -> Self {
        install_lettering_font(&ctx);
        enlarge_small_text(&ctx);
        let cover_on = state.settings.cover_unread;
        let resume_target = state.last_file.map(|path| (path, state.last_page));

        let cleanup = &state.settings.cleanup;
        crate::trim::set(cleanup.crop, cleanup.straighten);
        let shelf = Shelf::new(ctx.clone());
        let analyzer = Analyzer::spawn(ctx.clone());
        let mut app = Self {
            waker: ctx.clone(),
            chrome: Chrome {
                fullscreen_fallback: state.settings.window.start_in_full_screen,
                ..Chrome::default()
            },
            aids: ReadingAids::default(),
            book: Book::default(),
            overlays: Overlays::default(),
            downloads: Downloads::default(),
            studios: Studios::default(),
            speech: Default::default(),
            pick: Picking::default(),
            retouch: Retouching::default(),
            effects: Effects::default(),
            camera: ZoomPan::default(),
            guide: GuidedView::default(),
            windows: SideWindows::default(),
            settings_ui: SettingsWindow::default(),
            view: ViewMove::default(),
            pin_jump: PinJump::default(),
            slider: SliderHold::default(),
            scroll: ScrollView::default(),
            shelf,
            spread_mode: state.settings.comfort.usual_view.layout,
            direction: Direction::default(),
            settings: state.settings,
            reading: crate::reading::Tracker::load(),
            habits: crate::habits::Window::default(),
            overview: crate::overview::Overview::default(),
            library: Library::default(),
            lan: Default::default(),
            open_overview: false,
            accordion: Accordion::default(),
            turned: HashMap::new(),
            pairs_moved: HashMap::new(),
            page_area: egui::Vec2::ZERO,
            page_middle: None,
            page_menu: Default::default(),
            pins: pins::Pinboard::default(),
            comic: ComicSession::default(),
            analyzer,
            wheel: crate::wheel::Wheel::default(),
            riffle: crate::riffle::Riffle::default(),
            history: state.history,
            incognito: Incognito::default(),
            finder: Default::default(),
            looks: Default::default(),
            #[cfg(feature = "online")]
            online: Default::default(),
            cover_on,
        };

        app.studios.cutouts.restore(&ctx);
        std::thread::spawn(crate::clips::unfinished::clean_up);
        let read = &app.history.entries;
        identity::start(
            (read.iter().map(|e| &e.id))
                .chain(app.reading.finished())
                .cloned(),
            read.iter().map(|e| e.path.clone()).collect(),
        );

        app.load_collected();
        if let Some(path) = initial_file {
            // Until that one is open, the last one is still the one to go on with.
            app.book.away = resume_target;
            app.open_file(path);
        } else if let Some(target) = resume_target {
            app.look_for_last(&ctx, target);
            if app.settings.resume_mode == ResumeMode::Prompt {
                app.go_home(&ctx);
            }
        } else {
            app.go_home(&ctx);
        }
        app
    }

    fn now(ctx: &egui::Context) -> f64 {
        ctx.input(|i| i.time)
    }
}

impl eframe::App for CbzApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let viewport_rect = ui.max_rect();
        crate::hotkeys::set_own(&self.settings.keys);
        self.settings.lock.apply();
        crate::lang::set(self.settings.comfort.language);
        self.chrome.look.update(&ctx, &mut self.settings.comfort);
        if let Some(note) = crate::state::take_damaged() {
            self.chrome.notice = Some(match self.chrome.notice.take() {
                Some(earlier) => format!("{earlier}\n{note}"),
                None => note,
            });
        }
        self.watch_window(&ctx);
        self.follow_cleanup(&ctx);
        self.handle_worker_events(&ctx);
        self.retouch_pages(&ctx);
        self.handle_analysis_events(&ctx);
        self.pair_pages();
        self.handle_input(&ctx);
        self.request_analysis();
        if self.library.take_details_changed()
            && let Some(path) = self.book.path.clone()
        {
            self.name_comic(&path);
        }
        self.save_place(&ctx);
        self.save_settings(&ctx);
        self.show_devices(&ctx);
        if let Some(item) = self
            .studios
            .cutouts
            .show_window(&ctx, self.studios.cards.open)
        {
            self.studios
                .cards
                .add_cutout(&ctx, item, &self.settings.card);
        }
        self.studios
            .cards
            .show_window(&ctx, &mut self.settings.card, &mut self.studios.cutouts);
        self.studios
            .clips
            .show_window(&ctx, &mut self.settings.clip, &mut self.settings.card);
        if let Some(change) = self.studios.clips.take_change() {
            self.studios.collected.follow(&change);
        }
        let spot = self.studios.clips.go_to.take();
        if let Some(spot) = spot.or_else(|| self.studios.cutouts.go_to.take()) {
            self.go_to_spot(&ctx, spot);
        }
        let look = &mut self.settings.card;
        let reel = &mut self.settings.reel;
        self.studios.reel.show_window(&ctx, reel, look);
        #[cfg(feature = "online")]
        self.show_online(&ctx);

        // The bird's-eye view has its own strip to slide along.
        let has_slider = self.is_page_shown();
        let floating = self.watch_rest(&ctx, viewport_rect);
        let dock_slider =
            self.chrome.hud && self.settings.always_show_slider && has_slider && !floating;

        self.draw_hud(ui, &ctx, viewport_rect, floating, dock_slider);
        // The library tells of its own bar later in the frame.
        if !self.library.is_open() {
            let over = if floating && self.chrome.hud {
                self.aids.bar_height
            } else {
                0.0
            };
            let bar = ui.available_rect_before_wrap().top();
            crate::theme::set_bar_bottom(&ctx, bar.max(viewport_rect.top() + over));
        }

        if self.overlays.panel_map && self.book.pages > 0 && !self.library.is_open() {
            egui::Panel::right("panel_map")
                .resizable(true)
                .default_size(300.0)
                .show(ui, |ui| self.draw_panel_map(ui));
        }

        if self.is_page_shown() {
            // Above the page, not over it.
            match self.pick.tool {
                tool::PickTool::Clip => {
                    egui::Panel::top("collect_bar").show(ui, |ui| self.draw_collect_bar(ui));
                }
                tool::PickTool::Cut => {
                    egui::Panel::top("cutting_bar").show(ui, |ui| self.draw_cutting_bar(ui));
                }
                _ => {}
            }
        }

        let viewport_rect = self.draw_look_sheet(ui, viewport_rect);
        self.make_room_for_settings(ui);
        let tried = self.try_look(&ctx);
        // What is written on the start screen needs a dark ground.
        let reading = self.book.pages > 0 && !self.library.is_open();
        let around = if reading {
            self.settings.comfort.background()
        } else {
            drawing::CANVAS_COLOR
        };
        let page = egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(around))
            .show(ui, |ui| {
                self.draw_canvas(ui);
            });
        self.end_try(tried);
        // Not over the panel map, which stands beside the page.
        let over_page = viewport_rect.with_max_x(page.response.rect.right());

        if has_slider && !dock_slider {
            self.draw_floating_slider(&ctx, over_page);
        }

        self.draw_accordion(&ctx, over_page);
        self.draw_thumb_menu(&ctx, viewport_rect);

        self.draw_settings_window(&ctx, viewport_rect);
        self.draw_about_window(&ctx);
        self.draw_shortcuts_window(&ctx);
        self.draw_find_window(&ctx);
        let name = self.book.path.as_ref().and_then(|p| p.file_name());
        let name = name.map(|name| {
            crate::library::shown_name(&crate::library::title_of(&name.to_string_lossy()))
        });
        let comic = name.as_deref().map(|name| crate::habits::Comic {
            name,
            page: self.book.page + 1,
            pages: self.book.pages,
            estimate: self.reading.estimate(),
        });
        let settings = &mut self.settings;
        if self.habits.show(&ctx, &self.reading.log, comic, settings) {
            self.settings_ui.tab = crate::options::Tab::Reading;
            self.settings_ui.search = tr("Reading stats");
            self.open_dialog(dialogs::Dialog::Settings);
        }
        self.draw_pins(&ctx);
        self.draw_overview_window(&ctx);
        self.draw_pins_window(&ctx);
        self.draw_xray_window(&ctx);
        self.watch_reading(&ctx);
        self.draw_messages(&ctx, page.response.rect);
        self.watch_quitting(&ctx);
        self.keep_collected();
        self.arrange_pages(&ctx);
        if self.aids.rest.is_asleep() {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        if let Some(gl) = gl {
            self.effects.color_filters.destroy(gl);
            self.effects.fog.destroy(gl);
            self.effects.parallax.destroy(gl);
            self.effects.foil.destroy(gl);
            self.effects.ghost.destroy(gl);
        }
        self.take_places();
        self.lan.close();
        self.pins.set_outside(false);
        self.pins.close();
        self.pins.forget_removed();
        self.library.keep_details();
        self.studios.cutouts.finish();
        self.reading.end_visit();
        self.keep_collected();
        // At once: the program ends right after this.
        self.state_to_save().save();
    }
}
