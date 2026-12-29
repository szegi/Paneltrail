//! What is in the settings window: which option is on which tab, and how it is found by typing.

use crate::lang::tr;
use crate::library::fold;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    Reading,
    Look,
    Panels,
    Balloons,
    Translation,
    Voice,
    Xray,
    Library,
    Models,
}

impl Tab {
    pub const ALL: [Self; 10] = [
        Self::General,
        Self::Reading,
        Self::Look,
        Self::Panels,
        Self::Balloons,
        Self::Translation,
        Self::Voice,
        Self::Xray,
        Self::Library,
        Self::Models,
    ];

    /// The tab `by` places further along, coming round at the ends.
    pub fn step(self, by: isize) -> Self {
        let at = Self::ALL.iter().position(|t| *t == self).unwrap_or(0) as isize;
        let count = Self::ALL.len() as isize;
        Self::ALL[(at + by).rem_euclid(count) as usize]
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Reading => "Reading",
            Self::Look => "Picture",
            Self::Panels => "Panels",
            Self::Balloons => "Balloons",
            Self::Translation => "Translation",
            Self::Voice => "Voice",
            Self::Xray => "X-ray",
            Self::Library => "Library",
            Self::Models => "Models",
        }
    }
}

/// An option, or a few that make sense only together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Resume,
    Navigation,
    /// Where Esc and a right click lead.
    Mouse,
    Pairs,
    Fit,
    Zoom,
    Pan,
    Glide,
    EdgeStop,
    MiddleZoom,
    Riffle,
    PageCurl,
    Slider,
    SliderWheel,
    AutoHide,
    ThumbMenu,
    Keys,
    Colors,
    Cleanup,
    Colorize,
    Cover,
    Depth,
    BubblePop,
    Background,
    Dim,
    Language,
    InterfaceSize,
    HighContrast,
    Pacing,
    Ghost,
    NextArrow,
    Detector,
    /// Who reads the text of the balloons.
    Reader,
    Translation,
    ReadAloud,
    LibraryFolder,
    Series,
    ReadingRow,
    Extraction,
    Xray,
    /// Which model does what.
    ModelUse,
    Models,
    Lock,
    Bedtime,
    WeeklyGoal,
}

pub struct Entry {
    pub item: Item,
    pub tab: Tab,
    /// Neighbours with the same one stand below it together.
    pub heading: &'static str,
    /// What the reader may type for it besides the heading, also in Polish.
    words: &'static str,
}

const fn entry(item: Item, tab: Tab, heading: &'static str, words: &'static str) -> Entry {
    Entry {
        item,
        tab,
        heading,
        words,
    }
}

