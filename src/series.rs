//! Which series a comic belongs to: from its file name, or as a language model sorted the names.

mod compare;
pub mod order;

use crate::library::fold;
use crate::state::AppState;
use crate::translate::providers;
use crate::translate::{Reader, TranslationSettings};
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

/// Words in front of a number that are not part of the series' name.
const MARKERS: &[&str] = &[
    "v", "vol", "volume", "t", "tom", "tome", "band", "no", "nr", "issue", "part", "pt", "ch",
    "chapter", "zeszyt", "zesz", "numer", "ep", "episode", "ksiega", "ks", "czesc", "cz",
    "odcinek",
];
/// File names a model gets at once. Small models lose count in longer lists.
const BATCH: usize = 20;
const LONGEST_NAME: usize = 100;

/// Whether this is the number of an issue, like 7, 007, #12, 3a or 01-04. Numbers with four
/// digits are years.
fn is_issue(word: &str) -> bool {
    let marked = word.contains('#');
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let plain = |part: &str| {
        let short = part.len() <= 3 || marked || (part.len() == 4 && part.starts_with('0'));
        short && !part.is_empty() && part.chars().all(|c| c.is_ascii_digit())
    };
    let lettered = word.strip_suffix(|c: char| c.is_ascii_lowercase());
    lettered.is_some_and(plain) || (!word.is_empty() && word.split(['-', '.']).all(plain))
}

fn is_year(word: &str) -> bool {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    word.len() == 4 && word.parse::<u16>().is_ok_and(|y| (1900..2100).contains(&y))
}

/// The letters of a word like CGR25 or v02.
fn before_digits(word: &str) -> Option<&str> {
    let word = word.trim_matches(|c: char| !c.is_alphanumeric());
    let letters = word.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = word.len() - letters.len();
    let letters = letters.trim_end_matches(['#', '-', '.']);
    let fits = (1..=3).contains(&digits) && letters.chars().all(char::is_alphabetic);
    let known = letters.chars().count() >= 2 || MARKERS.contains(&&*letters.to_lowercase());
    (fits && known).then_some(letters)
}

/// The title without what stands in brackets: years, groups, "Digital" and the like.
fn without_notes(title: &str) -> String {
    let mut depth = 0;
    let mut kept = String::with_capacity(title.len());
    for c in title.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = (depth - 1).max(0);
                kept.push(' ');
            }
            _ if depth == 0 => kept.push(c),
            _ => {}
        }
    }
    kept
}

/// Drops the names in other scripts where one in Latin letters is there too.
fn in_one_script(words: &mut Vec<&str>) {
    let latin = |word: &&str| word.chars().any(|c| c.is_ascii_alphabetic());
    if words.iter().any(latin) {
        words.retain(|word| latin(word) || !word.chars().any(char::is_alphabetic));
    }
}

/// Puts a space before the number in "Hit-Monkey#01", so that it is a word of its own.
fn with_numbers_apart(title: &str) -> String {
    let mut apart = String::with_capacity(title.len() + 1);
    let mut chars = title.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '#' && chars.peek().is_some_and(char::is_ascii_digit) {
            apart.push(' ');
        }
        apart.push(c);
    }
    apart
}

/// The title without a date like 1984-09 or 1984-09-15 at its beginning. A year alone stays: it
/// may be a part of the name, as in "2000 AD".
fn without_date(title: &str) -> &str {
    let title = title.trim_start();
    let Some((date, rest)) = title.split_once(|c: char| c.is_whitespace() || c == '_') else {
        return title;
    };
    let within = |part: &str, most: u8| {
        part.len() == 2 && part.parse::<u8>().is_ok_and(|n| (1..=most).contains(&n))
    };
    let parts: Vec<&str> = date.split(['-', '.']).collect();
    let is_date = match parts[..] {
        [year, month] => is_year(year) && within(month, 12),
        [year, month, day] => is_year(year) && within(month, 12) && within(day, 31),
        _ => false,
    };
    if is_date {
        rest.trim_start_matches([' ', '-', '_'])
    } else {
        title
    }
}

