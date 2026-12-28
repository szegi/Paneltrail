//! The sheet with all looks of the page, each as a small picture of the page being read, and
//! four of them in the empty room beside it.

use super::CbzApp;
use super::drawing::percent_slider;
use super::groups::SpreadMode;
use super::toolbar::Click;
use crate::analysis::Downloadable;
use crate::colorfilter::ColorFilter;
use crate::find::Look;
use crate::geometry::NormRect;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::theme;
use egui::{Color32, Rect, pos2, vec2};

const TILE: egui::Vec2 = vec2(92.0, 90.0);
const PICTURE: f32 = 54.0;
const GAP: f32 = 6.0;

/// Which looks are alternatives to each other, or help with the same thing.
const GROUPS: [(&str, &[Look]); 6] = [
    (
        "Size",
        &[
            Look::WholePage,
            Look::Wide,
            Look::TwoPages,
            Look::Strip,
            Look::Panels,
        ],
    ),
    (
        "Brightness",
        &[
            Look::Night,
            Look::Filter(ColorFilter::HighContrast),
            Look::Filter(ColorFilter::LowSaturation),
        ],
    ),
    (
        "Color vision",
        &[
            Look::Filter(ColorFilter::Protanopia),
            Look::Filter(ColorFilter::Deuteranopia),
            Look::Filter(ColorFilter::Tritanopia),
        ],
    ),
    (
        "Words",
        &[Look::Translated, Look::BigBalloons, Look::ReadAloud],
    ),
    (
        "Poor scans",
        &[Look::CleanScan, Look::Sharper, Look::Colored],
    ),
    ("For fun", &[Look::Covered, Look::Depth, Look::PaperPages]),
];

/// In the room beside the page.
const BESIDE: [Look; 4] = [Look::Wide, Look::Panels, Look::Night, Look::Translated];
const BESIDE_TILE: egui::Vec2 = vec2(100.0, 110.0);
/// They go this many seconds after the pointer came to rest, in so many more.
const SHOWN: f32 = 3.0;
const FADING: f32 = 0.4;

/// Draws a part of a page much smaller than it is. The graphics card looks at four points of a
/// picture only, so it is drawn several times, each a little moved, and all are mixed.
fn draw_small(painter: &egui::Painter, texture: &egui::TextureHandle, place: Rect, part: Rect) {
    const STEPS: usize = 4;
    let shift = part.size() / STEPS as f32 / place.size() / painter.pixels_per_point();
    let middle = (STEPS as f32 - 1.0) / 2.0;
    for i in 0..STEPS * STEPS {
        let (x, y) = ((i % STEPS) as f32 - middle, (i / STEPS) as f32 - middle);
        let part = part.translate(vec2(x * shift.x, y * shift.y));
        let tint = Color32::from_white_alpha((255.0 / (i + 1) as f32).round() as u8);
        painter.image(texture.id(), place, part, tint);
    }
}

const WHOLE: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));

/// Where a page of this shape lies, whole, in the middle of `place`.
fn whole_in(place: Rect, size: egui::Vec2) -> Rect {
    let by = (place.width() / size.x.max(1.0)).min(place.height() / size.y.max(1.0));
    Rect::from_center_size(place.center(), size * by)
}

/// The upper part of a page as wide as `place`.
fn wide_in(place: Rect, size: egui::Vec2) -> Rect {
    let height = place.width() * size.y / size.x.max(1.0);
    Rect::from_min_size(place.min, vec2(place.width(), height))
}

impl CbzApp {
    pub(super) fn is_look_on(&self, look: Look) -> bool {
        let settings = &self.settings;
        let layout = |layout| !self.guide.on && self.spread_mode == layout;
        match look {
            Look::WholePage => layout(SpreadMode::Single) && !settings.comfort.fit_width,
            Look::Wide => !self.guide.on && settings.comfort.fit_width,
            Look::TwoPages => layout(SpreadMode::Double),
            Look::Strip => layout(SpreadMode::Scroll),
            Look::Panels => self.guide.on,
            Look::Night => settings.comfort.is_night(),
            Look::Filter(filter) => settings.color_filter == filter,
            Look::CleanScan => {
                let cleanup = &settings.cleanup;
                cleanup.crop && cleanup.straighten && cleanup.denoise
            }
            Look::Sharper => settings.cleanup.upscale,
            Look::Colored => settings.cleanup.colorize,
            Look::Translated => self.overlays.translation,
            Look::BigBalloons => settings.bubble_pop,
            Look::ReadAloud => settings.speech.on,
            Look::Covered => settings.cover_unread,
            Look::Depth => settings.depth_effect,
            Look::PaperPages => settings.comfort.page_curl,
        }
    }

