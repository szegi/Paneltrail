//! The card studio: the window where a pick becomes a card, with its text and look.

use super::caption::{Origin, wording};
use super::words::{COLORS, Reach, SIZES, Words};
use super::{
    CardSettings, Format, LINE_SIZE, Layout, Source, Spot, ZOOM, compose, draw_line, file_name,
    filling,
};
use crate::app::menu_name;
use crate::cutouts::{Board, Item, open_path, save_temp, to_color_image};
use crate::lang::tr;
use crate::leave::Leaving;
use crate::naming;
use crate::theme::{self, Part};
use image::{RgbaImage, imageops};
use std::path::{Path, PathBuf};

/// A cut-out object on the card.
pub(super) struct Figure {
    id: u64,
    /// Already turned around if `flipped`.
    pub(super) image: RgbaImage,
    flipped: bool,
    pub(super) layout: Layout,
}

/// All that the look of a card depends on, except its pictures.
#[derive(Clone, PartialEq)]
struct Look {
    format: Format,
    layout: Layout,
    balloon: bool,
    figures: Vec<(u64, bool, Layout)>,
    words: Vec<Words>,
    line: Option<(String, Spot, f32)>,
    scale: f32,
}

struct Preview {
    look: Look,
    texture: egui::TextureHandle,
    /// How far the words reach.
    words: Vec<Reach>,
}

/// The window where a card is finished, saved and copied.
#[derive(Default)]
pub struct Studio {
    pub open: bool,
    pub(super) source: Option<Source>,
    /// Show the balloon alone rather than its panel.
    balloon: bool,
    pub(super) citation: String,
    /// Of the panel or balloon.
    layout: Option<Layout>,
    /// In front of it, the last one foremost.
    pub(super) figures: Vec<Figure>,
    /// In front of everything.
    words: Vec<Words>,
    /// Numbers figures and words.
    next_figure: u64,
    /// The figure or words being changed; otherwise the panel or balloon is.
    pub(super) active: Option<u64>,
    origin: Origin,
    preview: Option<Preview>,
    message: Option<String>,
    /// The card as it was when it was opened, saved or copied last.
    settled: Option<Look>,
    /// It was changed after that.
    changed: bool,
    /// What was picked while this card was not saved yet.
    waiting: Option<(Source, Origin)>,
    /// The wording for every card, while the reader looks at it.
    pattern: Option<String>,
    written: Option<PathBuf>,
    leaving: Leaving,
}

impl Studio {
    /// Starts a new card; the window opens, or comes to the front. A card that is not saved yet
    /// stays until the reader has decided about it.
    pub fn start(
        &mut self,
        ctx: &egui::Context,
        source: Source,
        origin: Origin,
        settings: &CardSettings,
    ) {
        if self.open {
            ctx.send_viewport_cmd_to(Self::viewport(), egui::ViewportCommand::Focus);
            if self.changed {
                self.waiting = Some((source, origin));
                return;
            }
        }
        *self = Self {
            open: true,
            balloon: source.balloon.is_some(),
            source: Some(source),
            citation: wording(&origin, settings.wording.as_deref()),
            origin,
            ..Self::default()
        };
    }

    /// Work that would be lost if the program ended now.
    pub fn has_unsaved(&self) -> bool {
        self.open && self.changed
    }

    /// Asks what becomes of the open card when something else was picked.
    fn ask_to_replace(&mut self, ui: &egui::Ui, settings: &CardSettings) {
        if self.waiting.is_none() {
            return;
        }
        let (mut keep, mut replace) = (false, false);
        let mut save = false;
        egui::Modal::new(egui::Id::unique("replace_card")).show(ui.ctx(), |ui| {
            ui.set_max_width(380.0);
            ui.label(tr(
                "This card is not saved yet. Start a new one with what you picked?",
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                keep = ui.button(tr("Keep this card")).clicked();
                save = ui.button(tr("Save it first...")).clicked();
                replace = ui.button(tr("Start the new one")).clicked();
            });
        });
        let escape = egui::Modifiers::NONE;
        if keep || ui.input_mut(|i| i.consume_key(escape, egui::Key::Escape)) {
            self.waiting = None;
        }
        if save {
            self.save(ui.ctx(), settings);
            replace = self.settled.as_ref() == Some(&self.look(settings, 0.0));
        }
        if replace && let Some((source, origin)) = self.waiting.take() {
            self.changed = false;
            self.start(ui.ctx(), source, origin, settings);
            ui.ctx().request_repaint();
        }
    }

