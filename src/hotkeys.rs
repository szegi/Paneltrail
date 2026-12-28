// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

use serde::{Deserialize, Serialize};
use std::sync::{PoisonError, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    NextPage,
    /// Down the page first, if it is higher than the window.
    ReadOn,
    PrevPage,
    FirstPage,
    LastPage,
    ToggleSpread,
    /// Moves the pairs of pages by one.
    MovePairs,
    ToggleFit,
    ToggleRtl,
    ToggleHud,
    ToggleFullscreen,
    ToggleSettings,
    ToggleAbout,
    ToggleGuided,
    TogglePanelMap,
    ToggleTranslation,
    ToggleXray,
    ToggleExtract,
    ToggleCard,
    ToggleClip,
    NextColorFilter,
    ToggleCover,
    ToggleDepth,
    ToggleBubblePop,
    ToggleReadAloud,
    ToggleReading,
    /// All effects and tools off.
    PlainReading,
    /// The field that finds everything the program can do.
    Find,
    Incognito,
    ToggleOverview,
    Pin,
    TogglePinboard,
    ToggleLibrary,
    ToggleDevices,
    NextComic,
    /// With Shift, unlike the others.
    PreviousComic,
    ZoomIn,
    ZoomOut,
    WholePage,
    TurnPage,
    GoToPage,
    JumpBack,
    JumpOnwards,
    Quit,
    Escape,
}

pub struct Keybind {
    pub action: Action,
    pub keys: &'static [egui::Key],
    pub ctrl: bool,
    pub description: &'static str,
}