pub const ENTRIES: &[Entry] = &[
    entry(
        Item::Language,
        Tab::General,
        "Interface",
        "language english polish menus translation of the program \
         język polski angielski po polsku menu tłumaczenie programu",
    ),
    entry(
        Item::HighContrast,
        Tab::General,
        "Interface",
        "high contrast theme black white yellow outline accessibility low vision dark light mode night theme \
         wysoki kontrast motyw jasny ciemny tryb czarny biały żółty obramowanie dostępność słaby wzrok",
    ),
    entry(
        Item::InterfaceSize,
        Tab::General,
        "Interface",
        "interface size scale zoom font letters larger bigger text buttons menus accessibility ctrl plus minus \
         interfejs czcionka litery rozmiar skala powiększenie większy tekst przyciski menu dostępność",
    ),
    entry(
        Item::Resume,
        Tab::General,
        "When Paneltrail starts",
        "resume reading continue last comic ask startup auto off full screen fullscreen \
         wznów wznawianie kontynuuj ostatni komiks zeszyt start uruchomienie",
    ),
    entry(
        Item::Keys,
        Tab::General,
        "Shortcuts",
        "keys keyboard hotkeys shortcuts rotate turn page back jump full screen fullscreen \
         statistics incognito private \
         skróty skrótów klawisze klawiszy klawiatura zmień własne change remap rebind own obrót obróć powrót skok",
    ),
    entry(
        Item::Lock,
        Tab::General,
        "Child lock",
        "child children kid kids parent parental lock code pin block online internet download \
         family safe school \
         blokada rodzicielska rodzic dziecko dzieci kod zablokuj internet pobieranie szkoła",
    ),
    entry(
        Item::Navigation,
        Tab::Reading,
        "Turning pages",
        "page navigation turn click zones arrow buttons next previous \
         strony nawigacja przewracanie kliknięcie strefy strzałki przyciski następna poprzednia",
    ),
    entry(
        Item::Riffle,
        Tab::Reading,
        "Turning pages",
        "riffle flip thumb hold page down up fast quick chapters pins spreads brake \
         kartkowanie kartkuj kciuk przytrzymanie szybkie rozdziały piny rozkładówki hamulec",
    ),
    entry(
        Item::EdgeStop,
        Tab::Reading,
        "Turning pages",
        "stop scroll scrolling wheel edge border barrier resistance pause accidental turn zoomed \
         próg opór krawędź blokada pauza kółko rolka przewijanie przypadkowe",
    ),
    entry(
        Item::PageCurl,
        Tab::Reading,
        "Turning pages",
        "page curl paper turn drag pull animation physical book transition \
         zawijanie kartki papier przewracanie przeciąganie animacja przejście",
    ),
    entry(
        Item::Fit,
        Tab::Reading,
        "Size and movement",
        "fit width window whole page keep remember zoom \
         dopasuj dopasowanie szerokość okna cała strona zapamiętaj powiększenie",
    ),
    entry(
        Item::Pairs,
        Tab::Reading,
        "Size and movement",
        "two pages spread side by side cover alone pairs double \
         dwie strony obok siebie rozkładówka okładka osobno pary",
    ),
    entry(
        Item::Glide,
        Tab::Reading,
        "Size and movement",
        "smooth soft slow down glide inertia spring animation moving zooming \
         płynne miękkie wyhamowanie sprężyna ruch przesuwanie przybliżanie animacja",
    ),
    entry(
        Item::Zoom,
        Tab::Reading,
        "Mouse and keys",
        "zoom sensitivity speed magnify \
         przybliżanie powiększenie czułość szybkość",
    ),
    entry(
        Item::Pan,
        Tab::Reading,
        "Mouse and keys",
        "pan control mouse drag ctrl move \
         przesuwanie przeciąganie mysz",
    ),
    entry(
        Item::MiddleZoom,
        Tab::Reading,
        "Mouse and keys",
        "middle mouse button click wheel zoom in detail spot 2x \
         środkowy przycisk myszy kliknięcie kółkiem rolką zbliżenie powiększenie szczegół",
    ),
    entry(
        Item::Mouse,
        Tab::Reading,
        "Mouse and keys",
        "right click shift ctrl alt menu esc escape back library \
         prawy klawisz przycisk klik menu powrót wróć cofa biblioteka",
    ),
    entry(
        Item::Slider,
        Tab::Reading,
        "Page slider",
        "always show fan pages out accordion scrubber bar strip cards page number counter corner \
         numer strony suwak pasek stron wachlarz karty akordeon zawsze",
    ),
    entry(
        Item::SliderWheel,
        Tab::Reading,
        "Page slider",
        "mouse wheel scroll single pages notch \
         kółko rolka myszy suwak przewijanie",
    ),
    entry(
        Item::AutoHide,
        Tab::Reading,
        "Toolbar and touch",
        "hide hud pointer cursor mouse rest idle seconds \
         ukrywanie ukryj pasek narzędzi kursor wskaźnik mysz bezczynność",
    ),
    entry(
        Item::ThumbMenu,
        Tab::Reading,
        "Toolbar and touch",
        "thumb finger hold long press menu tablet touch screen arc \
         kciuk palec przytrzymanie dotyk ekran półkoliste",
    ),
    entry(
        Item::Bedtime,
        Tab::Reading,
        "Reading stats",
        "bedtime sleep night evening hour late clock \
         pora snu spać sen godzina wieczór noc zegar",
    ),
    entry(
        Item::WeeklyGoal,
        Tab::Reading,
        "Reading stats",
        "weekly goal target week pages issues habit calendar \
         cel tygodnia tygodniowy tydzień strony zeszyty kalendarz",
    ),
    entry(
        Item::Colors,
        Tab::Look,
        "Color vision & contrast",
        "colour filter blindness colorblind color-blind protanopia deuteranopia tritanopia high low saturation strength \
         kolory filtr barwy daltonizm ślepota kontrast nasycenie wygląd",
    ),
    entry(
        Item::Cleanup,
        Tab::Look,
        "Page cleanup",
        "crop trim white borders margins straighten rotate crooked scan skew denoise noise grain \
         upscale enlarge low resolution blurry sharpen \
         czyszczenie stron przycinanie białe marginesy ramki prostowanie krzywe skany szum \
         odszumianie powiększanie rozdzielczość ostrość",
    ),
    entry(
        Item::Colorize,
        Tab::Look,
        "Coloring",
        "colorize colourize color black and white gray manga \
         kolorowanie koloruj czarno-białe szare kolor manga",
    ),
    entry(
        Item::Cover,
        Tab::Look,
        "Spoiler cover",
        "hide unread panels blur scratch reveal fog wipe strength \
         zasłona spoilery ukryj rozmycie zdrapka zdrapywanie mgła kadry",
    ),
    entry(
        Item::Depth,
        Tab::Look,
        "Depth effect",
        "3d parallax layers tilt strength \
         holographic hologram foil shine glint light sheen rainbow \
         głębia efekt paralaksa warstwy przechylanie folia holograficzna błysk połysk światło tęcza",
    ),
    entry(
        Item::Background,
        Tab::Look,
        "Around the page",
        "background color colour black white gray grey paper dark light night margin \
         tło kolor czarne białe szare ciemne jasne noc margines",
    ),
    entry(
        Item::Dim,
        Tab::Look,
        "Brightness",
        "dim darker night mode dark evening bed bright warm warmth blue light orange amber sleep \
         jasność jaśniej przyciemnij ciemniej noc nocny tryb wieczór ciepłe ciepło niebieskie światło sen",
    ),
    entry(
        Item::Detector,
        Tab::Panels,
        "Finding panels",
        "detector detection model yolo detr heuristic built-in custom onnx manga \
         wykrywanie kadry kadrów model własny plik",
    ),
    entry(
        Item::Pacing,
        Tab::Panels,
        "Guided view",
        "pacing overview panel by panel timed step regroup small tall halves \
         prowadzony widok kadr kadry tempo przegląd cała strona",
    ),
    entry(
        Item::Ghost,
        Tab::Panels,
        "Guided view",
        "ghost next panel preview faint grey strength \
         duch następny kadr podgląd siła",
    ),
    entry(
        Item::NextArrow,
        Tab::Panels,
        "Guided view",
        "arrow next panel direction unusual layouts columns \
         strzałka kierunek następny kadr układ kolumny",
    ),
    entry(
        Item::Reader,
        Tab::Balloons,
        "Reading the text",
        "read reader ocr balloons model paddleocr manga japanese comic language source api key \
         server url offline ollama claude gemini openai \
         czytanie odczyt rozpoznawanie tekst tekstu dymek dymki model język komiksu japoński klucz",
    ),
    entry(
        Item::BubblePop,
        Tab::Balloons,
        "Bubble pop",
        "enlarge speech balloon balloons bubbles size hover tap tab key keyboard \
         dymek dymki dymków powiększ powiększenie wielkość",
    ),
    entry(
        Item::Translation,
        Tab::Translation,
        "Translation",
        "translate language engine model api key server url offline ollama claude \
         gemini openai deepl google microsoft mymemory libretranslate \
         tłumaczenie tłumaczenia tłumacz tłumaczyć przetłumacz translator język polski angielski klucz serwer adres",
    ),
    entry(
        Item::ReadAloud,
        Tab::Voice,
        "Reading aloud",
        "read aloud speech voice tts text to speech speak listen sound supertonic mms piper \
         czytaj na głos czytanie głos mowa lektor syntezator słuchaj dźwięk",
    ),
    entry(
        Item::Xray,
        Tab::Xray,
        "X-ray view",
        "xray describe look up identify wikipedia brave search vision model api key \
         rentgen opisz rozpoznaj wyszukiwanie klucz",
    ),
    entry(
        Item::LibraryFolder,
        Tab::Library,
        "Comics folders",
        "library folder folders several add remove covers list files explorer flat choose directory \
         biblioteka kolekcja półka katalog katalogi foldery kilka dodaj usuń okładki wybierz komiksy płaski",
    ),
    entry(
        Item::Series,
        Tab::Library,
        "Series",
        "library stack stacks pile group grouping prefix issues language model ai sort names \
         biblioteka seria serie stos stosy grupowanie grupuj zeszyty prefiks nazwy plików",
    ),
    entry(
        Item::ReadingRow,
        Tab::Library,
        "Comics being read",
        "library row top unfinished progress sessions \
         biblioteka rząd niedokończone zeszyty postęp sesje pasek czytane",
    ),
    entry(
        Item::ModelUse,
        Tab::Models,
        "Which model does what",
        "models all overview choose used list ai \
         modele wszystkie przegląd wybór wybierz używane lista",
    ),
    entry(
        Item::Extraction,
        Tab::Models,
        "Object extraction",
        "extract cut out objects cutouts mobilesam \
         wycinanie wytnij obiekty postacie",
    ),
    entry(
        Item::Models,
        Tab::Models,
        "Downloaded models",
        "download delete check sha-256 checksum size disk space files \
         pobrane modele usuń sprawdź suma miejsce dysk pliki",
    ),
];

