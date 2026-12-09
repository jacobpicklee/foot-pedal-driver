//! High-level access to the FootSwitch configuration channel (Windows only).
//! Command timing follows the Treadle implementation.

use std::io;
use std::thread::sleep;
use std::time::Duration;

use crate::hid::{HidDevice, find_paths};
use crate::proto::*;

/// The firmware drops commands sent back to back.
const WRITE_GAP: Duration = Duration::from_millis(30);
const FIRST_REPLY_MS: u32 = 500;
const NEXT_REPLY_MS: u32 = 150;

pub struct Pedal {
    dev: HidDevice,
    pub path: String,
    /// Print every report sent and received.
    pub verbose: bool,
}

impl Pedal {
    pub fn open() -> io::Result<Self> {
        let path = find_paths(VID, PID, CONFIG_INTERFACE)?
            .into_iter()
            .next()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!(
                        "no device {VID:04X}:{PID:04X} interface MI_{CONFIG_INTERFACE:02} found"
                    ),
                )
            })?;
        let dev = HidDevice::open(&path)?;
        dev.flush();
        Ok(Self {
            dev,
            path,
            verbose: false,
        })
    }

    pub fn send(&self, report: &Report) -> io::Result<()> {
        if self.verbose {
            println!("  -> {}", hex(report));
        }
        self.dev.write(report)?;
        sleep(WRITE_GAP);
        Ok(())
    }

    /// Send a command and collect reply reports until `max` or the pedal goes quiet.
    /// When `sized`, the first byte of the reply gives the payload length.
    pub fn query(&self, cmd: &Report, max: usize, sized: bool) -> io::Result<Vec<u8>> {
        // Drop leftovers from a previous reply so they can't be mistaken for this one.
        self.dev.flush();
        self.send(cmd)?;
        let mut payload = Vec::new();
        let mut want = max;
        while payload.len() / 8 < want {
            let timeout = if payload.is_empty() {
                FIRST_REPLY_MS
            } else {
                NEXT_REPLY_MS
            };
            let Some(r) = self.dev.read(timeout)? else {
                break;
            };
            if self.verbose {
                println!("  <- {}", hex(&r));
            }
            if payload.is_empty() && sized {
                want = reports_needed(&r).min(max);
            }
            payload.extend_from_slice(&r);
        }
        Ok(payload)
    }

    pub fn firmware_id(&self) -> io::Result<String> {
        Ok(decode_firmware_id(&self.query(
            &cmd_read_firmware_id(),
            4,
            false,
        )?))
    }

    pub fn triggers(&self) -> io::Result<Vec<u8>> {
        Ok(parse_triggers(&self.query(
            &cmd_read_triggers(),
            2,
            true,
        )?))
    }

    /// Raw payload of one slot (8 bytes for a single-report slot).
    pub fn read_slot(&self, slot: u8) -> io::Result<Vec<u8>> {
        self.query(&cmd_read_slot(slot), 8, true)
    }

    /// Write one single-report slot and return it as read back afterwards.
    /// The trigger block is rewritten exactly as it was read (as the vendor app does).
    pub fn write_slot(&self, slot: u8, payload: &Report) -> io::Result<Vec<u8>> {
        let triggers = self.triggers()?;
        self.send(&cmd_begin_write())?;
        sleep(Duration::from_millis(100));
        self.send(&cmd_write_slot_header(slot))?;
        self.send(payload)?;
        if !triggers.is_empty() {
            self.send_triggers(&triggers)?;
        }
        sleep(Duration::from_millis(500));
        self.read_slot(slot)
    }

    /// Replace the whole trigger block and return it as read back afterwards.
    pub fn write_triggers(&self, triggers: &[u8]) -> io::Result<Vec<u8>> {
        self.send(&cmd_begin_write())?;
        sleep(Duration::from_millis(100));
        self.send_triggers(triggers)?;
        sleep(Duration::from_millis(500));
        self.triggers()
    }

    fn send_triggers(&self, triggers: &[u8]) -> io::Result<()> {
        let (header, payload) = encode_triggers(triggers);
        self.send(&header)?;
        sleep(Duration::from_millis(200));
        for report in &payload {
            self.send(report)?;
        }
        Ok(())
    }
}
