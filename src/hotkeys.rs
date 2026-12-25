// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

#[derive(Clone, Copy, PartialEq, Eq)]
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
        description: "Next page, or further down a page higher than the window",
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
        description: "One page, two pages side by side, or all pages in one strip to scroll",
    },
    Keybind {
        action: Action::MovePairs,
        keys: &[egui::Key::Y],
        ctrl: false,
        description: "Two pages: move the pairs by one page, where the wrong pages lie side by side",
    },
    Keybind {
        action: Action::ToggleFit,
        keys: &[egui::Key::Q],
        ctrl: false,
        description: "Fit pages to the width of the window, or whole into it",
    },
    Keybind {
        action: Action::ZoomIn,
        keys: &[egui::Key::Plus, egui::Key::Equals],
        ctrl: false,
        description: "Zoom in on the page",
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
        description: "Toggle Manga Right-to-Left (RTL)",
    },
    Keybind {
        action: Action::ToggleGuided,
        keys: &[egui::Key::G],
        ctrl: false,
        description: "Toggle guided view (panel by panel)",
    },
    Keybind {
        action: Action::TogglePanelMap,
        keys: &[egui::Key::P],
        ctrl: false,
        description: "Show / Hide panel map",
    },
    Keybind {
        action: Action::ToggleTranslation,
        keys: &[egui::Key::T],
        ctrl: false,
        description: "Show / Hide page translation",
    },
    Keybind {
        action: Action::ToggleXray,
        keys: &[egui::Key::X],
        ctrl: false,
        description: "X-ray view: click anything to learn what it is",
    },
    Keybind {
        action: Action::ToggleExtract,
        keys: &[egui::Key::E],
        ctrl: false,
        description: "Extract objects: click to cut out, Shift+click to add, right-click to remove, \
                      Ctrl+Z to undo",
    },
    Keybind {
        action: Action::ToggleCard,
        keys: &[egui::Key::K],
        ctrl: false,
        description: "Make a card: click a balloon or panel, or drag over an area, for a 16:9, 1:1 or 9:16 picture",
    },
    Keybind {
        action: Action::ToggleClip,
        keys: &[egui::Key::A],
        ctrl: false,
        description: "Collect panels: click them on several pages and save them as pictures, a GIF or a video",
    },
    Keybind {
        action: Action::NextColorFilter,
        keys: &[egui::Key::C],
        ctrl: false,
        description: "Next color filter (color blindness, high contrast, low saturation)",
    },
    Keybind {
        action: Action::ToggleCover,
        keys: &[egui::Key::V],
        ctrl: false,
        description: "Spoiler cover: hide panels until you step forward to them",
    },
    Keybind {
        action: Action::ToggleBubblePop,
        keys: &[egui::Key::U],
        ctrl: false,
        description: "Bubble pop: enlarge the speech balloon under the pointer",
    },
    Keybind {
        action: Action::ToggleReadAloud,
        keys: &[egui::Key::W],
        ctrl: false,
        description: "Read aloud: Ctrl+click a balloon to hear its text",
    },
    Keybind {
        action: Action::ToggleDepth,
        keys: &[egui::Key::Z],
        ctrl: false,
        description: "Depth effect: pictures get 3D layers that follow the mouse",
    },
    Keybind {
        action: Action::ToggleOverview,
        keys: &[egui::Key::B],
        ctrl: false,
        description: "Bird's-eye view of all pages",
    },
    Keybind {
        action: Action::Pin,
        keys: &[egui::Key::I],
        ctrl: false,
        description: "Pin the current panel or view to the pinboard; with Shift, the panel under the \
                      pointer",
    },
    Keybind {
        action: Action::TogglePinboard,
        keys: &[egui::Key::J],
        ctrl: false,
        description: "Pinboard: pictures of what you pinned, to jump back to",
    },
    Keybind {
        action: Action::ToggleLibrary,
        keys: &[egui::Key::L],
        ctrl: false,
        description: "Library: covers of all comics in a folder, with a filter",
    },
    Keybind {
        action: Action::NextComic,
        keys: &[egui::Key::N],
        ctrl: false,
        description: "Open the next comic in the folder",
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
        description: "Rotate the page by 90° until Paneltrail is closed; the file stays as it is",
    },
    Keybind {
        action: Action::ToggleReading,
        keys: &[egui::Key::S],
        ctrl: false,
        description: "Reading stats: time left, bedtime and calendar",
    },
    Keybind {
        action: Action::ToggleDevices,
        keys: &[egui::Key::D],
        ctrl: true,
        description: "Read on a TV, tablet, phone or e-reader at home",
    },
    Keybind {
        action: Action::Incognito,
        keys: &[egui::Key::N],
        ctrl: true,
        description: "Incognito: keep what you read out of the history, the library and the stats",
    },
    Keybind {
        action: Action::ToggleHud,
        keys: &[egui::Key::H],
        ctrl: false,
        description: "Show / Hide HUD",
    },
    Keybind {
        action: Action::ToggleFullscreen,
        keys: &[egui::Key::F, egui::Key::F11],
        ctrl: false,
        description: "Toggle Fullscreen",
    },
    Keybind {
        action: Action::Escape,
        keys: &[egui::Key::Escape],
        ctrl: false,
        description: "Close dialog / Exit fullscreen / Reset view",
    },
    Keybind {
        action: Action::Open,
        keys: &[egui::Key::O],
        ctrl: true,
        description: "Open comic archive",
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
        description: "Toggle Settings",
    },
    Keybind {
        action: Action::ToggleAbout,
        keys: &[egui::Key::F1],
        ctrl: false,
        description: "Toggle About",
    },
];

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
    if key == Key::N && held.shift && !held.command {
        return Some(Action::PreviousComic);
    }
    let mut keybinds = KEYBINDS.iter();
    let found = keybinds.find(|kb| kb.ctrl == held.command && kb.keys.contains(&key));
    found.map(|kb| kb.action)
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
        return "Shift+N".into();
    }
    let Some(kb) = KEYBINDS.iter().find(|kb| kb.action == action) else {
        return String::new();
    };
    let Some(&first) = kb.keys.first() else {
        return String::new();
    };
    format_key(first, kb.ctrl)
}

