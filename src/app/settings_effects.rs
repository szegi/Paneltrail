// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.
//! Settings of the effects: spoiler cover, depth, Bubble Pop, ghost, cleanup and colorizing.

use super::CbzApp;
use super::drawing::percent_slider;
use crate::analysis::Downloadable;
use crate::fog;
use crate::hotkeys::{self, Action, CTRL};
use crate::lang::tr;
use crate::pop;

impl CbzApp {
    pub(super) fn draw_cover_settings(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(
            &mut self.settings.cover_unread,
            tr(format!(
                "Hide panels until you step forward to them ({})",
                hotkeys::primary_label(Action::ToggleCover)
            )),
        );
        if self.in_strip() {
            ui.label(tr(
                "Off in the Scroll view: there you see nothing before you scroll to it.",
            ));
        }
        ui.label(
            egui::RichText::new(tr(
                "The whole page stays in view. Space, a click, the wheel or the arrow uncovers the \
                 next panel, and then turns the page. Everything after the panel you are on is \
                 covered when you switch this on. Pages you read stay clear, and so does the \
                 bird's-eye view.",
            ))
            .small()
            .weak(),
        );
        for cover in fog::Cover::ALL {
            ui.radio_value(&mut self.settings.cover, cover, tr(cover.label()))
                .on_hover_text(tr(cover.description()));
        }
        ui.add(percent_slider(&mut self.settings.cover_strength));
        ui.checkbox(&mut self.settings.cover_scratch, tr("Scratch to reveal"))
            .on_hover_text(tr(format!(
                "Wipe the cover off with a pen, a finger or the mouse. A click still uncovers the \
                 next panel. {CTRL} + drag moves the page. Not in the guided view."
            )));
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
        ui.checkbox(
            &mut self.settings.cover_dissolve,
            tr("Dissolve when uncovered"),
        )
        .on_hover_text(tr(
            "A panel clears up grain by grain in under a fifth of a second.",
        ));
        ui.checkbox(
            &mut self.settings.cover_pulse,
            tr("Glow around the next panel"),
        )
        .on_hover_text(tr(
            "The edge of the panel that comes next pulses softly, so that the reading order \
                 is clear on unusual pages.",
        ));
        ui.checkbox(
            &mut self.settings.cover_fit_shape,
            tr("Fit the cover to the panels' shape"),
        )
        .on_hover_text(tr(
            "Slanted and round panels are covered as they are drawn, and the paper between \
                 them stays clear. Only on pages with gutters of plain paper.",
        ));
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
        ui.checkbox(
            &mut self.settings.cover_flashlight,
            tr("Flashlight under the pointer"),
        )
        .on_hover_text(tr(
            "The cover lifts in a soft circle around the pointer, to look around large pages. \
                 A click on a covered panel opens all of it. Not in the guided view.",
        ));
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
        ui.checkbox(
            &mut self.settings.depth_effect,
            tr(format!(
                "Give the pictures depth ({})",
                hotkeys::primary_label(Action::ToggleDepth)
            )),
        );
        ui.label(
            egui::RichText::new(
                tr("Characters shift a little against the background as you move the mouse, inside each \
                 panel. With the mouse in the middle or outside the window the page is untouched. \
                 Depth Anything V2 Small finds out what is near, on this computer."),
            )
            .small()
            .weak(),
        );
        let item = Downloadable::DepthModel;
        if item.is_installed() {
            ui.label(egui::RichText::new(tr("Depth Anything V2 Small downloaded.")).small());
        } else {
            self.draw_download_button(ui, item);
        }
        ui.add(percent_slider(&mut self.settings.depth_strength));
        ui.checkbox(&mut self.settings.depth_foil, tr("Holographic foil"));
        ui.label(
            egui::RichText::new(tr(
                "A soft light follows the mouse and glints over the shapes in the panels with a \
                 rainbow sheen, like a foil variant cover. Set the depth strength to 0% for the \
                 foil alone.",
            ))
            .small()
            .weak(),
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
        ui.checkbox(
            &mut settings.bubble_pop,
            tr(format!(
                "Enlarge single speech balloons ({})",
                hotkeys::primary_label(Action::ToggleBubblePop)
            )),
        );
        ui.label(
            egui::RichText::new(tr(
                "The page stays as it is, only the balloon comes forward. On a touch screen a tap \
                 does it, and another tap puts it back. Tab and Shift+Tab go from balloon to \
                 balloon in reading order.",
            ))
            .small()
            .weak(),
        );
        ui.add_enabled_ui(settings.bubble_pop, |ui| {
            for trigger in pop::Trigger::ALL {
                ui.radio_value(&mut settings.pop_trigger, trigger, tr(trigger.label()));
            }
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
        ui.checkbox(
            &mut self.settings.ghost_panel,
            tr("Show the next panel faintly beside the current one"),
        );
        ui.indent("ghost", |ui| {
            let note = if self.covering() {
                "Off while the spoiler cover is on."
            } else {
                "Grey, in the empty space beside panels that are narrower than the window."
            };
            ui.label(egui::RichText::new(tr(note)).small().weak());
            ui.add_enabled(
                self.settings.ghost_panel,
                percent_slider(&mut self.settings.ghost_strength),
            );
        });
    }

    pub(super) fn draw_cleanup_settings(&mut self, ui: &mut egui::Ui) {
        let note = |ui: &mut egui::Ui, text: &str| {
            ui.indent(text, |ui| {
                ui.label(egui::RichText::new(tr(text)).small().weak());
            });
        };
        let cleanup = &mut self.settings.cleanup;
        ui.checkbox(&mut cleanup.crop, tr("Cut off white borders"));
        note(
            ui,
            "Only empty paper goes. Page numbers and dark borders stay.",
        );
        ui.checkbox(&mut cleanup.straighten, tr("Straighten crooked scans"));
        note(
            ui,
            "Up to 3 degrees, by the frames of the panels and the lines of text.",
        );
        ui.checkbox(&mut cleanup.denoise, tr("Remove noise"));
        note(
            ui,
            "Evens out grain and JPEG compression, but not across lines.",
        );
        ui.checkbox(
            &mut cleanup.upscale,
            tr("Enlarge pages with a low resolution"),
        );
        note(
            ui,
            "Pages less than 1100 pixels wide get sharper lines and lettering from a small model. \
             The files stay as they are.",
        );
        if cleanup.upscale && !Downloadable::Upscaler.is_installed() {
            self.draw_download_button(ui, Downloadable::Upscaler);
        }
        self.draw_retouch_error(ui);
    }

    pub(super) fn draw_colorize_settings(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(
            &mut self.settings.cleanup.colorize,
            tr("Color black-and-white pages"),
        );
        ui.label(
            egui::RichText::new(tr(
                "A model on this computer guesses the colors, so the same coat can be blue on \
                 one page and red on the next. Pages with colors stay as they are.",
            ))
            .small()
            .weak(),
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

    /// What is used while reading. How it is set up is in the settings.
    pub(super) fn draw_effects_menu(&mut self, ui: &mut egui::Ui) {
        use crate::theme::menu_check;
        let key = |action| Some(hotkeys::primary_label(action));
        let plain = super::toolbar::entry(
            ui,
            !self.is_plain(),
            false,
            "Just the page",
            Some(Action::PlainReading),
        );
        if plain
            .on_hover_text(tr(
                "Turns all effects and tools off. How they are set up stays",
            ))
            .clicked()
        {
            self.read_plainly(ui.ctx());
        }
        ui.separator();
        menu_check(
            ui,
            &mut self.settings.bubble_pop,
            "Bubble pop",
            key(Action::ToggleBubblePop),
        )
        .on_hover_text(tr("Enlarges the speech balloon you point at or tap"));
        let was_on = self.settings.speech.on;
        menu_check(
            ui,
            &mut self.settings.speech.on,
            "Read aloud",
            key(Action::ToggleReadAloud),
        )
        .on_hover_text(tr("Ctrl+click a balloon to hear its text"));
        if was_on && !self.settings.speech.on {
            self.settings.speech.on = true;
            self.toggle_read_aloud();
        }
        menu_check(
            ui,
            &mut self.settings.cover_unread,
            "Spoiler cover",
            key(Action::ToggleCover),
        )
        .on_hover_text(tr(
            "Keep the page whole, but hide panels until you step forward to them. \
                 Off in the Scroll view.",
        ));
        menu_check(
            ui,
            &mut self.settings.depth_effect,
            "Depth effect",
            key(Action::ToggleDepth),
        )
        .on_hover_text(tr(
            "Characters shift against the background as you move the mouse",
        ));
        if Downloadable::Colorizer.is_installed() {
            menu_check(
                ui,
                &mut self.settings.cleanup.colorize,
                "Color black-and-white pages",
                None,
            );
        }
        super::settings_interface::night_menu(ui, &mut self.settings.comfort);
        ui.separator();
        let filter = self.settings.color_filter;
        let name = match filter {
            crate::colorfilter::ColorFilter::Off => tr("Color filter: none"),
            on => format!("{}: {}", tr("Color filter"), tr(on.label())),
        };
        let button = egui::Button::selectable(filter != crate::colorfilter::ColorFilter::Off, name)
            .shortcut_text(hotkeys::primary_label(Action::NextColorFilter))
            .right_text(egui::containers::menu::SubMenuButton::arrow_atom(None));
        egui::containers::menu::SubMenuButton::from_button(button)
            .config(
                egui::containers::menu::MenuConfig::new()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
            )
            .ui(ui, |ui| {
                crate::theme::outlined(ui, |ui| self.draw_color_filter_choice(ui, false));
            });
    }
}
