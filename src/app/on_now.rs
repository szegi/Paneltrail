//! What is on that changes the page or what a click does: one list for the number on the Look
//! button, the top of its sheet and turning everything off. Nothing of it lies over the page;
//! only the place in the comic shows there while the pointer moves.

use super::CbzApp;
use super::dialogs::Dialog;
use super::tool::PickTool;
use crate::find::Look;
use crate::lang::tr;
use crate::options::Tab;
use crate::panels::DetectorKind;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OnNow {
    Look(Look),
    PanelMap,
}

/// How long the place in the comic stays after the pointer came to rest.
const SECONDS: f32 = 2.0;

impl CbzApp {
    /// Everything that `turn_off` turns off. One of the layouts is always on and not among it.
    pub(super) fn on_now(&self) -> Vec<OnNow> {
        let looks = Look::ALL.into_iter().filter(|look| !look.is_layout());
        let looks = std::iter::once(Look::Panels).chain(looks);
        let on = looks.filter(|look| self.is_look_on(*look));
        let map = self.overlays.panel_map.then_some(OnNow::PanelMap);
        on.map(OnNow::Look).chain(map).collect()
    }

    pub(super) fn name_of_on(&self, on: OnNow) -> String {
        match on {
            OnNow::Look(look) => self.name_of(look),
            OnNow::PanelMap => tr("Panel map"),
        }
    }

    pub(super) fn turn_off(&mut self, ctx: &egui::Context, on: OnNow) {
        match on {
            OnNow::Look(look) if self.is_look_on(look) => self.choose_look(ctx, look),
            OnNow::Look(_) => {}
            OnNow::PanelMap => self.overlays.panel_map = false,
        }
    }

    pub(super) fn put_tool_away(&mut self) {
        self.pick.tool = PickTool::None;
        self.drop_xray_answer();
    }

    /// Whether to say over the page where the reader is: only while the pointer moves, so that
    /// the page is clear for reading.
    pub(super) fn shows_place(ctx: &egui::Context) -> bool {
        let rests = ctx.input(|i| i.pointer.time_since_last_movement());
        if rests < SECONDS {
            ctx.request_repaint_after(Duration::from_secs_f32(SECONDS - rests));
        }
        // Not away from under the pointer.
        let id = egui::Id::unique("reading_status");
        rests < SECONDS
            || egui::AreaState::load(ctx, id).is_some_and(|area| {
                let at = ctx.input(|i| i.pointer.hover_pos());
                at.is_some_and(|at| area.rect().contains(at))
            })
    }

    /// The `place` among the panels, and what helps where a page was taken for one panel.
    pub(super) fn draw_place(&mut self, ui: &mut egui::Ui, place: Option<&str>) {
        let colors = crate::theme::of(ui.visuals());
        let mut cut = false;
        let mut finder = false;
        ui.horizontal_wrapped(|ui| {
            if let Some(place) = place {
                egui::Frame::new()
                    .fill(colors.surface)
                    .stroke(egui::Stroke::new(1.0, colors.line))
                    .corner_radius(6)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| ui.label(tr(place)));
            }
            // Panels that touch or lie at an angle are often taken for one.
            if self.is_one_panel() {
                let button = ui.button(tr("Split panels..."));
                cut = button
                    .on_hover_text(tr("Cut the page into its panels by hand"))
                    .clicked();
                if self.settings.detector == DetectorKind::Heuristic {
                    let button = ui.button(tr("Another finder..."));
                    finder = button
                        .on_hover_text(tr(
                            "No separate panels were found on this page. The finders in the \
                             settings may see them",
                        ))
                        .clicked();
                }
            }
        });
        if cut {
            self.toggle_cutting(Self::now(ui.ctx()));
        } else if finder {
            self.settings_ui.tab = Tab::Advanced;
            self.open_dialog(Dialog::Settings);
        }
    }
}
