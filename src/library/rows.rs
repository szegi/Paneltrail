//! The library as a list of files: one row for each, with its size and date, under headings
//! that sort it.

use super::shelf::printable;
use super::{Comic, Item, Library, LibrarySettings, Order, Outcome, SIDE, Sheet};
use crate::lang::tr;
use crate::theme;
use egui::{Align2, FontId, Rect, Stroke, StrokeKind, pos2, vec2};
use std::time::SystemTime;

pub(super) const ROW: f32 = 30.0;
const HEADING: f32 = 28.0;
/// Room for the small cover before a name.
const COVER: f32 = 28.0;
/// Between two columns.
const SPACE: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Column {
    Name,
    Folder,
    Read,
    Kind,
    Size,
    Date,
}

impl Column {
    fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Folder => "Folder",
            Self::Read => "Read",
            Self::Kind => "Type",
            Self::Size => "Size",
            Self::Date => "Changed",
        }
    }

    /// The order a click on its heading gives, and the one a second click gives.
    fn orders(self) -> Option<(Order, Order)> {
        match self {
            Self::Name => Some((Order::Name, Order::NameBack)),
            Self::Folder => None,
            Self::Read => Some((Order::LastRead, Order::LastRead)),
            Self::Kind => Some((Order::Kind, Order::KindBack)),
            Self::Size => Some((Order::Largest, Order::Smallest)),
            Self::Date => Some((Order::Changed, Order::ChangedBack)),
        }
    }

    fn is_right_aligned(self) -> bool {
        self == Self::Size
    }
}

/// The columns that fit, from left to right, each with where it begins and ends.
fn columns(width: f32, folders: bool) -> Vec<(Column, f32, f32)> {
    /// The name gets no less than this for another column.
    const LEAST_NAME: f32 = 240.0;
    let room = (width - 2.0 * SIDE).max(1.0);
    let mut left_over = room - LEAST_NAME;
    // The most needed first.
    let mut taken = Vec::new();
    for (column, wide) in [
        (Column::Size, 80.0),
        (Column::Date, 92.0),
        (Column::Read, 130.0),
        (Column::Kind, 52.0),
        (Column::Folder, 200.0),
    ] {
        if !folders && column == Column::Folder {
            continue;
        }
        if left_over < wide + SPACE {
            break;
        }
        left_over -= wide + SPACE;
        taken.push((column, wide));
    }
    let others: f32 = taken.iter().map(|(_, wide)| wide + SPACE).sum();
    let mut placed = vec![(Column::Name, SIDE, SIDE + room - others)];
    let mut left = SIDE + room - others + SPACE;
    for column in [
        Column::Folder,
        Column::Read,
        Column::Kind,
        Column::Size,
        Column::Date,
    ] {
        if let Some((_, wide)) = taken.iter().find(|(known, _)| *known == column) {
            placed.push((column, left, left + wide));
            left += wide + SPACE;
        }
    }
    placed
}

