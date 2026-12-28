//! The menu with the picture tools, each with a small drawing of what comes out of it, and
//! below them the windows of the program itself.

use super::CbzApp;
use super::look::draw_frame;
use super::tool::PickTool;
use super::toolbar::{Click, NO_COMIC, entry, menu_name};
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::theme::{self, Palette};
use egui::containers::menu::MenuButton;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Card,
    Collect,
    Reel,
    CutOut,
    Xray,
    Split,
    PinView,
    PinPanel,
    Pinboard,
}

const TOOLS: [Tool; 6] = [
    Tool::Card,
    Tool::Collect,
    Tool::Reel,
    Tool::CutOut,
    Tool::Xray,
    Tool::Split,
];

/// In a narrow window, where they have no button of their own.
const PINS: [Tool; 3] = [Tool::PinView, Tool::PinPanel, Tool::Pinboard];

const TILE: Vec2 = vec2(176.0, 146.0);
const PLATE: f32 = 80.0;
const GAP: f32 = 8.0;

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Self::Card => "Make a card",
            Self::Collect => "Collect panels",
            Self::Reel => "Panel reel",
            Self::CutOut => "Cut out objects",
            Self::Xray => "X-ray",
            Self::Split => "Split panels",
            Self::PinView => "Pin what is on screen",
            Self::PinPanel => "Pick a panel to pin",
            Self::Pinboard => "Pinboard",
        }
    }

    /// What comes out of it.
    fn gives(self) -> &'static str {
        match self {
            Self::Card => "One picture, ready to share",
            Self::Collect => "Pictures, a GIF or a video from panels you choose",
            Self::Reel => "A video of 15 to 60 seconds, made by itself",
            Self::CutOut => "A figure without its background",
            Self::Xray => "Says who or what you clicked",
            Self::Split => "Two panels where the program saw one",
            Self::PinView => "The whole view goes on the pinboard",
            Self::PinPanel => "The panel you click goes on the pinboard",
            Self::Pinboard => "Back to a pinned picture with one click",
        }
    }

    fn how(self) -> &'static str {
        match self {
            Self::Card => {
                "Click a balloon or panel, or drag over an area, to make a 16:9, 1:1 or 9:16 picture for social media"
            }
            Self::Collect => {
                "Click panels on several pages and save them as pictures, a GIF or a video"
            }
            Self::Reel => {
                "A 15 to 60 second video from this page on, with the camera going from panel to panel"
            }
            Self::CutOut => "Click objects to cut them out and collect them in the cut-outs window",
            Self::Xray => {
                "Click anything in the picture, or drag over an area, to learn what it is"
            }
            Self::Split => "Where several panels were taken for one, cut them apart by hand",
            Self::PinView => "Pin a picture of a panel, to come back to it",
            Self::PinPanel => "Click a panel, or drag over an area, to pin it",
            Self::Pinboard => "Pictures of what you pinned, to jump back to, copy or share",
        }
    }

    fn action(self) -> Option<Action> {
        Some(match self {
            Self::Card => Action::ToggleCard,
            Self::Collect => Action::ToggleClip,
            Self::CutOut => Action::ToggleExtract,
            Self::Xray => Action::ToggleXray,
            Self::PinView => Action::Pin,
            Self::Pinboard => Action::TogglePinboard,
            Self::Reel | Self::Split | Self::PinPanel => return None,
        })
    }

    fn click(self) -> Click {
        match (self, self.action()) {
            (_, Some(action)) => Click::Key(action),
            (Self::Reel, _) => Click::Reel,
            (Self::Split, _) => Click::CutPanels,
            _ => Click::PinTool,
        }
    }

    fn pick(self) -> Option<PickTool> {
        Some(match self {
            Self::Card => PickTool::Card,
            Self::Collect => PickTool::Clip,
            Self::CutOut => PickTool::Extract,
            Self::Xray => PickTool::Xray,
            Self::Split => PickTool::Cut,
            Self::PinPanel => PickTool::Pin,
            _ => return None,
        })
    }
}

