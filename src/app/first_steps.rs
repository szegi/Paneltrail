//! What a new reader is told: how the first comic is read, and where better panels come from.

use super::CbzApp;
use super::drawing::ACCENT;
use super::messages::{Act, Message};
use crate::analysis::Downloadable;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::panels::DetectorKind;
use crate::state::PageNavMode;

/// Whether this program can use downloaded models at all.
const RUNS_MODELS: bool = cfg!(feature = "onnx");

impl CbzApp {
    /// Whether the introduction lies over the page. A click only closes it then.
    pub(super) fn is_introducing(&self) -> bool {
        !self.settings.comfort.introduced
            && self.book.pages > 0
            && self.comic.textures.contains_key(&self.book.page)
            && !self.overview.is_open()
            && !self.library.is_open()
            && !self.dialog_open()
            && !self.settings_ui.open
    }

    /// Closes the introduction at the first click or key. Clicks do not count at once: they may
    /// still be those that opened the comic.
    pub(super) fn close_introduction(&mut self, ctx: &egui::Context) {
        const WAIT: f64 = 0.6;
        let now = Self::now(ctx);
        let since = *self.aids.introducing_since.get_or_insert(now);
        let acted = ctx.input(|i| {
            let key = |e: &egui::Event| matches!(e, egui::Event::Key { pressed: true, .. });
            (i.pointer.any_click() && now - since > WAIT) || i.events.iter().any(key)
        });
        if acted {
            self.settings.comfort.introduced = true;
            self.aids.just_introduced = true;
            self.aids.introducing_since = None;
            self.save_state();
            ctx.request_repaint();
        }
    }

    /// Over the first comic: what the sides, the middle and the lower edge are for.
    pub(super) fn draw_introduction(&self, ui: &egui::Ui, rect: egui::Rect) {
        let painter = ui
            .ctx()
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("introduction"),
            ))
            .with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(185));
        let side = rect.width() * 0.35;
        let line = egui::Stroke::new(1.0, egui::Color32::from_white_alpha(90));
        let middle = rect.x_range().shrink(side);
        for x in [middle.min, middle.max] {
            painter.vline(x, rect.y_range(), line);
        }
        let write = |x: f32, y: f32, width: f32, heading: &str, text: &str| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = width - 24.0;
            job.halign = egui::Align::Center;
            let mut add = |text: &str, size: f32, color| {
                let font = egui::FontId::proportional(size);
                job.append(text, 0.0, egui::TextFormat::simple(font, color));
            };
            add(&tr(heading), 20.0, ACCENT);
            add("\n", 20.0, ACCENT);
            add(&tr(text), 15.0, egui::Color32::WHITE);
            let galley = painter.layout_job(job);
            let top = y - galley.size().y * 0.5;
            painter.galley(egui::pos2(x, top), galley, egui::Color32::WHITE);
        };
        let key = hotkeys::primary_label;
        let (before, after) = if self.direction.rtl() {
            ("Next page", "Previous page")
        } else {
            ("Previous page", "Next page")
        };
        let how = |arrow: &str| match self.settings.page_nav_mode {
            PageNavMode::ClickZones => format!("Click here, or press {arrow}"),
            PageNavMode::ArrowButtons => format!("The arrow at the edge, or press {arrow}"),
        };
        let center = rect.center();
        write(
            rect.left() + side * 0.5,
            center.y,
            side,
            before,
            &how(&tr("Left")),
        );
        write(
            rect.right() - side * 0.5,
            center.y,
            side,
            after,
            &how(&tr("Right")),
        );
        let guided = format!(
            "{} zooms in on one panel after another",
            key(Action::ToggleGuided)
        );
        let quarter = rect.height() * 0.25;
        write(
            center.x,
            center.y - quarter,
            middle.span(),
            "Panel by panel",
            &guided,
        );
        let menu = format!(
            "Right-click the page. {} lists all keys",
            key(Action::ToggleAbout)
        );
        write(center.x, center.y, middle.span(), "Tools", &menu);
        write(
            center.x,
            rect.bottom() - 60.0,
            rect.width(),
            "All pages",
            "Move the pointer to the lower edge. Click anywhere to start reading",
        );
    }

    /// The first time the guided view is on, offers a model that finds more panels than the
    /// built-in way does. Once it is downloaded, it is used.
    pub(super) fn offer_detector(&mut self, ctx: &egui::Context) -> Option<Message> {
        let wanted = RUNS_MODELS
            && self.guide.on
            && self.settings.detector == DetectorKind::Heuristic
            && !self.settings.comfort.detector_offered
            && !self.settings_ui.open
            && !crate::lock::is_locked();
        if !wanted {
            return None;
        }
        let kind = better_detector(self.direction.rtl());
        let item = Downloadable::Detector(kind);
        let state = self.downloads.states.get(&item);
        if matches!(
            state,
            Some(super::settings_models::DownloadState::Running { .. })
        ) {
            self.aids.detector_coming = true;
        } else if self.aids.detector_coming && item.is_installed() {
            self.answer_detector_offer(Some(kind));
            return None;
        } else if self.stepped_past_offer(ctx) {
            self.answer_detector_offer(None);
            return None;
        }
        let text = "Are panels missing or joined? A small model finds them better.";
        let mut message = Message::new(text)
            .with_plain("No, thanks", Act::NoDetector)
            .with_close(Act::NoDetector);
        if item.is_installed() {
            message = message.with_main("Use it", Act::UseDetector(kind));
        } else {
            message.needed.push(item);
        }
        Some(message)
    }

    pub(super) fn answer_detector_offer(&mut self, taken: Option<DetectorKind>) {
        self.settings.comfort.detector_offered = true;
        self.aids.detector_coming = false;
        if let Some(kind) = taken {
            self.settings.detector = kind;
            self.guide.pending_stop = Some(super::groups::StopTarget::First);
        }
        self.save_state();
    }

    /// Whether the reader went on instead of answering: then the offer is not for them.
    fn stepped_past_offer(&mut self, ctx: &egui::Context) -> bool {
        /// The first panel may still be on its way.
        const LEAST: f64 = 4.0;
        if self.guide.pending_stop.is_some() {
            return false;
        }
        let (now, here) = (Self::now(ctx), (self.book.page, self.guide.place));
        let (page, place, since) = *(self.aids.offered_at).get_or_insert((here.0, here.1, now));
        (page, place) != here && now - since > LEAST
    }
}

/// A small model for the kind of comic that is open.
fn better_detector(right_to_left: bool) -> DetectorKind {
    if right_to_left {
        DetectorKind::Yolo26Manga
    } else {
        DetectorKind::Yolo13PanelsBubbles
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offered_models_are_small() {
        for right_to_left in [false, true] {
            let item = Downloadable::Detector(better_detector(right_to_left));
            assert!(item.megabytes() <= 15, "{} MB", item.megabytes());
        }
    }
}