/// The name of the series in the title of a comic, which is what stands before the number of
/// the issue. `None` if there is no number.
pub fn name_of(title: &str) -> Option<String> {
    let title = with_numbers_apart(without_date(title));
    let bare = without_notes(&title);
    let bare_name = before_number(&bare);
    // What is left without brackets may be nothing, or have no number.
    bare_name.or_else(|| before_number(&title))
}

/// The names of the series of all these comics. They are compared with each other where a title
/// alone does not tell, or has a number that is part of the name, like "James Bond 007".
pub fn names_of(titles: &[&str]) -> Vec<Option<String>> {
    let compared = compare::compare(titles);
    let names = titles.iter().zip(compared).map(|(title, compared)| {
        let Some(name) = name_of(title) else {
            return compared;
        };
        let goes_on = |longer: &String| {
            let (longer, name) = (key_of(longer), key_of(&name));
            let rest = longer.strip_prefix(&name);
            rest.is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        };
        Some(compared.filter(goes_on).unwrap_or(name))
    });
    names.collect()
}

fn before_number(title: &str) -> Option<String> {
    let mut words: Vec<&str> = title
        .split(|c: char| c.is_whitespace() || c == '_')
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .collect();
    in_one_script(&mut words);
    // "1941 04 Blue Ribbon Comics 011" begins with its date.
    if let [year, month, rest, ..] = words[..]
        && is_year(year)
        && is_issue(month)
        && !is_issue(rest)
    {
        words.drain(..2);
    }
    // "Tom 1 - Batman 003" begins with its volume.
    if let [marker, number, _, ..] = words[..]
        && MARKERS.contains(&fold(marker).trim_end_matches('.'))
        && is_issue(number)
    {
        words.drain(..2);
    }
    // "The 100 Bullets 01" is not the 100th of "The".
    let first = match words[..] {
        [article, number, _, ..] if ARTICLES.contains(&&*fold(article)) && is_issue(number) => 2,
        _ => 1,
    };
    let after_first = |fits: &dyn Fn(&str) -> bool| {
        let mut later = words.iter().enumerate().skip(first);
        later.find(|(_, word)| fits(word)).map(|(at, _)| at)
    };
    // "Chapter 1001" and "Book II", where the number alone could be a year or a word.
    let marked = words.windows(2).position(|pair| {
        let number = pair[1].trim_matches(|c: char| !c.is_alphanumeric());
        let counts = |c: char| c.is_ascii_digit();
        let roman = |c: char| "IVX".contains(c);
        let fits = !number.is_empty() && number.len() <= 5;
        MARKERS.contains(&fold(pair[0]).trim_end_matches('.'))
            && fits
            && (number.chars().all(counts) || number.chars().all(roman))
    });
    let issue = after_first(&is_issue);
    let marked = marked.filter(|at| *at > 0 && issue.is_none_or(|issue| *at < issue));
    let mut name: Vec<&str> = if let Some(at) = marked.or(issue) {
        words[..at].to_vec()
    } else if let Some(name) = after_leading_number(title) {
        name.split_whitespace().collect()
    } else if let Some((at, letters)) = words.iter().enumerate().find_map(|(at, word)| {
        let letters = before_digits(word)?;
        // After " - " come titles of stories and translators, like Micpru78, but also V1.
        let marker = MARKERS.contains(&fold(letters).as_str());
        (marker || before_dash(title, word)).then_some((at, letters))
    }) {
        let mut name = words[..at].to_vec();
        name.push(letters);
        name
    } else {
        let at = after_first(&|word| is_year(word) || word.starts_with(['(', '[']))?;
        words[..at].to_vec()
    };
    while name.len() > 1 {
        let last = fold(name[name.len() - 1]);
        if !MARKERS.contains(&last.as_str()) {
            break;
        }
        name.pop();
    }
    let name = name.join(" ");
    let name = name.trim_end_matches([' ', '-', ',', '.', ':', '#']).trim();
    let alone = MARKERS.contains(&fold(name).as_str());
    (!alone && name.chars().any(char::is_alphabetic)).then(|| name.to_owned())
}

/// Whether a word of the title stands before its first " - ".
fn before_dash(title: &str, word: &str) -> bool {
    let at = word.as_ptr() as usize - title.as_ptr() as usize;
    title.find(" - ").is_none_or(|dash| at < dash)
}

