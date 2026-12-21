//! Makes, reads and formats for display the hotkey strings (`ctrl+alt+space`).

use serde::{Deserialize, Serialize};
use tauri_plugin_global_shortcut::{Modifiers, Shortcut};

/// The combination chosen in the settings window. `key` is the key's name (`space` / `a` / `1` /
/// `f5` / `arrowup` and so on)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Combination {
    pub key: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

// The modifier key names follow the legends on the OS's keyboards
#[cfg(target_os = "macos")]
pub const ALT_LABEL: &str = "Option";
#[cfg(not(target_os = "macos"))]
pub const ALT_LABEL: &str = "Alt";
#[cfg(target_os = "macos")]
pub const SUPER_LABEL: &str = "Cmd";
#[cfg(not(target_os = "macos"))]
pub const SUPER_LABEL: &str = "Win";

/// Turns the chosen combination into the string written in the settings file
pub fn to_text(combination: &Combination) -> String {
    let mut tokens: Vec<String> = [
        (combination.ctrl, "ctrl"),
        (combination.alt, "alt"),
        (combination.shift, "shift"),
        (combination.cmd, "cmd"),
    ]
    .iter()
    .filter(|(selected, _)| *selected)
    .map(|(_, name)| name.to_string())
    .collect();
    tokens.push(combination.key.to_lowercase());
    tokens.join("+")
}

/// Turns the hotkey to register into the form chosen in the settings window. The inverse of
/// `to_text`
pub fn combination(shortcut: &Shortcut) -> Combination {
    Combination {
        key: key_name(&shortcut.key.to_string()).to_lowercase(),
        ctrl: shortcut.mods.contains(Modifiers::CONTROL),
        alt: shortcut.mods.contains(Modifiers::ALT),
        shift: shortcut.mods.contains(Modifiers::SHIFT),
        cmd: shortcut.mods.contains(Modifiers::SUPER),
    }
}

/// Reads a hotkey. Combinations that fire during ordinary text input are refused
pub fn parse(hotkey: &str) -> Result<Shortcut, String> {
    let shortcut = hotkey
        .parse::<Shortcut>()
        .map_err(|error| reason(&error.to_string()))?;
    if !fires_only_on_purpose(&shortcut) {
        return Err(format!(
            "A hotkey needs Ctrl or {SUPER_LABEL} ({ALT_LABEL} is enough for keys that type no character, such as Space). Otherwise it would fire while typing in other applications."
        ));
    }
    Ok(shortcut)
}

/// The notation shown on screen (`Ctrl+Option+Space`)
pub fn label(shortcut: &Shortcut) -> String {
    let mut tokens: Vec<String> = [
        (Modifiers::CONTROL, "Ctrl"),
        (Modifiers::ALT, ALT_LABEL),
        (Modifiers::SHIFT, "Shift"),
        (Modifiers::SUPER, SUPER_LABEL),
    ]
    .iter()
    .filter(|(modifier, _)| shortcut.mods.contains(*modifier))
    .map(|(_, name)| name.to_string())
    .collect();
    tokens.push(key_name(&shortcut.key.to_string()).to_string());
    tokens.join("+")
}

/// `KeyA` → `A`, `Digit1` → `1`. Anything else (`Space` / `F5` / `ArrowUp`) is left as is
fn key_name(code: &str) -> &str {
    ["Key", "Digit"]
        .iter()
        .find_map(|prefix| code.strip_prefix(prefix))
        .filter(|rest| rest.len() == 1)
        .unwrap_or(code)
}

/// The `KeyboardEvent.code` values of the keys that input symbols
const PUNCTUATION_KEYS: [&str; 14] = [
    "Backquote",
    "Minus",
    "Equal",
    "BracketLeft",
    "BracketRight",
    "Backslash",
    "Semicolon",
    "Quote",
    "Comma",
    "Period",
    "Slash",
    "IntlBackslash",
    "IntlRo",
    "IntlYen",
];

