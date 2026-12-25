//! The order in which the comics of a series are read: by the number of the issue, however the
//! file names write the series.

use super::{
    before_digits, is_issue, is_volume, is_year, join, key_of, names_of, with_numbers_apart,
    without_date, without_notes,
};
use crate::archive::is_supported_archive;
use crate::library::{fold, title_of};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

const VOLUMES: &[&str] = &["v", "vol", "volume"];
/// Their numbers go on from one volume to the next.
const CHAPTERS: &[&str] = &["ch", "chapter", "ep", "episode"];

/// Where a comic stands in its series. Those without a number come last.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Issue {
    unnumbered: bool,
    volume: u32,
    number: u32,
    /// What tells 3a from 3b, and 3.5 from 3.
    rest: String,
}

impl Issue {
    /// Its number, if it is not counted within a volume.
    fn plain_number(&self) -> Option<u32> {
        (!self.unnumbered && self.volume == 0).then_some(self.number)
    }
}

/// The numbers missing between the first and the last issue there, as "3, 7–9". `None` if none
/// is, or if so few are there that it says nothing.
pub fn missing<'a>(issues: impl IntoIterator<Item = &'a Issue>) -> Option<String> {
    let mut there: Vec<u32> = (issues.into_iter())
        .filter_map(Issue::plain_number)
        .collect();
    there.sort_unstable();
    there.dedup();
    let gaps = there.windows(2).filter(|pair| pair[1] - pair[0] > 1);
    let gaps: Vec<(u32, u32)> = gaps.map(|pair| (pair[0] + 1, pair[1] - 1)).collect();
    let lost: u64 = gaps.iter().map(|(from, to)| u64::from(to - from) + 1).sum();
    // Such as numbers that are dates or the like.
    if gaps.is_empty() || lost > there.len() as u64 * 5 {
        return None;
    }
    let named = gaps.iter().map(|(from, to)| {
        if from == to {
            from.to_string()
        } else {
            format!("{from}–{to}")
        }
    });
    Some(named.collect::<Vec<_>>().join(", "))
}

/// The first number in a word like 007, #12, 3a, 3.5 or 01-04, and what follows it.
fn number_in(word: &str) -> Option<(u32, String)> {
    let start = word.find(|c: char| c.is_ascii_digit())?;
    let word = &word[start..];
    let end = word.find(|c: char| !c.is_ascii_digit());
    let (number, rest) = word.split_at(end.unwrap_or(word.len()));
    let rest = rest.trim_matches(|c: char| !c.is_alphanumeric());
    Some((number.parse().ok()?, rest.to_lowercase()))
}

/// Where the words of the name end among those of the title.
fn end_of_name(words: &[&str], name: &str) -> Option<usize> {
    let name = key_of(name);
    (0..words.len()).find_map(|start| {
        let mut key = String::new();
        words.iter().enumerate().skip(start).find_map(|(at, word)| {
            key += &key_of(word);
            (key == name).then_some(at + 1)
        })
    })
}

/// Reads the number of the issue from a title. `series` is the name found in it.
pub fn issue_of(title: &str, series: Option<&str>) -> Issue {
    let title = with_numbers_apart(without_date(title));
    let bare = without_notes(&title);
    let split = |text| -> Vec<&str> {
        str::split(text, |c: char| c.is_whitespace() || c == '_')
            .filter(|word| word.chars().any(char::is_alphanumeric))
            .collect()
    };
    let mut words = split(&bare);
    if words.is_empty() {
        words = split(&title);
    }
    let after_name = series.and_then(|name| end_of_name(&words, name));
    let folded: Vec<String> = words.iter().map(|word| fold(word)).collect();
    let marked = |at: usize, by: &[&str]| at > 0 && by.contains(&folded[at - 1].as_str());

    // "Batman v2 001" and "Berserk vol 3 ch 21".
    let volume = (0..words.len()).find_map(|at| {
        let fits = is_volume(&folded[at]) || (marked(at, VOLUMES) && is_issue(words[at]));
        fits.then(|| number_in(words[at])).flatten().zip(Some(at))
    });
    let at_volume = volume.as_ref().map(|(_, at)| *at);
    let numbers =
        |from: usize| (from..words.len()).find(|&at| at_volume != Some(at) && is_issue(words[at]));
    let long = |from: usize| {
        // "2000 AD 1234": too long for the number of most issues.
        let plain = |word: &str| word.len() <= 5 && word.chars().all(|c| c.is_ascii_digit());
        (from..words.len()).find(|&at| {
            at_volume != Some(at)
                && plain(words[at])
                && (!is_year(words[at]) || marked(at, CHAPTERS))
        })
    };
    let from = after_name.unwrap_or(0);
    let found = numbers(from)
        .or_else(|| long(from))
        .or_else(|| numbers(0).filter(|_| volume.is_none()))
        .or_else(|| (0..words.len()).find(|&at| before_digits(words[at]).is_some()))
        .filter(|&at| at_volume != Some(at));
    let number = found.and_then(|at| Some((number_in(words[at])?, at)));
    let (volume, number, rest) = match (volume, number) {
        (_, Some(((number, rest), at))) if marked(at, CHAPTERS) => (0, number, rest),
        (Some(((volume, _), _)), Some(((number, rest), _))) => (volume, number, rest),
        (None, Some(((number, rest), _))) => (0, number, rest),
        (Some(((number, rest), _)), None) => (0, number, rest),
        (None, None) => {
            return Issue {
                unnumbered: true,
                volume: 0,
                number: 0,
                rest: String::new(),
            };
        }
    };
    Issue {
        unnumbered: false,
        volume,
        number,
        rest,
    }
}

