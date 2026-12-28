//! The styles on the sheet with the looks: whole looks to put on with one click, those the
//! reader keeps, and which comics a look is for.

use super::CbzApp;
use super::look::{COVERS, Sizes, Tile};
use super::losing::Lost;
use crate::colorfilter::ColorFilter;
use crate::find::Look;
use crate::history::series_of;
use crate::identity::comic_id;
use crate::lang::tr;
use crate::styles::{Own, Parts, Place, Scope, ready};
use crate::theme;
use egui::{Vec2, vec2};
use std::path::Path;

const GAP: f32 = 8.0;
/// Room for a name and what is in the style.
const NAME: f32 = 36.0;
const LONGEST_NAME: usize = 40;

impl CbzApp {
    /// The places whose look a comic can have, from its own to that of its series.
    pub(super) fn places_of(path: &Path) -> Vec<Place> {
        let comic = Place::Comic(comic_id(path));
        let series = series_of(path).map(|key| Place::Series {
            folder: path.parent().unwrap_or(Path::new("")).to_owned(),
            key,
        });
        std::iter::once(comic).chain(series).collect()
    }

    pub(super) fn parts_of(&self, style: usize) -> Option<Parts> {
        let ready = ready();
        let own = &self.settings.wardrobe.own;
        match ready.get(style) {
            Some((_, parts)) => Some(*parts),
            None => own.get(style - ready.len()).map(|own| own.parts),
        }
    }

    pub(super) fn name_of_style(&self, style: usize) -> String {
        let ready = ready();
        if let Some((name, _)) = ready.get(style) {
            return tr(*name);
        }
        let own = self.settings.wardrobe.own.get(style - ready.len());
        let name = own.map(|own| own.name.trim()).unwrap_or_default();
        if name.is_empty() {
            tr("My style")
        } else {
            name.to_owned()
        }
    }

    /// The style that is on, unless something was changed since.
    pub(super) fn style_now(&self) -> Option<usize> {
        let now = Parts::of(&self.settings);
        let count = ready().len() + self.settings.wardrobe.own.len();
        (0..count).find(|style| self.parts_of(*style) == Some(now))
    }

    pub(super) fn wear_style(&mut self, style: usize) {
        if let Some(parts) = self.parts_of(style) {
            parts.put(&mut self.settings);
        }
    }

    /// What is in a style, in words.
    pub(super) fn contents_of(&self, style: usize) -> String {
        let Some(parts) = self.parts_of(style) else {
            return String::new();
        };
        let filter = parts.filter.map(|(filter, _)| Look::Filter(filter));
        let looks = [
            (parts.dim > 0.0).then_some(Look::Night),
            (parts.warmth > 0.0).then_some(Look::Warm),
            filter,
            parts.clean.contains(&true).then_some(Look::CleanScan),
            parts.sharper.then_some(Look::Sharper),
            parts.colored.then_some(Look::Colored),
            parts.covering.map(|_| Look::Covered),
            parts.depth.map(|_| Look::Depth),
            parts.foil.map(|_| Look::Foil),
            parts.paper.then_some(Look::PaperPages),
        ];
        let names = looks.into_iter().flatten().map(|look| self.name_of(look));
        let names: Vec<String> = names.collect();
        if names.is_empty() {
            return tr("No effects");
        }
        names.join(", ")
    }

    /// The pictures of what the look is made of that is on.
    fn tiles_on(&self) -> Vec<Tile> {
        let looks = [
            Look::CleanScan,
            Look::Sharper,
            Look::Colored,
            Look::Depth,
            Look::Foil,
            Look::PaperPages,
        ];
        let filter = Look::Filter(self.settings.color_filter);
        let first = [Look::Night, Look::Warm, filter].map(Tile::Look);
        let all = first.into_iter().chain(COVERS).chain(looks.map(Tile::Look));
        // Without a filter there is no strength of one either.
        let none = Tile::Look(Look::Filter(ColorFilter::Off));
        all.filter(|tile| *tile != none && self.is_tile_on(*tile))
            .collect()
    }

    pub(super) fn draw_styles(
        &mut self,
        ui: &mut egui::Ui,
        sizes: Sizes,
        before: Option<(Tile, f64)>,
    ) {
        // Large enough to choose by.
        let columns = if sizes.is_wide() { 3 } else { 2 };
        let width = ui.available_width() - 4.0 - GAP * (columns - 1) as f32;
        let width = (width / columns as f32).floor();
        let picture = vec2(width, (width * 0.62).floor());
        let count = ready().len() + self.settings.wardrobe.own.len();
        let styles: Vec<usize> = (0..count).collect();
        for row in styles.chunks(columns) {
            ui.horizontal_top(|ui| {
                for style in row {
                    self.look_tile(ui, Tile::Style(*style), picture, NAME, before);
                }
            });
        }
        self.draw_style_now(ui);
        ui.add_space(8.0);
        self.draw_scope(ui);
        ui.add_space(8.0);
        self.draw_made_of(ui, sizes, before);
    }

