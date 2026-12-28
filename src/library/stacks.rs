//! Series in the library: stacks of comics, joined names and the names a model gives.

use super::{Comic, Item, Library, LibrarySettings, Stack};
use crate::analysis::Downloadable;
use crate::lang::tr;
use crate::likeness::{self, Series};
use crate::series::{self, Asking, Named, Names, Question};
use crate::state::AppState;
use crate::translate::TranslationSettings;
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver};

/// The series whose names are written in different ways.
pub(super) fn join(comics: &[Comic]) -> HashMap<String, Named> {
    let names = comics.iter();
    series::join(names.map(|c| (c.series.as_deref(), c.title.as_str())))
}

impl Library {
    /// The series of a comic: what tells it from others, and its name if it is known.
    pub(super) fn series_of<'a>(
        &'a self,
        comic: &'a Comic,
        settings: &LibrarySettings,
    ) -> (&'a str, Option<&'a str>) {
        let names = self.names.as_ref().filter(|_| settings.model_names);
        let named = names.and_then(|names| names.get(&comic.stem));
        let joined = self.joined.get(&comic.stem);
        let joined = joined.filter(|_| settings.join_names);
        let alike = |named: &&Named| self.alike.get(&named.key);
        let joined = joined
            .filter(|_| settings.like_names)
            .and_then(|named| alike(&named))
            .or(joined);
        // Where the model changed nothing there may still be another way to write the name.
        let same = named.is_some_and(|named| series::key_of(&named.name) == comic.stem);
        let found = if same {
            joined.or(named)
        } else {
            named.or(joined)
        };
        match found {
            Some(named) => (&named.key, Some(&named.name)),
            None => (&comic.stem, comic.series.as_deref()),
        }
    }

    pub(super) fn join_names(&mut self) {
        self.take_joined(join(&self.comics));
    }

    pub(super) fn take_joined(&mut self, joined: HashMap<String, Named>) {
        self.joined = joined;
        self.changes += 1;
        self.compare_again();
    }

    pub fn compare_again(&mut self) {
        self.compare = true;
        self.comparing_failed = None;
    }

    /// Lets the small model compare the names in the background, once after each change.
    pub(super) fn compare_names(&mut self, ctx: &egui::Context, settings: &LibrarySettings) {
        if let Some(Ok(result)) = self.comparing.as_ref().map(Receiver::try_recv) {
            self.comparing = None;
            match result {
                Ok(alike) => self.take_alike(&alike),
                Err(message) => self.comparing_failed = Some(message),
            }
        }
        let on = settings.stacks && settings.join_names && settings.like_names;
        if !on || !self.compare || self.comparing.is_some() || self.comics.is_empty() {
            return;
        }
        if !Downloadable::SeriesNames.is_installed() {
            return;
        }
        self.compare = false;
        let mut all: HashMap<&str, Series> = HashMap::new();
        for comic in &self.comics {
            if let Some(named) = self.joined.get(&comic.stem) {
                let series = all.entry(&named.key).or_insert_with(|| Series {
                    key: named.key.clone(),
                    name: named.name.clone(),
                    comics: 0,
                });
                series.comics += 1;
            }
        }
        let mut all: Vec<Series> = all.into_values().collect();
        all.sort_by(|a, b| a.key.cmp(&b.key));
        let (done, comparing) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let store = AppState::path().with_file_name("series-vectors.bin");
            let _ = done.send(likeness::find(&all, &store));
            ctx.request_repaint();
        });
        self.comparing = Some(comparing);
    }

    fn take_alike(&mut self, pairs: &[(String, String)]) {
        self.changes += 1;
        self.alike.clear();
        let names: HashMap<&str, &Named> =
            self.joined.values().map(|n| (n.key.as_str(), n)).collect();
        for (from, to) in pairs {
            // The other one may itself have been put with a third.
            let to = match self.alike.get(to) {
                Some(named) => named.clone(),
                None => match names.get(to.as_str()) {
                    Some(named) => (*named).clone(),
                    None => continue,
                },
            };
            if to.key == *from {
                continue;
            }
            for named in self.alike.values_mut().filter(|named| named.key == *from) {
                *named = to.clone();
            }
            self.alike.insert(from.clone(), to);
        }
    }

    /// How the small model is getting on.
    pub fn draw_comparing(&mut self, ui: &mut egui::Ui) {
        if let Some(message) = &self.comparing_failed {
            ui.colored_label(ui.visuals().error_fg_color, tr(message));
        } else if self.comparing.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Comparing names..."));
            });
        } else if self.compare {
            ui.label(tr("Names are compared when the library is open."));
        } else {
            let joined = match self.alike.len() {
                0 => "No more series were joined.".to_owned(),
                1 => "1 more comic joined a series.".to_owned(),
                many => format!("{many} more comics joined a series."),
            };
            ui.label(tr(joined));
        }
    }

    /// Puts the comics of a series on a stack, or lists only those of the stack that is open.
    /// What is typed into the filter is looked for in single comics.
    pub(super) fn stacked(
        &self,
        mut items: Vec<Item>,
        settings: &LibrarySettings,
        searching: bool,
    ) -> Vec<Item> {
        let key_of = |item: &Item| match item {
            Item::Comic { index, .. } => Some(self.series_of(&self.comics[*index], settings)),
            _ => None,
        };
        if let Some(open) = &self.stack {
            items.retain(|item| key_of(item).is_some_and(|(key, _)| key == open));
            // Read from the first issue on, also where the names go from Z to A.
            if settings.order.is_by_name() {
                items.sort_by_cached_key(|item| match item {
                    Item::Comic { index, .. } => Some(self.issue_of(*index)),
                    _ => None,
                });
            }
            return items;
        }
        if !settings.has_stacks() || searching {
            return items;
        }
        let mut stacks: HashMap<&str, Stack> = HashMap::new();
        for item in &items {
            let Item::Comic {
                index, progress, ..
            } = item
            else {
                continue;
            };
            let (key, name) = self.series_of(&self.comics[*index], settings);
            let stack = stacks.entry(key).or_insert_with(|| Stack {
                key: key.to_owned(),
                name: String::new(),
                comics: Vec::new(),
                finished: 0,
                started: 0,
                read: 0.0,
            });
            if stack.name.is_empty() {
                name.unwrap_or_default().clone_into(&mut stack.name);
            }
            // A copy in the same folder; it comes right after.
            if stack.comics.last() == Some(index) {
                continue;
            }
            stack.comics.push(*index);
            let read = progress.unwrap_or(0.0);
            stack.finished += usize::from(read >= 1.0);
            stack.started += usize::from(read > 0.0 && read < 1.0);
            stack.read += read;
        }
        // Equal titles without a number are no series.
        stacks.retain(|_, stack| stack.comics.len() > 1 && !stack.name.is_empty());
        if settings.order.is_by_name() {
            // The first issue lies on top.
            for stack in stacks.values_mut() {
                (stack.comics).sort_by_cached_key(|index| self.issue_of(*index));
            }
        }
        let mut sheet: Vec<Item> = Vec::new();
        let mut laid: HashSet<&str> = HashSet::new();
        for item in &items {
            let Some((key, _)) = key_of(item) else {
                continue;
            };
            match stacks.get(key) {
                None => sheet.push(item.clone()),
                // It lies where the first of its comics would.
                Some(stack) if laid.insert(key) => {
                    let mut stack = stack.clone();
                    stack.read /= stack.comics.len() as f32;
                    sheet.push(Item::Stack(stack));
                }
                Some(_) => {}
            }
        }
        if settings.order.is_by_name() {
            sheet.sort_by(|a, b| settings.order.compare(self.name_of(a), self.name_of(b)));
        }
        sheet
    }

    pub(super) fn issue_of(&self, index: usize) -> series::order::Issue {
        let comic = &self.comics[index];
        series::order::issue_of(&comic.title, comic.series.as_deref())
    }

    fn name_of<'a>(&'a self, item: &'a Item) -> &'a str {
        match item {
            Item::Folder(folder) => &folder.name,
            Item::Stack(stack) => &stack.name,
            Item::Comic { index, .. } => &self.comics[*index].title,
        }
    }

    /// Leaves the stack when the comic that is being read is not on it, or when it is gone.
    pub(super) fn look_for_stack(&mut self, settings: &LibrarySettings) {
        if self.scanning.is_some() {
            return;
        }
        let Some(open) = &self.stack else { return };
        let mut on_it = self
            .comics
            .iter()
            .filter(|comic| self.series_of(comic, settings).0 == open)
            .peekable();
        let there = on_it.peek().is_some();
        let found = match &self.find {
            Some(path) => {
                on_it.any(|c| c.path == *path || c.copies.iter().any(|(copy, _)| copy == path))
            }
            None => true,
        };
        if !settings.has_stacks() || !there || !found {
            self.stack = None;
        }
    }

    pub(super) fn open_stack(&mut self, key: String) {
        self.stack = Some(key);
        self.selected = 0;
        self.scroll_to_selected = true;
    }

    pub(super) fn names(&mut self) -> &mut Names {
        if self.names.is_none() {
            self.changes += 1;
        }
        self.names.get_or_insert_with(Names::load)
    }

    /// The names a model has not been asked about, one for each series and single comic.
    fn questions(&mut self) -> Vec<Question> {
        self.names();
        let mut seen = HashSet::new();
        let names = self.names.as_ref();
        let new = self.comics.iter().filter(|comic| {
            names.is_none_or(|names| names.get(&comic.stem).is_none())
                && seen.insert(comic.stem.as_str())
        });
        new.map(|comic| Question {
            stem: comic.stem.clone(),
            name: comic.series.clone().unwrap_or_else(|| comic.title.clone()),
        })
        .collect()
    }

    pub(super) fn take_names(&mut self) {
        let Some(mut asking) = self.asking.take() else {
            return;
        };
        self.changes += 1;
        match asking.take(self.names()) {
            Ok(true) => self.asking = Some(asking),
            Ok(false) => {}
            Err(message) => self.asking_failed = Some(message),
        }
    }

    /// The button that sends the file names to the model, and how far it is.
    pub fn draw_asking(
        &mut self,
        ui: &mut egui::Ui,
        settings: &LibrarySettings,
        translation: &TranslationSettings,
    ) {
        self.take_names();
        if let Some(asking) = &self.asking {
            let mut stop = false;
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr(format!(
                    "{} of {} names sorted",
                    asking.done, asking.total
                )));
                stop = ui.button(tr("Stop")).clicked();
            });
            if stop {
                self.asking = None;
            }
            return;
        }
        let questions = self.questions();
        ui.horizontal_wrapped(|ui| {
            if self.comics.is_empty() {
                ui.label(tr(
                    "Open the library once, then the model can be asked here.",
                ));
            } else if questions.is_empty() {
                ui.label(tr("The model has sorted all names."));
            } else {
                let label = format!("Send {} names to the model", questions.len());
                if ui.button(tr(label)).clicked() {
                    self.asking_failed = None;
                    let (who, model) = (settings.namer, settings.namer_model.trim().to_owned());
                    let translation = translation.clone();
                    let ask = move |prompt: &str| series::ask(who, &model, &translation, prompt);
                    self.asking = Some(Asking::start(ui.ctx(), questions, ask));
                }
            }
            if !self.names().is_empty() && ui.button(tr("Forget its names")).clicked() {
                self.names().forget();
                self.changes += 1;
            }
        });
        if let Some(message) = &self.asking_failed {
            ui.colored_label(ui.visuals().error_fg_color, tr(message));
        }
    }
}
