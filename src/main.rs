//! Foot Pedal Driver tray app. Milestone 1: a placeholder tray icon with a Quit item,
//! to prove the macOS → Windows cross-compiled build runs.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("foot-pedal-driver only runs on Windows.");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use tray_icon::TrayIconBuilder;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, MSG, TranslateMessage,
    };

    let menu = Menu::new();
    let quit = MenuItem::new("Quit", true, None);
    menu.append(&quit)?;

    let _tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Foot Pedal Driver")
        .with_icon(placeholder_icon()?)
        .build()?;

    let events = MenuEvent::receiver();
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if let Ok(event) = events.try_recv()
                && event.id == *quit.id()
            {
                break;
            }
        }
    }
    Ok(())
}

/// A filled circle, generated so milestone 1 needs no image assets.
#[cfg(windows)]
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
