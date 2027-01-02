//! A library folder as a real disk can have it: empty files and folders that are named as
//! comics, files that are not what their names say, folders nested very deep, odd names, files
//! that another program holds, a link that goes round in a circle and folders that are not
//! there. Looking through it, drawing covers and listing it must not panic or wait forever.

use super::{Troubles, tell, try_out, watch_panics, zip_of};
use crate::history::History;
use crate::library::LibrarySettings;
use crate::library::catalog::{self, Catalog, Place};
use std::path::{Path, PathBuf};

fn png() -> Vec<u8> {
    let page = image::RgbaImage::from_pixel(30, 45, image::Rgba([200, 30, 30, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    page.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn comic(path: &Path) {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).unwrap();
    }
    let pages = vec![("1.png".to_owned(), png()), ("2.png".to_owned(), png())];
    zip_of(path, zip::CompressionMethod::Stored, &pages);
}

/// Makes the odd library, and gives the files that are held open meanwhile.
fn odd_library(root: &Path) -> Vec<std::fs::File> {
    let write = |name: &str, bytes: &[u8]| {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    };
    comic(&root.join("Saga 001.cbz"));
    comic(&root.join("Saga 002.cbz"));
    write("empty.cbz", b"");
    write("a picture.cbz", &png());
    write("text.cbr", b"Rar! but not really");
    write("zeros.pdf", &[0; 4096]);
    write("no book.epub", b"PK\x03\x04");
    write(".hidden.cbz", b"");
    write("no extension", &png());
    write("UPPER.CBZ", b"x");
    // A folder named like a comic, with a comic in it.
    comic(&root.join("folder.cbz").join("inner 1.cbz"));
    let mut deep = root.join("deep");
    for level in 0..60 {
        deep.push(format!("{level}"));
    }
    comic(&deep.join("bottom.cbz"));
    for name in [
        "Łódź 漫画 🦇.cbz",
        " spaces .cbz",
        "dots...cbz",
        "#1 (of 3) [scan].cbz",
        "99999999999999999999999.cbz",
        "\u{202e}zbc.exe",
    ] {
        comic(&root.join("odd names").join(name));
    }
    for at in 0..300 {
        comic(&root.join("many").join(format!("Issue {at:03}.cbz")));
    }
    // A link to the folder it is in.
    #[cfg(windows)]
    let _ = std::os::windows::fs::symlink_dir(root, root.join("loop"));
    #[cfg(unix)]
    let _ = std::os::unix::fs::symlink(root, root.join("loop"));
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut held = Vec::new();
    // Held by another program without sharing, as a virus scanner or a sync can.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let locked = root.join("locked.cbz");
        comic(&locked);
        let file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&locked);
        held.extend(file.ok());
    }
    held
}

fn use_library(settings: LibrarySettings) {
    let Ok(mut catalog) = Catalog::read(settings.clone()) else {
        return;
    };
    for (id, path) in catalog.unsure() {
        if catalog::cover_of(&path, &id).is_ok() {
            catalog.prove(id);
        }
    }
    let mut history = History::default();
    for folder in &settings.folders {
        history.visit(&folder.join("Saga 001.cbz"), usize::MAX, 2, false);
    }
    let mut places = vec![Place::default()];
    for folder in &settings.folders {
        for at in [
            folder.clone(),
            folder.join("deep"),
            folder.join("many"),
            folder.join("missing"),
            folder.join(".."),
            PathBuf::from("/"),
            PathBuf::new(),
        ] {
            places.push(Place {
                at,
                ..Place::default()
            });
        }
    }
    places.extend([
        Place {
            find: "saga".into(),
            ..Place::default()
        },
        Place {
            find: "\u{0}%*?[".into(),
            unread: true,
            ..Place::default()
        },
        Place {
            stack: Some("Saga".into()),
            ..Place::default()
        },
        Place {
            stack: Some(String::new()),
            from: usize::MAX,
            ..Place::default()
        },
        Place {
            from: 61,
            ..Place::default()
        },
    ]);
    for place in &places {
        let shelf = catalog.shelf(place, &history);
        let json = serde_json::to_value(&shelf).unwrap();
        for entry in json["entries"].as_array().into_iter().flatten() {
            if let Some(id) = entry["id"].as_str()
                && let Some((path, _)) = catalog.find(id)
            {
                drop(catalog::cover_of(&path, id));
                drop(catalog.at_path(&path));
            }
        }
    }
    drop(catalog.find(""));
}

#[test]
#[ignore = "takes a while and changes how panics are reported"]
fn odd_folders_are_looked_through() {
    let root = std::env::temp_dir().join(format!("paneltrail-folders-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let held = odd_library(&root);
    watch_panics();
    let mut troubles = Troubles::new();
    let some_file = root.join("Saga 001.cbz");
    let folder_sets = [
        vec![root.clone()],
        vec![root.clone(), root.join("deep"), root.join("missing")],
        vec![root.join("missing")],
        vec![some_file],
        vec![PathBuf::new()],
    ];
    for (at, folders) in folder_sets.into_iter().enumerate() {
        for (by_folder, stacks) in [(false, false), (true, false), (false, true), (true, true)] {
            let settings = LibrarySettings {
                folders: folders.clone(),
                by_folder,
                stacks,
                model_names: false,
                ..LibrarySettings::default()
            };
            let what = format!("folders {at}, by folder {by_folder}, stacks {stacks}");
            try_out(&mut troubles, &what, move || use_library(settings));
        }
    }
    drop(held);
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::panic::take_hook();
    tell(&troubles);
    assert!(troubles.is_empty(), "{} kinds of trouble", troubles.len());
}