/// Builds the complete hotkey reference list for the About dialog.
pub fn about_rows(ctrl_pan: bool, click_zones: bool) -> Vec<(String, &'static str)> {
    let mut rows = vec![(
        "Left / Right".to_string(),
        "Previous / Next page, or panel in guided view or with the spoiler cover (flips in RTL)",
    )];

    for kb in KEYBINDS {
        let keys = kb
            .keys
            .iter()
            .map(|&k| format_key(k, kb.ctrl))
            .collect::<Vec<_>>()
            .join(" / ");
        rows.push((keys, kb.description));
    }

    rows.push((
        primary_label(Action::PreviousComic),
        "Open the previous comic in the folder",
    ));
    rows.push((
        format!("{ALT}+Left / {ALT}+Right"),
        "Back to the page you jumped from, and forth again",
    ));
    if click_zones {
        rows.push((
            "Click Left / Right".to_string(),
            "Previous / Next page (flips in RTL)",
        ));
    }
    rows.push((
        "Hold PageDown / PageUp, or Shift+Right / Shift+Left".to_string(),
        "Riffle through the pages; they stop for a moment at chapters, pins and spreads",
    ));
    rows.push((
        "PageDown / PageUp".to_string(),
        "Next / Previous page, in any view; a window further in the scroll view",
    ));
    rows.push((
        "Up / Down".to_string(),
        "Scroll a page that is larger than the window, or the strip of the scroll view",
    ));
    rows.push((
        "Right-click".to_string(),
        "Menu for the page: pin, card, save as a picture, turn",
    ));
    rows.push((
        "Scroll".to_string(),
        "Next / Previous page, or panel in guided view (scrolls a zoomed-in page first)",
    ));
    rows.push((format!("{CTRL} + Scroll"), "Zoom in / out"));
    rows.push((
        "Middle Click".to_string(),
        "Zoom in on that spot, and back out",
    ));
    rows.push((
        "Tab / Shift+Tab".to_string(),
        "With bubble pop: next / previous speech balloon",
    ));
    let pan_key = if ctrl_pan {
        format!("{CTRL} + Mouse Drag")
    } else {
        "Mouse Drag".to_string()
    };
    rows.push((
        pan_key,
        "Move the page; one larger than the window also with a plain drag",
    ));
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
