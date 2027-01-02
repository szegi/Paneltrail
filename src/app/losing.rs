//! Nothing the reader made or chose is lost by a slip: a way back is offered for a while after
//! something was taken away, and unsaved work is asked about before the program ends.

use super::CbzApp;
use super::arrival::Start;
use super::messages::{Act, Message};
use crate::history::Entry;
use crate::lang::tr;
use crate::state::AppSettings;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long the way back is offered.
const OFFERED: Duration = Duration::from_secs(12);

/// What was taken away, with all it takes to bring it back.
pub(super) enum Lost {
    Settings(Box<AppSettings>),
    /// Comics out of the history, and where in it they were.
    Comics(Vec<(usize, Entry)>),
    /// A style of the reader's own, and where it was among them.
    Style(usize, crate::styles::Own),
    /// The comic and page that were left for another comic.
    Place(PathBuf, usize),
}

pub(super) struct Undo {
    text: String,
    lost: Lost,
    until: Instant,
}

/// Whether the reader is being asked about unsaved work, or has answered that it may go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Quitting {
    #[default]
    No,
    Asking,
    Agreed,
}

impl CbzApp {
    pub(super) fn offer_undo(&mut self, ctx: &egui::Context, text: impl Into<String>, lost: Lost) {
        self.chrome.undo = Some(Undo {
            text: text.into(),
            lost,
            until: Instant::now() + OFFERED,
        });
        ctx.request_repaint();
    }

    /// The way back, while it is offered.
    pub(super) fn undo_message(&mut self, ctx: &egui::Context) -> Option<Message> {
        let undo = self.chrome.undo.as_ref()?;
        let left = undo.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.chrome.undo = None;
            return None;
        }
        ctx.request_repaint_after(left);
        let name = match undo.lost {
            Lost::Place(..) => "Back",
            _ => "Undo",
        };
        let message = Message::new(&undo.text).with_plain(name, Act::BringBack);
        Some(message.with_close(Act::CloseUndo))
    }

    pub(super) fn take_undo(&mut self, ctx: &egui::Context) {
        if let Some(undo) = self.chrome.undo.take() {
            self.bring_back(ctx, undo.lost);
        }
    }

    fn bring_back(&mut self, ctx: &egui::Context, lost: Lost) {
        match lost {
            Lost::Settings(settings) => self.settings = *settings,
            Lost::Comics(comics) => {
                let here = self.book.path.as_deref().map(crate::identity::comic_id);
                let open = comics
                    .iter()
                    .find(|(_, entry)| Some(&entry.id) == here.as_ref());
                if let Some((_, entry)) = open
                    && self.book.page == 0
                {
                    // It was saved again at its first page meanwhile.
                    self.history.forget_comics(std::slice::from_ref(&entry.id));
                    self.comic.progress = crate::fog::Progress::new(entry.reached);
                    self.go_to_page(entry.page);
                    if self.in_strip() {
                        self.scroll.part = Some(entry.part);
                    }
                }
                self.history.remember(comics);
                self.library.look_for_begun(ctx, &self.history);
            }
            Lost::Style(place, style) => {
                let own = &mut self.settings.wardrobe.own;
                own.insert(place.min(own.len()), style);
            }
            Lost::Place(path, page) => self.approach(path, Start::Page(page), None),
        }
        self.save_state();
    }

    /// What would be lost if the program ended now, in words.
    fn at_stake(&self) -> Vec<&'static str> {
        let studios = &self.studios;
        [
            (studios.cards.has_unsaved(), "the card"),
            (studios.clips.has_unsaved(), "the clip"),
            (studios.reel.has_unsaved(), "the panel reel"),
        ]
        .into_iter()
        .filter_map(|(unsaved, name)| unsaved.then_some(name))
        .collect()
    }

    /// The window is not closed over unsaved work before the reader has agreed.
    pub(super) fn watch_quitting(&mut self, ctx: &egui::Context) {
        let closing = ctx.input(|i| i.viewport().close_requested());
        let at_stake = self.at_stake();
        if at_stake.is_empty() || self.chrome.quitting == Quitting::Agreed {
            if self.chrome.quitting == Quitting::Asking {
                self.chrome.quitting = Quitting::No;
            }
            return;
        }
        if closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.chrome.quitting = Quitting::Asking;
        }
        if self.chrome.quitting != Quitting::Asking {
            return;
        }
        let mut answer = None;
        egui::Modal::new(egui::Id::unique("quit_question")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            let what = at_stake.join(" and ");
            ui.label(tr(format!(
                "Not saved yet: {what}. Close Paneltrail anyway?"
            )));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Go back and save")).clicked() {
                    answer = Some(Quitting::No);
                }
                if ui.button(tr("Close without saving")).clicked() {
                    answer = Some(Quitting::Agreed);
                }
            });
        });
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            answer = Some(Quitting::No);
        }
        if let Some(answer) = answer {
            self.chrome.quitting = answer;
            if answer == Quitting::Agreed {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}
