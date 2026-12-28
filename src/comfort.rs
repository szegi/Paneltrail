//! Small things that make long reading easier on eyes and hands: a page that comes to rest softly,
//! a toolbar that gets out of the way, a menu for the thumb, the way back after a jump, an arrow
//! where the next panel is not where one would look, and turned pages.

use crate::accordion::spring;
use crate::geometry::NormRect;
use eframe::egui;
use egui::{Align2, Color32, FontId, Mesh, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

const ACCENT: Color32 = crate::theme::GLOW;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Comfort {
    /// Moving and zooming a page slows down softly.
    pub smooth: bool,
    /// The toolbar and the pointer go away while the mouse rests.
    pub auto_hide: bool,
    /// Holding a finger on the page opens a menu around it.
    pub thumb_menu: bool,
    /// An arrow in the guided view where the next panel is in an unusual place.
    pub next_arrow: bool,
    /// The mouse wheel over the page slider moves by single pages.
    pub slider_wheel: bool,
    /// Comics being read, at the top of the library.
    pub reading_row: bool,
    /// Scrolling stops at the edge of a zoomed-in page instead of turning it.
    pub edge_stop: bool,
    /// The middle mouse button zooms in on a spot and back out.
    pub middle_zoom: bool,
    /// Holding `PageDown`, `PageUp`, `Shift` and an arrow, or the mouse button on a side of the
    /// page riffles through the pages, which slow down at chapters, pins and spreads.
    pub riffle: bool,
    /// A page that is turned curls over like paper.
    pub page_curl: bool,
    /// The cover does not lie beside the second page where two pages are shown.
    pub cover_alone: bool,
    /// Pages are as wide as the window, and scrolled where they are higher.
    pub fit_width: bool,
    /// The next page is as close as this one.
    pub keep_zoom: bool,
    /// The introduction over the first comic was seen.
    pub introduced: bool,
    /// The reader was told of a better model for finding panels.
    pub detector_offered: bool,
    /// How large the interface is drawn, 1 being the usual size.
    pub ui_scale: f32,
    /// White on black with thick outlines for the interface.
    pub high_contrast_ui: bool,
    /// The color around the page: red, green and blue.
    pub background: [u8; 3],
    /// How much darker the page is drawn, for reading at night.
    pub dim: f32,
    /// How much blue light is taken out of the page, up to 1.
    pub warmth: f32,
    pub language: crate::lang::Language,
    /// Light, dark, or as the system has it.
    pub theme: Theme,
    /// Right-clicking goes back a panel in the guided view and under the cover, instead of
    /// opening the menu.
    pub right_click_back: bool,
    /// Esc goes from the comic to the library, once there is nothing left to put away.
    pub escape_to_library: bool,
    /// Right-clicking with this key held opens the menu of the page wherever the reader is.
    pub menu_key: MenuKey,
    /// The colors of the menus before the night mode made them dark.
    pub theme_before_night: Option<Theme>,
    /// Which of cropping, straightening and removing noise were on before all were turned off.
    pub clean_parts: [bool; 3],
    /// The number of the page is always in the corner.
    pub page_number: bool,
    /// How a comic is shown that was not read here before and does not say it itself.
    pub usual_view: crate::history::View,
}

/// How dark a page can be made. Black would hide it.
pub const DIM: std::ops::RangeInclusive<f32> = 0.0..=0.8;

/// Around the page, unless another color is chosen.
pub const USUAL_BACKGROUND: [u8; 3] = [20; 3];

/// The colors of the menus and windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "As in the system",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

/// The key that goes with a right click on the page to open its menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MenuKey {
    #[default]
    Shift,
    Ctrl,
    Alt,
    /// A right click always opens the menu.
    None,
}

impl MenuKey {
    pub const ALL: [Self; 4] = [Self::Shift, Self::Ctrl, Self::Alt, Self::None];

    pub fn label(self) -> &'static str {
        match self {
            Self::Shift => "Shift",
            Self::Ctrl => crate::hotkeys::CTRL,
            Self::Alt => crate::hotkeys::ALT,
            Self::None => "No key",
        }
    }

    /// `None` where a right click is enough.
    pub fn name(self) -> Option<&'static str> {
        (self != Self::None).then(|| self.label())
    }

    fn is_held(self, held: egui::Modifiers) -> bool {
        match self {
            Self::Shift => held.shift,
            Self::Ctrl => held.command,
            Self::Alt => held.alt,
            Self::None => true,
        }
    }
}