    /// Turns a look on, or off if it is on. One of the layouts is always on.
    pub(super) fn choose_look(&mut self, ctx: &egui::Context, look: Look) {
        let on = !self.is_look_on(look);
        match look {
            Look::WholePage => {
                self.lay_out(SpreadMode::Single);
                self.settings.comfort.fit_width = false;
                self.reset_view();
            }
            Look::Wide => {
                if self.guide.on {
                    self.exit_guided();
                }
                if self.settings.comfort.fit_width != on {
                    self.toggle_fit();
                }
            }
            Look::TwoPages | Look::Strip => self.lay_out(match (look, on) {
                (_, false) => SpreadMode::Single,
                (Look::Strip, _) => SpreadMode::Scroll,
                _ => SpreadMode::Double,
            }),
            Look::Night => self.settings.comfort.set_night(on),
            Look::Filter(filter) => {
                self.settings.color_filter = if on { filter } else { ColorFilter::Off };
            }
            Look::CleanScan => {
                let cleanup = &mut self.settings.cleanup;
                cleanup.crop = on;
                cleanup.straighten = on;
                cleanup.denoise = on;
            }
            Look::Sharper => self.settings.cleanup.upscale = on,
            Look::Colored => self.settings.cleanup.colorize = on,
            Look::PaperPages => self.settings.comfort.page_curl = on,
            _ => {
                if let Some(action) = look.action() {
                    self.do_action(ctx, action);
                }
            }
        }
        ctx.request_repaint();
    }

    fn lay_out(&mut self, layout: SpreadMode) {
        if self.guide.on {
            self.exit_guided();
        }
        while self.spread_mode != layout {
            self.toggle_spread_mode();
        }
    }

