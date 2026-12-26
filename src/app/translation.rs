// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Translating pages: asking for translations ahead of the reader, and lettering them over the page.

use super::CbzApp;
use super::balloon_text::paint_balloon;
use crate::analysis::PageIndex;
use crate::geometry::NormRect;
use crate::lang::tr;
use crate::translate;

impl CbzApp {
    /// Translates the visible pages first, then, one at a time, pages the reader asked for
    /// again and the ones coming up.
    pub(super) fn request_translations(&mut self, visible: &[usize]) {
        /// A comic may have hundreds of pages; only those around the reader stay loaded.
        const KEPT_AROUND: usize = 2;
        /// Pages translated at once while the reader waits for one of them.
        const MOST_AT_ONCE: usize = 2;
        /// The same for offline engines, where pages the reader has left only wait their turn.
        const MOST_AT_ONCE_OFFLINE: usize = 6;

        translate::turns::show(self.book.generation, visible);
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
        self.comic
            .analysis
            .translations
            .retain(|key, result| near(key) || (result.is_err() && key.1 == fingerprint));
        self.comic.analysis.balloons.retain(|key, _| near(key));
        self.comic
            .analysis
            .translations_requested
            .retain(|key| near(key));

        for page in first..=(last + 1).min(self.book.pages - 1) {
            if self.comic.analysis.translated.contains(&key(page))
                && self.comic.analysis.translations_requested.insert(key(page))
            {
                self.analyzer.load_translation(
                    self.book.generation,
                    PageIndex::new(page),
                    fingerprint.clone(),
                );
            }
        }

        let settled = |app: &Self, page: usize| {
            let key = key(page);
            app.comic.analysis.translated.contains(&key)
                || app.comic.analysis.translating.contains(&key)
                || matches!(app.comic.analysis.translations.get(&key), Some(Err(_)))
        };
        for &page in visible {
            if self.comic.analysis.translating.len() < most_at_once && !settled(self, page) {
                // It may be waiting to be translated again; the stored text will not do then.
                let refresh = self.comic.retranslate.contains(&page);
                self.comic.retranslate.retain(|&waiting| waiting != page);
                self.start_translation(page, refresh);
            }
        }
        if !self.comic.analysis.translating.is_empty() {
            return;
        }
        if let Some(page) = self.comic.retranslate.pop_front() {
            self.start_translation(page, true);
        } else if !self.translating_ahead_paused() {
            let next = translate::ahead::next_page(
                last,
                self.book.pages,
                self.pages_ahead(),
                self.comic.translate_whole,
                |page| settled(self, page),
            );
            if let Some(page) = next {
                self.start_translation(page, false);
            }
        }
    }

    pub(super) fn start_translation(&mut self, page: usize, refresh: bool) {
        self.comic
            .analysis
            .translating
            .insert((page, self.settings.translation.fingerprint()));
        self.analyzer.translate(
            self.book.generation,
            PageIndex::new(page),
            self.settings.translation.clone(),
            self.direction.rtl(),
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
        self.comic
            .analysis
            .translations
            .iter()
            .filter(|(key, result)| key.1 == fingerprint && result.is_err())
            .count()
            >= enough
    }

    /// Translates one page again, keeping all others.
    pub(super) fn retry_translation(&mut self, page: usize) {
        let key = (page, self.settings.translation.fingerprint());
        if self.comic.analysis.translating.contains(&key) || self.comic.retranslate.contains(&page)
        {
            return;
        }
        self.comic.analysis.translations.remove(&key);
        self.comic.analysis.translations_requested.remove(&key);
        self.comic.analysis.translated.remove(&key);
        if self.visible_pages().contains(&page) {
            self.start_translation(page, true);
        } else {
            self.comic.retranslate.push_back(page);
        }
    }

    /// Pages of this comic translated with the current settings.
    fn translated_count(&self) -> usize {
        let fingerprint = self.settings.translation.fingerprint();
        self.comic
            .analysis
            .translated
            .iter()
            .filter(|(page, f)| *page < self.book.pages && *f == fingerprint)
            .count()
    }

    // ---- Translation overlay, status chip and panel map ------------------------------

    pub(super) fn draw_translation_overlay(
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
            let Some(Ok(translation)) = self.comic.analysis.translations.get(&key) else {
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
                    .on_hover_text(tr(&bubble.original));
            }
        }
    }

