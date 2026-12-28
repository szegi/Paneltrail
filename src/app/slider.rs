// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! The page slider and the scrubber along the bottom.

use super::CbzApp;
use super::drawing::ACCENT;
use super::groups::SpreadMode;
use crate::accordion;
use crate::hotkeys::{self, Action};
use crate::lang::tr;

/// Height at the bottom of the window that the floating page slider reacts to and covers.
pub(super) const SLIDER_OVERLAY_ZONE: f32 = 60.0;

fn in_slider_zone(page_area: egui::Rect, pointer: egui::Pos2) -> bool {
    page_area.x_range().contains(pointer.x) && pointer.y >= page_area.bottom() - SLIDER_OVERLAY_ZONE
}

impl CbzApp {
    /// The slider that pops up while the pointer is near the bottom edge of the page area. What
    /// stands beside the page, such as the sheet of looks, keeps its own bottom edge.
    pub(super) fn draw_floating_slider(&mut self, ctx: &egui::Context, viewport_rect: egui::Rect) {
        let hover_bottom = !self.dialog_open()
            // It would cover the lower part of their window.
            && !self.settings_ui.open
            && !self.is_introducing()
            && ctx.input(|i| {
                i.pointer
                    .hover_pos()
                    .is_some_and(|pos| in_slider_zone(viewport_rect, pos))
            });

        if hover_bottom
            || self.slider.dragging
            || (self.slider.typed.is_some() && !self.slider.in_bar)
        {
            egui::Area::new(egui::Id::unique("bottom_slider_overlay"))
                .order(egui::Order::Foreground)
                .pivot(egui::Align2::CENTER_BOTTOM)
                .fixed_pos(viewport_rect.center_bottom() - egui::vec2(0.0, 10.0))
                .constrain(false)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width((viewport_rect.width() - 40.0).max(200.0));
                        self.slider.dragging = self.draw_page_slider(ui);
                    });
                });
        } else {
            self.slider.dragging = false;
        }
    }

    pub(super) fn draw_page_slider(&mut self, ui: &mut egui::Ui) -> bool {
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
            let page_label = self.page_label();
            if self.slider.in_bar {
                // The field to type a page into is on the toolbar.
                ui.label(page_label);
            } else {
                self.draw_page_number(ui, page_label);
            }
            if let Some(text) = time_left {
                ui.weak(tr(text))
                    .on_hover_text(tr("At your current pace. Stats has the details."));
                // The clock goes on while nothing else happens.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(20));
            }
            dragged
        })
        .inner
    }

    /// "6 / 36", or "6-7 / 36" where two pages are shown.
    pub(super) fn page_label(&self) -> String {
        let (page, pages) = (self.book.page + 1, self.book.pages);
        if self.spread_mode == SpreadMode::Double && self.visible_pages().len() == 2 {
            format!("{page}-{} / {pages}", page + 1)
        } else {
            format!("{page} / {pages}")
        }
    }

    /// The page and how many there are. A click makes it a field to type a page into.
    pub(super) fn draw_page_number(&mut self, ui: &mut egui::Ui, label: String) {
        let Some(typed) = &mut self.slider.typed else {
            let button = ui.add(egui::Button::new(tr(label)).frame(false));
            let hint = format!(
                "Click to type a page ({})",
                hotkeys::primary_label(Action::GoToPage)
            );
            if button.on_hover_text(tr(hint)).clicked() {
                self.slider.typed = Some(String::new());
            }
            return;
        };
        let id = egui::Id::unique("page_number");
        let field = egui::TextEdit::singleline(typed)
            .id(id)
            .hint_text(tr((self.book.page + 1).to_string()))
            .desired_width(44.0);
        let field = ui.add(field);
        if !self.slider.in_bar {
            ui.label(format!("/ {}", self.book.pages));
        }
        typed.retain(|c| c.is_ascii_digit());
        let (enter, escape) = ui.input(|i| {
            let pressed = |key| i.key_pressed(key);
            (pressed(egui::Key::Enter), pressed(egui::Key::Escape))
        });
        if enter && let Some(page) = page_typed(typed, self.book.pages) {
            self.slider.typed = None;
            self.jump_to_page(page);
        } else if enter || escape || field.lost_focus() {
            self.slider.typed = None;
        } else if !field.has_focus() {
            field.request_focus();
        }
    }

    /// Lets the reader type the page to go to.
    pub(super) fn ask_for_page(&mut self) {
        if self.book.pages > 0 {
            self.slider.typed = Some(String::new());
        }
    }

    fn draw_plain_slider(&mut self, ui: &mut egui::Ui, width: f32) -> bool {
        ui.spacing_mut().slider_width = width;
        let mut shown = self.book.page + 1;
        let slider = egui::Slider::new(&mut shown, 1..=self.book.pages).show_value(false);
        let resp = ui.add(slider);
        if resp.drag_started() {
            self.slider.slid_from = Some(self.spot());
        }
        if resp.changed() {
            self.go_to_page(shown - 1);
        }
        if resp.drag_stopped()
            && let Some(from) = self.slider.slid_from.take()
            && from.page != self.book.page
        {
            self.aids.jumps.leave(from);
        }
        if resp.contains_pointer()
            && let Some(steps) = self.slider_steps(ui)
        {
            self.go_to_page(stepped(self.book.page, steps, self.book.pages));
        }
        if resp.changed() {
            // The page is there already.
        } else if let Some(pos) = resp.hover_pos()
            && let Some(path) = &self.book.path
        {
            // A click here would jump to this page.
            let ends = resp.rect.x_range().shrink(resp.rect.height() / 2.5);
            let last = (self.book.pages - 1) as f32;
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
        let last = (self.book.pages - 1) as f32;
        let rtl = self.direction.rtl();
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
        if self.slider.wheeled.is_some_and(|(_, from)| moved(from)) {
            self.slider.wheeled = None;
        }
        let wheeled = self.slider.wheeled;
        if let Some(pos) = pointer
            && !self.dialog_open()
            && let Some(steps) = self.slider_steps(ui)
        {
            let jumped = self.just_jumped(&resp);
            let from = match wheeled {
                Some((page, _)) => page.round() as usize,
                None if jumped => self.book.page,
                None => page_at(pos).round() as usize,
            };
            let page = stepped(from, steps, self.book.pages);
            self.slider.wheeled = Some((page as f32, wheeled.map_or(pos, |(_, from)| from)));
            ui.data_mut(|data| data.remove::<egui::Pos2>(resp.id.with("jumped_at")));
        }
        let pointed = pointer.map(|pos| {
            let at = self
                .slider
                .wheeled
                .map_or_else(|| page_at(pos), |(page, _)| page);
            (at, pos.x.clamp(line.min, line.max))
        });

        self.paint_scrubber(ui, rect, line, &x_of);

        let (held, let_go) = ui.input(|i| (i.pointer.any_down(), i.pointer.any_released()));
        if !held && !let_go {
            self.slider.scrub_cancelled = false;
        }
        if let Some((at, x)) = pointed
            && !self.dialog_open()
        {
            let page = self.normalize_page(at.round() as usize);
            if resp.clicked() || resp.drag_stopped() {
                if !self.slider.scrub_cancelled {
                    self.accordion.release(at.round() as usize);
                    self.jump_to_page(page);
                }
                self.slider.wheeled = None;
                if let Some(pos) = ui.input(|i| i.pointer.latest_pos()) {
                    let id = resp.id.with("jumped_at");
                    ui.data_mut(|data| data.insert_temp(id, pos));
                }
            } else if !self.slider.scrub_cancelled && !self.just_jumped(&resp) {
                // The cards end above the frame around the strip.
                let docked = self.chrome.hud
                    && self.settings.always_show_slider
                    && !self.settings.comfort.auto_hide;
                let top = rect.top() - if docked { 2.0 } else { 7.0 };
                let aim = accordion::Aim { at, x, top };
                if self.rested_on(&resp) {
                    self.accordion.point(aim, self.direction.rtl());
                }
                if let Some(path) = &self.book.path {
                    self.shelf.point_at(path, page);
                }
            }
        }
        resp.dragged()
    }

    /// The line of the scrubber with what is marked on it: read part, bookmarks, spreads,
    /// page edges and pins.
    fn paint_scrubber(
        &self,
        ui: &egui::Ui,
        rect: egui::Rect,
        line: egui::Rangef,
        x_of: &dyn Fn(f32) -> f32,
    ) {
        let last = (self.book.pages - 1) as f32;
        let painter = ui.painter();
        let y = rect.center().y;
        let start = x_of(0.0);
        let here = x_of(self.book.page as f32);
        let weak = ui.visuals().widgets.inactive.bg_fill;
        painter.line_segment(
            [egui::pos2(line.min, y), egui::pos2(line.max, y)],
            egui::Stroke::new(4.0, weak),
        );
        painter.line_segment(
            [egui::pos2(start, y), egui::pos2(here, y)],
            egui::Stroke::new(4.0, ACCENT),
        );
        for (page, _) in &self.comic.bookmarks {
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
    }

    /// How many pages the wheel goes on over the slider; every notch is one.
    fn slider_steps(&mut self, ui: &egui::Ui) -> Option<isize> {
        if !self.settings.comfort.slider_wheel {
            return None;
        }
        let lines = ui.input(|i| crate::wheel::lines(&i.events));
        if lines * self.slider.wheeled_part < 0.0 {
            self.slider.wheeled_part = 0.0;
        }
        self.slider.wheeled_part += lines;
        // Notches do not always add up to exactly one.
        let steps = (self.slider.wheeled_part + self.slider.wheeled_part.signum() * 0.01).trunc();
        self.slider.wheeled_part -= steps;
        (steps != 0.0).then_some(-steps as isize)
    }

    /// The pages to mark on the slider. What is still hidden as a spoiler gets no mark.
    pub(super) fn slider_marks(&self) -> crate::overview::Landmarks {
        let mut marks = self.overview.landmarks(self.book.pages).unwrap_or_default();
        if self.covering() {
            marks
                .spreads
                .retain(|page| self.comic.progress.opened(*page));
            let opened = |page: &usize| self.comic.progress.opened(*page);
            marks.other_edges.retain(opened);
        }
        marks
    }

    /// The pointer only passes over the slider on its way elsewhere: the cards wait a moment.
    fn rested_on(&self, resp: &egui::Response) -> bool {
        const WAIT: f64 = 0.3;
        let id = resp.id.with("hovered_since");
        let now = Self::now(&resp.ctx);
        // Since when, and when it was last there.
        let known: Option<(f64, f64)> = resp.ctx.data(|data| data.get_temp(id));
        let since = known.map_or(
            now,
            |(since, last)| {
                if now - last < WAIT { since } else { now }
            },
        );
        resp.ctx.data_mut(|data| data.insert_temp(id, (since, now)));
        let left = WAIT - (now - since);
        if left > 0.0 && !resp.dragged() {
            let left = std::time::Duration::from_secs_f64(left);
            resp.ctx.request_repaint_after(left);
            return false;
        }
        true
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
}

/// The page meant by a number that was typed, counted from 1. Too large a one is the last page.
fn page_typed(typed: &str, total: usize) -> Option<usize> {
    if typed.is_empty() {
        return None;
    }
    let page = typed.parse::<usize>().unwrap_or(usize::MAX);
    Some(page.clamp(1, total.max(1)) - 1)
}

/// The page so many steps from `page`, within the comic.
fn stepped(page: usize, steps: isize, total: usize) -> usize {
    page.saturating_add_signed(steps)
        .min(total.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::{in_slider_zone, page_typed};

    #[test]
    fn a_typed_page_is_within_the_comic() {
        assert_eq!(page_typed("7", 20), Some(6));
        assert_eq!(page_typed("0", 20), Some(0));
        assert_eq!(page_typed("99", 20), Some(19));
        assert_eq!(page_typed("99999999999999999999999", 20), Some(19));
        assert_eq!(page_typed("", 20), None);
    }

    #[test]
    fn the_slider_leaves_what_stands_beside_the_page_alone() {
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 860.0));
        let page_area = window.with_max_x(620.0);
        assert!(in_slider_zone(window, egui::pos2(690.0, 838.0)));
        assert!(in_slider_zone(page_area, egui::pos2(300.0, 838.0)));
        assert!(!in_slider_zone(page_area, egui::pos2(690.0, 838.0)));
        assert!(!in_slider_zone(page_area, egui::pos2(300.0, 400.0)));
    }
}