/// The name in "02 Thorgal - Three Elders" and "02 - Thorgal", where the number comes first.
fn after_leading_number(title: &str) -> Option<&str> {
    let (number, rest) = title.trim().split_once(' ')?;
    let dash = rest.trim_start().strip_prefix("- ");
    if !is_issue(number) || (dash.is_none() && !number.starts_with('0')) {
        return None;
    }
    let mut parts = dash.unwrap_or(rest).split(" - ");
    let name = parts.next()?.trim();
    (dash.is_some() || parts.next().is_some()).then_some(name)
}

/// What tells series apart: not accents, capitals, signs or spaces.
pub fn key_of(name: &str) -> String {
    fold(name).replace(' ', "")
}

/// Words that some file names of a series have and others do not.
const FILLERS: &[&str] = &["comics", "comic", "magazine"];
const ARTICLES: &[&str] = &["the", "a", "an"];
const JOINERS: &[&str] = &["and", "i", "und", "et"];
/// Publishers at the end of a name. Those that are part of heroes' names, like Marvel, are left
/// out.
const PUBLISHERS: &[&str] = &[
    "stjohn", "charlton", "dell", "mlj", "avon", "fawcett", "egmont", "dc", "idw",
];

fn is_volume(word: &str) -> bool {
    let number = word.strip_prefix("vol").or(word.strip_prefix('v'));
    number.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// The words of a name that tell its series from others.
pub fn telling_words(name: &str) -> Vec<String> {
    let name = fold(name);
    let words: Vec<&str> = name.split(' ').filter(|w| !w.is_empty()).collect();
    let last = words.len().saturating_sub(1);
    let mut kept: Vec<&str> = Vec::new();
    for (i, word) in words.iter().enumerate() {
        let dropped = FILLERS.contains(word)
            || is_volume(word)
            || (i == 0 && last > 0 && ARTICLES.contains(word))
            || (i > 0 && i < last && JOINERS.contains(word));
        if !dropped {
            kept.push(word);
        }
    }
    while kept.len() > 1 && PUBLISHERS.contains(&kept[kept.len() - 1]) {
        kept.pop();
    }
    if kept.is_empty() {
        kept = words;
    }
    kept.into_iter().map(str::to_owned).collect()
}

/// The same for names of a series that are written in different ways.
fn loose_key(name: &str) -> String {
    telling_words(name).concat()
}

/// Finds the names that mean the same series although they are written in different ways, for
/// the series and the titles of all comics. The result goes by `key_of` the name.
pub fn join<'a>(
    comics: impl Iterator<Item = (Option<&'a str>, &'a str)> + Clone,
) -> HashMap<String, Named> {
    struct Group {
        /// Each way to write it, and how often that is used.
        names: Vec<(String, usize)>,
        initials: BTreeSet<String>,
    }
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for name in comics.clone().filter_map(|(series, _)| series) {
        let mut shown: Vec<&str> = name.split(' ').filter(|w| !is_volume(&fold(w))).collect();
        while shown.len() > 1 && PUBLISHERS.contains(&fold(shown[shown.len() - 1]).as_str()) {
            shown.pop();
        }
        let shown = if shown.is_empty() {
            name.to_owned()
        } else {
            shown.join(" ")
        };
        let words = telling_words(name);
        let group = groups.entry(words.concat()).or_insert_with(|| Group {
            names: Vec::new(),
            initials: BTreeSet::new(),
        });
        let initials = words.iter().filter_map(|w| w.chars().next());
        group.initials.insert(initials.collect());
        match group.names.iter_mut().find(|(known, _)| *known == shown) {
            Some((_, count)) => *count += 1,
            None => group.names.push((shown, 1)),
        }
    }
    // CGR is Career Girl Romances if no other series here has these initials.
    let is_short = |key: &str, group: &Group| {
        let capitals = |(name, _): &(String, usize)| name.chars().all(char::is_uppercase);
        (3..=6).contains(&key.len()) && group.names.iter().all(capitals)
    };
    let mut full: HashMap<String, String> = HashMap::new();
    for (key, group) in &groups {
        if is_short(key, group) {
            let mut same = groups.iter().filter(|(_, g)| g.initials.contains(key));
            if let (Some((long, _)), None) = (same.next(), same.next()) {
                full.insert(key.clone(), long.clone());
            }
        }
    }
    let mut joined = HashMap::new();
    for (series, title) in comics {
        let key = loose_key(series.unwrap_or(title));
        let mut key = full.get(&key).cloned().unwrap_or(key);
        // "Thorgal - The Archers" has no number, but there are others of Thorgal.
        if series.is_none()
            && !groups.contains_key(&key)
            && let Some((before, _)) = title.split_once(" - ")
        {
            key = loose_key(&without_notes(before));
        }
        // Titles without a number are only added to a series there is.
        let Some(group) = groups.get(&key) else {
            continue;
        };
        let best = group
            .names
            .iter()
            .max_by_key(|(name, count)| (*count, std::cmp::Reverse(name.len())));
        if let Some((name, _)) = best {
            let name = name.clone();
            joined.insert(key_of(series.unwrap_or(title)), Named { key, name });
        }
    }
    joined
}