pub const KEYBINDS: &[Keybind] = &[
    Keybind {
        action: Action::ReadOn,
        keys: &[egui::Key::Space],
        ctrl: false,
        description: "Next page, or further down a large page",
    },
    Keybind {
        action: Action::PrevPage,
        keys: &[egui::Key::Backspace],
        ctrl: false,
        description: "Previous page",
    },
    Keybind {
        action: Action::FirstPage,
        keys: &[egui::Key::Home],
        ctrl: false,
        description: "First page",
    },
    Keybind {
        action: Action::LastPage,
        keys: &[egui::Key::End],
        ctrl: false,
        description: "Last page",
    },
    Keybind {
        action: Action::ToggleSpread,
        keys: &[egui::Key::D],
        ctrl: false,
        description: "One page, two pages or a strip to scroll",
    },
    Keybind {
        action: Action::MovePairs,
        keys: &[egui::Key::Y],
        ctrl: false,
        description: "Two pages: move the pairs by one page",
    },
    Keybind {
        action: Action::ToggleFit,
        keys: &[egui::Key::Q],
        ctrl: false,
        description: "Fit to the width of the window, or the whole page",
    },
    Keybind {
        action: Action::ZoomIn,
        keys: &[egui::Key::Plus, egui::Key::Equals],
        ctrl: false,
        description: "Zoom in",
    },
    Keybind {
        action: Action::ZoomOut,
        keys: &[egui::Key::Minus],
        ctrl: false,
        description: "Zoom out",
    },
    Keybind {
        action: Action::WholePage,
        keys: &[egui::Key::Num0],
        ctrl: false,
        description: "Back to the usual size and place of the page",
    },
    Keybind {
        action: Action::ToggleRtl,
        keys: &[egui::Key::M],
        ctrl: false,
        description: "Read from the right or from the left",
    },
    Keybind {
        action: Action::ToggleGuided,
        keys: &[egui::Key::G],
        ctrl: false,
        description: "Panel by panel",
    },
    Keybind {
        action: Action::TogglePanelMap,
        keys: &[egui::Key::P],
        ctrl: false,
        description: "Panel map",
    },
    Keybind {
        action: Action::ToggleTranslation,
        keys: &[egui::Key::T],
        ctrl: false,
        description: "Translate the page",
    },
    Keybind {
        action: Action::ToggleXray,
        keys: &[egui::Key::X],
        ctrl: false,
        description: "X-ray: learn what is in the picture",
    },
    Keybind {
        action: Action::ToggleExtract,
        keys: &[egui::Key::E],
        ctrl: false,
        description: "Cut out objects",
    },
    Keybind {
        action: Action::ToggleCard,
        keys: &[egui::Key::K],
        ctrl: false,
        description: "Make a card",
    },
    Keybind {
        action: Action::ToggleClip,
        keys: &[egui::Key::A],
        ctrl: false,
        description: "Collect panels for pictures, a GIF or a video",
    },
    Keybind {
        action: Action::NextColorFilter,
        keys: &[egui::Key::C],
        ctrl: false,
        description: "Next color filter",
    },
    Keybind {
        action: Action::ToggleCover,
        keys: &[egui::Key::V],
        ctrl: false,
        description: "Spoiler cover: hide panels until you get to them",
    },
    Keybind {
        action: Action::ToggleBubblePop,
        keys: &[egui::Key::U],
        ctrl: false,
        description: "Bubble pop: enlarge the balloon under the pointer",
    },
    Keybind {
        action: Action::ToggleReadAloud,
        keys: &[egui::Key::W],
        ctrl: false,
        description: "Read aloud: Ctrl+click a balloon to hear it",
    },
    Keybind {
        action: Action::ToggleDepth,
        keys: &[egui::Key::Z],
        ctrl: false,
        description: "Depth effect: layers that follow the mouse",
    },
    Keybind {
        action: Action::PlainReading,
        keys: &[egui::Key::O],
        ctrl: false,
        description: "Turn all effects and tools off",
    },
    Keybind {
        action: Action::ToggleOverview,
        keys: &[egui::Key::B],
        ctrl: false,
        description: "All pages at once",
    },
    Keybind {
        action: Action::Pin,
        keys: &[egui::Key::I],
        ctrl: false,
        description: "Pin what is on screen; with Shift, the panel pointed at",
    },
    Keybind {
        action: Action::TogglePinboard,
        keys: &[egui::Key::J],
        ctrl: false,
        description: "Pinboard",
    },
    Keybind {
        action: Action::ToggleLibrary,
        keys: &[egui::Key::L],
        ctrl: false,
        description: "Library",
    },
    Keybind {
        action: Action::NextComic,
        keys: &[egui::Key::N],
        ctrl: false,
        description: "Next comic in the folder",
    },
    Keybind {
        action: Action::GoToPage,
        keys: &[egui::Key::G],
        ctrl: true,
        description: "Go to a page by its number",
    },
    Keybind {
        action: Action::TurnPage,
        keys: &[egui::Key::R],
        ctrl: false,
        description: "Rotate the page by 90°",
    },
    Keybind {
        action: Action::ToggleReading,
        keys: &[egui::Key::S],
        ctrl: false,
        description: "Reading stats",
    },
    Keybind {
        action: Action::ToggleDevices,
        keys: &[egui::Key::D],
        ctrl: true,
        description: "Read on other devices at home",
    },
    Keybind {
        action: Action::Incognito,
        keys: &[egui::Key::N],
        ctrl: true,
        description: "Incognito: keep what you read out of the history",
    },
    Keybind {
        action: Action::ToggleHud,
        keys: &[egui::Key::H],
        ctrl: false,
        description: "Show or hide the toolbar",
    },
    Keybind {
        action: Action::ToggleFullscreen,
        keys: &[egui::Key::Enter, egui::Key::F, egui::Key::F11],
        ctrl: false,
        description: "Full screen",
    },
    Keybind {
        action: Action::Escape,
        keys: &[egui::Key::Escape],
        ctrl: false,
        description: "Close, finish or go back",
    },
    Keybind {
        action: Action::Open,
        keys: &[egui::Key::O],
        ctrl: true,
        description: "Open a comic",
    },
    Keybind {
        action: Action::Quit,
        keys: &[egui::Key::Q],
        ctrl: true,
        description: "Close Paneltrail",
    },
    Keybind {
        action: Action::ToggleSettings,
        keys: &[egui::Key::Comma],
        ctrl: true,
        description: "Settings",
    },
    Keybind {
        action: Action::Find,
        keys: &[egui::Key::Slash],
        ctrl: false,
        description: "Find anything the program can do",
    },
    Keybind {
        action: Action::ToggleAbout,
        keys: &[egui::Key::F1],
        ctrl: false,
        description: "Shortcuts",
    },
];

