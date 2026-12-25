//! The window for collected panels: their order, the preview of the film and saving it as a
//! video or a GIF. Saving them as pictures is in `studio_pictures`.

use super::collection::{Collection, Comic, Picked, Reordered};
use super::pages::Slots;
use super::panels::{Cut, Panel, Panels, cut_panels};
use super::studio_pictures::{Dragged, SheetPreview};
use super::{
    Change, ClipSettings, Export, Film, Kind, MOST_IN_CLIP, Movement, PREVIEW, Progress, Shape,
    scale_of, write_file,
};
use crate::cards::{self, CardSettings, Origin};
use crate::cutouts::{open_path, to_color_image};
use crate::lang::tr;
use crate::leave::Leaving;
use crate::loader::guarded;
use crate::naming;
use crate::pins::Spot;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};

/// What the panels become.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Make {
    #[default]
    Pictures,
    Clip,
}

struct Preview {
    settings: ClipSettings,
    line: Option<String>,
    film: Film,
    texture: egui::TextureHandle,
    /// The moment the texture shows.
    time: f32,
}

#[derive(Default)]
pub struct Studio {
    pub open: bool,
    /// The reader wants to see where a panel is from.
    pub go_to: Option<Spot>,
    make: Make,
    loading: Option<Receiver<Result<Cut, String>>>,
    pub(super) panels: Panels,
    /// Which panel is in which frame of the pages.
    pub(super) slots: Slots,
    pub(super) rtl: bool,
    /// `None` until the reader writes one.
    citation: Option<String>,
    preview: Option<Preview>,
    pub(super) sheet: Option<SheetPreview>,
    paused: bool,
    time: f32,
    /// When the preview last moved on, by the clock of egui. A real clock, because the frames
    /// come only every 33 ms and making one can take longer, so the time between frames that
    /// egui guesses would play the clip slower than it is.
    ticked: Option<f64>,
    pub(super) export: Option<Export>,
    pub(super) written: Option<PathBuf>,
    pub(super) message: Option<String>,
    /// The order was changed or a panel removed, which the collection does not know yet.
    changed: Option<Reordered>,
    /// What was made of the panels when the window was closed or opened again.
    kept: Option<Kept>,
    /// A picture for the clipboard, being made.
    pub(super) copying: Option<Receiver<Option<egui::ColorImage>>>,
    /// The order of the panels or the text was changed, and not saved.
    touched: bool,
    leaving: Leaving,
    /// What was asked for while a file is written or something is not saved.
    waiting: Option<(Make, Collection, bool)>,
    /// How captions look and what they say, as chosen for cards.
    pub(super) look: CardSettings,
}

/// Work in the window that comes back with the same panels.
struct Kept {
    panels: Vec<Picked>,
    citation: Option<String>,
    slots: Slots,
}

