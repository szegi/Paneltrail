//! The series of comics from their names side by side: where names begin with the same words and
//! go on with different numbers, those words are the series, however the number is written.

use super::{MARKERS, is_year, key_of, without_date, without_notes};
use crate::library::fold;
use std::collections::{BTreeSet, HashMap};

/// What stands before a number in a title, and the number.
struct Cut {
    key: String,
    name: String,
    number: u16,
}

/// The words before a number, without signs and words like "vol" at the end.
fn name_before(text: &str) -> Option<String> {
    // The dots of "Red.Skull" are spaces, that of "Dr. Strange" is not.
    let mut spaced = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let between = c == '.' && chars.peek().is_some_and(|next| !next.is_whitespace());
        spaced.push(if between || c == '_' { ' ' } else { c });
    }
    let mut words: Vec<&str> = spaced.split_whitespace().collect();
    while let Some(last) = words.last().map(|word| fold(word)) {
        if !last.is_empty() && !MARKERS.contains(&last.as_str()) {
            break;
        }
        words.pop();
    }
    let name = words.join(" ");
    let name = name.trim_end_matches([' ', '-', ',', '.', ':', '#', '(', '[']);
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    (letters >= 2).then(|| name.to_owned())
}

/// Every place where the number of the issue could be. Years are none.
fn cuts(title: &str) -> Vec<Cut> {
    let mut cuts = Vec::new();
    let mut from = 0;
    while let Some(start) = title[from..].find(|c: char| c.is_ascii_digit()) {
        let start = from + start;
        let rest = &title[start..];
        let length = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        from = start + length;
        let digits = &title[start..from];
        if length > 4 || is_year(digits) {
            continue;
        }
        if let (Ok(number), Some(name)) = (digits.parse(), name_before(&title[..start])) {
            let key = key_of(&name);
            cuts.push(Cut { key, name, number });
        }
    }
    cuts
}

/// The series of each title that has the same words before another number in another title.
pub fn compare(titles: &[&str]) -> Vec<Option<String>> {
    let cuts: Vec<Vec<Cut>> = titles
        .iter()
        .map(|t| cuts(&without_notes(without_date(t))))
        .collect();
    let mut numbers: HashMap<&str, BTreeSet<u16>> = HashMap::new();
    for cut in cuts.iter().flatten() {
        numbers.entry(&cut.key).or_default().insert(cut.number);
    }
    let in_series = |cut: &&Cut| numbers[cut.key.as_str()].len() > 1;
    cuts.iter()
        .map(|cuts| Some(cuts.iter().find(in_series)?.name.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::names_of;
    use super::*;

    fn named(titles: &[&str]) -> Vec<String> {
        let names = names_of(titles).into_iter();
        names.map(Option::unwrap_or_default).collect()
    }

    #[test]
    fn the_words_before_changing_numbers_are_the_series() {
        for (titles, series) in [
            (["Hit-Monkey01 PL", "Hit-Monkey02 PL TKT"], "Hit-Monkey"),
            (
                ["Smoczy Zakon T0.Translacja ABC", "Smoczy Zakon T1.Grupa.II"],
                "Smoczy Zakon",
            ),
            (
                ["Red.Skull.01.[Transl 5].Polish Comic", "Red Skull 02"],
                "Red Skull",
            ),
            (
                ["Dr. Strange-X1.a b", "Dr. Strange-X2.a b"],
                "Dr. Strange-X",
            ),
            // A number that stays the same is part of the name.
            (
                [
                    "James Bond 007 Felix Leiter 01",
                    "James Bond 007 Felix Leiter 02",
                ],
                "James Bond 007 Felix Leiter",
            ),
            (
                ["Spider-Man 2099 #1", "Spider-Man 2099 #2"],
                "Spider-Man 2099",
            ),
        ] {
            assert_eq!(named(&titles), [series, series], "{titles:?}");
        }
    }

    #[test]
    fn names_the_rules_know_stay_as_they_are() {
        for (titles, series) in [
            (
                ["Green Arrow vol. 2 #000", "Green Arrow vol. 2 #91"],
                "Green Arrow",
            ),
            (["NARUTO -ナルト- 02", "NARUTO -ナルト- 03"], "NARUTO"),
            (
                [
                    "1941 04 Blue Ribbon Comics 011",
                    "1941 04 Blue Ribbon Comics 012",
                ],
                "Blue Ribbon Comics",
            ),
            (["Batman 01 cz 1", "Batman 02 cz 1"], "Batman"),
        ] {
            assert_eq!(named(&titles), [series, series], "{titles:?}");
        }
    }

    #[test]
    fn dates_and_the_same_number_make_no_series() {
        for titles in [
            ["1990-07 Robocop PL", "1990-08 Terminator PL"],
            ["Tarcza-Artbook01.a b", "Tarcza-Artbook1.c d"],
            ["Katalog Lego-Bionicle2001 a", "Katalog Lego-Bionicle2002 a"],
        ] {
            assert!(compare(&titles).iter().all(Option::is_none), "{titles:?}");
        }
        assert_eq!(named(&["Watchmen", "Maus"]), ["", ""]);
    }
}
