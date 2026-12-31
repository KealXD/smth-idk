//! Keys by the names Minecraft has for them, like "key.keyboard.left.alt" and "key.mouse.4"

#[must_use]
pub fn is_valid(name: &str) -> bool {
    ["key.keyboard.", "key.mouse."]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .is_some_and(|key| {
            (1..=40).contains(&key.len())
                && key.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.'))
        })
}

/// What's written on it
#[must_use]
pub fn label(name: &str) -> String {
    if let Some(button) = name.strip_prefix("key.mouse.") {
        return match button {
            "right" => "Right button".into(),
            "middle" => "Middle button".into(),
            "left" => "Left button".into(),
            other => format!("Mouse {other}"),
        };
    }
    let key = name.strip_prefix("key.keyboard.").unwrap_or(name);
    let sign = match key {
        "apostrophe" => "'",
        "comma" => ",",
        "minus" => "-",
        "period" => ".",
        "slash" => "/",
        "semicolon" => ";",
        "equal" => "=",
        "left.bracket" => "[",
        "backslash" => "\\",
        "right.bracket" => "]",
        "grave.accent" => "`",
        "application" => "Menu",
        "world.2" => "<",
        _ => "",
    };
    if !sign.is_empty() {
        return sign.into();
    }
    // "left.alt" -> "Left Alt"
    key.split('.')
        .filter(|word| !word.is_empty())
        .map(|word| word[..1].to_uppercase() + &word[1..])
        .collect::<Vec<_>>()
        .join(" ")
}

/// The name for a key on a keyboard, by what web browsers call it: "KeyH", "ShiftRight", "Numpad7"
#[must_use]
pub fn from_code(code: &str) -> Option<String> {
    let one = |text: &str, ok: fn(&u8) -> bool| text.len() == 1 && text.as_bytes().iter().all(ok);
    let name = if let Some(letter) = code.strip_prefix("Key").filter(|key| one(key, u8::is_ascii_uppercase)) {
        letter.to_ascii_lowercase()
    } else if let Some(digit) = code.strip_prefix("Digit").filter(|key| one(key, u8::is_ascii_digit)) {
        digit.to_owned()
    } else if let Some(digit) = code.strip_prefix("Numpad").filter(|key| one(key, u8::is_ascii_digit)) {
        format!("keypad.{digit}")
    } else if let Some(n) = code.strip_prefix('F').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=25).contains(n)) {
        format!("f{n}")
    } else {
        let name = match code {
            "Space" => "space",
            "Quote" => "apostrophe",
            "Comma" => "comma",
            "Minus" => "minus",
            "Period" => "period",
            "Slash" => "slash",
            "Semicolon" => "semicolon",
            "Equal" => "equal",
            "BracketLeft" => "left.bracket",
            "Backslash" => "backslash",
            "BracketRight" => "right.bracket",
            "Backquote" => "grave.accent",
            "IntlBackslash" => "world.2",
            "Enter" => "enter",
            "Tab" => "tab",
            "Backspace" => "backspace",
            "Insert" => "insert",
            "Delete" => "delete",
            "ArrowRight" => "right",
            "ArrowLeft" => "left",
            "ArrowDown" => "down",
            "ArrowUp" => "up",
            "PageUp" => "page.up",
            "PageDown" => "page.down",
            "Home" => "home",
            "End" => "end",
            "CapsLock" => "caps.lock",
            "ScrollLock" => "scroll.lock",
            "NumLock" => "num.lock",
            "PrintScreen" => "print.screen",
            "Pause" => "pause",
            "ContextMenu" => "application",
            "ShiftLeft" => "left.shift",
            "ShiftRight" => "right.shift",
            "ControlLeft" => "left.control",
            "ControlRight" => "right.control",
            "AltLeft" => "left.alt",
            "AltRight" => "right.alt",
            "MetaLeft" => "left.win",
            "MetaRight" => "right.win",
            "NumpadDecimal" | "NumpadComma" => "keypad.period",
            "NumpadDivide" => "keypad.divide",
            "NumpadMultiply" => "keypad.multiply",
            "NumpadSubtract" => "keypad.subtract",
            "NumpadAdd" => "keypad.add",
            "NumpadEnter" => "keypad.enter",
            "NumpadEqual" => "keypad.equal",
            _ => return None,
        };
        name.to_owned()
    };
    Some(format!("key.keyboard.{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        for (code, name) in [
            ("KeyH", "h"),
            ("Digit7", "7"),
            ("Numpad7", "keypad.7"),
            ("F12", "f12"),
            ("ShiftRight", "right.shift"),
            ("ArrowUp", "up"),
        ] {
            let found = from_code(code).unwrap();
            assert_eq!(found, format!("key.keyboard.{name}"));
            assert!(is_valid(&found));
        }
        for code in ["", "Key", "KeyHH", "F0", "F99", "Fn", "Unidentified", "AudioVolumeUp"] {
            assert_eq!(from_code(code), None, "{code}");
        }
    }

    #[test]
    fn names() {
        for name in ["key.keyboard.h", "key.keyboard.left.alt", "key.mouse.4", "key.keyboard.keypad.7"] {
            assert!(is_valid(name), "{name}");
        }
        for name in ["", "h", "key.keyboard.", "key.keyboard.H", "key.keyboard.a b", "key.mouse.\n", "key.pad.a"] {
            assert!(!is_valid(name), "{name}");
        }
        assert_eq!(label("key.keyboard.left.alt"), "Left Alt");
        assert_eq!(label("key.keyboard.grave.accent"), "`");
        assert_eq!(label("key.keyboard.keypad.7"), "Keypad 7");
        assert_eq!(label("key.mouse.5"), "Mouse 5");
    }
}
