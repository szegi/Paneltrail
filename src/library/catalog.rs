//! The library for other devices: the same folders, stacks and comics as on the sheet, without
//! anything drawn.

use super::covers::{cover, cover_folder};
use super::{Comic, Item, Library, LibrarySettings, Order, Shown, onwards, scan};
use crate::history::History;
use crate::identity;
use crate::series::order::next_in_folder;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// Which part of the library a device asks for.
#[derive(Clone, Debug, Default)]
pub struct Place {
    /// The folder within the library.
    pub at: PathBuf,
    /// The stack that is open, by its key.
    pub stack: Option<String>,
    /// Looked for in all folders below.
    pub find: String,
    pub unread: bool,
    /// The first entry wanted.
    pub from: usize,
}

/// Something on the sheet, as the page in the browser gets it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Entry {
    Folder {
        name: String,
        at: String,
        comics: usize,
        cover: Option<String>,
    },
    Stack {
        name: String,
        stack: String,
        comics: usize,
        read: f32,
        cover: Option<String>,
    },
    Comic {
        title: String,
        id: String,
        read: Option<f32>,
    },
}

#[derive(Clone, Debug, Serialize)]
pub struct Begun {
    pub id: String,
    pub title: String,
    pub page: usize,
    /// None for the next issue of a series, which was not opened yet.
    pub pages: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct Shelf {
    /// The name of the open folder or stack; empty at the top.
    pub name: String,
    /// Comics to go on with, at the top of the library only.
    pub begun: Vec<Begun>,
    pub entries: Vec<Entry>,
    /// How many entries there are, with those that were not sent.
    pub total: usize,
}

/// The comics in the shared folders.
pub struct Catalog {
    library: Library,
    settings: LibrarySettings,
}

impl Catalog {
    /// Entries sent at once.
    pub const PART: usize = 60;

    /// Looks through the folders of `settings`, which takes a while. Fails if none of them can
    /// be read.
    pub fn read(settings: LibrarySettings) -> Result<Self, String> {
        let found = scan(&settings.folders)?;
        let sized = |comic: &Comic| (comic.path.clone(), comic.size);
        identity::learn(found.comics.iter().map(sized));
        let mut library = Library {
            folders: settings.folders.clone(),
            comics: found.comics,
            ..Library::default()
        };
        // What an ordinary archive holds is known if it has a cover.
        let proven = library
            .comics
            .iter()
            .filter(|c| cover_file(&c.id).is_file());
        library.proven = proven.map(|c| c.id.clone()).collect();
        library.join_names();
        if settings.model_names {
            library.names();
        }
        Ok(Self { library, settings })
    }

    /// Ordinary archives and documents that may not be comics. They are not listed until
    /// [`prove`](Self::prove) says that they are.
    pub fn unsure(&self) -> Vec<(String, PathBuf)> {
        let comics = self.library.comics.iter();
        let unsure = comics.filter(|c| c.unsure && !self.library.proven.contains(&c.id));
        unsure.map(|c| (c.id.clone(), c.path.clone())).collect()
    }

    pub fn prove(&mut self, id: String) {
        self.library.proven.insert(id);
    }

    fn comic(&self, id: &str) -> Option<&Comic> {
        self.library.comics.iter().find(|comic| comic.id == id)
    }

    /// The file and the title of a comic.
    pub fn find(&self, id: &str) -> Option<(PathBuf, String)> {
        let comic = self.comic(id)?;
        Some((comic.path.clone(), comic.title.clone()))
    }

    /// The comic in a file, if the file is in a shared folder.
    pub fn at_path(&self, path: &Path) -> Option<(String, String)> {
        let mut comics = self.library.comics.iter();
        let comic = comics.find(|c| c.places().any(|(place, _)| place == path))?;
        Some((comic.id.clone(), comic.title.clone()))
    }

    pub fn shelf(&mut self, place: &Place, history: &History) -> Shelf {
        let library = &mut self.library;
        library.at.clone_from(&place.at);
        library.stack.clone_from(&place.stack);
        library.filter.clone_from(&place.find);
        library.shown = if place.unread {
            Shown::Unread
        } else {
            Shown::All
        };
        // By name wherever a series is open: its comics are read in this order.
        let order = match place.stack {
            Some(_) => Order::Name,
            None => self.settings.order,
        };
        let settings = LibrarySettings {
            order,
            ..self.settings.clone()
        };
        let items = library.items(&library.listed(history, order), &settings);
        let entries = items.iter().skip(place.from).take(Self::PART);
        let entries = entries.map(|item| self.entry(item)).collect();
        let top = place.at.as_os_str().is_empty() && place.stack.is_none();
        let plain = place.find.trim().is_empty() && !place.unread && place.from == 0;
        Shelf {
            name: self.name_of(place),
            begun: if top && plain {
                self.begun(history)
            } else {
                Vec::new()
            },
            entries,
            total: items.len(),
        }
    }