    /// Puts a cut-out object on the open card, or on a new one of its own.
    pub fn add_cutout(&mut self, ctx: &egui::Context, item: &Item, settings: &CardSettings) {
        /// Leaves something to see of the picture behind it.
        const BESIDE: f32 = 0.7;

        if !self.open {
            self.start(ctx, Source::behind(item), item.card_origin(), settings);
        } else {
            ctx.send_viewport_cmd_to(Self::viewport(), egui::ViewportCommand::Focus);
        }
        let alone = self.figures.is_empty() && self.picture().is_none();
        self.next_figure += 1;
        self.figures.push(Figure {
            id: self.next_figure,
            image: item.as_shown().into_owned(),
            flipped: false,
            layout: Layout {
                zoom: if alone { 1.0 } else { BESIDE },
                ..Layout::START
            },
        });
        self.active = Some(self.next_figure);
        self.message = None;
    }

    fn active_figure(&mut self) -> Option<&mut Figure> {
        let id = self.active?;
        self.figures.iter_mut().find(|f| f.id == id)
    }

    fn active_words(&mut self) -> Option<&mut Words> {
        let id = self.active?;
        self.words.iter_mut().find(|w| w.id == id)
    }

    fn add_words(&mut self) {
        self.next_figure += 1;
        self.words.push(Words::new(self.next_figure));
        self.active = Some(self.next_figure);
    }

    /// Takes a figure or words off the card.
    pub(super) fn remove_figure(&mut self, id: u64) {
        self.figures.retain(|f| f.id != id);
        self.words.retain(|w| w.id != id);
        self.active = None;
    }

    /// How the picture sits that is being changed.
    fn layout_mut(&mut self) -> &mut Layout {
        let at = self
            .active
            .and_then(|id| self.figures.iter().position(|f| f.id == id));
        match at {
            Some(at) => &mut self.figures[at].layout,
            None => self.layout.get_or_insert(Layout::START),
        }
    }