/// What the night mode sets.
pub const NIGHT_DIM: f32 = 0.35;
pub const NIGHT_WARMTH: f32 = 0.6;

impl Comfort {
    /// The page is darker or warmer than it was drawn.
    pub fn is_night(&self) -> bool {
        self.dim > 0.0 || self.warmth > 0.0
    }

    /// Darker and warmer pages with dark menus, or all of it back.
    pub fn set_night(&mut self, on: bool) {
        if on {
            self.set_dim(NIGHT_DIM);
            self.warmth = NIGHT_WARMTH;
            self.theme_before_night.get_or_insert(self.theme);
            self.theme = Theme::Dark;
        } else {
            self.set_dim(0.0);
            self.warmth = 0.0;
        }
    }

    /// Darker pages, and dark menus with them.
    pub fn set_dim(&mut self, dim: f32) {
        let was_dark = self.dim > 0.0;
        self.dim = dim;
        if dim > 0.0 {
            // A theme that is chosen during the night stays.
            if !was_dark {
                self.theme_before_night.get_or_insert(self.theme);
                self.theme = Theme::Dark;
            }
        } else {
            // One that was chosen during the night stays.
            if let Some(before) = self.theme_before_night.take()
                && self.theme == Theme::Dark
            {
                self.theme = before;
            }
        }
    }

    /// Whether a right click goes back instead of opening the menu of the page, where it can.
    pub fn right_click_goes_back(&self, held: egui::Modifiers) -> bool {
        self.right_click_back && !self.menu_key.is_held(held)
    }

    /// The color around the page being read.
    pub fn background(&self) -> egui::Color32 {
        let [red, green, blue] = self.background;
        egui::Color32::from_rgb(red, green, blue)
    }
}

impl Default for Comfort {
    fn default() -> Self {
        Self {
            smooth: true,
            auto_hide: false,
            thumb_menu: true,
            next_arrow: true,
            slider_wheel: true,
            reading_row: true,
            edge_stop: true,
            middle_zoom: true,
            riffle: true,
            page_curl: false,
            cover_alone: true,
            fit_width: false,
            keep_zoom: true,
            introduced: false,
            detector_offered: false,
            ui_scale: 1.0,
            high_contrast_ui: false,
            background: USUAL_BACKGROUND,
            dim: 0.0,
            warmth: 0.0,
            language: Default::default(),
            theme: Theme::System,
            right_click_back: false,
            escape_to_library: true,
            menu_key: MenuKey::default(),
            theme_before_night: None,
            clean_parts: [true; 3],
            page_number: false,
            usual_view: Default::default(),
        }
    }
}

// ---- Coming to rest ----------------------------------------------------------------------

/// The spring of the page slider, but with just enough brake not to swing past.
const PULL: f32 = 260.0;
const BRAKE: f32 = 32.3;
/// How far a page let go in motion slides on, in seconds of its speed. More would make it
/// swing past its goal.
const SLIDE: f32 = 0.12;
/// Slower than this is not meant as a push, in points a second.
const PUSH: f32 = 60.0;

/// Where the page is drawn, on its way to the zoom and place it was sent to.
#[derive(Default)]
pub struct Glide {
    /// Logarithm of the zoom: so it changes as fast near as far.
    zoom: f32,
    zoom_speed: f32,
    pan: Vec2,
    pan_speed: Vec2,
}

impl Glide {
    pub fn zoom(&self) -> f32 {
        self.zoom.exp()
    }

    pub fn pan(&self) -> Vec2 {
        self.pan
    }

    /// Goes there at once.
    pub fn jump(&mut self, zoom: f32, pan: Vec2) {
        *self = Self {
            zoom: zoom.ln(),
            pan,
            ..Self::default()
        };
    }

    /// Follows a finger or the mouse exactly.
    pub fn carry(&mut self, by: Vec2) {
        self.pan += by;
        self.pan_speed = Vec2::ZERO;
    }

    /// Let go at some speed: how much further the page slides. `room` is how far it may go to
    /// the left, right, up and down before an edge comes into view.
    pub fn let_go(&mut self, speed: Vec2, room: [f32; 4]) -> Vec2 {
        if speed.length() < PUSH {
            return Vec2::ZERO;
        }
        let [left, right, up, down] = room.map(|room| room.max(0.0));
        let way = (speed * SLIDE).clamp(vec2(-left, -up), vec2(right, down));
        self.pan_speed = way / SLIDE;
        way
    }

