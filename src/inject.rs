//! Sends key actions with `SendInput` (FR-14): by scan code where one exists, so
//! apps and games that read scan codes see the key too.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC_EX, MapVirtualKeyW, SendInput,
};

use crate::keys::is_media;
use crate::remap::KeyAction;

/// Tag on every injected event, so our own events are recognisable.
pub const INJECT_TAG: usize = 0x4650_4452; // "FPDR"

fn input_for(action: &KeyAction) -> INPUT {
    let vk = action.vk;
    // Returns 0xE0xx / 0xE1xx for extended keys.
    let scan_ex = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX) };
    let extended = matches!(scan_ex & 0xFF00, 0xE000 | 0xE100);
    let mut flags = 0;
    let mut scan = 0u16;
    if scan_ex != 0 && !is_media(vk) {
        flags |= KEYEVENTF_SCANCODE;
        scan = (scan_ex & 0xFF) as u16;
    }
    if extended || is_media(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !action.down {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: INJECT_TAG,
            },
        },
    }
}

/// Send all actions as one atomic batch. Returns how many were injected.
pub fn send(actions: &[KeyAction]) -> u32 {
    if actions.is_empty() {
        return 0;
    }
    let inputs: Vec<INPUT> = actions.iter().map(input_for).collect();
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    }
}
