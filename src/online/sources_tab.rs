//! The Sources tab: repositories and the sources they list.

use super::repo::{self, Listed};
use super::worker::Job;
use super::{Health, Online, health, installed_sources};
use crate::lang::tr;
use std::collections::HashMap;

impl Online {
    pub(super) fn draw_repos(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(tr(
            "Paneltrail comes with no repositories. Add the address of an Aidoku source list \
             you trust (its index.min.json, or the folder it is in). Many sources lead to sites \
             that publish comics without permission, so choose with care.",
        ));
        ui.add_space(4.0);
        let mut changed = false;
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.repo_input)
                    .hint_text(tr("https://…/index.min.json"))
                    .desired_width(420.0),
            );
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button(tr("Add")).clicked() || entered) && !self.repo_input.trim().is_empty() {
                let url = self.repo_input.trim().to_string();
                if !self.config.repos.contains(&url) {
                    self.config.repos.push(url);
                    changed = true;
                }
                self.repo_input.clear();
            }
        });
        ui.add_space(4.0);
        let mut remove = None;
        for (index, url) in self.config.repos.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.button(tr("Remove")).clicked() {
                    remove = Some(index);
                }
                let state = self.repos.iter().find(|(u, _)| u == url).map(|(_, r)| r);
                match state {
                    Some(Ok(repo)) => {
                        ui.label(tr(format!(
                            "{} ({} sources)",
                            repo.name,
                            repo.sources.len()
                        )))
                        .on_hover_text(tr(url));
                    }
                    Some(Err(e)) => {
                        ui.label(tr(url.as_str()));
                        ui.colored_label(ui.visuals().error_fg_color, tr(e.to_string()));
                    }
                    None => {
                        ui.label(tr(url.as_str()));
                    }
                }
            });
        }
        if let Some(index) = remove {
            self.config.repos.remove(index);
            changed = true;
        }
        if changed {
            self.config.save();
            self.refresh_repos(ctx);
        }
    }

    fn refresh_repos(&mut self, ctx: &egui::Context) {
        self.repos_loading = true;
        let urls = self.config.repos.clone();
        self.send(ctx, Job::Repos(urls));
    }

    pub(super) fn draw_sources(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.config.repos.is_empty() && self.installed.is_empty() {
            ui.label(tr("Add a repository first."));
            return;
        }
        if self.repos.is_empty() && !self.repos_loading && !self.config.repos.is_empty() {
            self.refresh_repos(ctx);
        }
        ui.horizontal(|ui| self.draw_sources_bar(ui, ctx));
        ui.separator();
        let filter = crate::library::fold(&self.source_filter);
        let mut install = None;
        let mut uninstall = None;
        let mut test = None;
        egui::ScrollArea::vertical()
            .id_salt("online_sources")
            .show(ui, |ui| {
                let installed_ids: HashMap<&str, i64> = self
                    .installed
                    .iter()
                    .map(|s| (s.info.id.as_str(), s.info.version))
                    .collect();
                for (_, repo) in &self.repos {
                    let Ok(repo) = repo else { continue };
                    crate::theme::strong(ui, tr(&repo.name));
                    for listed in &repo.sources {
                        if listed.rating() >= 2 && !self.config.show_adult {
                            continue;
                        }
                        let languages = listed.languages();
                        let text = format!("{} {}", listed.name, languages.join(" "));
                        if !filter.is_empty() && !crate::library::fold(&text).contains(&filter) {
                            continue;
                        }
                        let have = installed_ids.get(listed.id.as_str()).copied();
                        let act = ui.horizontal(|ui| draw_listed(ui, listed, &languages, have));
                        if have.is_some() {
                            draw_health(ui, self.health.get(&listed.id));
                        }
                        match act.inner {
                            Some(SourceAct::Test) => test = Some(listed.id.clone()),
                            Some(SourceAct::Install) => {
                                install = Some((repo.clone(), listed.clone()))
                            }
                            Some(SourceAct::Remove) => uninstall = Some(listed.id.clone()),
                            None => {}
                        }
                    }
                    ui.add_space(6.0);
                }
            });
        if let Some((repo, listed)) = install {
            self.busy = Some(format!("Installing {}…", listed.name));
            self.send(ctx, Job::Install(repo, listed));
        }
        if let Some(id) = test {
            self.test_source(ctx, &id);
        }
        if let Some(id) = uninstall
            && repo::valid_id(&id)
        {
            self.uninstall(&id);
        }
    }

    /// The filter, the switch for 18+ sources and reloading the lists.
    fn draw_sources_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.add(
            egui::TextEdit::singleline(&mut self.source_filter)
                .hint_text(tr("Find a source or language"))
                .desired_width(240.0),
        );
        if ui
            .checkbox(&mut self.config.show_adult, tr("Show 18+ sources"))
            .changed()
        {
            self.config.save();
        }
        if ui.button(tr("Reload lists")).clicked() {
            self.refresh_repos(ctx);
        }
        if self.repos_loading {
            ui.spinner();
        }
    }

    /// Tries an installed source from a search to a picture.
    fn test_source(&mut self, ctx: &egui::Context, id: &str) {
        let Some(source) = self.installed.iter().find(|s| s.info.id == id).cloned() else {
            return;
        };
        self.health.insert(id.into(), Health::Running);
        let settings = self.settings_of(&source);
        self.send(ctx, Job::Check { source, settings });
    }

    fn uninstall(&mut self, id: &str) {
        let _ = std::fs::remove_dir_all(repo::sources_dir().join(id));
        self.installed = installed_sources();
        if self.current.as_deref() == Some(id) {
            self.current = None;
            self.results.clear();
            self.picked = None;
        }
    }
}

