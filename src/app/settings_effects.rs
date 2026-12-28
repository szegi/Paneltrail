// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Settings of the effects: spoiler cover, depth, Bubble Pop, ghost, cleanup and colorizing.

use super::CbzApp;
use super::drawing::percent_slider;
use super::settings_notes::{choice, switch};
use crate::analysis::Downloadable;
use crate::fog;
use crate::hotkeys::{self, Action, CTRL};
use crate::lang::tr;
use crate::pop;

impl CbzApp {
    pub(super) fn draw_cover_settings(&mut self, ui: &mut egui::Ui) {
        switch(
            ui,
            &mut self.settings.cover_unread,
            &format!(
                "Hide the panels ahead ({})",
                hotkeys::primary_label(Action::ToggleCover)
            ),
            "The whole page stays in view. Space, a click, the wheel or the arrow uncovers the \
             next panel, and then turns the page. Everything after the panel you are on is \
             covered when you switch this on. Pages you read stay clear, and so does the \
             bird's-eye view.",
        );
        if self.in_strip() {
            ui.label(tr(
                "Off in the Scroll view: there you see nothing before you scroll to it.",
            ));
        }
        for cover in fog::Cover::ALL {
            ui.radio_value(&mut self.settings.cover, cover, tr(cover.label()))
                .on_hover_text(tr(cover.description()));
        }
        ui.add(percent_slider(&mut self.settings.cover_strength));
        switch(
            ui,
            &mut self.settings.cover_scratch,
            "Scratch to reveal",
            &format!(
                "Wipe the cover off with a pen, a finger or the mouse. A click still uncovers the \
                 next panel. {CTRL} + drag moves the page. Not in the guided view."
            ),
        );
        ui.horizontal(|ui| {
            ui.label(tr("Look"));
            egui::ComboBox::from_id_salt("cover_style")
                .selected_text(tr(self.settings.cover_style.label()))
                .show_ui(ui, |ui| {
                    for style in fog::Style::ALL {
                        ui.selectable_value(
                            &mut self.settings.cover_style,
                            style,
                            tr(style.label()),
                        )
                        .on_hover_text(tr(style.description()));
                    }
                });
        })
        .response
        .on_hover_text(tr(self.settings.cover_style.description()));
        switch(
            ui,
            &mut self.settings.cover_dissolve,
            "Dissolve when uncovered",
            "A panel clears up grain by grain in under a fifth of a second.",
        );
        switch(
            ui,
            &mut self.settings.cover_pulse,
            "Glow around the next panel",
            "The edge of the panel that comes next pulses softly, so that the reading order \
                 is clear on unusual pages.",
        );
        switch(
            ui,
            &mut self.settings.cover_fit_shape,
            "Fit the cover to the panels' shape",
            "Slanted and round panels are covered as they are drawn, and the paper between \
                 them stays clear. Only on pages with gutters of plain paper.",
        );
        ui.indent("bleed_guard", |ui| {
            ui.add_enabled(
                self.settings.cover_fit_shape,
                egui::Checkbox::new(
                    &mut self.settings.cover_bleed_guard,
                    tr("Keep what sticks out of the frame with its panel"),
                ),
            )
            .on_hover_text(tr(
                "Heads, hands and balloon tails that reach out of a panel over the paper are \
                 covered and uncovered with it. With the balloon finder from the translation \
                 settings, borderless balloons beside a panel are too.",
            ));
        });
        switch(
            ui,
            &mut self.settings.cover_flashlight,
            "Flashlight under the pointer",
            "The cover lifts in a soft circle around the pointer, to look around large pages. \
                 A click on a covered panel opens all of it. Not in the guided view.",
        );
        let passed = self.comic.progress.reached();
        if self.book.pages > 0
            && ui
                .add_enabled(
                    passed > self.book.page || self.comic.progress.uncovered(self.book.page) > 0,
                    egui::Button::new(tr("Cover again from this page")),
                )
                .on_hover_text(tr(
                    "Forget that this page and those after it were opened before",
                ))
                .clicked()
        {
            self.comic.progress = fog::Progress::new(self.book.page);
            self.comic.picks.scratches.clear();
        }
        if let Some(error) = self.effects.fog.error() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr(format!(
                    "The spoiler cover does not work on this computer: {error}"
                )),
            );
        }
    }

    pub(super) fn draw_depth_settings(&mut self, ui: &mut egui::Ui) {
        switch(
            ui,
            &mut self.settings.depth_effect,
            &format!(
                "Give the pictures depth ({})",
                hotkeys::primary_label(Action::ToggleDepth)
            ),
            "Characters shift a little against the background as you move the mouse, inside each \
             panel. With the mouse in the middle or outside the window the page is untouched. \
             Depth Anything V2 Small finds out what is near, on this computer.",
        );
        let item = Downloadable::DepthModel;
        if !item.is_installed() {
            self.draw_download_button(ui, item);
        }
        ui.checkbox(&mut self.settings.depth_shift, tr("Move the layers"));
        ui.add_enabled(
            self.settings.depth_shift,
            percent_slider(&mut self.settings.depth_strength),
        );
        switch(
            ui,
            &mut self.settings.depth_foil,
            "Holographic foil",
            "A soft light follows the mouse and glints over the shapes in the panels with a \
             rainbow sheen, like a foil variant cover.",
        );
        ui.add_enabled(
            self.settings.depth_foil,
            percent_slider(&mut self.settings.foil_strength).text(tr("Foil strength")),
        );
        if self.settings.depth_effect && self.effects.sway.has_tilt_sensor() {
            ui.label(egui::RichText::new(tr("Also follows how you tilt this device.")).small());
        }
        if let Some(error) = self.effects.foil.error() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr(format!(
                    "The holographic foil does not work on this computer: {error}"
                )),
            );
        }
        if let Some(error) = self.effects.parallax.error() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr(format!(
                    "The depth effect does not work on this computer: {error}"
                )),
            );
        }
    }

    pub(super) fn draw_pop_settings(&mut self, ui: &mut egui::Ui) {
        let settings = &mut self.settings;
        switch(
            ui,
            &mut settings.bubble_pop,
            &format!(
                "Enlarge single balloons ({})",
                hotkeys::primary_label(Action::ToggleBubblePop)
            ),
            "The page stays as it is, only the balloon comes forward. On a touch screen a tap \
             does it, and another tap puts it back. Tab and Shift+Tab go from balloon to \
             balloon in reading order.",
        );
        ui.add_enabled_ui(settings.bubble_pop, |ui| {
            let triggers = pop::Trigger::ALL.map(|trigger| (trigger, trigger.label()));
            choice(ui, "When", &mut settings.pop_trigger, triggers);
            ui.add(
                egui::Slider::new(&mut settings.pop_zoom, pop::ZOOM)
                    .fixed_decimals(1)
                    .suffix("x")
                    .text(tr("Size")),
            );
        });
        if !Downloadable::BalloonFinder.is_installed() {
            ui.label(tr("Needs a small model, once:"));
            self.draw_download_button(ui, Downloadable::BalloonFinder);
        }
    }

    pub(super) fn draw_ghost_settings(&mut self, ui: &mut egui::Ui) {
        let note = if self.covering() {
            "Off while the spoiler cover is on."
        } else {
            "Grey, in the empty space beside panels that are narrower than the window."
        };
        switch(
            ui,
            &mut self.settings.ghost_panel,
            "Show the next panel faintly",
            note,
        );
        ui.indent("ghost", |ui| {
            ui.add_enabled(
                self.settings.ghost_panel,
                percent_slider(&mut self.settings.ghost_strength),
            );
        });
    }

    pub(super) fn draw_cleanup_settings(&mut self, ui: &mut egui::Ui) {
        let cleanup = &mut self.settings.cleanup;
        switch(
            ui,
            &mut cleanup.crop,
            "Cut off white borders",
            "Only empty paper goes. Page numbers and dark borders stay.",
        );
        switch(
            ui,
            &mut cleanup.straighten,
            "Straighten crooked scans",
            "Up to 3 degrees, by the frames of the panels and the lines of text.",
        );
        switch(
            ui,
            &mut cleanup.denoise,
            "Remove noise",
            "Evens out grain and JPEG compression, but not across lines.",
        );
        switch(
            ui,
            &mut cleanup.upscale,
            "Sharpen small pages",
            "Pages less than 1100 pixels wide get sharper lines and lettering from a small model. \
             The files stay as they are.",
        );
        if cleanup.upscale && !Downloadable::Upscaler.is_installed() {
            self.draw_download_button(ui, Downloadable::Upscaler);
        }
        self.draw_retouch_error(ui);
    }

    pub(super) fn draw_colorize_settings(&mut self, ui: &mut egui::Ui) {
        switch(
            ui,
            &mut self.settings.cleanup.colorize,
            "Color black-and-white pages",
            "A model on this computer guesses the colors, so the same coat can be blue on \
             one page and red on the next. Pages with colors stay as they are.",
        );
        if self.settings.cleanup.colorize && !Downloadable::Colorizer.is_installed() {
            self.draw_download_button(ui, Downloadable::Colorizer);
        }
        self.draw_retouch_error(ui);
    }

    fn draw_retouch_error(&self, ui: &mut egui::Ui) {
        if let Some(message) = &self.retouch.error {
            ui.colored_label(ui.visuals().error_fg_color, tr(message));
        }
    }
}
