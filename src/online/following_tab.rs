//! The Following tab: followed manga and their new chapters.

use super::types::{self, Manga};
use super::worker::{Checked, spawn_checker};
use super::{Installed, Online, Settings, Tab, bidi, follow, source};
use crate::lang::tr;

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
        ui.horizontal(|ui| self.draw_check_bar(ui, ctx));
        ui.separator();
        if self.following.items.is_empty() {
            ui.label(
                egui::RichText::new(tr(
                    "Open a series in Browse and press Follow to hear of its new chapters.",
                ))
                .weak(),
            );
            return;
        }
        let (mut open, mut unfollow, mut elsewhere) = (None, None, None);
        egui::ScrollArea::vertical()
            .id_salt("online_following")
            .show(ui, |ui| {
                for (index, followed) in self.following.items.iter().enumerate() {
                    let installed = self.installed.iter().find(|s| s.info.id == followed.source);
                    let act = ui
                        .horizontal(|ui| {
                            draw_followed(ui, ctx, &mut self.covers, followed, installed)
                        })
                        .inner;
                    match act {
                        Some(FollowedAct::Open) => open = Some(index),
                        Some(FollowedAct::Elsewhere) => elsewhere = Some(index),
                        Some(FollowedAct::Unfollow) => unfollow = Some(index),
                        None => {}
                    }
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
            self.migrating = Some((followed.source.clone(), followed.manga.key.clone()));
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
        }
    }

    /// Looking for new chapters, or a button to look now, and when it was done last.
    fn draw_check_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.checker.is_some() {
            ui.spinner();
            ui.label(tr(format!(
                "Looking for new chapters, {} to go…",
                self.checking
            )));
        } else if ui
            .add_enabled(
                !self.following.items.is_empty(),
                egui::Button::new(tr("Check now")),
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
                egui::RichText::new(tr(format!("Last checked {ago}; again every 6 hours."))).weak(),
            );
        }
    }
}

/// What the buttons of a followed series ask for.
enum FollowedAct {
    Open,
    Elsewhere,
    Unfollow,
}

/// One followed series: its cover, title, what is new, and its buttons.
fn draw_followed(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    covers: &mut super::covers::Covers,
    followed: &follow::Followed,
    installed: Option<&Installed>,
) -> Option<FollowedAct> {
    let mut act = None;
    let headers = installed
        .map(|s| source::plain_request(&s.info, "").headers)
        .unwrap_or_default();
    covers.show(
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
                    egui::RichText::new(tr(format!("{} new", followed.new)))
                        .color(ui.visuals().warn_fg_color)
                        .family(crate::theme::semibold()),
                );
            }
        });
        let mut about = followed.source_name.clone();
        if let Some(latest) = followed.latest {
            about.push_str(&format!(" · seen up to Ch. {}", types::number(latest)));
        }
        if installed.is_none() {
            about.push_str(" · source not installed");
        }
        ui.label(egui::RichText::new(tr(about)).weak());
        if let Some(error) = &followed.error {
            ui.colored_label(ui.visuals().error_fg_color, tr(error));
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(installed.is_some(), egui::Button::new(tr("Open")))
                .clicked()
            {
                act = Some(FollowedAct::Open);
            }
            if ui
                .button(tr("Find elsewhere"))
                .on_hover_text(tr("Search every source for this title, to move the \
                         series to one that works better"))
                .clicked()
            {
                act = Some(FollowedAct::Elsewhere);
            }
            if ui.button(tr("Unfollow")).clicked() {
                act = Some(FollowedAct::Unfollow);
            }
        });
    });
    act
}
