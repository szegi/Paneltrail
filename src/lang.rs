//! The language of the interface. What is on screen is written in English in the code; [`tr`]
//! gives it in the reader's language, from a list of texts in `lang/pl.txt`. A text that is not
//! in the list stays in English.

use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, OnceLock, PoisonError, RwLock};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    /// "System" was a choice of its own before 0.12.0 came out.
    #[default]
    #[serde(alias = "System")]
    English,
    Polish,
}

impl Language {
    pub const ALL: [Self; 2] = [Self::English, Self::Polish];

    /// Each in itself, so that everybody finds their own.
    pub fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Polish => "Polski",
        }
    }
}

/// English until the program says otherwise, also in tests.
static POLISH: AtomicBool = AtomicBool::new(false);

/// Called every frame.
pub fn set(language: Language) {
    POLISH.store(language == Language::Polish, Ordering::Relaxed);
}

/// The language of the system, as two letters. Pages are translated into it at first.
pub fn of_system() -> &'static str {
    static CODE: OnceLock<String> = OnceLock::new();
    CODE.get_or_init(|| code_of(&system_name()))
}

fn code_of(name: &str) -> String {
    let code = name.split(['-', '_', '.']).next().unwrap_or_default();
    if code.len() == 2 {
        code.to_lowercase()
    } else {
        "en".to_owned()
    }
}

#[cfg(windows)]
fn system_name() -> String {
    use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
    let mut name = [0; 85];
    // SAFETY: the function gets the length of the buffer with it.
    let length = unsafe {
        let language = u32::from(GetUserDefaultUILanguage());
        LCIDToLocaleName(language, Some(&mut name), 0)
    };
    let length = usize::try_from(length - 1).unwrap_or(0);
    String::from_utf16_lossy(&name[..length.min(name.len())])
}

#[cfg(not(windows))]
fn system_name() -> String {
    let set = |name| std::env::var(name).ok().filter(|value| !value.is_empty());
    let names = ["LC_ALL", "LC_MESSAGES", "LANG"];
    names.into_iter().find_map(set).unwrap_or_default()
}

/// The texts of reading online, which a build without it does not hold.
#[cfg(feature = "online")]
macro_rules! online_list {
    () => {
        include_str!("lang/pl_online.txt")
    };
}
#[cfg(not(feature = "online"))]
macro_rules! online_list {
    () => {
        ""
    };
}

/// English and Polish, one below the other. `{}` stands for what changes, such as a number or a
/// name; in Polish `{1}` and `{2}` put them in another order.
const LIST: &str = concat!(include_str!("lang/pl.txt"), "\n", online_list!());

struct Pattern {
    /// What stands before, between and after the places that change.
    parts: Vec<&'static str>,
    polish: String,
}

#[derive(Default)]
struct List {
    exact: HashMap<&'static str, &'static str>,
    patterns: Vec<Pattern>,
}

static POLISH_LIST: LazyLock<List> = LazyLock::new(|| read(LIST));

fn pairs(list: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mut lines = list.lines().filter(|line| {
        let line = line.trim();
        !line.is_empty() && !line.starts_with("##")
    });
    std::iter::from_fn(move || Some((lines.next()?, lines.next()?)))
}

fn read(list: &'static str) -> List {
    let mut all = List::default();
    for (english, polish) in pairs(list) {
        if english.contains("{}") {
            all.patterns.push(Pattern {
                parts: english.split("{}").collect(),
                polish: polish.to_owned(),
            });
        } else {
            all.exact.insert(english, polish);
        }
    }
    // The ones that say most first: "Page {} of {}" before "Page {}".
    let said = |pattern: &Pattern| pattern.parts.iter().map(|part| part.len()).sum::<usize>();
    all.patterns
        .sort_by_key(|pattern| std::cmp::Reverse(said(pattern)));
    all
}

