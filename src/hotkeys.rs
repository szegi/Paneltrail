// Based on a file of Komaz (https://github.com/foxdie987/komaz), changed for Paneltrail.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Open,
    NextPage,
    PrevPage,
    FirstPage,
    LastPage,
    ToggleSpread,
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
    TurnPage,
    JumpBack,
    JumpOnwards,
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
        action: Action::NextPage,
        keys: &[egui::Key::Space],
        ctrl: false,
        description: "Next page",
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
        description: "Toggle 1-Page / 2-Page spread",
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
        description: "Extract objects: click to cut out, Shift+click to add, right-click to remove",
    },
    Keybind {
        action: Action::ToggleCard,
        keys: &[egui::Key::K],
        ctrl: false,
        description: "Make a card: click a balloon or panel, or drag over an area, for a 16:9 or 9:16 picture",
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
        description: "Pin the current panel or view to the pinboard",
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
        action: Action::TurnPage,
        keys: &[egui::Key::R],
        ctrl: false,
        description: "Turn the page by 90° until Paneltrail is closed; the file stays as it is",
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

/// Polls all triggered actions for the current frame, including RTL-aware arrow keys.
pub fn poll_actions(ctx: &egui::Context, rtl_mode: bool) -> Vec<Action> {
    let has_widget_focus = ctx.memory(|m| m.focused().is_some());

    ctx.input(|i| {
        let mut actions = Vec::new();

        // As in a web browser, also with the side buttons of a mouse.
        let alt = i.modifiers.alt && !i.modifiers.command;
        let side = |button| i.pointer.button_pressed(button);
        if (alt && i.key_pressed(egui::Key::ArrowLeft)) || side(egui::PointerButton::Extra1) {
            actions.push(Action::JumpBack);
        }
        if (alt && i.key_pressed(egui::Key::ArrowRight)) || side(egui::PointerButton::Extra2) {
            actions.push(Action::JumpOnwards);
        }
        // Arrow keys flip direction in Manga RTL mode. With Shift they riffle (app/riffle.rs).
        // A focused slider or field keeps them, as in Komaz 0.3.3.
        if !i.modifiers.command && !i.modifiers.alt && !i.modifiers.shift && !has_widget_focus {
            if i.key_pressed(egui::Key::ArrowRight) {
                actions.push(if rtl_mode {
                    Action::PrevPage
                } else {
                    Action::NextPage
                });
            }
            if i.key_pressed(egui::Key::ArrowLeft) {
                actions.push(if rtl_mode {
                    Action::NextPage
                } else {
                    Action::PrevPage
                });
            }
        }

        // Alt+Space and the like are for the window, not shortcuts of ours (Komaz 0.3.3).
        if i.modifiers.alt {
            return actions;
        }

        for kb in KEYBINDS {
            let pressed = kb.keys.iter().any(|&k| {
                if has_widget_focus
                    && matches!(
                        k,
                        egui::Key::Space | egui::Key::Backspace | egui::Key::Home | egui::Key::End
                    )
                {
                    return false;
                }
                i.key_pressed(k)
            });

            if i.modifiers.command == kb.ctrl && pressed && !actions.contains(&kb.action) {
                actions.push(kb.action);
            }
        }
        actions
    })
}

/// Returns the primary key label for a given action (e.g., "Ctrl+O", "F", "Esc") for toolbar buttons.
pub fn primary_label(action: Action) -> String {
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
    rows.push((pan_key, "Pan"));
    rows
}

fn format_key(key: egui::Key, ctrl: bool) -> String {
    let name = match key {
        egui::Key::Escape => "Esc",
        egui::Key::ArrowLeft => "Left",
        egui::Key::ArrowRight => "Right",
        egui::Key::Comma => ",",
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
    fn alt_is_for_the_window() {
        use egui::{Key, Modifiers};
        assert!(pressed(Key::Space, Modifiers::NONE) == [Action::NextPage]);
        assert!(pressed(Key::Space, Modifiers::ALT).is_empty());
        assert!(pressed(Key::O, Modifiers::COMMAND) == [Action::Open]);
        assert!(pressed(Key::O, Modifiers::COMMAND | Modifiers::ALT).is_empty());
        assert!(pressed(Key::ArrowLeft, Modifiers::ALT) == [Action::JumpBack]);
    }
}
