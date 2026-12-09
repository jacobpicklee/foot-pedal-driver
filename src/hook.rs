//! Low-level keyboard hook: swallows the pedal's F24 sentinel (FR-15) and hands
//! the event to a worker thread that runs the remapper and calls `SendInput`.
//!
//! The hook callback does no I/O and takes no locks (NFR-5): it only pushes onto a
//! channel. Events stay in order, so fast taps never drop (FR-12).

use std::io;
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL,
};

use crate::keys::{Combo, VK_SENTINEL};
use crate::remap::{PedalEvent, Remapper};
use crate::{inject, log::log};

pub enum Msg {
    Pedal(PedalEvent),
    SetPaused(bool),
    SetCombo(Combo),
    Shutdown,
}

static TX: OnceLock<Sender<Msg>> = OnceLock::new();

unsafe extern "system" fn hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        // Our own (and anyone else's) injected keys pass through untouched (FR-16).
        if k.vkCode == VK_SENTINEL as u32 && k.flags & LLKHF_INJECTED == 0 {
            if let Some(tx) = TX.get() {
                let event = if k.flags & LLKHF_UP != 0 {
                    PedalEvent::Up
                } else {
                    PedalEvent::Down
                };
                let _ = tx.send(Msg::Pedal(event));
            }
            return 1; // swallow the sentinel
        }
    }
    unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
}

fn worker(rx: Receiver<Msg>, mut remapper: Remapper) {
    for msg in rx {
        let actions = match msg {
            Msg::Pedal(e) => remapper.handle(e),
            Msg::SetPaused(p) => remapper.set_paused(p),
            Msg::SetCombo(c) => {
                log(format!("mapping set to {c}"));
                remapper.set_combo(c)
            }
            Msg::Shutdown => {
                inject::send(&remapper.release_all());
                return;
            }
        };
        inject::send(&actions);
    }
}

/// The installed hook and its worker. Dropping it releases held keys and unhooks.
pub struct Remap {
    hook: HHOOK,
    worker: Option<JoinHandle<()>>,
}

impl Remap {
    /// Install on the calling thread, which must run a message loop.
    pub fn start(combo: Combo) -> io::Result<Self> {
        let (tx, rx) = channel();
        TX.set(tx)
            .map_err(|_| io::Error::other("remap already started"))?;
        let worker = std::thread::Builder::new()
            .name("remap".into())
            .spawn(move || worker(rx, Remapper::new(combo)))?;
        let hook = unsafe {
            SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(hook_proc),
                GetModuleHandleW(std::ptr::null()),
                0,
            )
        };
        if hook.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            hook,
            worker: Some(worker),
        })
    }

    pub fn send(&self, msg: Msg) {
        if let Some(tx) = TX.get() {
            let _ = tx.send(msg);
        }
    }
}

impl Drop for Remap {
    fn drop(&mut self) {
        unsafe {
            UnhookWindowsHookEx(self.hook);
        }
        self.send(Msg::Shutdown);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}
