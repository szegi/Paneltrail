//! The part of the window for collected panels that saves them as still pictures.

use super::pages::{PAGE_HEIGHT, Slots, Template};
use super::pictures::{
    Arrangement, Fit, Named, Paper, PictureSettings, Sheet, is_jpeg, write_files,
};
use super::studio::Studio;
use super::{ClipSettings, Progress, write_file};
use crate::cards;
use crate::cutouts::to_color_image;

/// The pictures as they will be saved, only smaller.
pub(super) struct SheetPreview {
    settings: PictureSettings,
    line: Option<String>,
    slots: Slots,
    textures: Vec<egui::TextureHandle>,
}

/// What is being dragged into a frame.
#[derive(Clone, Copy)]
pub(super) enum Dragged {
    /// From the list of panels.
    Panel(usize),
    /// From another frame, counted over all pages.
    Frame(usize),
}

const ACCENT: egui::Color32 = egui::Color32::from_rgb(255, 170, 40);

impl Studio {
    pub(super) fn draw_picture_choices(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut PictureSettings,
    ) {
        ui.horizontal_wrapped(|ui| {
            for (arrangement, label, about) in Arrangement::ALL {
                ui.selectable_value(&mut settings.arrangement, arrangement, label)
                    .on_hover_text(about);
            }
            ui.separator();
            ui.add_enabled_ui(settings.arrangement != Arrangement::Files, |ui| {
                ui.label("Background:");
                ui.selectable_value(&mut settings.paper, Paper::White, "White");
                ui.selectable_value(&mut settings.paper, Paper::Black, "Black");
            });
        });
        if settings.arrangement == Arrangement::Page {
            self.draw_page_choices(ui, settings);
        }
    }

    fn draw_page_choices(&mut self, ui: &mut egui::Ui, settings: &mut PictureSettings) {
        ui.horizontal_wrapped(|ui| {
            for template in Template::ALL {
                let chosen = settings.template == template;
                if template_button(ui, template, self.rtl, chosen).clicked() && !chosen {
                    settings.template = template;
                    self.slots.close_up();
                }
            }
            ui.separator();
            ui.selectable_value(&mut settings.fit, Fit::Whole, "Whole panels")
                .on_hover_text(
                    "Each panel is as large as its frame allows, and all of it is there",
                );
            ui.selectable_value(&mut settings.fit, Fit::Fill, "Fill the frames")
                .on_hover_text(
                    "Each panel fills its frame, and what sticks out is cut off. Nothing is \
                     stretched.",
                );
            ui.checkbox(&mut settings.outlines, "Draw the frames");
            if ui
                .button("Put in order")
                .on_hover_text("Fill the frames in the order of the list again")
                .clicked()
            {
                self.slots = Slots::in_order(self.panels.len());
            }
        });
        ui.label("Drag a panel into a frame, from the list or from another frame.");
    }

    /// The citation as it is written on a sheet; separate files are the bare panels.
    fn sheet_line(&self, settings: &ClipSettings) -> Option<String> {
        let sheet = settings.pictures.arrangement != Arrangement::Files;
        self.line_text(settings).filter(|_| sheet)
    }

    /// The pictures to save: several only where the panels need more than one page.
    fn sheets(&self, ctx: &egui::Context, settings: &ClipSettings, preview: bool) -> Vec<Sheet> {
        let panels: Vec<_> = self.panels.iter().map(|p| p.image.clone()).collect();
        let text = self.sheet_line(settings);
        let write = |size: f32, widest: f32| {
            let text = text.as_deref()?;
            cards::draw_line(ctx, text, size, widest)
        };
        let pictures = &settings.pictures;
        match pictures.arrangement {
            Arrangement::Page => {
                Sheet::pages(&panels, &self.slots, pictures, self.rtl, preview, &write)
            }
            _ => vec![Sheet::all(&panels, pictures, self.rtl, preview, &write)],
        }
    }

