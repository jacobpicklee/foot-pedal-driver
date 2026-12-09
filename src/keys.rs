//! Key names ↔ Windows virtual-key codes, and parsing of combos like `Ctrl+Shift+S`.
//! Platform-independent so it can be unit-tested on any OS.

use std::fmt;

/// VK_F24: the sentinel the pedal is programmed to send. Not mappable.
pub const VK_SENTINEL: u16 = 0x87;

pub const VK_LCONTROL: u16 = 0xA2;
pub const VK_LSHIFT: u16 = 0xA0;
pub const VK_LMENU: u16 = 0xA4;
pub const VK_LWIN: u16 = 0x5B;

/// Named keys other than letters, digits and F-keys (handled in code).
const NAMED: &[(&str, u16)] = &[
    ("Ctrl", VK_LCONTROL),
    ("Shift", VK_LSHIFT),
    ("Alt", VK_LMENU),
    ("Win", VK_LWIN),
    ("RCtrl", 0xA3),
    ("RShift", 0xA1),
    ("RAlt", 0xA5),
    ("RWin", 0x5C),
    ("Space", 0x20),
    ("Enter", 0x0D),
    ("Esc", 0x1B),
    ("Tab", 0x09),
    ("Backspace", 0x08),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Home", 0x24),
    ("End", 0x23),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("CapsLock", 0x14),
    ("NumLock", 0x90),
    ("ScrollLock", 0x91),
    ("PrintScreen", 0x2C),
    ("Pause", 0x13),
    ("Numpad*", 0x6A),
    ("Numpad+", 0x6B),
    ("Numpad-", 0x6D),
    ("Numpad.", 0x6E),
    ("Numpad/", 0x6F),
    (";", 0xBA),
    ("=", 0xBB),
    (",", 0xBC),
    ("-", 0xBD),
    (".", 0xBE),
    ("/", 0xBF),
    ("`", 0xC0),
    ("[", 0xDB),
    ("\\", 0xDC),
    ("]", 0xDD),
    ("'", 0xDE),
    ("PlayPause", 0xB3),
    ("NextTrack", 0xB0),
    ("PrevTrack", 0xB1),
    ("StopMedia", 0xB2),
    ("VolumeMute", 0xAD),
    ("VolumeDown", 0xAE),
    ("VolumeUp", 0xAF),
];

/// Aliases accepted when parsing (lower-case).
const ALIASES: &[(&str, &str)] = &[
    ("control", "ctrl"),
    ("lctrl", "ctrl"),
    ("lshift", "shift"),
    ("lalt", "alt"),
    ("lwin", "win"),
    ("windows", "win"),
    ("escape", "esc"),
    ("return", "enter"),
    ("del", "delete"),
    ("ins", "insert"),
    ("pgup", "pageup"),
    ("pgdn", "pagedown"),
    ("plus", "="),
];

pub fn is_modifier(vk: u16) -> bool {
    matches!(vk, 0xA0..=0xA5 | 0x5B | 0x5C)
}

/// Media keys are sent by virtual-key code rather than scan code.
pub fn is_media(vk: u16) -> bool {
    matches!(vk, 0xAD..=0xB3)
}

pub fn vk_from_name(name: &str) -> Option<u16> {
    let lower = name.trim().to_ascii_lowercase();
    let lower = ALIASES
        .iter()
        .find(|(a, _)| *a == lower)
        .map_or(lower.as_str(), |(_, to)| to);
    let bytes = lower.as_bytes();
    if bytes.len() == 1 && bytes[0].is_ascii_alphanumeric() {
        return Some(bytes[0].to_ascii_uppercase() as u16);
    }
    if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        // F24 is reserved as the pedal's sentinel.
        return (1..=23).contains(&n).then_some(0x6F + n);
    }
    if let Some(n) = lower
        .strip_prefix("numpad")
        .and_then(|n| n.parse::<u16>().ok())
    {
        return (n <= 9).then_some(0x60 + n);
    }
    NAMED
        .iter()
        .find(|(n, _)| n.to_ascii_lowercase() == lower)
        .map(|&(_, vk)| vk)
}

