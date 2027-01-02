//! The sheet of covers: covers, folders and stacks, leafing through a comic, and the notes on hover.

use super::covers::Job;
use super::{
    ACCENT, COVER_PIXELS, Comic, FOLDER, Folder, GAP, Item, LEAF_AFTER, LEAF_SECONDS, Library,
    LibrarySettings, MOST_LEAVES, MOST_TEXTURES, Outcome, Sheet, Stack, shown_name,
};
use crate::lang::tr;
use crate::theme;
use egui::{Align2, Color32, FontId, Rect, Stroke, StrokeKind, Vec2, pos2, vec2};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

impl Library {
    /// Draws a cover as large as fits at the bottom of `place`. Returns where it is.
    pub(super) fn draw_cover(
        &mut self,
        painter: &egui::Painter,
        id: &str,
        path: &Path,
        place: Rect,
    ) -> Rect {
        if let Some((texture, used)) = self.textures.get_mut(id) {
            *used = self.frame;
            let size = texture.size_vec2();
            let scale = (place.size() / size).min_elem();
            let rect = Align2::CENTER_BOTTOM.align_size_within_rect(size * scale, place);
            let uv = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
            painter.image(texture.id(), rect, uv, Color32::WHITE);
            return rect;
        }
        let colors = theme::of(&painter.ctx().global_style().visuals);
        painter.rect_filled(place, 0.0, colors.button);
        if let Some(error) = self.failed.get(id) {
            let empty = error.contains(crate::archive::EMPTY_FILE);
            let text = if empty {
                "Empty file"
            } else {
                "Cannot be read"
            };
            let font = FontId::proportional(12.0);
            let text = painter.layout(tr(text), font, colors.text, f32::INFINITY);
            if text.size().x <= place.width() {
                let corner = place.center() - text.size() / 2.0;
                painter.galley(corner, text, colors.text);
            }
        } else {
            self.wanted.push(Job {
                id: id.to_owned(),
                path: path.to_owned(),
                show: true,
            });
        }
        place
    }

    pub(super) fn draw_cover_of(
        &mut self,
        painter: &egui::Painter,
        index: usize,
        place: Rect,
    ) -> Rect {
        let comic = &self.comics[index];
        let (id, path) = (comic.id.clone(), comic.path.clone());
        self.draw_cover(painter, &id, &path, place)
    }

    /// Draws a folder with the first covers in it.
    fn draw_folder(&mut self, painter: &egui::Painter, folder: &Folder, place: Rect) {
        let edge = (place.height() * 0.03).clamp(3.0, 10.0);
        let tab = vec2(place.width() * 0.45, edge * 3.0);
        painter.rect_filled(Rect::from_min_size(place.min, tab), edge, FOLDER);
        let body = place.with_min_y(place.top() + edge * 1.5);
        painter.rect_filled(body, edge, FOLDER);
        let inside = body.shrink(edge);
        let half = (inside.size() - Vec2::splat(edge)) / 2.0;
        let readable = |i: &&usize| !self.failed.contains_key(&self.comics[**i].id);
        let first: Vec<usize> = folder
            .comics
            .iter()
            .filter(readable)
            .take(4)
            .copied()
            .collect();
        for (i, index) in first.into_iter().enumerate() {
            let step = vec2((i % 2) as f32, (i / 2) as f32) * (half + Vec2::splat(edge));
            let place = Rect::from_min_size(inside.min + step, half);
            self.draw_cover_of(painter, index, place);
        }
        let font = FontId::proportional(13.0);
        let count = folder.comics.len().to_string();
        let count = painter.layout_no_wrap(count, font, Color32::WHITE);
        let size = count.size() + vec2(12.0, 4.0);
        let badge = Align2::RIGHT_BOTTOM.align_size_within_rect(size, inside);
        painter.rect_filled(badge, 4.0, Color32::from_black_alpha(210));
        painter.galley(badge.center() - count.size() / 2.0, count, Color32::WHITE);
    }