    pub(super) fn draw_sheet(&mut self, ui: &mut egui::Ui, settings: &ClipSettings) {
        let line = self.sheet_line(settings);
        let current = (self.sheet.as_ref()).is_some_and(|sheet| {
            sheet.settings == settings.pictures && sheet.line == line && sheet.slots == self.slots
        });
        if !current {
            let sheets = self.sheets(ui.ctx(), settings, true);
            let textures = sheets.iter().filter_map(|sheet| {
                let picture = to_color_image(&sheet.draw(&Progress::default())?);
                let options = egui::TextureOptions::LINEAR;
                Some(ui.ctx().load_texture("panel_sheet", picture, options))
            });
            self.sheet = Some(SheetPreview {
                settings: settings.pictures.clone(),
                line,
                slots: self.slots.clone(),
                textures: textures.collect(),
            });
        }
        let Some(sheet) = &self.sheet else { return };
        let textures: Vec<_> = (sheet.textures.iter())
            .map(|texture| (texture.id(), texture.size_vec2()))
            .collect();
        let arrangement = settings.pictures.arrangement;
        let mut dropped = None;
        egui::ScrollArea::both()
            .id_salt(("panel_sheet", arrangement as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(12.0);
                let room = (ui.available_width() - 32.0).clamp(1.0, Sheet::PREVIEW);
                for (page, (texture, size)) in textures.into_iter().enumerate() {
                    // A strip is looked at from side to side.
                    let size = match arrangement {
                        Arrangement::Strip => size,
                        _ => size * (room / size.x).min(1.0),
                    };
                    let image = egui::Image::new((texture, size));
                    let place = ui.vertical_centered(|ui| ui.add(image).rect).inner;
                    if arrangement == Arrangement::Page {
                        let count = settings.pictures.template.count();
                        let drop = self.draw_frames(ui, place, &settings.pictures, page * count);
                        dropped = dropped.or(drop);
                    }
                    ui.add_space(12.0);
                }
            });
        if dropped.is_some() {
            // The preview is made again in the next frame.
            ui.ctx().request_repaint();
        }
        match dropped {
            Some((Dragged::Panel(panel), slot)) => self.slots.put(panel, slot),
            Some((Dragged::Frame(from), slot)) => self.slots.swap(from, slot),
            None => {}
        }
    }