    /// One frame on the way. Says whether it goes on.
    pub fn step(&mut self, zoom: f32, pan: Vec2, seconds: f32) -> bool {
        let pull = |at, speed, goal| spring(at, speed, goal, seconds, PULL, BRAKE);
        (self.zoom, self.zoom_speed) = pull(self.zoom, self.zoom_speed, zoom.ln());
        (self.pan.x, self.pan_speed.x) = pull(self.pan.x, self.pan_speed.x, pan.x);
        (self.pan.y, self.pan_speed.y) = pull(self.pan.y, self.pan_speed.y, pan.y);
        // Less than can be seen.
        if (self.zoom - zoom.ln()).abs() < 0.0005
            && self.zoom_speed.abs() < 0.01
            && (self.pan - pan).length() < 0.2
            && self.pan_speed.length() < 3.0
        {
            self.jump(zoom, pan);
            return false;
        }
        true
    }
}

// ---- The way back ------------------------------------------------------------------------

/// A page and, in the guided view, the panel on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub page: usize,
    pub panel: Option<usize>,
    /// How far down the page, from 0 to 1, in the scroll view.
    pub part: Option<f32>,
}

const MOST_JUMPS: usize = 50;

/// The places the reader jumped from, as in a web browser.
#[derive(Default)]
pub struct Jumps {
    back: Vec<Spot>,
    onwards: Vec<Spot>,
}

impl Jumps {
    /// The reader jumps away from `here`.
    pub fn leave(&mut self, here: Spot) {
        self.onwards.clear();
        if self.back.last() != Some(&here) {
            self.back.push(here);
        }
        if self.back.len() > MOST_JUMPS {
            self.back.remove(0);
        }
    }

    pub fn back(&mut self, here: Spot) -> Option<Spot> {
        Self::go(&mut self.back, &mut self.onwards, here)
    }

    pub fn onwards(&mut self, here: Spot) -> Option<Spot> {
        Self::go(&mut self.onwards, &mut self.back, here)
    }

    fn go(from: &mut Vec<Spot>, to: &mut Vec<Spot>, here: Spot) -> Option<Spot> {
        // Going to the page that is open anyway would look like nothing happened.
        while let Some(spot) = from.pop() {
            if spot.page != here.page {
                to.push(here);
                return Some(spot);
            }
        }
        None
    }
}

// ---- Out of the way ----------------------------------------------------------------------

const REST_SECONDS: f64 = 2.0;
const SLIDE_SECONDS: f32 = 0.18;
/// The toolbar comes back when the pointer is this near to the upper edge.
const EDGE: f32 = 40.0;

/// What the pointer does in this frame.
pub struct Pointer {
    pub at: Option<Pos2>,
    /// Pressed, let go, scrolled or touched.
    pub acts: bool,
    /// Something is open that needs the toolbar and the pointer.
    pub hold: bool,
}

/// Hides the toolbar and the pointer while nothing moves.
pub struct Rest {
    moved: Option<f64>,
    at: Option<Pos2>,
    wanted: bool,
    /// How much of the toolbar is to be seen.
    shown: f32,
    asleep: bool,
}

impl Default for Rest {
    fn default() -> Self {
        Self {
            moved: None,
            at: None,
            wanted: true,
            shown: 1.0,
            asleep: false,
        }
    }
}

impl Rest {
    /// 0 is hidden, 1 is all there.
    pub fn shown(&self) -> f32 {
        crate::guided::ease(self.shown)
    }

    /// Whether the pointer should not be seen.
    pub fn is_asleep(&self) -> bool {
        self.asleep
    }

    pub fn show_bar(&mut self) {
        self.wanted = true;
        self.moved = None;
    }