    fn viewport() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("paneltrail_card")
    }

    pub fn show_window(
        &mut self,
        ctx: &egui::Context,
        settings: &mut CardSettings,
        cutouts: &mut Board,
    ) {
        if !self.open {
            return;
        }
        let closed = ctx.show_viewport_immediate(
            Self::viewport(),
            egui::ViewportBuilder::default()
                .with_title(tr("Paneltrail — card"))
                .with_inner_size([980.0, 680.0]),
            |ui, _| {
                self.ui(ui, settings, cutouts);
                self.changed = self
                    .settled
                    .as_ref()
                    .is_some_and(|settled| *settled != self.look(settings, 0.0));
                self.ask_to_replace(ui, settings);
                let question = "This card is not saved. Close it and lose the changes?";
                let at_stake = self.changed.then_some(question);
                self.leaving.check(ui, at_stake)
            },
        );
        if closed {
            self.open = false;
            // The pictures are large.
            self.source = None;
            self.figures.clear();
            self.preview = None;
            self.settled = None;
        }
    }

    fn look(&self, settings: &CardSettings, scale: f32) -> Look {
        Look {
            format: settings.format,
            layout: self.layout.unwrap_or(Layout::START),
            balloon: self.balloon,
            figures: (self.figures.iter())
                .map(|f| (f.id, f.flipped, f.layout))
                .collect(),
            words: self.words.clone(),
            line: self
                .line_text(settings)
                .map(|text| (text, settings.spot, settings.size)),
            scale,
        }
    }

    /// Nothing is lost now if the window is closed.
    fn settle(&mut self, settings: &CardSettings) {
        self.settled = Some(self.look(settings, 0.0));
    }

    /// The panel or balloon.
    fn picture(&self) -> Option<&RgbaImage> {
        let source = self.source.as_ref().filter(|s| !s.bare)?;
        let balloon = source.balloon.as_ref().filter(|_| self.balloon);
        Some(balloon.unwrap_or(&source.panel))
    }

    /// Everything in front of the background, from back to front.
    pub(super) fn pictures(&self) -> Vec<(&RgbaImage, Layout)> {
        let picture = self
            .picture()
            .map(|p| (p, self.layout.unwrap_or(Layout::START)));
        picture
            .into_iter()
            .chain(self.figures.iter().map(|f| (&f.image, f.layout)))
            .collect()
    }

    /// The foremost figure at a point of the card, where it is not transparent.
    pub(super) fn figure_at(&self, format: Format, x: f32, y: f32) -> Option<u64> {
        let [w, h] = format.size().map(|v| v as f32);
        let found = self.figures.iter().rev().find(|figure| {
            let [left, top, right, bottom] = figure.layout.place(&figure.image, format, w, h);
            let (u, v) = (
                (x * w - left) / (right - left),
                (y * h - top) / (bottom - top),
            );
            let (iw, ih) = (figure.image.width() as f32, figure.image.height() as f32);
            (0.0..1.0).contains(&u)
                && (0.0..1.0).contains(&v)
                && figure.image.get_pixel((u * iw) as u32, (v * ih) as u32).0[3] > 0
        });
        found.map(|figure| figure.id)
    }

    fn line_text(&self, settings: &CardSettings) -> Option<String> {
        let text = self.citation.trim();
        (settings.citation && !text.is_empty()).then(|| text.to_owned())
    }

    fn render(
        &self,
        ctx: &egui::Context,
        settings: &CardSettings,
        scale: f32,
    ) -> Option<(RgbaImage, Vec<Reach>)> {
        let widest = settings.format.size()[0] as f32 * 0.8 * scale;
        let line = self
            .line_text(settings)
            .and_then(|text| draw_line(ctx, &text, LINE_SIZE * settings.size * scale, widest));
        let source = self.source.as_ref()?;
        let mut card = compose(
            &self.pictures(),
            &source.panel,
            settings.format,
            scale,
            line.as_ref().map(|line| (line, settings.spot)),
        );
        let words = self.words.iter();
        let reach = words
            .filter_map(|words| words.draw(ctx, &mut card, settings.format, scale))
            .collect();
        Some((card, reach))
    }

    fn render_whole(&self, ctx: &egui::Context, settings: &CardSettings) -> Option<RgbaImage> {
        Some(self.render(ctx, settings, 1.0)?.0)
    }

    /// The words at a point of the card.
    fn words_at(&self, x: f32, y: f32) -> Option<u64> {
        let reach = &self.preview.as_ref()?.words;
        let found = self.words.iter().rev().find(|words| {
            let Some(reach) = reach.iter().find(|reach| reach.id == words.id) else {
                return false;
            };
            let away = |i: usize, v: f32| (v - reach.middle[i]).abs() <= reach.half[i];
            away(0, x) && away(1, y)
        });
        found.map(|words| words.id)
    }

    fn ui(&mut self, ui: &mut egui::Ui, settings: &mut CardSettings, cutouts: &mut Board) {
        let ctx = ui.ctx().clone();
        if let Some(id) = self.active
            && !ctx.text_edit_focused()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
        {
            self.remove_figure(id);
        }
        theme::side_panel(ui, "card_options", |ui, part| match part {
            Part::Options => self.draw_choices(ui, settings, cutouts),
            Part::Foot => self.draw_output(ui, &ctx, settings),
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::TABLE))
            .show(ui, |ui| self.draw_preview(ui, settings));
    }

    /// The format, what is shown and its size, cut-outs, words and the caption.
    fn draw_choices(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut CardSettings,
        cutouts: &mut Board,
    ) {
        theme::section(ui, "Shape");
        // Places and sizes are shares of the card, so they fit the other shape too.
        let formats = Format::ALL.map(|f| (f, tr(f.label()), tr(f.description())));
        theme::segments(ui, &mut settings.format, formats);
        theme::section(ui, "Picture");
        if self.source.as_ref().is_some_and(|s| s.balloon.is_some()) {
            let choices = [
                (true, tr("Balloon"), String::new()),
                (false, tr("Whole panel"), String::new()),
            ];
            if theme::segments(ui, &mut self.balloon, choices) {
                self.layout = None;
            }
        }
        self.draw_size(ui, settings.format);
        ui.horizontal_wrapped(|ui| self.figure_buttons(ui, cutouts, settings));
        theme::section(ui, "Text");
        self.draw_words(ui);
        theme::section(ui, "Caption");
        ui.checkbox(&mut settings.citation, tr("Name the comic and the page"));
        ui.add_enabled(
            settings.citation,
            egui::TextEdit::singleline(&mut self.citation).desired_width(f32::INFINITY),
        );
        ui.add_enabled_ui(settings.citation, |ui| {
            let menu = egui::containers::menu::MenuButton::new(menu_name("Place and wording"))
                .config(
                    egui::containers::menu::MenuConfig::new()
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                );
            menu.ui(ui, |ui| self.draw_caption_menu(ui, settings))
                .0
                .on_hover_text(tr("Its place, its size, and a wording to keep"));
        });
    }

    /// The size slider, with buttons to fit the picture or fill the card.
    fn draw_size(&mut self, ui: &mut egui::Ui, format: Format) {
        if self.active_words().is_some() {
            return;
        }
        ui.add(
            egui::Slider::new(&mut self.layout_mut().zoom, ZOOM)
                .logarithmic(true)
                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0))
                .custom_parser(|s| {
                    Some(s.trim_end_matches('%').trim().parse::<f64>().ok()? / 100.0)
                })
                .text(tr("Size")),
        );
        ui.horizontal(|ui| self.draw_fit(ui, format));
    }

    fn draw_fit(&mut self, ui: &mut egui::Ui, format: Format) {
        if ui
            .button(tr("Fit"))
            .on_hover_text(tr("All of the picture, on its blurred copy"))
            .clicked()
        {
            *self.layout_mut() = Layout::START;
        }
        if ui
            .button(tr("Fill"))
            .on_hover_text(tr("Crop the picture to the shape of the card"))
            .clicked()
        {
            let zoom = match self.active_figure() {
                Some(figure) => Some(filling(&figure.image, format)),
                None => self.picture().map(|picture| filling(picture, format)),
            };
            if let Some(zoom) = zoom {
                *self.layout_mut() = Layout {
                    zoom,
                    ..Layout::START
                };
            }
        }
    }

    /// Adding words, and what the selected ones say and look like.
    fn draw_words(&mut self, ui: &mut egui::Ui) {
        if ui
            .button(tr("Add text"))
            .on_hover_text(tr("Large words of your own, to be moved about on the card"))
            .clicked()
        {
            self.add_words();
        }
        let Some(words) = self.active_words() else {
            return;
        };
        ui.add(
            egui::TextEdit::multiline(&mut words.text)
                .id(egui::Id::unique(("card_words", words.id)))
                .desired_rows(2)
                .desired_width(f32::INFINITY),
        );
        ui.add(
            egui::Slider::new(&mut words.size, SIZES)
                .logarithmic(true)
                .fixed_decimals(0)
                .text(tr("Size")),
        );
        ui.horizontal_wrapped(|ui| {
            for (color, name) in COLORS {
                let [r, g, b] = color;
                let button = egui::Button::new(tr("    "))
                    .fill(egui::Color32::from_rgb(r, g, b))
                    .selected(false)
                    .stroke(if words.color == color {
                        egui::Stroke::new(2.5, theme::GLOW)
                    } else {
                        egui::Stroke::new(1.0, egui::Color32::GRAY)
                    });
                if ui.add(button).on_hover_text(tr(name)).clicked() {
                    words.color = color;
                }
            }
            ui.color_edit_button_srgb(&mut words.color)
                .on_hover_text(tr("Any other color"));
        });
        ui.checkbox(&mut words.outline, tr("Outline"));
        ui.checkbox(&mut words.comic, tr("Comic letters"));
        let id = words.id;
        if ui
            .button(tr("Remove text"))
            .on_hover_text(tr("Delete key"))
            .clicked()
        {
            self.remove_figure(id);
        }
    }

    /// Where the caption goes, its size, and ready wordings for it.
    fn draw_caption_menu(&mut self, ui: &mut egui::Ui, settings: &mut CardSettings) {
        settings.draw_place(ui);
        ui.separator();
        ui.label(tr("Wording"));
        let usual = self.origin.usual();
        let note = self.origin.note.clone();
        let both = format!("{note} · {usual}");
        let mut ready = vec![usual];
        if !note.is_empty() {
            ready.extend([note, both]);
        }
        for text in ready.iter().filter(|text| !text.trim().is_empty()) {
            if ui.button(tr(text)).clicked() {
                self.citation.clone_from(text);
                ui.close();
            }
        }
        ui.separator();
        self.draw_pattern(ui, settings);
        if settings.wording.is_some() && ui.button(tr("Go back to the usual wording")).clicked() {
            settings.wording = None;
            self.citation = self.origin.usual();
            ui.close();
        }
    }

    /// A wording for every card. It is shown before it is kept.
    fn draw_pattern(&mut self, ui: &mut egui::Ui, settings: &mut CardSettings) {
        let Some(mut pattern) = self.pattern.take() else {
            if ui
                .button(tr("Use this wording for every card..."))
                .on_hover_text(tr(
                    "Also for clips, pictures and reels. You see it before it is kept",
                ))
                .clicked()
            {
                self.pattern = Some(self.origin.as_wording(&self.citation));
            }
            return;
        };
        ui.label(tr("Every card, clip and reel will say:"));
        ui.add(egui::TextEdit::singleline(&mut pattern).desired_width(300.0));
        ui.weak(tr(
            "{comic}, {page} and {note} are filled in for each picture.",
        ));
        if !pattern.contains("{comic}") {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                tr("There is no {comic} in it, so all of them will name the same comic or none."),
            );
        }
        let this = wording(&self.origin, Some(&pattern));
        ui.label(tr(format!("This card: {this}")));
        let (mut keep, mut cancel) = (false, false);
        ui.horizontal(|ui| {
            keep = ui.button(tr("Use it")).clicked();
            cancel = ui.button(tr("Cancel")).clicked();
        });
        if keep {
            settings.wording = Some(pattern);
            self.citation = this;
            ui.close();
        } else if !cancel {
            self.pattern = Some(pattern);
        }
    }

    /// What was done last, saving, and what else can be done with the card.
    fn draw_output(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, settings: &mut CardSettings) {
        let hint = if self.figures.is_empty() && self.words.is_empty() {
            "Drag the picture to move it, scroll to resize it."
        } else {
            "Click a cut-out or a text to select it. Drag to move, scroll to resize, Delete removes it."
        };
        let message = self.message.as_deref().unwrap_or(hint);
        ui.label(super::message_text(ui, message));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if theme::primary(ui, tr("Save...")).clicked() {
                self.save(ctx, settings);
            }
            if ui
                .button(tr("Copy"))
                .on_hover_text(tr("Copy to the clipboard as an image"))
                .clicked()
                && let Some(card) = self.render_whole(ctx, settings)
            {
                ctx.copy_image(to_color_image(&card));
                self.settle(settings);
                self.message = Some("Card copied to the clipboard.".into());
            }
            theme::rest_menu(ui, |ui| self.draw_rest(ui, ctx, settings));
        });
    }

    fn draw_rest(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, settings: &CardSettings) {
        if ui
            .button(tr("Open in image editor"))
            .on_hover_text(tr("Saves a PNG and opens it with your default image app"))
            .clicked()
            && let Some(card) = self.render_whole(ctx, settings)
        {
            let opened = save_temp(&card, "card").and_then(|path| open_path(&path));
            self.message = Some(match opened {
                Ok(()) => "Opened in your image editor.".into(),
                Err(message) => message,
            });
        }
        let show = egui::Button::new(tr("Show in folder"));
        if ui.add_enabled(self.written.is_some(), show).clicked()
            && let Some(path) = &self.written
            && let Err(message) = naming::show_in_folder(path)
        {
            self.message = Some(message);
        }
    }

    fn figure_buttons(&mut self, ui: &mut egui::Ui, cutouts: &mut Board, settings: &CardSettings) {
        if cutouts.items.is_empty() && self.figures.is_empty() {
            return;
        }
        let ctx = ui.ctx().clone();
        ui.add_enabled_ui(!cutouts.items.is_empty(), |ui| {
            ui.menu_button(menu_name("Add cut-out"), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(400.0)
                    .show(ui, |ui| {
                        for item in &mut cutouts.items {
                            let texture = item.texture(&ctx).clone();
                            let size = texture.size_vec2();
                            let fit = (64.0 / size.x.max(size.y)).min(1.0);
                            let picture = egui::Image::new((texture.id(), size * fit));
                            let label = format!("#{} · {}", item.id, item.origin());
                            let button = egui::Button::image_and_text(picture, label);
                            if ui.add(button).clicked() {
                                self.add_cutout(&ctx, item, settings);
                                ui.close();
                            }
                        }
                    });
            })
            .response
            .on_hover_text(tr(
                "Put an object you extracted (E) in front of the picture",
            ));
        });
        let Some(id) = self.active_figure().map(|figure| figure.id) else {
            return;
        };
        if ui.button(tr("Flip")).clicked()
            && let Some(figure) = self.active_figure()
        {
            imageops::flip_horizontal_in_place(&mut figure.image);
            figure.flipped = !figure.flipped;
        }
        if self.figures.len() > 1
            && ui.button(tr("Front")).clicked()
            && let Some(at) = self.figures.iter().position(|f| f.id == id)
        {
            let figure = self.figures.remove(at);
            self.figures.push(figure);
        }
        if ui
            .button(tr("Remove"))
            .on_hover_text(tr("Delete key"))
            .clicked()
        {
            self.remove_figure(id);
        }
    }

    fn draw_preview(&mut self, ui: &mut egui::Ui, settings: &CardSettings) {
        let ctx = ui.ctx().clone();
        let area = ui.available_rect_before_wrap().shrink(16.0);
        let [w, h] = settings.format.size().map(|v| v as f32);
        let points = (area.width() / w).min(area.height() / h).max(0.01);
        let frame = egui::Rect::from_center_size(area.center(), egui::vec2(w, h) * points);

        let response = ui.interact(
            frame,
            ui.scope_id().with("card_preview"),
            egui::Sense::click_and_drag(),
        );
        let pressed = ui.input(|i| i.pointer.press_origin());
        if (response.drag_started() || response.clicked())
            && let Some(at) = pressed.or(response.interact_pointer_pos())
        {
            let at = (at - frame.min) / frame.size();
            self.active = self
                .words_at(at.x, at.y)
                .or_else(|| self.figure_at(settings.format, at.x, at.y));
        }
        if response.dragged() {
            let moved = response.drag_delta() / frame.size();
            // Its middle stays on the card, so it cannot get lost.
            let offset = match self.active_words() {
                Some(words) => &mut words.offset,
                None => &mut self.layout_mut().offset,
            };
            offset[0] = (offset[0] + moved.x).clamp(-0.5, 0.5);
            offset[1] = (offset[1] + moved.y).clamp(-0.5, 0.5);
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            let scroll = ui.input(|i| i.smooth_scroll_delta().y);
            if scroll != 0.0 {
                let (size, range) = match self.active_words() {
                    Some(words) => (&mut words.size, SIZES),
                    None => (&mut self.layout_mut().zoom, ZOOM),
                };
                *size = (*size * (scroll * 0.002).exp()).clamp(*range.start(), *range.end());
            }
        }

        let scale = (points * ctx.pixels_per_point()).min(1.0);
        let look = self.look(settings, scale);
        if self.settled.is_none() {
            self.settle(settings);
        }
        let current = self.preview.as_ref().is_some_and(|p| p.look == look);
        if !current && let Some((card, words)) = self.render(&ctx, settings, scale) {
            let texture = ctx.load_texture(
                "card_preview",
                to_color_image(&card),
                egui::TextureOptions::LINEAR,
            );
            self.preview = Some(Preview {
                look,
                texture,
                words,
            });
        }
        if let Some(preview) = &self.preview {
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter()
                .image(preview.texture.id(), frame, uv, egui::Color32::WHITE);
        }
        let words = self.preview.as_ref().map(|preview| preview.words.iter());
        let reach = words.and_then(|mut words| words.find(|w| Some(w.id) == self.active));
        if let Some(Reach { middle, half, .. }) = reach {
            let area = egui::Rect::from_center_size(
                frame.min + egui::Vec2::from(*middle) * frame.size(),
                egui::Vec2::from(*half) * 2.0 * frame.size(),
            );
            ui.painter_at(frame).rect_stroke(
                area,
                0.0,
                egui::Stroke::new(1.5, theme::GLOW),
                egui::StrokeKind::Inside,
            );
        }
        if let Some(figure) = self.active_figure() {
            let size = frame.size();
            let [x0, y0, x1, y1] =
                (figure.layout).place(&figure.image, settings.format, size.x, size.y);
            let area = egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1));
            ui.painter_at(frame).rect_stroke(
                area.translate(frame.min.to_vec2()),
                0.0,
                egui::Stroke::new(1.5, theme::GLOW),
                egui::StrokeKind::Inside,
            );
        }
    }

    fn save(&mut self, ctx: &egui::Context, settings: &CardSettings) {
        let fallback = self
            .source
            .as_ref()
            .and_then(|s| s.page)
            .map_or_else(|| "card".into(), |page| format!("card p{}", page + 1));
        let name = if self.citation.trim().is_empty() {
            &fallback
        } else {
            &self.citation
        };
        let what = self
            .source
            .as_ref()
            .map_or("", |s| match (s.what, self.balloon) {
                // The panel of a balloon was chosen instead.
                ("balloon", false) => "panel",
                (what, _) => what,
            });
        let name = file_name(&format!("{} {what}", name.trim()), settings.format);
        let kinds: [(&str, &[&str]); 2] =
            [("PNG image", &["png"]), ("JPEG image", &["jpg", "jpeg"])];
        let Some(path) = naming::ask(&name, "png", &kinds) else {
            return;
        };
        let path = match super::with_ending(path, &["png", "jpg", "jpeg"]) {
            Ok(path) => path,
            Err(message) => {
                self.message = Some(message);
                return;
            }
        };
        let Some(card) = self.render_whole(ctx, settings) else {
            return;
        };
        self.message = Some(match write_card(&card, &path) {
            Ok(()) => {
                self.settle(settings);
                self.written = Some(path.clone());
                format!("Saved {}", path.display())
            }
            Err(e) => format!("Could not save {}: {e}", path.display()),
        });
    }
}

/// Saves as the file's extension says. Cards have no transparent parts.
pub fn write_card(card: &RgbaImage, path: &Path) -> Result<(), String> {
    let card = image::DynamicImage::ImageRgba8(card.clone()).into_rgb8();
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if matches!(extension.as_str(), "jpg" | "jpeg") {
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut file = std::io::BufWriter::new(file);
        return image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 92)
            .encode_image(&card)
            .map_err(|e| e.to_string());
    }
    card.save(path).map_err(|e| e.to_string())
}