/// A name that stands for a series.
#[derive(Clone, Debug)]
pub struct Named {
    pub key: String,
    pub name: String,
}

/// The series names a model found, by what the file names begin with.
#[derive(Default)]
pub struct Names(HashMap<String, Named>);

impl Names {
    fn path() -> PathBuf {
        AppState::path().with_file_name("series.json")
    }

    pub fn load() -> Self {
        let stored: BTreeMap<String, String> = crate::state::read_json(&Self::path());
        let mut names = Self::default();
        names.add(stored);
        names
    }

    fn save(&self) {
        let names = self.0.iter().map(|(stem, n)| (stem, &n.name));
        let names: BTreeMap<_, _> = names.collect();
        if let Ok(text) = serde_json::to_string_pretty(&names) {
            let path = Self::path();
            let _ = path.parent().map(std::fs::create_dir_all);
            crate::state::write_file(&path, &text);
        }
    }

    pub fn add(&mut self, names: impl IntoIterator<Item = (String, String)>) {
        for (stem, name) in names {
            let key = loose_key(&name);
            self.0.insert(stem, Named { key, name });
        }
    }

    pub fn get(&self, stem: &str) -> Option<&Named> {
        self.0.get(stem)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn forget(&mut self) {
        self.0.clear();
        self.save();
    }
}

/// A name to ask about, with what it is known by.
#[derive(Clone, Debug)]
pub struct Question {
    pub stem: String,
    pub name: String,
}

type Answers = Vec<(String, String)>;

/// A model is sorting names in the background. Dropping it stops that after the request that
/// is on its way.
pub struct Asking {
    answers: Receiver<Result<Answers, String>>,
    pub done: usize,
    pub total: usize,
}

impl Asking {
    /// Sends the names in small parts to `ask`.
    pub fn start(
        ctx: &egui::Context,
        questions: Vec<Question>,
        ask: impl Fn(&str) -> Result<String, String> + Send + 'static,
    ) -> Self {
        let total = questions.len();
        let (send, answers) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut used: Vec<String> = Vec::new();
            for part in questions.chunks(BATCH) {
                let reply = ask(&prompt(part, &used)).and_then(|reply| read(&reply, part));
                if let Ok(answers) = &reply {
                    for (_, name) in answers {
                        if !used.contains(name) {
                            used.push(name.clone());
                        }
                    }
                }
                let failed = reply.is_err();
                let gone = send.send(reply).is_err();
                ctx.request_repaint();
                if failed || gone {
                    return;
                }
            }
        });
        Self {
            answers,
            done: 0,
            total,
        }
    }

    /// Adds what was answered since the last time. Says whether to go on.
    pub fn take(&mut self, names: &mut Names) -> Result<bool, String> {
        while let Ok(answers) = self.answers.try_recv() {
            let answers = answers?;
            self.done += answers.len();
            names.add(answers);
            names.save();
        }
        Ok(self.done < self.total)
    }
}

