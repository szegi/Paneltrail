//! Everything the program can do, found by what the reader needs, in their own words: "too
//! small" leads to pages as wide as the window, and "bolą oczy" to the night mode.

use crate::analysis::Downloadable;
use crate::colorfilter::ColorFilter;
use crate::hotkeys::{self, Action};
use crate::lang::tr;
use crate::library::fold;
use crate::options::{self, Item};

/// A way for the page to look, or for the reader to go through it, with a picture of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    WholePage,
    Wide,
    TwoPages,
    Strip,
    Panels,
    Night,
    Warm,
    Filter(ColorFilter),
    CleanScan,
    Sharper,
    Colored,
    Translated,
    BigBalloons,
    ReadAloud,
    Covered,
    Depth,
    Foil,
    PaperPages,
}

impl Look {
    pub const ALL: [Self; 24] = [
        Self::WholePage,
        Self::Wide,
        Self::TwoPages,
        Self::Strip,
        Self::Panels,
        Self::Night,
        Self::Warm,
        Self::Filter(ColorFilter::HighContrast),
        Self::Filter(ColorFilter::LowSaturation),
        Self::Filter(ColorFilter::Vivid),
        Self::Filter(ColorFilter::BlackAndWhite),
        Self::Filter(ColorFilter::Protanopia),
        Self::Filter(ColorFilter::Deuteranopia),
        Self::Filter(ColorFilter::Tritanopia),
        Self::CleanScan,
        Self::Sharper,
        Self::Colored,
        Self::Translated,
        Self::BigBalloons,
        Self::ReadAloud,
        Self::Covered,
        Self::Depth,
        Self::Foil,
        Self::PaperPages,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::WholePage => "Whole page",
            Self::Wide => "Fit to width",
            Self::TwoPages => "2 pages",
            Self::Strip => "Scroll",
            Self::Panels => "Panel by panel",
            Self::Night => "Night mode",
            Self::Warm => "Warm light",
            // In plain words; the medical ones are in what is said about it.
            Self::Filter(ColorFilter::Protanopia) => "Weak red",
            Self::Filter(ColorFilter::Deuteranopia) => "Weak green",
            Self::Filter(ColorFilter::Tritanopia) => "Weak blue",
            Self::Filter(filter) => filter.label(),
            Self::CleanScan => "Clean scan",
            Self::Sharper => "Sharper",
            Self::Colored => "Colored",
            Self::Translated => "Translation",
            Self::BigBalloons => "Bubble pop",
            Self::ReadAloud => "Read aloud",
            Self::Covered => "Spoiler cover",
            Self::Depth => "Depth effect",
            Self::Foil => "Holographic foil",
            Self::PaperPages => "Paper pages",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::WholePage => "One page, all of it in the window",
            Self::Wide => "Pages as wide as the window, with larger letters",
            Self::TwoPages => "Two pages side by side, as in a paper comic",
            Self::Strip => "All pages in one strip to scroll, for webtoons",
            Self::Panels => "One panel after another fills the window",
            Self::Night => "Darker and warmer pages, and dark menus",
            Self::Warm => "Less blue, as from a lamp in the evening",
            Self::Filter(filter) => filter.description(),
            Self::CleanScan => "Cuts off white borders, straightens the page and removes noise",
            Self::Sharper => "Enlarges pages with a low resolution, with sharper lines",
            Self::Colored => "A model on this computer guesses colors for black-and-white pages",
            Self::Translated => "Overlay a translation of every balloon",
            Self::BigBalloons => "Enlarges the speech balloon you point at or tap",
            Self::ReadAloud => "Ctrl+click a balloon to hear its text",
            Self::Covered => "Keeps the page whole, but hides panels until you get to them",
            Self::Depth => "Characters shift against the background as you move the mouse",
            Self::Foil => {
                "A light follows the mouse and glints over the shapes with a rainbow sheen"
            }
            Self::PaperPages => "Pages curl over like paper",
        }
    }

    /// One of the ways to lay the pages out. One of them is always on.
    pub fn is_layout(self) -> bool {
        matches!(
            self,
            Self::WholePage | Self::Wide | Self::TwoPages | Self::Strip | Self::Panels
        )
    }

    /// The key that does the same.
    pub fn action(self) -> Option<Action> {
        Some(match self {
            Self::WholePage => Action::WholePage,
            Self::Wide => Action::ToggleFit,
            Self::Panels => Action::ToggleGuided,
            Self::Translated => Action::ToggleTranslation,
            Self::BigBalloons => Action::ToggleBubblePop,
            Self::ReadAloud => Action::ToggleReadAloud,
            Self::Covered => Action::ToggleCover,
            Self::Depth => Action::ToggleDepth,
            _ => return None,
        })
    }

    /// The model it cannot do without, apart from those of the translation.
    pub fn model(self) -> Option<Downloadable> {
        Some(match self {
            Self::Sharper => Downloadable::Upscaler,
            Self::Colored => Downloadable::Colorizer,
            Self::BigBalloons => Downloadable::BalloonFinder,
            Self::Depth | Self::Foil => Downloadable::DepthModel,
            _ => return None,
        })
    }
}