impl Pattern {
    fn fill(&self, text: &str) -> Option<String> {
        let (first, rest) = self.parts.split_first()?;
        let (last, between) = rest.split_last()?;
        let mut left = text.strip_prefix(first)?;
        let mut found = Vec::new();
        for part in between {
            let at = left.find(part)?;
            found.push(&left[..at]);
            left = &left[at + part.len()..];
        }
        found.push(left.strip_suffix(last)?);
        // "{} left" is about a time or a number, not about any words that end so.
        let letters = |part: &&str| part.chars().filter(|c| c.is_alphabetic()).count();
        let said: usize = self.parts.iter().map(letters).sum();
        let counts = found[0].starts_with(|c: char| c.is_ascii_digit() || "~<".contains(c))
            || ["Ctrl", "Cmd"].contains(&found[0]);
        if first.is_empty() && said < 10 && !counts {
            return None;
        }
        let mut polish = self.polish.clone();
        for (at, value) in found.iter().enumerate() {
            let value = translated(value).unwrap_or_else(|| (*value).to_owned());
            let named = format!("{{{}}}", at + 1);
            if polish.contains(&named) {
                polish = polish.replace(&named, &value);
            } else {
                polish = polish.replacen("{}", &value, 1);
            }
        }
        Some(polish)
    }
}

fn translated(text: &str) -> Option<String> {
    let list = &*POLISH_LIST;
    if let Some(polish) = list.exact.get(text) {
        return Some((*polish).to_owned());
    }
    // Something in brackets that is no key: "{} ({}% of your reading time)".
    let bracketed = |p: &&Pattern| p.parts[0].is_empty() && p.parts[1].starts_with(" (");
    let mut bracketed = list.patterns.iter().filter(bracketed);
    if let Some(polish) = bracketed.find_map(|pattern| pattern.fill(text)) {
        return Some(polish);
    }
    // "Guided (G)": the key stays.
    if let Some((name, key)) = text.strip_suffix(')').and_then(|t| t.rsplit_once(" ("))
        && let Some(polish) = list.exact.get(name)
    {
        return Some(format!("{polish} ({key})"));
    }
    // What went wrong with a page is a text of its own, whatever it says.
    if let Some((page, said)) = text.strip_prefix("Page ").and_then(|t| t.split_once(": "))
        && page.chars().all(|c| c.is_ascii_digit())
        && let Some(said) = translated(said)
    {
        return Some(format!("Strona {page}: {said}"));
    }
    list.patterns.iter().find_map(|pattern| pattern.fill(text))
}

/// The texts of the last frames, so that each is looked up once.
static KNOWN: LazyLock<RwLock<HashMap<String, Option<String>>>> = LazyLock::new(RwLock::default);
const MOST_KNOWN: usize = 4000;

/// A text of the interface in the reader's language.
pub fn tr(text: impl AsRef<str>) -> String {
    let text = text.as_ref();
    if !POLISH.load(Ordering::Relaxed) {
        return text.to_owned();
    }
    let known = KNOWN.read().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = known.get(text) {
        return found.as_deref().unwrap_or(text).to_owned();
    }
    drop(known);
    let found = translated(text);
    let mut known = KNOWN.write().unwrap_or_else(PoisonError::into_inner);
    if known.len() >= MOST_KNOWN {
        known.clear();
    }
    let given = found.clone().unwrap_or_else(|| text.to_owned());
    known.insert(text.to_owned(), found);
    given
}

/// The words that go with a number, which Polish has three forms of: 1 strona, 3 strony, 5 stron.
pub fn counted(
    n: usize,
    (one, many): (&'static str, &'static str),
    polish: [&'static str; 3],
) -> &'static str {
    if !POLISH.load(Ordering::Relaxed) {
        return if n == 1 { one } else { many };
    }
    polish[polish_form(n)]
}

fn polish_form(n: usize) -> usize {
    match (n, n % 10, n % 100) {
        (1, ..) => 0,
        (_, 2..=4, tens) if !(12..=14).contains(&tens) => 1,
        _ => 2,
    }
}

/// "p." or what a page is called in the reader's language, before its number.
pub fn page_mark() -> &'static str {
    if POLISH.load(Ordering::Relaxed) {
        "s."
    } else {
        "p."
    }
}

