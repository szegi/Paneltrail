//! The whole program without a window: a comic is opened and keys are pressed, and what the
//! reader would have before them is looked at. Nothing is painted, so shaders are not tried here.

use super::CbzApp;
use super::groups::SpreadMode;
use crate::guided::Place;
use crate::identity::comic_id;
use crate::state::AppState;
use egui::{Event, Key, Modifiers, pos2, vec2};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Panels on each page of the comics made here.
const PANELS: usize = 6;

struct Rig {
    app: CbzApp,
    ctx: egui::Context,
    frame: eframe::Frame,
    size: egui::Vec2,
    started: Instant,
    folder: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A page with two panels beside each other in each of three rows.
fn page(number: usize) -> Vec<u8> {
    let mut page = image::RgbImage::from_pixel(600, 900, image::Rgb([255; 3]));
    for panel in 0..PANELS {
        let (left, top) = (30 + panel % 2 * 285, 30 + panel / 2 * 285);
        for (x, y) in (0..255).flat_map(|x| (0..255).map(move |y| (x, y))) {
            let edge = x < 4 || y < 4 || x >= 251 || y >= 251;
            let inside = 90 + ((x / 20 + y / 20 + number) % 3 * 40) as u8;
            let level = if edge { 0 } else { inside };
            let place = ((left + x) as u32, (top + y) as u32);
            page.put_pixel(place.0, place.1, image::Rgb([level; 3]));
        }
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    page.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn write_comic(path: &Path, pages: usize) {
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for number in 0..pages {
        zip.start_file(format!("{number:02}.png"), stored).unwrap();
        std::io::Write::write_all(&mut zip, &page(number)).unwrap();
    }
    zip.finish().unwrap();
}

impl Rig {
    /// The program with a comic of eight pages open.
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("paneltrail-whole-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let comic = folder.join(format!("{name}.cbz"));
        write_comic(&comic, 8);
        let mut state = AppState::default();
        state.settings.comfort.introduced = true;
        state.settings.comfort.detector_offered = true;
        let ctx = egui::Context::default();
        let app = CbzApp::new(ctx.clone(), Some(comic), state);
        let mut rig = Self {
            app,
            ctx,
            frame: eframe::Frame::_new_kittest(),
            size: vec2(1280.0, 900.0),
            started: Instant::now(),
            folder,
        };
        rig.until("the comic is open", |app| app.book.pages == 8);
        rig.until("its page is there", |app| {
            app.comic.textures.contains_key(&app.book.page)
        });
        rig
    }

    fn draw(&mut self, events: Vec<Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), self.size)),
            time: Some(self.started.elapsed().as_secs_f64()),
            max_texture_side: Some(8192),
            focused: true,
            events,
            ..Default::default()
        };
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut output = self.ctx.run_ui(input, |ui| eframe::App::ui(app, ui, frame));
        // Nothing paints here, which egui checks in debug builds.
        output.textures_delta.clear();
    }

    /// Draws until something is so.
    fn until(&mut self, what: &str, is_so: impl Fn(&CbzApp) -> bool) {
        let start = Instant::now();
        while !is_so(&self.app) {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "waited until {what}"
            );
            self.draw(Vec::new());
            std::thread::sleep(Duration::from_millis(2));
        }
        self.draw(Vec::new());
    }

    fn press(&mut self, key: Key) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let mut events = vec![event(true)];
        // As from a keyboard: a letter comes as a key and as a text.
        let name = key.name();
        if name.len() == 1 {
            events.push(Event::Text(name.to_lowercase()));
        }
        self.draw(events);
        self.draw(vec![event(false)]);
    }

    fn point_at(&mut self, x: f32, y: f32) {
        self.draw(vec![Event::PointerMoved(pos2(x, y))]);
        self.draw(Vec::new());
    }

    fn comic(&self) -> PathBuf {
        self.app.book.path.clone().unwrap()
    }

    /// The guided view at a panel, once the panels of the page are found.
    fn panel(&mut self) -> usize {
        self.until("the panels are found", |app| {
            app.guide.on && app.guide.pending_stop.is_none()
        });
        match self.app.guide.place {
            Place::Panel(panel) => panel,
            other => panic!("not at a panel: {other:?}"),
        }
    }
}

#[test]
fn letters_typed_about_a_comic_are_no_shortcuts() {
    let mut rig = Rig::new("typing");
    let comic = rig.comic();
    (rig.app.library).tell_about(&rig.ctx, comic_id(&comic), comic);
    rig.draw(Vec::new());
    for _ in 0..20 {
        if rig.ctx.text_edit_focused() {
            break;
        }
        rig.press(Key::Tab);
    }
    assert!(rig.ctx.text_edit_focused(), "no field to type in");
    for key in [Key::M, Key::G, Key::D, Key::L, Key::P] {
        rig.press(key);
    }
    assert!(!rig.app.direction.rtl());
    assert!(!rig.app.guide.on);
    assert!(rig.app.spread_mode == SpreadMode::Single);
    assert!(!rig.app.library.is_open());
    assert!(!rig.app.overlays.panel_map);
    // Esc closes that window, and then the keys are for the page again.
    rig.press(Key::Escape);
    rig.press(Key::M);
    assert!(rig.app.direction.rtl());
}