    /// Writes a page's translation into its balloons, or into plain boxes over text that is
    /// not in a balloon.
    pub(super) fn draw_page_translation(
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
    pub(super) fn write_translation(
        &self,
        painter: &egui::Painter,
        key: &(usize, String),
        page_rect: egui::Rect,
        smallest_font: f32,
        within: Option<&NormRect>,
    ) {
        let Some(Ok(translation)) = self.comic.analysis.translations.get(key) else {
            return;
        };
        let balloons = self.comic.analysis.balloons.get(key);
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

    /// How far translating ahead (or the whole comic) has come.
    pub(super) fn draw_translation_progress(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let visible = self.visible_pages();
            let working = self
                .comic
                .analysis
                .translating
                .iter()
                .map(|(page, _)| *page)
                .find(|page| !visible.contains(page));
            let paused = self.translating_ahead_paused();
            let done = format!(
                "{} of {} pages translated",
                self.translated_count(),
                self.book.pages
            );
            let news = match working {
                _ if paused => Some("paused after errors".to_owned()),
                Some(page) => Some(format!("working on page {}", page + 1)),
                None => None,
            };
            ui.weak(match news {
                Some(news) => format!("{} · {}", tr(done), tr(news)),
                None => tr(done),
            });
            if !paused {
                self.draw_whole_comic_button(ui);
            } else if ui.button(tr("Continue")).clicked() {
                self.comic.analysis.forget_failed_translations();
            }
        });
    }

    fn draw_whole_comic_button(&mut self, ui: &mut egui::Ui) {
        if self.settings.translation.engine.is_free_web() {
            // These services block whoever sends them entire comics.
            return;
        }
        if self.translated_count() >= self.book.pages {
            self.comic.translate_whole = false;
        } else if self.comic.translate_whole {
            if ui
                .button(tr("Stop"))
                .on_hover_text(tr(
                    "Stop translating the whole comic; finished pages are kept",
                ))
                .clicked()
            {
                self.comic.translate_whole = false;
            }
        } else if ui
            .button(tr("Translate whole comic"))
            .on_hover_text(tr(
                "Works through every page in the background and keeps the result",
            ))
            .clicked()
        {
            self.comic.translate_whole = true;
        }
    }

    /// Toolbar menu next to "Translate".
    pub(super) fn draw_translation_menu(&mut self, ui: &mut egui::Ui) {
        let total = self.book.pages;
        if total == 0 {
            ui.label(tr("Open a comic to translate it."));
        } else {
            ui.label(tr(format!(
                "{} of {total} pages translated to {}",
                self.translated_count(),
                self.settings.translation.target_language
            )));
            self.draw_whole_comic_button(ui);
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(tr("Translate page"));
                self.overlays.retranslate_page = self.overlays.retranslate_page.clamp(1, total);
                ui.add(egui::DragValue::new(&mut self.overlays.retranslate_page).range(1..=total));
                if ui
                    .button(tr("again"))
                    .on_hover_text(tr("All other pages keep their translation"))
                    .clicked()
                {
                    self.overlays.translation = true;
                    self.retry_translation(self.overlays.retranslate_page - 1);
                    ui.close();
                }
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(tr("Pages to translate ahead:"));
            ui.add(
                egui::DragValue::new(&mut self.settings.translate_ahead)
                    .range(0..=crate::state::MOST_AHEAD),
            );
        });
        if self.settings.translation.engine.is_free_web() {
            ui.weak(tr("The free web translators work one page ahead at most."));
        }
    }
}