    /// The page being read as it would look. Without a comic there is only the name.
    fn draw_look(&self, painter: &egui::Painter, place: Rect, look: Look) {
        let painter = &painter.with_clip_rect(place.intersect(painter.clip_rect()));
        painter.rect_filled(place, 0.0, self.settings.comfort.background());
        let page = self.book.page;
        let Some(texture) = self.comic.textures.get(&page) else {
            return;
        };
        let size = texture.size_vec2();
        let wide = wide_in(place, size);
        let part_of =
            |part: &NormRect| Rect::from_min_max(pos2(part.x0, part.y0), pos2(part.x1, part.y1));
        let warmth = |warmth, filter, strength| {
            let filters = &self.effects.color_filters;
            filters.apply(painter, place, filter, strength, warmth);
        };
        match look {
            Look::WholePage => draw_small(painter, texture, whole_in(place, size), WHOLE),
            Look::TwoPages => {
                let next = self.comic.textures.get(&(page + 1)).unwrap_or(texture);
                let both = vec2(size.x * 2.0, size.y);
                let both = whole_in(place, both);
                let (left, right) = both.split_left_right_at_fraction(0.5);
                let (first, second) = if self.direction.rtl() {
                    (right, left)
                } else {
                    (left, right)
                };
                draw_small(painter, texture, first.shrink(0.5), WHOLE);
                draw_small(painter, next, second.shrink(0.5), WHOLE);
            }
            Look::Strip => {
                let width = place.width() * 0.45;
                let height = width * size.y / size.x.max(1.0);
                let top = pos2(place.center().x - width / 2.0, place.top() - height * 0.4);
                for (i, page) in [page, page + 1].into_iter().enumerate() {
                    let texture = self.comic.textures.get(&page).unwrap_or(texture);
                    let corner = top + vec2(0.0, height * i as f32);
                    let part = Rect::from_min_size(corner, vec2(width, height));
                    draw_small(painter, texture, part, WHOLE);
                }
            }
            Look::Panels => {
                let stops = self.stops_for(page).unwrap_or_default();
                let small = |stop: &&NormRect| part_of(stop).area() < 0.9;
                let first = stops.iter().find(small).map(part_of);
                // Not looked for yet: about where the first one usually is.
                let start = if self.direction.rtl() { 0.5 } else { 0.05 };
                let part = first.unwrap_or(Rect::from_min_size(pos2(start, 0.05), vec2(0.45, 0.3)));
                let place = whole_in(place.shrink(3.0), part.size() * size);
                draw_small(painter, texture, place, part);
            }
            Look::Night => {
                draw_small(painter, texture, wide, WHOLE);
                warmth(0.6, ColorFilter::Off, 0.0);
                painter.rect_filled(place, 0.0, Color32::from_black_alpha(90));
            }
            Look::Filter(filter) => {
                draw_small(painter, texture, wide, WHOLE);
                warmth(0.0, filter, self.settings.color_filter_strength.max(0.5));
            }
            Look::CleanScan => {
                let part = WHOLE.shrink(0.05);
                draw_small(painter, texture, wide, part);
            }
            Look::Sharper => {
                let part = Rect::from_min_size(pos2(0.1, 0.05), vec2(0.35, 0.35));
                draw_small(painter, texture, wide, part);
            }
            Look::Translated => {
                draw_small(painter, texture, wide, WHOLE);
                self.draw_page_translation(painter, page, wide, 3.0);
                let target = &self.settings.translation.target_language;
                let code = crate::translate::iso_code(target).unwrap_or("?");
                let middle = place.center();
                painter.rect_filled(
                    Rect::from_center_size(middle, vec2(34.0, 22.0)),
                    8.0,
                    Color32::WHITE,
                );
                let font = egui::FontId::new(13.0, theme::semibold());
                let center = egui::Align2::CENTER_CENTER;
                painter.text(middle, center, code.to_uppercase(), font, Color32::BLACK);
            }
            Look::Covered => {
                draw_small(painter, texture, wide, WHOLE);
                let hidden = place.with_min_y(place.center().y);
                painter.rect_filled(hidden, 0.0, Color32::from_gray(120));
            }
            Look::BigBalloons => {
                draw_small(painter, texture, wide, WHOLE);
                let balloon = Rect::from_center_size(place.center(), vec2(50.0, 28.0));
                painter.rect_filled(balloon.translate(vec2(1.0, 2.0)), 14.0, Color32::BLACK);
                painter.rect_filled(balloon, 14.0, Color32::WHITE);
                for (y, half) in [(-5.0, 14.0), (0.0, 17.0), (5.0, 10.0)] {
                    let at = balloon.center() + vec2(0.0, y);
                    let line = at.x - half..=at.x + half;
                    painter.hline(line, at.y, egui::Stroke::new(1.5, Color32::BLACK));
                }
            }
            Look::ReadAloud => {
                draw_small(painter, texture, wide, WHOLE);
                painter.rect_filled(place, 0.0, Color32::from_black_alpha(110));
                for (i, half) in [6.0, 13.0, 9.0, 16.0, 7.0].into_iter().enumerate() {
                    let at = place.center() + vec2((i as f32 - 2.0) * 7.0, 0.0);
                    let line = at.y - half..=at.y + half;
                    painter.vline(at.x, line, egui::Stroke::new(3.0, theme::GLOW));
                }
            }
            Look::PaperPages => {
                draw_small(painter, texture, wide, WHOLE);
                let corner = place.right_bottom();
                let fold = [corner - vec2(26.0, 0.0), corner - vec2(0.0, 30.0)];
                let paper = Color32::from_rgb(236, 226, 204);
                let none = egui::Stroke::NONE;
                let ground = self.settings.comfort.background();
                let under = vec![fold[0], fold[1], corner];
                painter.add(egui::Shape::convex_polygon(under, ground, none));
                let over = vec![fold[0], fold[1], corner - vec2(22.0, 26.0)];
                painter.add(egui::Shape::convex_polygon(over, paper, none));
            }
            Look::Wide | Look::Colored | Look::Depth => draw_small(painter, texture, wide, WHOLE),
        }
    }

