//! The sheet with all looks of the page. It stands beside the page, which tries a look as long
//! as the pointer rests on its picture, and it is the one place that tells what is on.

use super::CbzApp;
use super::drawing::percent_slider;
use super::groups::SpreadMode;
use super::on_now::OnNow;
use super::toolbar::Click;
use crate::colorfilter::ColorFilter;
use crate::comfort::Comfort;
use crate::find::Look;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::theme;
use egui::{Align, Color32, Layout, Rect, Vec2, vec2};

const GAP: f32 = 8.0;
const MARGIN: f32 = 12.0;

/// Which looks are alternatives to each other, or help with the same thing.
const GROUPS: [(&str, &[Look]); 6] = [
    (
        "Layout",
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

/// How large everything on the sheet is.
#[derive(Clone, Copy, Debug)]
struct Sizes {
    sheet: f32,
    /// The names of the groups stand left of the pictures, or else above them.
    beside: f32,
    layout: Vec2,
    picture: Vec2,
    name: f32,
}

impl Sizes {
    /// What leaves the page enough room in a window of this width.
    fn of(window: f32) -> Self {
        /// The least that is left for the page.
        const PAGE: f32 = 360.0;
        if window >= 1180.0 {
            return Self {
                sheet: 660.0,
                beside: 84.0,
                layout: vec2(102.0, 60.0),
                picture: vec2(176.0, 74.0),
                name: 20.0,
            };
        }
        let sheet = (window - PAGE).clamp(280.0, 424.0);
        let inside = sheet - 2.0 * MARGIN - 4.0;
        let wide = ((inside - 2.0 * GAP) / 3.0).floor();
        let small = ((inside - 4.0 * GAP) / 5.0).floor();
        Self {
            sheet,
            beside: 0.0,
            layout: vec2(small, 52.0),
            picture: vec2(wide, 72.0),
            name: 32.0,
        }
    }
}

#[derive(Default)]
pub(super) struct Sheet {
    pub(super) open: bool,
    /// The picture under the pointer or with the focus, and since when. After a click that is
    /// never, so that what was just turned off is not tried at once.
    over: Option<(Look, f64)>,
}

/// What a look that is being tried has changed for the page alone.
pub(super) struct Tried {
    comfort: Comfort,
    filter: ColorFilter,
    cover: bool,
    translation: bool,
}

/// How long the pointer rests on a picture before the page tries its look.
const REST: f64 = 0.25;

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
            Look::CleanScan => settings.is_clean_scan(),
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
            Look::CleanScan => self.settings.set_clean_scan(on),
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

    pub(super) fn toggle_looks(&mut self) {
        self.looks = Sheet {
            open: !self.looks.open,
            over: None,
        };
        // It stands in the same place.
        self.close_dialog(super::dialogs::Dialog::Settings);
    }

    /// The look that the page tries now: one that is there at once and moves nothing.
    fn look_to_try(&self, now: f64) -> Option<Look> {
        let (look, since) = self.looks.over?;
        let page = self.book.page;
        let at_once = match look {
            Look::Night | Look::Filter(_) => true,
            Look::Covered => !self.in_strip(),
            Look::Translated => {
                let key = (page, self.settings.translation.fingerprint());
                let translations = &self.comic.analysis.translations;
                translations.get(&key).is_some_and(Result::is_ok)
            }
            _ => false,
        };
        (at_once && now - since >= REST && !self.is_look_on(look)).then_some(look)
    }

    /// Turns on what is tried, until `end_try`: only the page is drawn between the two, so that
    /// nothing else learns of it and nothing of it is saved.
    pub(super) fn try_look(&mut self, ctx: &egui::Context) -> Option<Tried> {
        let look = self.look_to_try(Self::now(ctx))?;
        let settings = &mut self.settings;
        let before = Tried {
            comfort: settings.comfort.clone(),
            filter: settings.color_filter,
            cover: settings.cover_unread,
            translation: self.overlays.translation,
        };
        match look {
            Look::Night => settings.comfort.set_night(true),
            Look::Filter(filter) => settings.color_filter = filter,
            Look::Covered => settings.cover_unread = true,
            Look::Translated => self.overlays.translation = true,
            _ => {}
        }
        Some(before)
    }

    pub(super) fn end_try(&mut self, tried: Option<Tried>) {
        let Some(before) = tried else { return };
        self.settings.comfort = before.comfort;
        self.settings.color_filter = before.filter;
        self.settings.cover_unread = before.cover;
        self.overlays.translation = before.translation;
    }

    /// The sheet at the right of the page, if it is open. Gives back the room that is left.
    pub(super) fn draw_look_sheet(&mut self, ui: &mut egui::Ui, window: Rect) -> Rect {
        let reading = self.book.pages > 0 && !self.library.is_open() && !self.overview.is_open();
        if !reading {
            self.looks.open = false;
        }
        if !self.looks.open {
            self.looks.over = None;
            self.chrome.contents_placed = false;
            return window;
        }
        let ctx = ui.ctx().clone();
        let sizes = Sizes::of(window.width());
        let colors = theme::of(ui.visuals());
        let frame = egui::Frame::NONE
            .fill(colors.surface)
            .inner_margin(egui::Margin::symmetric(MARGIN as i8, 8));
        let mut clicks = Vec::new();
        let shown = egui::Panel::right("look_sheet")
            .resizable(false)
            .exact_size(sizes.sheet)
            .frame(frame)
            .show(ui, |ui| {
                let bare = egui::Frame::NONE;
                egui::Panel::top("looks_on")
                    .frame(bare)
                    .show_separator_line(false)
                    .show(ui, |ui| self.draw_on_now(ui, &mut clicks));
                egui::Panel::bottom("look_foot")
                    .frame(bare)
                    .show(ui, |ui| self.draw_look_foot(ui, &mut clicks));
                egui::CentralPanel::default().frame(bare).show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| self.draw_look_groups(ui, sizes));
                });
            });
        for click in clicks {
            self.click(&ctx, click);
        }
        window.with_max_x(shown.response.rect.left())
    }

    /// What is on, each with a way to turn it off, or what is being tried.
    fn draw_on_now(&mut self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        /// Always as high, so that no picture moves away from under the pointer.
        const HEIGHT: f32 = 68.0;
        let on = self.on_now();
        let trying = self.look_to_try(Self::now(ui.ctx()));
        let width = ui.available_width();
        ui.set_min_size(vec2(width, HEIGHT));
        ui.horizontal(|ui| {
            let text = match trying {
                Some(look) => {
                    let name = self.name_of(look);
                    format!("{}: {name}. {}", tr("Trying"), tr("Click to keep it"))
                }
                None if on.is_empty() => tr("Nothing is on"),
                None => tr("On now"),
            };
            theme::strong(ui, text);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let cross = egui::Button::new("×").min_size(Vec2::splat(theme::CONTROL));
                if ui.add(cross).on_hover_text(tr("Close")).clicked() {
                    self.looks.open = false;
                }
                let all = egui::Button::new(tr("Turn all off"))
                    .shortcut_text(hotkeys::primary_label(Action::PlainReading));
                let all = ui.add_enabled(!self.is_plain(), all);
                let about = "Turns all effects and tools off. How they are set up stays";
                if all.on_hover_text(tr(about)).clicked() {
                    clicks.push(Click::Key(Action::PlainReading));
                }
            });
        });
        ui.horizontal(|ui| {
            if on.is_empty() {
                let text = "Click a picture to turn it on. Rest on it to try it on the page.";
                ui.add(egui::Label::new(egui::RichText::new(tr(text)).weak()).truncate());
                return;
            }
            let mut off = None;
            // The last ones are in a menu where the row has no room for them.
            let names: Vec<String> = on.iter().map(|&on| self.name_of_on(on)).collect();
            let font = egui::TextStyle::Button.resolve(ui.style());
            let mut room = width;
            let mut fits = 0;
            for name in &names {
                let text = format!("{name}  ×");
                let galley = ui
                    .painter()
                    .layout_no_wrap(text, font.clone(), Color32::WHITE);
                room -= galley.size().x + 2.0 * ui.spacing().button_padding.x + GAP;
                let last = fits + 1 == names.len();
                if room < if last { 0.0 } else { 48.0 } {
                    break;
                }
                fits += 1;
            }
            let chip = |ui: &mut egui::Ui, i: usize, off: &mut Option<OnNow>| {
                let chip = egui::Button::new(format!("{}  ×", names[i])).selected(true);
                if ui.add(chip).on_hover_text(tr("Turn it off")).clicked() {
                    *off = Some(on[i]);
                }
            };
            for i in 0..fits {
                chip(ui, i, &mut off);
            }
            if fits < on.len() {
                ui.menu_button(format!("+{}", on.len() - fits), |ui| {
                    for i in fits..on.len() {
                        chip(ui, i, &mut off);
                    }
                });
            }
            if let Some(off) = off {
                self.turn_off(ui.ctx(), off);
            }
        });
    }

    fn draw_look_groups(&mut self, ui: &mut egui::Ui, sizes: Sizes) {
        let before = self.looks.over.take();
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        for (name, looks) in GROUPS {
            let picture = if looks.len() > 3 {
                sizes.layout
            } else {
                sizes.picture
            };
            if sizes.beside == 0.0 {
                theme::strong(ui, tr(name));
            }
            ui.horizontal_top(|ui| {
                if sizes.beside > 0.0 {
                    let place = vec2(sizes.beside - GAP, picture.y);
                    ui.allocate_ui_with_layout(place, Layout::top_down(Align::Min), |ui| {
                        ui.set_min_size(place);
                        ui.add(egui::Label::new(theme::section_name(tr(name))).wrap());
                    });
                }
                for look in looks {
                    self.look_tile(ui, *look, picture, sizes.name, before);
                }
            });
            if looks.iter().any(|look| self.has_details(ui, *look)) {
                self.draw_look_details(ui, looks, sizes.beside);
            }
        }
    }

    fn has_details(&self, ui: &egui::Ui, look: Look) -> bool {
        match look {
            Look::Night => {
                self.is_look_on(look) || ui.data(|d| d.get_temp(night_held())).unwrap_or(false)
            }
            Look::Filter(_) => self.is_look_on(look),
            Look::Sharper | Look::Colored => {
                self.is_look_on(look) && look.model().is_some_and(|model| !model.is_installed())
            }
            _ => false,
        }
    }

    /// How strong what is on is, and models that it still needs, right under its row.
    fn draw_look_details(&mut self, ui: &mut egui::Ui, looks: &[Look], beside: f32) {
        // Sliders do not go to a next line by themselves, and would push the sheet aside.
        let in_row = beside > 0.0;
        if looks.contains(&Look::Night) && self.has_details(ui, Look::Night) {
            let comfort = &mut self.settings.comfort;
            let mut sliders = |ui: &mut egui::Ui| {
                let warm = percent_slider(&mut comfort.warmth).text(tr("Warmth"));
                let warm = ui.add(warm).dragged();
                let dim = super::settings_interface::dim_slider(comfort).text(tr("Dimming"));
                ui.add(dim).dragged() || warm
            };
            let held = if in_row {
                ui.horizontal(|ui| {
                    ui.add_space(beside);
                    sliders(ui)
                })
                .inner
            } else {
                sliders(ui)
            };
            ui.data_mut(|d| d.insert_temp(night_held(), held));
        }
        let filter = Look::Filter(self.settings.color_filter);
        if looks.contains(&filter) {
            ui.horizontal(|ui| {
                ui.add_space(beside);
                let slider = percent_slider(&mut self.settings.color_filter_strength);
                ui.add(slider.text(tr(filter.name())));
            });
            if let Some(error) = self.effects.color_filters.error() {
                let text = format!("Color filters do not work on this computer: {error}");
                let text = egui::RichText::new(tr(text)).color(ui.visuals().error_fg_color);
                ui.add(egui::Label::new(text).wrap());
            }
        }
        // For the others a message over the page asks.
        for look in [Look::Sharper, Look::Colored] {
            if looks.contains(&look)
                && self.has_details(ui, look)
                && let Some(model) = look.model()
            {
                let needs = format!("{}: {}", tr(look.name()), tr("needs a model, once"));
                ui.horizontal(|ui| {
                    ui.add_space(beside);
                    ui.label(needs);
                });
                ui.horizontal(|ui| {
                    ui.add_space(beside);
                    self.draw_download_button(ui, model);
                });
            }
        }
    }

    pub(super) fn name_of(&self, look: Look) -> String {
        let target = &self.settings.translation.target_language;
        match look {
            Look::Translated if target == "Polish" => tr("In Polish"),
            Look::Translated => tr(format!("Into: {}", tr(target.as_str()))),
            // There is less room on the sheet.
            Look::Wide => tr("Full width"),
            _ => tr(look.name()),
        }
    }

    fn look_hint(look: Look) -> String {
        let about = match look {
            // Doctors and other programs call it so.
            Look::Filter(filter) if filter.label() != look.name() => {
                format!("{}. {}", tr(filter.label()), tr(look.about()))
            }
            _ => tr(look.about()),
        };
        match look.action() {
            Some(action) => format!("{about} ({})", hotkeys::primary_label(action)),
            None => about,
        }
    }

    /// A picture with its name under it, and a check mark on it when it is on.
    fn look_tile(
        &mut self,
        ui: &mut egui::Ui,
        look: Look,
        picture: Vec2,
        name: f32,
        before: Option<(Look, f64)>,
    ) {
        let size = picture + vec2(0.0, name + 2.0);
        let (place, response) = ui.allocate_exact_size(size, egui::Sense::click());
        let (on, label) = (self.is_look_on(look), self.name_of(look));
        let pointed = response.hovered() || response.has_focus();
        if ui.is_rect_visible(place) {
            let painter = ui.painter();
            let colors = theme::of(ui.visuals());
            let at = Rect::from_min_size(place.min, picture).shrink(2.0);
            self.draw_look(painter, at, look);
            draw_frame(painter, at, colors, on, pointed);
            let missing = look.model().filter(|model| !model.is_installed());
            if let Some(model) = missing {
                let font = egui::FontId::proportional(11.0);
                let text = format!("{} MB", model.megabytes());
                let galley = painter.layout_no_wrap(text, font, Color32::WHITE);
                let size = galley.size() + vec2(8.0, 2.0);
                let corner = at.left_bottom() - vec2(0.0, size.y);
                let tag = Rect::from_min_size(corner, size);
                painter.rect_filled(tag, 0.0, Color32::from_black_alpha(200));
                painter.galley(tag.min + vec2(4.0, 1.0), galley, Color32::WHITE);
            }
            let family = if on {
                theme::semibold()
            } else {
                egui::FontFamily::Proportional
            };
            let font = egui::FontId::new(13.0, family);
            let mut job =
                egui::text::LayoutJob::simple(label.clone(), font, colors.text, picture.x);
            job.halign = Align::Center;
            job.wrap.max_rows = if name > 30.0 { 2 } else { 1 };
            let galley = painter.layout_job(job);
            let below = at.center_bottom() + vec2(0.0, 4.0);
            painter.galley(below, galley, colors.text);
        }
        if pointed {
            let now = Self::now(ui.ctx());
            let since = before.filter(|(there, _)| *there == look);
            let since = since.map_or(now, |(_, since)| since);
            self.looks.over = Some((look, since));
            if since.is_finite() && now - since < REST {
                let left = std::time::Duration::from_secs_f64(REST - (now - since));
                ui.ctx().request_repaint_after(left);
            }
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, true, on, label.clone())
        });
        if response.on_hover_text(Self::look_hint(look)).clicked() {
            self.choose_look(ui.ctx(), look);
            self.looks.over = Some((look, f64::INFINITY));
        }
    }

    fn draw_around(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(tr("Around the page"));
        super::settings_interface::background_swatches(ui, &mut self.settings.comfort);
    }

    /// Which way the pages go, how large they are, what is around them, and where else to go.
    fn draw_look_foot(&mut self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        ui.add_space(6.0);
        // A row that is too long would push the sheet aside.
        let narrow = ui.available_width() < 560.0;
        ui.horizontal(|ui| {
            let mut rtl = self.direction.rtl();
            let about = "Which way the pages and panels go. Manga is read from the right";
            let choices = [(false, "From the left"), (true, "From the right")];
            let choices = choices.map(|(rtl, name)| (rtl, tr(name), tr(about)));
            if theme::segments(ui, &mut rtl, choices) {
                clicks.push(Click::Key(Action::ToggleRtl));
            }
            ui.add_space(8.0);
            self.draw_zoom_buttons(ui, clicks);
            if !narrow {
                ui.add_space(8.0);
                self.draw_around(ui);
            }
        });
        if narrow {
            ui.horizontal(|ui| self.draw_around(ui));
        }
        ui.horizontal_wrapped(|ui| {
            let map = egui::Button::new(tr("Panel map"))
                .selected(self.overlays.panel_map)
                .shortcut_text(hotkeys::primary_label(Action::TogglePanelMap));
            if ui.add(map).clicked() {
                clicks.push(Click::Key(Action::TogglePanelMap));
            }
            ui.separator();
            theme::make_bar(ui);
            let button = |ui: &mut egui::Ui, name: &str, action: Action| {
                let button =
                    egui::Button::new(tr(name)).shortcut_text(hotkeys::primary_label(action));
                ui.add(button).clicked()
            };
            if button(ui, "All pages", Action::ToggleOverview) {
                clicks.push(Click::Overview);
            }
            if !self.comic.bookmarks.is_empty() {
                let name = super::toolbar::menu_name("Contents");
                let menu = ui.menu_button(name, |ui| self.draw_contents(ui));
                if menu.inner.is_none() {
                    self.chrome.contents_placed = false;
                }
                menu.response
                    .on_hover_text(tr("Chapters marked in this comic"));
            }
            for (name, action) in [
                ("Full screen", Action::ToggleFullscreen),
                ("Hide the toolbar", Action::ToggleHud),
            ] {
                if button(ui, name, action) {
                    self.looks.open = false;
                    clicks.push(Click::Key(action));
                }
            }
        });
    }
}

