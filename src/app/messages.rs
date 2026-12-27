//! What the program has to say, in one place: a card in the lower left corner that shows one
//! message at a time. An error comes before a download that is needed, that before work going on
//! and that before an offer. A word on what the reader just did goes over them all, as it is
//! gone in a moment.

use super::CbzApp;
use super::badges::Mode;
use super::dialogs::Dialog;
use super::settings_models::DownloadState;
use super::slider::SLIDER_OVERLAY_ZONE;
use super::tool::PickTool;
use crate::analysis::Downloadable;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::options::Tab;
use crate::panels::DetectorKind;
use crate::speech;
use crate::theme;
use crate::translate::offline::OfflinePack;
use crate::translate::{Engine, Reader, TranslationSettings};
use std::time::{Duration, Instant};

/// From the edges of the page.
const MARGIN: f32 = 16.0;
const WIDEST: f32 = 360.0;
/// Work that is done sooner than this is not worth a word.
const SOON: f64 = 0.4;

/// What a button of a message does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    /// This text is not shown again for this comic.
    Forget(String),
    CloseNotice,
    CloseUndo,
    BringBack,
    CloseEnd,
    NextComic,
    Library,
    TranslateAgain,
    TranslationOff,
    DepthOff,
    NoFinder,
    ToolOff,
    StopSpeech,
    ForgetSpeechError,
    OpenSettings(Tab),
    UseDetector(DetectorKind),
    NoDetector,
    CutPanels,
    TurnPage,
}

#[derive(Default)]
pub(super) struct Message {
    pub(super) text: String,
    failed: bool,
    /// Something is going on: a wheel turns beside the text.
    busy: bool,
    /// What the button "Download" gets. It is the main one then.
    pub(super) needed: Vec<Downloadable>,
    pub(super) main: Option<(String, Act)>,
    pub(super) plain: Option<(String, Act)>,
    /// What the cross in the corner does.
    pub(super) close: Option<Act>,
    /// Gone in a moment: clicks go to the page below.
    brief: bool,
}

impl Message {
    pub(super) fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    fn error(text: impl Into<String>, close: Act) -> Self {
        Self {
            failed: true,
            close: Some(close),
            ..Self::new(text)
        }
    }

    fn work(text: impl Into<String>) -> Self {
        Self {
            busy: true,
            ..Self::new(text)
        }
    }

    /// Models that something waits for, which `refuse` gives up.
    fn needs(text: &str, needed: Vec<Downloadable>, refuse: Act) -> Self {
        Self {
            needed,
            close: Some(refuse.clone()),
            plain: Some(("Not now".to_owned(), refuse)),
            ..Self::new(text)
        }
    }

    pub(super) fn with_main(mut self, name: impl Into<String>, act: Act) -> Self {
        self.main = Some((name.into(), act));
        self
    }

    pub(super) fn with_plain(mut self, name: impl Into<String>, act: Act) -> Self {
        self.plain = Some((name.into(), act));
        self
    }

    pub(super) fn with_close(mut self, act: Act) -> Self {
        self.close = Some(act);
        self
    }
}

/// The models without which a page cannot be translated, if that is why it failed.
fn missing_for(error: &str, settings: &TranslationSettings) -> Vec<Downloadable> {
    let japanese = error.contains("Japanese add-on") || error.contains("Japanese model");
    if !japanese && !error.contains("not downloaded yet") {
        return Vec::new();
    }
    let mut needed = Vec::new();
    if settings.reader == Reader::LocalManga {
        needed.push(if japanese {
            Downloadable::MangaReader
        } else {
            Downloadable::OfflineReader
        });
    }
    if let Some(pack) = settings.engine.single_pack() {
        needed.push(Downloadable::Translator(pack));
    } else if settings.engine == Engine::OpusMt {
        // Which pair of languages it takes is known from the text only.
        let named = |pack: &OfflinePack| error.starts_with(&pack.label());
        needed.extend(
            OfflinePack::all_opus()
                .find(named)
                .map(Downloadable::Translator),
        );
    }
    needed
}