/// Where a line of what was found leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Look(Look),
    Key(Action),
    Option(Item),
}

impl Target {
    /// A look and its key are one thing.
    fn of_key(action: Action) -> Self {
        let look = Look::ALL.into_iter().find(|l| l.action() == Some(action));
        look.map_or(Self::Key(action), Self::Look)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Look(look) => look.name(),
            Self::Key(Action::JumpBack) => "Back to the page you jumped from",
            Self::Key(action) => hotkeys::name_and_keys(action).map_or("", |(name, _)| name),
            Self::Option(item) => option_name(item),
        }
    }
}

/// An option on its own, without the heading it stands under in the settings.
fn option_name(item: Item) -> &'static str {
    match item {
        Item::Resume => "When Paneltrail starts",
        Item::Navigation => "How pages are turned",
        Item::Mouse => "Esc and the right mouse button",
        Item::Pairs => "Which two pages lie side by side",
        Item::Fit => "The size a page opens in",
        Item::Zoom => "How fast the wheel zooms",
        Item::Pan => "How a page is moved with the mouse",
        Item::Glide => "Soft moving and zooming",
        Item::EdgeStop => "A stop at the edge of the page",
        Item::MiddleZoom => "Zoom with the middle mouse button",
        Item::Riffle => "Riffling with a held key",
        Item::PageCurl => "Paper pages",
        Item::Slider => "Page slider and page number",
        Item::SliderWheel => "The wheel over the page slider",
        Item::AutoHide => "Hiding the toolbar while reading",
        Item::ThumbMenu => "The menu under the thumb",
        Item::Keys => "Shortcuts of your own",
        Item::Colors => "Color vision & contrast",
        Item::Cleanup => "Page cleanup",
        Item::Colorize => "Coloring",
        Item::Cover => "How the spoiler cover looks and works",
        Item::Depth => "How strong the depth is",
        Item::BubblePop => "How balloons are enlarged",
        Item::Background => "The color around the page",
        Item::Dim => "How dark and warm the night mode is",
        Item::Language => "The language of the program",
        Item::InterfaceSize => "Larger buttons and letters of the program",
        Item::HighContrast => "Light, dark or high-contrast menus",
        Item::Pacing => "How the guided view goes through a page",
        Item::Ghost => "The next panel, faintly beside this one",
        Item::NextArrow => "An arrow to the next panel",
        Item::Detector => "Which model finds the panels",
        Item::Reader => "Which model reads the text of balloons",
        Item::Translation => "Which translator is used",
        Item::ReadAloud => "The voice that reads aloud",
        Item::LibraryFolder => "Folders of the library",
        Item::Series => "Stacks of series in the library",
        Item::ReadingRow => "The row of comics being read",
        Item::Extraction => "The model that cuts out objects",
        Item::Xray => "What X-ray looks things up with",
        Item::ModelUse => "Which model does what",
        Item::Models => "Downloaded models",
        Item::Lock => "Child lock",
        Item::Bedtime => "Bedtime",
        Item::WeeklyGoal => "Weekly goal",
    }
}

pub fn entry_of(item: Item) -> Option<&'static options::Entry> {
    options::ENTRIES.iter().find(|entry| entry.item == item)
}

use Look as L;
use Target::{Key, Look as To, Option as Set};