    /// A small picture with its name under it. `shown` is less than 1 while it fades.
    fn draw_tile(
        &self,
        ui: &egui::Ui,
        place: Rect,
        response: &egui::Response,
        look: Look,
        picture: f32,
    ) {
        let painter = ui.painter();
        let colors = theme::of(ui.visuals());
        let on = self.is_look_on(look);
        let at = Rect::from_min_size(place.min, vec2(place.width(), picture)).shrink(3.0);
        self.draw_look(painter, at, look);
        let (width, color) = if on {
            (3.0, colors.accent)
        } else if response.hovered() || response.has_focus() {
            (2.0, colors.text)
        } else {
            (1.0, colors.outline)
        };
        let outside = egui::StrokeKind::Outside;
        painter.rect_stroke(at, 0.0, egui::Stroke::new(width, color), outside);
        let missing = look.model().filter(|model| !model.is_installed());
        if let Some(model) = missing {
            let font = egui::FontId::proportional(11.0);
            let text = format!("{} MB", model.megabytes());
            let galley = painter.layout_no_wrap(text, font, Color32::WHITE);
            let size = galley.size() + vec2(8.0, 2.0);
            let tag = Rect::from_min_size(at.right_bottom() - size, size);
            painter.rect_filled(tag, 0.0, Color32::from_black_alpha(200));
            painter.galley(tag.min + vec2(4.0, 1.0), galley, Color32::WHITE);
        }
    }

    fn name_of(&self, look: Look) -> String {
        let target = &self.settings.translation.target_language;
        match look {
            Look::Translated if target == "Polish" => tr("In Polish"),
            Look::Translated => tr(format!("Into: {}", tr(target.as_str()))),
            _ => tr(look.name()),
        }
    }

    fn look_hint(look: Look) -> String {
        match look.action() {
            Some(action) => format!("{} ({})", tr(look.about()), hotkeys::primary_label(action)),
            None => tr(look.about()),
        }
    }

    /// The name under a small picture, in two lines at most.
    fn draw_name(&self, painter: &egui::Painter, look: Look, below: Rect, ink: Color32) {
        let mut job = egui::text::LayoutJob::simple(
            self.name_of(look),
            egui::FontId::proportional(12.0),
            ink,
            below.width(),
        );
        job.halign = egui::Align::Center;
        job.wrap.max_rows = 2;
        let galley = painter.layout_job(job);
        painter.galley(below.center_top(), galley, ink);
    }

