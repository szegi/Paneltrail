//! Keeps what is listed from frame to frame: with tens of thousands of comics, putting the list
//! together takes longer than a frame may.

use super::menu::read_in;
use super::{Item, Library, LibrarySettings, Order, Shown};
use crate::history::History;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

pub(super) struct Listing {
    choices: Choices,
    items: Arc<Vec<Item>>,
}

/// All that decides what is listed.
#[derive(PartialEq)]
struct Choices {
    filter: String,
    shown: Shown,
    order: Order,
    /// The folder, going folder by folder.
    at: Option<PathBuf>,
    stacks: bool,
    stack: Option<String>,
    /// Whether names are joined, those a small model finds alike too, and taken from a model.
    names: [bool; 3],
    history: u64,
    changes: u64,
}

/// Changes when a comic is read further.
fn state_of(history: &History) -> u64 {
    let mut state = DefaultHasher::new();
    for (place, entry) in history.listed() {
        let read = (entry.page, entry.reached, entry.total_pages);
        (place, &entry.id, read).hash(&mut state);
    }
    state.finish()
}

impl Library {
    /// The items on the sheet, put together again only if something changed.
    pub(super) fn listing(
        &mut self,
        history: &History,
        settings: &LibrarySettings,
    ) -> Arc<Vec<Item>> {
        let choices = Choices {
            filter: self.filter.clone(),
            shown: self.shown,
            order: settings.order,
            at: settings.by_folder.then(|| self.at.clone()),
            stacks: settings.has_stacks(),
            stack: self.stack.clone(),
            names: [
                settings.join_names,
                settings.like_names,
                settings.model_names,
            ],
            history: state_of(history),
            changes: self.changes,
        };
        if let Some(last) = self.listing.as_ref().filter(|l| l.choices == choices) {
            return last.items.clone();
        }
        let on = |(_, e): (usize, &crate::history::Entry)| (e.id.clone(), (e.page, e.total_pages));
        self.pages = history.listed().map(on).collect();
        (self.read, self.finished) = read_in(history);
        let items = Arc::new(self.items(&self.listed(history, settings.order), settings));
        self.listing = Some(Listing {
            choices,
            items: items.clone(),
        });
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_made_again_only_after_a_change() {
        let folder =
            std::env::temp_dir().join(format!("paneltrail-listing-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["Saga 1.cbz", "Thorgal.cbz", "pack.zip"] {
            std::fs::write(folder.join(name), name).unwrap();
        }
        let comics = super::super::scan(std::slice::from_ref(&folder)).unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        let mut library = Library {
            comics: comics.comics,
            ..Library::default()
        };
        let mut settings = LibrarySettings::default();
        let mut history = History::default();
        let first = library.listing(&history, &settings);
        assert_eq!(first.len(), 2);
        assert!(Arc::ptr_eq(&first, &library.listing(&history, &settings)));

        library.filter = "saga".into();
        assert_eq!(library.listing(&history, &settings).len(), 1);
        library.filter.clear();
        let pack = library.comics.iter().find(|c| c.unsure).unwrap().id.clone();
        library.proven.insert(pack);
        library.changes += 1;
        assert_eq!(library.listing(&history, &settings).len(), 3);

        let before = library.listing(&history, &settings);
        settings.order = Order::Newest;
        let newest = library.listing(&history, &settings);
        assert!(!Arc::ptr_eq(&before, &newest));
        history.entries.push(crate::history::Entry {
            view: None,
            panels: 0,
            at: 0,
            id: library.comics[0].id.clone(),
            page: 3,
            total_pages: 20,
            path: PathBuf::new(),
            reached: 3,
            hidden: false,
            marked: false,
            part: 0.0,
        });
        assert!(!Arc::ptr_eq(&newest, &library.listing(&history, &settings)));
    }
}