enum SourceAct {
    /// Install or update.
    Install,
    Remove,
    /// Try the installed source.
    Test,
}

/// One source a repository lists, with a button to install, update or remove it.
fn draw_listed(
    ui: &mut egui::Ui,
    listed: &Listed,
    languages: &[String],
    have: Option<i64>,
) -> Option<SourceAct> {
    let mut act = None;
    match have {
        Some(version) if version >= listed.version => {
            if ui.button(tr("Remove")).clicked() {
                act = Some(SourceAct::Remove);
            }
            if ui.button(tr("Test")).clicked() {
                act = Some(SourceAct::Test);
            }
        }
        Some(_) => {
            if ui.button(tr("Update")).clicked() {
                act = Some(SourceAct::Install);
            }
        }
        None => {
            if ui.button(tr("Install")).clicked() {
                act = Some(SourceAct::Install);
            }
        }
    }
    ui.label(tr(&listed.name));
    let mut details = format!("v{}", listed.version);
    if !languages.is_empty() {
        let shown: Vec<_> = languages.iter().take(4).cloned().collect();
        details.push_str(&format!(" · {}", shown.join(", ")));
        if languages.len() > 4 {
            details.push_str(&format!(" +{}", languages.len() - 4));
        }
    }
    if listed.rating() >= 2 {
        details.push_str(" · 18+");
    }
    ui.label(egui::RichText::new(tr(details)).weak());
    act
}

/// What a health check found, a line for each step it took.
fn draw_health(ui: &mut egui::Ui, state: Option<&Health>) {
    match state {
        None => {}
        Some(Health::Running) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Trying the source…"));
            });
        }
        Some(Health::Done(report)) => {
            ui.indent("health", |ui| draw_report(ui, report));
        }
    }
}

fn draw_report(ui: &mut egui::Ui, report: &health::Report) {
    for check in &report.checks {
        let seconds = check.took.as_secs_f32();
        match &check.result {
            Ok(said) => {
                ui.label(tr(format!(
                    "✔ {}: {said} ({seconds:.1} s)",
                    check.step.label()
                )));
            }
            Err(e) => {
                let text = format!("✘ {}: {e} ({seconds:.1} s)", check.step.label());
                ui.colored_label(ui.visuals().error_fg_color, tr(text));
            }
        }
    }
    if report.healthy() {
        ui.label(egui::RichText::new(tr("The source works.")).family(crate::theme::semibold()));
    } else if report.failure().is_some() {
        ui.label(
            egui::RichText::new(tr(
                "The site may have changed. Look for an update of the source, or find the \
                 title in another source.",
            ))
            .weak(),
        );
    }
}