/// Whether a card at the left would lie over the panel that is read while there is more room at
/// the right.
fn goes_right(area: egui::Rect, panel: egui::Rect) -> bool {
    area.right() - panel.right() > panel.left() - area.left() + 1.0
}

impl CbzApp {
    /// Says for a moment that something was done.
    pub(super) fn say_briefly(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        const SHOWN: Duration = Duration::from_millis(2500);
        // Not the clock of the frame: a file dialog may have been open since that began.
        self.chrome.toast = Some((text.into(), Instant::now() + SHOWN));
        ctx.request_repaint();
    }

    /// The message, and below it what is on. `page` is where the page or the library is.
    pub(super) fn draw_messages(&mut self, ctx: &egui::Context, page: egui::Rect) {
        let reading = self.is_reading();
        let message = self.message(ctx, reading);
        let message = self.once_it_takes_long(ctx, message);
        let badges = if reading {
            self.badges_to_show(ctx)
        } else {
            Vec::new()
        };
        let place = self
            .place_in_comic()
            .filter(|_| reading && !self.toolbar_counts());
        if message.is_none() && badges.is_empty() && place.is_none() {
            return;
        }
        // The floating page slider pops up over the bottom of the window; stay clear of it so the
        // buttons here can be clicked.
        let window_bottom = ctx.content_rect().bottom();
        let slider = SLIDER_OVERLAY_ZONE + 12.0 - (window_bottom - page.bottom());
        let gap = if reading { slider.max(MARGIN) } else { MARGIN };
        let right =
            reading && self.guide.on && self.guide.lit.is_some_and(|panel| goes_right(page, panel));
        let (corner, pivot) = if right {
            let corner = page.right_bottom() + egui::vec2(-MARGIN, -gap);
            (corner, egui::Align2::RIGHT_BOTTOM)
        } else {
            let corner = page.left_bottom() + egui::vec2(MARGIN, -gap);
            (corner, egui::Align2::LEFT_BOTTOM)
        };
        let width = (page.width() - 2.0 * MARGIN).clamp(160.0, WIDEST);
        let area = |name: &str, at: egui::Pos2| {
            egui::Area::new(egui::Id::unique(name))
                .order(egui::Order::Foreground)
                .fixed_pos(at)
                .pivot(pivot)
        };
        let mut above = corner;
        if !badges.is_empty() || place.is_some() {
            let badges = area("reading_status", corner)
                .interactable(!badges.is_empty())
                .show(ctx, |ui| {
                    ui.set_max_width((page.width() - 2.0 * MARGIN).clamp(160.0, 640.0));
                    self.draw_badges(ui, &badges, place.as_deref());
                });
            above.y = badges.response.rect.top() - 8.0;
        }
        // Each at the edge by itself: the badges may be much wider.
        let asked = message.as_ref().and_then(|message| {
            area("reading_message", above)
                .interactable(!message.brief)
                .show(ctx, |ui| self.draw_message(ui, message, width))
                .inner
        });
        if let Some(act) = asked {
            self.act(ctx, act);
        }
    }

    /// Whether a page is on screen with no window over it.
    fn is_reading(&self) -> bool {
        self.book.pages > 0
            && !self.library.is_open()
            && !self.overview.is_open()
            && !self.dialog_open()
    }

