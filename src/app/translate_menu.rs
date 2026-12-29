// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The menu beside "Translate": what to translate, how, and into which language, with drawings.

use super::CbzApp;
use super::dialogs::Dialog;
use super::settings_translation::translator_rating;
use super::translation_ways::{self, Way};
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::theme;
use crate::tiles::{Pen, Tile, WindowSign, rows_of_tiles, signed_button, tile, tile_menu};
use crate::translate::{self, Engine};
use egui::containers::menu::SubMenuButton;
use egui::{Stroke, StrokeKind, vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Page,
    Comic,
    ReadAloud,
}

impl Job {
    const ALL: [Self; 3] = [Self::Page, Self::Comic, Self::ReadAloud];

    fn draw(self, pen: &Pen<'_>) {
        let accent = pen.colors.accent;
        let on_accent = pen.colors.on_accent;
        match self {
            Self::Page => {
                pen.page(58.0, 6.0);
                pen.balloon(80.0, 10.0, 46.0, 26.0, accent, on_accent);
            }
            Self::Comic => {
                for i in 0..3 {
                    let x = 12.0 + 48.0 * i as f32;
                    pen.sheet(pen.area(x, 8.0, 40.0, 56.0));
                    pen.fill(pen.area(x + 5.0, 40.0, 30.0, 19.0), pen.soft());
                    pen.balloon(x + 6.0, 13.0, 28.0, 18.0, accent, on_accent);
                }
            }
            Self::ReadAloud => {
                pen.balloon(26.0, 14.0, 58.0, 36.0, pen.soft(), pen.colors.surface);
                let wave = Stroke::new(3.0, accent);
                for (x, half) in [(96.0, 7.0), (107.0, 14.0), (118.0, 21.0), (129.0, 11.0)] {
                    pen.line(&[(x, 34.0 - half), (x, 34.0 + half)], wave);
                }
            }
        }
    }
}

/// `None` is the set-up put together by hand.
fn draw_way_picture(way: Option<Way>, pen: &Pen<'_>) {
    let accent = pen.colors.accent;
    let on_accent = pen.colors.on_accent;
    match way {
        Some(Way::Here) => {
            pen.sheet(pen.area(38.0, 6.0, 84.0, 52.0));
            pen.line(&[(62.0, 65.0), (98.0, 65.0)], pen.ink());
            pen.balloon(56.0, 14.0, 48.0, 26.0, accent, on_accent);
        }
        Some(Way::FreeWeb) => {
            pen.balloon(12.0, 18.0, 46.0, 28.0, accent, on_accent);
            pen.arrow(68.0, 86.0, 34.0);
            pen.globe(122.0, 36.0);
        }
        Some(Way::OwnKey) => {
            let ring = pen.at(50.0, 36.0);
            let stroke = Stroke::new(6.0, accent);
            pen.painter.circle_stroke(ring, 15.0, stroke);
            pen.line(&[(66.0, 36.0), (122.0, 36.0)], stroke);
            for x in [104.0, 118.0] {
                pen.line(&[(x, 36.0), (x, 52.0)], stroke);
            }
        }
        None => {
            for (y, x) in [(18.0, 62.0), (36.0, 104.0), (54.0, 80.0)] {
                pen.line(&[(34.0, y), (126.0, y)], pen.ink());
                let knob = pen.area(x - 6.0, y - 7.0, 12.0, 14.0);
                pen.painter
                    .rect(knob, 3.0, accent, pen.ink(), StrokeKind::Inside);
            }
        }
    }
}

