//! Bird's-eye view: all pages of the comic as one big sheet that can be zoomed and moved, with a
//! strip below to slide through it.

use crate::thumbs::{Edges, Thumb, Thumbs};
use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, TextureHandle};
use egui::{pos2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;

mod footer;
mod sheet;

use sheet::{Camera, Layout};

// Distances on the sheet, where a page is 1 high.
const GAP_X: f32 = 0.07;
const GAP_Y: f32 = 0.13;
/// Empty room around the sheet when all of it is shown.
const FIT_MARGIN: f32 = 1.03;
/// The closest look: this share of a page's height fills the window.
const CLOSEST: f32 = 0.3;
/// How fast the view follows where it was sent, per second.
const FOLLOW: f32 = 9.0;
/// Height of a page on screen while sliding along the strip.
const SCRUB_HEIGHT: f32 = 300.0;
/// Pages shown smaller than this get a larger picture next to the pointer.
const PREVIEW_BELOW: f32 = 230.0;
const PREVIEW_HEIGHT: f32 = 260.0;
/// Pages loaded in full when they are shown larger than their small picture.
const MOST_SHARP: usize = 10;
const UPLOADS_PER_FRAME: usize = 2;

const FOOTER: f32 = 76.0;
const COLORS_HEIGHT: f32 = 18.0;
const PANELS_HEIGHT: f32 = 16.0;
const BACKGROUND: Color32 = Color32::from_gray(58);
const READER_BACKGROUND: Color32 = Color32::from_gray(20);
const EMPTY_PAGE: Color32 = Color32::from_gray(80);
const ACCENT: Color32 = Color32::from_rgb(255, 170, 40);
pub const MARK: Color32 = Color32::from_rgb(90, 200, 255);

struct Small {
    texture: TextureHandle,
    color: Color32,
    edges: Edges,
    panels: usize,
}

impl Small {
    fn new(ctx: &egui::Context, page: usize, thumb: Thumb) -> Self {
        let options =
            egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
        Self {
            texture: ctx.load_texture(format!("thumb_{page}"), thumb.image, options),
            color: thumb.color,
            edges: thumb.edges,
            panels: thumb.panels,
        }
    }
}

/// What the reader asked for in this frame.
#[derive(Default)]
pub struct Outcome {
    /// Go to this page; the view is zooming in on it.
    pub open: Option<usize>,
    /// Pages to load in full. `None` while the view moves: leave things as they are.
    pub sharp: Option<Vec<usize>>,
    /// The page under the pointer, or chosen with the keys.
    pub pointed: Option<usize>,
    /// Move to a window of its own, or back.
    pub switch: bool,
}

/// Pages that stand out, for the page slider.
#[derive(Debug, Default, PartialEq)]
pub struct Landmarks {
    /// Scans of two pages in one picture.
    pub spreads: Vec<usize>,
    /// Pages with black edges among white ones or the other way around, often flashbacks.
    pub other_edges: Vec<usize>,
    /// The edges of those are black.
    pub black: bool,
}

/// A picture this much wider than the usual page of its comic shows two pages.
const SPREAD: f32 = 1.6;

/// `pages` has the shape (width by height) and the edges of each.
fn landmarks(pages: &[(usize, f32, Edges)]) -> Landmarks {
    let mut shapes: Vec<f32> = pages.iter().map(|p| p.1).collect();
    shapes.sort_by(f32::total_cmp);
    let usual = shapes.get(shapes.len() / 2).copied().unwrap_or(1.0);
    let marked = rarer_edges(pages.iter().map(|p| p.2));
    let pick = |wanted: &dyn Fn(&(usize, f32, Edges)) -> bool| {
        let mut picked: Vec<usize> = pages.iter().filter(|p| wanted(p)).map(|p| p.0).collect();
        picked.sort_unstable();
        picked
    };
    Landmarks {
        spreads: pick(&|p| p.1 > usual * SPREAD),
        other_edges: pick(&|p| Some(p.2) == marked),
        black: marked == Some(Edges::Dark),
    }
}

/// What a frame of the sheet is drawn with.
struct Scene<'a> {
    layout: Layout,
    window: Rect,
    /// The shape of a page whose picture is not there yet.
    aspect: f32,
    full: &'a HashMap<usize, TextureHandle>,
    total: usize,
    current: usize,
    /// All of the sheet.
    whole: Camera,
}