/// What readers say they need, and what helps. The better answer stands first.
const NEEDS: &[(&str, &[Target])] = &[
    (
        "too small tiny can't read cannot letters text bigger larger enlarge \
         za małe małe litery nie widzę nie mogę przeczytać większe powiększ tekst drobne",
        &[
            To(L::Wide),
            To(L::Panels),
            To(L::BigBalloons),
            Set(Item::InterfaceSize),
        ],
    ),
    (
        "dark night evening bed eyes hurt tired sore too bright glare \
         ciemno noc wieczór łóżko bolą oczy zmęczone razi za jasno oślepia",
        &[
            To(L::Night),
            To(L::Warm),
            To(L::Filter(ColorFilter::LowSaturation)),
            Set(Item::HighContrast),
        ],
    ),
    (
        "foreign language don't understand do not understand translate translation polish english \
         japanese obcy język nie rozumiem przetłumacz tłumaczenie po polsku po angielsku japoński",
        &[
            To(L::Translated),
            Set(Item::Translation),
            Set(Item::Language),
        ],
    ),
    (
        "which translator model best quality fast slow better translation bad wrong \
         który tłumacz model najlepszy jakość szybki wolny lepsze tłumaczenie złe kiepskie",
        &[Set(Item::Translation)],
    ),
    (
        "wrong way order backwards manga right to left japanese reading direction \
         zła kolejność od tyłu manga od prawej do lewej kierunek czytania",
        &[Key(Action::ToggleRtl)],
    ),
    (
        "send to a friend share post social media instagram picture image \
         wyślij znajomemu koledze udostępnij wrzuć media społecznościowe obrazek zdjęcie",
        &[
            Key(Action::ToggleCard),
            Key(Action::Pin),
            Key(Action::ToggleClip),
        ],
    ),
    (
        "gif video clip film movie animation reel tiktok \
         gif wideo klip film filmik animacja rolka",
        &[Key(Action::ToggleClip)],
    ),
    (
        "crooked yellow dirty scan white borders margins noise old \
         krzywe krzywy żółte brudny skan białe marginesy ramki szum stary",
        &[To(L::CleanScan), Set(Item::Cleanup)],
    ),
    (
        "blurry blurred pixels low resolution unsharp sharpen \
         rozmazane nieostre niewyraźne piksele słaba rozdzielczość wyostrz",
        &[To(L::Sharper), To(L::CleanScan)],
    ),
    (
        "sideways upside down rotate turn lying on its side \
         bokiem do góry nogami obróć obrót przekręć leży",
        &[Key(Action::TurnPage)],
    ),
    (
        "colors look the same color blind red green can't tell \
         kolory wyglądają tak samo daltonista daltonizm czerwony zielony nie odróżniam",
        &[
            To(L::Filter(ColorFilter::Deuteranopia)),
            To(L::Filter(ColorFilter::Protanopia)),
            To(L::Filter(ColorFilter::Tritanopia)),
        ],
    ),
    (
        "pale faded weak contrast washed out \
         blade wyblakłe słaby kontrast sprane",
        &[
            To(L::Filter(ColorFilter::HighContrast)),
            To(L::Filter(ColorFilter::Vivid)),
            Set(Item::HighContrast),
        ],
    ),
    (
        "black and white add color paint gray \
         czarno białe dodaj kolor pokoloruj szare",
        &[To(L::Colored)],
    ),
    (
        "spoiler spoilers surprise do not see ahead hide the rest \
         spoiler niespodzianka nie chcę widzieć dalej zasłoń dalsze ukryj resztę",
        &[To(L::Covered), Set(Item::Cover)],
    ),
    (
        "read to me aloud listen voice hear \
         przeczytaj mi na głos słuchać posłuchaj lektor",
        &[To(L::ReadAloud), Set(Item::ReadAloud)],
    ),
    (
        "3d fun move alive holographic \
         zabawa ruszaj żywe głębia holograficzne",
        &[To(L::Depth), To(L::Foil), To(L::PaperPages)],
    ),
    (
        "save remember keep bookmark favourite favorite come back note \
         zapisz zapamiętaj zachowaj zakładka ulubione wrócić notatka",
        &[Key(Action::Pin), Key(Action::TogglePinboard)],
    ),
    (
        "lost my place where was i go back previous page jumped \
         zgubiłem się zgubiłam się gdzie byłem gdzie byłam wróć skok",
        &[
            Key(Action::JumpBack),
            Key(Action::GoToPage),
            Key(Action::ToggleOverview),
        ],
    ),
    (
        "find a page all pages preview thumbnails chapter overview \
         znajdź stronę podgląd miniatury rozdział przegląd wszystkie",
        &[Key(Action::ToggleOverview), Key(Action::GoToPage)],
    ),
    (
        "webtoon long scroll strip phone \
         webtoon długi przewijanie przewijać pasek telefon",
        &[To(L::Strip)],
    ),
    (
        "like a book spread both pages open side by side \
         jak książka rozkładówka obie strony obok siebie",
        &[To(L::TwoPages), Set(Item::Pairs), Key(Action::MovePairs)],
    ),
    (
        "cut out character sticker background transparent \
         wytnij postać naklejka tło przezroczyste",
        &[Key(Action::ToggleExtract)],
    ),
    (
        "who is this what is this character object meaning explain \
         kto to jest co to jest postać przedmiot znaczenie wyjaśnij",
        &[Key(Action::ToggleXray)],
    ),
    (
        "nobody sees private secret hide what i read \
         nikt nie widzi prywatnie sekret ukryj co czytam tajne",
        &[Key(Action::Incognito), Set(Item::Lock)],
    ),
    (
        "tv tablet phone another device sofa \
         telewizor tablet telefon inne urządzenie kanapa",
        &[Key(Action::ToggleDevices)],
    ),
    (
        "more room distraction bar in the way clean screen everything off too much \
         więcej miejsca przeszkadza pasek zasłania czysty ekran wyłącz wszystko za dużo",
        &[
            Key(Action::PlainReading),
            Key(Action::ToggleFullscreen),
            Key(Action::ToggleHud),
            Set(Item::AutoHide),
        ],
    ),
    (
        "panels missing joined badly found wrong panel \
         brakuje kadrów połączone źle znalezione zły kadr",
        &[Set(Item::Detector), Key(Action::TogglePanelMap)],
    ),
    (
        "how much did i read time minutes goal \
         ile przeczytałem ile przeczytałam czas minuty cel",
        &[Key(Action::ToggleReading), Set(Item::WeeklyGoal)],
    ),
    (
        "next issue what now finished another comic \
         następny zeszyt co teraz skończyłem skończyłam inny komiks",
        &[Key(Action::NextComic), Key(Action::ToggleLibrary)],
    ),
    (
        "right click mouse button menu shift ctrl alt \
         prawy przycisk myszy prawy klawisz klik menu",
        &[Set(Item::Mouse)],
    ),
    (
        "disk space free up delete models \
         miejsce na dysku zwolnij usuń modele",
        &[Set(Item::Models)],
    ),
];

