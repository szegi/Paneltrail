//! Keeping the board between two starts of the program: one PNG for each picture and a list of
//! what is where. Two windows of the program share it: each adds what the other one saved.

use super::{Background, Board, Item};
use crate::extract::{Cutout, Prompt};
use crate::geometry::NormRect;
use crate::pins::Spot;
use crate::state::{self, AppState, write_file};
use image::RgbaImage;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

const LIST: &str = "board.json";
/// Held while the list is written.
const LOCK: &str = "board.lock";

#[derive(Serialize, Deserialize)]
struct Kept {
    id: u64,
    /// 0 in the lists of older versions.
    #[serde(default)]
    key: u64,
    revision: u64,
    page: Option<usize>,
    /// Only older versions write this instead of `source`.
    #[serde(default, skip_serializing)]
    comic: PathBuf,
    #[serde(default)]
    source: Option<Spot>,
    prompts: Vec<Prompt>,
    rect: NormRect,
    citation: String,
    on_canvas: bool,
    pos: [f32; 2],
    scale: f32,
    flipped: bool,
    #[serde(default)]
    angle: f32,
    #[serde(default)]
    rim: f32,
}

impl Kept {
    fn key(&self) -> u64 {
        if self.key == 0 {
            self.revision
        } else {
            self.key
        }
    }

    fn picture(&self) -> String {
        format!("{}.png", self.revision)
    }

    fn surroundings(&self) -> String {
        format!("{}-around.png", self.revision)
    }
}

#[derive(Default, Serialize, Deserialize)]
struct List {
    next_id: u64,
    #[serde(default)]
    canvas: [u32; 2],
    #[serde(default)]
    background: Background,
    items: Vec<Kept>,
}

/// What the writing thread gets: the list and its pictures.
type Order = (List, Vec<Arc<Cutout>>);

/// The folder of the board, once the program looked for it.
pub(super) struct Store {
    folder: PathBuf,
    loading: Option<Receiver<Vec<Item>>>,
    /// The objects this window has or had. One whose picture could not be read is not among them,
    /// so that it stays in the list and keeps its picture.
    known: HashSet<u64>,
    work: Option<(Sender<Order>, std::thread::JoinHandle<()>)>,
}

impl Board {
    /// Brings back the board of the last time; its pictures come in a moment.
    pub fn restore(&mut self, ctx: &egui::Context) {
        let folder = AppState::path().with_file_name("cutouts");
        self.restore_from(ctx, folder);
    }

    fn restore_from(&mut self, ctx: &egui::Context, folder: PathBuf) {
        let list: List = state::read_json(&folder.join(LIST));
        let mut store = Store {
            folder: folder.clone(),
            loading: None,
            known: HashSet::new(),
            work: None,
        };
        self.next_id = self.next_id.max(list.next_id);
        if list.canvas != [0; 2] {
            self.canvas = list.canvas;
            self.background = list.background;
        }
        if !list.items.is_empty() {
            let (tx, loading) = channel();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let items = list
                    .items
                    .into_iter()
                    .filter_map(|kept| load(&folder, kept));
                let _ = tx.send(items.collect());
                ctx.request_repaint();
            });
            store.loading = Some(loading);
        }
        self.store = Some(store);
    }

    /// Takes in what was loaded, and has changes written.
    pub(super) fn keep(&mut self) {
        let Some(store) = &mut self.store else { return };
        if let Some(loading) = &store.loading {
            use std::sync::mpsc::TryRecvError;
            match loading.try_recv() {
                Ok(mut items) => {
                    store.known = items.iter().map(|item| item.key).collect();
                    // What was cut out meanwhile lies on top.
                    items.append(&mut self.items);
                    self.items = items;
                    store.loading = None;
                    self.number_again();
                    self.start_afresh();
                }
                Err(TryRecvError::Disconnected) => store.loading = None,
                // Writing now would lose what is still on its way.
                Err(TryRecvError::Empty) => return,
            }
        }
        if std::mem::take(&mut self.unsaved) {
            self.write();
        }
    }

    fn write(&mut self) {
        let list = List {
            next_id: self.next_id,
            canvas: self.canvas,
            background: self.background,
            items: self.items.iter().map(kept).collect(),
        };
        let pictures = self.items.iter().map(|i| i.cutout.clone()).collect();
        let Some(store) = &mut self.store else { return };
        let folder = store.folder.clone();
        let known = &mut store.known;
        let (work, _) = store.work.get_or_insert_with(|| {
            let (tx, orders) = channel::<Order>();
            let mut known = std::mem::take(known);
            let writer = std::thread::spawn(move || {
                while let Ok(mut order) = orders.recv() {
                    // Only the newest counts.
                    while let Ok(newer) = orders.try_recv() {
                        order = newer;
                    }
                    save(&folder, order, &mut known);
                }
            });
            (tx, writer)
        });
        let _ = work.send((list, pictures));
    }

    /// Objects of two windows can have the same number.
    fn number_again(&mut self) {
        let mut taken = HashSet::new();
        let most = self.items.iter().map(|item| item.id).max().unwrap_or(0);
        self.next_id = self.next_id.max(most + 1);
        for item in &mut self.items {
            if !taken.insert(item.id) {
                item.id = self.next_id;
                self.next_id += 1;
            }
        }
    }

    /// Writes what is left and waits for it. To be called before the program ends.
    pub fn finish(&mut self) {
        self.settle();
        self.keep();
        if let Some((work, writer)) = self.store.as_mut().and_then(|store| store.work.take()) {
            drop(work);
            let _ = writer.join();
        }
    }
}

