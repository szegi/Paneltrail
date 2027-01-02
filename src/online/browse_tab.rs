//! The Browse tab: one source's listings, search, a manga and its chapters.

use super::types::{Chapter, Manga, SourceId};
use super::worker::FollowAsk;
use super::{Online, bidi, follow, source};
use crate::lang::tr;

/// What a click in the Browse tab asks for, done once the tab is drawn.
enum Browse {
    Pick(Manga),
    More,
    Save(Vec<Chapter>),
    Read(Chapter),
    Follow(FollowAsk),
}

impl Online {
    pub(super) fn draw_browse(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.installed.is_empty() {
            ui.label(tr("Install a source first, from the Sources tab."));
            return;
        }
        let chosen = ui.horizontal(|ui| self.draw_source_bar(ui, ctx)).inner;
        if let Some(id) = chosen {
            self.choose_source(ctx, id);
        }
        if self.current.is_none() {
            return;
        }
        let mut find_again = ui.horizontal(|ui| self.draw_search_bar(ui)).inner;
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
                    if ui.button(tr("Apply")).clicked() {
                        self.listing = None;
                        find_again = true;
                    }
                    if ui.button(tr("Reset")).clicked() {
                        self.filters.reset();
                    }
                });
            });
        }
        if find_again {
            self.find(ctx, 1);
        }
        ui.separator();

        let mut act = None;
        egui::Panel::left("online_results")
            .resizable(true)
            .default_size(260.0)
            .min_size(180.0)
            .show(ui, |ui| self.draw_results(ui, ctx, &mut act));
        egui::CentralPanel::default().show(ui, |ui| self.draw_manga(ui, ctx, &mut act));
        if let Some(act) = act {
            self.browse(ctx, act);
        }
    }

    /// The source to browse, its language and the folder chapters are saved to. Returns the
    /// source picked.
    fn draw_source_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) -> Option<SourceId> {
        let mut chosen = None;
        let name = self
            .current_source()
            .map_or("Pick a source".to_string(), |s| s.info.name);
        egui::ComboBox::from_id_salt("online_source")
            .selected_text(tr(name))
            .show_ui(ui, |ui| {
                for source in &self.installed {
                    let on = self.current.as_ref() == Some(&source.info.id);
                    if ui.selectable_label(on, tr(&source.info.name)).clicked() {
                        chosen = Some(source.info.id.clone());
                    }
                }
            });
        self.draw_language(ui, ctx);
        ui.label(tr("Saved to"));
        let folder = self.config.folder();
        if ui
            .link(folder.display().to_string())
            .on_hover_text(tr("Choose another folder"))
            .clicked()
            && let Some(picked) = rfd::FileDialog::new().set_directory(&folder).pick_folder()
        {
            self.config.folder = Some(picked);
            self.config.save();
        }
        chosen
    }

    /// The listings of the source, the search field and the filters button. Returns whether
    /// to look again.
    fn draw_search_bar(&mut self, ui: &mut egui::Ui) -> bool {
        let mut find_again = false;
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
                .hint_text(tr("Search"))
                .desired_width(200.0),
        );
        if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.listing = None;
            find_again = true;
        }
        if ui.button(tr("Search")).clicked() {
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
            if ui.selectable_label(self.show_filters, tr(text)).clicked() {
                self.show_filters = !self.show_filters;
            }
        }
        find_again
    }

    /// The list of manga found, with their covers.
    fn draw_results(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, act: &mut Option<Browse>) {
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
                        *act = Some(Browse::Pick(manga.clone()));
                    }
                }
                if self.finding {
                    ui.spinner();
                } else if self.results.is_empty() {
                    ui.label(egui::RichText::new(tr("Nothing found.")).weak());
                } else if self.has_next && ui.button(tr("More")).clicked() {
                    *act = Some(Browse::More);
                }
            });
    }

    /// The manga picked: its cover, description and chapters.
    fn draw_manga(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, act: &mut Option<Browse>) {
        let Some(manga) = self.picked.clone() else {
            ui.label(egui::RichText::new(tr("Pick a title to see its chapters.")).weak());
            return;
        };
        ui.horizontal(|ui| self.draw_manga_head(ui, ctx, &manga));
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
                    self.draw_manga_buttons(ui, &manga, chapters.len(), &readable, act);
                });
                for chapter in &chapters {
                    ui.horizontal(|ui| self.draw_chapter(ui, chapter, act));
                }
            });
    }

    fn draw_manga_head(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, manga: &Manga) {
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
    }

    /// Save all, and following the series here or moving it here from another source.
    fn draw_manga_buttons(
        &self,
        ui: &mut egui::Ui,
        manga: &Manga,
        count: usize,
        readable: &[Chapter],
        act: &mut Option<Browse>,
    ) {
        crate::theme::strong(ui, tr(format!("{count} chapters")));
        if !readable.is_empty()
            && ui
                .button(tr("Save all"))
                .on_hover_text(tr("Save every chapter as a CBZ file"))
                .clicked()
        {
            *act = Some(Browse::Save(readable.to_vec()));
        }
        if let Some(id) = &self.current {
            match self.following.find(id, &manga.key) {
                Some(index) => {
                    if ui
                        .button(tr("Following ✔"))
                        .on_hover_text(tr("Stop following this series"))
                        .clicked()
                    {
                        *act = Some(Browse::Follow(FollowAsk::Unfollow(index)));
                    }
                }
                None => {
                    if ui
                        .button(tr("Follow"))
                        .on_hover_text(tr("Look for new chapters now and then, without \
                             saving any"))
                        .clicked()
                    {
                        *act = Some(Browse::Follow(FollowAsk::Follow));
                    }
                    // One looked for elsewhere may have another title there, but then it is
                    // told which series would be replaced.
                    let items = &self.following.items;
                    let same = items.iter().position(|f| {
                        &f.source != id && follow::same_title(&f.manga.title, &manga.title)
                    });
                    let wanted = (self.migrating.as_ref())
                        .and_then(|(source, key)| self.following.find(&source.to_string(), key));
                    let elsewhere = same.or(wanted);
                    if let Some(from) = elsewhere
                        && let Some(old) = self.following.items.get(from)
                        && ui
                            .button(tr(format!(
                                "Follow here instead of “{}” in {}",
                                old.manga.title, old.source_name
                            )))
                            .on_hover_text(tr("Move the series to this source. Chapters up \
                                 to the last one seen there count as seen here."))
                            .clicked()
                    {
                        *act = Some(Browse::Follow(FollowAsk::MoveHere(from)));
                    }
                }
            }
        }
    }

    fn draw_chapter(&self, ui: &mut egui::Ui, chapter: &Chapter, act: &mut Option<Browse>) {
        let queued = self.current.as_ref().is_some_and(|source| {
            self.picked
                .as_ref()
                .is_some_and(|manga| self.queue.holds(source, manga, chapter))
        });
        let free = !chapter.locked && !queued;
        if ui
            .add_enabled(!chapter.locked, egui::Button::new(tr("Read now")).small())
            .on_hover_text(tr(
                "Open the chapter at once; its pages arrive while you read, \
                     and it is saved when all are in",
            ))
            .clicked()
        {
            *act = Some(Browse::Read(chapter.clone()));
        }
        if ui
            .add_enabled(free, egui::Button::new(tr("Save")).small())
            .clicked()
        {
            *act = Some(Browse::Save(vec![chapter.clone()]));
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
            ui.label(egui::RichText::new(tr(extra.join(" · "))).weak());
        }
    }

    fn browse(&mut self, ctx: &egui::Context, act: Browse) {
        match act {
            Browse::Pick(manga) => self.pick(ctx, manga),
            Browse::More => self.find(ctx, self.page + 1),
            Browse::Save(chapters) => self.save(ctx, chapters, false),
            Browse::Read(chapter) => self.read(ctx, chapter),
            Browse::Follow(ask) => {
                let (Some(source), Some(manga)) = (self.current_source(), self.picked.clone())
                else {
                    return;
                };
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
}