/// All words an option is found by, also those of its heading as it is on screen.
pub fn text_of(entry: &Entry) -> String {
    let (heading, tab) = (entry.heading, entry.tab.label());
    let words = entry.words;
    fold(&format!(
        "{heading} {tab} {words} {} {}",
        tr(heading),
        tr(tab)
    ))
}

/// The options that fit what was typed: the beginning of every word of it has to be there.
pub fn search(typed: &str) -> Vec<&'static Entry> {
    let typed = fold(typed);
    let typed: Vec<&str> = typed.split_whitespace().collect();
    let fits = |entry: &&Entry| {
        let text = text_of(entry);
        typed
            .iter()
            .all(|begin| text.split_whitespace().any(|word| word.starts_with(begin)))
    };
    let found: Vec<_> = ENTRIES.iter().filter(fits).collect();
    if !found.is_empty() {
        return found;
    }
    // Nothing is written so: another ending of the word, or a slip of the finger.
    let nearly = |entry: &&Entry| {
        let text = text_of(entry);
        let near = |typed: &&str| text.split_whitespace().any(|word| is_near(typed, word));
        typed.iter().all(near)
    };
    ENTRIES.iter().filter(nearly).collect()
}

/// Whether a word was meant that begins like `typed`, with a letter or two wrong, missing,
/// too many or changed around, or with another ending.
pub fn is_near(typed: &str, word: &str) -> bool {
    let typed: Vec<char> = typed.chars().collect();
    let word: Vec<char> = word.chars().collect();
    let slips = match typed.len() {
        0..=3 => return typed == word,
        4..=7 => 1,
        _ => 2,
    };
    let stem = typed.iter().zip(&word).take_while(|(a, b)| a == b).count();
    if stem >= 5 && stem + 3 >= typed.len() && stem + 3 >= word.len() {
        return true;
    }
    let shortest = typed.len().saturating_sub(slips);
    let longest = (typed.len() + slips).min(word.len());
    (shortest..=longest).any(|end| slips_between(&typed, &word[..end]) <= slips)
}

