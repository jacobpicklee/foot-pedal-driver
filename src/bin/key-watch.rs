//! Diagnostic: shows what the pedal actually sends.
//!
//! * `RAW`  lines come from Raw Input: which physical device produced the key, its
//!   scan code and virtual key. This is what the hardware sent (after Windows'
//!   HID → scan-code translation, before any app-level remapper).
//! * `HOOK` lines come from a low-level keyboard hook: what applications receive,
//!   including keys injected by software (`injected`).
//!
//! Runs for 120 s (or the number of seconds given as the first argument), printing
//! to the console and to `key-watch.log` next to the exe. It logs every key while
//! running unless `--pedal-only` is given, so only press the pedal.

#[cfg(not(windows))]
fn main() {
    eprintln!("key-watch only runs on Windows.");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(windows)]
mod win {
    use std::collections::HashMap;
    use std::fs::File;
    use std::io::Write;
    use std::ptr::{null, null_mut};
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, GetRawInputDeviceInfoW, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE,
        RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIDI_DEVICENAME, RIM_TYPEKEYBOARD,
        RegisterRawInputDevices,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW,
        HWND_MESSAGE, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_UP, MSG, PostQuitMessage,
        RegisterClassW, SetTimer, SetWindowsHookExW, TranslateMessage, WH_KEYBOARD_LL, WM_INPUT,
        WM_TIMER, WNDCLASSW,
    };

    static LOG: OnceLock<Mutex<File>> = OnceLock::new();
    static START: OnceLock<Instant> = OnceLock::new();
    static NAMES: OnceLock<Mutex<HashMap<isize, String>>> = OnceLock::new();
    /// `--pedal-only`: log Raw Input only from the pedal, and hook events only for
    /// the keys under test ('3', F24) and injected keys, so ordinary typing isn't recorded.
    static PEDAL_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    fn pedal_only() -> bool {
        PEDAL_ONLY.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn log(line: String) {
        let t = START.get().map(|s| s.elapsed().as_millis()).unwrap_or(0);
        let line = format!("{t:>7} ms  {line}");
        println!("{line}");
        if let Some(f) = LOG.get() {
            let _ = writeln!(f.lock().unwrap(), "{line}");
        }
    }

    fn vk_name(vk: u32) -> String {
        match vk {
            0x30..=0x39 | 0x41..=0x5A => format!("'{}'", vk as u8 as char),
            0x70..=0x87 => format!("F{}", vk - 0x6F),
            _ => String::new(),
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    unsafe fn device_name(handle: *mut core::ffi::c_void) -> String {
        let key = handle as isize;
        let names = NAMES.get_or_init(Default::default);
        if let Some(n) = names.lock().unwrap().get(&key) {
            return n.clone();
        }
        let mut len = 0u32;
        let name = unsafe {
            GetRawInputDeviceInfoW(handle, RIDI_DEVICENAME, null_mut(), &mut len);
            let mut buf = vec![0u16; len as usize + 1];
            GetRawInputDeviceInfoW(handle, RIDI_DEVICENAME, buf.as_mut_ptr().cast(), &mut len);
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..end])
        };
        let lower = name.to_ascii_lowercase();
        let label = if lower.contains("vid_3553&pid_b001") {
            format!("PEDAL {name}")
        } else if name.is_empty() {
            "(no device / injected)".into()
        } else {
            name
        };
        names.lock().unwrap().insert(key, label.clone());
        label
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_INPUT => {
                let mut raw: RAWINPUT = unsafe { std::mem::zeroed() };
                let mut size = size_of::<RAWINPUT>() as u32;
                let got = unsafe {
                    GetRawInputData(
                        lp as HRAWINPUT,
                        RID_INPUT,
                        (&mut raw as *mut RAWINPUT).cast(),
                        &mut size,
                        size_of::<RAWINPUTHEADER>() as u32,
                    )
                };
                if got != u32::MAX && raw.header.dwType == RIM_TYPEKEYBOARD {
                    let k = unsafe { raw.data.keyboard };
                    let dir = if k.Flags & 1 != 0 { "up  " } else { "down" };
                    let e0 = if k.Flags & 2 != 0 { " E0" } else { "" };
                    let dev = unsafe { device_name(raw.header.hDevice) };
                    if pedal_only() && !dev.starts_with("PEDAL") {
                        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
                    }
                    log(format!(
                        "RAW  {dir} scan=0x{:02X}{e0} vk=0x{:02X} {:<5} dev={dev}",
                        k.MakeCode,
                        k.VKey,
                        vk_name(k.VKey as u32)
                    ));
                }
                unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
            }
            WM_TIMER => {
                log("time limit reached, exiting".into());
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    unsafe extern "system" fn hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        if code >= 0
            && (!pedal_only() || matches!(k.vkCode, 0x33 | 0x87) || k.flags & LLKHF_INJECTED != 0)
        {
            let dir = if k.flags & LLKHF_UP != 0 {
                "up  "
            } else {
                "down"
            };
            let inj = if k.flags & LLKHF_INJECTED != 0 {
                " injected"
            } else {
                ""
            };
            log(format!(
                "HOOK {dir} scan=0x{:02X} vk=0x{:02X} {:<5} flags=0x{:02X}{inj}",
                k.scanCode,
                k.vkCode,
                vk_name(k.vkCode),
                k.flags
            ));
        }
        unsafe { CallNextHookEx(null_mut(), code, wp, lp) }
    }

    pub fn run() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        PEDAL_ONLY.store(
            args.iter().any(|a| a == "--pedal-only"),
            std::sync::atomic::Ordering::Relaxed,
        );
        let secs: u32 = args
            .iter()
            .find(|a| !a.starts_with("--"))
            .and_then(|s| s.parse().ok())
            .unwrap_or(120);
        START.get_or_init(Instant::now);
        let log_path = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("key-watch.log")))
            .unwrap_or_else(|| "key-watch.log".into());
        if let Ok(f) = File::create(&log_path) {
            let _ = LOG.set(Mutex::new(f));
        }
        log(format!(
            "key-watch: listening for {secs} s{}, log at {}. Press ONLY the pedal.",
            if pedal_only() { " (pedal-only)" } else { "" },
            log_path.display()
        ));

        unsafe {
            let hinst = GetModuleHandleW(null());
            let class = wide("KeyWatchWindow");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                hinst,
                null(),
            );
            if hwnd.is_null() {
                log(format!(
                    "CreateWindowExW failed: {}",
                    std::io::Error::last_os_error()
                ));
                return;
            }
            let rid = RAWINPUTDEVICE {
                usUsagePage: 0x01,
                usUsage: 0x06,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: hwnd,
            };
            if RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
                log(format!(
                    "RegisterRawInputDevices failed: {}",
                    std::io::Error::last_os_error()
                ));
            }
            if SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), hinst, 0).is_null() {
                log(format!(
                    "SetWindowsHookExW failed: {}",
                    std::io::Error::last_os_error()
                ));
            }
            SetTimer(hwnd, 1, secs * 1000, None);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