impl CbzApp {
    pub(super) fn draw_translation_menu(&mut self, ui: &mut egui::Ui) {
        tile_menu(ui, 3, |ui, columns| {
            self.draw_translated(ui);
            let job = rows_of_tiles(ui, columns, &Job::ALL, |ui, job| self.job_tile(ui, job));
            match job {
                Some(Job::Page) => {
                    self.translate_visible();
                    ui.close();
                }
                Some(Job::Comic) => self.comic.translate_whole = !self.comic.translate_whole,
                Some(Job::ReadAloud) => self.toggle_read_aloud(),
                None => {}
            }
            ui.add_space(4.0);
            theme::strong(ui, tr("How to translate?"));
            self.draw_ways(ui, columns);
            ui.add_space(4.0);
            theme::strong(ui, tr("Languages and pages"));
            self.draw_languages(ui);
            ui.separator();
            let all = signed_button(ui, "All settings of translation", WindowSign::Settings);
            if all
                .on_hover_text(tr("Every translator and model, and keys"))
                .clicked()
            {
                self.settings_ui.tab = crate::options::Tab::Translation;
                self.settings_ui.search.clear();
                self.open_dialog(Dialog::Settings);
                ui.close();
            }
        });
    }

    /// How much of the comic is translated.
    fn draw_translated(&self, ui: &mut egui::Ui) {
        let total = self.book.pages;
        if total == 0 {
            ui.weak(tr("Open a comic to translate it."));
            return;
        }
        let done = self.translated_count();
        ui.weak(tr(format!(
            "{done} of {total} pages translated to {}",
            self.settings.translation.target_language
        )));
        if done > 0 {
            ui.add(egui::ProgressBar::new(done as f32 / total as f32).desired_height(6.0));
        }
    }

    fn translate_visible(&mut self) {
        self.overlays.translation = true;
        for page in self.visible_pages() {
            if self.is_page_translated(page) {
                self.retry_translation(page);
            }
        }
    }

    fn job_tile(&self, ui: &mut egui::Ui, job: Job) -> egui::Response {
        let comic = self.book.pages > 0;
        let mut enabled = comic;
        let mut on = false;
        let mut key = None;
        let (name, gives, how) = match job {
            Job::Page => {
                let pages = self.visible_pages();
                let again = comic && pages.iter().any(|&page| self.is_page_translated(page));
                let (name, gives) = if again {
                    ("This page again", "A new translation of what is on screen")
                } else {
                    ("This page", "Its balloons in your language")
                };
                (name, gives, "All other pages keep their translation")
            }
            Job::Comic => {
                on = self.comic.translate_whole;
                let gives = if self.settings.translation.engine.is_free_web() {
                    enabled = false;
                    "Not with the free ones, they block whole comics"
                } else if comic && self.translated_count() >= self.book.pages {
                    enabled = false;
                    "Every page is translated"
                } else if on {
                    "Click to stop, finished pages are kept"
                } else {
                    "Every page in the background, to read later"
                };
                let how = "Works through every page in the background and keeps the result";
                ("Whole comic", gives, how)
            }
            Job::ReadAloud => {
                enabled = true;
                on = self.settings.speech.on;
                key = Some(hotkeys::primary_label(Action::ToggleReadAloud));
                let how = "Ctrl+click a balloon to hear its text";
                ("Read aloud", "Ctrl+click a balloon to hear it", how)
            }
        };
        let gives = if enabled || comic {
            gives
        } else {
            super::toolbar::NO_COMIC
        };
        let look = Tile {
            name: tr(name),
            gives: tr(gives),
            key,
            enabled,
            on,
        };
        tile(ui, look, |pen| job.draw(pen)).on_hover_text(tr(how))
    }