pub fn name_from_vk(vk: u16) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Numpad{}", vk - 0x60),
        _ => NAMED
            .iter()
            .find(|&&(_, v)| v == vk)
            .map_or_else(|| format!("VK 0x{vk:02X}"), |(n, _)| (*n).to_string()),
    }
}

/// A key plus the modifiers held with it. A lone modifier (e.g. `Shift`) is a
/// combo with no extra modifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    pub modifiers: Vec<u16>,
    pub key: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    UnknownKey(String),
    NotAModifier(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::Empty => write!(f, "no key given"),
            ParseError::UnknownKey(k) => write!(f, "unknown key {k:?}"),
            ParseError::NotAModifier(k) => {
                write!(f, "{k:?} can only be the last key in a combo")
            }
        }
    }
}

impl std::error::Error for ParseError {}

impl Combo {
    /// Parse `Ctrl+Shift+S`, `3`, `Shift`, `F13`, `PlayPause`, …
    /// `+` on its own is written as `Plus`... but `=` is the same physical key.
    pub fn parse(s: &str) -> Result<Self, ParseError> {
        let parts: Vec<&str> = s.split('+').map(str::trim).collect();
        if parts.iter().all(|p| p.is_empty()) {
            return Err(ParseError::Empty);
        }
        let mut vks = Vec::with_capacity(parts.len());
        for p in &parts {
            let vk = vk_from_name(p).ok_or_else(|| ParseError::UnknownKey(p.to_string()))?;
            vks.push(vk);
        }
        let key = vks.pop().ok_or(ParseError::Empty)?;
        for (vk, name) in vks.iter().zip(&parts) {
            if !is_modifier(*vk) {
                return Err(ParseError::NotAModifier(name.to_string()));
            }
        }
        vks.dedup();
        Ok(Combo {
            modifiers: vks,
            key,
        })
    }
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for m in &self.modifiers {
            write!(f, "{}+", name_from_vk(*m))?;
        }
        write!(f, "{}", name_from_vk(self.key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_simple_keys() {
        assert_eq!(
            Combo::parse("3").unwrap(),
            Combo {
                modifiers: vec![],
                key: 0x33
            }
        );
        assert_eq!(Combo::parse("a").unwrap().key, 0x41);
        assert_eq!(Combo::parse("F13").unwrap().key, 0x7C);
        assert_eq!(Combo::parse("F23").unwrap().key, 0x86);
        assert_eq!(Combo::parse("numpad7").unwrap().key, 0x67);
        assert_eq!(Combo::parse("playpause").unwrap().key, 0xB3);
        assert_eq!(Combo::parse("PgDn").unwrap().key, 0x22);
    }

    #[test]
    fn f24_is_reserved() {
        assert!(Combo::parse("F24").is_err());
        assert!(Combo::parse("F0").is_err());
    }

    #[test]
    fn parses_combos() {
        let c = Combo::parse("Ctrl+Shift+S").unwrap();
        assert_eq!(c.modifiers, vec![VK_LCONTROL, VK_LSHIFT]);
        assert_eq!(c.key, 0x53);
        assert_eq!(c.to_string(), "Ctrl+Shift+S");
        assert_eq!(Combo::parse(" control + s ").unwrap().to_string(), "Ctrl+S");
    }

    #[test]
    fn lone_modifier_is_a_key() {
        let c = Combo::parse("Shift").unwrap();
        assert!(c.modifiers.is_empty());
        assert_eq!(c.key, VK_LSHIFT);
    }

    #[test]
    fn rejects_bad_combos() {
        assert_eq!(Combo::parse(""), Err(ParseError::Empty));
        assert!(matches!(
            Combo::parse("Ctrl+Banana"),
            Err(ParseError::UnknownKey(_))
        ));
        assert!(matches!(
            Combo::parse("S+Ctrl"),
            Err(ParseError::NotAModifier(_))
        ));
    }

    #[test]
    fn names_round_trip() {
        for vk in [0x33, 0x41, 0x70, 0x86, 0x60, 0x20, 0x25, 0xB3, VK_LSHIFT] {
            assert_eq!(vk_from_name(&name_from_vk(vk)), Some(vk), "vk 0x{vk:02X}");
        }
    }
}
