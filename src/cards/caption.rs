//! The wording of the citation: the usual one, a note from the pinboard, or one the reader keeps
//! for all cards.

/// What stands between a comic and its page, in each language of the program.
const BEFORE_PAGE: [&str; 2] = [" · p. ", " · s. "];

/// "Comic · p. 12", or "Comic · s. 12" in Polish. The page may also be several, as "3–7".
pub fn cited(comic: &str, page: impl std::fmt::Display) -> String {
    format!("{comic} · {} {page}", crate::lang::page_mark())
}

/// The comic and what follows "p." in a citation, split at the first one.
pub fn split_citation(citation: &str) -> Option<(&str, &str)> {
    let splits = BEFORE_PAGE
        .iter()
        .filter_map(|mark| citation.split_once(mark));
    splits.min_by_key(|(comic, _)| comic.len())
}

fn usual_wording() -> String {
    cited("{comic}", "{page}")
}

/// Where a picture is from, for its caption.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Origin {
    pub comic: String,
    /// Counted from 1; "3–7" for several, and empty if it is on none.
    pub page: String,
    /// What the reader noted on the pinboard.
    pub note: String,
}

impl Origin {
    pub fn new(comic: String, page: usize, note: String) -> Self {
        let page = (page + 1).to_string();
        Self { comic, page, note }
    }

    /// Reads "Comic · p. 12". What is written in another way is a name altogether.
    pub fn of_citation(citation: &str) -> Self {
        let number = |page: &str| page.chars().all(|c| c.is_ascii_digit() || c == '–');
        let (comic, page) = split_citation(citation)
            .filter(|(_, page)| number(page))
            .unwrap_or((citation, ""));
        Self {
            comic: comic.to_owned(),
            page: page.to_owned(),
            note: String::new(),
        }
    }

    pub fn usual(&self) -> String {
        self.fill(&usual_wording())
    }

    /// Puts the comic, the page and the note in their places. Signs around a note that is not
    /// there go too.
    fn fill(&self, wording: &str) -> String {
        let mut text = wording.to_owned();
        if self.page.is_empty() {
            let bare = text
                .replace("p. {page}", "{page}")
                .replace("s. {page}", "{page}");
            text = without(&bare, "{page}");
        }
        if self.note.is_empty() {
            text = without(&text, "{note}");
        }
        text.replace("{comic}", &self.comic)
            .replace("{page}", &self.page)
            .replace("{note}", &self.note)
    }

    /// Turns a caption for this picture into a wording for any other.
    pub fn as_wording(&self, caption: &str) -> String {
        let mut text = caption.trim().to_owned();
        if !self.note.is_empty() {
            text = text.replace(&self.note, "{note}");
        }
        if !self.comic.is_empty() {
            text = text.replace(&self.comic, "{comic}");
        }
        // Only a number of its own is the page. One that is called a page goes before one that
        // happens to be the same, as in "Part 3 · p. 3".
        let page = self.page.as_str();
        if page.is_empty() {
            return text;
        }
        let digit = |c: char| c.is_ascii_digit();
        let own: Vec<usize> = (text.match_indices(page).map(|(at, _)| at))
            .filter(|at| {
                !text[..*at].ends_with(digit) && !text[at + page.len()..].starts_with(digit)
            })
            .collect();
        let called = |at: &usize| {
            let before = text[..*at].trim_end().trim_end_matches('.').to_lowercase();
            let word = before.rsplit(|c: char| !c.is_alphabetic()).next();
            matches!(word, Some("p" | "pg" | "page" | "s" | "str" | "strona"))
        };
        let mut pages: Vec<usize> = own.iter().copied().filter(called).collect();
        if pages.is_empty() && own.len() == 1 {
            pages = own;
        }
        for at in pages.into_iter().rev() {
            text.replace_range(at..at + page.len(), "{page}");
        }
        text
    }
}

/// Leaves a place out, with the signs around it.
fn without(text: &str, place: &str) -> String {
    if !text.contains(place) {
        return text.to_owned();
    }
    let sign = |c: char| c.is_whitespace() || "·-–—:,|".contains(c);
    let parts: Vec<&str> = text
        .split(place)
        .map(|part| part.trim_matches(sign))
        .filter(|part| !part.is_empty())
        .collect();
    parts.join(" · ")
}

/// The caption for a picture in the reader's wording, or the usual one.
pub fn wording(origin: &Origin, own: Option<&str>) -> String {
    if *origin == Origin::default() {
        // A pasted picture is from nowhere.
        return String::new();
    }
    own.map_or_else(|| origin.usual(), |own| origin.fill(own))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wording_fits_the_next_picture_too() {
        let first = Origin {
            comic: "Night 12".into(),
            page: "2".into(),
            note: "the map".into(),
        };
        assert_eq!(first.usual(), "Night 12 · p. 2");
        let own = first.as_wording("the map (Night 12, 2) by @me");
        assert_eq!(own, "{note} ({comic}, {page}) by @me");
        let next = Origin {
            comic: "Day".into(),
            page: "7".into(),
            note: "a dog".into(),
        };
        assert_eq!(wording(&next, Some(&own)), "a dog (Day, 7) by @me");
        assert_eq!(wording(&next, None), "Day · p. 7");
        // Another number that is the same as the page stays.
        assert_eq!(first.as_wording("Part 2 · p. 2"), "Part 2 · p. {page}");
        assert_eq!(first.as_wording("2 of 2"), "2 of 2");
    }

    #[test]
    fn a_missing_note_leaves_no_gap() {
        let plain = Origin {
            comic: "Day".into(),
            page: "7".into(),
            note: String::new(),
        };
        assert_eq!(wording(&plain, Some("{note} · {comic}")), "Day");
        assert_eq!(wording(&plain, Some("{comic}: {note}")), "Day");
        let many = Origin::of_citation("Day · p. 3–7, Night · p. 2");
        assert_eq!(many.usual(), "Day · p. 3–7, Night · p. 2");
        assert_eq!(wording(&many, Some("{note}")), "");
        assert_eq!(Origin::of_citation("Dzień · s. 4").page, "4");
        let some = Origin::of_citation("Day · p. 3–7");
        assert_eq!(wording(&some, Some("{comic} ({page})")), "Day (3–7)");
    }
}
