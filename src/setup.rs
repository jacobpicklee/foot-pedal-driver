//! Programming the pedal to send the F24 sentinel (FR-3), and restoring the
//! original setting from the backup (FR-4).

use std::fs;
use std::io;

use crate::backup::{Backup, backup_path};
use crate::log::log;
use crate::pedal::Pedal;
use crate::proto::{KeyMode, Report, USAGE_F24, encode_key_slot, hex};

/// The single-pedal FS2007U1SW uses the middle slot of the 3-slot layout
/// (confirmed by a write test, see REQUIREMENTS.md section 1).
pub const PEDAL_SLOT: u8 = 2;

/// F24, held while the pedal is down, so Windows auto-repeats it.
pub fn sentinel_payload() -> Report {
    encode_key_slot(0, USAGE_F24, KeyMode::Hold)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    /// The pedal sends F24 and the app is remapping it.
    Ready,
    NotConnected,
    /// The user said no to programming the pedal.
    Declined,
}

fn other(msg: impl Into<String>) -> io::Error {
    io::Error::other(msg.into())
}

/// Make sure the pedal sends F24. If it doesn't, call `consent` (shown to the
/// user) and, if allowed, back up the current setting and program the sentinel.
pub fn ensure_programmed(consent: impl FnOnce(&str) -> bool) -> io::Result<Status> {
    let pedal = match Pedal::open() {
        Ok(p) => p,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Status::NotConnected),
        Err(e) => return Err(e),
    };
    let firmware = pedal.firmware_id()?;
    let current = pedal.read_slot(PEDAL_SLOT)?;
    let sentinel = sentinel_payload();
    if current.get(..8) == Some(&sentinel[..]) {
        log(format!(
            "pedal {firmware}: slot {PEDAL_SLOT} already sends F24"
        ));
        return Ok(Status::Ready);
    }
    if current.len() != 8 || current[0] != 0x08 {
        return Err(other(format!(
            "slot {PEDAL_SLOT} holds a setting this app can't back up ({})",
            hex(&current)
        )));
    }
    if !consent(&firmware) {
        log("user declined programming the pedal");
        return Ok(Status::Declined);
    }

    let backup = Backup {
        firmware: firmware.clone(),
        slot: PEDAL_SLOT,
        slot_bytes: current.clone(),
        triggers: pedal.triggers()?,
    };
    let path = backup_path().ok_or_else(|| other("APPDATA is not set"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&path, backup.to_text())?;
    log(format!(
        "backed up slot {PEDAL_SLOT} ({}) to {}",
        hex(&current),
        path.display()
    ));

    let after = pedal.write_slot(PEDAL_SLOT, &sentinel)?;
    if after.get(..8) != Some(&sentinel[..]) {
        return Err(other(format!(
            "pedal did not accept F24 (slot reads {})",
            hex(&after)
        )));
    }
    log(format!("programmed slot {PEDAL_SLOT} to F24"));
    Ok(Status::Ready)
}

/// Put back the setting saved in the backup, then delete the backup.
pub fn restore() -> io::Result<String> {
    let path = backup_path().ok_or_else(|| other("APPDATA is not set"))?;
    let text = fs::read_to_string(&path)
        .map_err(|e| other(format!("no backup at {}: {e}", path.display())))?;
    let backup = Backup::from_text(&text).map_err(other)?;
    let pedal = Pedal::open()?;
    let payload: Report = backup.slot_bytes[..8].try_into().unwrap();
    let after = pedal.write_slot(backup.slot, &payload)?;
    if after.get(..8) != Some(&payload[..]) {
        return Err(other(format!(
            "restore did not stick (slot reads {})",
            hex(&after)
        )));
    }
    if !backup.triggers.is_empty() && pedal.triggers()? != backup.triggers {
        pedal.write_triggers(&backup.triggers)?;
    }
    fs::remove_file(&path)?;
    let msg = format!("restored slot {} to {}", backup.slot, hex(&payload));
    log(&msg);
    Ok(msg)
}