    /// Draws the first cover of a series with others behind it. Returns where that is.
    fn draw_stack(&mut self, painter: &egui::Painter, stack: &Stack, place: Rect) -> Rect {
        let step = (place.height() * 0.022).clamp(2.5, 7.0);
        let behind = stack.comics.len().min(3) - 1;
        let room = step * 2.0;
        let front = Rect::from_min_max(
            pos2(place.left(), place.top() + room),
            pos2(place.right() - room, place.bottom()),
        );
        let readable = |i: &&usize| !self.failed.contains_key(&self.comics[**i].id);
        let first = stack.comics.iter().find(readable).or(stack.comics.first());
        let Some(&first) = first else { return place };
        // Where the cover will be, for those behind it.
        let cover = self.textures.get(&self.comics[first].id);
        let shape = cover.map_or(front, |(texture, _)| {
            let size = texture.size_vec2();
            let scale = (front.size() / size).min_elem();
            Align2::CENTER_BOTTOM.align_size_within_rect(size * scale, front)
        });
        for i in (1..=behind).rev() {
            let card = shape.translate(vec2(step, -step) * i as f32);
            painter.rect_filled(
                card,
                0.0,
                Color32::from_gray(if i == 1 { 205 } else { 165 }),
            );
            let edge = Stroke::new(1.0, Color32::from_gray(40));
            painter.rect_stroke(card, 0.0, edge, StrokeKind::Inside);
        }
        let rect = self.draw_cover_of(painter, first, front);
        let font = FontId::proportional(13.0);
        let count = match stack.finished {
            0 => stack.comics.len().to_string(),
            read => format!("{read} / {}", stack.comics.len()),
        };
        let count = painter.layout_no_wrap(count, font, Color32::WHITE);
        let size = count.size() + vec2(12.0, 4.0);
        let badge = Align2::RIGHT_TOP.align_size_within_rect(size, rect.shrink(4.0));
        painter.rect_filled(badge, 4.0, Color32::from_black_alpha(210));
        painter.galley(badge.center() - count.size() / 2.0, count, Color32::WHITE);
        rect
    }

