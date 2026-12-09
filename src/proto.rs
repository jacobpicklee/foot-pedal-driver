//! Configuration protocol for the PCsensor / iKKEGOL FootSwitch (`3553:B001`).
//!
//! Platform-independent: this module only builds and parses 8-byte reports.
//! The protocol is documented by the Treadle project
//! (<https://github.com/thekdence/treadle-footswitch/blob/main/docs/PROTOCOL.md>),
//! which builds on rgerganov/footswitch. Summary:
//!
//! * Configuration happens on USB interface 1 (`MI_01`).
//! * Reports are 8 bytes with **no report ID**, so on Windows each write is
//!   `[0x00, b0..b7]` (9 bytes) and each read returns 9 bytes, the first being `0x00`.
//! * Leave ~30 ms between writes; the firmware drops back-to-back commands.

pub const VID: u16 = 0x3553;
pub const PID: u16 = 0xB001;
/// USB interface number of the configuration channel.
pub const CONFIG_INTERFACE: u8 = 1;

/// HID keyboard-page usage for F24, the sentinel key the app programs the pedal to send.
pub const USAGE_F24: u8 = 0x73;

pub type Report = [u8; 8];

pub fn cmd_read_firmware_id() -> Report {
    [0x01, 0x83, 0x08, 0, 0, 0, 0, 0]
}

/// Slots are numbered from 1; each slot is one pedal.
pub fn cmd_read_slot(slot: u8) -> Report {
    [0x01, 0x82, 0x08, slot, 0, 0, 0, 0]
}

pub fn cmd_read_triggers() -> Report {
    [0x01, 0x86, 0, 0, 0, 0, 0, 0]
}

/// Start a programming session; send once before any slot writes, then wait ~100 ms.
pub fn cmd_begin_write() -> Report {
    [0x01, 0x80, 0x80, 0x01, 0, 0, 0, 0]
}

/// Header for writing slot `slot`; the payload report follows it.
pub fn cmd_write_slot_header(slot: u8) -> Report {
    [0x01, 0x81, 0x08, slot, 0, 0, 0, 0]
}

/// Header + payload reports for writing the trigger block (1 = press, 0 = release).
/// The length byte counts itself, so it is `entries + 1`. The block must be written
/// back with the same number of entries it was read with (15 on `FS2007U1SW_V5.7`);
/// writing only `slot_count` entries shrinks the stored block.
pub fn encode_triggers(triggers: &[u8]) -> (Report, Vec<Report>) {
    let entries = triggers.len().min(31);
    let len = entries as u8 + 1;
    let mut bytes = vec![len];
    bytes.extend(triggers[..entries].iter().map(|&t| (t != 0) as u8));
    let payload = bytes
        .chunks(8)
        .map(|c| {
            let mut r = [0u8; 8];
            r[..c.len()].copy_from_slice(c);
            r
        })
        .collect();
    ([0x01, 0x85, len, 0, 0, 0, 0, 0], payload)
}

/// Number of programmable slots for a firmware ID, following the model families the
/// vendor app knows (per Treadle). Unknown models, including the single-pedal
/// `FS2007U1SW`, have 3. Reading past the last slot returns garbage (`39 E3 …`).
pub fn slot_count(firmware: &str) -> u8 {
    const SIX: &[&str] = &["U2SW", "FS2020BT2", "HK6", "USW6"];
    const TWO: &[&str] = &["FootSwitch2", "FS2016B2A", "FS2016_B2_H", "FS2019_USB2"];
    if SIX.iter().any(|m| firmware.contains(m)) {
        6
    } else if TWO.iter().any(|m| firmware.contains(m)) {
        2
    } else {
        3
    }
}