    /// `top` is the upper edge of the window and `bar` the height of the toolbar. Gives back in
    /// how many seconds to look again, if nothing happens until then.
    pub fn watch(
        &mut self,
        now: f64,
        seconds: f32,
        pointer: &Pointer,
        top: f32,
        bar: f32,
    ) -> Option<f64> {
        // A window that gets the focus reports the pointer again where it was.
        let moved = match (self.at, pointer.at) {
            (Some(before), Some(at)) => before.distance(at) > 1.0,
            (before, at) => before.is_some() != at.is_some() && at.is_some(),
        };
        if moved || self.at.is_none() {
            self.at = pointer.at;
        }
        let near = pointer.at.is_some_and(|at| at.y < top + EDGE);
        let on_bar = self.wanted && pointer.at.is_some_and(|at| at.y < top + bar);
        if moved || pointer.acts || pointer.hold || on_bar || self.moved.is_none() {
            self.moved = Some(now);
            self.wanted |= pointer.hold || (near && (moved || pointer.acts));
        }
        let left = self.moved.unwrap_or(now) + REST_SECONDS - now;
        self.asleep = left <= 0.0;
        if self.asleep {
            self.wanted = false;
        }
        let goal = if self.wanted { 1.0 } else { 0.0 };
        let most = seconds / SLIDE_SECONDS;
        self.shown += (goal - self.shown).clamp(-most, most);
        if self.shown != goal {
            Some(0.0)
        } else {
            (!self.asleep).then_some(left)
        }
    }
}

// ---- The menu around the thumb -----------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Guided,
    Translate,
    Cover,
    Pin,
    Library,
    Toolbar,
}

const PICKS: [(Pick, &str); 6] = [
    (Pick::Guided, "Panel by panel"),
    (Pick::Translate, "Translate"),
    (Pick::Cover, "Cover"),
    (Pick::Pin, "Pin"),
    (Pick::Library, "Library"),
    (Pick::Toolbar, "Toolbar"),
];

const REACH: f32 = 128.0;
const BUTTON: f32 = 34.0;
const OPEN_SECONDS: f64 = 0.15;

struct OpenMenu {
    at: Pos2,
    since: f64,
    /// The finger that opened it is still down.
    held: bool,
}

#[derive(Default)]
pub struct ThumbMenu(Option<OpenMenu>);

impl ThumbMenu {
    pub fn open(&mut self, at: Pos2, now: f64) {
        self.0 = Some(OpenMenu {
            at,
            since: now,
            held: true,
        });
    }

    pub fn is_open(&self) -> bool {
        self.0.is_some()
    }

    /// Says whether it was open.
    pub fn close(&mut self) -> bool {
        self.0.take().is_some()
    }

    /// Draws the menu over the page. Both work: to slide onto a button and let go, and to let
    /// go first and tap. `on` tells which tools are in use.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        window: Rect,
        on: impl Fn(Pick) -> bool,
    ) -> Option<Pick> {
        let menu = self.0.as_mut()?;
        let now = ctx.input(|i| i.time);
        let grown = ((now - menu.since) / OPEN_SECONDS).clamp(0.0, 1.0) as f32;
        if grown < 1.0 {
            ctx.request_repaint();
        }
        let grown = crate::guided::ease(grown);
        let (middle, places) = around(menu.at, window);
        // In a corner the menu moves, and a button may come to lie under the finger. Only a
        // finger that went there means it.
        let resting = menu.held.then_some(menu.at);
        let hit = |at: Pos2| {
            let went = resting.is_none_or(|from| from.distance(at) > BUTTON);
            let near = |place: &Pos2| place.distance(at) <= BUTTON;
            places.iter().position(near).filter(|_| went)
        };
        let under = ctx
            .input(|i| i.pointer.latest_pos())
            .and_then(hit)
            .filter(|_| grown >= 1.0);

        // Covers the page, so that taps do not reach it.
        egui::Area::new(egui::Id::unique("thumb_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(window.min)
            .constrain(false)
            .show(ctx, |ui| {
                ui.allocate_exact_size(window.size(), egui::Sense::CLICK | egui::Sense::DRAG);
                let painter = ui.painter();
                painter.rect_filled(window, 0.0, Color32::from_black_alpha((90.0 * grown) as u8));
                painter.circle_filled(middle, 9.0, Color32::from_white_alpha(120));
                for (i, (pick, label)) in PICKS.into_iter().enumerate() {
                    let place = middle + (places[i] - middle) * grown;
                    let back = match (under == Some(i), on(pick)) {
                        (true, _) => ACCENT,
                        (false, true) => Color32::from_rgb(130, 88, 24),
                        (false, false) => Color32::from_gray(45),
                    };
                    let text = if under == Some(i) {
                        Color32::BLACK
                    } else {
                        Color32::WHITE
                    };
                    painter.circle(
                        place,
                        BUTTON * grown,
                        back,
                        Stroke::new(1.5, Color32::from_gray(150)),
                    );
                    if grown > 0.6 {
                        let font = FontId::proportional(13.0);
                        painter.text(
                            place,
                            Align2::CENTER_CENTER,
                            crate::lang::tr(label),
                            font,
                            text,
                        );
                    }
                }
            });

        // The place comes with the event: a finger that was lifted is nowhere.
        let let_go = ctx.input(|i| {
            i.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => Some(*pos),
                _ => None,
            })
        })?;
        if let Some(i) = hit(let_go) {
            self.close();
            return Some(PICKS[i].0);
        }
        if !std::mem::take(&mut menu.held) {
            self.close();
        }
        None
    }
}