impl Scene<'_> {
    fn shape(&self, small: &HashMap<usize, Small>, page: usize) -> f32 {
        self.full
            .get(&page)
            .or_else(|| small.get(&page).map(|s| &s.texture))
            .map_or(self.aspect, |t| t.aspect_ratio())
    }

    /// Where `page` is on the sheet.
    fn page(&self, small: &HashMap<usize, Small>, page: usize) -> Rect {
        self.layout.page(page, self.shape(small, page))
    }

    /// The camera on `page` as large as the reader shows it.
    fn reading(&self, small: &HashMap<usize, Small>, page: usize) -> Camera {
        Camera::on_page(self.page(small, page), self.window.size())
    }
}

/// How a page stands out: a line under unusual edges, and a frame for the page being read
/// (accent) or picked (white).
struct Highlight {
    marked: bool,
    frame: Option<Color32>,
}

fn draw_page_marks(
    painter: &egui::Painter,
    page: usize,
    rect: Rect,
    place: Rect,
    tile: f32,
    highlight: &Highlight,
) {
    if highlight.marked {
        let line = (tile * 0.025).clamp(2.0, 6.0);
        painter.rect_filled(
            Rect::from_min_size(
                rect.left_bottom() + vec2(0.0, 1.0),
                vec2(rect.width(), line),
            ),
            0.0,
            MARK,
        );
    }
    if let Some(color) = highlight.frame {
        let width = (tile * 0.02).clamp(2.0, 4.0);
        painter.rect_stroke(rect, 0.0, Stroke::new(width, color), StrokeKind::Outside);
    }
    if tile >= 75.0 {
        painter.text(
            pos2(place.center().x, place.bottom() + tile * GAP_Y * 0.55),
            Align2::CENTER_CENTER,
            (page + 1).to_string(),
            FontId::proportional((tile * 0.075).round().clamp(8.0, 15.0)),
            Color32::from_gray(220),
        );
    }
}

#[derive(Default)]
pub struct Overview {
    open: bool,
    /// Zooming in on the page to read before going back to it.
    leaving: Option<usize>,
    camera: Option<Camera>,
    goal: Option<Camera>,
    /// All of the sheet is shown, and stays so when the window changes.
    whole: bool,
    layout: Option<Layout>,
    /// Page picked with the keys or the strip.
    cursor: usize,
    /// Zoom of the reader when the view was opened.
    start_zoom: f32,
    /// Drawn in a window of its own.
    outside: bool,
    /// The page being read when that was drawn last.
    followed: usize,
    thumbs: Option<Thumbs>,
    small: HashMap<usize, Small>,
    failed: Vec<usize>,
}

impl Overview {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Forgets the pages of the last comic.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Starts making the small pictures of all pages, unless that was done before.
    pub fn prepare(
        &mut self,
        ctx: &egui::Context,
        path: &std::path::Path,
        total: usize,
        page: usize,
    ) {
        if self.thumbs.is_none() {
            self.thumbs = Some(Thumbs::spawn(ctx.clone(), path.to_owned(), total, page));
        }
        self.take_thumbs(ctx);
    }

    /// What stands out among all pages, once all of them were looked at.
    pub fn landmarks(&self, total: usize) -> Option<Landmarks> {
        if self.small.is_empty() || self.small.len() + self.failed.len() < total {
            return None;
        }
        let look =
            |(page, small): (&usize, &Small)| (*page, small.texture.aspect_ratio(), small.edges);
        let pages: Vec<_> = self.small.iter().map(look).collect();
        Some(landmarks(&pages))
    }

    /// The small picture of a page, once it is made.
    pub fn picture(&self, page: usize) -> Option<&TextureHandle> {
        self.small.get(&page).map(|small| &small.texture)
    }

    pub fn enter(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        total: usize,
        page: usize,
        zoom: f32,
    ) {
        if self.thumbs.is_none() {
            self.thumbs = Some(Thumbs::spawn(ctx.clone(), path, total, page));
        }
        self.open = true;
        self.leaving = None;
        self.camera = None;
        self.goal = None;
        self.whole = true;
        self.cursor = page;
        self.outside = false;
        self.start_zoom = zoom;
    }

    /// Closes at once, so that the sheet can be drawn elsewhere.
    pub fn close(&mut self) {
        self.open = false;
        self.leaving = None;
        self.camera = None;
        self.goal = None;
        self.outside = false;
    }

    /// To be called before drawing the sheet in a window of its own: its picked page goes along
    /// with the one being read.
    pub fn follow(&mut self, current: usize) {
        if !std::mem::replace(&mut self.outside, true) || self.camera.is_none() {
            self.whole = true;
            self.start_zoom = 1.0;
            (self.cursor, self.followed) = (current, current);
        } else if self.followed != current {
            self.followed = current;
            self.pick(current);
        }
    }