/// A shortcut the reader chose in place of the usual one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnKey {
    /// The name of the [`Action`].
    pub action: String,
    pub key: String,
    pub ctrl: bool,
}

type Chosen = (Action, egui::Key, bool);

static OWN: RwLock<(Vec<OwnKey>, Vec<Chosen>)> = RwLock::new((Vec::new(), Vec::new()));

/// Called every frame with what the settings say.
pub fn set_own(own: &[OwnKey]) {
    if OWN.read().unwrap_or_else(PoisonError::into_inner).0 == own {
        return;
    }
    let read = |own: &OwnKey| {
        let named = |kb: &&Keybind| format!("{:?}", kb.action) == own.action;
        let action = KEYBINDS.iter().find(named)?.action;
        let key = egui::Key::from_name(&own.key)?;
        may_change(action).then_some((action, key, own.ctrl))
    };
    let chosen = own.iter().filter_map(read).collect();
    *OWN.write().unwrap_or_else(PoisonError::into_inner) = (own.to_vec(), chosen);
}

/// Esc always leads out, and the settings stay within reach.
pub fn may_change(action: Action) -> bool {
    !matches!(action, Action::Escape | Action::ToggleSettings)
}

/// Whether a key can be given to an action. The others move in the pages, menus and windows, or
/// are those of the clipboard.
pub fn may_be_chosen(key: egui::Key, ctrl: bool) -> bool {
    use egui::Key;
    let moves = matches!(
        key,
        Key::ArrowLeft
            | Key::ArrowRight
            | Key::ArrowUp
            | Key::ArrowDown
            | Key::PageUp
            | Key::PageDown
            | Key::Tab
            | Key::Enter
            | Key::Escape
    );
    let taken = matches!(
        key,
        Key::C | Key::V | Key::X | Key::A | Key::Z | Key::F | Key::Comma
    );
    // egui sizes the interface with these.
    let sizes = matches!(key, Key::Plus | Key::Minus | Key::Equals | Key::Num0);
    !moves && !(ctrl && (taken || sizes))
}

/// The keys of an action: the reader's own one, or the usual ones that no other action has now.
fn keys_of(kb: &Keybind) -> Vec<(egui::Key, bool)> {
    let own = OWN.read().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, key, ctrl)) = own.1.iter().find(|(action, ..)| *action == kb.action) {
        return vec![(*key, *ctrl)];
    }
    let taken = |key| {
        own.1
            .iter()
            .any(|(_, k, ctrl)| (*k, *ctrl) == (key, kb.ctrl))
    };
    let usual = kb.keys.iter().copied().filter(|key| !taken(*key));
    usual.map(|key| (key, kb.ctrl)).collect()
}

/// Gives a key to an action. One that had it before gets the key this action had. Says which
/// one that was.
pub fn choose(own: &mut Vec<OwnKey>, action: Action, key: egui::Key, ctrl: bool) -> Option<Action> {
    set_own(own);
    let of = |action| KEYBINDS.iter().find(|kb: &&Keybind| kb.action == action);
    let before = of(action).and_then(|kb| keys_of(kb).first().copied());
    let had = KEYBINDS
        .iter()
        .find(|kb| keys_of(kb).contains(&(key, ctrl)));
    let mut give = |action: Action, (key, ctrl): (egui::Key, bool)| {
        let name = format!("{action:?}");
        own.retain(|own| own.action != name);
        let kb = of(action);
        let usual = kb.is_some_and(|kb| kb.ctrl == ctrl && kb.keys.first() == Some(&key));
        if !usual {
            own.push(OwnKey {
                action: name,
                key: key.name().to_owned(),
                ctrl,
            });
        }
    };
    if let (Some(had), Some(before)) = (had, before)
        && had.action != action
        && keys_of(had).len() == 1
    {
        give(had.action, before);
    }
    give(action, (key, ctrl));
    set_own(own);
    had.map(|kb| kb.action).filter(|had| *had != action)
}

/// What an action is called in the list of shortcuts, and its keys now.
pub fn name_and_keys(action: Action) -> Option<(&'static str, String)> {
    let kb = KEYBINDS.iter().find(|kb| kb.action == action)?;
    let keys = keys_of(kb).into_iter();
    let keys: Vec<String> = keys.map(|(key, ctrl)| format_key(key, ctrl)).collect();
    Some((kb.description, keys.join(" / ")))
}

