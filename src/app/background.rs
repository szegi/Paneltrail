// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Work done away from the window: asking the analyzer for panels, balloons and depth, taking in what it and the page loader send back, and getting pages ready to draw.

use super::CbzApp;
use super::balloon_text::BlankBalloon;
use super::drawing::{SPREAD_GAP, fit_size};
use super::groups::{SpreadMode, StopTarget};
use super::settings_models::{DownloadState, ModelList};
use super::strip;
use super::tool::PickTool;
use crate::analysis::{AnalysisEvent, Downloadable, Generation, PageIndex};
use crate::cards;
use crate::comfort;
use crate::geometry::NormRect;
use crate::guided;
use crate::lang::tr;
use crate::loader::{Event, PageId};
use crate::panels::DetectorKind;
use crate::scale;
use crate::shelf::{self, Place};
use crate::translate::{self, ModelSource};

impl CbzApp {
    // ---- Background analysis -----------------------------------------------------------

    pub(super) fn request_analysis(&mut self) {
        if self.book.pages == 0 {
            return;
        }
        let visible = self.visible_pages();
        if let Some(&first) = visible.first() {
            self.analyzer.look_at(PageIndex::new(first));
        }
        if self.guide.on
            || self.overlays.panel_map
            || self.page_menu.spot.is_some()
            || self.covering()
            || self.settings.depth_effect
            // Its pictures show the panels, and it tries the cover on the page.
            || self.looks.open
            || matches!(
                self.pick.tool,
                PickTool::Card | PickTool::Clip | PickTool::Cut | PickTool::Pin
            )
            || self.pin_jump.under.is_some()
        {
            let kind = self.settings.detector;
            let mut wanted = visible.clone();
            if let Some(&last) = visible.last()
                && last + 1 < self.book.pages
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
                        if self.comic.analysis.balloon_boxes_requested.insert(page) {
                            self.analyzer
                                .balloons(self.book.generation, PageIndex::new(page));
                        }
                    }
                }
            }
            for page in wanted {
                if self.comic.analysis.panels_requested.insert((page, kind)) {
                    self.analyzer.detect(
                        self.book.generation,
                        PageIndex::new(page),
                        kind,
                        self.settings.custom_model.clone(),
                    );
                }
            }
        }
        let pop = self.settings.bubble_pop;
        if (self.pick.tool == PickTool::Card || pop) && Downloadable::BalloonFinder.is_installed() {
            let mut wanted = visible.clone();
            // The next page too, so that its balloons pop as soon as it is turned to.
            wanted.extend(
                visible
                    .last()
                    .map(|last| last + 1)
                    .filter(|next| pop && *next < self.book.pages),
            );
            for &page in &wanted {
                if self.comic.analysis.balloon_boxes_requested.insert(page) {
                    self.analyzer
                        .balloons(self.book.generation, PageIndex::new(page));
                }
            }
            if pop {
                self.request_cut_balloons(&wanted);
            }
        }
        if self.settings.translation.engine.is_free_web() {
            self.comic.translate_whole = false;
        }
        if self.overlays.translation || self.comic.translate_whole {
            self.request_translations(&visible);
        }
    }

    /// Has the balloons of `wanted` pages cut out, and forgets those of pages far away.
    fn request_cut_balloons(&mut self, wanted: &[usize]) {
        const KEPT_AROUND: usize = 3;
        let near = |page: &usize| page.abs_diff(self.book.page) <= KEPT_AROUND;
        self.comic
            .analysis
            .cut_balloons
            .retain(|page, _| near(page));
        self.comic.analysis.cut_balloons_requested.retain(near);
        for &page in wanted {
            if let Some(Ok(balloons)) = self.comic.analysis.balloon_boxes.get(&page)
                && !balloons.is_empty()
                && self.comic.analysis.cut_balloons_requested.insert(page)
            {
                self.analyzer.cut_balloons(
                    self.book.generation,
                    PageIndex::new(page),
                    balloons.clone(),
                );
            }
        }
    }

    pub(super) fn fetch_models(&mut self, source: ModelSource, ctx: &egui::Context) {
        self.downloads
            .lists
            .lists
            .insert(source, ModelList::Loading);
        let settings = self.settings.translation.clone();
        let tx = self.downloads.lists.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send((source, translate::list_models(source, &settings)));
            ctx.request_repaint();
        });
    }

    pub(super) fn handle_analysis_events(&mut self, ctx: &egui::Context) {
        for (source, result) in self.downloads.lists.rx.try_iter() {
            let list = match result {
                Ok(names) => ModelList::Ready(names),
                Err(message) => ModelList::Failed(message),
            };
            self.downloads.lists.lists.insert(source, list);
        }
        self.cut_along_paper(ctx);
        for event in self.analyzer.poll_events() {
            match event {
                AnalysisEvent::Panels {
                    generation,
                    page,
                    kind,
                    result,
                } if generation == self.book.generation => {
                    let page = page.get();
                    let comic = self.book.path.as_deref();
                    let by_hand = comic.and_then(|comic| crate::cuts::on(comic, page));
                    if by_hand.is_some() {
                        self.comic.analysis.by_hand.insert(page);
                    }
                    let result = by_hand.map_or(result, Ok);
                    self.comic.analysis.panels.insert((page, kind), result);
                }
                AnalysisEvent::TranslationsKept { generation, pages }
                    if generation == self.book.generation =>
                {
                    self.comic
                        .analysis
                        .translated
                        .extend(pages.into_iter().map(|(page, how)| (page.get(), how)));
                }
                AnalysisEvent::Translated {
                    generation,
                    page,
                    fingerprint,
                    result,
                } if generation == self.book.generation => {
                    self.comic
                        .analysis
                        .page_translated((page.get(), fingerprint), result);
                }
                AnalysisEvent::TranslationLoaded {
                    generation,
                    page,
                    fingerprint,
                    translation,
                    balloons,
                } if generation == self.book.generation => {
                    self.translation_loaded(ctx, (page.get(), fingerprint), translation, balloons);
                }
                AnalysisEvent::Depth {
                    generation,
                    page,
                    kind,
                    result,
                } if generation == self.book.generation => {
                    self.depth_found(ctx, generation, (page.get(), kind), result);
                }
                AnalysisEvent::Paper {
                    generation,
                    page,
                    map,
                } if generation == self.book.generation => {
                    self.comic.analysis.paper.insert(page.get(), map);
                }
                AnalysisEvent::Balloons {
                    generation,
                    page,
                    result,
                } if generation == self.book.generation => {
                    self.comic.analysis.balloon_boxes.insert(page.get(), result);
                }
                AnalysisEvent::BalloonsCut {
                    generation,
                    page,
                    cut,
                } if generation == self.book.generation => {
                    self.balloons_cut(ctx, page.get(), cut);
                }
                AnalysisEvent::Card {
                    generation,
                    page,
                    result,
                } if generation == self.book.generation => {
                    self.card_cut(ctx, page.get(), result);
                }
                AnalysisEvent::Extracted { request, result } => {
                    self.cutout_arrived(ctx, request, result);
                }
                AnalysisEvent::Xray { request, result } => {
                    if let Some(popup) = &mut self.comic.picks.xray_popup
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
                        .states
                        .insert(item, DownloadState::Running { received, total });
                }
                AnalysisEvent::Downloaded { item, result } => {
                    self.download_finished(item, result);
                }
                _ => {}
            }
        }
    }

    fn translation_loaded(
        &mut self,
        ctx: &egui::Context,
        key: (usize, String),
        translation: translate::PageTranslation,
        balloons: Vec<Option<crate::lettering::Balloon>>,
    ) {
        // Asked to translate it again in the meantime: wait for the new one.
        if self.comic.analysis.translated.contains(&key) {
            // Or else the reader would go on waiting: nothing on the page changes.
            if self.overlays.translation && self.visible_pages().contains(&key.0) {
                if translation.untouched {
                    let language = &self.settings.translation.target_language;
                    let text = format!("Page {}: already in {language}", key.0 + 1);
                    self.say_briefly(ctx, text);
                } else if translation.bubbles.is_empty() {
                    self.say_briefly(ctx, "No text was found on this page");
                }
            }
            let blank = balloons
                .into_iter()
                .map(|balloon| balloon.map(|b| BlankBalloon::new(ctx, b)))
                .collect();
            self.comic.analysis.balloons.insert(key.clone(), blank);
            self.comic
                .analysis
                .translations
                .insert(key, Ok(translation));
        }
    }

    fn depth_found(
        &mut self,
        ctx: &egui::Context,
        generation: Generation,
        (page, kind): (usize, DetectorKind),
        result: Result<crate::depth::DepthMap, String>,
    ) {
        self.comic.analysis.depth_pending = None;
        let now = Self::now(ctx);
        let depth = result.map(|map| {
            let name = format!("depth_{generation}_{page}");
            let options = egui::TextureOptions::LINEAR;
            (ctx.load_texture(name, map.image(), options), now)
        });
        self.comic.analysis.depths.insert((page, kind), depth);
    }

    fn balloons_cut(
        &mut self,
        ctx: &egui::Context,
        page: usize,
        cut: Vec<Option<(image::RgbaImage, NormRect)>>,
    ) {
        let textures = cut.into_iter().map(|cut| {
            let (image, area) = cut?;
            let size = [image.width() as usize, image.height() as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
            let options = egui::TextureOptions::LINEAR;
            Some((ctx.load_texture("cut_balloon", image, options), area))
        });
        self.comic
            .analysis
            .cut_balloons
            .insert(page, textures.collect());
    }

    fn card_cut(
        &mut self,
        ctx: &egui::Context,
        page: usize,
        result: Result<cards::Source, String>,
    ) {
        self.comic.picks.card_pending = None;
        let note = std::mem::take(&mut self.comic.picks.card_note);
        match result {
            Ok(source) => {
                let path = self.book.path.clone().unwrap_or_default();
                let title = self.comic.title.as_deref();
                let origin = cards::Origin::new(cards::comic_name(title, &path), page, note);
                let cards = &mut self.studios.cards;
                cards.start(ctx, source, origin, &self.settings.card);
            }
            Err(message) => self.comic.card_error = Some(message),
        }
    }

    fn download_finished(&mut self, item: Downloadable, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.downloads.states.remove(&item);
            }
            Err(message) => {
                self.downloads
                    .states
                    .insert(item, DownloadState::Failed(message));
            }
        }
        match item {
            Downloadable::Detector(kind) => self.comic.analysis.forget_detector(kind),
            Downloadable::OfflineReader
            | Downloadable::MangaReader
            | Downloadable::Translator(_) => self.comic.analysis.forget_failed_translations(),
            Downloadable::Segmenter => self.pick.extract_error = None,
            Downloadable::DepthModel => self.comic.analysis.depths.clear(),
            Downloadable::SeriesNames => self.library.compare_again(),
            // Noticed by `follow_cleanup`.
            Downloadable::Upscaler | Downloadable::Colorizer => {}
            Downloadable::BalloonFinder => self.comic.analysis.balloon_boxes_requested.clear(),
            Downloadable::Voice(_) => self.speech.speaker.forget_error(),
        }
    }

    /// Starts over with the pages if they are to look different.
    pub(super) fn follow_cleanup(&mut self, ctx: &egui::Context) {
        let cleanup = &self.settings.cleanup;
        let reshaped = crate::trim::set(cleanup.crop, cleanup.straighten);
        let job = cleanup.job();
        if !reshaped && job == self.retouch.job {
            return;
        }
        self.retouch.job = job;
        self.retouch.error = None;
        self.comic.retouched.clear();
        self.comic.improved.clear();
        self.comic.unimproved.clear();
        if let Some(retoucher) = &self.retouch.worker {
            retoucher.want(job, Vec::new());
        }
        self.comic.textures.clear();
        self.comic.page_errors.clear();
        self.shelf.renew(ctx);
        if reshaped {
            self.forget_places();
        }
    }

    /// Everything measured on the pages is out of date: they have another shape now.
    fn forget_places(&mut self) {
        self.book.generation = self.book.generation.next();
        if let Some(path) = self.book.path.clone() {
            self.analyzer.open(self.book.generation, path);
        }
        self.overview.clear();
        self.comic.forget_places();
        self.pick.preview.clear();
        self.reset_view();
        self.guide.pending_stop = Some(StopTarget::First);
    }

    /// Has the pages on screen and the next ones improved in the background.
    pub(super) fn retouch_pages(&mut self, ctx: &egui::Context) {
        let Some(comic) = self.book.path.as_deref() else {
            return;
        };
        let comic: std::sync::Arc<std::path::Path> = comic.into();
        while let Some((id, job, result)) = self.retouch.worker.as_ref().and_then(|r| r.next()) {
            if id.comic != comic || job != self.retouch.job {
                continue;
            }
            // It was put away in the meantime, and is improved again when it is back.
            if !self.comic.textures.contains_key(&id.page) {
                continue;
            }
            self.comic.retouched.insert(id.page);
            match result {
                Ok(Some(image)) => {
                    self.comic.improved.insert(id.page);
                    let texture = shelf::upload(ctx, &id, image);
                    if let Some(before) = self.comic.textures.insert(id.page, texture) {
                        self.comic.unimproved.insert(id.page, before);
                    }
                }
                Ok(None) => {}
                Err(message) => self.retouch.error = Some(message),
            }
        }
        self.comic
            .retouched
            .retain(|page| self.comic.textures.contains_key(page));
        self.comic
            .improved
            .retain(|page| self.comic.retouched.contains(page));
        // Only near the page being read: they are large.
        let near = self.book.page.saturating_sub(2)..self.book.page + 6;
        self.comic
            .unimproved
            .retain(|page, _| near.contains(page) && self.comic.improved.contains(page));
        if self.retouch.job.is_empty() {
            return;
        }
        let step = self.step_size();
        let pages = self.book.page..(self.book.page + 3 * step).min(self.book.pages);
        let pages: Vec<PageId> = pages
            .filter(|page| {
                self.comic.textures.contains_key(page) && !self.comic.retouched.contains(page)
            })
            .map(|page| PageId {
                comic: comic.clone(),
                page,
            })
            .collect();
        let retoucher = self
            .retouch
            .worker
            .get_or_insert_with(|| crate::retouch::Retoucher::spawn(ctx.clone()));
        retoucher.want(self.retouch.job, pages);
    }

    /// How many times larger the guided view shows the page than all of it would be.
    fn close_up(&self, page: usize) -> f32 {
        if !self.guide.on {
            return 1.0;
        }
        let Some(texture) = self.comic.textures.get(&page) else {
            return 1.0;
        };
        let size = comfort::turned_size(texture.size_vec2(), self.quarters(page));
        let area = egui::Rect::from_min_size(egui::Pos2::ZERO, self.page_area);
        let shown = guided::page_rect_for_view(self.view.to, size, area);
        shown.height() / fit_size(size, area.size()).y.max(1.0)
    }

    /// The room in which a page is drawn, so that it can be made in just that size.
    fn room_for(&self, page: usize, zoom: f32, pixels_per_point: f32) -> scale::Fit {
        if self.in_strip() {
            // Slices of a long strip are seldom large, and are shown at the strip's width
            // whatever their height.
            let width = strip::width(self.page_area.x, self.settings.comfort.fit_width);
            let area = egui::vec2(width, f32::MAX.sqrt());
            return scale::room(area, zoom, pixels_per_point).in_full();
        }
        let mut area = self.page_area;
        if self.settings.comfort.fit_width && !self.guide.on {
            // The page may be of any height.
            area.y = f32::MAX.sqrt();
        }
        if self.spread_mode == SpreadMode::Double {
            let pairs = &self.comic.pairs;
            let first = if page == self.book.page {
                page
            } else {
                pairs.start_of(page)
            };
            if pairs.pages_at(first, self.book.pages) == 2 {
                area.x = (area.x - SPREAD_GAP) * 0.5;
            }
        }
        if self.quarters(page) % 2 == 1 {
            area = area.yx();
        }
        let fit = scale::room(area, zoom, pixels_per_point);
        // Parts of the page are enlarged there, each differently.
        if self.guide.on || self.settings.bubble_pop {
            fit.in_full()
        } else {
            fit
        }
    }

    /// Keeps the pages in graphics memory that can be needed next. See [`Shelf`].
    pub(super) fn arrange_pages(&mut self, ctx: &egui::Context) {
        let density = ctx.pixels_per_point();
        let usual = self.room_for(self.book.page, 1.0, density);
        if let Some((path, page)) = &self.book.opening {
            self.shelf.want_first(path, *page, usual);
        } else if let Some(path) = &self.book.path {
            let place = Place {
                comic: path.as_path().into(),
                total: self.book.pages,
                page: self.book.page,
                // In the scroll view several pages are on screen at once, and a few below.
                step: if self.in_strip() {
                    self.scroll.shown.len().max(1)
                } else {
                    self.step_size()
                },
                sharp: if self.overview.is_open() || self.windows.overview.is_open() {
                    self.comic.sharp_pages.clone()
                } else {
                    Vec::new()
                },
                fits: self
                    .visible_pages()
                    .into_iter()
                    .map(|page| {
                        let zoom = self.camera.zoom * self.close_up(page);
                        (page, self.room_for(page, zoom, density))
                    })
                    .collect(),
                usual,
                improved: self.comic.improved.clone(),
            };
            let next = self.comic.next_comic.as_ref().map(|(_, page)| *page);
            self.shelf.arrange(
                ctx,
                Self::now(ctx),
                &place,
                next,
                &mut self.comic.textures,
                &mut self.comic.page_errors,
            );
        } else if let Some((path, page)) = &self.book.resume_target {
            self.shelf.want_first(path, *page, usual);
        }
    }

    pub(super) fn handle_worker_events(&mut self, ctx: &egui::Context) {
        self.hear_of_last(ctx);
        self.hear_of_arrival();
        let open = match &self.book.opening {
            Some((path, _)) => Some(path.clone()),
            None => self.book.path.clone(),
        };
        let visible = self.visible_pages();
        let sharp = self.comic.sharp_pages.clone();
        let first = self.book.opening.as_ref().map(|(_, page)| *page);
        let events = self.shelf.poll(ctx, open.as_deref(), |id| {
            open.as_deref() == Some(&*id.comic)
                && (first == Some(id.page)
                    || visible.contains(&id.page)
                    || sharp.contains(&id.page))
        });
        for event in events {
            match event {
                Event::Opened(path, comic) => {
                    if self
                        .book
                        .opening
                        .as_ref()
                        .is_some_and(|(p, _)| **p == *path)
                    {
                        self.show_opened(comic);
                    }
                }
                Event::OpenError(path, message) => {
                    if self
                        .book
                        .opening
                        .as_ref()
                        .is_some_and(|(p, _)| **p == *path)
                    {
                        self.book.opening = None;
                        let name = path.file_name().unwrap_or(path.as_os_str());
                        let name = name.to_string_lossy();
                        self.chrome.status = Some(format!(
                            "{}\n{}",
                            tr(format!("Cannot open {name}")),
                            tr(message)
                        ));
                        self.book.failed = Some(path.to_path_buf());
                        // Not the name of the comic that was open before.
                        ctx.send_viewport_cmd(egui::ViewportCommand::Title("Paneltrail".into()));
                    }
                }
                Event::Page(id, Ok(image)) => {
                    self.comic.page_errors.remove(&id.page);
                    if self.comic.improved.contains(&id.page) {
                        continue;
                    }
                    if !self.comic.textures.contains_key(&id.page) {
                        self.comic.retouched.remove(&id.page);
                    }
                    let texture = shelf::upload(ctx, &id, image);
                    self.comic.textures.insert(id.page, texture);
                }
                Event::Page(id, Err(message)) => {
                    self.comic.page_errors.insert(id.page, message);
                }
                Event::Following(..) => {}
            }
        }
        if let Some(title) = self.chrome.new_title.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                "{title} — Paneltrail"
            )));
        }
        if self.comic.next_comic.is_none()
            && let Some(path) = self.book.path.as_ref().or(self.book.failed.as_ref())
            && let Some(next) = self.shelf.following(path)
        {
            self.comic.next_comic = Some((next.to_owned(), self.history.start_of(next)));
        }
    }
}