/// Whether a slider of the night mode is dragged: both may be at nothing for a moment then.
fn night_held() -> egui::Id {
    egui::Id::unique("night_slider_held")
}

/// The frame of a picture to click, and a check mark in its corner when it is on.
pub(super) fn draw_frame(
    painter: &egui::Painter,
    at: Rect,
    colors: &theme::Palette,
    on: bool,
    pointed: bool,
) {
    let (width, color) = match (on, pointed) {
        (true, _) => (3.0, colors.accent),
        (false, true) => (2.0, colors.text),
        _ => (1.0, colors.outline),
    };
    let edge = egui::Stroke::new(width, color);
    painter.rect_stroke(at, 0.0, edge, egui::StrokeKind::Outside);
    if on {
        let middle = at.min + vec2(12.0, 12.0);
        painter.circle_filled(middle, 9.0, colors.accent);
        let check = [vec2(-4.0, 0.0), vec2(-1.0, 3.5), vec2(4.5, -3.5)];
        let check = check.map(|by| middle + by).to_vec();
        painter.line(check, egui::Stroke::new(2.0, colors.on_accent));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_is_on_the_sheet_once() {
        let on_sheet = GROUPS.iter().flat_map(|(_, looks)| *looks).copied();
        let on_sheet: Vec<Look> = on_sheet.collect();
        assert_eq!(on_sheet.len(), Look::ALL.len());
        for look in Look::ALL {
            assert!(on_sheet.contains(&look), "{look:?}");
        }
    }

    #[test]
    fn a_row_of_pictures_fits_and_leaves_room_for_the_page() {
        for window in [700.0, 820.0, 1000.0, 1180.0, 1280.0, 2500.0] {
            let sizes = Sizes::of(window);
            let inside = sizes.sheet - 2.0 * MARGIN - sizes.beside;
            assert!(3.0 * sizes.picture.x + 2.0 * GAP <= inside, "{window}");
            assert!(5.0 * sizes.layout.x + 4.0 * GAP <= inside, "{window}");
            assert!(window - sizes.sheet >= 360.0, "{window}");
        }
    }
}