    /// Shows pages from inside a comic while the pointer moves across its cover at `place`.
    /// Its left end stands for the cover. Says whether a page is shown.
    fn leaf_through(
        &mut self,
        painter: &egui::Painter,
        index: usize,
        place: Rect,
        pointer: egui::Pos2,
    ) -> bool {
        let ctx = painter.ctx();
        let (id, path) = {
            let comic = &self.comics[index];
            (comic.id.clone(), comic.path.clone())
        };
        if !self.may_leaf || self.failed.contains_key(&id) {
            return false;
        }
        let now = ctx.input(|i| i.time);
        let since = match &mut self.leafing {
            Some((at, since, here)) if *at == id => {
                *here = true;
                *since
            }
            _ => {
                self.leafing = Some((id.clone(), now, true));
                now
            }
        };
        if let Some(at) = self.leaves.iter().position(|(known, _)| *known == id) {
            if at + 1 != self.leaves.len()
                && let Some(known) = self.leaves.remove(at)
            {
                self.leaves.push_back(known);
            }
        } else if self.covers_due {
            // The disk has enough to do: the next cover that is there asks for a new frame.
            return false;
        } else if now - since >= LEAF_AFTER {
            let leaves = crate::thumbs::Leaves::spawn(ctx, path, COVER_PIXELS);
            self.leaves.push_back((id.clone(), leaves));
            if self.leaves.len() > MOST_LEAVES {
                self.leaves.pop_front();
            }
        } else {
            let rest = std::time::Duration::from_secs_f64(LEAF_AFTER - (now - since));
            ctx.request_repaint_after(rest);
            return false;
        }
        let Some((_, leaves)) = self.leaves.back_mut() else {
            return false;
        };
        leaves.take(ctx);
        if leaves.pages.is_empty() {
            return false;
        }
        let parts = leaves.pages.len() + 1;
        let part = leaf_at(pointer.x, place, parts);
        let uv = Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0));
        let ground = theme::of(&ctx.global_style().visuals).ground;
        for (i, (page, texture)) in leaves.pages.iter().enumerate() {
            let key = egui::Id::unique(("leaf", &id, page));
            let shown = ctx.animate_bool_with_time(key, part == i + 1, LEAF_SECONDS);
            if shown <= 0.0 {
                continue;
            }
            let size = texture.size_vec2();
            let scale = (place.size() / size).min_elem();
            let rect = Rect::from_center_size(place.center(), size * scale);
            painter.rect_filled(place, 0.0, ground.gamma_multiply(shown));
            painter.image(texture.id(), rect, uv, Color32::WHITE.gamma_multiply(shown));
        }
        // One short line for the cover and for each page.
        let width = place.width() / parts as f32;
        for i in 0..parts {
            let left = place.left() + i as f32 * width;
            let line = Rect::from_min_size(pos2(left, place.top()), vec2(width, 4.0));
            let color = if i == part {
                ACCENT
            } else {
                Color32::from_black_alpha(150)
            };
            painter.rect_filled(line.shrink2(vec2(1.0, 0.0)), 0.0, color);
        }
        if part > 0 {
            let (page, _) = &leaves.pages[part - 1];
            let font = FontId::proportional(12.0);
            let text = painter.layout_no_wrap(
                crate::lang::tr(format!("Page {}", page + 1)),
                font,
                Color32::WHITE,
            );
            let size = text.size() + vec2(10.0, 4.0);
            let badge = Align2::RIGHT_TOP.align_size_within_rect(size, place.shrink(6.0));
            painter.rect_filled(badge, 4.0, Color32::from_black_alpha(190));
            painter.galley(badge.center() - text.size() / 2.0, text, Color32::WHITE);
        }
        part > 0
    }

    pub(super) fn draw_covers(
        &mut self,
        ui: &mut egui::Ui,
        settings: &LibrarySettings,
        (viewport, sheet): (Rect, &Sheet),
        items: &[Item],
        active: bool,
        outcome: &mut Outcome,
    ) {
        let invites = self.invites(items, settings);
        ui.set_height(sheet.height(items.len() + usize::from(invites)));
        let origin = ui.max_rect().min.to_vec2();
        let painter = ui.painter().clone();
        let rows = |y: f32| (y / sheet.cell.y).max(0.0) as usize;
        let first = rows(viewport.top()) * sheet.columns;
        let last = ((rows(viewport.bottom()) + 1) * sheet.columns).min(items.len());
        let colors = theme::of(ui.visuals());
        for (at, item) in items.iter().enumerate().take(last).skip(first) {
            let place = sheet.place(at).translate(origin);
            let (rect, progress, title, id) = match item {
                Item::Folder(folder) => {
                    self.draw_folder(&painter, folder, place);
                    let read = folder.finished as f32 / folder.comics.len().max(1) as f32;
                    let read = (folder.finished > 0).then_some(read);
                    (place, read, &folder.name, egui::Id::unique(&folder.path))
                }
                Item::Stack(stack) => {
                    let rect = self.draw_stack(&painter, stack, place);
                    let read = (stack.read > 0.0).then_some(stack.read);
                    let id = egui::Id::unique(("stack", &stack.key));
                    (rect, read, &stack.name, id)
                }
                Item::Comic {
                    index,
                    progress,
                    path,
                } => {
                    let rect = self.draw_cover_of(&painter, *index, place);
                    let title = &self.comics[*index].title;
                    (rect, *progress, title, egui::Id::unique(path))
                }
            };
            if let Some(progress) = progress {
                draw_progress(&painter, rect, progress);
            }
            let captions = sheet.cell.y > sheet.cover.y + GAP;
            // Small covers speak for themselves, folders do not.
            let group = !matches!(item, Item::Comic { .. });
            if captions || group {
                let title = if group {
                    title.clone()
                } else {
                    shown_name(title)
                };
                let bottom = draw_caption(&painter, place, &title, captions, group);
                if captions {
                    let state = self.state_of(item);
                    draw_state(&painter, pos2(place.left(), bottom + 2.0), &state);
                }
            }
            let response = ui.interact(
                place,
                ui.scope_id().with(("item", id)),
                egui::Sense::click(),
            );
            if at == self.selected {
                let stroke = Stroke::new(3.0, colors.accent);
                painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Outside);
            }
            let hovered = response.hovered() && active;
            let mut leafed = false;
            if hovered {
                if let (Item::Comic { index, .. }, Some(pointer)) = (item, response.hover_pos()) {
                    leafed = self.leaf_through(&painter, *index, place, pointer);
                }
                let stroke = Stroke::new(2.0, colors.text);
                painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Outside);
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            self.answer(response, item, (settings, active, !leafed), outcome);
        }
        if invites && active {
            let place = sheet.place(items.len()).translate(origin);
            outcome.add_folders |= draw_invitation(ui, place) && !self.menu_open;
        }
        self.bring_selected_into_view(ui, sheet, origin);
        self.follow(ui, items, outcome);
    }

    /// Does what the pointer asks for on an item, and tells about it where `tells` is set: the
    /// words would lie over pages from inside a comic.
    pub(super) fn answer(
        &self,
        response: egui::Response,
        item: &Item,
        (settings, active, tells): (&LibrarySettings, bool, bool),
        outcome: &mut Outcome,
    ) {
        let clicked = response.clicked() && active && !self.menu_open;
        self.offer_menu_of(&response, item, settings, active, outcome);
        match item {
            Item::Folder(folder) => {
                if clicked {
                    outcome.enter = (Some(folder.path.clone()), None);
                }
                response.on_hover_ui(|ui| describe_folder(ui, folder));
            }
            Item::Stack(stack) => {
                if clicked {
                    outcome.enter = (None, Some(stack.key.clone()));
                }
                response.on_hover_ui(|ui| describe_stack(ui, stack));
            }
            Item::Comic {
                index,
                path,
                progress,
            } => {
                if response.hovered() && active {
                    outcome.pointed = Some(path.clone());
                }
                if clicked {
                    outcome.open = Some(path.clone());
                }
                let comic = &self.comics[*index];
                let failure = self.failed.get(&comic.id);
                if tells {
                    // A row has only a very small one.
                    let cover = self.textures.get(&comic.id).filter(|_| settings.list);
                    response.on_hover_ui(|ui| {
                        if let Some((cover, _)) = cover {
                            ui.add(egui::Image::new(cover).max_height(260.0));
                        }
                        describe(ui, comic, *progress, failure);
                    });
                }
            }
        }
    }

    /// Goes into the folder or the stack that was asked for.
    pub(super) fn follow(&mut self, ui: &egui::Ui, items: &[Item], outcome: &mut Outcome) {
        let (folder, stack) = std::mem::take(&mut outcome.enter);
        if let Some(folder) = folder {
            self.go_to(folder);
            ui.ctx().request_repaint();
        }
        if let Some(key) = stack {
            self.find_in_stack(&key, items);
            self.open_stack(key);
            ui.ctx().request_repaint();
        }
    }

    /// Whether there is room and need for a word on how to add more comics.
    fn invites(&self, items: &[Item], settings: &LibrarySettings) -> bool {
        const FEW: usize = 12;
        let at_top = !settings.by_folder || self.at.as_os_str().is_empty();
        items.len() < FEW
            && at_top
            && self.stack.is_none()
            && self.scanning.is_none()
            && self.filter.is_empty()
            && self.shown == super::Shown::All
    }

    /// How far a comic was read, or how many comics are together there.
    pub(super) fn state_of(&self, item: &Item) -> String {
        let of_group = |finished: usize, all: usize| match (finished, all) {
            (0, 1) => "1 comic".to_owned(),
            (0, _) => format!("{all} comics"),
            _ => format!("{finished} of {all} finished"),
        };
        tr(match item {
            Item::Folder(folder) => of_group(folder.finished, folder.comics.len()),
            Item::Stack(stack) => of_group(stack.finished, stack.comics.len()),
            Item::Comic {
                index, progress, ..
            } => match (progress, self.pages.get(&self.comics[*index].id)) {
                (None, _) => "Not read yet".to_owned(),
                (Some(read), _) if *read >= 1.0 => "Finished".to_owned(),
                (_, Some((page, all))) => format!("Page {} of {all}", page + 1),
                (Some(read), None) => format!("{:.0}% read", (read * 100.0).max(1.0)),
            },
        })
    }

    /// Scrolls to the selected item when asked, and lets go of covers that were not drawn.
    pub(super) fn bring_selected_into_view(&mut self, ui: &egui::Ui, sheet: &Sheet, origin: Vec2) {
        if std::mem::take(&mut self.scroll_to_selected) {
            let place = sheet.place(self.selected).translate(origin);
            let place = place.with_max_y(place.top() + sheet.cell.y).expand(GAP);
            ui.scroll_to_rect(place, None);
        }
        self.ask_for_covers();
        if self.textures.len() > MOST_TEXTURES {
            self.textures.retain(|_, (_, used)| *used == self.frame);
        }
    }
}

