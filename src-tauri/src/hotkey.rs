//! ホットキーの文字列 (`ctrl+alt+space`) を作る・読む・表示用にする。

use serde::{Deserialize, Serialize};
use tauri_plugin_global_shortcut::{Modifiers, Shortcut};

/// 設定ウインドウで選ぶ組み合わせ。`key` はキーの名前 (`space` / `a` / `1` / `f5` / `arrowup` など)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Combination {
    pub key: String,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub cmd: bool,
}

// 修飾キーの表記は OS のキーボードの刻印に合わせる
#[cfg(target_os = "macos")]
pub const ALT_LABEL: &str = "Option";
#[cfg(not(target_os = "macos"))]
pub const ALT_LABEL: &str = "Alt";
#[cfg(target_os = "macos")]
pub const SUPER_LABEL: &str = "Cmd";
#[cfg(not(target_os = "macos"))]
pub const SUPER_LABEL: &str = "Win";

/// 選んだ組み合わせを、設定ファイルに書く文字列にする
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

/// 登録するホットキーを、設定ウインドウで選ぶ形にする。`to_text` の逆
pub fn combination(shortcut: &Shortcut) -> Combination {
    Combination {
        key: key_name(&shortcut.key.to_string()).to_lowercase(),
        ctrl: shortcut.mods.contains(Modifiers::CONTROL),
        alt: shortcut.mods.contains(Modifiers::ALT),
        shift: shortcut.mods.contains(Modifiers::SHIFT),
        cmd: shortcut.mods.contains(Modifiers::SUPER),
    }
}

/// ホットキーを読む。普通の文字入力で発火する組み合わせは断る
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

/// 画面に出す表記 (`Ctrl+Option+Space`)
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

/// `KeyA` → `A`、`Digit1` → `1`。それ以外 (`Space` / `F5` / `ArrowUp`) はそのまま
fn key_name(code: &str) -> &str {
    ["Key", "Digit"]
        .iter()
        .find_map(|prefix| code.strip_prefix(prefix))
        .filter(|rest| rest.len() == 1)
        .unwrap_or(code)
}

/// `KeyboardEvent.code` のうち、記号を入力するキー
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

/// 文字・数字・記号を入力するキーか。テンキーは Enter 以外が数字か記号
fn types_a_character(key: &str) -> bool {
    key_name(key).len() == 1
        || PUNCTUATION_KEYS.contains(&key)
        || (key.starts_with("Numpad") && key != "NumpadEnter")
}

/// 普通の文字入力で押す組み合わせでないか。
/// - Ctrl か Cmd があればよい
/// - Option だけ (Shift 付きも含む) の時、文字・数字・記号のキーは断る。macOS では `Option+N` などが文字の入力になる。
///   `Option+Space` も文字 (改行しない空白) を入力するが、ランチャーのホットキーとして広く使われているので通す
/// - 修飾キーが無いか Shift だけ (`shift+a` = 大文字の A) の時は、F キーだけを通す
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

/// ライブラリのエラー文から、ライブラリへの報告の依頼 (ユーザーには関係ない) を落とす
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
        // Arrange: 設定ウインドウの選択肢に使うキーの名前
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
        // Act / Assert: macOS では Option + 文字キーが文字の入力になる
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