/// Draws on a canvas of 160 by 72 points. The accent is for what the tool makes, all else has
/// the colors of text.
struct Pen<'a> {
    painter: &'a Painter,
    corner: Pos2,
    colors: &'a Palette,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.corner + vec2(x, y)
    }

    fn area(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.at(x, y), vec2(w, h))
    }

    fn ink(&self) -> Stroke {
        Stroke::new(2.0, self.colors.text)
    }

    fn soft(&self) -> Color32 {
        self.colors.quiet.gamma_multiply(0.55)
    }

    /// A panel or window with an outline.
    fn sheet(&self, place: Rect) {
        let fill = self.colors.surface;
        self.painter
            .rect(place, 1.0, fill, self.ink(), StrokeKind::Inside);
    }

    fn fill(&self, place: Rect, color: Color32) {
        self.painter.rect_filled(place, 1.0, color);
    }

    fn line(&self, points: &[(f32, f32)], stroke: Stroke) {
        let points = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter.line(points, stroke);
    }

    fn shape(&self, points: &[(f32, f32)], color: Color32) {
        let points = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter
            .add(Shape::convex_polygon(points, color, Stroke::NONE));
    }

    fn arrow(&self, from: f32, to: f32, y: f32) {
        self.line(&[(from, y), (to, y)], self.ink());
        self.line(
            &[(to - 5.0, y - 5.0), (to, y), (to - 5.0, y + 5.0)],
            self.ink(),
        );
    }

    /// A page of six panels.
    fn page(&self, x: f32, y: f32) {
        self.sheet(self.area(x, y, 44.0, 60.0));
        for (px, py, w, h) in [
            (4.0, 4.0, 36.0, 24.0),
            (4.0, 31.0, 17.0, 25.0),
            (23.0, 31.0, 17.0, 25.0),
        ] {
            self.fill(self.area(x + px, y + py, w, h), self.soft());
        }
    }

    /// Head and body, around x.
    fn figure(&self, x: f32, color: Color32) {
        self.painter.circle_filled(self.at(x, 25.0), 9.0, color);
        let body = [
            (x - 7.0, 36.0),
            (x + 7.0, 36.0),
            (x + 14.0, 60.0),
            (x - 14.0, 60.0),
        ];
        self.shape(&body, color);
    }

    fn pin(&self, x: f32, y: f32) {
        let accent = self.colors.accent;
        self.line(&[(x, y), (x, y + 20.0)], Stroke::new(2.5, accent));
        self.painter.circle_filled(self.at(x, y), 8.0, accent);
    }

    fn draw(&self, tool: Tool) {
        let accent = self.colors.accent;
        let made = Stroke::new(2.5, accent);
        match tool {
            Tool::Card => {
                self.page(14.0, 6.0);
                self.fill(self.area(18.0, 10.0, 36.0, 24.0), accent);
                self.arrow(68.0, 86.0, 36.0);
                let card = self.area(96.0, 12.0, 54.0, 48.0);
                let fill = self.colors.surface;
                self.painter.rect(card, 3.0, fill, made, StrokeKind::Inside);
                self.fill(self.area(102.0, 18.0, 42.0, 24.0), self.soft());
                self.line(&[(103.0, 51.0), (133.0, 51.0)], self.ink());
            }
            Tool::Collect => {
                for i in 0..3 {
                    let by = i as f32;
                    self.sheet(self.area(12.0 + 18.0 * by, 6.0 + 14.0 * by, 40.0, 32.0));
                    let font = egui::FontId::new(13.0, theme::semibold());
                    let align = egui::Align2::CENTER_CENTER;
                    let at = self.at(20.0 + 18.0 * by, 14.0 + 14.0 * by);
                    let number = (i + 1).to_string();
                    self.painter.text(at, align, number, font, self.colors.text);
                }
                self.arrow(98.0, 114.0, 36.0);
                // A strip of film.
                self.fill(self.area(122.0, 3.0, 32.0, 66.0), accent);
                for i in 0..3 {
                    let y = 7.0 + 20.0 * i as f32;
                    self.fill(self.area(128.0, y, 20.0, 16.0), self.colors.surface);
                }
            }
            Tool::Reel => {
                for i in 0..5 {
                    let at = i as f32;
                    let color = self.colors.text;
                    let before = self.at(12.0 + 9.0 * at, 58.0 - 5.5 * at);
                    let after = self.at(112.0 + 9.0 * at, 33.0 - 5.5 * at);
                    self.painter.circle_filled(before, 1.8, color);
                    self.painter.circle_filled(after, 1.8, color);
                }
                let phone = self.area(61.0, 2.0, 38.0, 68.0);
                let fill = self.colors.surface;
                self.painter
                    .rect(phone, 6.0, fill, self.ink(), StrokeKind::Inside);
                self.fill(self.area(66.0, 11.0, 28.0, 48.0), self.soft());
                self.shape(&[(73.0, 25.0), (90.0, 35.0), (73.0, 45.0)], accent);
            }
            Tool::CutOut => {
                self.sheet(self.area(12.0, 6.0, 60.0, 60.0));
                self.fill(self.area(15.0, 9.0, 54.0, 54.0), self.soft());
                self.figure(42.0, self.colors.surface);
                self.arrow(80.0, 98.0, 36.0);
                self.figure(126.0, accent);
            }
            Tool::Xray => {
                self.sheet(self.area(8.0, 6.0, 66.0, 60.0));
                self.figure(36.0, self.soft());
                let lens = self.at(38.0, 30.0);
                self.painter
                    .circle_stroke(lens, 19.0, Stroke::new(3.0, self.colors.text));
                let handle = Stroke::new(5.0, self.colors.text);
                self.line(&[(52.0, 44.0), (66.0, 58.0)], handle);
                let answer = self.area(90.0, 14.0, 60.0, 42.0);
                let fill = self.colors.surface;
                self.painter
                    .rect(answer, 5.0, fill, made, StrokeKind::Inside);
                for (y, end) in [(25.0, 140.0), (35.0, 134.0), (45.0, 122.0)] {
                    self.line(&[(99.0, y), (end, y)], self.ink());
                }
            }
            Tool::Split => {
                let whole = self.area(26.0, 8.0, 108.0, 56.0);
                self.sheet(whole);
                let left = [(28.0, 10.0), (86.0, 10.0), (73.0, 62.0), (28.0, 62.0)];
                self.shape(&left, self.soft());
                let ends = [self.at(88.0, 3.0), self.at(71.0, 69.0)];
                let dashes = Shape::dashed_line(&ends, Stroke::new(3.0, accent), 7.0, 4.0);
                self.painter.extend(dashes);
                for end in ends {
                    self.painter.circle_filled(end, 4.5, accent);
                }
            }
            Tool::PinView => {
                self.sheet(self.area(30.0, 8.0, 100.0, 58.0));
                self.line(&[(30.0, 18.0), (130.0, 18.0)], self.ink());
                self.fill(self.area(58.0, 22.0, 44.0, 41.0), self.soft());
                self.pin(116.0, 28.0);
            }
            Tool::PinPanel => {
                self.page(58.0, 6.0);
                self.fill(
                    self.area(62.0, 10.0, 36.0, 24.0),
                    accent.gamma_multiply(0.5),
                );
                self.pin(88.0, 14.0);
            }
            Tool::Pinboard => {
                self.sheet(self.area(14.0, 6.0, 132.0, 60.0));
                for (x, y, w, h) in [
                    (24.0, 18.0, 32.0, 24.0),
                    (66.0, 16.0, 28.0, 38.0),
                    (104.0, 22.0, 32.0, 24.0),
                ] {
                    self.fill(self.area(x, y, w, h), self.soft());
                    let at = self.at(x + w / 2.0, y);
                    self.painter.circle_filled(at, 4.0, accent);
                }
            }
        }
    }
}