/// A place for a cover that is still empty. Says whether it was clicked.
fn draw_invitation(ui: &mut egui::Ui, place: Rect) -> bool {
    let colors = theme::of(ui.visuals());
    let id = ui.scope_id().with("add_folder");
    let response = ui.interact(place, id, egui::Sense::click());
    let lit = response.hovered() || response.has_focus();
    let edge = if lit { colors.accent } else { colors.outline };
    let corners = [
        place.left_top(),
        place.right_top(),
        place.right_bottom(),
        place.left_bottom(),
        place.left_top(),
    ];
    let painter = ui.painter();
    let stroke = Stroke::new(1.0, edge);
    painter.extend(egui::Shape::dashed_line(&corners, stroke, 6.0, 4.0));
    let font = FontId::proportional(14.0);
    let text = painter.layout(tr("Add folder"), font, colors.text, place.width() - 16.0);
    let middle = place.center();
    let plus = FontId::proportional(28.0);
    let above = middle - vec2(0.0, 4.0);
    painter.text(above, Align2::CENTER_BOTTOM, "+", plus, colors.text);
    let left_top = middle + vec2(-text.size().x / 2.0, 4.0);
    painter.galley(left_top, text, colors.text);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr("Choose more folders with comics"))
        .clicked()
}

/// How much of a comic or a folder was read, as a line along the bottom of its cover.
fn draw_progress(painter: &egui::Painter, rect: Rect, progress: f32) {
    let line = Rect::from_min_max(rect.left_bottom() - vec2(0.0, 5.0), rect.max);
    painter.rect_filled(line, 0.0, Color32::from_black_alpha(190));
    let done = line.with_max_x(line.left() + line.width() * progress);
    painter.rect_filled(done, 0.0, ACCENT);
}

