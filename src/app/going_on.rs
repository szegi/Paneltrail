//! Reading on past the last page, and what tells the reader where they are.

use super::CbzApp;
use super::canvas::Canvas;
use super::drawing::CANVAS_COLOR;
use super::losing::Lost;
use crate::hotkeys::{self, Action};

impl CbzApp {
    /// The note on the last page is up and a key asks to go on again: the next comic opens.
    /// Says whether it does. A key still held from the pages before does not count.
    pub(super) fn go_on_to_next_comic(&mut self) -> bool {
        let go = self.comic.past_the_end && self.comic.next_comic.is_some();
        if go {
            self.open_next_comic();
        }
        go
    }

    /// Goes on by a key, over the end of the comic too.
    pub(super) fn forward_by_key(&mut self, ctx: &egui::Context, down_first: bool) {
        if pressed_afresh(ctx) && self.go_on_to_next_comic() {
            return;
        }
        let now = Self::now(ctx);
        if down_first {
            self.read_on(now);
        } else {
            self.forward(now);
        }
    }

    /// Goes back by a key. At the very beginning it says how to get to the comic before.
    pub(super) fn backward_by_key(&mut self, ctx: &egui::Context) {
        let place = |app: &Self| (app.book.page, app.guide.place, app.scroll.offset);
        let before = place(self);
        self.backward(Self::now(ctx));
        self.tell_of_first_page(ctx, before.0 == 0 && place(self) == before);
    }

    pub(super) fn tell_of_first_page(&mut self, ctx: &egui::Context, there: bool) {
        if there && self.book.pages > 0 && pressed_afresh(ctx) {
            let key = hotkeys::primary_label(Action::PreviousComic);
            self.say_briefly(
                ctx,
                format!("This is the first page. {key}: the comic before"),
            );
        }
    }

    /// Names the comic that was just opened where neither the title of the window nor the
    /// slider does.
    pub(super) fn announce_comic(&mut self, name: Option<String>) {
        let ctx = self.waker.clone();
        let from = self.chrome.came_from.take();
        if let (Some((path, page)), Some(name)) = (from, &name)
            && self.book.path.as_ref() != Some(&path)
        {
            // It is easily pressed by mistake.
            self.offer_undo(&ctx, format!("Opened: {name}"), Lost::Place(path, page));
            return;
        }
        if (self.chrome.hud && !self.is_fullscreen(&ctx)) || self.book.pages == 0 {
            return;
        }
        if let Some(name) = name {
            let (page, pages) = (self.book.page + 1, self.book.pages);
            self.say_briefly(&ctx, format!("{name} · {page} / {pages}"));
        }
    }

    /// The number of the page in the corner, if the reader wants to see it all the time.
    pub(super) fn draw_corner_number(&self, canvas: &Canvas) {
        // Also where a narrow toolbar has no room for it.
        let missing =
            self.chrome.hud && !self.chrome.counter_fits && !self.settings.comfort.auto_hide;
        if !self.settings.comfort.page_number && !missing {
            return;
        }
        let Canvas { painter, rect, .. } = *canvas;
        let first = self.book.page + 1;
        let two = !self.in_strip() && self.visible_pages().len() == 2;
        let pages = self.book.pages;
        let text = if two {
            format!("{first}-{} / {pages}", first + 1)
        } else {
            format!("{first} / {pages}")
        };
        let color = egui::Color32::from_gray(225);
        let galley = painter.layout_no_wrap(
            crate::lang::tr(text),
            egui::FontId::proportional(13.0),
            color,
        );
        let size = galley.size() + egui::vec2(12.0, 6.0);
        let place = egui::Align2::RIGHT_BOTTOM.align_size_within_rect(size, rect.shrink(6.0));
        painter.rect_filled(place, 4.0, CANVAS_COLOR.gamma_multiply(0.85));
        painter.galley(place.min + egui::vec2(6.0, 3.0), galley, color);
    }
}

/// Whether a key went down in this frame that was not held before.
pub(super) fn pressed_afresh(ctx: &egui::Context) -> bool {
    let afresh = |event: &egui::Event| {
        matches!(
            event,
            egui::Event::Key {
                pressed: true,
                repeat: false,
                ..
            }
        )
    };
    ctx.input(|i| i.events.iter().any(afresh))
}
