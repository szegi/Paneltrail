//! The two menus of the library, with a drawing for everything they offer.

use super::settings::names_of;
use super::shelf::printable;
use super::{HEIGHTS, Library, LibrarySettings, Order, Outcome};
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::theme;
use crate::tiles::{Pen, Tile, WindowSign, rows_of_tiles, tile, tile_menu, window_buttons};
use egui::{Stroke, StrokeKind, vec2};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Covers,
    List,
    Order(Order),
    AllAtOnce,
    ByFolder,
    Stacks,
}

impl View {
    /// Its name, what one sees then, and more about it.
    fn words(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Order(order) => {
                let gives = match order {
                    Order::Name => "From A to Z, issues by their number",
                    Order::NameBack => "From Z to A, stacks keep issue 1 on top",
                    Order::Newest => "The files that came last are at the top",
                    Order::LastRead => "What you read last is at the top",
                    Order::Kind | Order::KindBack => "By the ending of the file name",
                    Order::Largest | Order::Smallest => "By how large the files are",
                    Order::Changed | Order::ChangedBack => "By the date of the files",
                };
                (order.label(), gives, "")
            }
            Self::Covers => ("Covers", "Every comic with its first page", ""),
            Self::List => (
                "List of files",
                "Name, type, size and date in rows",
                "Every file in a row of its own. A click on a heading sorts by it",
            ),
            Self::AllAtOnce => (
                "All comics at once",
                "One sheet with every cover",
                "All comics at once, whatever folder they are in",
            ),
            Self::ByFolder => (
                "Folder by folder",
                "As they lie on the disk",
                "Folder by folder; Esc or Backspace goes one up",
            ),
            Self::Stacks => (
                "Series on stacks",
                "One cover for a whole series",
                "The comics of a series lie on one stack",
            ),
        }
    }

    fn draw(self, pen: &Pen<'_>) {
        let accent = pen.colors.accent;
        match self {
            Self::Order(order @ (Order::Name | Order::NameBack)) => {
                let letters = if order == Order::Name {
                    ["A", "B", "C"]
                } else {
                    ["Z", "Y", "X"]
                };
                for (i, letter) in letters.into_iter().enumerate() {
                    let x = 20.0 + 42.0 * i as f32;
                    pen.sheet(pen.area(x, 10.0, 36.0, 52.0));
                    let color = if i == 0 { accent } else { pen.colors.text };
                    let font = egui::FontId::new(24.0, theme::semibold());
                    let middle = pen.at(x + 18.0, 36.0);
                    let align = egui::Align2::CENTER_CENTER;
                    pen.painter.text(middle, align, letter, font, color);
                }
            }
            Self::Covers => {
                for (x, color) in [(20.0, accent), (62.0, pen.soft()), (104.0, pen.soft())] {
                    pen.cover(x, 10.0, color);
                }
            }
            Self::List => {
                pen.sheet(pen.area(16.0, 6.0, 128.0, 60.0));
                for i in 0..4 {
                    let y = 12.0 + 13.0 * i as f32;
                    let color = if i == 0 { accent } else { pen.soft() };
                    pen.fill(pen.area(22.0, y, 7.0, 9.0), color);
                    let long = [58.0, 46.0, 64.0, 52.0][i];
                    pen.fill(pen.area(34.0, y + 2.5, long, 4.0), pen.colors.text);
                    pen.fill(pen.area(106.0, y + 2.5, 12.0, 4.0), pen.soft());
                    pen.fill(pen.area(123.0, y + 2.5, 15.0, 4.0), pen.soft());
                }
            }
            // The headings of a list give these.
            Self::Order(order) if !Order::ALL.contains(&order) => {
                let up = matches!(order, Order::Kind | Order::Smallest | Order::ChangedBack);
                for i in 0..4 {
                    let long = 24.0 + 22.0 * if up { i } else { 3 - i } as f32;
                    let color = if i == 0 { accent } else { pen.soft() };
                    pen.fill(pen.area(35.0, 8.0 + 15.0 * i as f32, long, 10.0), color);
                }
            }
            Self::Order(Order::Newest) => {
                pen.cover(20.0, 10.0, accent);
                pen.cover(62.0, 10.0, pen.soft());
                pen.cover(104.0, 10.0, pen.soft());
                pen.badge(56.0, 14.0, true);
            }
            Self::Order(_) => {
                for (x, color) in [(20.0, accent), (62.0, pen.soft()), (104.0, pen.soft())] {
                    pen.cover(x, 10.0, color);
                }
                // A ribbon that hangs out of the first one.
                let ribbon = pen.colors.text;
                pen.fill(pen.area(40.0, 5.0, 9.0, 24.0), ribbon);
                pen.shape(&[(40.0, 29.0), (49.0, 29.0), (40.0, 36.0)], ribbon);
                pen.shape(&[(40.0, 29.0), (49.0, 29.0), (49.0, 36.0)], ribbon);
            }
            Self::AllAtOnce => {
                for i in 0..10 {
                    let (x, y) = ((i % 5) as f32, (i / 5) as f32);
                    let color = if i == 0 { accent } else { pen.soft() };
                    let place = pen.area(19.0 + 25.0 * x, 6.0 + 32.0 * y, 20.0, 28.0);
                    pen.sheet(place);
                    pen.fill(place.shrink(3.0), color);
                }
            }
            Self::ByFolder => {
                pen.folder(16.0, 16.0, accent);
                pen.folder(88.0, 16.0, pen.soft());
            }
            Self::Stacks => {
                for i in (0..3).rev() {
                    let by = 8.0 * i as f32;
                    let color = if i == 0 { accent } else { pen.soft() };
                    pen.cover(52.0 + by, 14.0 - by * 0.6, color);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rest {
    AddFolders,
    LookForNew,
    #[cfg(feature = "online")]
    Online,
    Devices,
    Incognito,
    StopShowing,
}

impl Rest {
    fn draw(self, pen: &Pen<'_>) {
        let accent = pen.colors.accent;
        let made = Stroke::new(2.5, accent);
        match self {
            Self::AddFolders => {
                pen.folder(52.0, 16.0, pen.soft());
                pen.badge(108.0, 54.0, true);
            }
            Self::StopShowing => {
                pen.folder(52.0, 16.0, pen.soft());
                pen.badge(108.0, 54.0, false);
            }
            Self::LookForNew => {
                for i in 0..3 {
                    pen.cover(20.0 + 42.0 * i as f32, 8.0, pen.soft());
                }
                let lens = pen.at(92.0, 34.0);
                let glass = pen.colors.surface;
                pen.painter
                    .circle(lens, 17.0, glass, Stroke::new(3.0, accent));
                pen.line(&[(104.0, 46.0), (120.0, 62.0)], Stroke::new(5.0, accent));
                pen.plus(92.0, 34.0, pen.colors.text);
            }
            #[cfg(feature = "online")]
            Self::Online => {
                pen.globe(48.0, 36.0);
                pen.arrow(84.0, 100.0, 36.0);
                pen.cover(108.0, 10.0, accent);
            }
            Self::Devices => {
                pen.sheet(pen.area(10.0, 10.0, 70.0, 44.0));
                pen.fill(pen.area(16.0, 16.0, 58.0, 32.0), pen.soft());
                pen.line(&[(30.0, 62.0), (60.0, 62.0)], pen.ink());
                pen.arrow(88.0, 104.0, 36.0);
                let phone = pen.area(114.0, 6.0, 34.0, 60.0);
                let fill = pen.colors.surface;
                pen.painter.rect(phone, 5.0, fill, made, StrokeKind::Inside);
                pen.fill(pen.area(120.0, 14.0, 22.0, 40.0), accent);
            }
            Self::Incognito => {
                // A hat and glasses.
                let ink = pen.colors.text;
                pen.shape(
                    &[(62.0, 8.0), (98.0, 8.0), (106.0, 30.0), (54.0, 30.0)],
                    ink,
                );
                pen.fill(pen.area(40.0, 30.0, 80.0, 5.0), ink);
                for x in [64.0, 96.0] {
                    let middle = pen.at(x, 52.0);
                    pen.painter
                        .circle(middle, 11.0, pen.colors.surface, Stroke::new(3.0, accent));
                }
                pen.line(&[(75.0, 50.0), (85.0, 50.0)], Stroke::new(3.0, accent));
            }
        }
    }
}

impl Library {
    /// The order, whether folders and series lie together, and the size of the covers.
    pub(super) fn draw_view_menu(&mut self, ui: &mut egui::Ui, settings: &mut LibrarySettings) {
        tile_menu(ui, 4, |ui, columns| {
            let kinds = [View::Covers, View::List];
            let picked = rows_of_tiles(ui, columns, &kinds, |ui, view| {
                view_tile(ui, view, settings.list == (view == View::List), true)
            });
            if let Some(view) = picked
                && settings.list != (view == View::List)
            {
                settings.list = !settings.list;
                // The chosen comic stays in view.
                self.find = self.picked.take();
                self.scroll_to_selected = true;
            }
            ui.add_space(4.0);
            theme::strong(ui, tr("Order"));
            let mut orders = Order::ALL.map(View::Order).to_vec();
            if !Order::ALL.contains(&settings.order) {
                orders.push(View::Order(settings.order));
            }
            let picked = rows_of_tiles(ui, columns, &orders, |ui, view| {
                view_tile(ui, view, view == View::Order(settings.order), true)
            });
            if let Some(View::Order(order)) = picked
                && settings.order != order
            {
                settings.order = order;
                self.start_at_the_top();
            }
            ui.add_space(4.0);
            theme::strong(ui, tr("Folders and series"));
            let places = [View::AllAtOnce, View::ByFolder, View::Stacks];
            let picked = rows_of_tiles(ui, columns, &places, |ui, view| {
                let on = match view {
                    View::Stacks => settings.stacks,
                    _ => settings.by_folder == (view == View::ByFolder),
                };
                // Every file has its own row in a list.
                view_tile(ui, view, on, view != View::Stacks || !settings.list)
            });
            match picked {
                Some(View::Stacks) => {
                    settings.stacks = !settings.stacks;
                    self.stack = None;
                    self.start_at_the_top();
                }
                Some(view) if settings.by_folder != (view == View::ByFolder) => {
                    settings.by_folder = view == View::ByFolder;
                    self.go_to(PathBuf::new());
                }
                _ => {}
            }
            if !settings.list {
                ui.add_space(4.0);
                theme::strong(ui, tr("Size of the covers"));
                draw_size(ui, settings);
            }
        });
    }

    fn start_at_the_top(&mut self) {
        self.selected = 0;
        self.scroll_to_selected = true;
    }

    /// The folders, reading elsewhere, and the windows of the program.
    pub(super) fn draw_rest(
        &self,
        ui: &mut egui::Ui,
        settings: &LibrarySettings,
        outcome: &mut Outcome,
    ) {
        let mut offers = vec![Rest::AddFolders];
        let has_folders = !settings.folders.is_empty();
        if has_folders {
            offers.push(Rest::LookForNew);
        }
        #[cfg(feature = "online")]
        if !crate::lock::is_locked() {
            offers.push(Rest::Online);
        }
        if has_folders {
            offers.push(Rest::Devices);
        }
        offers.push(Rest::Incognito);
        // Last, and by a name that nobody takes for deleting comics.
        if has_folders {
            offers.push(Rest::StopShowing);
        }
        tile_menu(ui, 3, |ui, columns| {
            let picked = rows_of_tiles(ui, columns, &offers, |ui, rest| {
                self.rest_tile(ui, rest, settings, outcome)
            });
            match picked {
                Some(Rest::AddFolders) => outcome.add_folders = true,
                Some(Rest::LookForNew) => outcome.refresh = true,
                #[cfg(feature = "online")]
                Some(Rest::Online) => outcome.online = true,
                Some(Rest::Devices) => outcome.key = Some(Action::ToggleDevices),
                Some(Rest::Incognito) => outcome.key = Some(Action::Incognito),
                Some(Rest::StopShowing) => {
                    // Of several, the menu beside it names them.
                    if let [only] = &settings.folders[..] {
                        outcome.remove_folder = Some(only.clone());
                    }
                }
                None => {}
            }
            ui.separator();
            let window = window_buttons(ui, true);
            match window {
                Some(WindowSign::About) => outcome.about = true,
                Some(window) => outcome.key = window.action(),
                None => {}
            }
            let names_folders = picked == Some(Rest::StopShowing) && settings.folders.len() > 1;
            if window.is_some() || picked.is_some() && !names_folders {
                ui.close();
            }
        });
    }

    fn rest_tile(
        &self,
        ui: &mut egui::Ui,
        rest: Rest,
        settings: &LibrarySettings,
        outcome: &mut Outcome,
    ) -> egui::Response {
        let mut on = false;
        let mut key = None;
        let mut how = String::new();
        let (name, gives) = match rest {
            Rest::AddFolders => (
                tr("Add folders..."),
                "Their comics, and those in the folders inside",
            ),
            Rest::LookForNew => {
                key = Some("F5".to_owned());
                (tr("Look for new"), "Comics that came to your folders since")
            }
            #[cfg(feature = "online")]
            Rest::Online => {
                how = tr(
                    "Find comics through Aidoku sources from repositories you add, \
                          and save chapters here to read",
                );
                (tr(online_label()), "Comics from websites")
            }
            Rest::Devices => {
                key = Some(hotkeys::primary_label(Action::ToggleDevices));
                (
                    tr("Other devices..."),
                    "Read on a phone, tablet or TV at home",
                )
            }
            Rest::Incognito => {
                key = Some(hotkeys::primary_label(Action::Incognito));
                on = self.incognito;
                (tr("Incognito"), "Stays out of the history and the stats")
            }
            Rest::StopShowing => {
                if let [only] = &settings.folders[..] {
                    how = printable(ui.ctx(), &only.display().to_string());
                }
                (
                    tr("Stop showing"),
                    "Takes a folder off the list, the files stay",
                )
            }
        };
        let look = Tile {
            name,
            gives: tr(gives),
            key,
            enabled: true,
            on,
        };
        let mut response = tile(ui, look, |pen| rest.draw(pen));
        if rest == Rest::StopShowing && settings.folders.len() > 1 {
            egui::containers::menu::SubMenu::new().show(ui, &response, |ui| {
                for (folder, name) in settings.folders.iter().zip(names_of(&settings.folders)) {
                    let whole = printable(ui.ctx(), &folder.display().to_string());
                    let button = egui::Button::selectable(false, printable(ui.ctx(), &name));
                    if ui.add(button).on_hover_text(whole).clicked() {
                        outcome.remove_folder = Some(folder.clone());
                        ui.close();
                    }
                }
            });
        } else if !how.is_empty() {
            response = response.on_hover_text(how);
        }
        response
    }
}

fn view_tile(ui: &mut egui::Ui, view: View, on: bool, enabled: bool) -> egui::Response {
    let (name, gives, how) = view.words();
    let look = Tile {
        name: tr(name),
        gives: tr(gives),
        key: None,
        enabled,
        on: on && enabled,
    };
    let response = tile(ui, look, |pen| view.draw(pen));
    if how.is_empty() {
        return response;
    }
    response.on_hover_text(tr(how))
}

/// A small cover, the slider, and a large cover.
fn draw_size(ui: &mut egui::Ui, settings: &mut LibrarySettings) {
    const HIGH: f32 = 34.0;
    let colors = theme::of(ui.visuals());
    let cover = |ui: &mut egui::Ui, height: f32| {
        let size = vec2(height * 0.7, height);
        let (place, _) = ui.allocate_exact_size(vec2(size.x, HIGH), egui::Sense::hover());
        let place = egui::Rect::from_center_size(place.center(), size);
        let edge = Stroke::new(1.5, colors.text);
        let fill = colors.accent;
        ui.painter()
            .rect(place, 1.0, fill, edge, StrokeKind::Inside);
    };
    ui.horizontal(|ui| {
        cover(ui, 16.0);
        ui.spacing_mut().slider_width = (ui.available_width() - 40.0).max(80.0);
        let size = egui::Slider::new(&mut settings.height, HEIGHTS).show_value(false);
        ui.add(size)
            .on_hover_text(tr(format!("{} + Scroll", hotkeys::CTRL)));
        cover(ui, HIGH);
    });
}

#[cfg(feature = "online")]
pub(super) fn online_label() -> String {
    match crate::online::follow::new_chapters() {
        0 => "Online...".to_owned(),
        new => format!("Online... ({new} new)"),
    }
}