    /// Zooms in on a page and closes there.
    pub fn leave(&mut self, page: usize) {
        self.leaving = Some(page);
        self.cursor = page;
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Moves the picked page by some pages and rows.
    pub fn step(&mut self, pages: isize, rows: isize) {
        let Some(layout) = self.layout else { return };
        let by = pages + rows * layout.columns as isize;
        if let Some(page) = self.cursor.checked_add_signed(by)
            && page < layout.pages
        {
            self.pick(page);
        }
    }

    pub fn pick(&mut self, page: usize) {
        self.cursor = page;
        if !self.whole
            && let (Some(layout), Some(goal)) = (&self.layout, &mut self.goal)
        {
            goal.center = layout.place(page).center();
        }
    }

    fn take_thumbs(&mut self, ctx: &egui::Context) {
        let Some(thumbs) = &self.thumbs else { return };
        for _ in 0..UPLOADS_PER_FRAME {
            match thumbs.next() {
                Some((page, Some(thumb))) => {
                    self.small.insert(page, Small::new(ctx, page, thumb));
                }
                Some((page, None)) => self.failed.push(page),
                None => return,
            }
        }
        ctx.request_repaint();
    }

    /// Draws the sheet over all of `window`. `full` has the pages that are loaded in full size.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        total: usize,
        current: usize,
        rtl: bool,
        full: &HashMap<usize, TextureHandle>,
        active: bool,
    ) -> (Rect, Outcome) {
        self.take_thumbs(ui.ctx());
        let window = ui.max_rect();
        let response = ui.allocate_rect(window, egui::Sense::click_and_drag());
        let painter = ui.painter_at(window);
        let background = painter.add(egui::Shape::Noop);
        let mut outcome = Outcome::default();
        let scene = self.fit_layout(total, current, rtl, full, window);

        let mut camera = self.camera.unwrap_or_else(|| {
            let mut start = scene.reading(&self.small, current);
            start.height /= self.start_zoom.max(0.01);
            start
        });
        let goal = match self.leaving {
            Some(page) => scene.reading(&self.small, page),
            None => self.steer(ui, &response, active, &scene, &mut camera),
        };

        let time = ui.input(|i| i.stable_dt).min(1.0 / 30.0);
        camera = camera.towards(goal, 1.0 - (-FOLLOW * time).exp());
        let arrived = camera.is_near(&goal);
        if arrived {
            camera = goal;
        } else {
            ui.ctx().request_repaint();
        }
        self.camera = Some(camera);
        self.goal = Some(goal);

        // As dark as around a page being read when close to one, so that nothing flashes.
        let near = scene.reading(&self.small, self.cursor).height;
        let distance = (camera.height / near - 1.0) / 0.6;
        let color = READER_BACKGROUND.lerp_to_gamma(BACKGROUND, distance.clamp(0.0, 1.0));
        painter.set(background, egui::Shape::rect_filled(window, 0.0, color));

        let marked = self.marked_edges();
        let tile = camera.scale(window);
        let pixels = tile * ui.ctx().pixels_per_point();
        let mut nearest = self.draw_pages(&painter, &scene, camera, marked, pixels);
        if arrived {
            nearest.sort_by(|a, b| a.0.total_cmp(&b.0));
            let sharp = nearest.iter().take(MOST_SHARP).map(|(_, p)| *p);
            outcome.sharp = Some(sharp.collect());
        }

        if self.leaving.is_some() {
            if arrived {
                self.open = false;
                self.leaving = None;
            }
            return (window, outcome);
        }

        // ---- Pointer ----
        let footer = Rect::from_min_max(
            pos2(window.left(), window.bottom() - FOOTER),
            window.right_bottom(),
        );
        let hovered = response
            .hover_pos()
            .filter(|p| active && !footer.contains(*p))
            .and_then(|p| scene.layout.page_at(camera.to_sheet(p, window)));
        outcome.pointed = hovered.or(active.then(|| self.cursor()));
        if let Some(page) = hovered {
            let rect = camera.to_screen(scene.page(&self.small, page), window);
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(2.0, Color32::WHITE),
                StrokeKind::Outside,
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if response.clicked() {
                outcome.open = Some(page);
            }
        }
        if let Some(page) = hovered.filter(|_| !response.dragged() && tile < PREVIEW_BELOW) {
            response.on_hover_ui_at_pointer(|ui| self.describe(ui, page));
        }
        outcome.switch = self.draw_footer(ui, footer, total, current, marked, active);
        (window, outcome)
    }

