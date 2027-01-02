//! How strong a look is, set right on its picture: a drag across it goes from off at the left
//! edge to full at the right one.

use super::CbzApp;
use super::look::Tile;
use crate::comfort;
use crate::find::Look;
use crate::pop;
use egui::{Rect, Vec2, vec2};

/// Left of this share of a picture its look is off.
const OFF: f32 = 0.04;
/// How much a press of an arrow key changes.
const STEP: f32 = 0.05;

/// A picture that is dragged.
#[derive(Clone, Copy)]
pub(super) struct Held {
    tile: Tile,
    /// How strong it was, for when it is turned off and on again.
    before: f32,
    /// Or else the sheet is scrolled, as with a finger.
    sideways: Option<bool>,
}

/// Whether a drag this far goes across, once that can be told.
fn is_sideways(way: Vec2) -> Option<bool> {
    (way.length() >= 4.0).then(|| way.x.abs() >= way.y.abs())
}

/// Which share of a picture is left of the pointer.
fn share_at(picture: Rect, x: f32) -> f32 {
    ((x - picture.left()) / picture.width().max(1.0)).clamp(0.0, 1.0)
}

impl CbzApp {
    /// How strong a look is, or was before it was turned off, from 0 to 1. `None` for one that
    /// is just on or off.
    pub(super) fn share_of(&self, tile: Tile) -> Option<f32> {
        let settings = &self.settings;
        Some(match tile {
            Tile::Look(Look::Night) => settings.comfort.dim / comfort::DIM.end(),
            Tile::Look(Look::Warm) => settings.comfort.warmth,
            Tile::Look(Look::Filter(_)) => settings.color_filter_strength,
            Tile::Look(Look::BigBalloons) => {
                (settings.pop_zoom - pop::ZOOM.start()) / (pop::ZOOM.end() - pop::ZOOM.start())
            }
            Tile::Look(Look::Depth) => settings.depth_strength,
            Tile::Look(Look::Foil) => settings.foil_strength,
            Tile::Blur | Tile::Dark | Tile::Print(_) => settings.cover_strength,
            Tile::Look(_) | Tile::Style(_) => return None,
        })
    }

    fn put_share(&mut self, tile: Tile, share: f32) {
        let settings = &mut self.settings;
        // In steps that can be read off.
        let percent = (share * 100.0).round() / 100.0;
        match tile {
            Tile::Look(Look::Night) => {
                let dim = share * comfort::DIM.end();
                settings.comfort.set_dim((dim * 100.0).round() / 100.0);
            }
            Tile::Look(Look::Warm) => settings.comfort.warmth = percent,
            Tile::Look(Look::Filter(_)) => settings.color_filter_strength = percent,
            Tile::Look(Look::BigBalloons) => {
                let zoom = pop::ZOOM.start() + share * (pop::ZOOM.end() - pop::ZOOM.start());
                settings.pop_zoom = (zoom * 10.0).round() / 10.0;
            }
            Tile::Look(Look::Depth) => settings.depth_strength = percent,
            Tile::Look(Look::Foil) => settings.foil_strength = percent,
            Tile::Blur | Tile::Dark | Tile::Print(_) => settings.cover_strength = percent,
            Tile::Look(_) | Tile::Style(_) => {}
        }
    }

    /// The strength of a look that is on, to read.
    pub(super) fn strength_text(&self, tile: Tile) -> Option<String> {
        let share = self.share_of(tile).filter(|_| self.is_tile_on(tile))?;
        Some(match tile {
            Tile::Look(Look::BigBalloons) => format!("{:.1}x", self.settings.pop_zoom),
            // As the settings have it.
            Tile::Look(Look::Night) => format!("{:.0}%", self.settings.comfort.dim * 100.0),
            _ => format!("{:.0}%", share * 100.0),
        })
    }

    /// Turns a look on that strong, or off at next to nothing.
    fn set_share(&mut self, ctx: &egui::Context, tile: Tile, share: f32) {
        // These two are on by being more than nothing.
        let by_itself = matches!(tile, Tile::Look(Look::Night | Look::Warm));
        let on = self.is_tile_on(tile);
        if share <= OFF {
            if by_itself {
                self.put_share(tile, 0.0);
            } else if on {
                self.choose_tile(ctx, tile);
            }
            return;
        }
        if !on && !by_itself {
            self.choose_tile(ctx, tile);
        }
        self.put_share(tile, share);
        ctx.request_repaint();
    }

    /// Follows a drag across a picture, and the arrow keys while it has the focus.
    pub(super) fn drag_strength(
        &mut self,
        ui: &mut egui::Ui,
        tile: Tile,
        picture: Rect,
        response: &egui::Response,
    ) {
        let Some(share) = self.share_of(tile) else {
            return;
        };
        let ctx = ui.ctx().clone();
        if response.drag_started() {
            self.looks.held = Some(Held {
                tile,
                before: share,
                sideways: None,
            });
        }
        let held = self.looks.held.filter(|held| held.tile == tile);
        if let Some(mut held) = held
            && response.dragged()
            && let Some(at) = response.interact_pointer_pos()
        {
            let from = ctx.input(|i| i.pointer.press_origin()).unwrap_or(at);
            held.sideways = held.sideways.or_else(|| is_sideways(at - from));
            self.looks.held = Some(held);
            match held.sideways {
                Some(true) => {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    self.set_share(&ctx, tile, share_at(picture, at.x));
                }
                Some(false) => ui.scroll_with_delta(vec2(0.0, response.drag_delta().y)),
                None => {}
            }
        } else if response.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if response.drag_stopped() {
            self.looks.held = None;
            // A click turns it on again as it was.
            if let Some(held) = held
                && !self.is_tile_on(tile)
                && !matches!(tile, Tile::Look(Look::Night | Look::Warm))
            {
                self.put_share(tile, held.before);
            }
            self.looks.rest_from(tile);
        }
        if response.has_focus() {
            let arrows = egui::EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(response.id, arrows));
            let by = ui.input_mut(|i| {
                let mut count = |key| i.count_and_consume_key(egui::Modifiers::NONE, key) as f32;
                count(egui::Key::ArrowRight) - count(egui::Key::ArrowLeft)
            });
            if by != 0.0 {
                let now = if self.is_tile_on(tile) { share } else { 0.0 };
                self.set_share(&ctx, tile, (now + STEP * by).clamp(0.0, 1.0));
                self.looks.rest_from(tile);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn a_drag_goes_from_off_to_full() {
        let picture = Rect::from_min_max(pos2(100.0, 0.0), pos2(300.0, 80.0));
        assert_eq!(share_at(picture, 50.0), 0.0);
        assert_eq!(share_at(picture, 200.0), 0.5);
        assert_eq!(share_at(picture, 400.0), 1.0);
        const { assert!(STEP > OFF, "a key turns it on") };
    }

    #[test]
    fn a_finger_that_goes_down_scrolls() {
        assert_eq!(is_sideways(vec2(2.0, 1.0)), None);
        assert_eq!(is_sideways(vec2(9.0, 3.0)), Some(true));
        assert_eq!(is_sideways(vec2(-3.0, 12.0)), Some(false));
    }
}
