//! The footer of the bird's-eye view: a strip with one column for each page.

use super::sheet::Strip;
use super::{COLORS_HEIGHT, MARK, Overview, PANELS_HEIGHT};
use crate::lang::tr;
use crate::thumbs::Edges;
use egui::{Color32, Rect, Stroke, StrokeKind, pos2, vec2};

impl Overview {
    /// A strip with one column for each page: its color, its number of panels, and a mark for
    /// unusual edges.
    pub(super) fn draw_footer(
        &mut self,
        ui: &mut egui::Ui,
        footer: Rect,
        total: usize,
        current: usize,
        marked: Option<Edges>,
        active: bool,
    ) -> bool {
        let colors = crate::theme::of(ui.visuals());
        ui.painter().rect_filled(footer, 0.0, colors.surface);
        let line = Stroke::new(1.0, colors.line);
        ui.painter().hline(footer.x_range(), footer.top(), line);
        let inside = footer.shrink2(vec2(12.0, 6.0));
        let text = Rect::from_min_size(inside.min, vec2(inside.width(), 22.0));
        let pages: Vec<usize> = (0..total)
            .filter(|p| marked.is_some() && self.small.get(p).map(|s| s.edges) == marked)
            .collect();
        let mut jump = None;
        let mut switch = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| {
            ui.horizontal(|ui| {
                let loaded = self.small.len() + self.failed.len();
                ui.label(tr(if loaded < total {
                    format!("{loaded} of {total} pages loaded")
                } else {
                    format!("{total} pages")
                }));
                ui.weak(tr("Strip: color of the page, bars: number of panels"));
                if !pages.is_empty() {
                    jump = self.draw_marked_count(ui, marked, &pages);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    switch = self.draw_window_switch(ui);
                });
            });
        });

        let strip = Strip {
            rect: Rect::from_min_size(
                pos2(inside.left(), text.bottom() + 4.0),
                vec2(inside.width(), COLORS_HEIGHT + PANELS_HEIGHT + 4.0),
            ),
            total,
            rtl: self.layout.is_some_and(|l| l.rtl),
        };
        let response = ui.interact(
            strip.rect,
            ui.scope_id().with("overview_strip"),
            egui::Sense::click_and_drag(),
        );
        self.paint_strip(
            &ui.painter_at(strip.rect.expand(3.0)),
            &strip,
            current,
            marked,
        );

        if active
            && (response.dragged() || response.clicked())
            && let Some(p) = response.interact_pointer_pos()
        {
            jump = Some(strip.page_under(p));
        }
        if let Some(page) = jump {
            self.look_at(page, ui.max_rect().height());
        } else if active && let Some(p) = response.hover_pos() {
            let page = strip.page_under(p);
            response.on_hover_ui_at_pointer(|ui| {
                self.describe(ui, page);
            });
        }
        switch
    }

    /// How many pages have unusual edges, and a button to the next of them, which it returns
    /// when clicked.
    fn draw_marked_count(
        &self,
        ui: &mut egui::Ui,
        marked: Option<Edges>,
        pages: &[usize],
    ) -> Option<usize> {
        let kind = match marked {
            Some(Edges::Dark) => "black",
            _ => "white",
        };
        let noun = if pages.len() == 1 { "page" } else { "pages" };
        let (rect, _) = ui.allocate_exact_size(vec2(12.0, 4.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 0.0, MARK);
        ui.label(tr(format!("{} {noun} with {kind} edges", pages.len())));
        if ui.add(egui::Button::new(tr("Show next")).small()).clicked() {
            let next = pages.iter().find(|p| **p > self.cursor);
            return next.or(pages.first()).copied();
        }
        None
    }

    /// The button that moves the sheet to a window of its own or back, and the help beside it.
    fn draw_window_switch(&self, ui: &mut egui::Ui) -> bool {
        let (text, hint) = if self.outside {
            (
                "Back to the main window",
                "Show all pages in the main window again",
            )
        } else {
            (
                "Own window",
                "Keep all pages in a window of their own, for example on a second monitor",
            )
        };
        let button = egui::Button::new(tr(text)).small();
        let switch = ui.add(button).on_hover_text(tr(hint)).clicked();
        // Not on top of the numbers on the left.
        let help = "Scroll to zoom, drag to move, click a page to read it";
        let font = egui::TextStyle::Body.resolve(ui.style());
        let painter = ui.painter();
        let galley = painter.layout_no_wrap(tr(help), font, Color32::WHITE);
        if ui.available_width() > galley.size().x {
            ui.weak(tr(help));
        }
        switch
    }

    fn paint_strip(
        &self,
        painter: &egui::Painter,
        strip: &Strip,
        current: usize,
        marked: Option<Edges>,
    ) {
        let rect = strip.rect;
        let colors = crate::theme::of(&painter.ctx().global_style().visuals);
        let width = strip.width();
        let gap = if width >= 4.0 { 1.0 } else { 0.0 };
        let most = self.small.values().map(|s| s.panels).max().unwrap_or(1);
        for page in 0..strip.total {
            let column = |top: f32, height: f32| {
                Rect::from_min_size(pos2(strip.left(page), top), vec2(width - gap, height))
            };
            let small = self.small.get(&page);
            let color = small.map_or(colors.button, |s| s.color);
            painter.rect_filled(column(rect.top(), COLORS_HEIGHT), 0.0, color);
            if let Some(small) = small {
                let height = PANELS_HEIGHT * small.panels as f32 / most.max(6) as f32;
                let bar = column(rect.bottom() - height, height);
                painter.rect_filled(bar, 0.0, colors.quiet);
                if marked == Some(small.edges) {
                    painter.rect_filled(column(rect.top() + COLORS_HEIGHT, 3.0), 0.0, MARK);
                }
            }
        }
        for (page, color) in [(self.cursor, colors.text), (current, colors.accent)] {
            let column = Rect::from_min_size(
                pos2(strip.left(page), rect.top()),
                vec2(width.max(3.0), rect.height()),
            );
            painter.rect_stroke(column, 0.0, Stroke::new(2.0, color), StrokeKind::Outside);
        }
    }
}
