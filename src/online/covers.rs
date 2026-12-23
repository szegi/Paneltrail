//! Covers of the manga in the lists, fetched a few at a time and kept while the program runs.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

/// Covers fetched at the same time.
const AT_ONCE: usize = 3;
/// Covers are made this small, which is plenty for the lists.
const SIZE: (u32, u32) = (180, 260);

enum State {
    Loading,
    Ready(egui::TextureHandle),
    Failed,
}

type Wanted = (String, Vec<(String, String)>);
type Got = (String, Option<egui::ColorImage>);

#[derive(Default)]
pub struct Covers {
    known: HashMap<String, State>,
    pool: Option<(Sender<Wanted>, Receiver<Got>)>,
}

impl Covers {
    fn ask(&mut self, ctx: &egui::Context, url: &str, headers: &[(String, String)]) {
        let (wanted, _) = self.pool.get_or_insert_with(|| start(ctx.clone()));
        let _ = wanted.send((url.to_string(), headers.to_vec()));
        self.known.insert(url.to_string(), State::Loading);
    }

    pub fn take_answers(&mut self, ctx: &egui::Context) {
        let Some((_, got)) = &self.pool else {
            return;
        };
        let answers: Vec<Got> = got.try_iter().collect();
        for (url, picture) in answers {
            let state = match picture {
                Some(picture) => State::Ready(ctx.load_texture(
                    format!("cover {url}"),
                    picture,
                    egui::TextureOptions::LINEAR,
                )),
                None => State::Failed,
            };
            self.known.insert(url, state);
        }
    }

    /// Draws a cover in a box of `size`, fetching it when it is first wanted.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        url: Option<&str>,
        headers: &[(String, String)],
        size: egui::Vec2,
    ) -> egui::Response {
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let painter = ui.painter_at(rect);
        let blank = ui.visuals().faint_bg_color;
        match url.filter(|u| !u.is_empty()) {
            Some(url) => {
                if !self.known.contains_key(url) {
                    self.ask(ctx, url, headers);
                }
                match self.known.get(url) {
                    Some(State::Ready(texture)) => {
                        let fitted = fit(texture.size_vec2(), rect);
                        painter.rect_filled(rect, 2.0, blank);
                        painter.image(
                            texture.id(),
                            fitted,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                    _ => {
                        painter.rect_filled(rect, 2.0, blank);
                    }
                }
            }
            None => {
                painter.rect_filled(rect, 2.0, blank);
            }
        }
        response
    }
}

/// The largest rectangle of the picture's shape that fits, centred.
fn fit(picture: egui::Vec2, room: egui::Rect) -> egui::Rect {
    if picture.x <= 0.0 || picture.y <= 0.0 {
        return room;
    }
    let scale = (room.width() / picture.x).min(room.height() / picture.y);
    egui::Rect::from_center_size(room.center(), picture * scale)
}

fn start(ctx: egui::Context) -> (Sender<Wanted>, Receiver<Got>) {
    let (wanted, wanted_receiver) = channel::<Wanted>();
    let (got_sender, got) = channel::<Got>();
    let wanted_receiver = Arc::new(Mutex::new(wanted_receiver));
    for _ in 0..AT_ONCE {
        let (wanted_receiver, got_sender, ctx) =
            (wanted_receiver.clone(), got_sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            loop {
                let next = wanted_receiver
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .recv();
                let Ok((url, headers)) = next else {
                    break;
                };
                let picture =
                    crate::loader::guarded(|| Ok(fetch(&url, &headers))).unwrap_or_default();
                if got_sender.send((url, picture)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
    }
    (wanted, got)
}

fn fetch(url: &str, headers: &[(String, String)]) -> Option<egui::ColorImage> {
    let mut call = super::host::agent().get(url);
    for (name, value) in headers {
        call = call.header(name.as_str(), value.as_str());
    }
    let mut response = call.call().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(20 * 1024 * 1024)
        .read_to_vec()
        .ok()?;
    let picture = image::load_from_memory(&bytes).ok()?;
    let small = picture.thumbnail(SIZE.0, SIZE.1).to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(
        size,
        small.as_raw(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_keep_their_shape() {
        let room = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(100.0, 100.0));
        let fitted = fit(egui::vec2(50.0, 100.0), room);
        assert_eq!(fitted.size(), egui::vec2(50.0, 100.0));
        assert_eq!(fitted.center(), room.center());
    }
}