#[test]
fn the_guided_view_goes_on_at_the_panel_it_was_left_at() {
    let mut rig = Rig::new("guided");
    rig.press(Key::D);
    rig.app.go_to_page(3);
    rig.until("both pages are there", |app| {
        app.visible_pages() == [3, 4]
            && [3, 4]
                .iter()
                .all(|page| app.comic.textures.contains_key(page))
    });
    rig.press(Key::G);
    for _ in 0..PANELS + 2 {
        rig.panel();
        rig.press(Key::Space);
    }
    let panel = rig.panel();
    assert_eq!((rig.app.book.page, panel), (4, 2));
    rig.press(Key::G);
    assert_eq!(rig.app.visible_pages(), [3, 4]);
    rig.press(Key::G);
    let panel = rig.panel();
    assert_eq!((rig.app.book.page, panel), (4, 2));

    // The same from the strip: the third row has two panels at the same height.
    rig.press(Key::G);
    rig.app.show_layout(SpreadMode::Scroll);
    rig.draw(Vec::new());
    rig.press(Key::G);
    rig.panel();
    let page = rig.app.book.page;
    while rig.panel() < 3 {
        rig.press(Key::Space);
    }
    rig.press(Key::G);
    rig.draw(Vec::new());
    rig.press(Key::G);
    let panel = rig.panel();
    assert_eq!((rig.app.book.page, panel), (page, 3));
}

#[test]
fn another_layout_keeps_the_page() {
    let mut rig = Rig::new("layout");
    rig.app.go_to_page(4);
    rig.draw(Vec::new());
    rig.app
        .choose_look(&rig.ctx.clone(), crate::find::Look::Strip);
    rig.draw(Vec::new());
    assert!(rig.app.spread_mode == SpreadMode::Scroll);
    assert_eq!(rig.app.book.page, 4);
    // Nobody chose two pages beside each other.
    assert!(rig.app.settings.comfort.usual_view.layout == SpreadMode::Single);
}

#[test]
fn the_page_under_the_pointer_is_turned() {
    let mut rig = Rig::new("turning");
    rig.press(Key::D);
    rig.app.go_to_page(3);
    rig.press(Key::P);
    rig.until("both pages are there", |app| app.visible_pages() == [3, 4]);
    let middle = rig.app.page_middle.unwrap();
    assert!(middle.x < 600.0, "the panel map takes room at the right");
    // Right of where the pages meet, but left of the middle of the window.
    rig.point_at(middle.x + 30.0, middle.y);
    rig.press(Key::R);
    assert_eq!((rig.app.quarters(3), rig.app.quarters(4)), (0, 1));
    // In the strip pages are not turned, so the key must not turn one unseen.
    rig.app.show_layout(SpreadMode::Scroll);
    rig.draw(Vec::new());
    let page = rig.app.book.page;
    let before = rig.app.quarters(page);
    rig.press(Key::R);
    assert_eq!(rig.app.quarters(page), before);
}

#[test]
fn a_comic_marked_as_unread_by_mistake_gets_its_place_back() {
    let mut rig = Rig::new("unread");
    rig.app.go_to_page(5);
    rig.draw(Vec::new());
    let (ctx, id) = (rig.ctx.clone(), comic_id(&rig.comic()));
    rig.app.mark_unread(&ctx, std::slice::from_ref(&id));
    rig.draw(Vec::new());
    assert_eq!(rig.app.book.page, 0);
    rig.app.take_undo(&ctx);
    rig.draw(Vec::new());
    assert_eq!(rig.app.book.page, 5);
    assert_eq!(rig.app.history.page_of(&rig.comic()), 5);
}

#[test]
fn esc_puts_the_panel_map_away_before_it_goes_to_the_library() {
    let mut rig = Rig::new("escape");
    rig.press(Key::P);
    assert!(rig.app.overlays.panel_map);
    rig.press(Key::Escape);
    assert!(!rig.app.overlays.panel_map && !rig.app.library.is_open());
    rig.press(Key::Escape);
    assert!(rig.app.library.is_open());
}

#[test]
fn a_page_can_be_typed_in_a_narrow_window_too() {
    for width in [1280.0, 480.0] {
        let mut rig = Rig::new(&format!("typed-page-{width}"));
        rig.size.x = width;
        rig.draw(Vec::new());
        rig.app.ask_for_page();
        rig.draw(Vec::new());
        rig.draw(Vec::new());
        assert!(rig.ctx.text_edit_focused(), "no field at {width}");
        rig.press(Key::Escape);
        assert!(rig.app.slider.typed.is_none());
        rig.press(Key::ArrowRight);
        assert_eq!(rig.app.book.page, 1);
    }
}
