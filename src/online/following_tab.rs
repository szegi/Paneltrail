//! The Following tab: followed manga and their new chapters.

use super::types::{self, Manga};
use super::worker::{Checked, spawn_checker};
use super::{Installed, Online, Settings, Tab, bidi, follow, source};

impl Online {
    /// Starts a check for new chapters when one is due, and takes in what it found.
    pub(super) fn look_for_updates(&mut self, ctx: &egui::Context) {
        if let Some(answers) = &self.checker {
            let found: Vec<Checked> = answers.try_iter().collect();
            for (source, key, result) in found {
                self.checking = self.checking.saturating_sub(1);
                self.following.checked(&source, &key, result);
            }
            if self.checking == 0 {
                self.checker = None;
            }
        }
        let time = ctx.input(|i| i.time);
        if self.checker.is_some() || time < self.next_look {
            return;
        }
        self.next_look = time + 600.0;
        if !self.following.items.is_empty()
            && follow::now() - self.following.last_check >= follow::CHECK_EVERY_SECONDS
        {
            self.check_now(ctx);
        }
    }

    fn check_now(&mut self, ctx: &egui::Context) {
        if self.checker.is_some() {
            return;
        }
        let series: Vec<(Installed, Settings, Manga)> = self
            .following
            .items
            .iter()
            .filter_map(|f| {
                let source = self
                    .installed
                    .iter()
                    .find(|s| s.info.id == f.source)?
                    .clone();
                let settings = self.settings_of(&source);
                Some((source, settings, f.manga.clone()))
            })
            .collect();
        self.following.last_check = follow::now();
        self.following.save();
        if series.is_empty() {
            return;
        }
        self.checking = series.len();
        self.checker = Some(spawn_checker(ctx.clone(), series));
    }

    pub(super) fn draw_following(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            if self.checker.is_some() {
                ui.spinner();
                ui.label(format!(
                    "Looking for new chapters, {} to go…",
                    self.checking
                ));
            } else if ui
                .add_enabled(
                    !self.following.items.is_empty(),
                    egui::Button::new("Check now"),
                )
                .clicked()
            {
                self.check_now(ctx);
            }
            if self.following.last_check > 0 {
                let minutes = (follow::now() - self.following.last_check).max(0) / 60;
                let ago = match minutes {
                    0 => "just now".to_string(),
                    1..=59 => format!("{minutes} min ago"),
                    _ => format!("{} h ago", minutes / 60),
                };
                ui.label(
                    egui::RichText::new(format!("Last checked {ago}; again every 6 hours.")).weak(),
                );
            }
        });
        ui.separator();
        if self.following.items.is_empty() {
            ui.label(
                egui::RichText::new(
                    "Open a series in Browse and press Follow to hear of its new chapters.",
                )
                .weak(),
            );
            return;
        }
        let mut open = None;
        let mut unfollow = None;
        let mut elsewhere = None;
        egui::ScrollArea::vertical()
            .id_salt("online_following")
            .show(ui, |ui| {
                for (index, followed) in self.following.items.iter().enumerate() {
                    let installed = self.installed.iter().find(|s| s.info.id == followed.source);
                    ui.horizontal(|ui| {
                        let headers = installed
                            .map(|s| source::plain_request(&s.info, "").headers)
                            .unwrap_or_default();
                        self.covers.show(
                            ui,
                            ctx,
                            followed.manga.cover.as_deref(),
                            &headers,
                            egui::vec2(36.0, 52.0),
                        );
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(bidi::text(
                                    ui,
                                    &followed.manga.title,
                                    egui::TextStyle::Body,
                                    ui.visuals().strong_text_color(),
                                ));
                                if followed.new > 0 {
                                    ui.label(
                                        egui::RichText::new(format!("{} new", followed.new))
                                            .color(ui.visuals().warn_fg_color)
                                            .strong(),
                                    );
                                }
                            });
                            let mut about = followed.source_name.clone();
                            if let Some(latest) = followed.latest {
                                about.push_str(&format!(
                                    " · seen up to Ch. {}",
                                    types::number(latest)
                                ));
                            }
                            if installed.is_none() {
                                about.push_str(" · source not installed");
                            }
                            ui.label(egui::RichText::new(about).weak());
                            if let Some(error) = &followed.error {
                                ui.colored_label(ui.visuals().error_fg_color, error);
                            }
                            ui.horizontal(|ui| {
                                if ui
                                    .add_enabled(installed.is_some(), egui::Button::new("Open"))
                                    .clicked()
                                {
                                    open = Some(index);
                                }
                                if ui
                                    .button("Find elsewhere")
                                    .on_hover_text(
                                        "Search every source for this title, to move the \
                                         series to one that works better",
                                    )
                                    .clicked()
                                {
                                    elsewhere = Some(index);
                                }
                                if ui.button("Unfollow").clicked() {
                                    unfollow = Some(index);
                                }
                            });
                        });
                    });
                    ui.add_space(4.0);
                }
            });
        if let Some(index) = open
            && let Some(followed) = self.following.items.get(index).cloned()
        {
            self.show_in_source(
                ctx,
                followed.source.clone(),
                followed.manga.clone(),
                None,
                String::new(),
            );
        }
        if let Some(index) = elsewhere
            && let Some(followed) = self.following.items.get(index)
        {
            self.migrating = Some(index);
            self.global_query = followed
                .manga
                .title
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            self.tab = Tab::SearchAll;
            self.search_all(ctx);
        }
        if let Some(index) = unfollow {
            self.following.unfollow(index);
            self.migrating = None;
        }
    }
}