/// The windows of the program, with a small sign of each.
#[derive(Clone, Copy)]
enum Window {
    Stats,
    Settings,
    Shortcuts,
    About,
}

fn draw_sign(painter: &Painter, middle: Pos2, window: Window, color: Color32) {
    let ink = Stroke::new(1.5, color);
    let at = |x: f32, y: f32| middle + vec2(x, y);
    match window {
        Window::Stats => {
            for (x, height) in [(-5.0, 6.0), (0.0, 13.0), (5.0, 9.0)] {
                let bar = Rect::from_min_max(at(x - 1.5, 6.0 - height), at(x + 1.5, 6.0));
                painter.rect_filled(bar, 0.0, color);
            }
            painter.line_segment([at(-8.0, 7.0), at(8.0, 7.0)], ink);
        }
        Window::Settings => {
            for (y, x) in [(-5.0, -3.0), (0.0, 4.0), (5.0, -1.0)] {
                painter.line_segment([at(-8.0, y), at(8.0, y)], ink);
                painter.circle_filled(at(x, y), 2.8, color);
            }
        }
        Window::Shortcuts => {
            let key = Rect::from_center_size(middle, vec2(16.0, 13.0));
            painter.rect_stroke(key, 3.0, ink, StrokeKind::Inside);
            painter.line_segment([at(-3.5, 2.5), at(3.5, 2.5)], ink);
            painter.circle_filled(at(0.0, -2.0), 1.3, color);
        }
        Window::About => {
            painter.circle_stroke(middle, 7.5, ink);
            painter.circle_filled(at(0.0, -3.5), 1.3, color);
            painter.line_segment([at(0.0, -0.8), at(0.0, 4.2)], ink);
        }
    }
}