    /// Lets panels be dragged between the frames of a page, the first of which is `first`. Gives
    /// what was dropped, and into which frame.
    fn draw_frames(
        &self,
        ui: &egui::Ui,
        page: egui::Rect,
        settings: &PictureSettings,
        first: usize,
    ) -> Option<(Dragged, usize)> {
        let mut dropped = None;
        for (i, [x, y, w, h]) in settings.page_frames(self.rtl).into_iter().enumerate() {
            let slot = first + i;
            let corner = page.min + egui::vec2(x, y) * page.width();
            let frame = egui::Rect::from_min_size(corner, egui::vec2(w, h) * page.width());
            let filled = self.slots.get(slot).is_some();
            let sense = if filled {
                egui::Sense::drag()
            } else {
                egui::Sense::hover()
            };
            let response = ui.interact(frame, ui.scope_id().with(("panel_frame", slot)), sense);
            if filled {
                response.dnd_set_drag_payload(Dragged::Frame(slot));
                if response.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
            if !settings.outlines {
                // Only here, to show where a panel can go. The saved picture is without them.
                let gray = egui::Stroke::new(1.0, egui::Color32::from_gray(150));
                let inside = egui::StrokeKind::Inside;
                ui.painter().rect_stroke(frame, 0.0, gray, inside);
            }
            if response.dnd_hover_payload::<Dragged>().is_some() {
                let stroke = egui::Stroke::new(3.0, ACCENT);
                let inside = egui::StrokeKind::Inside;
                ui.painter().rect_stroke(frame, 0.0, stroke, inside);
            }
            if let Some(dragged) = response.dnd_release_payload::<Dragged>() {
                dropped = Some((*dragged, slot));
            }
        }
        dropped
    }

    /// The button that puts the picture on the clipboard, while there is only one.
    pub(super) fn draw_copy(&mut self, ui: &mut egui::Ui, settings: &ClipSettings) {
        let one = match settings.pictures.arrangement {
            Arrangement::Files => false,
            Arrangement::Page => self.slots.pages(settings.pictures.template.count()) == 1,
            _ => true,
        };
        let button = ui.add_enabled(one && self.copying.is_none(), egui::Button::new("Copy"));
        if !button
            .on_hover_text("Put the picture on the clipboard")
            .on_disabled_hover_text("Only one picture at a time can be copied")
            .clicked()
        {
            return;
        }
        let Some(sheet) = self.sheets(ui.ctx(), settings, false).pop() else {
            return;
        };
        self.message = Some("Copying...".into());
        let repaint = ui.ctx().clone();
        let make = move || Some(to_color_image(&sheet.draw(&Progress::default())?));
        let copying = crate::patient::ask(make, move || repaint.request_repaint());
        self.copying = Some(copying);
    }

    /// Asks where to, and saves the panels there in the background.
    pub(super) fn save_pictures(&mut self, ctx: &egui::Context, settings: &ClipSettings) {
        if settings.pictures.arrangement == Arrangement::Files {
            let first = self.panels.iter().next().map(|panel| &panel.comic);
            let several = self.panels.iter().any(|panel| Some(&panel.comic) != first);
            let panel = |(i, panel): (usize, &super::panels::Panel)| -> Named {
                let image = panel.image.clone();
                let source = if several {
                    let name: String = panel.comic.name.chars().take(60).collect();
                    format!("{} ", cards::plain_name(&name))
                } else {
                    String::new()
                };
                (
                    format!("{:02} {source}p{}", i + 1, panel.page + 1),
                    Box::new(move |_| Some((*image).clone())),
                )
            };
            let pictures = self.panels.iter().enumerate().map(panel).collect();
            self.save_folder(ctx, pictures);
            return;
        }
        let mut sheets = self.sheets(ctx, settings, false);
        if sheets.len() > 1 {
            let page = |(i, sheet): (usize, Sheet)| -> Named {
                let name = format!("page {:02}", i + 1);
                (name, Box::new(move |progress| sheet.draw(progress)))
            };
            self.save_folder(ctx, sheets.into_iter().enumerate().map(page).collect());
        } else if let Some(sheet) = sheets.pop() {
            self.save_sheet(ctx, sheet);
        }
    }

    fn save_folder(&mut self, ctx: &egui::Context, pictures: Vec<Named>) {
        let name = cards::plain_name(&self.own_citation());
        let dialog = rfd::FileDialog::new().set_title("Where to make a folder for the pictures");
        if let Some(parent) = dialog.pick_folder() {
            self.export_with(ctx, move |progress| {
                write_files(&pictures, &parent, &name, progress)
            });
        }
    }

    fn save_sheet(&mut self, ctx: &egui::Context, sheet: Sheet) {
        let name = cards::plain_name(&self.own_citation());
        let Some(mut path) = rfd::FileDialog::new()
            .add_filter("PNG picture", &["png"])
            .add_filter("JPEG picture", &["jpg", "jpeg"])
            .set_file_name(format!("{name}.png"))
            .save_file()
        else {
            return;
        };
        let is_png = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
        if !is_png && !is_jpeg(&path) {
            path.as_mut_os_string().push(".png");
            // The dialog asked only about the name without the ending.
            if path.exists() {
                self.message = Some(format!("{} is already there.", path.display()));
                return;
            }
        }
        self.export_with(ctx, move |progress| write_file(&sheet, &path, progress));
    }
}

/// A small drawing of a page with its frames.
fn template_button(
    ui: &mut egui::Ui,
    template: Template,
    rtl: bool,
    chosen: bool,
) -> egui::Response {
    const WIDE: f32 = 26.0;
    let size = egui::vec2(WIDE, WIDE * PAGE_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let name = format!("Page with {} frames", template.count());
    response.widget_info(|| {
        let button = egui::Role::Button;
        egui::WidgetInfo::selected(button, true, chosen, &name)
    });
    let visuals = ui.style().interact_selectable(&response, chosen);
    let painter = ui.painter();
    painter.rect_filled(rect, 2.0, visuals.bg_fill);
    for [x, y, w, h] in template.frames(rtl, 0.1) {
        let corner = rect.min + egui::vec2(x, y) * WIDE;
        let frame = egui::Rect::from_min_size(corner, egui::vec2(w, h) * WIDE);
        painter.rect_filled(frame, 0.0, visuals.text_color());
    }
    response.on_hover_text(name)
}