fn kept(item: &Item) -> Kept {
    Kept {
        id: item.id,
        key: item.key,
        revision: item.revision,
        page: item.page,
        comic: PathBuf::new(),
        source: item.source.clone(),
        prompts: item.prompts.clone(),
        rect: item.cutout.rect,
        citation: item.citation.clone(),
        on_canvas: item.on_canvas,
        pos: item.pos.into(),
        scale: item.scale,
        flipped: item.flipped,
        angle: item.angle,
        rim: item.rim,
    }
}

fn load(folder: &Path, kept: Kept) -> Option<Item> {
    let open = |name: String| Some(image::open(folder.join(name)).ok()?.into_rgba8());
    let cutout = Cutout {
        image: open(kept.picture())?,
        rect: kept.rect,
        around: open(kept.surroundings()),
    };
    let old = kept.page.filter(|_| kept.comic != PathBuf::new());
    let old = old.map(|page| {
        let id = crate::identity::comic_id(&kept.comic);
        Spot::shown(&kept.comic, &id, page, kept.rect)
    });
    Some(Item {
        id: kept.id,
        key: kept.key(),
        revision: kept.revision,
        page: kept.page,
        source: kept.source.or(old),
        prompts: kept.prompts,
        cutout: Arc::new(cutout),
        citation: kept.citation,
        texture: None,
        on_canvas: kept.on_canvas,
        pos: kept.pos.into(),
        scale: kept.scale,
        flipped: kept.flipped,
        angle: kept.angle,
        rim: kept.rim,
    })
}

/// Adds what another window saved since this one read the list. `known` are the objects this window
/// knows or knew: those it does not have any more were removed here.
fn merge(list: &mut List, other: List, known: &mut HashSet<u64>) {
    known.extend(list.items.iter().map(Kept::key));
    list.next_id = list.next_id.max(other.next_id);
    for kept in other.items {
        if known.contains(&kept.key()) {
            let ours = list.items.iter_mut().find(|ours| ours.key() == kept.key());
            // Changed there later than here.
            if let Some(ours) = ours.filter(|ours| ours.revision < kept.revision) {
                *ours = kept;
            }
        } else {
            list.items.push(kept);
        }
    }
}