impl CbzApp {
    pub(super) fn draw_tools_menu(
        &self,
        ui: &mut egui::Ui,
        has_pin: bool,
        clicks: &mut Vec<Click>,
    ) {
        let used = self.pick.is_on() && !(has_pin && self.pick.tool == PickTool::Pin);
        let button = egui::Button::new(menu_name("Tools")).selected(used);
        let menu = MenuButton::from_button(button).ui(ui, |ui| {
            let window = ui.ctx().content_rect();
            let columns = ((window.width() - 60.0 + GAP) / (TILE.x + GAP)).floor();
            let columns = columns.clamp(1.0, 3.0) as usize;
            let width = columns as f32 * (TILE.x + GAP) - GAP;
            ui.set_width(width);
            let height = (window.bottom() - ui.cursor().top() - 24.0).max(160.0);
            egui::ScrollArea::vertical()
                .max_height(height)
                .min_scrolled_height(height)
                .show(ui, |ui| self.draw_tools(ui, has_pin, columns, clicks));
        });
        menu.0
            .on_hover_text(tr("Picture tools, stats, settings and shortcuts"));
    }

    fn draw_tools(
        &self,
        ui: &mut egui::Ui,
        has_pin: bool,
        columns: usize,
        clicks: &mut Vec<Click>,
    ) {
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        if !has_pin {
            let find = "Find anything the program can do";
            if entry(ui, true, false, find, Some(Action::Find)).clicked() {
                clicks.push(Click::Key(Action::Find));
                ui.close();
            }
        }
        let mut tools = TOOLS.to_vec();
        if !has_pin {
            tools.extend(PINS);
        }
        for row in tools.chunks(columns) {
            ui.horizontal_top(|ui| {
                for &tool in row {
                    if self.tool_tile(ui, tool) {
                        clicks.push(tool.click());
                        ui.close();
                    }
                }
            });
        }
        // The cut-outs can be looked at without a comic too.
        let cutouts = &self.studios.cutouts;
        if !cutouts.items.is_empty() {
            let label = format!("Cut-outs ({})", cutouts.items.len());
            if entry(ui, true, cutouts.open, &label, None)
                .on_hover_text(tr("Show the cut-outs window"))
                .clicked()
            {
                clicks.push(Click::Cutouts);
            }
        }
        ui.separator();
        self.draw_program_windows(ui, clicks);
    }