    fn draw_message(&mut self, ui: &mut egui::Ui, message: &Message, width: f32) -> Option<Act> {
        const CROSS: f32 = 24.0;
        let mut asked = None;
        let frame = egui::Frame::popup(ui.style()).inner_margin(12.0);
        let inside = width - frame.total_margin().sum().x;
        frame.show(ui, |ui| {
            ui.set_max_width(inside);
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            ui.horizontal_top(|ui| {
                if message.busy {
                    ui.spinner();
                }
                let room = ui.available_width() - CROSS - 8.0;
                ui.vertical(|ui| {
                    ui.set_max_width(room);
                    let text = egui::RichText::new(tr(&message.text));
                    let text = if message.failed {
                        text.color(ui.visuals().error_fg_color)
                    } else {
                        text
                    };
                    ui.add(egui::Label::new(text).wrap());
                });
                if let Some(close) = &message.close {
                    let cross = egui::Button::new("×")
                        .frame(false)
                        .min_size(egui::Vec2::splat(CROSS));
                    if ui.add(cross).on_hover_text(tr("Close")).clicked() {
                        asked = Some(close.clone());
                    }
                }
            });
            if message.needed.is_empty() && message.main.is_none() && message.plain.is_none() {
                return;
            }
            if self.draw_needed(ui, &message.needed) {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                if !message.needed.is_empty() && !crate::lock::is_locked() {
                    self.draw_download_all(ui, &message.needed);
                }
                if let Some((name, act)) = &message.main
                    && theme::primary(ui, tr(name)).clicked()
                {
                    asked = Some(act.clone());
                }
                if let Some((name, act)) = &message.plain {
                    let button = egui::Button::new(tr(name)).min_size(egui::vec2(0.0, 32.0));
                    if ui.add(button).clicked() {
                        asked = Some(act.clone());
                    }
                }
            });
        });
        asked
    }

    /// One button for all of them, with the size of what is still to come.
    pub(super) fn draw_download_all(&mut self, ui: &mut egui::Ui, needed: &[Downloadable]) {
        if crate::lock::is_locked() {
            return;
        }
        let megabytes: u64 = needed.iter().map(|item| item.megabytes()).sum();
        let sources = needed.iter().flat_map(|item| item.packs());
        let sources: Vec<String> = sources.map(|pack| pack.url()).collect();
        let button = theme::primary(ui, tr(format!("Download {megabytes} MB")));
        if button.on_hover_text(sources.join("\n")).clicked() {
            for &item in needed {
                self.start_download(item);
            }
        }
    }

    /// How far a download is, in place of the buttons. Says whether one is going on; or else
    /// tells why it failed.
    pub(super) fn draw_needed(&self, ui: &mut egui::Ui, needed: &[Downloadable]) -> bool {
        let states = || needed.iter().filter_map(|i| self.downloads.states.get(i));
        let (mut done, mut all) = (0, 0);
        for state in states() {
            if let DownloadState::Running { received, total } = state {
                done += received;
                all += total;
            }
        }
        if all > 0 {
            let megabytes = |bytes: u64| bytes / 1_000_000;
            let text = format!("{} of {} MB", megabytes(done), megabytes(all));
            let bar = egui::ProgressBar::new(done as f32 / all as f32).text(tr(text));
            ui.add(bar.animate(true));
            return true;
        }
        for state in states() {
            if let DownloadState::Failed(message) = state {
                ui.colored_label(ui.visuals().error_fg_color, tr(message));
            }
        }
        if !needed.is_empty() && crate::lock::is_locked() {
            ui.weak(tr(super::locking::LOCKED));
        }
        false
    }

    /// Work that is over at once is not mentioned, so that nothing flickers.
    fn once_it_takes_long(
        &mut self,
        ctx: &egui::Context,
        message: Option<Message>,
    ) -> Option<Message> {
        if !message.as_ref().is_some_and(|m| m.busy) {
            self.chrome.busy_since = None;
            return message;
        }
        let now = Self::now(ctx);
        let left = SOON - (now - *self.chrome.busy_since.get_or_insert(now));
        if left > 0.0 {
            ctx.request_repaint_after(Duration::from_secs_f64(left));
            return None;
        }
        message
    }

    /// The one message that matters most now.
    fn message(&mut self, ctx: &egui::Context, reading: bool) -> Option<Message> {
        if let Some(said) = self.said(ctx) {
            return Some(said);
        }
        if let Some(notice) = &self.chrome.notice {
            return Some(Message::error(notice, Act::CloseNotice));
        }
        // Before all that can wait: the way back is offered for some seconds only.
        if let Some(undo) = self.undo_message(ctx) {
            return Some(undo);
        }
        if !reading {
            return None;
        }
        self.trouble()
            .or_else(|| self.missing_model())
            .or_else(|| self.not_for_tools())
            .or_else(|| self.work_going_on(ctx))
            .or_else(|| self.end_message())
            .or_else(|| self.offer_detector(ctx))
    }

    fn said(&mut self, ctx: &egui::Context) -> Option<Message> {
        let (text, until) = self.chrome.toast.as_ref()?;
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.chrome.toast = None;
            return None;
        }
        ctx.request_repaint_after(left);
        Some(Message {
            brief: true,
            ..Message::new(text)
        })
    }

    /// Why the last page in view that was to be translated was not.
    fn translation_error(&self) -> Option<&String> {
        if !self.overlays.translation {
            return None;
        }
        let fingerprint = self.settings.translation.fingerprint();
        let translations = &self.comic.analysis.translations;
        let of = |page| translations.get(&(page, fingerprint.clone()));
        let mut pages = self.visible_pages().into_iter();
        pages.find_map(|page| of(page)?.as_ref().err())
    }

    /// The models that keep the pages in view from being translated.
    fn missing_for_translation(&self) -> Vec<Downloadable> {
        let error = self.translation_error();
        let mut needed = error.map_or_else(Vec::new, |error| {
            missing_for(error, &self.settings.translation)
        });
        needed.retain(|item| !item.is_installed());
        needed
    }

    /// What went wrong and is not put right by a download.
    fn trouble(&self) -> Option<Message> {
        let kind = self.settings.detector;
        let analysis = &self.comic.analysis;
        let first = |of: &dyn Fn(usize) -> Option<String>| {
            let unseen = |text: &String| !self.comic.closed.contains(text);
            let mut pages = self.visible_pages().into_iter();
            pages.find_map(|page| of(page).filter(unseen))
        };
        let forget = |text: String| Message::error(text.clone(), Act::Forget(text));

        if self.pick.tool == PickTool::Card {
            let boxes = |page| analysis.balloon_boxes.get(&page)?.as_ref().err().cloned();
            let failed = self.comic.card_error.clone();
            let failed = failed.filter(|text| !self.comic.closed.contains(text));
            if let Some(text) = failed.or_else(|| first(&boxes))
                && Downloadable::BalloonFinder.is_installed()
            {
                return Some(forget(text));
            }
        }
        if self.pick.tool == PickTool::Extract
            && Downloadable::Segmenter.is_installed()
            && let Some(text) = &self.pick.extract_error
            && !self.comic.closed.contains(text)
        {
            return Some(forget(text.clone()));
        }
        if let Some(text) = self.translation_error()
            && !self.comic.closed.contains(text)
            && self.missing_for_translation().is_empty()
        {
            let message = forget(text.clone());
            // The fix is nearly always a setting: one click away.
            return Some(if text.contains("Settings") {
                message
                    .with_main("Open Settings", Act::OpenSettings(Tab::Translation))
                    .with_plain("Try again", Act::TranslateAgain)
            } else {
                message.with_main("Try again", Act::TranslateAgain)
            });
        }
        if self.settings.speech.on
            && let speech::State::Failed(text) = self.speech.speaker.state()
            && self.missing_voice().is_none()
        {
            return Some(Message::error(text, Act::ForgetSpeechError));
        }
        if self.settings.bubble_pop && Downloadable::BalloonFinder.is_installed() {
            let boxes = |page| analysis.balloon_boxes.get(&page)?.as_ref().err().cloned();
            if let Some(text) = first(&boxes) {
                return Some(forget(text));
            }
        }
        if self.settings.depth_effect && Downloadable::DepthModel.is_installed() {
            let depth = |page| analysis.depths.get(&(page, kind))?.as_ref().err().cloned();
            if let Some(text) = first(&depth) {
                return Some(forget(text));
            }
        }
        if (self.guide.on || self.covering()) && !self.is_detector_missing() {
            let panels = |page| analysis.panels.get(&(page, kind))?.as_ref().err().cloned();
            if let Some(text) = first(&panels) {
                return Some(forget(text));
            }
        }
        None
    }

    fn is_detector_missing(&self) -> bool {
        let kind = self.settings.detector;
        kind.pack().is_some() && !Downloadable::Detector(kind).is_installed()
    }

    /// The voice for the balloon that was to be read aloud.
    fn missing_voice(&self) -> Option<Downloadable> {
        let voice = self.settings.speech.voice;
        let pack = self.speech.language.and_then(|l| voice.pack_for(l))?;
        (!pack.is_installed()).then_some(Downloadable::Voice(pack))
    }

    /// What has to be downloaded for what the reader turned on.
    fn missing_model(&self) -> Option<Message> {
        use Downloadable::{BalloonFinder, DepthModel, Detector, Segmenter};
        if self.pick.tool == PickTool::Extract && !Segmenter.is_installed() {
            let text = "Cutting out objects needs a small model, once.";
            return Some(Message::needs(text, vec![Segmenter], Act::ToolOff));
        }
        let finder = self.pick.tool == PickTool::Card || self.settings.bubble_pop;
        if finder && !self.chrome.no_finder_wanted && !BalloonFinder.is_installed() {
            let text = "Finding speech balloons needs a small model, once.";
            return Some(Message::needs(text, vec![BalloonFinder], Act::NoFinder));
        }
        let needed = self.missing_for_translation();
        if !needed.is_empty() {
            let text = "Translating needs models that read and translate the text on this \
                        computer.";
            return Some(Message::needs(text, needed, Act::TranslationOff));
        }
        if self.settings.speech.on
            && matches!(self.speech.speaker.state(), speech::State::Failed(_))
            && let Some(voice) = self.missing_voice()
        {
            let text = "Reading aloud needs a voice for this language.";
            return Some(Message::needs(text, vec![voice], Act::ForgetSpeechError));
        }
        if self.settings.depth_effect && !self.pick.is_on() && !DepthModel.is_installed() {
            let text = "The depth effect needs a small model, once.";
            return Some(Message::needs(text, vec![DepthModel], Act::DepthOff));
        }
        let kind = self.settings.detector;
        let text = format!(
            "{} is not downloaded, so every page counts as one panel.",
            kind.label()
        );
        if (self.guide.on || self.covering())
            && self.is_detector_missing()
            && !self.comic.closed.contains(&text)
        {
            let close = Act::Forget(text.clone());
            return Some(
                Message::needs(&text, vec![Detector(kind)], close)
                    .with_plain("Another finder...", Act::OpenSettings(Tab::Advanced)),
            );
        }
        None
    }

    /// Why the tool or the translation finds nothing on this page.
    fn not_for_tools(&self) -> Option<Message> {
        let turned = |page: usize| self.quarters(page) != 0;
        let (text, name, act) = if (self.overlays.translation || self.pick.is_on())
            && self.visible_pages().into_iter().any(turned)
        {
            let text = "Translation and the picture tools need a page that is not turned.";
            (text, "Turn the page", Act::TurnPage)
        } else if self.pick.tool == PickTool::Clip && self.is_without_panels() {
            let text = "No separate panels were found on this page. Drag over the one you want.";
            (text, "Cut panels...", Act::CutPanels)
        } else {
            return None;
        };
        let message = Message::new(text).with_plain(name, act);
        let unseen = !self.comic.closed.contains(text);
        unseen.then(|| message.with_close(Act::Forget(text.to_owned())))
    }

    fn work_going_on(&self, ctx: &egui::Context) -> Option<Message> {
        let pages = self.visible_pages();
        let kind = self.settings.detector;
        let analysis = &self.comic.analysis;
        if self.overlays.translation {
            let fingerprint = self.settings.translation.fingerprint();
            let is_waiting = |page: &&usize| {
                !analysis
                    .translations
                    .contains_key(&(**page, fingerprint.clone()))
            };
            let waiting: Vec<usize> = pages.iter().filter(is_waiting).copied().collect();
            match waiting[..] {
                [] => {}
                [page] => {
                    return Some(Message::work(format!("Translating page {}...", page + 1)));
                }
                _ => {
                    return Some(Message::work(format!(
                        "Translating {} of {} pages in view...",
                        waiting.len(),
                        pages.len()
                    )));
                }
            }
        }
        if self.settings.speech.on {
            if self.speech.waiting.is_some() {
                return Some(Message::work("Reading the text of the page..."));
            }
            match self.speech.speaker.state() {
                speech::State::Preparing => return Some(Message::work("Preparing the voice...")),
                speech::State::Speaking(_) => {
                    ctx.request_repaint_after(Duration::from_millis(250));
                    return Some(Message::new("Reading aloud").with_plain("Stop", Act::StopSpeech));
                }
                _ => {}
            }
        }
        let unknown = |page: &usize| !analysis.panels.contains_key(&(*page, kind));
        if (self.guide.on || self.covering()) && pages.iter().any(unknown) {
            return Some(Message::work("Looking for the panels..."));
        }
        let unmeasured = |page: &usize| !analysis.depths.contains_key(&(*page, kind));
        if self.settings.depth_effect && !self.pick.is_on() && pages.iter().any(unmeasured) {
            return Some(Message::work("Finding out what is near and far..."));
        }
        None
    }

    /// Offers the next comic once the reader tries to go on after the last page.
    fn end_message(&self) -> Option<Message> {
        const MOST_LETTERS: usize = 30;
        if !self.comic.past_the_end {
            return None;
        }
        let library = format!(
            "Library ({})",
            hotkeys::primary_label(Action::ToggleLibrary)
        );
        let Some((path, _)) = &self.comic.next_comic else {
            let message = Message::new("This is the last page.").with_close(Act::CloseEnd);
            return Some(message.with_plain(library, Act::Library));
        };
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let mut name = crate::library::shown_name(&crate::library::title_of(&file));
        if let Some((end, _)) = name.char_indices().nth(MOST_LETTERS) {
            name.truncate(end);
            name.push('…');
        }
        Some(
            Message::new("This is the last page. Press once more to go on.")
                .with_main(format!("Next: {name}"), Act::NextComic)
                .with_plain(library, Act::Library)
                .with_close(Act::CloseEnd),
        )
    }

    fn act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Forget(text) => {
                self.comic.closed.insert(text);
            }
            Act::CloseNotice => self.chrome.notice = None,
            Act::CloseUndo => self.chrome.undo = None,
            Act::BringBack => self.take_undo(ctx),
            Act::CloseEnd => self.comic.past_the_end = false,
            Act::NextComic => self.open_next_comic(),
            Act::Library => self.open_library(ctx),
            Act::TranslateAgain => self.comic.analysis.forget_failed_translations(),
            Act::TranslationOff => self.overlays.translation = false,
            Act::DepthOff => self.settings.depth_effect = false,
            Act::NoFinder => {
                self.settings.bubble_pop = false;
                self.chrome.no_finder_wanted = true;
            }
            Act::ToolOff => self.pick.tool = PickTool::None,
            Act::StopSpeech => self.speech.speaker.stop(),
            Act::ForgetSpeechError => self.speech.speaker.forget_error(),
            Act::OpenSettings(tab) => {
                self.settings_ui.tab = tab;
                self.open_dialog(Dialog::Settings);
            }
            Act::UseDetector(kind) => self.answer_detector_offer(Some(kind)),
            Act::CutPanels => self.toggle_cutting(Self::now(ctx)),
            Act::TurnPage => self.do_action(ctx, Action::TurnPage),
            Act::NoDetector => self.answer_detector_offer(None),
        }
        ctx.request_repaint();
    }

    /// The panel among those of the page, for the toolbar, and the same in more words.
    pub(super) fn panel_in_comic(&self) -> Option<(String, String)> {
        let place = self.place_in_comic()?;
        // The number of the page is beside it.
        let short = place.split_once(" · ").map_or(&*place, |(_, panel)| panel);
        Some((short.to_owned(), place.clone()))
    }

    /// Where the reader is among the panels, in the guided view and under the cover.
    fn place_in_comic(&self) -> Option<String> {
        if self.guide.on {
            let stops = self.stops_for(self.book.page)?;
            let page = self.book.page + 1;
            return Some(match self.guide.place {
                crate::guided::Place::Panel(i) if !self.guide.whole_page => {
                    let panel = (i + 1).min(stops.len());
                    format!("Page {page} · Panel {panel} / {}", stops.len())
                }
                _ => format!("Page {page} · Whole page"),
            });
        }
        if !self.covering() {
            return None;
        }
        let (mut clear, mut all) = (0, 0);
        for (page, panels) in self.panels_on_screen() {
            clear += self.comic.progress.clear(page, panels?);
            all += panels?;
        }
        Some(format!("Panel {clear} / {all}"))
    }

    /// Whether the guided view takes the whole page for one panel, which may be wrong.
    pub(super) fn is_one_panel(&self) -> bool {
        self.guide.on
            && self.quarters(self.book.page) == 0
            && self.pick.tool != PickTool::Cut
            && self.stops_for(self.book.page).is_some_and(|s| s.len() == 1)
    }

    /// The badge for translating all pages, with how far that is.
    pub(super) fn whole_comic_mode(&self) -> Option<Mode> {
        self.comic.translate_whole.then(|| Mode::WholeComic {
            done: self.translated_count(),
            of: self.book.pages,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_model_is_known_from_the_error() {
        let mut settings = TranslationSettings {
            reader: Reader::LocalManga,
            engine: Engine::Nllb,
            ..TranslationSettings::default()
        };
        let nllb = Downloadable::Translator(OfflinePack::Nllb);
        let error = "The offline reader is not downloaded yet (60 MB). Download it in Settings.";
        assert_eq!(
            missing_for(error, &settings),
            [Downloadable::OfflineReader, nllb]
        );
        let error = "This looks like Japanese: download the Japanese add-on in Settings";
        assert_eq!(
            missing_for(error, &settings),
            [Downloadable::MangaReader, nllb]
        );
        assert!(missing_for("The server does not answer", &settings).is_empty());

        settings.engine = Engine::OpusMt;
        let pack = OfflinePack::all_opus().nth(1).expect("several pairs");
        let error = format!("{} is not downloaded yet; download it", pack.label());
        assert_eq!(
            missing_for(&error, &settings),
            [Downloadable::OfflineReader, Downloadable::Translator(pack)]
        );
    }

    #[test]
    fn the_texts_of_the_readers_and_translators_are_still_the_same() {
        for source in [
            include_str!("../translate/ocr.rs"),
            include_str!("../translate/local.rs"),
            include_str!("../translate/offline.rs"),
        ] {
            assert!(source.contains("not downloaded yet"));
        }
        assert!(include_str!("../translate/mod.rs").contains("Japanese add-on"));
        assert!(include_str!("../translate/local.rs").contains("Japanese model"));
    }

    #[test]
    fn the_card_keeps_off_the_panel() {
        let rect =
            |x0: f32, x1: f32| egui::Rect::from_min_max(egui::pos2(x0, 0.0), egui::pos2(x1, 600.0));
        let page = rect(0.0, 1000.0);
        assert!(goes_right(page, rect(0.0, 500.0)));
        assert!(!goes_right(page, rect(500.0, 1000.0)));
        assert!(!goes_right(page, rect(200.0, 800.0)));
    }
}