pub(super) fn size_of(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

fn day_of(time: SystemTime) -> String {
    let time: chrono::DateTime<chrono::Local> = time.into();
    time.format("%Y-%m-%d").to_string()
}

impl Library {
    /// The headings above the rows. A click on one sorts by it, another one turns that around.
    pub(super) fn draw_headings(&mut self, ui: &mut egui::Ui, settings: &mut LibrarySettings) {
        let size = vec2(ui.available_width(), HEADING);
        let (strip, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let colors = theme::of(ui.visuals());
        let painter = ui.painter_at(strip);
        for (column, left, right) in columns(strip.width(), self.names_folders(settings)) {
            let place =
                Rect::from_x_y_ranges(strip.left() + left..=strip.left() + right, strip.y_range());
            let orders = column.orders();
            let mut color = colors.quiet;
            let mut on = false;
            if let Some((first, second)) = orders {
                on = [first, second].contains(&settings.order);
                let id = ui.scope_id().with(("heading", column.label()));
                let response = ui
                    .interact(place, id, egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let next = if settings.order == first {
                    second
                } else {
                    first
                };
                if response.hovered() || on {
                    color = colors.text;
                }
                if response.on_hover_text(tr(next.label())).clicked() && !self.menu_open {
                    settings.order = next;
                    self.selected = 0;
                    self.scroll_to_selected = true;
                }
            }
            let font = FontId::new(13.0, theme::semibold());
            let text = painter.layout_no_wrap(tr(column.label()), font, color);
            let wide = text.size().x;
            let from = if column.is_right_aligned() {
                place.right() - wide
            } else {
                place.left()
            };
            painter.galley(
                pos2(from, place.center().y - text.size().y / 2.0),
                text,
                color,
            );
            if on {
                let x = if column.is_right_aligned() {
                    from - 9.0
                } else {
                    from + wide + 9.0
                };
                let up = matches!(
                    settings.order,
                    Order::Name | Order::Kind | Order::Smallest | Order::ChangedBack
                );
                let tip = if up { -3.0 } else { 3.0 };
                let middle = pos2(x, place.center().y);
                let corners = vec![
                    middle + vec2(-4.0, -tip),
                    middle + vec2(4.0, -tip),
                    middle + vec2(0.0, tip),
                ];
                let arrow = egui::Shape::convex_polygon(corners, colors.accent, Stroke::NONE);
                painter.add(arrow);
            }
        }
        let line = Stroke::new(1.0, colors.line);
        painter.hline(strip.x_range(), strip.bottom() - 0.5, line);
    }

    /// Going folder by folder all files are in the same one, and there may be no others.
    fn names_folders(&self, settings: &LibrarySettings) -> bool {
        let inside = |comic: &Comic| !comic.folder.as_os_str().is_empty();
        !settings.by_folder && self.comics.iter().any(inside)
    }

    pub(super) fn draw_rows(
        &mut self,
        ui: &mut egui::Ui,
        settings: &LibrarySettings,
        (viewport, sheet): (Rect, &Sheet),
        items: &[Item],
        active: bool,
        outcome: &mut Outcome,
    ) {
        ui.set_height(sheet.height(items.len()));
        let origin = ui.max_rect().min.to_vec2();
        let painter = ui.painter().clone();
        let colors = theme::of(ui.visuals());
        let columns = columns(ui.max_rect().width(), self.names_folders(settings));
        let row = |y: f32| (y / ROW).max(0.0) as usize;
        let last = (row(viewport.bottom()) + 1).min(items.len());
        for (at, item) in items
            .iter()
            .enumerate()
            .take(last)
            .skip(row(viewport.top()))
        {
            let place = sheet.place(at).translate(origin);
            let response = ui.interact(
                place,
                ui.scope_id().with(("row", id_of(item))),
                egui::Sense::click(),
            );
            // It reaches a little beyond the text at both sides.
            let back = place.expand2(vec2(8.0, 0.0));
            if at == self.selected {
                painter.rect_filled(back, 4.0, colors.button);
                let edge = Stroke::new(1.5, colors.accent);
                painter.rect_stroke(back, 4.0, edge, StrokeKind::Inside);
            } else if response.hovered() && active {
                painter.rect_filled(back, 4.0, colors.hovered);
            }
            let small =
                Rect::from_min_size(place.min, vec2(COVER - 8.0, ROW)).shrink2(vec2(0., 2.));
            match item {
                Item::Folder(_) => draw_folder(&painter, small),
                Item::Stack(stack) => {
                    if let Some(first) = stack.comics.first() {
                        self.draw_row_cover(&painter, *first, small);
                    }
                }
                Item::Comic { index, .. } => self.draw_row_cover(&painter, *index, small),
            }
            let shows_kind = columns.iter().any(|(column, ..)| *column == Column::Kind);
            for (column, left, right) in &columns {
                let mut cell =
                    Rect::from_x_y_ranges(origin.x + left..=origin.x + right, place.y_range());
                if *column == Column::Name {
                    cell.min.x += COVER;
                }
                let text = self.cell(item, *column, shows_kind);
                if text.is_empty() {
                    continue;
                }
                let color = if *column == Column::Name {
                    colors.text
                } else {
                    colors.quiet
                };
                let text = printable(ui.ctx(), &text);
                let font = FontId::proportional(if *column == Column::Name { 14.0 } else { 13.0 });
                let mut job = egui::text::LayoutJob::simple(text, font, color, cell.width());
                job.wrap.max_rows = 1;
                job.wrap.break_anywhere = true;
                let text = painter.layout_job(job);
                let align = if column.is_right_aligned() {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::LEFT_CENTER
                };
                let corner = align.align_size_within_rect(text.size(), cell).min;
                painter.galley(corner, text, color);
            }
            if response.hovered() && active {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            self.answer(response, item, (settings, active, true), outcome);
        }
        self.bring_selected_into_view(ui, sheet, origin);
        self.follow(ui, items, outcome);
    }

    fn draw_row_cover(&mut self, painter: &egui::Painter, index: usize, place: Rect) {
        // The words for a file that cannot be read do not fit in here; the note tells them.
        self.draw_cover_of(painter, index, place);
    }

    /// What stands in a column.
    fn cell(&self, item: &Item, column: Column, shows_kind: bool) -> String {
        let comics = match item {
            Item::Folder(folder) => &folder.comics[..],
            Item::Stack(stack) => &stack.comics[..],
            Item::Comic { index, .. } => std::slice::from_ref(index),
        };
        match (column, item) {
            (Column::Name, Item::Folder(folder)) => folder.name.clone(),
            (Column::Name, Item::Stack(stack)) => stack.name.clone(),
            (Column::Name, Item::Comic { path, .. }) => {
                // As the file is called, with all that scanners added.
                let name = if shows_kind {
                    path.file_stem()
                } else {
                    path.file_name()
                };
                name.unwrap_or_default().to_string_lossy().into_owned()
            }
            (Column::Folder, Item::Comic { index, .. }) => {
                self.comics[*index].folder.display().to_string()
            }
            (Column::Kind, Item::Comic { index, .. }) => self.comics[*index].kind(),
            (Column::Folder | Column::Kind, _) => String::new(),
            (Column::Read, _) => self.state_of(item),
            (Column::Size, _) => size_of(self.size_together(comics)),
            (Column::Date, _) => self.last_change(comics).map(day_of).unwrap_or_default(),
        }
    }

    pub(super) fn size_together(&self, comics: &[usize]) -> u64 {
        comics.iter().map(|index| self.comics[*index].size).sum()
    }

    pub(super) fn last_change(&self, comics: &[usize]) -> Option<SystemTime> {
        let changed = comics
            .iter()
            .filter_map(|index| self.comics[*index].changed);
        changed.max()
    }
}

impl Comic {
    /// The ending of its file name in small letters.
    pub(super) fn kind(&self) -> String {
        let kind = self.path.extension().unwrap_or_default();
        kind.to_string_lossy().to_ascii_lowercase()
    }
}

fn id_of(item: &Item) -> egui::Id {
    match item {
        Item::Folder(folder) => egui::Id::unique(&folder.path),
        Item::Stack(stack) => egui::Id::unique(("stack", &stack.key)),
        Item::Comic { path, .. } => egui::Id::unique(path),
    }
}

/// A small folder in the middle of `place`.
fn draw_folder(painter: &egui::Painter, place: Rect) {
    let body = Rect::from_center_size(place.center() + vec2(0.0, 1.0), vec2(20.0, 14.0));
    let tab = Rect::from_min_size(body.min - vec2(0.0, 3.0), vec2(9.0, 6.0));
    painter.rect_filled(tab, 1.5, super::FOLDER);
    painter.rect_filled(body, 1.5, super::FOLDER);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_fill_the_width_and_leave_when_there_is_no_room() {
        for width in [200.0, 480.0, 640.0, 820.0, 1280.0, 2560.0] {
            let placed = columns(width, true);
            assert_eq!(placed[0].0, Column::Name);
            assert!((placed.last().unwrap().2 - (width - SIDE)).abs() < 0.01);
            for pair in placed.windows(2) {
                assert!((pair[1].1 - pair[0].2 - SPACE).abs() < 0.01, "{width}");
            }
        }
        assert_eq!(columns(300.0, true).len(), 1);
        assert_eq!(columns(1280.0, true).len(), 6);
        assert_eq!(columns(1280.0, false).len(), 5);
    }

    #[test]
    fn sizes_are_short() {
        assert_eq!(size_of(0), "0 KB");
        assert_eq!(size_of(1), "1 KB");
        assert_eq!(size_of(54_000_000), "54.0 MB");
        assert_eq!(size_of(1_250_000_000), "1.2 GB");
    }

    #[test]
    fn a_list_has_no_stacks_and_sorts_by_its_headings() {
        let folder = std::env::temp_dir().join(format!("paneltrail-rows-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Inside")).unwrap();
        for (name, size) in [
            ("Saga 1.cbz", 3),
            ("Saga 2.cbr", 9),
            ("Saga 3.cbz", 5),
            ("Inside/Thorgal.cbz", 7),
        ] {
            std::fs::write(folder.join(name), vec![0; size]).unwrap();
        }
        let found = super::super::scan(std::slice::from_ref(&folder)).unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        let library = Library {
            comics: found.comics,
            ..Library::default()
        };
        let show = |order, by_folder| -> Vec<String> {
            let settings = LibrarySettings {
                order,
                by_folder,
                list: true,
                ..LibrarySettings::default()
            };
            let listed = library.listed(&crate::history::History::default(), order);
            let items = library.items(&listed, &settings);
            let name = |item| library.cell(item, Column::Name, false);
            items.iter().map(name).collect()
        };
        let (one, two, three) = ("Saga 1.cbz", "Saga 2.cbr", "Saga 3.cbz");
        let other = "Thorgal.cbz";
        assert_eq!(show(Order::Name, false), [one, two, three, other]);
        assert_eq!(show(Order::Largest, false), [two, other, three, one]);
        assert_eq!(show(Order::Smallest, false), [one, three, other, two]);
        assert_eq!(show(Order::Kind, false), [two, one, three, other]);
        assert_eq!(show(Order::KindBack, false), [one, three, other, two]);
        assert_eq!(show(Order::Largest, true), ["Inside", two, three, one]);
    }
}