    fn look_tile(&mut self, ui: &mut egui::Ui, look: Look) {
        let (place, response) = ui.allocate_exact_size(TILE, egui::Sense::click());
        if ui.is_rect_visible(place) {
            self.draw_tile(ui, place, &response, look, PICTURE);
            let below = place.with_min_y(place.top() + PICTURE + 2.0);
            let ink = theme::of(ui.visuals()).text;
            self.draw_name(ui.painter(), look, below, ink);
        }
        let (on, name) = (self.is_look_on(look), self.name_of(look));
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, name.clone()));
        if response.on_hover_text(Self::look_hint(look)).clicked() {
            self.choose_look(ui.ctx(), look);
        }
    }

    /// Every look of the page, with what belongs to those that are on, and below them the
    /// order of the pages, the zoom and the ways out.
    pub(super) fn draw_look_sheet(&mut self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        // Buttons look like buttons here, and not like the lines of a menu.
        let style = ui.ctx().global_style();
        ui.set_style(style);
        let window = ui.ctx().content_rect();
        let two = 6.0 * (TILE.x + GAP) + 24.0;
        let width = two.min(window.width() - 40.0);
        ui.set_width(width);
        let height = (window.bottom() - ui.cursor().top() - 24.0).max(160.0);
        egui::ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height)
            .show(ui, |ui| {
                if self.book.pages > 0 {
                    self.draw_look_groups(ui, width >= two);
                    self.draw_look_details(ui);
                    ui.separator();
                }
                self.draw_look_foot(ui, clicks);
            });
    }

    fn draw_look_groups(&mut self, ui: &mut egui::Ui, side_by_side: bool) {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        let mut groups = GROUPS.iter().peekable();
        while let Some((name, looks)) = groups.next() {
            let beside = groups.next_if(|(_, more)| side_by_side && looks.len() + more.len() <= 6);
            let row =
                std::iter::once((name, looks)).chain(beside.map(|(name, looks)| (name, looks)));
            let row: Vec<_> = row.collect();
            ui.horizontal_top(|ui| {
                for (i, (name, looks)) in row.into_iter().enumerate() {
                    if i > 0 {
                        ui.add_space(12.0);
                    }
                    ui.vertical(|ui| {
                        theme::strong(ui, tr(*name));
                        ui.horizontal_wrapped(|ui| {
                            for look in *looks {
                                self.look_tile(ui, *look);
                            }
                        });
                    });
                }
            });
        }
    }

    /// How strong what is on is, and models that it still needs.
    fn draw_look_details(&mut self, ui: &mut egui::Ui) {
        // Both may be at nothing for a moment while one is dragged.
        let held = ui.scope_id().with("night_slider_held");
        if self.settings.comfort.is_night() || ui.data(|d| d.get_temp(held)).unwrap_or(false) {
            let comfort = &mut self.settings.comfort;
            ui.horizontal_wrapped(|ui| {
                let warm = percent_slider(&mut comfort.warmth);
                let warm = ui.add(warm.text(tr("Warm the page (less blue)"))).dragged();
                let dim = super::settings_interface::dim_slider(comfort);
                let dim = ui.add(dim).dragged();
                ui.data_mut(|d| d.insert_temp(held, warm || dim));
            });
        }
        if self.settings.color_filter != ColorFilter::Off {
            let slider = percent_slider(&mut self.settings.color_filter_strength);
            ui.add(slider.text(tr("Color filter")));
            if let Some(error) = self.effects.color_filters.error() {
                let text = format!("Color filters do not work on this computer: {error}");
                ui.colored_label(ui.visuals().error_fg_color, tr(text));
            }
        }
        // For the others a message over the page asks.
        for look in [Look::Sharper, Look::Colored] {
            let missing = |model: &Downloadable| !model.is_installed();
            if self.is_look_on(look)
                && let Some(model) = look.model().filter(missing)
            {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{}: {}",
                        tr(look.name()),
                        tr("needs a model, once")
                    ));
                    self.draw_download_button(ui, model);
                });
            }
        }
    }

    fn draw_look_foot(&mut self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        let comic = self.book.pages > 0;
        ui.horizontal_wrapped(|ui| {
            for (rtl, name) in [(false, "From the left"), (true, "From the right")] {
                let here = self.direction.rtl() == rtl;
                let button = ui.add(egui::Button::new(tr(name)).selected(here));
                let about = "Which way the pages and panels go. Manga is read from the right";
                if button.on_hover_text(tr(about)).clicked() && !here {
                    clicks.push(Click::Key(Action::ToggleRtl));
                }
            }
            ui.add_space(8.0);
            self.draw_zoom_buttons(ui, clicks);
            ui.add_space(8.0);
            ui.label(tr("Around the page"));
            super::settings_interface::background_swatches(ui, &mut self.settings.comfort);
        });
        ui.horizontal_wrapped(|ui| {
            if !self.comic.bookmarks.is_empty() {
                let name = super::toolbar::menu_name("Contents");
                ui.menu_button(name, |ui| self.draw_contents(ui))
                    .response
                    .on_hover_text(tr("Chapters marked in this comic"));
            }
            let button = |ui: &mut egui::Ui, name: &str, on: bool, action: Action| {
                let button = egui::Button::new(tr(name))
                    .selected(on)
                    .shortcut_text(hotkeys::primary_label(action));
                ui.add_enabled(comic || action != Action::ToggleOverview, button)
                    .clicked()
            };
            let all = self.overview.is_open() || self.windows.overview.is_open();
            if button(ui, "All pages", all, Action::ToggleOverview) {
                clicks.push(Click::Overview);
                ui.close();
            }
            let map = self.overlays.panel_map;
            if button(ui, "Panel map", map, Action::TogglePanelMap) {
                clicks.push(Click::Key(Action::TogglePanelMap));
            }
            for (name, action) in [
                ("Full screen", Action::ToggleFullscreen),
                ("Hide the toolbar", Action::ToggleHud),
            ] {
                if button(ui, name, false, action) {
                    clicks.push(Click::Key(action));
                    ui.close();
                }
            }
            let plain = egui::Button::new(tr("Just the page"))
                .shortcut_text(hotkeys::primary_label(Action::PlainReading));
            let plain = ui.add_enabled(!self.is_plain(), plain);
            let about = "Turns all effects and tools off. How they are set up stays";
            if plain.on_hover_text(tr(about)).clicked() {
                clicks.push(Click::Key(Action::PlainReading));
            }
            if theme::primary(ui, tr("Done")).clicked() {
                ui.close();
            }
        });
    }

    /// Whether there is room for small pictures between the edge of the window and the page.
    fn room_beside_page(&self, area: Rect, page: Rect) -> Option<Rect> {
        /// For the arrow that turns the page.
        const EDGE: f32 = 72.0;
        const TO_PAGE: f32 = 20.0;
        let right = page.left() - TO_PAGE;
        let fits = right - BESIDE_TILE.x >= area.left() + EDGE;
        let most = ((area.height() - 32.0) / BESIDE_TILE.y).floor();
        if !fits || most < 1.0 {
            return None;
        }
        let height = BESIDE_TILE.y * most.min(BESIDE.len() as f32);
        let middle = pos2(right - BESIDE_TILE.x / 2.0, area.center().y);
        Some(Rect::from_center_size(middle, vec2(BESIDE_TILE.x, height)))
    }

    /// Small pictures of the page as it would look, left of a page that leaves room there.
    /// They fade once the pointer rests, and nothing of the page is ever covered.
    pub(super) fn draw_beside_page(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        pages: &[(usize, Rect)],
    ) {
        let &[(_, page)] = pages else { return };
        let wanted = self.settings.comfort.margin
            && !self.guide.on
            && !self.in_strip()
            && !self.pick.is_on()
            && !self.dialog_open()
            && !self.aids.rest.is_asleep()
            && !self.is_introducing();
        let Some(column) = self.room_beside_page(area, page).filter(|_| wanted) else {
            return;
        };
        let (rests, over) = ui.input(|i| {
            let over = i.pointer.hover_pos().is_some_and(|at| column.contains(at));
            (i.pointer.time_since_last_movement(), over)
        });
        let shown = if over {
            1.0
        } else {
            1.0 - ((rests - SHOWN) / FADING).clamp(0.0, 1.0)
        };
        if shown <= 0.0 {
            return;
        }
        let ctx = ui.ctx().clone();
        if rests < SHOWN {
            let left = std::time::Duration::from_secs_f32(SHOWN - rests);
            ctx.request_repaint_after(left);
        } else if !over {
            ctx.request_repaint();
        }
        let ground = self.settings.comfort.background();
        // Legible on any color around the page.
        let ink = if ground.intensity() > 0.5 {
            Color32::BLACK
        } else {
            Color32::from_gray(225)
        };
        let mut chosen = None;
        for (i, look) in BESIDE.into_iter().enumerate() {
            let corner = column.min + vec2(0.0, i as f32 * BESIDE_TILE.y);
            let place = Rect::from_min_size(corner, BESIDE_TILE);
            if !column.contains_rect(place.shrink(1.0)) {
                break;
            }
            let id = ui.scope_id().with(("beside_page", i));
            let response = ui.interact(place, id, egui::Sense::click());
            let picture = 72.0;
            self.draw_tile(ui, place, &response, look, picture);
            let below = place.with_min_y(place.top() + picture + 1.0);
            self.draw_name(ui.painter(), look, below, ink);
            if shown < 1.0 {
                let alpha = 1.0 - shown;
                ui.painter()
                    .rect_filled(place, 0.0, ground.gamma_multiply(alpha));
            }
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.on_hover_text(Self::look_hint(look)).clicked() {
                chosen = Some(look);
            }
        }
        if let Some(look) = chosen {
            self.choose_look(&ctx, look);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_is_on_the_sheet_once() {
        let on_sheet: Vec<Look> = GROUPS
            .iter()
            .flat_map(|(_, looks)| *looks)
            .copied()
            .collect();
        assert_eq!(on_sheet.len(), Look::ALL.len());
        for look in Look::ALL {
            assert!(on_sheet.contains(&look), "{look:?}");
        }
    }

    #[test]
    fn a_small_page_keeps_its_shape() {
        let place = Rect::from_min_size(pos2(10.0, 10.0), vec2(90.0, 60.0));
        let page = vec2(1000.0, 1500.0);
        let whole = whole_in(place, page);
        assert!(place.contains_rect(whole));
        assert!((whole.height() / whole.width() - 1.5).abs() < 0.01);
        let wide = wide_in(place, page);
        assert_eq!((wide.width(), wide.height()), (90.0, 135.0));
    }
}