/// Words of a sentence that say nothing of what is needed, as [`fold`] leaves them.
const EMPTY_WORDS: &[&str] = &[
    "a", "an", "the", "is", "are", "am", "to", "i", "my", "me", "it", "of", "on", "in", "for",
    "how", "do", "want", "page", "pages", "comic", "na", "w", "z", "ze", "sie", "jest", "sa",
    "jak", "chce", "moge", "mi", "mnie", "dla", "strona", "strony", "komiks", "komiksu", "too",
    "za", "very", "bardzo",
];

/// How well `text` answers: 0 not at all, more for words written as they are there.
fn score(typed: &[&str], text: &str) -> u32 {
    let (mut sum, mut hits) = (0, 0);
    for word in typed {
        let best = text
            .split_whitespace()
            .map(|there| {
                if there == *word {
                    4
                } else if word.chars().count() >= 2 && there.starts_with(word) {
                    3
                } else if options::is_near(word, there) {
                    1
                } else {
                    0
                }
            })
            .max()
            .unwrap_or(0);
        sum += best;
        hits += usize::from(best > 0);
    }
    // In a sentence there may be a word or two that nobody thought of.
    if hits * 2 <= typed.len() {
        return 0;
    }
    // Of phrases that fit alike, the one that has less besides.
    sum * 100 / typed.len().max(1) as u32
}

/// Shown before anything is typed.
pub const USUAL: [Target; 8] = [
    To(L::Wide),
    To(L::Panels),
    To(L::Night),
    To(L::Translated),
    To(L::CleanScan),
    Key(Action::Pin),
    Key(Action::ToggleCard),
    Key(Action::ToggleOverview),
];

