//! What is on that changes the page or what a click does, at the lower edge of the page, each
//! with a way to turn it off.

use super::CbzApp;
use super::dialogs::Dialog;
use super::tool::PickTool;
use crate::colorfilter::ColorFilter;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::options::Tab;
use crate::panels::DetectorKind;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Guided,
    /// The picture tool that is on. Its bar shows it, not a badge.
    Tool,
    Translation,
    Cover,
    Depth,
    BubblePop,
    ReadAloud,
    Coloring,
    Night,
    Filter,
    PanelMap,
    /// Every page of the comic is being translated.
    WholeComic {
        done: usize,
        of: usize,
    },
}

/// Badges side by side; the others are only counted.
const MOST: usize = 3;
/// How long they stay after the pointer came to rest.
const SECONDS: f32 = 3.0;

/// When what is on changed last.
#[derive(Default)]
pub(super) struct Badges {
    known: Vec<Mode>,
    changed: f64,
}

impl Mode {
    fn name(self) -> String {
        let name = match self {
            Self::Guided => "Panel by panel",
            Self::Tool => "Tools",
            Self::Translation => "Translation",
            Self::Cover => "Spoiler cover",
            Self::Depth => "Depth effect",
            Self::BubblePop => "Bubble pop",
            Self::ReadAloud => "Read aloud",
            Self::Coloring => "Coloring",
            Self::Night => "Night mode",
            Self::Filter => "Color filter",
            Self::PanelMap => "Panel map",
            Self::WholeComic { done, of } => {
                return tr(format!("{done} of {of} pages translated"));
            }
        };
        tr(name)
    }

    /// Whether these are the same, however far their work is.
    fn is_same(self, other: Self) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
            && (matches!(self, Self::WholeComic { .. }) || self == other)
    }
}

impl CbzApp {
    fn modes(&self) -> Vec<Mode> {
        let settings = &self.settings;
        [
            (self.guide.on, Mode::Guided),
            (self.overlays.translation, Mode::Translation),
            (settings.cover_unread, Mode::Cover),
            (settings.depth_effect, Mode::Depth),
            (settings.bubble_pop, Mode::BubblePop),
            (settings.speech.on, Mode::ReadAloud),
            (settings.cleanup.colorize, Mode::Coloring),
            (settings.comfort.is_night(), Mode::Night),
            (settings.color_filter != ColorFilter::Off, Mode::Filter),
            (self.overlays.panel_map, Mode::PanelMap),
        ]
        .into_iter()
        .filter_map(|(on, mode)| on.then_some(mode))
        .chain(self.whole_comic_mode())
        .collect()
    }

    pub(super) fn turn_off(&mut self, mode: Mode) {
        match mode {
            Mode::Guided => self.exit_guided(),
            Mode::Tool => {
                self.pick.tool = PickTool::None;
                self.drop_xray_answer();
            }
            Mode::Translation => self.overlays.translation = false,
            Mode::Cover => self.settings.cover_unread = false,
            Mode::Depth => self.settings.depth_effect = false,
            Mode::BubblePop => self.settings.bubble_pop = false,
            Mode::ReadAloud => self.toggle_read_aloud(),
            Mode::Coloring => self.settings.cleanup.colorize = false,
            Mode::Night => {
                self.settings.comfort.dim = 0.0;
                self.settings.comfort.warmth = 0.0;
            }
            Mode::Filter => self.settings.color_filter = ColorFilter::Off,
            Mode::PanelMap => self.overlays.panel_map = false,
            Mode::WholeComic { .. } => self.comic.translate_whole = false,
        }
    }

    /// What to show now: nothing once the pointer has rested for a while, so that the page is
    /// clear for reading.
    pub(super) fn badges_to_show(&mut self, ctx: &egui::Context) -> Vec<Mode> {
        let modes = self.modes();
        let now = Self::now(ctx);
        let badges = &mut self.aids.badges;
        let same = badges.known.len() == modes.len()
            && (badges.known.iter().zip(&modes)).all(|(a, b)| a.is_same(*b));
        if !same {
            badges.known.clone_from(&modes);
            badges.changed = now;
        }
        if modes.is_empty() {
            return modes;
        }
        let changed = (now - badges.changed) as f32;
        let moved = ctx.input(|i| i.pointer.time_since_last_movement());
        let left = SECONDS - changed.min(moved);
        // Not away from under the pointer.
        let pointed =
            egui::AreaState::load(ctx, egui::Id::unique("reading_status")).is_some_and(|area| {
                let place = area.rect();
                ctx.input(|i| i.pointer.hover_pos().is_some_and(|at| place.contains(at)))
            });
        if left > 0.0 {
            ctx.request_repaint_after(Duration::from_secs_f32(left));
        } else if !pointed {
            return Vec::new();
        }
        modes
    }

    /// What is on, and in front of it the `place` among the panels, which is always shown.
    pub(super) fn draw_badges(&mut self, ui: &mut egui::Ui, modes: &[Mode], place: Option<&str>) {
        if modes.is_empty() && place.is_none() {
            return;
        }
        let colors = crate::theme::of(ui.visuals());
        let mut off = None;
        let mut all_off = false;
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
            if !modes.is_empty() && self.is_one_panel() {
                let button = ui.button(tr("Cut panels..."));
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
            // What is lit up in the toolbar is not said once more over the drawing.
            let width = ui.ctx().content_rect().width();
            let modes: Vec<Mode> = modes
                .iter()
                .copied()
                .filter(|&mode| !self.toolbar_tells(mode, width))
                .collect();
            for &mode in modes.iter().take(MOST) {
                let name = format!("{}  ×", mode.name());
                let badge = ui.add(egui::Button::new(name).selected(true));
                if badge.on_hover_text(tr("Turn it off")).clicked() {
                    off = Some(mode);
                }
            }
            if let Some(others) = modes.get(MOST..).filter(|others| !others.is_empty()) {
                let names: Vec<String> = others.iter().map(|mode| mode.name()).collect();
                ui.menu_button(format!("+{}", others.len()), |ui| {
                    for (mode, name) in others.iter().zip(&names) {
                        if ui.button(format!("{name}  ×")).clicked() {
                            off = Some(*mode);
                        }
                    }
                })
                .response
                .on_hover_text(names.join("\n"));
            }
            if modes.len() > 1 {
                let key = hotkeys::primary_label(Action::PlainReading);
                all_off = ui.button(tr(format!("Turn all off ({key})"))).clicked();
            }
        });
        if cut {
            self.toggle_cutting(Self::now(ui.ctx()));
        } else if finder {
            self.settings_ui.tab = Tab::Advanced;
            self.open_dialog(Dialog::Settings);
        } else if all_off {
            self.read_plainly(ui.ctx());
        } else if let Some(mode) = off {
            self.turn_off(mode);
        }
    }
}