/// How many reports a reply occupies, given its first report.
/// Slot and trigger replies start with a length byte that counts the whole payload.
pub fn reports_needed(first: &Report) -> usize {
    (first[0] as usize).div_ceil(8).max(1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyMode {
    /// Key is held while the pedal is down (`type = 0x01`).
    Hold,
    /// Key is tapped once per press (`type = 0x81`).
    Tap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotConfig {
    Unconfigured,
    Key {
        modifiers: u8,
        usage: u8,
        mode: KeyMode,
    },
    /// Mouse, text, combo, media, macro, …: kept as raw bytes, never rewritten.
    Other {
        kind: u8,
        raw: Vec<u8>,
    },
}

/// Parse a slot payload (one or more reports, concatenated).
pub fn parse_slot(payload: &[u8]) -> SlotConfig {
    let kind = payload.get(1).copied().unwrap_or(0);
    match kind {
        0x00 => SlotConfig::Unconfigured,
        0x01 | 0x81 => SlotConfig::Key {
            modifiers: payload.get(2).copied().unwrap_or(0),
            usage: payload.get(3).copied().unwrap_or(0),
            mode: if kind == 0x01 {
                KeyMode::Hold
            } else {
                KeyMode::Tap
            },
        },
        _ => SlotConfig::Other {
            kind,
            raw: payload.to_vec(),
        },
    }
}

/// Encode a single-key slot payload (for writing; not used by the read-only probe).
pub fn encode_key_slot(modifiers: u8, usage: u8, mode: KeyMode) -> Report {
    let kind = match mode {
        KeyMode::Hold => 0x01,
        KeyMode::Tap => 0x81,
    };
    [0x08, kind, modifiers, usage, 0, 0, 0, 0]
}

/// Parse a trigger reply: `len t1 t2 …`, where `len` counts itself.
/// Returns one entry per slot: `1` fires on press, `0` on release.
pub fn parse_triggers(payload: &[u8]) -> Vec<u8> {
    let Some(&len) = payload.first() else {
        return Vec::new();
    };
    let end = (len as usize).min(payload.len());
    payload.get(1..end).unwrap_or_default().to_vec()
}

/// Decode the firmware ID: NUL-padded ASCII spread over up to 4 reports.
pub fn decode_firmware_id(payload: &[u8]) -> String {
    payload
        .iter()
        .take_while(|&&b| b != 0)
        .filter(|b| b.is_ascii_graphic() || **b == b' ')
        .map(|&b| b as char)
        .collect()
}

const MODIFIERS: [&str; 8] = [
    "LCtrl", "LShift", "LAlt", "LWin", "RCtrl", "RShift", "RAlt", "RWin",
];

pub fn modifier_names(mask: u8) -> Vec<&'static str> {
    (0..8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| MODIFIERS[i])
        .collect()
}

/// Human-readable name for a HID keyboard-page (0x07) usage.
pub fn usage_name(usage: u8) -> Option<String> {
    let name = match usage {
        0x04..=0x1D => ((b'A' + (usage - 0x04)) as char).to_string(),
        0x1E..=0x26 => ((b'1' + (usage - 0x1E)) as char).to_string(),
        0x27 => "0".into(),
        0x28 => "Enter".into(),
        0x29 => "Esc".into(),
        0x2A => "Backspace".into(),
        0x2B => "Tab".into(),
        0x2C => "Space".into(),
        0x2D => "-".into(),
        0x2E => "=".into(),
        0x2F => "[".into(),
        0x30 => "]".into(),
        0x31 => "\\".into(),
        0x33 => ";".into(),
        0x34 => "'".into(),
        0x35 => "`".into(),
        0x36 => ",".into(),
        0x37 => ".".into(),
        0x38 => "/".into(),
        0x39 => "CapsLock".into(),
        0x3A..=0x45 => format!("F{}", usage - 0x3A + 1),
        0x46 => "PrintScreen".into(),
        0x47 => "ScrollLock".into(),
        0x48 => "Pause".into(),
        0x49 => "Insert".into(),
        0x4A => "Home".into(),
        0x4B => "PageUp".into(),
        0x4C => "Delete".into(),
        0x4D => "End".into(),
        0x4E => "PageDown".into(),
        0x4F => "Right".into(),
        0x50 => "Left".into(),
        0x51 => "Down".into(),
        0x52 => "Up".into(),
        0x68..=0x73 => format!("F{}", usage - 0x68 + 13),
        _ => return None,
    };
    Some(name)
}

pub fn describe_slot(slot: &SlotConfig) -> String {
    match slot {
        SlotConfig::Unconfigured => "unconfigured".into(),
        SlotConfig::Key {
            modifiers,
            usage,
            mode,
        } => {
            let mut parts: Vec<String> = modifier_names(*modifiers)
                .into_iter()
                .map(String::from)
                .collect();
            parts.push(usage_name(*usage).unwrap_or_else(|| format!("usage 0x{usage:02X}")));
            let mode = match mode {
                KeyMode::Hold => "hold",
                KeyMode::Tap => "tap",
            };
            format!("key {} ({mode})", parts.join("+"))
        }
        SlotConfig::Other { kind, .. } => format!("other type 0x{kind:02X}"),
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_commands_match_protocol() {
        assert_eq!(cmd_read_firmware_id(), [0x01, 0x83, 0x08, 0, 0, 0, 0, 0]);
        assert_eq!(cmd_read_slot(1), [0x01, 0x82, 0x08, 1, 0, 0, 0, 0]);
        assert_eq!(cmd_read_triggers(), [0x01, 0x86, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn parses_hold_and_tap_keys() {
        let hold = parse_slot(&[0x08, 0x01, 0x01, 0x05, 0, 0, 0, 0]);
        assert_eq!(
            hold,
            SlotConfig::Key {
                modifiers: 0x01,
                usage: 0x05,
                mode: KeyMode::Hold
            }
        );
        assert_eq!(describe_slot(&hold), "key LCtrl+B (hold)");

        let tap = parse_slot(&encode_key_slot(0, USAGE_F24, KeyMode::Tap));
        assert_eq!(describe_slot(&tap), "key F24 (tap)");
    }

    #[test]
    fn parses_unconfigured_and_other() {
        assert_eq!(
            parse_slot(&[0x08, 0, 0, 0, 0, 0, 0, 0]),
            SlotConfig::Unconfigured
        );
        assert!(matches!(
            parse_slot(&[0x08, 0x07, 0xE9, 0, 0, 0, 0, 0]),
            SlotConfig::Other { kind: 0x07, .. }
        ));
    }

    #[test]
    fn usage_names() {
        assert_eq!(usage_name(0x04).as_deref(), Some("A"));
        assert_eq!(usage_name(0x27).as_deref(), Some("0"));
        assert_eq!(usage_name(0x3A).as_deref(), Some("F1"));
        assert_eq!(usage_name(0x45).as_deref(), Some("F12"));
        assert_eq!(usage_name(0x68).as_deref(), Some("F13"));
        assert_eq!(usage_name(USAGE_F24).as_deref(), Some("F24"));
        assert_eq!(usage_name(0xFF), None);
    }

    #[test]
    fn triggers_and_lengths() {
        // 3 slots: header length 4 counts itself.
        assert_eq!(parse_triggers(&[0x04, 1, 1, 0, 0, 0, 0, 0]), vec![1, 1, 0]);
        assert_eq!(reports_needed(&[0x08, 0, 0, 0, 0, 0, 0, 0]), 1);
        assert_eq!(reports_needed(&[0x0C, 0, 0, 0, 0, 0, 0, 0]), 2);
        assert_eq!(reports_needed(&[0x00, 0, 0, 0, 0, 0, 0, 0]), 1);
    }

    #[test]
    fn write_commands_match_protocol() {
        assert_eq!(cmd_begin_write(), [0x01, 0x80, 0x80, 0x01, 0, 0, 0, 0]);
        assert_eq!(cmd_write_slot_header(2), [0x01, 0x81, 0x08, 2, 0, 0, 0, 0]);
        assert_eq!(
            encode_triggers(&[1, 1, 0]),
            (
                [0x01, 0x85, 0x04, 0, 0, 0, 0, 0],
                vec![[0x04, 1, 1, 0, 0, 0, 0, 0]]
            )
        );
        // The block as originally read from FS2007U1SW_V5.7: 15 entries, all press.
        let (header, payload) = encode_triggers(&[1; 15]);
        assert_eq!(header, [0x01, 0x85, 0x10, 0, 0, 0, 0, 0]);
        assert_eq!(payload, vec![[0x10, 1, 1, 1, 1, 1, 1, 1], [1; 8]]);
        assert_eq!(parse_triggers(&payload.concat()), vec![1; 15]);
        assert_eq!(
            encode_key_slot(0, USAGE_F24, KeyMode::Hold),
            [0x08, 0x01, 0x00, 0x73, 0, 0, 0, 0]
        );
    }

    #[test]
    fn slot_counts() {
        assert_eq!(slot_count("FS2007U1SW_V5.7"), 3);
        assert_eq!(slot_count("FS2020U1IR_V5.7"), 3);
        assert_eq!(slot_count("FS2019_USB2_V1"), 2);
    }

    #[test]
    fn firmware_id() {
        let mut p = b"FS2020U1IR_V5.7".to_vec();
        p.resize(32, 0);
        assert_eq!(decode_firmware_id(&p), "FS2020U1IR_V5.7");
    }
}
