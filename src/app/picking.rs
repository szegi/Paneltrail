//! The picture tools without a mouse: Tab goes from panel to panel, and Enter takes the one that
//! is marked.

use super::CbzApp;
use super::tool::PickTool;
use crate::geometry::NormRect;
use egui::{Key, Modifiers};

impl CbzApp {
    pub(super) fn pick_by_keys(&mut self, ctx: &egui::Context, in_overview: bool) {
        self.pick.entered = false;
        let picks = matches!(
            self.pick.tool,
            PickTool::Card | PickTool::Clip | PickTool::Pin | PickTool::Extract | PickTool::Xray
        );
        if !picks || in_overview || self.book.pages == 0 {
            self.pick.by_keys = None;
            return;
        }
        // The mouse takes over when it moves.
        if ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO || i.pointer.any_down()) {
            self.pick.by_keys = None;
        }
        let pages = self.visible_pages();
        let shown = |page: &usize| pages.contains(page);
        self.pick.by_keys = self.pick.by_keys.filter(|(page, _)| shown(page));
        if self.settings_ui.open || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let press = |mods, key| ctx.input_mut(|i| i.consume_key(mods, key));
        let back = press(Modifiers::SHIFT, Key::Tab);
        let step = back || press(Modifiers::NONE, Key::Tab);
        let enter = press(Modifiers::NONE, Key::Enter);
        if !step && !enter {
            return;
        }
        // Or else Tab would go to the buttons of the toolbar too.
        ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        let all = self.panels_to_pick(&pages);
        let at = (self.pick.by_keys).and_then(|now| all.iter().position(|panel| *panel == now));
        if step || at.is_none() {
            let first = self.panel_being_read().and_then(|read| {
                let page = self.book.page;
                all.iter().position(|(p, r)| {
                    *p == page && r.contains_point(read.center().0, read.center().1)
                })
            });
            let next = match (at, back) {
                (None, true) => all.len().saturating_sub(1),
                (None, false) => first.unwrap_or(0),
                (Some(at), true) => (at + all.len() - 1) % all.len(),
                (Some(at), false) => (at + 1) % all.len(),
            };
            self.pick.by_keys = all.get(next).copied();
        } else {
            self.pick.entered = true;
        }
        ctx.request_repaint();
    }

    /// The panels of these pages in the order they are read; a page without any is one.
    fn panels_to_pick(&self, pages: &[usize]) -> Vec<(usize, NormRect)> {
        let mut all = Vec::new();
        for &page in pages {
            let known = &self.comic.analysis.panels;
            let panels = known.get(&(page, self.settings.detector));
            let panels = panels.and_then(|p| p.as_deref().ok()).unwrap_or_default();
            if panels.is_empty() {
                all.push((page, NormRect::FULL));
            }
            all.extend(panels.iter().map(|panel| (page, *panel)));
        }
        all
    }

    /// A frame around the panel chosen by keys, for the tools that mark nothing themselves.
    pub(super) fn mark_chosen(&self, painter: &egui::Painter, drawn: &[(usize, egui::Rect)]) {
        let Some((page, panel)) = self.pick.by_keys else {
            return;
        };
        if let Some((_, page_rect)) = drawn.iter().find(|(p, _)| *p == page) {
            let stroke = egui::Stroke::new(3.0, super::drawing::ACCENT);
            let rect = panel.on_screen(*page_rect);
            painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Outside);
        }
    }

    /// Where the tool is pointed at: the middle of the panel chosen by keys, or the pointer; and
    /// whether it is used there now.
    pub(super) fn pointed(
        &self,
        response: &egui::Response,
        drawn: &[(usize, egui::Rect)],
    ) -> (Option<egui::Pos2>, bool) {
        let chosen = self.pick.by_keys.and_then(|(page, panel)| {
            let (_, page_rect) = drawn.iter().find(|(p, _)| *p == page)?;
            Some(panel.on_screen(*page_rect).center())
        });
        match chosen {
            Some(middle) => (Some(middle), self.pick.entered),
            None => (response.hover_pos(), response.clicked()),
        }
    }
}