/// Asks the service `who`, with the keys and the server of the translation settings.
pub fn ask(
    who: Reader,
    model: &str,
    settings: &TranslationSettings,
    prompt: &str,
) -> Result<String, String> {
    match who {
        Reader::Claude => providers::claude(&settings.keys, model, prompt, None),
        Reader::Gemini => providers::gemini(&settings.keys, model, prompt, None),
        _ => providers::openai(settings, model, prompt, None),
    }
}

fn prompt(questions: &[Question], used: &[String]) -> String {
    let mut prompt = String::from(
        "These names of comic series come from file names, so one series may be written in \
         several ways: abbreviated to its initials, without a word such as Comics, with a volume \
         number or a publisher added, or misspelled. Write the proper name of the series for each \
         line, without volumes, years and publishers. Lines of the same series must get exactly \
         the same name. Example: \"ASM\", \"Amazing Spider-Man Comics\" and \"Amazing Spider-Man \
         v2\" all become \"Amazing Spider-Man\". Different series keep different names. Reply with \
         only a JSON object from the line numbers to the names.\n",
    );
    if !used.is_empty() {
        let used = &used[used.len().saturating_sub(120)..];
        prompt += "\nSeries found before, to be named in the same way: ";
        prompt += &used.join("; ");
        prompt += "\n";
    }
    for (i, question) in questions.iter().enumerate() {
        prompt += &format!("\n{}. {}", i + 1, question.name);
    }
    prompt
}

/// What the model answered. What it left out or made up stays as it is.
fn read(reply: &str, questions: &[Question]) -> Result<Answers, String> {
    let json = providers::extract_json(reply, '{', '}').ok_or("The model's reply had no names")?;
    let names: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(json).map_err(|e| format!("The model's reply cannot be read: {e}"))?;
    let answer = |(i, question): (usize, &Question)| {
        let name = names.get(&(i + 1).to_string());
        let name = name.and_then(|name| name.as_str()).unwrap_or_default();
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let name = if name.len() <= LONGEST_NAME && is_about(&name, &question.name) {
            name
        } else {
            question.name.clone()
        };
        (question.stem.clone(), name)
    };
    Ok(questions.iter().enumerate().map(answer).collect())
}