/// The name below a cover, or across it when covers are too small for names below. A folder
/// keeps both ends of a long name.
/// Returns where it ends.
fn draw_caption(
    painter: &egui::Painter,
    place: Rect,
    title: &str,
    captions: bool,
    group: bool,
) -> f32 {
    let color = if captions {
        theme::of(&painter.ctx().global_style().visuals).text
    } else {
        Color32::WHITE
    };
    let caption = |title: &str| caption(painter, title, place.width(), color);
    let mut text = caption(title);
    if text.elided && group {
        // The number that tells folders apart is often at the end.
        let letters: Vec<char> = title.chars().collect();
        let most = (1..letters.len())
            .collect::<Vec<_>>()
            .partition_point(|keep| {
                let shorter = without_middle(&letters, *keep);
                !caption(&shorter).elided
            });
        text = caption(&without_middle(&letters, most));
    }
    let mut top = pos2(place.left(), place.bottom() + 5.0);
    if !captions {
        top.y = place.center().y - text.size().y / 2.0;
        let back = Rect::from_center_size(place.center(), vec2(place.width(), text.size().y + 6.0));
        painter.rect_filled(back, 0.0, Color32::from_black_alpha(200));
    }
    let bottom = top.y + text.size().y;
    painter.galley(top, text, color);
    bottom
}

