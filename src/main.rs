//! Foot Pedal Driver tray app (milestone 2: pedal → one hard-coded key).
//!
//! Command line:
//!   foot-pedal-driver.exe [--key <combo>]   run in the tray (default key: 3)
//!   foot-pedal-driver.exe --restore         put back the pedal's original setting and exit

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("foot-pedal-driver only runs on Windows.");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    use foot_pedal_driver::log::log;
    let code = match app::run() {
        Ok(code) => code,
        Err(e) => {
            log(format!("fatal: {e}"));
            app::message_box(&format!("Foot Pedal Driver error:\n\n{e}"), false);
            1
        }
    };
    std::process::exit(code);
}

#[cfg(windows)]
mod app {
    use std::ptr::{null, null_mut};

    use foot_pedal_driver::hook::Remap;
    use foot_pedal_driver::keys::Combo;
    use foot_pedal_driver::log::log;
    use foot_pedal_driver::setup::{self, Status};
    use tray_icon::TrayIconBuilder;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK,
        MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MSG, MessageBoxW, TranslateMessage,
    };

    type Error = Box<dyn std::error::Error>;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Returns true for Yes when `question` is set.
    pub fn message_box(text: &str, question: bool) -> bool {
        let style = if question {
            MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND
        } else {
            MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND
        };
        let (text, title) = (wide(text), wide("Foot Pedal Driver"));
        unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), style) == IDYES }
    }

    pub fn run() -> Result<i32, Error> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.iter().any(|a| a == "--restore") {
            let msg = setup::restore()?;
            if !args.iter().any(|a| a == "--quiet") {
                message_box(&format!("Pedal restored ({msg})."), false);
            }
            return Ok(0);
        }
        let key = args
            .iter()
            .position(|a| a == "--key")
            .and_then(|i| args.get(i + 1))
            .map_or("3", String::as_str);
        let combo = Combo::parse(key)?;

        // One instance only (FR-34): two hooks would both swallow F24.
        let name = wide("Local\\FootPedalDriver.SingleInstance");
        let _mutex = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            log("another instance is running; exiting");
            return Ok(0);
        }
        log(format!("starting, mapping pedal to {combo}"));

        let status = setup::ensure_programmed(|firmware| {
            message_box(
                &format!(
                    "Foot Pedal Driver needs to reprogram your pedal ({firmware}) so it \
                     sends a spare key (F24) that this app turns into {combo}.\n\n\
                     While the app isn't running, the pedal will do nothing. Your current \
                     pedal setting is saved, and \"Restore pedal and quit\" in the tray \
                     menu puts it back.\n\nReprogram the pedal now?"
                ),
                true,
            )
        })?;
        log(format!("pedal status: {status:?}"));
        if status == Status::Declined {
            return Ok(0);
        }

        let remap = Remap::start(combo.clone())?;

        let status_text = match status {
            Status::Ready => format!("Pedal → {combo}"),
            _ => format!("Pedal not connected (→ {combo})"),
        };
        let menu = Menu::new();
        let info = MenuItem::new(&status_text, false, None);
        let restore = MenuItem::new("Restore pedal and quit", true, None);
        let quit = MenuItem::new("Quit", true, None);
        menu.append_items(&[&info, &PredefinedMenuItem::separator(), &restore, &quit])?;
        let _tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(format!("Foot Pedal Driver: {status_text}"))
            .with_icon(placeholder_icon()?)
            .build()?;

        let events = MenuEvent::receiver();
        let mut restore_on_exit = false;
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                if let Ok(event) = events.try_recv() {
                    if event.id == *quit.id() {
                        break;
                    }
                    if event.id == *restore.id() {
                        restore_on_exit = true;
                        break;
                    }
                }
            }
        }

        drop(remap); // releases any held key, then unhooks
        log("quitting");
        if restore_on_exit {
            match setup::restore() {
                Ok(msg) => message_box(&format!("Pedal restored ({msg})."), false),
                Err(e) => message_box(&format!("Couldn't restore the pedal:\n\n{e}"), false),
            };
        }
        Ok(0)
    }

    /// A filled circle, generated so the app needs no image assets yet.
    fn placeholder_icon() -> Result<tray_icon::Icon, tray_icon::BadIcon> {
        const N: u32 = 32;
        let mut rgba = Vec::with_capacity((N * N * 4) as usize);
        let c = (N as f32 - 1.0) / 2.0;
        for y in 0..N {
            for x in 0..N {
                let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
                let alpha = if d <= c { 255 } else { 0 };
                rgba.extend_from_slice(&[0x2E, 0x8B, 0x57, alpha]);
            }
        }
        tray_icon::Icon::from_rgba(rgba, N, N)
    }
}