const MONTHS: [(&str, &str, &str); 12] = [
    ("styczeń", "stycznia", "sty"),
    ("luty", "lutego", "lut"),
    ("marzec", "marca", "mar"),
    ("kwiecień", "kwietnia", "kwi"),
    ("maj", "maja", "maj"),
    ("czerwiec", "czerwca", "cze"),
    ("lipiec", "lipca", "lip"),
    ("sierpień", "sierpnia", "sie"),
    ("wrzesień", "września", "wrz"),
    ("październik", "października", "paź"),
    ("listopad", "listopada", "lis"),
    ("grudzień", "grudnia", "gru"),
];
const DAYS: [&str; 7] = [
    "poniedziałek",
    "wtorek",
    "środa",
    "czwartek",
    "piątek",
    "sobota",
    "niedziela",
];

fn month_of(date: NaiveDate) -> Option<(&'static str, &'static str, &'static str)> {
    let polish = POLISH.load(Ordering::Relaxed);
    polish.then(|| MONTHS[date.month0() as usize])
}

/// "3 May 2026"
pub fn day(date: NaiveDate) -> String {
    match month_of(date) {
        Some((_, month, _)) => format!("{} {month} {}", date.day(), date.year()),
        None => date.format("%-d %B %Y").to_string(),
    }
}

/// "3 May"
pub fn day_short(date: NaiveDate) -> String {
    match month_of(date) {
        Some((_, _, month)) => format!("{} {month}", date.day()),
        None => date.format("%-d %b").to_string(),
    }
}

/// "Sunday, 3 May 2026"
pub fn day_long(date: NaiveDate) -> String {
    let weekday = date.weekday().num_days_from_monday() as usize;
    match month_of(date) {
        Some(_) => format!("{}, {}", DAYS[weekday], day(date)),
        None => date.format("%A, %-d %B %Y").to_string(),
    }
}

/// "May 2026"
pub fn month_long(date: NaiveDate) -> String {
    match month_of(date) {
        Some((month, ..)) => format!("{month} {}", date.year()),
        None => date.format("%B %Y").to_string(),
    }
}