/// How far it was read, in smaller letters below the name.
fn draw_state(painter: &egui::Painter, at: egui::Pos2, state: &str) {
    let quiet = theme::of(&painter.ctx().global_style().visuals).quiet;
    let font = FontId::proportional(12.0);
    painter.text(at, Align2::LEFT_TOP, state, font, quiet);
}

/// Which of `parts` equal parts of a cover is under the pointer.
pub(super) fn leaf_at(x: f32, place: Rect, parts: usize) -> usize {
    let along = (x - place.left()) / place.width().max(1.0);
    ((along * parts as f32).max(0.0) as usize).min(parts.saturating_sub(1))
}

/// A name in two lines at most.
fn caption(painter: &egui::Painter, name: &str, width: f32, color: Color32) -> Arc<egui::Galley> {
    let font = FontId::proportional(14.0);
    let name = printable(painter.ctx(), name);
    let mut job = egui::text::LayoutJob::simple(name, font, color, width);
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = false;
    painter.layout_job(job)
}

/// The first and last letters, `keep` together.
pub(super) fn without_middle(letters: &[char], keep: usize) -> String {
    let (start, end) = (keep.div_ceil(2), letters.len() - keep / 2);
    let start: String = letters[..start].iter().collect();
    let end: String = letters[end..].iter().collect();
    format!("{}…{}", start.trim_end(), end.trim_start())
}

/// Without the signs that the font does not have, which would show as boxes. A name of nothing
/// else keeps them: boxes say more than nothing.
pub(super) fn printable(ctx: &egui::Context, name: &str) -> String {
    let font = FontId::proportional(12.0);
    let known: String = ctx.fonts_mut(|fonts| {
        name.chars()
            .filter(|c| fonts.has_glyph(&font, *c))
            .collect()
    });
    if known.trim().is_empty() {
        name.to_owned()
    } else {
        known
    }
}

/// The comics on the sheet and in its folders, each counted once.
pub(super) fn comics_in(items: &[Item]) -> usize {
    let mut comics = HashSet::new();
    for item in items {
        match item {
            Item::Folder(folder) => comics.extend(&folder.comics),
            Item::Stack(stack) => comics.extend(&stack.comics),
            Item::Comic { index, .. } => {
                comics.insert(index);
            }
        }
    }
    comics.len()
}

fn describe_folder(ui: &mut egui::Ui, folder: &Folder) {
    ui.set_max_width(420.0);
    crate::theme::strong(ui, printable(ui.ctx(), &folder.name));
    let comics = folder.comics.len();
    let noun = if comics == 1 { "comic" } else { "comics" };
    ui.label(tr(format!("{comics} {noun}, {} finished", folder.finished)));
    ui.weak(tr(super::menu::HINT));
}

fn describe_stack(ui: &mut egui::Ui, stack: &Stack) {
    ui.set_max_width(420.0);
    crate::theme::strong(ui, printable(ui.ctx(), &stack.name));
    ui.label(tr(format!(
        "{} comics, {} finished, {} started, {:.0}% read",
        stack.comics.len(),
        stack.finished,
        stack.started,
        stack.read * 100.0
    )));
    ui.weak(tr(super::menu::HINT));
}

fn describe(ui: &mut egui::Ui, comic: &Comic, progress: Option<f32>, failure: Option<&String>) {
    ui.set_max_width(420.0);
    crate::theme::strong(ui, &comic.title);
    if !comic.folder.as_os_str().is_empty() {
        ui.label(tr(format!("In {}", comic.folder.display())));
    }
    let read = match progress {
        None => "not read yet".to_owned(),
        Some(p) if p >= 1.0 => "finished".to_owned(),
        Some(p) => format!("{:.0}% read", (p * 100.0).max(1.0)),
    };
    let size = super::rows::size_of(comic.size);
    ui.label(format!("{size}, {}", tr(read)));
    if !comic.copies.is_empty() {
        let copies = comic.copies.len();
        let noun = if copies == 1 { "copy" } else { "copies" };
        ui.label(tr(format!("{copies} more {noun} in other folders")));
    }
    if let Some(failure) = failure {
        ui.label(tr(failure));
    }
    ui.weak(tr(super::menu::HINT));
}
