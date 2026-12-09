//! Minimal append-only log at `%LOCALAPPDATA%\foot-pedal-driver\driver.log`.
//! Never logs ordinary keystrokes (NFR-6); only app and pedal events.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn log_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| {
        PathBuf::from(d)
            .join("foot-pedal-driver")
            .join("driver.log")
    })
}

pub fn log(msg: impl AsRef<str>) {
    let Some(path) = log_path() else { return };
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{secs}] {}", msg.as_ref());
    }
}
