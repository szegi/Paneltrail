//! Cutting out characters and objects: the clicks on the page for it, and the outline shown
//! before anything is cut.

use super::CbzApp;
use super::drawing::{ACCENT, to_page};
use super::session::{Extracting, Target};
use super::tool::PickTool;
use crate::analysis::{Downloadable, PageIndex};
use crate::cards;
use crate::extract::{Cutout, Prompt};
use crate::pins::Spot;
use std::path::Path;

/// The pointer has to rest this long on a spot before its object is looked for, in seconds.
const REST: f64 = 0.25;
/// Trembling by less than this many points is still resting.
const STILL: f32 = 4.0;

/// The object under the pointer, found before it is clicked.
#[derive(Default)]
pub(super) struct Preview {
    /// Where the pointer rests, and since when.
    rest: Option<(egui::Pos2, f64)>,
    asked: Option<Asked>,
}

struct Asked {
    request: u64,
    page: usize,
    prompt: Prompt,
    answer: Answer,
}

enum Answer {
    Waiting,
    /// Only background is there.
    Nothing,
    Object(Box<Cutout>, egui::TextureHandle),
}

impl Preview {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Takes the answer if it is for this preview, or else gives it back.
    fn take(
        &mut self,
        ctx: &egui::Context,
        request: u64,
        result: Result<Cutout, String>,
    ) -> Option<Result<Cutout, String>> {
        let Some(asked) = self.asked.as_mut().filter(|a| a.request == request) else {
            return Some(result);
        };
        asked.answer = match result {
            Ok(cutout) => {
                let picture = crate::cutouts::to_color_image(&cutout.image);
                let options = egui::TextureOptions::LINEAR;
                let texture = ctx.load_texture("cutout_preview", picture, options);
                Answer::Object(Box::new(cutout), texture)
            }
            Err(_) => Answer::Nothing,
        };
        None
    }

    /// The object found, if a point of a page lies on it.
    fn object_at(&self, page: usize, x: f32, y: f32) -> Option<(&Asked, &Cutout, egui::TextureId)> {
        let asked = self.asked.as_ref().filter(|asked| asked.page == page)?;
        let Answer::Object(cutout, texture) = &asked.answer else {
            return None;
        };
        covers(cutout, x, y).then(|| (asked, cutout.as_ref(), texture.id()))
    }
}

/// Whether a point of the page is part of an object.
fn covers(cutout: &Cutout, x: f32, y: f32) -> bool {
    let rect = &cutout.rect;
    let (w, h) = cutout.image.dimensions();
    let u = (x - rect.x0) / rect.width() * w as f32;
    let v = (y - rect.y0) / rect.height() * h as f32;
    u >= 0.0
        && v >= 0.0
        && u < w as f32
        && v < h as f32
        && cutout.image.get_pixel(u as u32, v as u32).0[3] > 0
}

impl CbzApp {
    pub(super) fn toggle_extract(&mut self) {
        self.pick.extract_error = None;
        self.pick.preview.clear();
        if self.pick.switch(PickTool::Extract) {
            self.drop_xray_answer();
        }
    }

    pub(super) fn handle_extract_clicks(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
        can_pan: bool,
    ) {
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        self.preview_object(ui, painter, response, drawn);
        let comic = self.book.path.as_deref().unwrap_or(Path::new(""));
        for &(page, page_rect) in drawn {
            self.studios
                .cutouts
                .draw_on_page(ui.ctx(), painter, comic, page, page_rect);
        }
        for Extracting { spot, .. } in &self.comic.picks.extract_pending {
            painter.circle_filled(*spot, 6.0, ACCENT);
            ui.ctx().request_repaint();
        }

        let (pointed, by_key) = self.pointed(response, drawn);
        let by_key = by_key && self.pick.by_keys.is_some();
        self.mark_chosen(painter, drawn);
        let include = response.clicked() || by_key;
        if !(include || response.secondary_clicked()) || (response.dragged() && can_pan) {
            return;
        }
        let pos = if by_key {
            pointed
        } else {
            response.interact_pointer_pos()
        };
        let Some(pos) = pos else {
            return;
        };
        let Some(&(page, page_rect)) = drawn.iter().find(|(_, r)| r.contains(pos)) else {
            return;
        };
        let (x, y) = to_page(pos, page_rect);
        let refine = !include || ui.input(|i| i.modifiers.shift);
        self.pick.extract_error = None;
        if !refine && let Some((asked, cutout, _)) = self.pick.preview.object_at(page, x, y) {
            // It is there already.
            let (prompt, cutout) = (asked.prompt, cutout.clone());
            self.pick.preview.clear();
            self.put_cutout(page, vec![prompt], cutout, None);
            return;
        }
        let prompt = Prompt { x, y, include };
        // Clicks may come faster than their objects: then they add to the one on its way.
        let pending = self.comic.picks.extract_pending.iter().rev();
        let coming = pending.filter(|e| e.page == page).map(|e| {
            let target = match e.target {
                Target::New => Target::Request(e.request),
                target => target,
            };
            (e.prompts.clone(), target)
        });
        let comic = self.book.path.as_deref().unwrap_or(Path::new(""));
        let there = self.studios.cutouts.to_refine(comic, page);
        let there = there.map(|item| (item.prompts_shown(), Target::Item(item.id)));
        let (mut prompts, target) = match coming.take(1).next().or(there) {
            Some(last) if refine => last,
            None if !include => return,
            _ => (Vec::new(), Target::New),
        };
        prompts.push(prompt);
        let request = self.ask_for_object(page, prompts.clone());
        self.comic.picks.extract_pending.push(Extracting {
            request,
            page,
            prompts,
            target,
            spot: pos,
        });
    }

