//! The pedal's original settings, saved before the app first programs it, so
//! "restore" can put back exactly what was there (FR-4, FR-43).

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub firmware: String,
    pub slot: u8,
    pub slot_bytes: Vec<u8>,
    pub triggers: Vec<u8>,
}

fn hex(bytes: &[u8]) -> String {
    crate::proto::hex(bytes)
}

impl Backup {
    pub fn to_text(&self) -> String {
        let triggers: Vec<String> = self.triggers.iter().map(u8::to_string).collect();
        format!(
            "# Foot Pedal Driver: the pedal's settings before the app first programmed it.\n\
             # Used by \"Restore original key\". Delete only if you don't need to restore.\n\
             firmware = {}\nslot = {}\nslot_bytes = {}\ntriggers = {}\n",
            self.firmware,
            self.slot,
            hex(&self.slot_bytes),
            triggers.join(" ")
        )
    }

    pub fn from_text(text: &str) -> Result<Self, String> {
        let mut firmware = None;
        let mut slot = None;
        let mut slot_bytes = None;
        let mut triggers = None;
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| format!("bad line {line:?}"))?;
            let value = value.trim();
            match key.trim() {
                "firmware" => firmware = Some(value.to_string()),
                "slot" => slot = Some(value.parse::<u8>().map_err(|e| format!("slot: {e}"))?),
                "slot_bytes" => {
                    slot_bytes = Some(
                        value
                            .split_whitespace()
                            .map(|b| u8::from_str_radix(b, 16))
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|e| format!("slot_bytes: {e}"))?,
                    )
                }
                "triggers" => {
                    triggers = Some(
                        value
                            .split_whitespace()
                            .map(str::parse::<u8>)
                            .collect::<Result<Vec<_>, _>>()
                            .map_err(|e| format!("triggers: {e}"))?,
                    )
                }
                other => return Err(format!("unknown key {other:?}")),
            }
        }
        let backup = Backup {
            firmware: firmware.ok_or("missing firmware")?,
            slot: slot.ok_or("missing slot")?,
            slot_bytes: slot_bytes.ok_or("missing slot_bytes")?,
            triggers: triggers.unwrap_or_default(),
        };
        if backup.slot_bytes.len() != 8 || backup.slot_bytes[0] != 0x08 {
            return Err("slot_bytes must be one 8-byte report starting with 08".into());
        }
        Ok(backup)
    }
}

/// `%APPDATA%\foot-pedal-driver`, where settings and the backup live.
pub fn config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("foot-pedal-driver"))
}

pub fn backup_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("pedal-backup.txt"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Backup {
        Backup {
            firmware: "FS2007U1SW_V5.7".into(),
            slot: 2,
            slot_bytes: vec![0x08, 0x0A, 0x02, 0, 0, 0, 0, 0],
            triggers: vec![1; 15],
        }
    }

    #[test]
    fn round_trips() {
        let text = sample().to_text();
        assert!(text.contains("slot_bytes = 08 0A 02 00 00 00 00 00"));
        assert_eq!(Backup::from_text(&text).unwrap(), sample());
    }

    #[test]
    fn rejects_bad_backups() {
        assert!(Backup::from_text("").is_err());
        let bad = sample().to_text().replace("08 0A 02", "39 E3 39");
        assert!(Backup::from_text(&bad).is_err());
    }
}