    /// Lays the pages out for `window`, and keeps the view on the same place when that changes.
    fn fit_layout<'a>(
        &mut self,
        total: usize,
        current: usize,
        rtl: bool,
        full: &'a HashMap<usize, TextureHandle>,
        window: Rect,
    ) -> Scene<'a> {
        // The shape of the page the view was opened at stands for all of them.
        let aspect = self.layout.map_or_else(
            || {
                let shape = full.get(&current).map_or(0.66, |t| t.aspect_ratio());
                if shape > 1.0 { shape / 2.0 } else { shape }
            },
            |l| l.aspect,
        );
        let room = vec2(window.width(), (window.height() - FOOTER).max(50.0));
        let layout = Layout::for_room(total, aspect, rtl, room);
        if self.layout != Some(layout) {
            self.layout = Some(layout);
            let place = layout.place(self.cursor).center();
            if let Some(goal) = &mut self.goal
                && !self.whole
            {
                goal.center = place;
            }
        }
        Scene {
            layout,
            window,
            aspect,
            full,
            total,
            current,
            whole: Camera::whole(&layout, window.size()),
        }
    }

    /// Where the camera goes after zooming with the wheel or a pinch, and dragging.
    fn steer(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        active: bool,
        scene: &Scene,
        camera: &mut Camera,
    ) -> Camera {
        let (whole, window) = (scene.whole, scene.window);
        let mut goal = self.goal.unwrap_or(whole);
        if self.whole {
            goal = whole;
        }
        if active {
            let pointer = response.hover_pos();
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta()));
            let factor = pinch * (scroll / 220.0).exp();
            if let Some(pointer) = pointer
                && factor != 1.0
            {
                let closest = CLOSEST.min(whole.height);
                let height = (goal.height / factor).clamp(closest, whole.height);
                goal = goal.zoomed(height, pointer, window);
                self.whole = height >= whole.height * 0.999;
            }
            if response.dragged() && !self.whole {
                let moved = response.drag_delta() / camera.scale(window);
                camera.center -= moved;
                goal.center -= moved;
            }
        }
        if self.whole {
            goal = whole;
        } else {
            let size = scene.layout.size();
            goal.center = goal.center.clamp(Pos2::ZERO, size.to_pos2());
        }
        goal
    }

    /// Draws the pages on screen, and returns those that wait for a sharper picture, with their
    /// distance from the middle.
    fn draw_pages(
        &self,
        painter: &egui::Painter,
        scene: &Scene,
        camera: Camera,
        marked: Option<Edges>,
        pixels: f32,
    ) -> Vec<(f32, usize)> {
        let window = scene.window;
        let tile = camera.scale(window);
        let mut nearest: Vec<(f32, usize)> = Vec::new();
        for page in 0..scene.total {
            let rect = camera.to_screen(scene.page(&self.small, page), window);
            if !rect.expand(tile * GAP_Y).intersects(window) {
                continue;
            }
            let small = self.small.get(&page);
            // The small picture is the better one for small sizes: it is always there.
            let enough = small.is_some_and(|s| s.texture.size()[1] as f32 * 1.2 >= pixels);
            let texture = match scene.full.get(&page) {
                // A full page takes a moment to draw for the first time, so the others wait for
                // their small picture.
                Some(texture) if page == self.cursor || (small.is_some() && !enough) => {
                    Some(texture)
                }
                _ => small.map(|s| &s.texture),
            };
            match texture {
                Some(texture) => {
                    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                    painter.image(texture.id(), rect, uv, Color32::WHITE);
                }
                None => {
                    painter.rect_filled(rect, 0.0, EMPTY_PAGE);
                    if self.failed.contains(&page) && tile > 60.0 {
                        painter.text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            "Cannot be read",
                            FontId::proportional((tile * 0.06).clamp(8.0, 14.0)),
                            Color32::LIGHT_GRAY,
                        );
                    }
                }
            }
            if small.is_some() && !enough {
                nearest.push((rect.center().distance(window.center()), page));
            }
            if self.leaving.is_some() {
                continue;
            }
            let place = camera.to_screen(scene.layout.place(page), window);
            let highlight = Highlight {
                marked: marked.is_some() && small.map(|s| s.edges) == marked,
                frame: if page == scene.current {
                    Some(ACCENT)
                } else if page == self.cursor {
                    Some(Color32::WHITE)
                } else {
                    None
                },
            };
            draw_page_marks(painter, page, rect, place, tile, &highlight);
        }
        nearest
    }

    /// Black or white edges, whichever is the exception in this comic.
    fn marked_edges(&self) -> Option<Edges> {
        rarer_edges(self.small.values().map(|s| s.edges))
    }

    fn describe(&self, ui: &mut egui::Ui, page: usize) {
        ui.strong(format!("Page {}", page + 1));
        let Some(small) = self.small.get(&page) else {
            ui.label("Loading...");
            return;
        };
        let size = small.texture.size_vec2();
        let scale = (PREVIEW_HEIGHT / size.y).min(2.0 * PREVIEW_HEIGHT / size.x);
        ui.image((small.texture.id(), size * scale));
        let panels = match small.panels {
            0 | 1 => "No separate panels found".to_owned(),
            n => format!("{n} panels"),
        };
        ui.label(match small.edges {
            Edges::Dark => format!("{panels}, black edges"),
            _ => panels,
        });
    }

    /// Moves to a page, and closer if the pages are tiny.
    fn look_at(&mut self, page: usize, window_height: f32) {
        if let Some(goal) = &mut self.goal {
            let height = window_height / SCRUB_HEIGHT;
            if goal.height > height {
                goal.height = height;
                self.whole = false;
            }
        }
        self.pick(page);
    }
}

