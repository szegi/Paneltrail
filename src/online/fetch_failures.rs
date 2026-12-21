//! What saving a chapter does when the site does not give everything: the chapter is not
//! saved, the error says which page, and a busy site is asked again.

use super::error::OnlineError;
use super::fetch::{Progress, save_chapter};
use super::testsite::{Reply, load_mock, mock_answer, serve};
use super::types::{Chapter, Manga};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A folder of its own for what one test saves.
fn out_folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("pt-fetch-{name}-{}", std::process::id()))
}

/// Opens the mock chapter on a site that answers as `answer` says, and saves it.
fn save_from(
    name: &str,
    answer: impl Fn(&str) -> Reply + Send + 'static,
) -> (Result<PathBuf, OnlineError>, PathBuf) {
    let mut source = load_mock(serve(answer));
    let manga = Manga {
        key: "1".into(),
        title: "Tom & Jerry".into(),
        ..Default::default()
    };
    let chapter = Chapter {
        key: "c1".into(),
        chapter_number: Some(1.0),
        ..Default::default()
    };
    let folder = out_folder(name);
    let result = save_chapter(&mut source, &manga, &chapter, &folder, &|_| {});
    (result, folder)
}

#[test]
fn a_picture_that_is_gone_stops_the_chapter_and_names_the_page() {
    let (result, folder) = save_from("gone", |path| {
        if path == "/p/2.png" {
            Reply::status(404)
        } else {
            mock_answer(path)
        }
    });
    let error = result.unwrap_err();
    assert!(matches!(error, OnlineError::Network(_)), "{error:?}");
    assert!(error.to_string().starts_with("Page 2:"), "{error}");
    assert!(error.to_string().contains("404"), "{error}");
    assert!(!folder.exists(), "nothing is written for a half chapter");
}

#[test]
fn something_that_is_not_a_picture_is_refused() {
    let (result, folder) = save_from("html", |path| {
        if path == "/p/1.png" {
            Reply::html("<p>Please log in</p>")
        } else {
            mock_answer(path)
        }
    });
    let error = result.unwrap_err();
    assert!(matches!(error, OnlineError::Unreadable(_)), "{error:?}");
    assert!(error.to_string().starts_with("Page 1:"), "{error}");
    assert!(!folder.exists());
}

#[test]
fn a_busy_site_is_asked_again() {
    let asked = std::sync::Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    let (result, folder) = save_from("busy", move |path| {
        if path == "/p/1.png" && counted.fetch_add(1, Ordering::Relaxed) == 0 {
            let mut busy = Reply::status(503);
            busy.headers.push(("Retry-After", "0".into()));
            busy
        } else {
            mock_answer(path)
        }
    });
    let saved = result.expect("the second try gets the picture");
    assert!(saved.exists());
    assert_eq!(asked.load(Ordering::Relaxed), 2);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_chapter_without_pictures_is_not_saved() {
    let (result, folder) = save_from("empty", |path| {
        if path == "/c/c1" {
            Reply::html("<p>Sorry</p>")
        } else {
            mock_answer(path)
        }
    });
    let error = result.unwrap_err();
    assert!(error.to_string().contains("no pictures"), "{error}");
    assert!(!folder.exists());
}

#[test]
fn the_progress_ends_with_every_page() {
    let mut source = load_mock(serve(mock_answer));
    let manga = Manga {
        key: "1".into(),
        title: "Progress".into(),
        ..Default::default()
    };
    let chapter = Chapter {
        key: "c1".into(),
        ..Default::default()
    };
    let told = std::sync::Mutex::new(Vec::new());
    let folder = out_folder("progress");
    save_chapter(&mut source, &manga, &chapter, &folder, &|p| {
        told.lock().unwrap().push(p);
    })
    .unwrap();
    let told = told.into_inner().unwrap();
    assert_eq!(
        told.first(),
        Some(&Progress {
            pages: 0,
            total: 2,
            bytes: 0
        })
    );
    let last = told.last().unwrap();
    assert_eq!((last.pages, last.total), (2, 2));
    assert!(last.bytes > 0, "the size of what came is told");
    assert!(
        told.windows(2)
            .all(|w| w[0].pages <= w[1].pages && w[0].bytes <= w[1].bytes)
    );
    let _ = std::fs::remove_dir_all(folder);
}
