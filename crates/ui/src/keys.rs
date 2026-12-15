//! Conversion between KDE shortcut notation ("Meta+V") and Qt key codes.

pub const SHIFT: i64 = 0x0200_0000;
pub const CTRL: i64 = 0x0400_0000;
pub const ALT: i64 = 0x0800_0000;
pub const META: i64 = 0x1000_0000;
const MOD_MASK: i64 = SHIFT | CTRL | ALT | META | 0x2000_0000;

const NAMED: &[(&str, i64)] = &[
    ("Space", 0x20),
    ("Esc", 0x0100_0000),
    ("Tab", 0x0100_0001),
    ("Backspace", 0x0100_0003),
    ("Return", 0x0100_0004),
    ("Enter", 0x0100_0005),
    ("Ins", 0x0100_0006),
    ("Del", 0x0100_0007),
    ("Pause", 0x0100_0008),
    ("Print", 0x0100_0009),
    ("Home", 0x0100_0010),
    ("End", 0x0100_0011),
    ("Left", 0x0100_0012),
    ("Up", 0x0100_0013),
    ("Right", 0x0100_0014),
    ("Down", 0x0100_0015),
    ("PgUp", 0x0100_0016),
    ("PgDown", 0x0100_0017),
];

const ALIASES: &[(&str, &str)] = &[
    ("escape", "Esc"),
    ("insert", "Ins"),
    ("delete", "Del"),
    ("pageup", "PgUp"),
    ("pagedown", "PgDown"),
    ("enter", "Return"),
];

/// Parse "Meta+Shift+V" into a Qt key code. Requires a modifier unless the key is F1-F35.
pub fn parse(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    // Split on '+' but allow "+" itself as the final key ("Ctrl++").
    let (mods_part, key_part) = match s.strip_suffix("++") {
        Some(rest) => (rest, "+"),
        None => match s.rfind('+') {
            Some(p) => (&s[..p], &s[p + 1..]),
            None => ("", s),
        },
    };
    let mut code = 0i64;
    if !mods_part.is_empty() {
        for m in mods_part.split('+') {
            code |= match m.trim().to_ascii_lowercase().as_str() {
                "meta" | "super" | "win" => META,
                "ctrl" | "control" => CTRL,
                "alt" => ALT,
                "shift" => SHIFT,
                _ => return None,
            };
        }
    }
    let key = key_code(key_part.trim())?;
    let is_fkey = (0x0100_0030..=0x0100_0052).contains(&key);
    if code == 0 && !is_fkey {
        return None;
    }
    Some(code | key)
}

fn key_code(k: &str) -> Option<i64> {
    let mut chars = k.chars();
    if let (Some(c), None) = (chars.next(), chars.clone().next()) {
        if c.is_ascii_alphabetic() {
            return Some(c.to_ascii_uppercase() as i64);
        }
        if c.is_ascii_graphic() {
            return Some(c as i64);
        }
        return None;
    }
    let lower = k.to_ascii_lowercase();
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<i64>().ok()) {
        return (1..=35).contains(&n).then_some(0x0100_0030 + n - 1);
    }
    let name = ALIASES.iter().find(|(a, _)| *a == lower).map(|(_, n)| *n).unwrap_or(k);
    NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, c)| *c)
}

/// Format a Qt key code as KDE notation.
pub fn format(code: i64) -> String {
    let mut s = String::new();
    for (bit, name) in [(META, "Meta"), (CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift")] {
        if code & bit != 0 {
            s.push_str(name);
            s.push('+');
        }
    }
    let key = code & !MOD_MASK;
    if (0x0100_0030..=0x0100_0052).contains(&key) {
        s.push_str(&format!("F{}", key - 0x0100_0030 + 1));
    } else if let Some((n, _)) = NAMED.iter().find(|(_, c)| *c == key) {
        s.push_str(n);
    } else if let Some(c) = char::from_u32(key as u32).filter(|c| c.is_ascii_graphic()) {
        s.push(c);
    } else {
        s.push_str(&format!("0x{key:x}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format() {
        assert_eq!(parse("Meta+V"), Some(0x1000_0056));
        assert_eq!(parse("meta+shift+v"), Some(META | SHIFT | 0x56));
        assert_eq!(parse("Ctrl+Alt+F5"), Some(CTRL | ALT | 0x0100_0034));
        assert_eq!(parse("F12"), Some(0x0100_003b));
        assert_eq!(parse("Ctrl++"), Some(CTRL | 0x2b));
        assert_eq!(parse("V"), None);
        assert_eq!(parse("Hyper+V"), None);
        assert_eq!(parse(""), None);
        for s in ["Meta+V", "Meta+Ctrl+Alt+Shift+Ins", "Ctrl+,", "F3", "Meta+Space"] {
            assert_eq!(format(parse(s).unwrap()), s);
        }
    }
}