fn rarer_edges(edges: impl Iterator<Item = Edges>) -> Option<Edges> {
    let (mut dark, mut light) = (0, 0);
    for edge in edges {
        dark += usize::from(edge == Edges::Dark);
        light += usize::from(edge == Edges::Light);
    }
    match dark.cmp(&light) {
        std::cmp::Ordering::Less if dark > 0 => Some(Edges::Dark),
        std::cmp::Ordering::Greater if light > 0 => Some(Edges::Light),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Rect = Rect {
        min: pos2(0.0, 30.0),
        max: pos2(1200.0, 830.0),
    };

    #[test]
    fn spreads_and_unusual_edges_stand_out() {
        let page = |i: usize| match i {
            4 => (i, 1.31, Edges::Mixed),
            6 | 7 => (i, 0.66, Edges::Dark),
            _ => (i, 0.64, Edges::Light),
        };
        let found = landmarks(&(0..12).map(page).collect::<Vec<_>>());
        assert_eq!(found.spreads, [4]);
        assert_eq!(found.other_edges, [6, 7]);
        assert!(found.black);
        // Where every page is wide, none of them stands out.
        let wide: Vec<_> = (0..5).map(|i| (i, 1.5, Edges::Light)).collect();
        assert_eq!(landmarks(&wide), Landmarks::default());
    }

    #[test]
    fn all_pages_fit_into_the_window() {
        for pages in [1, 7, 24, 226, 1500] {
            let layout = Layout::for_room(pages, 0.65, false, vec2(1200.0, 724.0));
            let camera = Camera::whole(&layout, WINDOW.size());
            for page in 0..pages {
                let rect = camera.to_screen(layout.place(page), WINDOW);
                assert!(WINDOW.contains_rect(rect), "{page} of {pages}");
                assert!(rect.bottom() <= WINDOW.bottom() - FOOTER);
            }
        }
    }

    #[test]
    fn the_pointer_finds_the_page_drawn_there() {
        for rtl in [false, true] {
            let layout = Layout::for_room(50, 0.65, rtl, vec2(1200.0, 724.0));
            for page in 0..50 {
                assert_eq!(layout.page_at(layout.place(page).center()), Some(page));
            }
            assert_eq!(layout.page_at(pos2(-0.1, 0.5)), None);
            assert_eq!(layout.page_at(pos2(0.1, 99.0)), None);
        }
        // Manga starts at the right.
        let manga = Layout::for_room(50, 0.65, true, vec2(1200.0, 724.0));
        assert!(manga.place(0).center().x > manga.place(1).center().x);
    }

    #[test]
    fn zooming_keeps_the_spot_under_the_pointer() {
        let camera = Camera {
            center: pos2(5.0, 4.0),
            height: 9.0,
        };
        let pointer = pos2(300.0, 200.0);
        let goal = camera.zoomed(2.0, pointer, WINDOW);
        let spot = camera.to_sheet(pointer, WINDOW);
        let mut now = camera;
        for _ in 0..200 {
            assert!((now.to_sheet(pointer, WINDOW) - spot).length() < 0.01);
            now = now.towards(goal, 0.15);
        }
        assert!(now.is_near(&goal));
    }

    #[test]
    fn the_exception_is_marked() {
        use Edges::{Dark, Light, Mixed};
        let rarer = |edges: &[Edges]| rarer_edges(edges.iter().copied());
        assert_eq!(rarer(&[Light, Light, Dark, Mixed, Light]), Some(Dark));
        assert_eq!(rarer(&[Dark, Dark, Light]), Some(Light));
        assert_eq!(rarer(&[Light, Light, Mixed]), None);
        assert_eq!(rarer(&[Dark, Dark]), None);
    }
}