/// What the key that egui calls `command` is named: on a Mac, Ctrl and a click is a right click.
pub const CTRL: &str = if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Ctrl"
};

/// What the key that egui calls `alt` is named.
pub const ALT: &str = if cfg!(target_os = "macos") {
    "Option"
} else {
    "Alt"
};

/// What a key does with these modifiers. A focused slider or field keeps the keys that move in
/// it, as in Komaz 0.3.3.
fn action_of(
    key: egui::Key,
    held: egui::Modifiers,
    rtl_mode: bool,
    has_widget_focus: bool,
) -> Option<Action> {
    use egui::Key;
    let right = match key {
        Key::ArrowLeft => Some(false),
        Key::ArrowRight => Some(true),
        _ => None,
    };
    if let Some(right) = right {
        if held.alt && !held.command {
            return Some(if right {
                Action::JumpOnwards
            } else {
                Action::JumpBack
            });
        }
        // With Shift they riffle (app/riffle.rs).
        if held.command || held.alt || held.shift || has_widget_focus {
            return None;
        }
        // They change places where a comic is read from right to left.
        return Some(if right == rtl_mode {
            Action::PrevPage
        } else {
            Action::NextPage
        });
    }
    // Alt+Space and the like are for the window, not shortcuts of ours (Komaz 0.3.3).
    let kept = matches!(key, Key::Space | Key::Backspace | Key::Home | Key::End);
    if held.alt || (kept && has_widget_focus) {
        return None;
    }
    let mut keybinds = KEYBINDS.iter();
    let found = keybinds.find(|kb| keys_of(kb).contains(&(key, held.command)));
    let action = found.map(|kb| kb.action);
    if action == Some(Action::NextComic) && held.shift && !held.command {
        return Some(Action::PreviousComic);
    }
    action
}

/// Pressed twice within one frame, these count twice.
fn turns_pages(action: Action) -> bool {
    matches!(action, Action::NextPage | Action::PrevPage | Action::ReadOn)
}

/// The actions asked for in this frame, in the order their keys were pressed.
pub fn poll_actions(ctx: &egui::Context, rtl_mode: bool) -> Vec<Action> {
    let has_widget_focus = ctx.memory(|m| m.focused().is_some());

    ctx.input(|i| {
        let mut actions = Vec::new();
        // As in a web browser, also with the side buttons of a mouse.
        if i.pointer.button_pressed(egui::PointerButton::Extra1) {
            actions.push(Action::JumpBack);
        }
        if i.pointer.button_pressed(egui::PointerButton::Extra2) {
            actions.push(Action::JumpOnwards);
        }
        for event in &i.events {
            // With the modifiers that were held then: a key and Ctrl may both be let go again
            // before the frame ends.
            if let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
                && let Some(action) = action_of(*key, *modifiers, rtl_mode, has_widget_focus)
                && (!actions.contains(&action) || (!repeat && turns_pages(action)))
            {
                actions.push(action);
            }
        }
        actions
    })
}

/// Returns the primary key label for a given action (e.g., "Ctrl+O", "F", "Esc") for toolbar buttons.
pub fn primary_label(action: Action) -> String {
    if action == Action::PreviousComic {
        return format!("Shift+{}", primary_label(Action::NextComic));
    }
    let Some(kb) = KEYBINDS.iter().find(|kb| kb.action == action) else {
        return String::new();
    };
    let first = keys_of(kb).first().copied();
    first.map_or_else(String::new, |(key, ctrl)| format_key(key, ctrl))
}

/// What a shortcut is about, for the window that lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Reading,
    View,
    Tools,
    Library,
    Windows,
}

