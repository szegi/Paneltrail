// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Pins: pinning what is on screen, the pinboard window and jumping to a pin.

use super::CbzApp;
use super::arrival::Start;
use super::dialogs::Dialog;
use super::drawing::ACCENT;
use super::drawing::to_page;
use super::groups::StopTarget;
use super::tool::PickTool;
use crate::cards;
use crate::geometry::NormRect;
use crate::guided;
use crate::pins;

impl CbzApp {
    // ---- Pinboard ----------------------------------------------------------------------

    pub(super) fn ask_for_pin(&mut self) {
        if self.book.pages > 0 && !self.overview.is_open() {
            self.pin_jump.asked = Some(self.book.page);
            self.pin_jump.under = None;
        }
    }

    /// Pins the panel under the pointer.
    pub(super) fn ask_for_pin_under(&mut self, ctx: &egui::Context) {
        self.ask_for_pin();
        self.pin_jump.under = ctx.input(|i| i.pointer.hover_pos());
    }

    /// Opens or closes the pinboard: in a window of its own if the reader chose that, else
    /// over the pages in place of any other dialog.
    pub(super) fn toggle_pinboard(&mut self) {
        if self.settings.windows.pins.own {
            if self.windows.pins.is_open() {
                self.close_pins_window();
            } else {
                self.windows.pins.open();
                self.pins.set_outside(true);
                if self.book.pages == 0 {
                    self.pins.show_all();
                }
            }
            return;
        }
        if self.pins.is_open() {
            self.close_dialog(Dialog::Pinboard);
        } else {
            self.open_dialog(Dialog::Pinboard);
            if self.book.pages == 0 {
                self.pins.show_all();
            }
        }
    }