    /// Keeping, naming and deleting the look that is on.
    fn draw_style_now(&mut self, ui: &mut egui::Ui) {
        let ready = ready().len();
        let ctx = ui.ctx().clone();
        let now = self.style_now();
        if now.is_some() {
            self.looks.style = now;
        }
        if let Some(style) = now {
            let Some(own) = style.checked_sub(ready) else {
                return;
            };
            ui.horizontal_wrapped(|ui| {
                let id = egui::Id::unique("style_name");
                ui.label(tr("Name"));
                let name = &mut self.settings.wardrobe.own[own].name;
                let field = egui::TextEdit::singleline(name)
                    .id(id)
                    .char_limit(LONGEST_NAME)
                    .desired_width(200.0);
                let field = ui.add(field);
                if std::mem::take(&mut self.looks.name_it) {
                    field.request_focus();
                    // The name it got is written over at once.
                    let all = egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(name.chars().count()),
                    );
                    let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
                    state.cursor.set_char_range(Some(all));
                    state.store(&ctx, id);
                }
                if ui.button(tr("Delete the style")).clicked() {
                    let text = format!("{} was deleted.", self.name_of_style(style));
                    let gone = self.settings.wardrobe.own.remove(own);
                    self.looks.style = None;
                    self.offer_undo(&ctx, text, Lost::Style(own, gone));
                }
            });
            return;
        }
        let base = self
            .looks
            .style
            .filter(|style| self.parts_of(*style).is_some());
        ui.horizontal_wrapped(|ui| {
            let save = egui::Button::new(tr("Save as my style")).selected(true);
            if ui.add(save).clicked() {
                self.save_style();
            }
            let Some(base) = base else { return };
            let name = self.name_of_style(base);
            if let Some(own) = base.checked_sub(ready)
                && ui
                    .button(tr(format!("Change \"{name}\" to this")))
                    .clicked()
            {
                self.settings.wardrobe.own[own].parts = Parts::of(&self.settings);
            }
            if ui.button(tr(format!("Back to \"{name}\""))).clicked() {
                self.wear_style(base);
            }
        });
    }

    fn save_style(&mut self) {
        let parts = Parts::of(&self.settings);
        let own = &mut self.settings.wardrobe.own;
        let first = tr("My style");
        let taken = |name: &str| own.iter().any(|own| own.name == name);
        let mut name = first.clone();
        for number in 2.. {
            if !taken(&name) {
                break;
            }
            name = format!("{first} {number}");
        }
        own.push(Own { name, parts });
        self.looks.name_it = true;
    }

    /// Which comics the look is for.
    fn draw_scope(&mut self, ui: &mut egui::Ui) {
        // Nothing is noted of a comic that is read incognito.
        let Some(path) = self.book.path.as_deref().filter(|_| !self.incognito.comic) else {
            return;
        };
        let places = Self::places_of(path);
        let mut scope = self.settings.wardrobe.scope();
        let mut choices = vec![(
            Scope::Comic,
            tr("This comic"),
            tr("Only this comic looks so. All others stay as they are"),
        )];
        if places.len() > 1 {
            choices.push((
                Scope::Series,
                tr("This series"),
                tr("All comics of this series in the folder look so"),
            ));
        }
        choices.push((
            Scope::Everywhere,
            tr("Everywhere"),
            tr("All comics look so, apart from those with a look of their own"),
        ));
        theme::strong(ui, tr("Where to use this look"));
        if theme::segments(ui, &mut scope, choices) {
            let place = match scope {
                Scope::Comic => places.first(),
                Scope::Series => places.get(1),
                Scope::Everywhere => None,
            };
            self.settings.wear_in(place, &places);
        }
    }

    fn draw_made_of(&mut self, ui: &mut egui::Ui, sizes: Sizes, before: Option<(Tile, f64)>) {
        let picture: Vec2 = sizes.picture;
        let tiles = self.tiles_on();
        if !tiles.is_empty() {
            theme::strong(ui, tr("What it is made of"));
        }
        for row in tiles.chunks(3) {
            ui.horizontal_top(|ui| {
                for tile in row {
                    self.look_tile(ui, *tile, picture, sizes.name, before);
                }
            });
        }
        if ui.button(tr("Choose effects")).clicked() {
            self.settings.wardrobe.open = false;
        }
    }
}