/// Whether the key inputs a letter, digit or symbol. On the numeric keypad every key but Enter is a
/// digit or a symbol
fn types_a_character(key: &str) -> bool {
    key_name(key).len() == 1
        || PUNCTUATION_KEYS.contains(&key)
        || (key.starts_with("Numpad") && key != "NumpadEnter")
}

/// Whether the combination is not one pressed for ordinary text input.
/// - Ctrl or Cmd is enough
/// - With Option only (including with Shift), letter, digit and symbol keys are refused. On macOS
///   `Option+N` and the like input characters.
///   `Option+Space` also inputs a character (a non-breaking space), but it is let through because
///   it is widely used as a launcher hotkey
/// - With no modifier or Shift only (`shift+a` = capital A), only F keys are let through
fn fires_only_on_purpose(shortcut: &Shortcut) -> bool {
    if shortcut
        .mods
        .intersects(Modifiers::CONTROL | Modifiers::SUPER)
    {
        return true;
    }
    let key = shortcut.key.to_string();
    if shortcut.mods.contains(Modifiers::ALT) {
        return !types_a_character(&key);
    }
    key.strip_prefix('F')
        .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
}

/// Drops, from the library's error text, the request to report to the library (irrelevant to the
/// user)
fn reason(error: &str) -> String {
    match error.split_once(", if you feel like it should be") {
        Some((head, _)) => head.to_string(),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::DEFAULT_HOTKEY;
    use tauri_plugin_global_shortcut::Code;

    fn chosen(key: &str, ctrl: bool, alt: bool, shift: bool, cmd: bool) -> Combination {
        Combination {
            key: key.to_string(),
            ctrl,
            alt,
            shift,
            cmd,
        }
    }

    #[test]
    fn a_combination_becomes_lowercase_tokens_in_a_fixed_modifier_order() {
        // Arrange
        let space = chosen("space", true, true, false, false);
        let letter = chosen("a", true, true, true, true);
        let digit = chosen("1", false, false, false, true);
        let arrow = chosen("ArrowUp", false, true, false, false);

        // Act / Assert
        assert_eq!(to_text(&space), "ctrl+alt+space");
        assert_eq!(to_text(&letter), "ctrl+alt+shift+cmd+a");
        assert_eq!(to_text(&digit), "cmd+1");
        assert_eq!(to_text(&arrow), "alt+arrowup");
    }

    #[test]
    fn the_text_made_from_a_combination_reads_back_as_that_key() {
        // Arrange
        let cases = [
            (
                chosen("space", true, true, false, false),
                Modifiers::CONTROL | Modifiers::ALT,
                Code::Space,
            ),
            (
                chosen("a", false, false, true, true),
                Modifiers::SHIFT | Modifiers::SUPER,
                Code::KeyA,
            ),
            (
                chosen("1", true, false, false, false),
                Modifiers::CONTROL,
                Code::Digit1,
            ),
            (
                chosen("arrowup", false, true, false, false),
                Modifiers::ALT,
                Code::ArrowUp,
            ),
            (
                chosen("space", false, true, false, false),
                Modifiers::ALT,
                Code::Space,
            ),
            (
                chosen("f5", false, false, false, false),
                Modifiers::empty(),
                Code::F5,
            ),
            (
                chosen("backquote", true, false, false, false),
                Modifiers::CONTROL,
                Code::Backquote,
            ),
        ];

        for (combination, mods, code) in cases {
            // Act
            let shortcut = parse(&to_text(&combination)).unwrap();

            // Assert
            assert_eq!(
                shortcut,
                Shortcut::new(Some(mods), code),
                "{:?}",
                combination
            );
        }
    }

    #[test]
    fn a_hotkey_turns_back_into_the_combination_it_was_made_from() {
        // Arrange: the key names used for the choices in the settings window
        let keys = [
            "space",
            "enter",
            "tab",
            "escape",
            "arrowup",
            "arrowdown",
            "arrowleft",
            "arrowright",
            "a",
            "z",
            "0",
            "9",
            "f1",
            "f12",
            "minus",
            "equal",
            "bracketleft",
            "bracketright",
            "backslash",
            "semicolon",
            "quote",
            "comma",
            "period",
            "slash",
            "backquote",
        ];

        for key in keys {
            let original = chosen(key, true, false, true, true);

            // Act
            let restored = combination(&parse(&to_text(&original)).unwrap());

            // Assert
            assert_eq!(restored, original);
        }
    }

    #[test]
    fn the_default_hotkey_is_control_option_space() {
        // Act
        let shortcut = parse(DEFAULT_HOTKEY).unwrap();

        // Assert
        assert_eq!(
            shortcut,
            Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space)
        );
        assert_eq!(label(&shortcut), format!("Ctrl+{ALT_LABEL}+Space"));
    }

    #[test]
    fn a_key_that_ordinary_typing_presses_is_refused() {
        // Act / Assert
        assert!(parse("space").is_err());
        assert!(parse("a").is_err());
        assert!(parse("shift+a").is_err());
        assert!(parse("shift+space").is_err());
    }

    #[test]
    fn option_alone_is_refused_for_keys_that_type_a_character() {
        // Act / Assert: on macOS Option + a letter key inputs a character
        assert!(parse("alt+n").is_err());
        assert!(parse("alt+shift+n").is_err());
        assert!(parse("alt+1").is_err());
        assert!(parse("alt+comma").is_err());
        assert!(parse("alt+backquote").is_err());
        assert!(parse("alt+numpad1").is_err());
        assert!(parse("alt+numpadadd").is_err());
    }

    #[test]
    fn option_alone_is_enough_for_keys_that_type_no_character() {
        // Act / Assert
        assert!(parse("alt+space").is_ok());
        assert!(parse("alt+shift+space").is_ok());
        assert!(parse("alt+arrowup").is_ok());
        assert!(parse("alt+enter").is_ok());
        assert!(parse("alt+numpadenter").is_ok());
        assert!(parse("alt+f5").is_ok());
    }

    #[test]
    fn control_or_command_allows_any_key() {
        // Act / Assert
        assert!(parse("ctrl+n").is_ok());
        assert!(parse("cmd+comma").is_ok());
        assert!(parse("ctrl+alt+n").is_ok());
        assert!(parse("alt+cmd+1").is_ok());
    }

    #[test]
    fn a_function_key_needs_no_modifier() {
        // Act / Assert
        assert!(parse("f5").is_ok());
        assert!(parse("shift+f12").is_ok());
    }

    #[test]
    fn an_unknown_key_is_refused_without_the_request_to_report_it() {
        // Act
        let error = parse("ctrl+alt+nosuchkey").unwrap_err();

        // Assert
        assert!(error.to_lowercase().contains("nosuchkey"), "{}", error);
        assert!(!error.contains("report"), "{}", error);
    }

    #[test]
    fn modifiers_without_a_key_are_refused() {
        // Act / Assert
        assert!(parse(&to_text(&chosen("", true, true, false, false))).is_err());
        assert!(parse("ctrl+alt").is_err());
    }

    #[test]
    fn the_label_spells_modifiers_as_on_a_mac_keyboard_and_drops_the_key_prefix() {
        // Act / Assert
        assert_eq!(
            label(&parse("cmd+shift+a").unwrap()),
            format!("Shift+{SUPER_LABEL}+A")
        );
        assert_eq!(
            label(&parse("ctrl+alt+shift+cmd+1").unwrap()),
            format!("Ctrl+{ALT_LABEL}+Shift+{SUPER_LABEL}+1")
        );
        assert_eq!(
            label(&parse("alt+arrowup").unwrap()),
            format!("{ALT_LABEL}+ArrowUp")
        );
        assert_eq!(label(&parse("f5").unwrap()), "F5");
    }
}