/// What helps with what was typed, the best first.
pub fn find(typed: &str) -> Vec<Target> {
    let folded = fold(typed);
    let all: Vec<&str> = folded.split_whitespace().collect();
    let telling: Vec<&str> = (all.iter().copied())
        .filter(|word| !EMPTY_WORDS.contains(word))
        .collect();
    let typed = if telling.is_empty() { all } else { telling };
    if typed.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u32, Target)> = Vec::new();
    let mut add = |score: u32, target: Target| {
        if score == 0 {
            return;
        }
        match found.iter_mut().find(|(_, there)| *there == target) {
            Some((best, _)) => *best = (*best).max(score),
            None => found.push((score, target)),
        }
    };
    let both = |text: &str| format!("{text} {}", tr(text));
    for look in Look::ALL {
        // Its name says it best.
        let mut name = both(look.name());
        if let Look::Filter(filter) = look {
            // The word that doctors use.
            name += &format!(" {}", filter.label());
        }
        let name = score(&typed, &fold(&name));
        add(name + if name > 0 { 100 } else { 0 }, To(look));
        add(score(&typed, &fold(&both(look.about()))), To(look));
    }
    for (words, targets) in NEEDS {
        let score = score(&typed, &fold(words));
        for (i, target) in targets.iter().enumerate() {
            add(score.saturating_sub(5 * i as u32), *target);
        }
    }
    for kb in hotkeys::KEYBINDS {
        if kb.action != Action::Find {
            let score = score(&typed, &fold(&both(kb.description)));
            add(score, Target::of_key(kb.action));
        }
    }
    for entry in options::ENTRIES {
        // What does it at once comes before where it is set.
        let score = score(&typed, &options::text_of(entry));
        add(score.saturating_sub(100).max(score.min(1)), Set(entry.item));
    }
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    found.into_iter().map(|(_, target)| target).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(typed: &str) -> Target {
        *find(typed)
            .first()
            .unwrap_or_else(|| panic!("nothing for {typed}"))
    }

    #[test]
    fn needs_lead_to_what_helps() {
        for (typed, target) in [
            ("too small", To(L::Wide)),
            ("za małe litery", To(L::Wide)),
            ("my eyes hurt", To(L::Night)),
            ("bolą mnie oczy", To(L::Night)),
            ("nie rozumiem", To(L::Translated)),
            ("zła kolejność", Key(Action::ToggleRtl)),
            ("wyslij znajomemu", Key(Action::ToggleCard)),
            ("krzywe", To(L::CleanScan)),
            ("żółte strony", To(L::CleanScan)),
            ("spoiler", To(L::Covered)),
            ("hologram", To(L::Foil)),
            ("prawy klawisz", Set(Item::Mouse)),
            ("webtoon", To(L::Strip)),
            ("bokiem", Key(Action::TurnPage)),
            ("protanopia", To(L::Filter(ColorFilter::Protanopia))),
            ("tritanopia", To(L::Filter(ColorFilter::Tritanopia))),
        ] {
            let found = find(typed);
            assert!(
                found.iter().take(2).any(|t| *t == target),
                "{typed}: {found:?}"
            );
        }
        assert_eq!(first("panel by panel"), To(L::Panels));
        assert_eq!(first("night"), To(L::Night));
        assert_eq!(first("tritanopia"), To(L::Filter(ColorFilter::Tritanopia)));
    }

    #[test]
    fn everything_can_be_found_by_its_own_name() {
        for kb in hotkeys::KEYBINDS {
            if kb.action == Action::Find {
                continue;
            }
            let target = Target::of_key(kb.action);
            assert!(find(kb.description).contains(&target), "{:?}", kb.action);
        }
        for look in Look::ALL {
            assert_eq!(first(look.name()), To(look));
        }
        for entry in options::ENTRIES {
            assert!(
                find(entry.heading).contains(&Set(entry.item)),
                "{:?}",
                entry.item
            );
        }
    }

    #[test]
    fn everything_has_a_name() {
        let needs = NEEDS.iter().flat_map(|(_, targets)| targets.iter());
        for target in needs.chain(&USUAL) {
            assert!(!target.name().is_empty(), "{target:?}");
        }
    }

    #[test]
    fn a_slip_of_the_finger_is_forgiven_and_nonsense_is_not() {
        assert!(find("tlumaczneie").contains(&To(L::Translated)));
        assert!(find("qwxzv").is_empty());
        assert!(find("  ").is_empty());
    }
}
