//! One way to choose a model everywhere: a name, and a list that tells of each model how good
//! and fast it is, how large, and whether it is there already.

use super::CbzApp;
use super::translation_ways::name_and_about;
use crate::analysis::Downloadable;
use crate::lang::tr;
use crate::panels::DetectorKind;
use crate::ratings;
use crate::translate::Reader;
use egui::Ui;

/// How wide the names before the lists and fields are, for those to stand below each other.
const NAMES: f32 = 112.0;

/// With less room than this, the lists and fields go below their names.
const NARROW: f32 = 250.0;

/// Longer lists leave their notes to a tooltip.
const FEW: usize = 5;

/// A line of a list of models, all of it in the reader's language.
pub(super) struct Line<T> {
    pub value: T,
    pub name: String,
    /// Quality, speed, size: the short things.
    pub facts: Vec<String>,
    /// A sentence or two; may be empty.
    pub note: String,
    /// What this line and those after it have in common.
    pub heading: Option<String>,
}

impl<T> Line<T> {
    /// From a label such as "NLLB-200 (910 MB, 200 languages)".
    pub fn new(value: T, label: &str) -> Self {
        let label = tr(label);
        let (name, about) = name_and_about(&label);
        Self {
            value,
            name: name.to_owned(),
            facts: Vec::from_iter((!about.is_empty()).then(|| about.to_owned())),
            note: String::new(),
            heading: None,
        }
    }

    pub fn fact(mut self, fact: String) -> Self {
        self.facts.push(fact);
        self
    }

    pub fn note(mut self, note: &str) -> Self {
        if !note.is_empty() {
            self.note = tr(note);
        }
        self
    }

    /// Says so where the model is on the computer.
    pub fn is_here(self, item: Downloadable) -> Self {
        if item.is_installed() {
            self.fact(tr("downloaded"))
        } else {
            self
        }
    }
}

/// A name, and what is set beside it.
pub(super) fn row<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    if ui.available_width() < NARROW {
        ui.label(tr(name));
        return ui.horizontal(add).inner;
    }
    ui.horizontal(|ui| {
        let start = ui.cursor().left();
        ui.label(tr(name));
        ui.add_space((start + NAMES - ui.cursor().left()).max(0.0));
        add(ui)
    })
    .inner
}

/// A list of models as wide as there is room. Says whether another one was chosen.
pub(super) fn choose<T: PartialEq>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    lines: Vec<Line<T>>,
) -> bool {
    let chosen = lines.iter().find(|line| line.value == *value);
    let shown = chosen.map(|line| line.name.clone()).unwrap_or_default();
    let few = lines.len() <= FEW;
    let mut changed = false;
    let width = ui.available_width();
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .height(crate::theme::room(ui.ctx()).height() * 0.8)
        .truncate()
        .selected_text(shown)
        .show_ui(ui, |ui| {
            ui.set_width(width.max(if few { 330.0 } else { 420.0 }));
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            for line in lines {
                if let Some(heading) = line.heading.clone() {
                    crate::theme::strong(ui, heading);
                }
                let on = line.value == *value;
                let button = ui.add(egui::Button::selectable(on, text_of(ui, &line, on, few)));
                let clicked = button.clicked();
                if !few && !line.note.is_empty() {
                    button.on_hover_text(line.note);
                }
                if clicked && !on {
                    *value = line.value;
                    changed = true;
                }
            }
        });
    changed
}

fn text_of<T>(ui: &Ui, line: &Line<T>, on: bool, with_note: bool) -> egui::text::LayoutJob {
    let colors = crate::theme::of(ui.visuals());
    let (ink, quiet) = if on {
        (colors.on_chosen, colors.on_chosen)
    } else {
        (colors.text, colors.quiet)
    };
    let mut text = egui::text::LayoutJob::default();
    let mut add = |words: &str, size, color| {
        let font = egui::FontId::proportional(size);
        text.append(words, 0.0, egui::TextFormat::simple(font, color));
    };
    add(&line.name, 14.0, ink);
    if !line.facts.is_empty() {
        add(&format!("\n{}", line.facts.join("  ·  ")), 12.0, ink);
    }
    if with_note && !line.note.is_empty() {
        add(&format!("\n{}", line.note), 12.0, quiet);
    }
    text
}

/// What is told of the chosen one below the list.
pub(super) fn facts_below(ui: &mut Ui, facts: &[String]) {
    if !facts.is_empty() {
        ui.label(egui::RichText::new(facts.join("  ·  ")).small().weak());
    }
}

/// The services and servers with a model that sees pictures or answers questions.
pub(super) fn services() -> Vec<Line<Reader>> {
    let services = Reader::ALL.into_iter().filter(|r| r.has_model());
    services
        .map(|reader| Line::new(reader, reader.label()).fact(ratings::of_reader(reader).text()))
        .collect()
}

/// The finders of panels, rated for manga or western comics.
pub(super) fn finders(manga: bool) -> Vec<Line<DetectorKind>> {
    let comics = if manga { "Manga" } else { "Western comics" };
    let line = |kind: DetectorKind| {
        let mut line = Line::new(kind, kind.label()).note(kind.description());
        if let Some(rating) = ratings::of_finder(kind, manga) {
            line = line.fact(rating.text());
        }
        match kind.pack() {
            Some(pack) if pack.is_installed() => line.fact(tr("downloaded")),
            Some(pack) => line.fact(format!("{} MB", pack.megabytes())),
            None => line,
        }
    };
    let mut lines = Vec::from(DetectorKind::ALL.map(line));
    lines[0].heading = Some(tr(comics));
    lines
}

impl CbzApp {
    /// One download of many of a kind, such as a voice for each language. The first one of
    /// `wanted` that is missing is offered until the reader picks another.
    pub(super) fn draw_pack_choice(
        &mut self,
        ui: &mut Ui,
        id: &str,
        name: &str,
        packs: Vec<(String, Downloadable)>,
        wanted: &[Downloadable],
    ) {
        let kept = egui::Id::unique(id);
        let picked: Option<Downloadable> = ui.data(|d| d.get_temp(kept));
        let missing = wanted.iter().find(|item| !item.is_installed());
        let Some(mut item) = picked
            .filter(|item| packs.iter().any(|(_, pack)| pack == item))
            .or(missing.or(wanted.first()).copied())
            .or(packs.first().map(|(_, item)| *item))
        else {
            return;
        };
        let lines = packs.into_iter().map(|(name, pack)| Line {
            value: pack,
            name,
            facts: vec![if pack.is_installed() {
                tr("downloaded")
            } else {
                format!("{} MB", pack.megabytes())
            }],
            note: String::new(),
            heading: None,
        });
        let lines = lines.collect();
        if row(ui, name, |ui| choose(ui, id, &mut item, lines)) {
            ui.data_mut(|d| d.insert_temp(kept, item));
        }
        if item.is_installed() {
            facts_below(ui, &[tr("Downloaded")]);
        } else {
            self.draw_download_button(ui, item);
        }
    }
}
