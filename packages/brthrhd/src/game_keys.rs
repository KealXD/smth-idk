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

#[cfg(test)]
mod tests {
    use super::*;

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
