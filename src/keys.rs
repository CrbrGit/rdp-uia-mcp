//! Key names to PC scancodes (positions of a US keyboard).

/// Scancode and whether it is an extended key.
pub type Key = (u8, bool);

pub fn parse(combo: &str) -> Result<Vec<Key>, String> {
    let names: Vec<&str> = if combo == "+" { vec!["+"] } else { combo.split('+').map(str::trim).collect() };
    names.iter().map(|n| key(&n.to_lowercase()).ok_or_else(|| format!("unknown key '{n}' in '{combo}'"))).collect()
}

fn key(n: &str) -> Option<Key> {
    const ROWS: [(&str, u8); 4] = [("1234567890-=", 0x02), ("qwertyuiop[]", 0x10), ("asdfghjkl;'`", 0x1e), ("zxcvbnm,./", 0x2c)];
    if n.len() == 1 {
        for (row, base) in ROWS {
            if let Some(i) = row.find(n) {
                return Some((base + i as u8, false));
            }
        }
        return (n == "\\").then_some((0x2b, false));
    }
    if let Some(f) = n.strip_prefix('f').and_then(|f| f.parse::<u8>().ok()) {
        return match f {
            1..=10 => Some((0x3a + f, false)),
            11 => Some((0x57, false)),
            12 => Some((0x58, false)),
            _ => None,
        };
    }
    Some(match n {
        "ctrl" | "control" => (0x1d, false),
        "shift" => (0x2a, false),
        "alt" => (0x38, false),
        "altgr" => (0x38, true),
        "win" | "super" | "meta" => (0x5b, true),
        "enter" | "return" => (0x1c, false),
        "esc" | "escape" => (0x01, false),
        "tab" => (0x0f, false),
        "space" => (0x39, false),
        "backspace" => (0x0e, false),
        "delete" | "del" => (0x53, true),
        "insert" => (0x52, true),
        "home" => (0x47, true),
        "end" => (0x4f, true),
        "pageup" | "pgup" => (0x49, true),
        "pagedown" | "pgdn" => (0x51, true),
        "up" => (0x48, true),
        "down" => (0x50, true),
        "left" => (0x4b, true),
        "right" => (0x4d, true),
        "menu" | "apps" => (0x5d, true),
        "capslock" => (0x3a, false),
        "plus" => (0x0d, false),
        "minus" => (0x0c, false),
        _ => return None,
    })
}

/// The key, and whether shift is needed, for a character on a US keyboard.
pub fn us_char(c: char) -> Option<(Key, bool)> {
    const SHIFTED: &str = "!@#$%^&*()_+{}:\"~<>?|";
    const PLAIN: &str = "1234567890-=[];'`,./\\";
    if c == ' ' {
        return Some(((0x39, false), false));
    }
    if let Some(i) = SHIFTED.find(c) {
        return key(&PLAIN[i..=i]).map(|k| (k, true));
    }
    c.is_ascii_graphic().then(|| key(&c.to_ascii_lowercase().to_string())).flatten().map(|k| (k, c.is_ascii_uppercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ascii_character_has_a_key() {
        for c in ' '..='~' {
            assert!(us_char(c).is_some(), "{c}");
        }
        assert_eq!(us_char('?'), Some(((0x35, false), true)));
        assert_eq!(us_char('|'), Some(((0x2b, false), true)));
        assert_eq!(us_char('A'), Some(((0x1e, false), true)));
        assert_eq!(us_char('é'), None);
    }

    #[test]
    fn combos() {
        assert_eq!(parse("ctrl+s").unwrap(), [(0x1d, false), (0x1f, false)]);
        assert_eq!(parse("Alt+F4").unwrap(), [(0x38, false), (0x3e, false)]);
        assert_eq!(parse("win+r").unwrap(), [(0x5b, true), (0x13, false)]);
        assert!(parse("ctrl+nope").is_err());
        assert!(parse("f13").is_err());
    }
}