    /// The usual ways, with a set-up of the reader's own where there is one, and what the chosen
    /// one still needs.
    fn draw_ways(&mut self, ui: &mut egui::Ui, columns: usize) {
        let now = Way::of(&self.settings.translation);
        let mut ways: Vec<Option<Way>> = Way::ALL.map(Some).to_vec();
        let settings = &self.settings;
        if translation_ways::has_own(&settings.translation, &settings.translation_ways) {
            ways.push(None);
        }
        let picked = rows_of_tiles(ui, columns, &ways, |ui, way| {
            let (name, gives, about) = match way {
                Some(way) => {
                    let gives = match way {
                        Way::Here => "Private, works without internet",
                        Way::FreeWeb => "Needs no key, one page at a time",
                        Way::OwnKey => "Claude, Gemini or your own server, may cost money",
                    };
                    (way.label(), gives, way.about(&settings.translation))
                }
                None => (
                    "Own set-up",
                    "The reader and translator you put together",
                    "Every translator and model, and keys",
                ),
            };
            let look = Tile {
                name: tr(name),
                gives: tr(gives),
                key: None,
                enabled: true,
                on: way == now,
            };
            tile(ui, look, |pen| draw_way_picture(way, pen)).on_hover_text(tr(about))
        });
        if let Some(way) = picked {
            self.choose_way(way);
        }
        let t = &self.settings.translation;
        let way = Way::of(t);
        if way.is_none() {
            ui.weak(format!(
                "{} + {}",
                tr(t.reader.label()),
                tr(t.engine.label())
            ));
        }
        if way == Some(Way::OwnKey) {
            let (name, model) = if t.engine == Engine::SameAsReader {
                (t.reader.label(), &t.reader_model)
            } else {
                (t.engine.label(), &t.engine_model)
            };
            ui.weak(if model.is_empty() {
                tr(name)
            } else {
                format!("{}: {model}", tr(name))
            });
            if translation_ways::is_keyless(t) {
                let missing = tr("The key is missing. It goes into the settings of translation.");
                ui.colored_label(ui.visuals().warn_fg_color, missing);
            }
        } else if way.is_some() {
            ui.weak(tr(t.engine.label()));
        }
        if t.engine != Engine::SameAsReader {
            translator_rating(ui, t);
        }
        let mut needed = translation_ways::needed(t);
        needed.retain(|item| !item.is_installed());
        if !needed.is_empty() && !self.draw_needed(ui, &needed) {
            ui.horizontal(|ui| self.draw_download_all(ui, &needed));
        }
    }

    pub(super) fn choose_way(&mut self, way: Option<Way>) {
        let settings = &mut self.settings;
        translation_ways::choose(
            way,
            &mut settings.translation,
            &mut settings.translation_ways,
        );
    }

    fn draw_languages(&mut self, ui: &mut egui::Ui) {
        let settings = &mut self.settings;
        row(ui, "Translate into:", |ui| {
            languages(ui, &mut settings.translation.target_language, false);
        });
        if settings.translation.needs_source_language() {
            row(ui, "Comic language:", |ui| {
                languages(ui, &mut settings.translation.source_language, true);
            });
        }
        row(ui, "Pages to translate ahead:", |ui| {
            ui.spacing_mut().slider_width = (ui.available_width() - 60.0).max(80.0);
            let ahead = 0..=crate::state::MOST_AHEAD;
            ui.add(egui::Slider::new(&mut settings.translate_ahead, ahead).logarithmic(true));
        });
        if settings.translation.engine.is_free_web() {
            ui.weak(tr("The free web translators work one page ahead at most."));
        }
    }
}

/// A choice behind its name, all beginning at the same place.
fn row(ui: &mut egui::Ui, name: &str, draw: impl FnOnce(&mut egui::Ui)) {
    const NAME: f32 = 184.0;
    ui.horizontal(|ui| {
        let start = ui.cursor().left();
        ui.label(tr(name));
        ui.add_space((start + NAME - ui.cursor().left()).max(0.0));
        theme::outlined(ui, draw);
    });
}

/// The languages to choose from, in a menu of their own: a list that drops down would close the
/// menu it is in. Of the comic's language, the program can find out itself.
fn languages(ui: &mut egui::Ui, chosen: &mut String, of_comic: bool) {
    const DETECT: &str = "Detect automatically";
    let name = if of_comic && translate::iso_code(chosen).is_none() {
        DETECT
    } else {
        chosen.as_str()
    };
    let button = egui::Button::new(tr(name))
        .right_text(SubMenuButton::arrow_atom(None))
        .min_size(vec2(ui.available_width(), theme::CONTROL));
    SubMenuButton::from_button(button).ui(ui, |ui| {
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .show(ui, |ui| {
                if of_comic {
                    ui.selectable_value(chosen, String::new(), tr(DETECT));
                }
                for (name, _, _) in translate::LANGUAGES {
                    if of_comic || !translate::READ_ONLY_LANGUAGES.contains(name) {
                        ui.selectable_value(chosen, (*name).to_owned(), tr(*name));
                    }
                }
            });
    });
}
