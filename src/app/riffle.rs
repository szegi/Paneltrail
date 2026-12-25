//! Riffling through the comic: `PageDown` or `PageUp` held, `Shift` and an arrow held, or the
//! mouse button held on a side of the page.
//! Chapters, pins and spreads brake the pages, so that they are seen.

use super::CbzApp;
use crate::lang::tr;
use crate::riffle::{Hand, Release, Way};
use std::collections::{BTreeMap, BTreeSet};

impl CbzApp {
    /// Not where pages are passed one panel at a time, under the spoiler cover or in the strip.
    fn may_riffle(&self) -> bool {
        self.settings.comfort.riffle
            && self.book.pages > 1
            && !self.guide.on
            && !self.covering()
            && !self.in_strip()
    }

    /// `PageDown` and `PageUp`, or `Shift` and an arrow: a tap turns a page, holding riffles.
    pub(super) fn riffle_keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.memory(|m| m.focused().is_some());
        let rtl = self.direction.rtl();
        let way = ctx.input(|i| {
            let plain = i.modifiers.is_none();
            let shift = i.modifiers.shift_only();
            // Right goes on, unless the comic is read from right to left.
            let (right, left) = if rtl {
                (Way::Back, Way::Onwards)
            } else {
                (Way::Onwards, Way::Back)
            };
            if typing {
                None
            } else if plain && i.key_down(egui::Key::PageDown) {
                Some(Way::Onwards)
            } else if plain && i.key_down(egui::Key::PageUp) {
                Some(Way::Back)
            } else if shift && i.key_down(egui::Key::ArrowRight) {
                Some(right)
            } else if shift && i.key_down(egui::Key::ArrowLeft) {
                Some(left)
            } else {
                None
            }
        });
        match way {
            Some(way) if self.may_riffle() => self.riffle.press(way, Hand::Key, Self::now(ctx)),
            Some(_) => self.page_keys(ctx),
            _ if self.riffle.hand() == Some(Hand::Key) => {
                if let Some(Release::Tap(_, way)) = self.riffle.release() {
                    self.tap(ctx, way);
                }
            }
            _ if !typing => {
                // Pressed and let go within one frame.
                let steps = ctx.input(|i| i.events.iter().map(|e| step_of(e, rtl)).sum::<i32>());
                for _ in 0..steps.abs() {
                    match (steps > 0, self.may_riffle()) {
                        (true, true) => self.tap(ctx, Way::Onwards),
                        (false, true) => self.tap(ctx, Way::Back),
                        (true, false) => self.forward_by_key(ctx, false),
                        (false, false) => self.backward_by_key(ctx),
                    }
                }
            }
            _ => {}
        }
    }

    /// One page, or over the end of the comic.
    fn tap(&mut self, ctx: &egui::Context, way: Way) {
        match way {
            Way::Onwards if self.go_on_to_next_comic() => {}
            Way::Onwards => self.next_page(),
            Way::Back => {
                let first = self.book.page == 0;
                self.prev_page();
                self.tell_of_first_page(ctx, first);
            }
        }
    }

    /// Where pages do not go by, the same keys go on or back as every other key does, at each
    /// press.
    fn page_keys(&mut self, ctx: &egui::Context) {
        let rtl = self.direction.rtl();
        let steps = ctx.input(|i| {
            let count = |key| i.num_presses(key) as i32;
            let pages = count(egui::Key::PageDown) - count(egui::Key::PageUp);
            let sides = count(egui::Key::ArrowRight) - count(egui::Key::ArrowLeft);
            pages + if rtl { -sides } else { sides }
        });
        match steps {
            1.. => self.forward_by_key(ctx, false),
            0 => {}
            _ => self.backward_by_key(ctx),
        }
    }

    /// The mouse button held on a side of the page, in the way that side turns. Says whether
    /// a riffle ended, so that letting go turns no page as a click would.
    pub(super) fn riffle_by_mouse(&mut self, way: Option<Way>, now: f64) -> bool {
        match way {
            Some(way) if self.may_riffle() => {
                self.riffle.press(way, Hand::Mouse, now);
                false
            }
            _ if self.riffle.hand() == Some(Hand::Mouse) => {
                matches!(self.riffle.release(), Some(Release::Riffled(_)))
            }
            _ => false,
        }
    }

    /// The way a side of the page turns.
    pub(super) fn way_of_side(&self, left: bool) -> Way {
        if left == self.direction.rtl() {
            Way::Onwards
        } else {
            Way::Back
        }
    }

    /// Turns the pages while a key or the button is held, and shows where they are.
    pub(super) fn riffle_on(&mut self, ctx: &egui::Context) {
        if !self.riffle.is_held() {
            return;
        }
        if !self.may_riffle() {
            self.riffle.release();
            return;
        }
        let brakes = self.riffle_brakes();
        let pages: BTreeSet<usize> = brakes.keys().copied().collect();
        let (page, step, total) = (self.book.page, self.step_size(), self.book.pages);
        let now = Self::now(ctx);
        let loaded =
            (self.visible_pages().iter()).all(|page| self.comic.textures.contains_key(page));
        let moved = if !loaded && self.riffle.wait_for_page(now) {
            Default::default()
        } else {
            self.riffle.step(now, page, step, total, &pages)
        };
        if moved.began {
            self.aids.jumps.leave(self.spot());
        }
        if let Some(page) = moved.page {
            self.go_to_page(page);
        }
        ctx.request_repaint();
        if self.riffle.is_riffling() {
            let why = brakes
                .get(&self.book.page)
                .filter(|_| self.riffle.is_resting());
            self.draw_riffle_place(ctx, why.map(String::as_str));
        }
    }

    /// The pages that slow riffling down, as they are shown, with what is there.
    fn riffle_brakes(&self) -> BTreeMap<usize, String> {
        let mut brakes = BTreeMap::new();
        let mut add = |page: usize, what: String| {
            brakes.entry(self.normalize_page(page)).or_insert(what);
        };
        for (page, name) in &self.comic.bookmarks {
            add(*page, name.clone());
        }
        for page in self.pins.pages() {
            add(page, "Pin".to_owned());
        }
        for page in self.slider_marks().spreads {
            add(page, "Spread".to_owned());
        }
        brakes
    }

    /// The page the pages have come to, and why they stopped there for a moment.
    fn draw_riffle_place(&self, ctx: &egui::Context, why: Option<&str>) {
        let mut text = format!("{} / {}", self.book.page + 1, self.book.pages);
        if let Some(why) = why {
            text = format!("{text}   {why}");
        }
        egui::Area::new(egui::Id::unique("riffle_place"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -80.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    // On one line: an area keeps the width it had in the first frame.
                    ui.add(egui::Label::new(egui::RichText::new(tr(text)).heading()).extend());
                });
            });
    }
}

/// Where a key that was just pressed goes: 1 onwards, -1 back, and 0 for all others.
fn step_of(event: &egui::Event, rtl: bool) -> i32 {
    let egui::Event::Key {
        key,
        pressed: true,
        repeat: false,
        modifiers,
        ..
    } = event
    else {
        return 0;
    };
    let side = if rtl { -1 } else { 1 };
    match key {
        egui::Key::PageDown if modifiers.is_none() => 1,
        egui::Key::PageUp if modifiers.is_none() => -1,
        egui::Key::ArrowRight if modifiers.shift_only() => side,
        egui::Key::ArrowLeft if modifiers.shift_only() => -side,
        _ => 0,
    }
}
