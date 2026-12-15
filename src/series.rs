//! Which series a comic belongs to: from its file name, or as a language model sorted the names.

use crate::library::fold;
use crate::state::AppState;
use crate::translate::providers;
use crate::translate::{Reader, TranslationSettings};
use eframe::egui;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

/// Words in front of a number that are not part of the series' name.
const MARKERS: &[&str] = &[
    "v", "vol", "volume", "t", "tom", "tome", "band", "no", "nr", "issue", "part", "pt", "ch",
    "chapter", "zeszyt", "numer", "ep", "episode",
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
    let letters = letters.trim_end_matches(['#', '-']);
    let fits = (1..=3).contains(&digits) && letters.chars().all(char::is_alphabetic);
    let known = letters.chars().count() >= 2 || MARKERS.contains(&&*letters.to_lowercase());
    (fits && known).then_some(letters)
}

/// The name of the series in the title of a comic, which is what stands before the number of
/// the issue. `None` if there is no number.
pub fn name_of(title: &str) -> Option<String> {
    let mut words: Vec<&str> = title
        .split(|c: char| c.is_whitespace() || c == '_')
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .collect();
    // "1941 04 Blue Ribbon Comics 011" begins with its date.
    if let [year, month, rest, ..] = words[..]
        && is_year(year)
        && is_issue(month)
        && !is_issue(rest)
    {
        words.drain(..2);
    }
    let after_first = |fits: &dyn Fn(&str) -> bool| {
        let mut later = words.iter().enumerate().skip(1);
        later.find(|(_, word)| fits(word)).map(|(at, _)| at)
    };
    let mut name: Vec<&str> = if let Some(at) = after_first(&is_issue) {
        words[..at].to_vec()
    } else if let Some((at, letters)) = words
        .iter()
        .enumerate()
        .find_map(|(at, word)| Some((at, before_digits(word)?)))
    {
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

/// What tells series apart: not accents, capitals, signs or spaces.
pub fn key_of(name: &str) -> String {
    fold(name).replace(' ', "")
}

/// A name a model gave.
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
        let text = std::fs::read_to_string(Self::path()).unwrap_or_default();
        let stored: BTreeMap<String, String> = serde_json::from_str(&text).unwrap_or_default();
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
            let _ = std::fs::write(path, text);
        }
    }

    pub fn add(&mut self, names: impl IntoIterator<Item = (String, String)>) {
        for (stem, name) in names {
            let key = key_of(&name);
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
            ("Flash v2 51", "Flash v2"),
            ("Saga #7a", "Saga"),
            ("Sandman - 01-08 (1989)", "Sandman"),
            ("Flash (1987)", "Flash"),
        ] {
            assert_eq!(name_of(title).as_deref(), Some(series), "{title}");
        }
        for title in ["Watchmen", "01 - Batman", "12", "v02", "300"] {
            assert_eq!(name_of(title), None, "{title}");
        }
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