/// A comic in the folder: its file, name in lower case, series and place in it.
struct Neighbour {
    path: PathBuf,
    name: String,
    series: Option<String>,
    issue: Issue,
}

/// The comic to read after this one: the next issue of its series in the folder, or after the
/// last one the next comic by name, with numbers in their natural order.
pub fn next_in_folder(path: &Path) -> Option<PathBuf> {
    beside(path, true)
}

/// The comic to read before this one, found the same way.
pub fn previous_in_folder(path: &Path) -> Option<PathBuf> {
    beside(path, false)
}

fn beside(path: &Path, onwards: bool) -> Option<PathBuf> {
    let files = std::fs::read_dir(path.parent()?).ok()?.flatten();
    let files = files.map(|entry| entry.path());
    let files: Vec<PathBuf> = files.filter(|p| is_supported_archive(p)).collect();
    let name_of = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    let names: Vec<String> = files.iter().map(name_of).collect();
    let titles: Vec<String> = names.iter().map(|name| title_of(name)).collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let series = names_of(&titles);
    let named = series.iter().map(Option::as_deref);
    let joined = join(named.zip(titles.iter().copied()));
    let comics = files.into_iter().zip(names).enumerate();
    let mut comics: Vec<Neighbour> = comics
        .map(|(at, (path, name))| {
            let series = series[at].as_deref();
            let stem = key_of(series.unwrap_or(titles[at]));
            Neighbour {
                path,
                name: name.to_lowercase(),
                issue: issue_of(titles[at], series),
                series: match joined.get(&stem) {
                    Some(named) => Some(named.key.clone()),
                    None => series.map(|_| stem),
                },
            }
        })
        .collect();
    let file = path.file_name()?;
    let here = comics.iter().position(|c| c.path.file_name() == Some(file));
    // One that was taken away meanwhile has neighbours still, but only by its name.
    let here = match here {
        Some(at) => comics.swap_remove(at),
        None => Neighbour {
            path: path.to_owned(),
            name: file.to_string_lossy().to_lowercase(),
            series: None,
            issue: issue_of("", None),
        },
    };
    // Backwards, everything is the other way around.
    let way = |order: Ordering| if onwards { order } else { order.reverse() };
    let by_name = |a: &Neighbour, b: &Neighbour| way(natord::compare(&a.name, &b.name));
    let by_issue = |a: &Neighbour, b: &Neighbour| -> Ordering {
        way(a.issue.cmp(&b.issue)).then_with(|| by_name(a, b))
    };
    let same = |other: &&Neighbour| here.series.is_some() && other.series == here.series;
    let mut later: Vec<&Neighbour> = comics.iter().filter(same).collect();
    later.retain(|other| by_issue(other, &here).is_gt());
    let next = later.into_iter().min_by(|a, b| by_issue(a, b));
    let others = comics.iter().filter(|other| !same(other));
    let next = next.or_else(|| {
        others
            .filter(|other| by_name(other, &here).is_gt())
            .min_by(|a, b| by_name(a, b))
    });
    next.map(|comic| comic.path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next_of(folder: &str, files: &[&str], from: &str) -> Option<String> {
        beside_of(folder, files, from, next_in_folder)
    }

    #[test]
    fn gaps_between_the_issues_are_named() {
        let of = |files: &[&str]| {
            let issues: Vec<Issue> = files.iter().map(|f| issue_of(f, Some("Hood"))).collect();
            missing(&issues)
        };
        let some = ["Hood 1", "Hood 2", "Hood 4", "Hood 7"];
        assert_eq!(of(&some).as_deref(), Some("3, 5–6"));
        assert_eq!(of(&some[..2]), None);
        assert_eq!(of(&["Hood 1", "Hood 900"]), None);
    }

    #[test]
    fn the_previous_comic_is_the_one_that_this_one_follows() {
        let files = ["Hood 2.cbz", "Hood 10.cbz", "Hood 1.cbz", "Abc.cbz"];
        let before = |from| beside_of("previous", &files, from, previous_in_folder);
        assert_eq!(before("Hood 10.cbz").as_deref(), Some("Hood 2.cbz"));
        assert_eq!(before("Hood 2.cbz").as_deref(), Some("Hood 1.cbz"));
        assert_eq!(before("Hood 1.cbz").as_deref(), Some("Abc.cbz"));
        assert_eq!(before("Abc.cbz"), None);
    }

    fn beside_of(
        folder: &str,
        files: &[&str],
        from: &str,
        find: fn(&Path) -> Option<PathBuf>,
    ) -> Option<String> {
        let name = format!("paneltrail-order-{folder}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        for file in files {
            std::fs::write(folder.join(file), "").unwrap();
        }
        let next = find(&folder.join(from));
        std::fs::remove_dir_all(&folder).unwrap();
        Some(next?.file_name()?.to_string_lossy().into_owned())
    }

    fn sorted<'a>(titles: &[&'a str]) -> Vec<&'a str> {
        let names = names_of(titles);
        let mut found: Vec<_> = (titles.iter().zip(&names))
            .map(|(title, name)| (issue_of(title, name.as_deref()), *title))
            .collect();
        found.sort();
        found.into_iter().map(|(_, title)| title).collect()
    }

    #[test]
    fn the_next_comic_follows_in_natural_order() {
        let files = ["Saga 2.cbz", "saga 10.cbr", "Saga 1.cbz", "Saga 3.txt"];
        let next = |from| next_of("natural", &files, from);
        assert_eq!(next("Saga 1.cbz").as_deref(), Some("Saga 2.cbz"));
        assert_eq!(next("Saga 2.cbz").as_deref(), Some("saga 10.cbr"));
        assert_eq!(next("saga 10.cbr"), None);
    }

    #[test]
    fn issues_follow_each_other_however_the_series_is_written() {
        let files = [
            "Black Hood 19 (1946).cbz",
            "Black Hood Comics 11 (1945).cbz",
            "Black Hood Comics 13 (MLJ).cbr",
            "Blue Ribbon 1.cbz",
        ];
        let next = |from| next_of("written", &files, from);
        assert_eq!(next(files[1]).as_deref(), Some(files[2]));
        assert_eq!(next(files[2]).as_deref(), Some(files[0]));
        // After the last issue comes what is next by name, not an earlier issue.
        assert_eq!(next(files[0]).as_deref(), Some(files[3]));
    }

    #[test]
    fn comics_that_are_no_series_go_by_name() {
        let files = ["Alpha.cbz", "Beta.cbz", "Gamma.cbz"];
        assert_eq!(
            next_of("names", &files, "Alpha.cbz").as_deref(),
            Some("Beta.cbz")
        );
        assert_eq!(
            next_of("names", &files, "Azure.cbz").as_deref(),
            Some("Beta.cbz")
        );
    }

    #[test]
    fn numbers_are_found_wherever_they_stand() {
        let batman = ["Batman v1 002", "Batman v1 010 (2012)", "Batman v2 001"];
        assert_eq!(sorted(&batman), batman);
        let berserk = [
            "Berserk Vol. 1 Ch. 5",
            "Berserk Ch. 6",
            "Berserk Vol. 2 Ch. 7",
        ];
        assert_eq!(sorted(&berserk), berserk);
        let bond = [
            "James Bond 007 01",
            "James Bond 007 02",
            "James Bond 007 10",
        ];
        assert_eq!(sorted(&bond), bond);
        let thorgal = [
            "01 Thorgal - Sorceress",
            "02 Thorgal - Island",
            "Thorgal - Extra",
        ];
        assert_eq!(sorted(&thorgal), thorgal);
        let long = ["2000 AD 999", "2000 AD 1000"];
        assert_eq!(sorted(&long), long);
        let parts = ["Saga 3", "Saga 3a", "Saga 3b", "Saga #4", "Saga 5-6"];
        assert_eq!(sorted(&parts), parts);
    }
}