    fn ask_for_object(&mut self, page: usize, prompts: Vec<Prompt>) -> u64 {
        self.pick.xray_requests += 1;
        let request = self.pick.xray_requests;
        let page = PageIndex::new(page);
        self.analyzer
            .extract(self.book.generation, request, page, prompts);
        request
    }

    /// Shows what a click would cut out, once the pointer rests on something.
    fn preview_object(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
    ) {
        let found = self.pointed(response, drawn).0.and_then(|pos| {
            let (page, page_rect) = drawn.iter().find(|(_, r)| r.contains(pos))?;
            Some((pos, *page, *page_rect))
        });
        let Some((pos, page, page_rect)) = found else {
            self.pick.preview.rest = None;
            return;
        };
        let (x, y) = to_page(pos, page_rect);
        if let Some((_, cutout, texture)) = self.pick.preview.object_at(page, x, y) {
            let place = cutout.rect.on_screen(page_rect);
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            // Dark around it, so that it stands out as it will be cut.
            painter.rect_filled(page_rect, 0.0, egui::Color32::from_black_alpha(90));
            painter.image(texture, place, uv, egui::Color32::WHITE);
            let stroke = egui::Stroke::new(1.5, ACCENT);
            painter.rect_stroke(place, 2.0, stroke, egui::StrokeKind::Outside);
            return;
        }
        let (now, busy) = ui.input(|i| (i.time, i.pointer.any_down() || i.modifiers.any()));
        let rest = &mut self.pick.preview.rest;
        let since = match *rest {
            Some((at, since)) if at.distance(pos) < STILL => since,
            _ => {
                *rest = Some((pos, now));
                now
            }
        };
        let asked = self.pick.preview.asked.as_ref();
        let waiting = asked.is_some_and(|a| matches!(a.answer, Answer::Waiting));
        let answered = asked.is_some_and(|a| {
            let at = page_rect.min + egui::vec2(a.prompt.x, a.prompt.y) * page_rect.size();
            a.page == page && at.distance(pos) < STILL
        });
        if busy
            || waiting
            || answered
            || !self.comic.picks.extract_pending.is_empty()
            || !Downloadable::Segmenter.is_installed()
        {
            return;
        }
        if now - since < REST {
            let left = std::time::Duration::from_secs_f64(REST - (now - since));
            ui.ctx().request_repaint_after(left);
            return;
        }
        let include = true;
        let prompt = Prompt { x, y, include };
        let request = self.ask_for_object(page, vec![prompt]);
        self.pick.preview.asked = Some(Asked {
            request,
            page,
            prompt,
            answer: Answer::Waiting,
        });
    }

    pub(super) fn cutout_arrived(
        &mut self,
        ctx: &egui::Context,
        request: u64,
        result: Result<Cutout, String>,
    ) {
        let Some(result) = self.pick.preview.take(ctx, request, result) else {
            return;
        };
        let picks = &mut self.comic.picks;
        let Some(at) = picks
            .extract_pending
            .iter()
            .position(|e| e.request == request)
        else {
            return;
        };
        let Extracting {
            page,
            prompts,
            target,
            ..
        } = picks.extract_pending.remove(at);
        let replace = match target {
            Target::Item(id) => Some(id),
            Target::New | Target::Request(_) => None,
        };
        let item = match result {
            Ok(cutout) => Some(self.put_cutout(page, prompts, cutout, replace)),
            Err(message) => {
                self.pick.extract_error = Some(message);
                replace
            }
        };
        self.comic.picks.extracted(request, item);
    }

    fn put_cutout(
        &mut self,
        page: usize,
        prompts: Vec<Prompt>,
        cutout: Cutout,
        replace: Option<u64>,
    ) -> u64 {
        let path = self.book.path.clone().unwrap_or_default();
        let title = self.comic.title.as_deref();
        let citation = cards::citation(title, &path, page);
        let id = crate::identity::comic_id(&path);
        let source = Spot::shown(&path, &id, page, cutout.rect);
        self.studios
            .cutouts
            .put(source, prompts, cutout, replace, citation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::NormRect;
    use image::RgbaImage;

    #[test]
    fn a_click_beside_the_object_shown_does_not_take_it() {
        let mut image = RgbaImage::new(10, 10);
        for y in 0..10 {
            for x in 0..5 {
                image.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let cutout = Cutout {
            image,
            rect: NormRect::new(0.2, 0.2, 0.4, 0.4),
            around: None,
        };
        assert!(covers(&cutout, 0.25, 0.3));
        // Inside its box, but transparent.
        assert!(!covers(&cutout, 0.35, 0.3));
        assert!(!covers(&cutout, 0.1, 0.3) && !covers(&cutout, 0.4, 0.4));
    }
}