/// Whether a name has to do with the old one: a word of it is there, or its initials are.
fn is_about(name: &str, old: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let close = key_of(old).contains(&key_of(name));
    let (name, old) = (fold(name), fold(old));
    let telling = |word: &&str| word.len() > 2 && !["the", "and", "comics", "comic"].contains(word);
    let initials: String = name.split(' ').filter_map(|w| w.chars().next()).collect();
    let mut words = name.split(' ').filter(telling);
    let of_old: Vec<&str> = old.split(' ').collect();
    close
        || words.any(|word| of_old.contains(&word))
        || (initials.len() > 2 && of_old.iter().any(|word| word.starts_with(&initials)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_series_stands_before_the_number() {
        for (title, series) in [
            ("The 100 Bullets 01", "The 100 Bullets"),
            ("BIONICLE 01", "BIONICLE"),
            ("BIONICLE_24", "BIONICLE"),
            ("Black Hood Comics 10  MLJ  1944  c2c", "Black Hood Comics"),
            ("Blue Ribbon Comics 01  1939 ", "Blue Ribbon Comics"),
            (
                "1941 04 Blue Ribbon Comics  011 Archie MLJ 68p",
                "Blue Ribbon Comics",
            ),
            ("1000 Jokes Magazine 047  1948", "1000 Jokes Magazine"),
            ("100 Bullets 01", "100 Bullets"),
            ("2000 AD 123", "2000 AD"),
            ("CGR25 Charlton Sep1964", "CGR"),
            ("Spider-Man 2099 #012 (1993)", "Spider-Man 2099"),
            ("Thorgal tom 3", "Thorgal"),
            ("Bone v02", "Bone"),
            ("Fullmetal Alchemist Vol.02", "Fullmetal Alchemist"),
            ("Flash v2 51", "Flash v2"),
            ("Saga #7a", "Saga"),
            ("Sandman - 01-08 (1989)", "Sandman"),
            ("Flash (1987)", "Flash"),
            ("Batman (2011) #002", "Batman"),
            ("[DCP] Batman 004 Webrip", "Batman"),
            ("Batman - 001 - Court of Owls", "Batman"),
            ("One Piece - Chapter 1001", "One Piece"),
            (
                "Tytus, Romek i A'Tomek - Księga II",
                "Tytus, Romek i A'Tomek",
            ),
            ("NARUTO -ナルト- 02", "NARUTO"),
            ("ナルト 02", "ナルト"),
            ("02 Thorgal - Three Elders", "Thorgal"),
            ("01 - Batman", "Batman"),
            ("Hit-Monkey#01 PL TranslacjeTKT", "Hit-Monkey"),
            ("Hit-Monkey#02 PL TranslacjeTKT", "Hit-Monkey"),
            ("Hit-Monkey#03 PL TranslacjeTKT", "Hit-Monkey"),
            ("Hit-Monkey #01 PL TranslacjeTKT", "Hit-Monkey"),
            ("Hit-Monkey #001 (2020) [TranslacjeTKT]", "Hit-Monkey"),
            ("Hit-Monkey#001 (2020) [TranslacjeTKT]", "Hit-Monkey"),
            ("Hit-Monkey nr 1 PL", "Hit-Monkey"),
            ("Hit-Monkey nr#1", "Hit-Monkey"),
            ("Batman#1", "Batman"),
            ("Batman#01 PL Grupa 7", "Batman"),
            ("Spider-Man 2099#12", "Spider-Man 2099"),
            ("Flash v2#51", "Flash v2"),
            ("Batman Beyond v4#04 PL TranslacjeTKT", "Batman Beyond v4"),
            (
                "1984-09 The Further Adventures of Indiana Jones 21 (of 34) PL",
                "The Further Adventures of Indiana Jones",
            ),
            (
                "1985-01 The Further Adventures of Indiana Jones 25 (of 34) PL",
                "The Further Adventures of Indiana Jones",
            ),
            ("1984.09.15 - Saga 3", "Saga"),
            ("2000-13 Saga 3", "2000-13 Saga"),
            ("Friday the 13th 2", "Friday the 13th"),
            ("Tom 1 - Batman 003", "Batman"),
            ("Blade Runner 2049 01 (2020)", "Blade Runner 2049"),
            ("100 Bullets 005", "100 Bullets"),
            ("The 1st Avengers 3", "The 1st Avengers"),
            ("2nd Life 4", "2nd Life"),
            (
                "Friday the 13th-Opowieść Pameli#01- Tłumaczenie Micpru78",
                "Friday the 13th-Opowieść Pameli",
            ),
            ("CGR25 - Tłumaczenie Micpru78", "CGR"),
            ("Alec - V2 - Graffiti kitchen (2007)", "Alec"),
            (
                "Prace Zebrane - TOPPI v02 - Translacja ABC",
                "Prace Zebrane TOPPI",
            ),
        ] {
            assert_eq!(name_of(title).as_deref(), Some(series), "{title}");
        }
        for title in [
            "Watchmen",
            "12",
            "v02",
            "300",
            "100 Bullets - First Shot",
            "V for Vendetta",
            "1990-07 Robocop PL",
            "1984-09",
            "Friday the 13th - Sprawca i Oprawca - Tłumaczenie Micpru78",
        ] {
            assert_eq!(name_of(title), None, "{title}");
        }
    }

    #[test]
    fn names_written_in_different_ways_are_joined() {
        let same = |a: &str, b: &str| {
            let names = [(Some(a), a), (Some(b), b)];
            let joined = join(names.into_iter());
            joined[&key_of(a)].key == joined[&key_of(b)].key
        };
        for (a, b) in [
            ("Black Hood", "Black Hood Comics"),
            (
                "Abbott and Costello Comics",
                "Abbott and Costello Comics StJohn",
            ),
            ("Timeless Topix v2", "Timeless Topix v4"),
            ("CGR", "Career Girl Romances"),
            ("TMNT", "Teenage Mutant Ninja Turtles"),
            ("The Amazing Spider-Man", "Amazing Spiderman"),
            ("ASM", "The Amazing Spider Man"),
            ("CrazyManCrazy", "Crazy Man, Crazy"),
            ("Tytus Romek i Atomek", "Tytus, Romek i A'Tomek"),
            ("Kajko i Kokosz", "KAJKO KOKOSZ"),
            ("X-Men", "Xmen"),
        ] {
            assert!(same(a, b), "{a} = {b}");
        }
        for (a, b) in [
            ("Daring Love", "Darling Love"),
            ("Avengers", "New Avengers"),
            ("Amazing Spider-Man", "Ultimate Spider-Man"),
            ("X-Men", "Uncanny X-Men"),
            ("Batman", "Batman and Robin"),
            ("Thor", "Thorgal"),
            ("Secret Romances", "Secret Wars"),
            ("Captain Marvel", "Captain Comics"),
        ] {
            assert!(!same(a, b), "{a} is not {b}");
        }
    }

    #[test]
    fn initials_of_two_series_belong_to_neither() {
        let names = [
            "SWA",
            "Star Wars Adventures",
            "Secret War Agents",
            "Topix v2",
        ];
        let joined = join(names.iter().map(|n| (Some(*n), *n)));
        assert_eq!(joined["swa"].key, "swa");
        assert_eq!(joined["topixv2"].name, "Topix");
        let names = ["Abbott Comics StJohn", "Abbott Comics StJohn", "Abbott"];
        let joined = join(names.iter().map(|n| (Some(*n), *n)));
        assert_eq!(joined["abbott"].name, "Abbott Comics");
        // A title without a number joins a series, but is none by itself.
        let names = [
            (Some("Topix"), "Topix 01"),
            (None, "The Topix"),
            (None, "Maus"),
        ];
        let joined = join(names.into_iter());
        assert_eq!(joined["thetopix"].key, "topix");
        assert!(!joined.contains_key("maus"));
        let names = [
            (Some("Thorgal"), "Thorgal 01"),
            (None, "Thorgal - The Archers"),
        ];
        let joined = join(names.into_iter());
        assert_eq!(joined["thorgalthearchers"].key, "thorgal");
    }

    fn question(title: &str) -> Question {
        let name = name_of(title).unwrap_or_else(|| title.to_owned());
        Question {
            stem: key_of(&name),
            name,
        }
    }

    #[test]
    fn made_up_names_are_not_taken() {
        let questions = [
            question("CGR25 Charlton Sep1964"),
            question("Black Hood 19 cvr"),
            question("Algie 002"),
            question("Wilbur 01"),
            question("CrazyManCrazy_02"),
        ];
        let reply = "```json\n{\"1\": \"Career Girl Romances\", \"2\": \"Black Hood  Comics\", \
                     \"3\": \"The Amazing Spider-Man\", \"5\": \"Crazy Man, Crazy\"}\n```";
        let answers = read(reply, &questions).unwrap();
        let names: Vec<&str> = answers.iter().map(|(_, name)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Career Girl Romances",
                "Black Hood Comics",
                "Algie",
                "Wilbur",
                "Crazy Man, Crazy"
            ]
        );
        assert!(read("I cannot do that.", &questions).is_err());
    }

    #[test]
    fn names_are_asked_for_in_parts() {
        let questions: Vec<Question> = ('a'..='y')
            .map(|c| question(&format!("Series{c}x 01")))
            .collect();
        let ctx = egui::Context::default();
        let mut asking = Asking::start(&ctx, questions, |prompt| {
            let names = prompt.lines().filter_map(|line| {
                let (number, name) = line.split_once(". ")?;
                number.parse::<u32>().ok()?;
                Some(format!("\"{number}\": \"{name}\""))
            });
            Ok(format!("{{{}}}", names.collect::<Vec<_>>().join(",")))
        });
        let mut names = Names::default();
        while asking.done < asking.total {
            if let Ok(answers) = asking.answers.recv() {
                let answers = answers.unwrap();
                asking.done += answers.len();
                names.add(answers);
            }
        }
        assert_eq!(names.get("seriesbx").unwrap().name, "Seriesbx");
        assert_eq!(names.get("seriesyx").unwrap().key, "seriesyx");
    }
}