/// The middle of the half circle and the places of its buttons. It opens away from the side of
/// the window the thumb comes from, and moves as far as it takes to fit.
fn around(thumb: Pos2, window: Rect) -> (Pos2, [Pos2; 6]) {
    let side = (thumb.x - window.center().x) / window.width().max(1.0);
    let tilt = if side > 0.12 {
        -45.0_f32
    } else if side < -0.12 {
        45.0
    } else {
        0.0
    };
    // From the left over the top to the right.
    let places: [Vec2; 6] = std::array::from_fn(|i| {
        let angle = (180.0 - 36.0 * i as f32 - tilt).to_radians();
        vec2(angle.cos(), -angle.sin()) * REACH
    });
    let free = window.shrink(BUTTON + 8.0);
    let mut area = Rect::from_min_max(thumb, thumb);
    for place in places {
        area.extend_with(thumb + place);
    }
    let into =
        |low: f32, high: f32, from: f32, to: f32| (from - low).max(0.0) - (high - to).max(0.0);
    let moved = vec2(
        into(area.left(), area.right(), free.left(), free.right()),
        into(area.top(), area.bottom(), free.top(), free.bottom()),
    );
    let middle = thumb + moved;
    (middle, places.map(|place| middle + place))
}

// ---- Where the next panel is -------------------------------------------------------------

fn same_row(a: &NormRect, b: &NormRect) -> bool {
    let shared = a.y1.min(b.y1) - a.y0.max(b.y0);
    shared >= 0.5 * a.height().min(b.height())
}

/// Whether the step from stop `at` to the next one breaks with rows read one after the other.
pub fn is_unusual(stops: &[NormRect], at: usize, rtl: bool) -> bool {
    let (Some(here), Some(next)) = (stops.get(at), stops.get(at + 1)) else {
        return false;
    };
    let middle = |r: &NormRect| (r.x0 + r.x1) / 2.0;
    let after = |a: &NormRect, b: &NormRect| (middle(b) > middle(a)) != rtl;
    if same_row(here, next) {
        return !after(here, next) || next.y0 < here.y0 - 0.12;
    }
    let below = (next.y0 + next.y1) / 2.0 > here.y1 - 0.02;
    let mut later = stops[at + 2..].iter();
    // A row is not done yet, or does not begin there.
    !below
        || later
            .any(|s| (same_row(here, s) && after(here, s)) || (same_row(next, s) && after(s, next)))
}

/// A small arrow at the edge of the panel at `view`, towards `next`, both on screen.
pub fn draw_arrow(painter: &egui::Painter, canvas: Rect, view: Rect, next: Pos2, shown: f32) {
    let way = next - view.center();
    if way.length() < 1.0 || shown <= 0.0 {
        return;
    }
    let way = way.normalized();
    let half = view.size() / 2.0;
    let far = (half.x / way.x.abs().max(1e-4)).min(half.y / way.y.abs().max(1e-4));
    let place = canvas.shrink(24.0).clamp(view.center() + way * far);
    let aside = way.rot90();
    let point = |along: f32, side: f32| place + way * along + aside * side;
    painter.circle_filled(
        place,
        16.0,
        Color32::from_black_alpha(150).gamma_multiply(shown),
    );
    let stroke = Stroke::new(3.0, Color32::from_white_alpha(225).gamma_multiply(shown));
    let tip = vec![point(-3.0, -6.0), point(4.0, 0.0), point(-3.0, 6.0)];
    painter.add(egui::Shape::line(tip, stroke));
}

// ---- Turned pages ------------------------------------------------------------------------