/// "May"
pub fn month_short(date: NaiveDate) -> String {
    match month_of(date) {
        Some((_, _, month)) => month.to_owned(),
        None => date.format("%b").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_found_whole_with_its_key_or_by_its_pattern() {
        let list = "Close\nZamknij\n\nPage {} of {}\nStrona {} z {}\n\nPage {}\nStrona {}\n\n\
                    {} in {}\nW {2} jest {1}\n";
        let list = read(list);
        assert_eq!(list.exact["Close"], "Zamknij");
        let fill = |text| list.patterns.iter().find_map(|p| p.fill(text));
        assert_eq!(fill("Page 3 of 20").as_deref(), Some("Strona 3 z 20"));
        assert_eq!(fill("Page 3").as_deref(), Some("Strona 3"));
        assert_eq!(fill("2 in ten").as_deref(), Some("W ten jest 2"));
        // Too little is said here to tell a text of the program from a name.
        assert_eq!(fill("Death in Venice"), None);
        assert_eq!(fill("nothing"), None);
        assert_eq!(translated("Close (Esc)").as_deref(), Some("Zamknij (Esc)"));
    }

    #[test]
    fn what_went_wrong_with_a_page_is_in_one_language() {
        let said =
            "Page 3: The offline reader is not downloaded yet (60 MB). Download it in Settings.";
        let polish = translated(said).unwrap();
        assert!(polish.starts_with("Strona 3: "), "{polish}");
        assert!(!polish.contains("offline reader"), "{polish}");
    }

    #[test]
    fn what_is_wrong_with_a_comic_is_told_in_polish() {
        for text in [
            crate::archive::EMPTY_FILE,
            "No supported images found in this archive.",
            "Failed to open PDF (encrypted PDFs are not supported): x",
            "Failed to read PDF file: x",
            "Less than a minute left",
        ] {
            assert!(translated(text).is_some(), "{text}");
        }
    }

    #[test]
    fn the_list_is_whole() {
        let holes = |text: &str| {
            text.matches("{}").count()
                + (1..5)
                    .filter(|n| text.contains(&format!("{{{n}}}")))
                    .count()
        };
        let mut seen = std::collections::HashSet::new();
        for (english, polish) in pairs(LIST) {
            assert!(seen.insert(english), "twice: {english}");
            assert_eq!(holes(english), holes(polish), "{english}\n{polish}");
            assert!(
                english.trim() == english && polish.trim() == polish,
                "{english}"
            );
        }
        let lines = LIST
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with("##"));
        assert_eq!(lines.count() % 2, 0);
    }

    /// Names and signs that are the same in every language.
    #[cfg(feature = "online")]
    const SAME: &[&str] = &[
        "Esc",
        "Incognito",
        "Paneltrail",
        "GitHub",
        "Komaz",
        "Apache License 2.0",
        "GIF",
        "MP4",
        "WebM",
        "https://…/index.min.json",
    ];

    #[cfg(feature = "online")]
    /// The texts written out in the calls of `tr`. Those put together from parts are not seen.
    fn written_out(code: &str) -> Vec<String> {
        let calls = code.match_indices("tr(").filter(|(at, _)| {
            let before = code[..*at].chars().next_back();
            before.is_none_or(|c| !c.is_alphanumeric() && c != '_')
        });
        let text = |(at, call): (usize, &str)| {
            let inside = code[at + call.len()..].trim_start().strip_prefix('"')?;
            let mut text = String::new();
            let mut letters = inside.chars().peekable();
            loop {
                match letters.next()? {
                    '"' => return Some(text),
                    '\\' => match letters.next()? {
                        'n' => text.push('\n'),
                        '\n' => while letters.next_if(|c| c.is_whitespace()).is_some() {},
                        'u' => {
                            let code: String = letters.by_ref().take_while(|c| *c != '}').collect();
                            let code = u32::from_str_radix(code.trim_start_matches('{'), 16);
                            text.extend(code.ok().and_then(char::from_u32));
                        }
                        other => text.push(other),
                    },
                    other => text.push(other),
                }
            }
        };
        calls.filter_map(text).collect()
    }

    /// The texts of reading online are left out of the list with it, but not out of the code.
    #[cfg(feature = "online")]
    #[test]
    fn every_text_of_the_program_is_in_the_list() {
        let mut folders = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let (mut seen, mut missing) = (0, Vec::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let code = std::fs::read_to_string(&path).unwrap();
                    // Windows may have checked it out with its own line ends.
                    let code = code.replace("\r\n", "\n");
                    let code = code.split("\n#[cfg(test)]\nmod tests").next().unwrap();
                    for text in written_out(code) {
                        seen += 1;
                        let words = text.chars().filter(|c| c.is_alphabetic()).count() > 1;
                        if words && !SAME.contains(&&*text) && translated(&text).is_none() {
                            missing.push(format!("{}: {text}", path.display()));
                        }
                    }
                }
            }
        }
        assert!(seen > 500, "{seen} texts");
        assert!(missing.is_empty(), "not in Polish:\n{}", missing.join("\n"));
    }

    #[test]
    fn the_program_is_in_english_until_polish_is_chosen() {
        assert_eq!(Language::default(), Language::English);
        let kept = |name: &str| serde_json::from_str::<Language>(&format!("\"{name}\"")).unwrap();
        assert_eq!(kept("System"), Language::English);
        assert_eq!(kept("English"), Language::English);
        assert_eq!(kept("Polish"), Language::Polish);
    }

    #[test]
    fn languages_have_two_letters() {
        assert_eq!(code_of("pl-PL"), "pl");
        assert_eq!(code_of("pl_PL.UTF-8"), "pl");
        assert_eq!(code_of("C"), "en");
        assert_eq!(of_system().len(), 2);
    }

    #[test]
    fn polish_has_three_forms_for_numbers() {
        let forms = [0, 1, 2, 4, 5, 12, 21, 22, 112, 104].map(polish_form);
        assert_eq!(forms, [2, 0, 1, 1, 2, 2, 2, 1, 2, 1]);
    }
}