    /// Says whether it was clicked.
    fn tool_tile(&self, ui: &mut egui::Ui, tool: Tool) -> bool {
        let colors = theme::of(ui.visuals());
        // The pinboard is for all comics.
        let enabled = self.has_comic() || tool == Tool::Pinboard;
        let sense = if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let (place, response) = ui.allocate_exact_size(TILE, sense);
        let on = tool.pick().is_some_and(|pick| pick == self.pick.tool);
        let pointed = enabled && (response.hovered() || response.has_focus());
        let name = match self.pins.len() {
            count if tool == Tool::Pinboard && count > 0 => format!("Pinboard ({count})"),
            _ => tool.name().to_owned(),
        };
        let name = tr(name);
        if ui.is_rect_visible(place) {
            let painter = ui.painter();
            let plate = Rect::from_min_size(place.min, vec2(TILE.x, PLATE)).shrink(2.0);
            let ground = match (on, pointed) {
                (true, _) => colors.chosen,
                (false, true) => colors.hovered,
                _ => colors.button,
            };
            painter.rect_filled(plate, 0.0, ground);
            let mut drawing = painter.clone();
            let mut words = painter.clone();
            if !enabled {
                drawing.multiply_opacity(0.4);
                words.multiply_opacity(0.6);
            }
            let pen = Pen {
                painter: &drawing,
                corner: plate.center() - vec2(80.0, 36.0),
                colors,
            };
            pen.draw(tool);
            draw_frame(painter, plate, colors, on, pointed);
            let key = tool.action().map(hotkeys::primary_label);
            let mut width = TILE.x - 4.0;
            let top = plate.bottom() + 7.0;
            if let Some(key) = key.filter(|key| !key.is_empty()) {
                let at = pos2(plate.right(), top + 1.0);
                let font = egui::FontId::proportional(12.0);
                let align = egui::Align2::RIGHT_TOP;
                width -= words.text(at, align, key, font, colors.quiet).width() + 6.0;
            }
            let font = egui::FontId::new(14.0, theme::semibold());
            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), font, colors.text);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width);
            let title = words.layout_job(job);
            let below = top + title.size().y + 2.0;
            words.galley(pos2(plate.left(), top), title, colors.text);
            let gives = if enabled { tool.gives() } else { NO_COMIC };
            let font = egui::FontId::proportional(12.0);
            let mut job =
                egui::text::LayoutJob::simple(tr(gives), font, colors.quiet, TILE.x - 4.0);
            job.wrap.max_rows = 2;
            let gives = words.layout_job(job);
            words.galley(pos2(plate.left(), below), gives, colors.quiet);
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, enabled, on, name.clone())
        });
        response.on_hover_text(tr(tool.how())).clicked() && enabled
    }

    fn draw_program_windows(&self, ui: &mut egui::Ui, clicks: &mut Vec<Click>) {
        let windows = [
            ("Reading stats", Window::Stats, Some(Action::ToggleReading)),
            ("Settings", Window::Settings, Some(Action::ToggleSettings)),
            ("Shortcuts", Window::Shortcuts, Some(Action::ToggleAbout)),
            ("About", Window::About, None),
        ];
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        ui.horizontal_wrapped(|ui| {
            for (name, window, action) in windows {
                // The sign lies in the room before the name.
                let button = egui::Button::new(format!("       {}", tr(name)));
                let button = ui.add(button.min_size(vec2(0.0, 36.0)));
                let color = ui.style().interact(&button).text_color();
                let sign = pos2(button.rect.left() + 17.0, button.rect.center().y);
                draw_sign(ui.painter(), sign, window, color);
                let button = match action {
                    Some(action) => button.on_hover_text(hotkeys::primary_label(action)),
                    None => button.on_hover_text(tr("About Paneltrail")),
                };
                if button.clicked() {
                    clicks.push(action.map_or(Click::About, Click::Key));
                    ui.close();
                }
            }
        });
    }
}