    /// Pins what is on screen, if that was asked for: the panel in the guided view, else the
    /// visible part of the pages. `drawn` are the pages and where they are.
    pub(super) fn pin_what_shows(
        &mut self,
        ctx: &egui::Context,
        canvas: egui::Rect,
        drawn: &[(usize, egui::Rect)],
        now: f64,
    ) {
        let Some(asked) = self.pin_jump.asked else {
            return;
        };
        if asked != self.book.page {
            self.pin_jump.asked = None;
            return;
        }
        if drawn.is_empty() || (self.guide.on && self.guide.pending_stop.is_some()) {
            return;
        }
        // What is covered is not pinned by pointing at it.
        let under = self.pin_jump.under.filter(|_| !self.covering());
        if let Some((page, ..)) = under.and_then(|pos| self.panel_under(pos, drawn))
            && !(self.comic.analysis.panels).contains_key(&(page, self.settings.detector))
        {
            // Its panels are being looked for.
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        let under = under.and_then(|pos| self.panel_under(pos, drawn));
        let parts = match under {
            Some((page, area, _)) => Some(vec![pins::Part { page, area }]),
            None => self.parts_on_screen(canvas, drawn, now),
        };
        let Some(parts) = parts else { return };
        self.pin_jump.asked = None;
        self.pin_jump.under = None;
        self.pin_parts(ctx, parts);
    }

    /// Pins parts of the pages as they are shown.
    pub(super) fn pin_parts(&mut self, ctx: &egui::Context, parts: Vec<pins::Part>) {
        // Width by height, with the heights made equal.
        let shape: f32 = parts
            .iter()
            .filter_map(|part| {
                let size = self.comic.textures.get(&part.page)?.size_vec2();
                Some(part.area.width() * size.x / (part.area.height() * size.y))
            })
            .sum();
        if shape.is_finite() && shape > 0.0 {
            let parts = parts.into_iter().map(|part| self.part_in_file(part));
            self.pins.add(ctx, parts.collect(), shape);
        }
    }

    pub(super) fn pin_turned(&mut self, ctx: &egui::Context, turned: &[(usize, egui::Rect)]) {
        let Some(&(page, _)) = turned.first() else {
            return;
        };
        if self.pin_jump.asked.take() != Some(self.book.page) {
            return;
        }
        let read = !self.covering() || self.comic.progress.clear(page, 1) > 0;
        if let Some(texture) = self.comic.textures.get(&page).filter(|_| read) {
            let size = texture.size_vec2();
            let area = NormRect::FULL;
            let part = pins::Part { page, area };
            self.pins.add(ctx, vec![part], size.x / size.y.max(1.0));
        }
    }

    /// Pins are kept as they are on the page in the file.
    fn part_in_file(&self, mut part: pins::Part) -> pins::Part {
        if let Some(comic) = &self.book.path {
            part.area = crate::trim::in_file(comic, part.page, part.area);
        }
        part
    }

    pub(super) fn part_on_page(&self, part: &pins::Part) -> NormRect {
        match &self.book.path {
            Some(comic) => crate::trim::shown(comic, part.page, part.area),
            None => part.area,
        }
    }

    /// None while it is not known yet.
    fn parts_on_screen(
        &self,
        canvas: egui::Rect,
        drawn: &[(usize, egui::Rect)],
        now: f64,
    ) -> Option<Vec<pins::Part>> {
        if self.covering() {
            // A pin must not show what is still covered: it takes the panel read last.
            let mut covered = false;
            let mut last = None;
            let mut pages: Vec<usize> = drawn.iter().map(|(page, _)| *page).collect();
            pages.sort_unstable();
            for page in pages {
                let stops = self.stops_for(page)?;
                let clear = self.comic.progress.clear(page, stops.len());
                covered |= clear < stops.len();
                if clear > 0 {
                    let area = guided::lit(&stops, clear - 1);
                    last = Some(pins::Part { page, area });
                }
            }
            if covered {
                return Some(last.into_iter().collect());
            }
        }
        let close_up = self.camera.zoom != 1.0 || self.camera.pan != egui::Vec2::ZERO;
        let mut parts = Vec::new();
        for &(page, page_rect) in drawn {
            let visible = page_rect.intersect(canvas);
            if !visible.is_positive() {
                continue;
            }
            let (x0, y0) = to_page(visible.min, page_rect);
            let (x1, y1) = to_page(visible.max, page_rect);
            let visible = NormRect::new(x0, y0, x1, y1).clamped();
            let area = if self.guide.on {
                let panel = match (self.guide.place, self.stops_for(page)) {
                    (guided::Place::Panel(i), Some(stops)) if !self.guide.whole_page => {
                        guided::lit(&stops, i)
                    }
                    _ => NormRect::FULL,
                };
                let shared = panel.intersection_area(&visible);
                if close_up && !self.view.is_moving(now) && shared > 0.0 {
                    NormRect::new(
                        panel.x0.max(visible.x0),
                        panel.y0.max(visible.y0),
                        panel.x1.min(visible.x1),
                        panel.y1.min(visible.y1),
                    )
                } else {
                    panel
                }
            } else {
                visible
            };
            if area.width() > 0.01 && area.height() > 0.01 {
                parts.push(pins::Part { page, area });
            }
        }
        Some(parts)
    }

    /// Goes to a place in any comic, which is opened first if it is another one. If its file
    /// cannot be found, the reader is told so and the open comic stays.
    pub(super) fn go_to_spot(&mut self, ctx: &egui::Context, spot: pins::Spot) {
        self.stop_waiting();
        self.library.close();
        crate::side::focus_reader(ctx);
        if self.book.path.as_ref() == Some(&spot.comic) {
            self.jump_to_parts(spot.page(), &spot.parts);
            return;
        }
        let (comic, page, id) = (spot.comic.clone(), spot.page(), spot.id.clone());
        self.book.spot_from = self.book.path.clone().map(|path| (path, self.book.page));
        self.book.spot = Some(spot);
        self.approach(comic, Start::Page(page), Some(id));
    }

    /// Shows where in the comic just opened the reader wanted to go.
    pub(super) fn arrive_at_spot(&mut self) {
        let from = self.book.spot_from.take();
        let Some(spot) = self.book.spot.take() else {
            return;
        };
        let id = self.book.path.as_deref().map(crate::identity::comic_id);
        // Another comic may have been chosen meanwhile.
        if self.book.path.as_ref() == Some(&spot.comic) || id.as_ref() == Some(&spot.id) {
            self.jump_to_parts(spot.page(), &spot.parts);
            // There is no page to go back to in this comic.
            self.pin_jump.left_for = None;
            self.pin_jump.left_comic = from;
        }
    }

    fn jump_to_parts(&mut self, page: usize, parts: &[pins::Part]) {
        let page = page.min(self.book.pages.saturating_sub(1));
        if self.normalize_page(page) != self.book.page {
            self.pin_jump.left_for = Some(self.book.page);
        }
        self.turn_to_page(page);
        self.reset_view();
        if !self.guide.on {
            self.pin_jump.shown = Some((parts.to_vec(), None));
        } else if let Some(part) = parts.iter().find(|part| part.page == page) {
            self.guide.pending_stop = Some(StopTarget::At(part.area));
        }
    }

    /// Puts what a pin shows into the clip.
    fn add_pin_to_clip(&mut self, pin: &pins::Pin) {
        let Some(comic) = self.book.path.clone() else {
            return;
        };
        let title = self.comic.title.as_deref();
        for part in &pin.parts {
            let pick = cards::Pick::Area(self.part_on_page(part));
            let there = (self.studios.collected.of(&comic))
                .any(|(_, page, known)| page == part.page && known == pick);
            if !there {
                let name = || cards::comic_name(title, &comic);
                self.studios.collected.toggle(&comic, name, part.page, pick);
            }
        }
        if self.pick.tool != PickTool::Clip {
            self.toggle_clip();
        }
    }

    fn make_card_of_pin(&mut self, pin: &pins::Pin) {
        if let Some(part) = pin.parts.first() {
            let pick = cards::Pick::Area(self.part_on_page(part));
            self.make_card(part.page, pick, egui::Pos2::ZERO, pin.note().to_owned());
        }
    }

    /// Frames the pin the reader jumped to for a moment.
    pub(super) fn frame_pin(
        &mut self,
        painter: &egui::Painter,
        drawn: &[(usize, egui::Rect)],
        canvas: egui::Rect,
        now: f64,
    ) {
        const SHOWN_SECONDS: f64 = 1.6;
        const FADE_SECONDS: f64 = 0.5;
        let shown = self.pin_jump.shown.as_ref();
        let areas: Vec<NormRect> = shown.map_or_else(Vec::new, |(parts, _)| {
            parts.iter().map(|part| self.part_on_page(part)).collect()
        });
        // Its page is still being loaded into the strip.
        let coming = self.in_strip()
            && shown.is_some_and(|(parts, _)| {
                let loaded = |part: &pins::Part| self.comic.textures.contains_key(&part.page);
                parts.first().is_some_and(|part| !loaded(part))
            });
        let Some((parts, since)) = &mut self.pin_jump.shown else {
            return;
        };
        if drawn.is_empty() || coming {
            return;
        }
        let first = since.is_none();
        let left = *since.get_or_insert(now) + SHOWN_SECONDS - now;
        let mut around = egui::Rect::NOTHING;
        let color = ACCENT.gamma_multiply((left / FADE_SECONDS).clamp(0.0, 1.0) as f32);
        let mut there = false;
        for (part, area) in parts.iter().zip(areas) {
            let Some((_, page_rect)) = drawn.iter().find(|(page, _)| *page == part.page) else {
                continue;
            };
            there = true;
            // A frame around the whole page would say nothing.
            if area.area() < 0.9 {
                let place = area.on_screen(*page_rect);
                around = around.union(place);
                let stroke = egui::Stroke::new(5.0, color);
                painter.rect_stroke(place, 3.0, stroke, egui::StrokeKind::Outside);
            }
        }
        if left <= 0.0 || !there {
            self.pin_jump.shown = None;
        } else {
            painter.ctx().request_repaint();
        }
        if first && around.is_positive() && !canvas.contains_rect(around) {
            self.bring_into_view(around, canvas);
        }
    }

    /// Moves the page or the strip until `area`, which lies on it, is in the middle, or as far
    /// as the page goes.
    fn bring_into_view(&mut self, area: egui::Rect, canvas: egui::Rect) {
        let mut way = canvas.center() - area.center();
        if area.height() > canvas.height() {
            // It is read from its top.
            way.y = canvas.top() - area.top();
        }
        if self.in_strip() {
            self.scroll_by(-way.y, self.scroll_width(canvas));
        } else {
            self.camera.pan += way;
            self.camera.smaller = true;
            self.camera.glide.jump(self.camera.zoom, self.camera.pan);
        }
    }

    /// Where the board can take the reader back to.
    fn way_back(&self) -> Option<String> {
        let page = self
            .pin_jump
            .left_for
            .filter(|page| *page != self.book.page);
        if let Some(page) = page {
            return Some(format!("Back to page {}", page + 1));
        }
        let (comic, page) = self.pin_jump.left_comic.as_ref()?;
        let name: String = crate::cards::comic_name(None, comic)
            .chars()
            .take(40)
            .collect();
        Some(format!("Back to {name}, page {}", page + 1))
    }

    /// Goes back to where a pin was chosen. Says whether there was a way back.
    pub(super) fn go_back_from_pin(&mut self) -> bool {
        let left = self.pin_jump.left_for.take();
        if let Some(page) = left.filter(|page| *page != self.book.page) {
            self.turn_to_page(page);
        } else if let Some((comic, page)) = self.pin_jump.left_comic.take() {
            self.library.close();
            self.approach(comic, Start::Page(page), None);
        } else {
            return false;
        }
        true
    }

    /// Pins a whole page or a part of it, given as it is in the file.
    pub(super) fn pin_part(&mut self, ctx: &egui::Context, page: usize, area: NormRect) {
        if self.covering() && !self.comic.progress.opened(page) {
            self.say_briefly(ctx, "This page is still covered");
            return;
        }
        let texture = self.comic.textures.get(&page);
        let Some(texture) = texture.or_else(|| self.overview.picture(page)) else {
            return;
        };
        let size = texture.size_vec2();
        let shape = area.width() * size.x / (area.height() * size.y).max(1.0);
        self.pins.add(ctx, vec![pins::Part { page, area }], shape);
    }

    pub(super) fn draw_pins(&mut self, ctx: &egui::Context) {
        let mut board = std::mem::take(&mut self.pins);
        let filter = |painter: &egui::Painter, area| {
            self.filter_colors(painter, area);
            self.dim(painter, area);
        };
        let back = self.way_back();
        let top = if self.chrome.hud { 34.0 } else { 0.0 };
        board.look_for_others(ctx, &self.history);
        board.show_popup(ctx, top, &filter);
        let choice = board.show(
            ctx,
            self.book.pages > 0 && !self.overview.is_open(),
            back.as_deref(),
            &filter,
        );
        self.pins = board;
        self.act_on_pins(ctx, choice);
    }

    fn close_pins_window(&mut self) {
        self.windows.pins.close();
        self.pins.set_outside(false);
    }

    pub(super) fn draw_pins_window(&mut self, ctx: &egui::Context) {
        if !self.windows.pins.is_open() {
            return;
        }
        // Taken out while they are drawn, which needs the rest of the program.
        let nothing = crate::side::Window::new("", "", [0.0; 2]);
        let mut window = std::mem::replace(&mut self.windows.pins, nothing);
        let mut board = std::mem::take(&mut self.pins);
        let mut place = self.settings.windows.pins;
        let back = self.way_back();
        let can_add = self.book.pages > 0 && !self.overview.is_open() && !self.library.is_open();
        let shown = window.show(ctx, &mut place, true, |ui| {
            let typing = board.typing_outside();
            let filter = |painter: &egui::Painter, area| {
                self.filter_colors(painter, area);
                self.dim(painter, area);
            };
            // Escape closes an open menu first, and only then the window.
            let menu = egui::Popup::is_any_open(ui.ctx());
            let choice = board.show_outside(ui, can_add, back.as_deref(), &filter);
            let pressed = |key| ui.input(|i| i.key_pressed(key));
            let close = pressed(egui::Key::Escape) || pressed(egui::Key::J);
            let typing = typing || ui.memory(|m| m.focused().is_some());
            (choice, close && !menu && !typing && !board.typing_outside())
        });
        self.pins = board;
        self.windows.pins = window;
        self.settings.windows.pins = place;
        match shown {
            None | Some((None, true)) => self.close_pins_window(),
            Some((None, false)) => {}
            Some((Some(choice), _)) if !choice.leaves() => self.act_on_pins(ctx, Some(choice)),
            Some((choice, _)) => {
                self.library.close();
                self.act_on_pins(ctx, choice);
                crate::side::focus_reader(ctx);
            }
        }
    }

    fn act_on_pins(&mut self, ctx: &egui::Context, choice: Option<pins::Choice>) {
        match choice {
            Some(pins::Choice::Switch) => {
                let own = !self.settings.windows.pins.own;
                // Closes the one it is in.
                self.close_pins_window();
                self.settings.windows.pins.own = own;
                self.toggle_pinboard();
            }
            Some(pins::Choice::Jump(pin)) => self.jump_to_parts(pin.page(), &pin.parts),
            Some(pins::Choice::Open(spot)) => self.go_to_spot(ctx, spot),
            Some(pins::Choice::Card(pin)) => self.make_card_of_pin(&pin),
            Some(pins::Choice::Clip(pin)) => self.add_pin_to_clip(&pin),
            Some(pins::Choice::SaveEach(kind)) => {
                self.pins.save_each(ctx, kind, &self.settings.card);
            }
            Some(pins::Choice::Add) => self.ask_for_pin(),
            Some(pins::Choice::Back) => {
                self.go_back_from_pin();
            }
            None => {}
        }
    }
}