impl Studio {
    /// Opens the window with the picked panels, which are cut out in the background.
    /// What is being written there, or was changed and not saved, stays until the reader has
    /// decided about it.
    pub fn start(&mut self, ctx: &egui::Context, make: Make, panels: &Collection, rtl: bool) {
        let others = panels.0 != self.panels.picks();
        if self.open && (self.export.is_some() || (self.touched && others)) {
            self.waiting = Some((make, panels.clone(), rtl));
            ctx.send_viewport_cmd_to(Self::viewport(), egui::ViewportCommand::Focus);
            return;
        }
        let touched = self.open && self.touched;
        let picks = panels.0.clone();
        let kept = self.keep().filter(|kept| kept.panels == picks);
        let citation = kept.as_ref().and_then(|kept| kept.citation.clone());
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let result = guarded(|| Ok(cut_panels(&picks)));
            let _ = tx.send(result);
            repaint.request_repaint();
        });
        *self = Self {
            open: true,
            make,
            loading: Some(rx),
            rtl,
            citation,
            kept,
            touched,
            changed: self.changed.take(),
            ..Self::default()
        };
        ctx.send_viewport_cmd_to(Self::viewport(), egui::ViewportCommand::Focus);
    }

    /// Work that would be lost if the program ended now. The collected panels themselves are kept.
    pub fn has_unsaved(&self) -> bool {
        self.open && (self.export.is_some() || self.touched)
    }

    fn ask_to_replace(&mut self, ui: &egui::Ui) {
        if self.waiting.is_none() {
            return;
        }
        let question = if self.export.is_some() {
            "A file is still being written. Stop it and start with the panels you chose now?"
        } else {
            "What you made of these panels is not saved. Start with the ones you chose now?"
        };
        let Some(replace) = crate::leave::ask_to_replace(ui, question) else {
            return;
        };
        let waiting = self.waiting.take();
        if let Some((make, panels, rtl)) = waiting.filter(|_| replace) {
            self.stop_writing();
            self.touched = false;
            self.start(ui.ctx(), make, &panels, rtl);
        }
    }

    fn stop_writing(&mut self) {
        if let Some(export) = self.export.take() {
            export.progress.stop.store(true, Ordering::Relaxed);
        }
    }

    /// What to bring back when the same panels are shown again.
    fn keep(&mut self) -> Option<Kept> {
        if self.panels.is_empty() {
            return self.kept.take();
        }
        Some(Kept {
            panels: self.panels.picks(),
            citation: self.citation.take(),
            slots: self.slots.clone(),
        })
    }

    /// What was changed about the collected panels since the last call.
    pub fn take_change(&mut self) -> Option<Reordered> {
        self.changed.take()
    }

    fn viewport() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("paneltrail_clip")
    }

    pub fn show_window(
        &mut self,
        ctx: &egui::Context,
        settings: &mut ClipSettings,
        look: &mut CardSettings,
    ) {
        if !self.open {
            return;
        }
        self.look.clone_from(look);
        self.receive(ctx);
        let closed = ctx.show_viewport_immediate(
            Self::viewport(),
            egui::ViewportBuilder::default()
                .with_title(tr("Paneltrail — collected panels"))
                .with_inner_size([900.0, 760.0]),
            |ui, _| {
                self.ui(ui, settings);
                self.ask_to_replace(ui);
                let at_stake = if self.export.is_some() {
                    Some("The file is still being written. Stop it and close?")
                } else if self.touched {
                    Some("What you made of these panels is not saved. Close it?")
                } else {
                    None
                };
                self.leaving.check(ui, at_stake)
            },
        );
        look.clone_from(&self.look);
        if closed {
            // This also stops what is being written.
            *self = Self {
                kept: self.keep(),
                changed: self.changed.take(),
                go_to: self.go_to.take(),
                ..Self::default()
            };
        }
    }

    fn receive(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.loading = None;
            match result {
                Ok(cut) => {
                    let panels = cut.panels.into_iter().map(|cut| Panel::new(ctx, cut));
                    self.panels = Panels::new(panels.collect());
                    let kept = self.kept.take();
                    let kept = kept.filter(|kept| kept.panels == self.panels.picks());
                    self.slots =
                        kept.map_or_else(|| Slots::in_order(self.panels.len()), |kept| kept.slots);
                    self.message = cut.problem;
                }
                Err(message) => self.message = Some(message),
            }
        }
        match self.copying.as_ref().map(Receiver::try_recv) {
            None | Some(Err(mpsc::TryRecvError::Empty)) => {}
            Some(answer) => {
                self.copying = None;
                self.message = Some(match answer {
                    Ok(Some(picture)) => {
                        ctx.copy_image(picture);
                        "Copied.".into()
                    }
                    _ => "The picture could not be made.".into(),
                });
            }
        }
        if let Some(result) = self.export.as_ref().and_then(|e| e.result.try_recv().ok()) {
            self.export = None;
            self.message = Some(match result {
                Ok(Some((path, bytes))) => {
                    let size = bytes as f32 / 1_048_576.0;
                    let message = format!("Saved {} ({size:.1} MB)", path.display());
                    self.written = Some(path);
                    self.touched = false;
                    message
                }
                Ok(None) => "Stopped.".into(),
                Err(message) => format!("Could not save: {message}"),
            });
        }
    }

    /// Where the panels are from.
    pub(super) fn own_citation(&self) -> String {
        self.panels.citation()
    }

    /// The same in the reader's wording.
    fn caption(&self) -> String {
        let origin = Origin::of_citation(&self.own_citation());
        cards::wording(&origin, self.look.wording.as_deref())
    }

    pub(super) fn line_text(&self, settings: &ClipSettings) -> Option<String> {
        let text = self.citation.clone().unwrap_or_else(|| self.caption());
        let text = text.trim();
        (settings.citation && !text.is_empty()).then(|| text.to_owned())
    }

    fn film(&self, ctx: &egui::Context, settings: &ClipSettings, size: [u32; 2]) -> Film {
        let scale = scale_of(size, settings.shape);
        let line = self.line_text(settings).and_then(|text| {
            let letters = cards::LINE_SIZE * self.look.size * scale;
            cards::draw_line(ctx, &text, letters, size[0] as f32 * 0.8)
        });
        let line = line.map(|line| (line, self.look.spot));
        let panels = self.panels.iter().take(MOST_IN_CLIP);
        let panels: Vec<_> = panels.map(|p| p.image.clone()).collect();
        Film::new(&panels, size, settings, self.rtl, line)
    }

    fn ui(&mut self, ui: &mut egui::Ui, settings: &mut ClipSettings) {
        egui::Panel::top("clip_toolbar").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(tr("Make:"));
                let before = self.make;
                ui.selectable_value(&mut self.make, Make::Pictures, tr("Pictures"))
                    .on_hover_text(tr(
                        "All panels in one picture, on pages with frames, or each in its own",
                    ));
                ui.selectable_value(&mut self.make, Make::Clip, tr("Clip"))
                    .on_hover_text(tr("A video or GIF that shows one panel after the other"));
                if self.make != before && self.export.is_none() {
                    // That was about the other one.
                    self.message = None;
                    self.written = None;
                }
            });
            match self.make {
                Make::Pictures => self.draw_picture_choices(ui, &mut settings.pictures),
                Make::Clip => self.draw_choices(ui, settings),
            }
            self.draw_saving(ui, settings);
            ui.add_space(2.0);
        });
        egui::Panel::left("clip_panels")
            .resizable(false)
            .default_size(190.0)
            .show(ui, |ui| self.draw_panels(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::from_gray(40)))
            .show(ui, |ui| match self.make {
                _ if self.panels.is_empty() => self.draw_empty(ui),
                Make::Pictures => self.draw_sheet(ui, settings),
                Make::Clip => self.draw_preview(ui, settings),
            });
    }

    fn draw_choices(&mut self, ui: &mut egui::Ui, settings: &mut ClipSettings) {
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut settings.kind, Kind::Video, tr("Video"))
                .on_hover_text(tr("An MP4 without sound, in full size and with movement"));
            ui.selectable_value(&mut settings.kind, Kind::Gif, tr("GIF"))
                .on_hover_text(tr(
                    "Plays by itself everywhere. Smaller, and each panel stands still",
                ));
            ui.separator();
            for (shape, label, use_for) in Shape::ALL {
                let [w, h] = shape.size(settings.kind);
                ui.selectable_value(&mut settings.shape, shape, tr(label))
                    .on_hover_text(tr(format!("{w} × {h}. {use_for}")));
            }
            ui.separator();
            ui.add(
                egui::Slider::new(&mut settings.seconds, 1.0..=8.0)
                    .step_by(0.5)
                    .suffix(" s")
                    .text(tr("per panel")),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(settings.kind == Kind::Video, |ui| {
                ui.label(tr("Movement:"));
                let choices = [
                    (Movement::Still, "None", "The panels stand still"),
                    (
                        Movement::Zoom,
                        "Slow zoom",
                        "Comes a little closer, or goes back",
                    ),
                    (
                        Movement::Pan,
                        "Along the panel",
                        "Enlarges wide panels in a tall clip and moves along them",
                    ),
                ];
                for (movement, label, about) in choices {
                    ui.selectable_value(&mut settings.movement, movement, tr(label))
                        .on_hover_text(tr(about));
                }
            });
            ui.separator();
            ui.label(tr("Next panel:"));
            ui.selectable_value(&mut settings.change, Change::Slide, tr("Slides in"));
            ui.selectable_value(&mut settings.change, Change::Fade, tr("Fades in"));
            ui.selectable_value(&mut settings.change, Change::Cut, tr("At once"));
        });
    }

    fn draw_saving(&mut self, ui: &mut egui::Ui, settings: &mut ClipSettings) {
        ui.horizontal_wrapped(|ui| {
            // Pictures of their own are the bare panels.
            let has_line = self.make == Make::Clip
                || settings.pictures.arrangement != super::pictures::Arrangement::Files;
            ui.add_enabled(
                has_line,
                egui::Checkbox::new(&mut settings.citation, tr("Citation:")),
            )
            .on_hover_text(tr("Write the comic and the pages on it"));
            let mut text = self.citation.clone().unwrap_or_else(|| self.caption());
            let edit = egui::TextEdit::singleline(&mut text).desired_width(300.0);
            if ui
                .add_enabled(settings.citation && has_line, edit)
                .changed()
            {
                self.citation = Some(text);
                self.touched = true;
            }
            ui.add_enabled_ui(settings.citation && has_line, |ui| {
                if self.look.draw_place_menu(ui) {
                    self.preview = None;
                    self.sheet = None;
                }
            });
            ui.separator();
            if let Some(export) = &self.export {
                let share = export.progress.done.load(Ordering::Relaxed) as f32 / 1000.0;
                ui.add(
                    egui::ProgressBar::new(share)
                        .desired_width(160.0)
                        .show_percentage(),
                );
                if ui.button(tr("Stop")).clicked() {
                    export.progress.stop.store(true, Ordering::Relaxed);
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(200));
            } else {
                let ready = !self.panels.is_empty() && !self.too_many();
                if ui
                    .add_enabled(ready, egui::Button::new(tr("Save...")))
                    .clicked()
                {
                    match self.make {
                        Make::Pictures => self.save_pictures(ui.ctx(), settings),
                        Make::Clip => self.save(ui.ctx(), settings),
                    }
                }
                if self.make == Make::Pictures && ready {
                    self.draw_copy(ui, settings);
                }
                if let Some(path) = &self.written
                    && ui
                        .button(tr("Open"))
                        .on_hover_text(tr("With the app for such files"))
                        .clicked()
                    && let Err(message) = open_path(path)
                {
                    self.message = Some(message);
                }
                if let Some(path) = &self.written
                    && ui.button(tr("Show in folder")).clicked()
                    && let Err(message) = naming::show_in_folder(path)
                {
                    self.message = Some(message);
                }
            }
        });
        let count = self.panels.len();
        let plural = if count == 1 { "panel" } else { "panels" };
        let hint = match self.make {
            Make::Pictures => format!("{count} {plural}. Nothing is posted anywhere."),
            Make::Clip if self.too_many() => format!(
                "A clip holds at most {MOST_IN_CLIP} panels, and these are {count}. Take some \
                 out, or save them as pictures."
            ),
            Make::Clip => {
                let length = count as f32 * settings.seconds;
                format!("{count} {plural}, {length:.1} seconds. Nothing is posted anywhere.")
            }
        };
        let text = self.message.as_deref().unwrap_or(&hint);
        ui.label(cards::message_text(ui, text));
    }

    fn draw_panels(&mut self, ui: &mut egui::Ui) {
        enum Order {
            Swap(usize, usize),
            Remove(usize),
        }
        let mut order = None;
        let mut go_to = None;
        let count = self.panels.len();
        ui.add_space(6.0);
        let comics = self.panels.comics();
        if comics.len() > 1 {
            self.draw_comics(ui, &comics);
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (i, panel) in self.panels.iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tr(format!("{}. page {}", i + 1, panel.page + 1)));
                        let about = format!("Open the page it is from in {}", panel.comic.name);
                        if ui
                            .small_button(tr("Go to"))
                            .on_hover_text(tr(about))
                            .clicked()
                        {
                            go_to = Some(panel.spot());
                        }
                    });
                    if comics.len() > 1 {
                        let name = egui::RichText::new(&panel.comic.name).small().weak();
                        ui.add(egui::Label::new(name).truncate());
                    }
                    let size = panel.texture.size_vec2();
                    let size = size * (ui.available_width() / size.x).min(110.0 / size.y).min(1.0);
                    // It can be dragged into a frame of a page.
                    let picture = egui::Image::new((panel.texture.id(), size));
                    ui.add(picture.sense(egui::Sense::drag()))
                        .dnd_set_drag_payload(Dragged::Panel(i));
                    ui.horizontal(|ui| {
                        let up = egui::Button::new(tr("Up")).small();
                        if ui.add_enabled(i > 0, up).clicked() {
                            order = Some(Order::Swap(i, i - 1));
                        }
                        let down = egui::Button::new(tr("Down")).small();
                        if ui.add_enabled(i + 1 < count, down).clicked() {
                            order = Some(Order::Swap(i, i + 1));
                        }
                        if ui.small_button(tr("Remove")).clicked() {
                            order = Some(Order::Remove(i));
                        }
                    });
                    ui.add_space(8.0);
                });
            }
        });
        self.go_to = self.go_to.take().or(go_to);
        match order {
            Some(Order::Swap(a, b)) => self.panels.swap(a, b),
            Some(Order::Remove(i)) => {
                let removed = self.panels.iter().nth(i).map(|panel| panel.picked());
                let change = self.changed.get_or_insert_default();
                change.removed.extend(removed);
                self.panels.remove(i);
                self.slots.remove(i);
            }
            None => return,
        }
        self.changed.get_or_insert_default().order = self.panels.picks();
        self.touched = true;
        self.preview = None;
        self.sheet = None;
    }

    /// Chooses the comics whose panels are in the list, in the preview and in what is saved.
    fn draw_comics(&mut self, ui: &mut egui::Ui, comics: &[(Arc<Comic>, usize)]) {
        let used = |comic: &Arc<Comic>| self.panels.uses(comic);
        let mut hidden: Vec<_> = (comics.iter())
            .filter(|(comic, _)| !used(comic))
            .map(|(comic, _)| comic.clone())
            .collect();
        let before = hidden.clone();
        ui.horizontal(|ui| {
            ui.strong(tr("From these comics:"));
            let all = egui::Button::new(tr("All")).small();
            if ui.add_enabled(!hidden.is_empty(), all).clicked() {
                hidden.clear();
            }
        });
        let list = egui::ScrollArea::vertical().id_salt("clip_comics");
        list.max_height(130.0).show(ui, |ui| {
            for (i, (comic, count)) in comics.iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        let mut on = !hidden.contains(comic);
                        if ui.checkbox(&mut on, "").changed() {
                            hidden.retain(|other| other != comic);
                            if !on {
                                hidden.push(comic.clone());
                            }
                        }
                        let name = format!("({count}) {}", comic.name);
                        let name = egui::Label::new(name).truncate();
                        if ui
                            .add(name.sense(egui::Sense::click()))
                            .on_hover_text(tr(format!(
                                "{}\nClick to use only this comic",
                                comic.name
                            )))
                            .clicked()
                        {
                            let others = comics.iter().filter(|(other, _)| other != comic);
                            hidden = others.map(|(other, _)| other.clone()).collect();
                        }
                    });
                });
            }
        });
        ui.separator();
        if hidden != before {
            let moved = self.panels.hide(hidden);
            self.slots.follow(&moved, self.panels.len());
            self.preview = None;
            self.sheet = None;
            // The list and the preview above it are drawn again.
            ui.ctx().request_repaint();
        }
    }

    /// More panels than a clip can hold.
    fn too_many(&self) -> bool {
        self.make == Make::Clip && self.panels.len() > MOST_IN_CLIP
    }

    /// Says why there is nothing to see.
    fn draw_empty(&self, ui: &egui::Ui) {
        let text = match (&self.loading, &self.message) {
            (Some(_), _) => "Cutting out the panels...",
            (None, Some(message)) if !self.panels.all_hidden() => message,
            (None, _) if self.panels.all_hidden() => "No comic is ticked on the left.",
            (None, _) => "No panels left. Close this window and pick some.",
        };
        ui.painter().text(
            ui.available_rect_before_wrap().center(),
            egui::Align2::CENTER_CENTER,
            text,
            egui::FontId::proportional(15.0),
            egui::Color32::from_gray(200),
        );
    }

    fn draw_preview(&mut self, ui: &mut egui::Ui, settings: &ClipSettings) {
        let area = ui.available_rect_before_wrap().shrink(16.0);
        let ctx = ui.ctx().clone();
        let [w, h] = settings.shape.size(Kind::Video).map(|v| v as f32);
        let points = (area.width() / w).min(area.height() / h).max(0.01);
        let frame = egui::Rect::from_center_size(area.center(), egui::vec2(w, h) * points);

        let line = self.line_text(settings);
        let current = (self.preview.as_ref())
            .is_some_and(|preview| preview.settings == *settings && preview.line == line);
        if !current {
            let shrink = PREVIEW / w.max(h);
            let size = [w, h].map(|v| (v * shrink).round() as u32);
            let film = self.film(&ctx, settings, size);
            self.time %= film.seconds();
            let picture = to_color_image(&film.frame(self.time));
            let texture = ctx.load_texture("clip", picture, egui::TextureOptions::LINEAR);
            self.preview = Some(Preview {
                settings: settings.clone(),
                line,
                film,
                texture,
                time: self.time,
            });
        }
        let response = ui.interact(
            frame,
            ui.scope_id().with("clip_preview"),
            egui::Sense::click(),
        );
        if response.clicked() {
            self.paused = !self.paused;
        }
        response.on_hover_text(tr(if self.paused {
            "Click to play"
        } else {
            "Click to stop"
        }));
        let Some(preview) = &mut self.preview else {
            return;
        };
        // Writing the file needs the processor more.
        if !self.paused && self.export.is_none() {
            let now = ui.input(|i| i.time);
            let passed = self
                .ticked
                .map_or(0.0, |then| (now - then) as f32)
                .clamp(0.0, 0.1);
            self.ticked = Some(now);
            self.time = (self.time + passed) % preview.film.seconds();
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        } else {
            self.ticked = None;
        }
        if preview.time != self.time {
            preview.time = self.time;
            let picture = to_color_image(&preview.film.frame(self.time));
            preview.texture.set(picture, egui::TextureOptions::LINEAR);
        }
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let painter = ui.painter();
        painter.image(preview.texture.id(), frame, uv, egui::Color32::WHITE);
        // How far it is.
        let mut bar = frame;
        bar.min.y = bar.max.y - 3.0;
        bar.set_width(frame.width() * self.time / preview.film.seconds());
        painter.rect_filled(bar, 0.0, egui::Color32::from_rgb(255, 170, 40));
    }

    fn save(&mut self, ctx: &egui::Context, settings: &ClipSettings) {
        let (about, ending) = match settings.kind {
            Kind::Video => ("MP4 video", "mp4"),
            Kind::Gif => ("Animated GIF", "gif"),
        };
        let label = Shape::ALL.iter().find(|(s, ..)| *s == settings.shape);
        let shape = label.map_or("", |(_, label, _)| label).replace(':', "x");
        let name = cards::plain_name(&format!("{} clip {shape}", self.own_citation()));
        let Some(path) = naming::ask(&name, ending, &[(about, &[ending])]) else {
            return;
        };
        let path = match cards::with_ending(path, &[ending]) {
            Ok(path) => path,
            Err(message) => {
                self.message = Some(message);
                return;
            }
        };
        // Its text needs the fonts of the window.
        let size = settings.shape.size(settings.kind);
        let film = self.film(ctx, settings, size);
        self.export_with(ctx, move |progress| write_file(&film, &path, progress));
    }

    /// Writes files in the background.
    pub(super) fn export_with(
        &mut self,
        ctx: &egui::Context,
        write: impl FnOnce(&Progress) -> super::Written + Send + 'static,
    ) {
        self.message = None;
        self.written = None;
        let progress = Arc::new(Progress::default());
        let (tx, result) = mpsc::channel();
        let (theirs, repaint) = (progress.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(write(&theirs));
            repaint.request_repaint();
        });
        self.export = Some(Export { progress, result });
    }
}