/// Writes the pictures that are new, then the list, and only then removes pictures nobody needs.
fn save(folder: &Path, (mut list, pictures): Order, known: &mut HashSet<u64>) {
    if std::fs::create_dir_all(folder).is_err() {
        return;
    }
    // Given back when it is dropped. Without it the list is written all the same.
    let lock = std::fs::File::create(folder.join(LOCK));
    let _held = lock.and_then(|file| file.lock().map(|()| file));
    let write = |image: &RgbaImage, name: &str| {
        let path = folder.join(name);
        if path.exists() {
            return true;
        }
        let draft = path.with_extension(format!("{}.tmp", std::process::id()));
        let written = image.save_with_format(&draft, image::ImageFormat::Png);
        written.is_ok() && std::fs::rename(&draft, &path).is_ok()
    };
    let mut all_there = true;
    for (kept, cutout) in list.items.iter().zip(&pictures) {
        all_there &= write(&cutout.image, &kept.picture());
        if let Some(around) = &cutout.around {
            all_there &= write(around, &kept.surroundings());
        }
    }
    merge(&mut list, state::read_json(&folder.join(LIST)), known);
    let Ok(text) = serde_json::to_string(&list) else {
        return;
    };
    if !write_file(&folder.join(LIST), &text) || !all_there {
        return;
    }
    let mut needed = HashSet::new();
    for kept in &list.items {
        needed.extend([kept.picture(), kept.surroundings()]);
    }
    let names: Vec<String> = (std::fs::read_dir(folder).into_iter().flatten().flatten())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    // A list that could not be read may still be repaired, and then its pictures are needed.
    if names.iter().any(|name| name.starts_with("board.damaged-")) {
        return;
    }
    for name in names {
        if name.ends_with(".png") && !needed.contains(&name) {
            let _ = std::fs::remove_file(folder.join(name));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{cut, put};
    use super::*;

    fn wait_for(board: &mut Board) {
        for _ in 0..200 {
            board.keep();
            if !board.items.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("paneltrail-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    fn pictures(folder: &Path) -> usize {
        let files = std::fs::read_dir(folder).unwrap().flatten();
        let png = |e: &std::fs::DirEntry| e.path().extension().is_some_and(|e| e == "png");
        files.filter(png).count()
    }

    #[test]
    fn two_windows_keep_the_objects_of_each_other() {
        let folder = folder("two-boards");
        let ctx = egui::Context::default();
        let mut first = Board::default();
        first.restore_from(&ctx, folder.clone());
        put(&mut first, 0, cut(5), None);
        first.finish();
        let (mut one, mut two) = (Board::default(), Board::default());
        for board in [&mut one, &mut two] {
            board.restore_from(&ctx, folder.clone());
            wait_for(board);
        }
        put(&mut one, 1, cut(6), None);
        one.finish();
        two.remove(1);
        put(&mut two, 2, cut(7), None);
        two.finish();
        let mut last = Board::default();
        last.restore_from(&ctx, folder.clone());
        wait_for(&mut last);
        let mut widths: Vec<u32> = last.items.iter().map(|i| i.cutout.image.width()).collect();
        widths.sort_unstable();
        assert_eq!(widths, [6, 7]);
        assert_ne!(last.items[0].id, last.items[1].id);
        assert_eq!(pictures(&folder), 2);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn an_object_whose_picture_could_not_be_read_once_is_kept() {
        let folder = folder("absent-picture");
        let ctx = egui::Context::default();
        let mut board = Board::default();
        board.restore_from(&ctx, folder.clone());
        put(&mut board, 0, cut(5), None);
        put(&mut board, 1, cut(6), None);
        board.finish();
        let picture = folder.join(format!("{}.png", board.items[0].revision));
        let away = folder.join("away");
        std::fs::rename(&picture, &away).unwrap();
        let mut again = Board::default();
        again.restore_from(&ctx, folder.clone());
        wait_for(&mut again);
        assert_eq!(again.items.len(), 1);
        std::fs::rename(&away, &picture).unwrap();
        put(&mut again, 2, cut(7), None);
        again.finish();
        let mut last = Board::default();
        last.restore_from(&ctx, folder.clone());
        wait_for(&mut last);
        assert_eq!((last.items.len(), pictures(&folder)), (3, 3));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn pictures_stay_when_the_list_cannot_be_read() {
        let folder = folder("damaged-board");
        let ctx = egui::Context::default();
        let mut board = Board::default();
        board.restore_from(&ctx, folder.clone());
        put(&mut board, 0, cut(5), None);
        board.finish();
        std::fs::write(folder.join(LIST), "{ half").unwrap();
        let mut again = Board::default();
        again.restore_from(&ctx, folder.clone());
        put(&mut again, 0, cut(6), None);
        again.finish();
        assert_eq!(pictures(&folder), 2);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_board_is_there_after_a_restart() {
        let folder = folder("cutouts");
        let ctx = egui::Context::default();
        let mut board = Board::default();
        board.restore_from(&ctx, folder.clone());
        put(&mut board, 3, cut(7), None);
        put(&mut board, 4, cut(8), None);
        board.items[1].flipped = true;
        board.remove(1);
        board.finish();

        let mut again = Board::default();
        again.restore_from(&ctx, folder.clone());
        wait_for(&mut again);
        assert_eq!(again.items.len(), 1);
        let item = &again.items[0];
        assert_eq!((item.id, item.cutout.image.width()), (2, 8));
        assert!(item.flipped && !again.can_undo());
        // It belongs to its comic only.
        assert!(again.last_on_page(Path::new("two.cbz"), 4).is_none());
        let there = again.last_on_page(Path::new("one.cbz"), 4);
        assert_eq!(there.map(|i| i.id), Some(2));
        // Numbers are not given out twice.
        put(&mut again, 4, cut(9), None);
        assert_eq!(again.items[1].id, 3);
        // One picture for each object.
        again.finish();
        assert_eq!(pictures(&folder), 2);
        let _ = std::fs::remove_dir_all(folder);
    }
}
