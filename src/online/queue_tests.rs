use super::*;
use std::time::Duration;

fn chapter(key: &str) -> Chapter {
    Chapter {
        key: key.into(),
        ..Default::default()
    }
}

fn manga() -> Manga {
    Manga {
        key: "m".into(),
        title: "Tom".into(),
        chapters: Some(vec![chapter("a"), chapter("b")]),
        ..Default::default()
    }
}

fn filled(keys: &[&str]) -> Queue {
    let mut queue = Queue::default();
    for key in keys {
        queue.add(&"en.mock".into(), &manga(), &chapter(key), false);
    }
    queue
}

fn ids(queue: &Queue) -> Vec<u64> {
    queue.items().iter().map(|i| i.id).collect()
}

#[test]
fn chapters_are_saved_one_at_a_time_in_order() {
    let mut queue = filled(&["a", "b", "c"]);
    let now = Instant::now();
    assert_eq!(queue.start_next(now).unwrap().chapter.key, "a");
    assert!(queue.start_next(now).is_none(), "one is being saved");
    queue.finish(1, Ok((PathBuf::from("a.cbz"), 10)));
    assert_eq!(queue.start_next(now).unwrap().chapter.key, "b");
    assert_eq!(queue.active(), 2);
}

#[test]
fn a_chapter_in_line_is_not_added_twice() {
    let mut queue = filled(&["a"]);
    assert!(!queue.add(&"en.mock".into(), &manga(), &chapter("a"), false));
    assert!(queue.add(&"en.other".into(), &manga(), &chapter("a"), false));
    assert_eq!(queue.items().len(), 2);
}

#[test]
fn a_saved_chapter_can_be_asked_for_again() {
    let mut queue = filled(&["a"]);
    queue.start_next(Instant::now());
    queue.finish(1, Ok((PathBuf::from("a.cbz"), 10)));
    assert!(queue.add(&"en.mock".into(), &manga(), &chapter("a"), false));
}

#[test]
fn the_list_of_chapters_is_not_kept_with_each() {
    assert!(filled(&["a"]).items()[0].manga.chapters.is_none());
}

#[test]
fn pausing_keeps_the_next_chapter_waiting() {
    let mut queue = filled(&["a", "b"]);
    queue.set_paused(true);
    assert!(queue.start_next(Instant::now()).is_none());
    queue.set_paused(false);
    assert!(queue.start_next(Instant::now()).is_some());
}

#[test]
fn progress_tells_how_much_is_in() {
    let mut queue = filled(&["a"]);
    queue.start_next(Instant::now());
    queue.progress(
        1,
        Progress {
            pages: 3,
            total: 12,
            bytes: 900,
        },
    );
    assert_eq!(queue.items()[0].fraction(), 0.25);
    queue.finish(1, Ok((PathBuf::from("a.cbz"), 900)));
    assert_eq!(queue.items()[0].fraction(), 1.0);
}

#[test]
fn progress_of_a_chapter_not_running_is_ignored() {
    let mut queue = filled(&["a"]);
    queue.progress(
        1,
        Progress {
            pages: 1,
            total: 2,
            bytes: 5,
        },
    );
    assert_eq!(queue.items()[0].fraction(), 0.0);
    queue.progress(99, Progress::default());
}

#[test]
fn a_failed_chapter_goes_last_when_tried_again() {
    let mut queue = filled(&["a", "b"]);
    queue.start_next(Instant::now());
    queue.finish(1, Err("The site answered 404".into()));
    assert_eq!(queue.failed(), 1);
    queue.retry(1);
    assert_eq!(ids(&queue), [2, 1]);
    assert_eq!(queue.failed(), 0);
    assert_eq!(queue.active(), 2);
}

#[test]
fn only_a_failed_chapter_can_be_tried_again() {
    let mut queue = filled(&["a", "b"]);
    queue.retry(1);
    assert_eq!(ids(&queue), [1, 2]);
}

#[test]
fn all_failed_chapters_are_tried_again_together() {
    let mut queue = filled(&["a", "b", "c"]);
    queue.finish(1, Err("x".into()));
    queue.finish(3, Err("y".into()));
    queue.retry_failed();
    assert_eq!(queue.failed(), 0);
    assert_eq!(ids(&queue), [2, 1, 3]);
}

#[test]
fn a_chapter_being_saved_cannot_be_removed() {
    let mut queue = filled(&["a", "b"]);
    queue.start_next(Instant::now());
    assert!(!queue.remove(1));
    assert!(queue.remove(2));
    assert_eq!(ids(&queue), [1]);
}

#[test]
fn clearing_forgets_only_the_saved_ones() {
    let mut queue = filled(&["a", "b", "c"]);
    queue.finish(1, Ok((PathBuf::from("a.cbz"), 1)));
    queue.finish(2, Err("no".into()));
    queue.clear_done();
    assert_eq!(ids(&queue), [2, 3]);
}

#[test]
fn speed_is_the_bytes_that_came_over_the_time_it_took() {
    let mut queue = filled(&["a"]);
    let start = Instant::now();
    queue.start_next(start);
    let later = start + Duration::from_secs(4);
    assert_eq!(queue.bytes_per_second(later), None, "nothing came yet");
    queue.progress(
        1,
        Progress {
            pages: 2,
            total: 9,
            bytes: 8000,
        },
    );
    assert_eq!(queue.bytes_per_second(later), Some(2000.0));
    assert_eq!(
        queue.bytes_per_second(start + Duration::from_millis(100)),
        None,
        "too early to tell"
    );
}

#[test]
fn sizes_are_written_in_the_unit_that_fits() {
    assert_eq!(size_text(512), "512 B");
    assert_eq!(size_text(850 * 1024), "850 KB");
    assert_eq!(size_text(12 * 1024 * 1024 + 400 * 1024), "12.4 MB");
    assert_eq!(size_text(3 * 1024 * 1024 * 1024), "3.00 GB");
}