/// How many letters are to be changed, put in, left out or changed around.
fn slips_between(a: &[char], b: &[char]) -> usize {
    let mut rows = vec![(0..=b.len()).collect::<Vec<usize>>()];
    for (i, x) in a.iter().enumerate() {
        let mut row = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            let same = usize::from(x != y);
            let mut least = (rows[i][j] + same).min(rows[i][j + 1] + 1).min(row[j] + 1);
            if i > 0 && j > 0 && a[i - 1] == *y && b[j - 1] == *x {
                least = least.min(rows[i - 1][j - 1] + 1);
            }
            row.push(least);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

/// Whether anything was typed that can be looked for.
pub fn is_searching(typed: &str) -> bool {
    !fold(typed).trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(typed: &str) -> Vec<Item> {
        search(typed).iter().map(|entry| entry.item).collect()
    }

    #[test]
    fn options_are_found_in_both_languages() {
        assert_eq!(found("cursor"), [Item::AutoHide]);
        assert_eq!(found("KURSOR"), [Item::AutoHide]);
        assert_eq!(found("dymek"), [Item::Reader, Item::BubblePop]);
        assert_eq!(
            found("wheel"),
            [Item::EdgeStop, Item::MiddleZoom, Item::SliderWheel]
        );
        assert_eq!(found("opór"), [Item::EdgeStop]);
        assert_eq!(found("tło"), [Item::Background]);
        assert_eq!(found("curl"), [Item::PageCurl]);
        assert_eq!(found("zawijanie"), [Item::PageCurl]);
        assert_eq!(found("glebia"), [Item::Depth]);
        assert_eq!(found("głęb"), [Item::Depth]);
        assert_eq!(found("protan"), [Item::Colors]);
        assert_eq!(
            found("api key"),
            [Item::Reader, Item::Translation, Item::Xray]
        );
        assert!(found("no such option").is_empty());
    }

    #[test]
    fn a_slip_of_the_finger_finds_the_option_all_the_same() {
        assert_eq!(found("cursro"), [Item::AutoHide]);
        assert!(found("dymkek").contains(&Item::BubblePop));
        assert!(found("tlumacze").contains(&Item::Translation));
        assert!(found("tlumaczneie").contains(&Item::Translation));
        assert!(found("skrotow").contains(&Item::Keys));
        assert_eq!(found("rodzicielski"), [Item::Lock]);
        assert!(found("qqqq").is_empty() && found("xy").is_empty());
    }

    #[test]
    fn every_option_is_once_on_a_tab_with_others_of_its_heading() {
        for tab in Tab::ALL {
            let on_tab: Vec<&Entry> = ENTRIES.iter().filter(|e| e.tab == tab).collect();
            assert!(!on_tab.is_empty(), "{tab:?}");
            let mut headings: Vec<&str> = on_tab.iter().map(|e| e.heading).collect();
            headings.dedup();
            let count = headings.len();
            headings.sort_unstable();
            headings.dedup();
            assert_eq!(headings.len(), count, "{tab:?}");
        }
        for (i, entry) in ENTRIES.iter().enumerate() {
            assert!(ENTRIES[i + 1..].iter().all(|e| e.item != entry.item));
        }
    }

    #[test]
    fn tabs_follow_each_other_and_come_round() {
        assert_eq!(Tab::Reading.step(1), Tab::Look);
        assert_eq!(Tab::Look.step(-1), Tab::Reading);
        assert_eq!(Tab::Models.step(1), Tab::General);
        assert_eq!(Tab::General.step(-1), Tab::Models);
        assert_eq!(Tab::Panels.step(0), Tab::Panels);
        assert_eq!(Tab::Reading.step(10), Tab::Reading);
    }

    #[test]
    fn nothing_typed_is_no_search() {
        assert!(!is_searching("  "));
        assert!(is_searching("a"));
    }
}