impl Group {
    pub const ALL: [Self; 5] = [
        Self::Reading,
        Self::View,
        Self::Tools,
        Self::Library,
        Self::Windows,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Reading => "Reading",
            Self::View => "View",
            Self::Tools => "Tools",
            Self::Library => "Library",
            Self::Windows => "Windows",
        }
    }

    fn of(action: Action) -> Self {
        use Action as A;
        match action {
            A::NextPage | A::ReadOn | A::PrevPage | A::FirstPage | A::LastPage => Self::Reading,
            A::GoToPage | A::JumpBack | A::JumpOnwards | A::ToggleGuided => Self::Reading,
            A::ToggleTranslation | A::ToggleReadAloud | A::ToggleRtl => Self::Reading,
            A::ToggleXray | A::ToggleExtract | A::ToggleCard | A::ToggleClip => Self::Tools,
            A::Pin | A::TogglePinboard => Self::Tools,
            A::Open | A::ToggleLibrary | A::NextComic | A::PreviousComic => Self::Library,
            A::Incognito | A::ToggleDevices | A::ToggleReading => Self::Library,
            A::Find => Self::Windows,
            A::ToggleSettings | A::ToggleAbout | A::Quit | A::Escape => Self::Windows,
            _ => Self::View,
        }
    }
}

/// A line of the list of shortcuts.
pub struct Row {
    pub keys: String,
    pub about: &'static str,
    pub group: Group,
    /// What the keys do, if they are those of an action and can be others.
    pub action: Option<Action>,
}

/// All shortcuts, also those of the mouse.
pub fn rows(ctrl_pan: bool, click_zones: bool, menu_key: Option<&str>) -> Vec<Row> {
    let fixed = |keys: &str, about, group| Row {
        keys: keys.to_owned(),
        about,
        group,
        action: None,
    };
    let mut rows = vec![fixed(
        "Left / Right",
        "Previous or next page or panel",
        Group::Reading,
    )];
    for kb in KEYBINDS {
        let keys: Vec<String> = keys_of(kb)
            .into_iter()
            .map(|(key, ctrl)| format_key(key, ctrl))
            .collect();
        rows.push(Row {
            keys: keys.join(" / "),
            about: kb.description,
            group: Group::of(kb.action),
            action: Some(kb.action),
        });
    }
    rows.push(fixed(
        &primary_label(Action::PreviousComic),
        "Previous comic in the folder",
        Group::Library,
    ));
    rows.push(fixed(
        &format!("{ALT}+Left / {ALT}+Right"),
        "Back to the page you jumped from, and forth again",
        Group::Reading,
    ));
    if click_zones {
        let about = "Previous or next page";
        rows.push(fixed("Click Left / Right", about, Group::Reading));
    }
    let pan = if ctrl_pan {
        format!("{CTRL} + Mouse Drag")
    } else {
        "Mouse Drag".to_owned()
    };
    if let Some(key) = menu_key {
        let about = "Menu for the page, also where a right click goes back";
        rows.push(fixed(&format!("{key} + Right-click"), about, Group::Tools));
    }
    let zoom = format!("{CTRL} + Scroll");
    for (keys, about, group) in [
        (
            "PageDown / PageUp",
            "Next or previous page in any view",
            Group::Reading,
        ),
        (
            "Hold PageDown / PageUp",
            "Riffle through the pages",
            Group::Reading,
        ),
        (
            "Up / Down",
            "Scroll a large page or the strip",
            Group::Reading,
        ),
        (
            "Mouse Wheel",
            "Next or previous page, or scroll a large page",
            Group::Reading,
        ),
        (
            "Tab / Shift+Tab",
            "Bubble pop: next or previous balloon",
            Group::Reading,
        ),
        ("Right-click", "Menu for the page", Group::Tools),
        (&zoom, "Zoom in or out", Group::View),
        (
            "Middle Click",
            "Zoom in on that spot, and back out",
            Group::View,
        ),
        (&pan, "Move the page", Group::View),
    ] {
        rows.push(fixed(keys, about, group));
    }
    rows
}

