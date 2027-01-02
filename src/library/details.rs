//! The window that tells about one comic: its file, what is written in it, and how far it was
//! read.

use super::{Library, progress};
use crate::archive::{ComicArchive, ComicInfo};
use crate::history::History;
use crate::lang::tr;
use crate::own_details::{self, OwnDetails};
use crate::patient;
use egui::{Key, Modifiers};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::SystemTime;

/// What only the file itself tells.
struct Inside {
    size: u64,
    changed: Option<SystemTime>,
    pages: usize,
    info: Option<ComicInfo>,
}

pub(super) struct Details {
    path: PathBuf,
    id: String,
    /// Read in the background: the file may be large or on a slow drive.
    answer: Receiver<Result<Inside, String>>,
    inside: Option<Result<Inside, String>>,
    own: OwnDetails,
    /// What was kept last.
    kept: OwnDetails,
}

fn look_inside(path: &Path) -> Result<Inside, String> {
    let file = std::fs::metadata(path).map_err(|e| format!("Cannot read the file: {e}"))?;
    let archive = ComicArchive::open(path)?;
    Ok(Inside {
        size: file.len(),
        changed: file.modified().ok(),
        pages: archive.page_count(),
        info: archive.comic_info().cloned(),
    })
}

impl Details {
    pub(super) fn of(ctx: &egui::Context, id: String, path: PathBuf) -> Self {
        let (file, ctx) = (path.clone(), ctx.clone());
        let question = move || crate::loader::guarded(|| look_inside(&file));
        Self {
            answer: patient::ask(question, move || ctx.request_repaint()),
            own: own_details::of(&id),
            kept: own_details::of(&id),
            path,
            id,
            inside: None,
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui, history: &History) {
        if self.inside.is_none() {
            self.inside = match self.answer.try_recv() {
                Ok(inside) => Some(inside),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("Cannot read the file".into())),
            };
        }
        let inside = self.inside.as_ref();
        let info = match inside {
            Some(Ok(inside)) => inside.info.as_ref(),
            _ => None,
        };
        let mut rows: Vec<(&str, String)> = Vec::new();
        let mut add = |name, value: Option<String>| {
            rows.extend(value.map(|value| (name, value)));
        };
        add("Series name", info.and_then(|i| i.series.clone()));
        add("Number", info.and_then(|i| i.number.clone()));
        add("Title", info.and_then(|i| i.title.clone()));
        add("Volume", info.and_then(|i| i.volume.clone()));
        add("Year", info.and_then(|i| i.year.clone()));
        add("Writer", info.and_then(|i| i.writer.clone()));
        add("Artist", info.and_then(|i| i.penciller.clone()));
        add("Publisher", info.and_then(|i| i.publisher.clone()));
        add("Genre", info.and_then(|i| i.genre.clone()));
        if let Some(Ok(inside)) = inside {
            add("Pages", Some(inside.pages.to_string()));
        }
        add("Read", Some(self.read_in(history)));
        if let Some(info) = info {
            let chapters = info.bookmarks.len();
            add("Chapters", (chapters > 0).then(|| chapters.to_string()));
            let manga = info.right_to_left.then(|| "right to left".to_owned());
            add("Direction", manga);
        }
        if let Some(Ok(inside)) = inside {
            add("Size", Some(format!("{:.1} MB", inside.size as f64 / 1e6)));
            let day = |time: SystemTime| {
                let time: chrono::DateTime<chrono::Local> = time.into();
                time.format("%Y-%m-%d").to_string()
            };
            add("Changed", inside.changed.map(day));
        }
        let folder = self.path.parent().map(|f| f.display().to_string());
        add("Folder", folder);
        egui::Grid::new("comic_details")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                for (name, value) in rows {
                    ui.weak(tr(name));
                    ui.add(egui::Label::new(tr(value)).wrap());
                    ui.end_row();
                }
            });
        if let Some(summary) = info.and_then(|i| i.summary.as_deref()) {
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(200.0)
                .show(ui, |ui| ui.add(egui::Label::new(tr(summary)).wrap()));
        }
        draw_own(ui, &mut self.own);
        match inside {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Reading the file..."));
                });
            }
            Some(Err(message)) => {
                ui.colored_label(ui.visuals().error_fg_color, tr(message));
            }
            Some(Ok(_)) => {}
        }
    }

    fn read_in(&self, history: &History) -> String {
        let entry = history.listed().find(|(_, e)| e.id == self.id);
        let Some((_, entry)) = entry else {
            return "not yet".into();
        };
        match progress(entry.page, entry.reached, entry.total_pages) {
            None => "not yet".into(),
            Some(read) if read >= 1.0 => "to the end".into(),
            Some(_) => format!("page {} of {}", entry.page + 1, entry.total_pages),
        }
    }
}

/// The fields for what the reader writes about the comic.
fn draw_own(ui: &mut egui::Ui, own: &mut OwnDetails) {
    ui.separator();
    crate::theme::strong(ui, tr("Your own details for captions"));
    ui.label(tr(
        "For cards, pins, clips and cut-outs of this comic. An empty field is left out; the file \
         itself stays as it is.",
    ));
    egui::Grid::new("own_details")
        .num_columns(2)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            let mut row = |name: &str, text: &mut String| {
                let label = ui.label(tr(name));
                let field = egui::TextEdit::singleline(text).desired_width(260.0);
                ui.add(field).labelled_by(label.id);
                ui.end_row();
            };
            row("Title", &mut own.title);
            row("Number", &mut own.number);
            row("Publisher", &mut own.publisher);
            row("Year", &mut own.year);
        });
    if let Some(name) = own.name("...") {
        ui.weak(tr(format!("In captions: {name}")));
    }
}

impl Library {
    /// Whether the reader's own details of a comic changed since this was asked last.
    pub fn take_details_changed(&mut self) -> bool {
        std::mem::take(&mut self.details_changed)
    }

    pub fn keep_details(&mut self) {
        if let Some(details) = &mut self.details
            && details.own != details.kept
        {
            own_details::keep(&details.id, details.own.clone());
            details.kept = details.own.clone();
            self.details_changed = true;
        }
    }

    /// Opens the window about a comic, also over the reader.
    pub fn tell_about(&mut self, ctx: &egui::Context, id: String, path: PathBuf) {
        self.keep_details();
        self.details = Some(Details::of(ctx, id, path));
        ctx.request_repaint();
    }

    /// Says whether the window about a comic was open.
    pub fn close_details(&mut self) -> bool {
        self.keep_details();
        self.details.take().is_some()
    }

    /// The window about a comic, while it is open. Esc closes it before anything else.
    pub fn draw_details(&mut self, ui: &egui::Ui, active: bool, history: &History) {
        let Some(details) = &mut self.details else {
            return;
        };
        let mut open = true;
        let mut crossed = false;
        let name = details.path.file_stem().unwrap_or_default();
        egui::Window::new(name.to_string_lossy())
            .id(egui::Id::unique("comic_details_window"))
            .open(&mut open)
            .collapsible(false)
            .default_width(460.0)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ui.max_rect().center())
            .constrain_to(crate::theme::room(ui.ctx()))
            .show(ui.ctx(), |ui| {
                crossed = crate::theme::wide_cross(ui);
                details.draw(ui, history);
            });
        let escape = |i: &mut egui::InputState| i.consume_key(Modifiers::NONE, Key::Escape);
        if !open || crossed || (active && ui.input_mut(escape)) {
            self.keep_details();
            self.details = None;
        } else if ui.ctx().memory(|m| m.focused().is_none()) {
            // Not at every letter.
            self.keep_details();
        }
    }
}