    fn name_of(&self, place: &Place) -> String {
        if let Some(stack) = &place.stack {
            let mut series = self.library.comics.iter();
            let name = series.find_map(|comic| {
                let (key, name) = self.library.series_of(comic, &self.settings);
                name.filter(|_| key == stack).map(str::to_owned)
            });
            return name.unwrap_or_default();
        }
        let name = place.at.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    fn entry(&self, item: &Item) -> Entry {
        let comics = &self.library.comics;
        let first = |of: &[usize]| of.first().map(|&index| comics[index].id.clone());
        match item {
            Item::Folder(folder) => Entry::Folder {
                name: folder.name.clone(),
                at: folder.path.to_string_lossy().into_owned(),
                comics: folder.comics.len(),
                cover: first(&folder.comics),
            },
            Item::Stack(stack) => Entry::Stack {
                name: stack.name.clone(),
                stack: stack.key.clone(),
                comics: stack.comics.len(),
                read: stack.read,
                cover: first(&stack.comics),
            },
            Item::Comic {
                index, progress, ..
            } => Entry::Comic {
                title: comics[*index].title.clone(),
                id: comics[*index].id.clone(),
                read: *progress,
            },
        }
    }

    /// Only comics from the shared folders: others must not even be named.
    fn begun(&self, history: &History) -> Vec<Begun> {
        let shared = |path: &Path| self.at_path(path).is_some();
        let place_of =
            |entry: &crate::history::Entry| shared(&entry.path).then(|| entry.path.clone());
        let begun = onwards::begun(history, place_of, |path| {
            next_in_folder(path).filter(|next| shared(next))
        });
        let begun = begun.into_iter().map(|comic| Begun {
            id: comic.id,
            title: comic.title,
            page: comic.page,
            pages: comic.total,
        });
        begun.collect()
    }
}

fn cover_file(id: &str) -> PathBuf {
    cover_folder().join(format!("{id}.jpg"))
}

/// The cover of a comic as a small JPEG, made if there is none yet.
pub fn cover_of(comic: &Path, id: &str) -> Result<Vec<u8>, String> {
    let file = cover_file(id);
    crate::loader::guarded(|| cover(comic, &file, false))?;
    std::fs::read(&file).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_see_the_shared_folders_only() {
        let root = std::env::temp_dir().join(format!("paneltrail-catalog-{}", std::process::id()));
        let (shared, private) = (root.join("shared"), root.join("private"));
        std::fs::create_dir_all(shared.join("DC")).unwrap();
        std::fs::create_dir_all(&private).unwrap();
        let write = |path: PathBuf| std::fs::write(path, [0; 9]).unwrap();
        write(shared.join("Saga 1.cbz"));
        write(shared.join("Saga 2.cbz"));
        write(shared.join("DC").join("Red Skull.cbz"));
        write(private.join("Secret.cbz"));
        let settings = LibrarySettings {
            folders: vec![shared.clone()],
            by_folder: true,
            ..LibrarySettings::default()
        };
        let mut catalog = Catalog::read(settings).unwrap();
        let mut history = History::default();
        history.visit(&private.join("Secret.cbz"), 3, 20, false);
        history.visit(&shared.join("Saga 1.cbz"), 4, 20, false);
        let names = |shelf: &Shelf| -> Vec<String> {
            let name = |entry: &Entry| match entry {
                Entry::Folder { name, comics, .. } => format!("{name}/{comics}"),
                Entry::Stack { name, comics, .. } => format!("{name} x{comics}"),
                Entry::Comic { title, .. } => title.clone(),
            };
            shelf.entries.iter().map(name).collect()
        };

        let top = catalog.shelf(&Place::default(), &history);
        assert_eq!(names(&top), ["DC/1", "Saga x2"]);
        let begun: Vec<&str> = top.begun.iter().map(|b| b.title.as_str()).collect();
        assert_eq!(begun, ["Saga 1"]);
        let Entry::Stack { stack, read, .. } = &top.entries[1] else {
            panic!("a series lies on a stack");
        };
        assert!((read - 0.125).abs() < 1e-6);

        let open = Place {
            stack: Some(stack.clone()),
            ..Place::default()
        };
        let series = catalog.shelf(&open, &history);
        assert_eq!(
            (names(&series), series.name.as_str()),
            (vec!["Saga 1".into(), "Saga 2".into()], "Saga")
        );
        assert!(series.begun.is_empty());

        let inside = Place {
            at: "DC".into(),
            ..Place::default()
        };
        assert_eq!(names(&catalog.shelf(&inside, &history)), ["Red Skull"]);
        // A path from a device is only compared with names and never opened.
        for at in ["..", "../private", "/", "DC/../.."] {
            let outside = Place {
                at: at.into(),
                ..Place::default()
            };
            assert!(catalog.shelf(&outside, &history).entries.is_empty());
        }
        let find = Place {
            find: "skull".into(),
            ..Place::default()
        };
        assert_eq!(names(&catalog.shelf(&find, &history)), ["Red Skull"]);
        let unread = Place {
            unread: true,
            ..Place::default()
        };
        assert_eq!(names(&catalog.shelf(&unread, &history)), ["DC/1", "Saga 2"]);
        assert!(catalog.at_path(&private.join("Secret.cbz")).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
