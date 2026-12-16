//! The Browse tab: one source's listings, search, a manga and its chapters.

use super::types::Chapter;
use super::worker::FollowAsk;
use super::{Online, bidi, follow, source};

impl Online {
    pub(super) fn draw_browse(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.installed.is_empty() {
            ui.label("Install a source first, from the Sources tab.");
            return;
        }
        let mut chosen = None;
        ui.horizontal(|ui| {
            let name = self
                .current_source()
                .map_or("Pick a source".to_string(), |s| s.info.name);
            egui::ComboBox::from_id_salt("online_source")
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for source in &self.installed {
                        let on = self.current.as_ref() == Some(&source.info.id);
                        if ui.selectable_label(on, &source.info.name).clicked() {
                            chosen = Some(source.info.id.clone());
                        }
                    }
                });
            self.draw_language(ui, ctx);
            ui.label("Saved to");
            let folder = self.config.folder();
            if ui
                .link(folder.display().to_string())
                .on_hover_text("Choose another folder")
                .clicked()
                && let Some(picked) = rfd::FileDialog::new().set_directory(&folder).pick_folder()
            {
                self.config.folder = Some(picked);
                self.config.save();
            }
        });
        if let Some(id) = chosen {
            self.choose_source(ctx, id);
        }
        if self.current.is_none() {
            return;
        }
        let mut find_again = false;
        ui.horizontal(|ui| {
            for (index, listing) in self.listings.iter().enumerate() {
                if ui
                    .selectable_label(self.listing == Some(index), &listing.name)
                    .clicked()
                {
                    self.listing = Some(index);
                    find_again = true;
                }
            }
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Search")
                    .desired_width(200.0),
            );
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.listing = None;
                find_again = true;
            }
            if ui.button("Search").clicked() {
                self.listing = None;
                find_again = true;
            }
            if !self.filters.is_empty() {
                let changed = self.filters.changed();
                let text = if changed > 0 {
                    format!("Filters ({changed})")
                } else {
                    "Filters".to_string()
                };
                if ui.selectable_label(self.show_filters, text).clicked() {
                    self.show_filters = !self.show_filters;
                }
            }
        });
        if self.show_filters && !self.filters.is_empty() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("online_filters")
                    .max_height((ui.available_height() * 0.3).clamp(80.0, 220.0))
                    .show(ui, |ui| {
                        if self.filters.draw(ui) {
                            self.listing = None;
                            find_again = true;
                        }
                    });
                ui.horizontal(|ui| {
                    if ui.button("Apply").clicked() {
                        self.listing = None;
                        find_again = true;
                    }
                    if ui.button("Reset").clicked() {
                        self.filters.reset();
                    }
                });
            });
        }
        if find_again {
            self.find(ctx, 1);
        }
        ui.separator();

        let mut pick = None;
        let mut more = false;
        let mut save = None;
        let mut follow_ask = None;
        let mut read = None;
        egui::Panel::left("online_results")
            .resizable(true)
            .default_size(260.0)
            .min_size(180.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("online_results_list")
                    .show(ui, |ui| {
                        let headers = self
                            .current_source()
                            .map(|s| source::plain_request(&s.info, "").headers);
                        for manga in &self.results {
                            let on = self.picked.as_ref().is_some_and(|p| p.key == manga.key);
                            let clicked = ui
                                .horizontal(|ui| {
                                    let cover = self.covers.show(
                                        ui,
                                        ctx,
                                        manga.cover.as_deref(),
                                        headers.as_deref().unwrap_or_default(),
                                        egui::vec2(36.0, 52.0),
                                    );
                                    let title = bidi::plain(ui, &manga.title);
                                    let label = ui.selectable_label(on, title);
                                    cover.clicked() || label.clicked()
                                })
                                .inner;
                            if clicked {
                                pick = Some(manga.clone());
                            }
                        }
                        if self.finding {
                            ui.spinner();
                        } else if self.results.is_empty() {
                            ui.label(egui::RichText::new("Nothing found.").weak());
                        } else if self.has_next && ui.button("More").clicked() {
                            more = true;
                        }
                    });
            });
        egui::CentralPanel::default().show(ui, |ui| {
            let Some(manga) = self.picked.clone() else {
                ui.label(egui::RichText::new("Pick a title to see its chapters.").weak());
                return;
            };
            ui.horizontal(|ui| {
                let headers = self
                    .current_source()
                    .map(|s| source::plain_request(&s.info, "").headers)
                    .unwrap_or_default();
                self.covers.show(
                    ui,
                    ctx,
                    manga.cover.as_deref(),
                    &headers,
                    egui::vec2(90.0, 130.0),
                );
                ui.vertical(|ui| {
                    let strong = ui.visuals().strong_text_color();
                    ui.label(bidi::text(
                        ui,
                        &manga.title,
                        egui::TextStyle::Heading,
                        strong,
                    ));
                    if let Some(authors) = &manga.authors {
                        ui.label(bidi::plain(ui, &authors.join(", ")));
                    }
                });
            });
            if self.details_loading {
                ui.spinner();
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("online_details")
                .show(ui, |ui| {
                    if let Some(description) = &manga.description {
                        ui.label(bidi::plain(ui, description));
                        ui.add_space(6.0);
                    }
                    let chapters = manga.chapters.clone().unwrap_or_default();
                    let readable: Vec<Chapter> =
                        chapters.iter().filter(|c| !c.locked).cloned().collect();
                    ui.horizontal(|ui| {
                        ui.strong(format!("{} chapters", chapters.len()));
                        if !readable.is_empty()
                            && self.busy.is_none()
                            && ui
                                .button("Save all")
                                .on_hover_text("Save every chapter as a CBZ file")
                                .clicked()
                        {
                            save = Some((readable.clone(), false));
                        }
                        if let Some(id) = &self.current {
                            match self.following.find(id, &manga.key) {
                                Some(index) => {
                                    if ui
                                        .button("Following ✔")
                                        .on_hover_text("Stop following this series")
                                        .clicked()
                                    {
                                        follow_ask = Some(FollowAsk::Unfollow(index));
                                    }
                                }
                                None => {
                                    if ui
                                        .button("Follow")
                                        .on_hover_text(
                                            "Look for new chapters now and then, without \
                                             saving any",
                                        )
                                        .clicked()
                                    {
                                        follow_ask = Some(FollowAsk::Follow);
                                    }
                                    let elsewhere = self.migrating.or_else(|| {
                                        self.following.items.iter().position(|f| {
                                            &f.source != id
                                                && follow::same_title(&f.manga.title, &manga.title)
                                        })
                                    });
                                    if let Some(from) = elsewhere
                                        && let Some(old) = self.following.items.get(from)
                                        && ui
                                            .button(format!(
                                                "Follow here instead of {}",
                                                old.source_name
                                            ))
                                            .on_hover_text(
                                                "Move the series to this source. Chapters up \
                                                 to the last one seen there count as seen here.",
                                            )
                                            .clicked()
                                    {
                                        follow_ask = Some(FollowAsk::MoveHere(from));
                                    }
                                }
                            }
                        }
                    });
                    for chapter in &chapters {
                        ui.horizontal(|ui| {
                            let free = !chapter.locked && self.busy.is_none();
                            if ui
                                .add_enabled(!chapter.locked, egui::Button::new("Read").small())
                                .on_hover_text(
                                    "Open the chapter at once; its pages arrive while you read, \
                                     and it is saved when all are in",
                                )
                                .clicked()
                            {
                                read = Some(chapter.clone());
                            }
                            if ui
                                .add_enabled(free, egui::Button::new("Save").small())
                                .clicked()
                            {
                                save = Some((vec![chapter.clone()], false));
                            }
                            ui.label(bidi::plain(ui, &chapter.label()));
                            let mut extra = Vec::new();
                            if let Some(language) = &chapter.language {
                                extra.push(language.clone());
                            }
                            if let Some(groups) = &chapter.scanlators {
                                extra.push(groups.join(", "));
                            }
                            if chapter.locked {
                                extra.push("locked".into());
                            }
                            if !extra.is_empty() {
                                ui.label(egui::RichText::new(extra.join(" · ")).weak());
                            }
                        });
                    }
                });
        });
        if let Some(manga) = pick {
            self.pick(ctx, manga);
        }
        if more {
            self.find(ctx, self.page + 1);
        }
        if let Some((chapters, open)) = save {
            self.save(ctx, chapters, open);
        }
        if let Some(chapter) = read {
            self.read(ctx, chapter);
        }
        if let (Some(ask), Some(source), Some(manga)) =
            (follow_ask, self.current_source(), self.picked.clone())
        {
            let (id, name) = (source.info.id.clone(), source.info.name.clone());
            match ask {
                FollowAsk::Follow => self.following.follow(&id, &name, &manga),
                FollowAsk::Unfollow(index) => self.following.unfollow(index),
                FollowAsk::MoveHere(from) => {
                    self.following.migrate(from, &id, &name, &manga);
                    self.migrating = None;
                    self.note = Some(format!("{} is now followed in {name}.", manga.title));
                }
            }
        }
    }
}