fn format_key(key: egui::Key, ctrl: bool) -> String {
    let name = match key {
        egui::Key::Escape => "Esc",
        egui::Key::ArrowLeft => "Left",
        egui::Key::ArrowRight => "Right",
        egui::Key::Comma => ",",
        egui::Key::Plus => "+",
        egui::Key::Equals => "=",
        egui::Key::Minus => "-",
        egui::Key::Slash => "/",
        _ => key.name(),
    };
    if ctrl {
        format!("{CTRL}+{name}")
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pressed(key: egui::Key, modifiers: egui::Modifiers) -> Vec<Action> {
        let ctx = egui::Context::default();
        let event = egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let held = egui::Event::ModifiersChanged(modifiers);
        let input = egui::RawInput {
            events: vec![held, event],
            ..Default::default()
        };
        let mut actions = Vec::new();
        let mut output = ctx.run_ui(input, |ui| actions = poll_actions(ui.ctx(), false));
        // Nothing paints here, which egui checks in debug builds.
        output.textures_delta.clear();
        actions
    }

    #[test]
    fn shift_goes_back_to_the_previous_comic() {
        let shift = egui::Modifiers::SHIFT;
        assert!(pressed(egui::Key::N, shift) == [Action::PreviousComic]);
        assert!(pressed(egui::Key::N, egui::Modifiers::NONE) == [Action::NextComic]);
        assert!(pressed(egui::Key::N, egui::Modifiers::COMMAND) == [Action::Incognito]);
    }

    #[test]
    fn a_shortcut_counts_even_if_its_keys_are_let_go_at_once() {
        let ctx = egui::Context::default();
        let key = |pressed, modifiers| egui::Event::Key {
            key: egui::Key::D,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        let ctrl = egui::Modifiers::COMMAND;
        let input = egui::RawInput {
            events: vec![
                egui::Event::ModifiersChanged(ctrl),
                key(true, ctrl),
                key(false, ctrl),
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
            ],
            ..Default::default()
        };
        let mut actions = Vec::new();
        let mut output = ctx.run_ui(input, |ui| actions = poll_actions(ui.ctx(), false));
        output.textures_delta.clear();
        assert!(actions == [Action::ToggleDevices]);
    }

    #[test]
    fn an_own_key_changes_places_with_the_one_that_had_it() {
        // Not through the settings of all: other tests run beside this one.
        let mut own = Vec::new();
        let named = |own: &[OwnKey], action: Action| {
            let name = format!("{action:?}");
            own.iter()
                .find(|own| own.action == name)
                .map(|own| own.key.clone())
        };
        choose(&mut own, Action::ToggleHud, egui::Key::F9, false);
        assert_eq!(named(&own, Action::ToggleHud).as_deref(), Some("F9"));
        assert_eq!(primary_label(Action::ToggleHud), "F9");
        choose(&mut own, Action::ToggleHud, egui::Key::H, false);
        assert!(own.is_empty());
        let had = choose(&mut own, Action::ToggleHud, egui::Key::F1, false);
        assert_eq!(had, Some(Action::ToggleAbout));
        let (_, keys) = name_and_keys(Action::ToggleAbout).unwrap();
        assert_eq!(keys, "H");
        assert_eq!(named(&own, Action::ToggleAbout).as_deref(), Some("H"));
        set_own(&[]);
        assert_eq!(primary_label(Action::ToggleHud), "H");
        assert!(!may_be_chosen(egui::Key::ArrowLeft, false));
        assert!(!may_be_chosen(egui::Key::C, true) && may_be_chosen(egui::Key::C, false));
    }

    #[test]
    fn no_key_is_usual_for_two_actions() {
        let mut all: Vec<(egui::Key, bool)> = Vec::new();
        for kb in KEYBINDS {
            for key in kb.keys {
                assert!(!all.contains(&(*key, kb.ctrl)), "{key:?}");
                all.push((*key, kb.ctrl));
            }
        }
    }

    #[test]
    fn alt_is_for_the_window() {
        use egui::{Key, Modifiers};
        assert!(pressed(Key::Space, Modifiers::NONE) == [Action::ReadOn]);
        assert!(pressed(Key::Space, Modifiers::ALT).is_empty());
        assert!(pressed(Key::O, Modifiers::COMMAND) == [Action::Open]);
        assert!(pressed(Key::O, Modifiers::COMMAND | Modifiers::ALT).is_empty());
        assert!(pressed(Key::ArrowLeft, Modifiers::ALT) == [Action::JumpBack]);
        assert!(pressed(Key::ArrowLeft, Modifiers::NONE) == [Action::PrevPage]);
        assert!(pressed(Key::ArrowLeft, Modifiers::SHIFT).is_empty());
    }
}