/// The size of a picture after so many quarter turns.
pub fn turned_size(size: Vec2, quarters: u8) -> Vec2 {
    if quarters % 2 == 1 { size.yx() } else { size }
}

/// Draws a page, turned clockwise by so many quarters.
pub fn draw_page(painter: &egui::Painter, texture: &egui::TextureHandle, rect: Rect, quarters: u8) {
    let mut size = texture.size();
    if quarters % 2 == 1 {
        size.reverse();
    }
    let rect = crate::scale::on_pixels(rect, size, painter.pixels_per_point());
    let mut mesh = Mesh::with_texture(texture.id());
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    for (i, pos) in corners.into_iter().enumerate() {
        let uv = corner_of_picture(i, quarters);
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv,
            color: Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

/// Which corner of the picture is at corner `i` of the page, both counted clockwise from the
/// upper left.
fn corner_of_picture(i: usize, quarters: u8) -> Pos2 {
    const CORNERS: [Pos2; 4] = [
        pos2(0.0, 0.0),
        pos2(1.0, 0.0),
        pos2(1.0, 1.0),
        pos2(0.0, 1.0),
    ];
    CORNERS[(i + 4 - usize::from(quarters % 4)) % 4]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_theme_chosen_before_the_night_comes_back() {
        for before in Theme::ALL {
            let mut comfort = Comfort {
                theme: before,
                ..Comfort::default()
            };
            comfort.set_night(true);
            comfort.set_night(true);
            assert_eq!(comfort.theme, Theme::Dark);
            comfort.set_night(false);
            assert_eq!(comfort.theme, before);
        }
        let mut comfort = Comfort::default();
        comfort.set_night(true);
        comfort.theme = Theme::Light;
        comfort.set_night(false);
        assert_eq!(comfort.theme, Theme::Light);
    }

    #[test]
    fn the_menu_of_the_page_opens_with_its_key_where_a_right_click_goes_back() {
        use egui::Modifiers;
        let back = |menu_key, held| {
            let comfort = Comfort {
                right_click_back: true,
                menu_key,
                ..Comfort::default()
            };
            comfort.right_click_goes_back(held)
        };
        assert!(back(MenuKey::Shift, Modifiers::NONE));
        assert!(!back(MenuKey::Shift, Modifiers::SHIFT));
        assert!(back(MenuKey::Alt, Modifiers::SHIFT));
        assert!(!back(MenuKey::Alt, Modifiers::ALT));
        assert!(!back(MenuKey::None, Modifiers::NONE));
        // Without going back it is the menu in any case, as it has always been.
        assert!(!Comfort::default().right_click_goes_back(Modifiers::NONE));
    }

    #[test]
    fn the_page_comes_to_rest_without_swinging_past() {
        let mut glide = Glide::default();
        glide.jump(1.0, Vec2::ZERO);
        let way = glide.let_go(vec2(1000.0, 0.0), [500.0; 4]);
        assert!((way.x - 120.0).abs() < 0.1);
        let mut frames = 0;
        let mut furthest = 0.0_f32;
        while glide.step(2.0, way, 1.0 / 60.0) {
            furthest = furthest.max(glide.pan().x);
            frames += 1;
            assert!(frames < 60, "still moving after a second");
        }
        assert!(frames > 5);
        assert!(furthest < way.x * 1.03, "{furthest}");
        assert_eq!(glide.pan(), way);
        assert!((glide.zoom() - 2.0).abs() < 1e-4);
    }

    #[test]
    fn a_push_stops_at_the_edge_of_the_page() {
        let mut glide = Glide::default();
        assert_eq!(glide.let_go(vec2(30.0, 0.0), [500.0; 4]), Vec2::ZERO);
        let way = glide.let_go(vec2(2000.0, -2000.0), [0.0, 15.0, 40.0, 0.0]);
        assert_eq!(way, vec2(15.0, -40.0));
    }

    #[test]
    fn jumps_can_be_taken_back_and_again() {
        let spot = |page| Spot {
            page,
            panel: None,
            part: None,
        };
        let mut jumps = Jumps::default();
        assert_eq!(jumps.back(spot(11)), None);
        jumps.leave(spot(11));
        assert_eq!(jumps.back(spot(87)), Some(spot(11)));
        assert_eq!(jumps.back(spot(11)), None);
        assert_eq!(jumps.onwards(spot(11)), Some(spot(87)));
        assert_eq!(jumps.back(spot(88)), Some(spot(11)));
        // A new jump forgets the way onwards.
        jumps.leave(spot(11));
        assert_eq!(jumps.onwards(spot(30)), None);
        // Already there.
        assert_eq!(jumps.back(spot(11)), None);
    }

    #[test]
    fn the_toolbar_goes_after_a_while_and_comes_back_at_the_edge() {
        let mut rest = Rest::default();
        let mut now = 0.0;
        let mut go = |rest: &mut Rest, seconds: f64, at: (f32, f32), hold| {
            let end = now + seconds;
            while now < end {
                now += 0.05;
                let pointer = Pointer {
                    at: Some(at.into()),
                    acts: false,
                    hold,
                };
                rest.watch(now, 0.05, &pointer, 0.0, 34.0);
            }
            (rest.shown() > 0.99, rest.shown() < 0.01, rest.is_asleep())
        };
        assert_eq!(
            go(&mut rest, 1.5, (300.0, 300.0), false),
            (true, false, false)
        );
        assert_eq!(
            go(&mut rest, 1.0, (300.0, 300.0), false),
            (false, true, true)
        );
        // Moving wakes the pointer only.
        assert_eq!(
            go(&mut rest, 1.0, (320.0, 300.0), false),
            (false, true, false)
        );
        assert_eq!(
            go(&mut rest, 1.0, (320.0, 20.0), false),
            (true, false, false)
        );
        // It stays under the pointer, and while a menu is open.
        assert_eq!(
            go(&mut rest, 5.0, (320.0, 20.0), false),
            (true, false, false)
        );
        assert_eq!(
            go(&mut rest, 5.0, (320.0, 200.0), true),
            (true, false, false)
        );
        assert_eq!(
            go(&mut rest, 2.5, (320.0, 200.0), false),
            (false, true, true)
        );
    }

    #[test]
    fn the_thumb_menu_stays_in_the_window() {
        let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0));
        for thumb in [(450.0, 400.0), (880.0, 590.0), (10.0, 10.0), (700.0, 300.0)] {
            let (_, places) = around(thumb.into(), window);
            for place in places {
                assert!(window.shrink(BUTTON).contains(place), "{thumb:?} {place:?}");
            }
            for pair in places.windows(2) {
                assert!(pair[0].distance(pair[1]) > 2.0 * BUTTON);
            }
        }
        // Away from a right thumb: the first button is lower than the last.
        let (middle, places) = around(pos2(700.0, 300.0), window);
        assert!(places[0].x < middle.x && places[0].y > places[5].y);
    }

    #[test]
    fn only_unusual_steps_get_an_arrow() {
        let r = NormRect::new;
        // Two rows of two.
        let rows = [
            r(0.0, 0.0, 0.5, 0.5),
            r(0.5, 0.0, 1.0, 0.5),
            r(0.0, 0.5, 0.5, 1.0),
            r(0.5, 0.5, 1.0, 1.0),
        ];
        assert!((0..4).all(|i| !is_unusual(&rows, i, false)));
        // Two on the left, then a tall one beside them.
        let columns = [
            r(0.0, 0.0, 0.5, 0.5),
            r(0.0, 0.5, 0.5, 1.0),
            r(0.5, 0.0, 1.0, 1.0),
        ];
        assert!(is_unusual(&columns, 0, false));
        assert!(is_unusual(&columns, 1, false));
        assert!(!is_unusual(&columns, 2, false));
        // Strips one below the other, and manga.
        let strips = [r(0.0, 0.0, 1.0, 0.5), r(0.0, 0.5, 1.0, 1.0)];
        assert!(!is_unusual(&strips, 0, false));
        let manga = [rows[1], rows[0], rows[3], rows[2]];
        assert!((0..4).all(|i| !is_unusual(&manga, i, true)));
        assert!(is_unusual(&manga, 0, false));
    }

    #[test]
    fn a_quarter_turn_puts_the_lower_left_corner_up() {
        assert_eq!(corner_of_picture(0, 0), pos2(0.0, 0.0));
        assert_eq!(corner_of_picture(0, 1), pos2(0.0, 1.0));
        assert_eq!(corner_of_picture(1, 1), pos2(0.0, 0.0));
        assert_eq!(corner_of_picture(0, 2), pos2(1.0, 1.0));
        assert_eq!(turned_size(vec2(3.0, 2.0), 3), vec2(2.0, 3.0));
    }
}
