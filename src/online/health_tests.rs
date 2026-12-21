use super::*;
use crate::online::testsite::{Reply, load_mock, mock_answer, serve};

fn report_for(answer: impl Fn(&str) -> Reply + Send + 'static) -> Report {
    run(&mut load_mock(serve(answer)))
}

fn steps_of(report: &Report) -> Vec<Step> {
    report.checks.iter().map(|c| c.step).collect()
}

#[test]
fn a_working_source_passes_all_four_steps() {
    let report = report_for(mock_answer);
    assert!(report.healthy(), "{report:?}");
    assert_eq!(
        steps_of(&report),
        [Step::Titles, Step::Chapters, Step::Pages, Step::Picture]
    );
    let said = |i: usize| report.checks[i].result.clone().unwrap();
    assert_eq!(said(0), "search found 2 titles");
    assert_eq!(said(1), "\"Tom & Jerry\" has 1 chapter");
    assert_eq!(said(2), "Ch. 1 - The Start has 2 pages");
}

#[test]
fn a_search_that_finds_nothing_falls_back_to_the_first_list() {
    let report = report_for(|path| {
        if path.starts_with("/search") {
            Reply::html("<p>nothing</p>")
        } else {
            mock_answer(path)
        }
    });
    assert!(report.healthy(), "{report:?}");
    let said = report.checks[0].result.clone().unwrap();
    assert!(said.starts_with("search found nothing;"), "{said}");
}

#[test]
fn no_titles_anywhere_stops_at_the_first_step() {
    let report = report_for(|_| Reply::html("<p>nothing</p>"));
    assert!(!report.healthy());
    assert_eq!(steps_of(&report), [Step::Titles]);
    assert_eq!(report.failure().unwrap().step, Step::Titles);
}

#[test]
fn a_title_that_cannot_be_opened_is_told_apart_from_a_missing_picture() {
    let report = report_for(|path| {
        if path.starts_with("/m/") {
            Reply::status(500)
        } else {
            mock_answer(path)
        }
    });
    assert_eq!(steps_of(&report), [Step::Titles, Step::Chapters]);
    assert_eq!(report.failure().unwrap().step, Step::Chapters);
}

#[test]
fn a_chapter_without_pages_stops_at_the_pages() {
    let report = report_for(|path| {
        if path.starts_with("/c/") {
            Reply::html("<p>moved</p>")
        } else {
            mock_answer(path)
        }
    });
    assert_eq!(report.failure().unwrap().step, Step::Pages);
    assert_eq!(report.checks.len(), 3);
}

#[test]
fn a_picture_that_is_gone_is_the_last_step_to_fail() {
    let report = report_for(|path| {
        if path.starts_with("/p/") {
            Reply::status(404)
        } else {
            mock_answer(path)
        }
    });
    let failure = report.failure().expect("the picture fails");
    assert_eq!(failure.step, Step::Picture);
    assert!(
        failure
            .result
            .clone()
            .unwrap_err()
            .to_string()
            .contains("404")
    );
    assert!(!report.healthy());
}
