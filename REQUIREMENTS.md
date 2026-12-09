# Foot Pedal Driver: Requirements

A small Windows system-tray app, written in Rust, that turns an iKKEGOL USB foot pedal into a key the user can remap. Pressing the pedal acts exactly like pressing whatever key the user picked: a tap is a keypress, and holding it holds the key.

Status: draft v0.2 (2026-12-09). All open questions are answered (see section 9).

---

## 1. Background and the main technical constraint

**Target device (confirmed on the test machine, 2026-12-09):** PCsensor "FootSwitch" (sold as iKKEGOL), single pedal, USB **`3553:B001`**, rev 0100, no serial number. It is a composite device with two interfaces:

| Interface / collection | Windows driver | Usage page : usage | In / Out (bytes, incl. report ID) |
|---|---|---|---|
| MI_00 COL01 | Keyboard (kbdhid) | `0x0001:0x0006` Keyboard | 9 / 2 |
| MI_00 COL02 | HIDClass (hidserv) | `0x000C:0x0001` Consumer Control | 4 / 0 |
| MI_00 COL03 | Mouse (mouhid) | `0x0001:0x0002` Mouse | 5 / 0 |
| **MI_01** | HIDClass (generic) | `0x0001:0x0000` (Generic Desktop, undefined) | **9 / 9** |

MI_00 is what the pedal uses for normal output: it can act as a keyboard, send media keys, or act as a mouse. **MI_01 is the configuration channel**: one 8-byte input report and one 8-byte output report. It is *not* a `0xFF00` vendor page, so the app must find it by **interface number (MI_01)**, not by usage page. Windows doesn't claim it as a keyboard or mouse, so user mode should be able to open it for read/write; the spike (milestone 1) must confirm this.

**Spike findings (2026-12-09):**
- Firmware ID `FS2007U1SW_V5.7`. The config channel opens for read/write as a standard user, and the Treadle protocol's read commands work. The firmware has **3 slots**; reading slot 4 or higher returns filler (`39 E3 …`), not settings.
- Slots: 1 = `A` (hold), **2 = type `0x0A`, bytes `08 0A 02 00 00 00 00 00`**, 3 = `C` (hold). Every slot fires on press.
- Raw Input shows the pedal actually types **`3`** (scan `0x04`, VK `0x33`), on `MI_00&Col01`. No PC software remaps it. ElfKey (since uninstalled) most likely programmed it.
- **Write test confirmed: the single pedal is slot 2.** With `08 01 00 73 …` (F24, hold) written there, every press arrived as F24 (scan `0x76`, VK `0x87`) from the pedal. Holding it produced Windows auto-repeat key-downs, which FR-11 relies on. Writing `08 0A 02 00 …` back restored the `3` exactly. With type `0x0A`, the firmware itself repeats the key (down/up every ~261 ms while held; the user confirms it always typed `333…` when held). The layout of that type is still undocumented.
- **The trigger block must be written back at its full length.** It reads back as 15 entries (`10 01 01 …`). Writing only 3 entries (as Treadle does for 3-slot models) shrinks the stored block to `04 01 01 01`. Slots still fire on press, but the stored bytes are no longer what they were.
- **Implication for FR-3/FR-4:** before first programming, save the slot's original bytes (and the trigger block) to config, then restore exactly those bytes, rather than a guessed "factory" key.
- Test machine has **HidHide** as an upper filter on MI_01. It didn't block access, but if it ever hides the pedal, the app can't program it; detect this and report it clearly.
- Test machine has **Riot Vanguard**; games it protects may ignore injected keys (section 5).

On Windows, keyboard and mouse HID collections are **opened exclusively by the OS**. A user-mode app can't read their input reports directly through `hidapi`. So the app can't just read the raw pedal and block what it types. The approach is:

1. **Program the pedal** (through MI_01, which user mode *can* open) to send a **sentinel key** nobody uses, `F24` by default.
2. **Intercept the sentinel** with a low-level keyboard hook (`WH_KEYBOARD_LL`), swallow it, and send the user's chosen key with `SendInput`.
3. Optionally, use **Raw Input** (`RIDEV_INPUTSINK`) to confirm the sentinel really came from the pedal's device handle.

This means no kernel driver, no admin rights, and no Interception-style filter driver. The app is a **background tray app** that must be running for the remap to work (decision Q1).

---

## 2. Scope

**In scope (v1)**
- Windows 10 (22H2) and Windows 11, x64.
- The single-pedal PCsensor/iKKEGOL FootSwitch `3553:B001`.
- Mapping the pedal to one key or one key combination.
- A system-tray UI for status and configuration.
- A per-user Windows installer.

**Out of scope (v1)**
- macOS and Linux as runtime targets (macOS is the *development* platform only).
- ARM64 Windows.
- Double/triple-pedal models, multiple pedal units at once, and other vendors' pedals. Keep device IDs in a table so adding them later is easy.
- Writing the mapped key into the pedal's own memory as a standalone mode (no app needed).
- Kernel-mode drivers, and code signing (the installer and exe ship unsigned in v1; see section 5).
- Macros or key sequences, per-application profiles, mouse-button or text-string output. Could come in v2.

---

## 3. Functional requirements

### 3.1 Device handling
| ID | Requirement |
|----|-------------|
| FR-1 | Find the pedal by USB VID/PID (`3553:B001`, from a built-in table) and locate its MI_01 configuration interface. |
| FR-2 | Handle hot-plug: notice when the pedal is plugged in or unplugged while the app is running (`WM_DEVICECHANGE` / `RegisterDeviceNotification`). Reconnect within 2 s without the user doing anything. |
| FR-3 | When the pedal connects and isn't already programmed to send the sentinel key, program it. The first time, ask the user first and explain that the pedal will then only work while the app is running. |
| FR-4 | "Restore factory key" (tray menu) reprograms the pedal back to a normal key so it works without the app. The uninstaller offers to do this too (FR-43). |

### 3.2 Key mapping and output
| ID | Requirement |
|----|-------------|
| FR-10 | **Behaves like a real key.** Pedal down sends key-down, pedal up sends key-up. A quick tap gives a normal keypress, and holding the pedal holds the key. |
| FR-11 | **Auto-repeat:** while the pedal is held, Windows repeats the sentinel key-down at the user's keyboard repeat delay and rate. Forward each repeat as a repeated key-down of the mapped key, so holding the pedal repeats exactly like holding a keyboard key. Modifier keys in a combo are pressed once and not repeated. |
| FR-12 | **Fast taps never drop:** every pedal press produces exactly one key-down and one key-up, in order, even when the release comes within a few milliseconds of the press. |
| FR-13 | A mapping can be any virtual key (letters, digits, F1–F23, arrows, navigation keys, numpad, media keys, Space/Enter/Esc/Tab, and so on), optionally with modifiers (Ctrl, Shift, Alt, Win). |
| FR-14 | Output uses `SendInput` with scan codes where they exist, so games and apps that read scan codes work too. |
| FR-15 | The sentinel keystroke never reaches the foreground app. |
| FR-16 | The app never sends its own injected keys back through its own hook: ignore events with the `LLKHF_INJECTED` flag. |
| FR-17 | **Pause:** while paused, the pedal does nothing. The sentinel is still swallowed so stray F24s don't leak through. |
| FR-18 | **No stuck keys:** if the app quits, pauses or changes the mapping while the pedal is held, send key-up for every key it is holding first. |

### 3.3 System tray UI
| ID | Requirement |
|----|-------------|
| FR-20 | The app runs only as a tray icon, with no taskbar button and no console window (`#![windows_subsystem = "windows"]`). |
| FR-21 | The tray icon shows three states: **connected**, **disconnected**, **paused**. The tooltip shows the state and the current mapping. |
| FR-22 | The tray menu (right-click) has:<br>• Status line (read-only), e.g. "FootSwitch – connected"<br>• "Key: Ctrl+S…", which opens the key-capture dialog<br>• Pause / Resume<br>• Start with Windows (checkbox)<br>• Open config folder<br>• Reprogram pedal / Restore factory key<br>• About / version<br>• Quit |
| FR-23 | **Key-capture dialog:** a small window that says "Press the key or combo you want…". It records the next key or combo, shows it, and has Save, Cancel and Clear buttons. |
| FR-24 | Left-clicking the tray icon toggles Pause. |
| FR-25 | A short notification (toast or balloon) appears when the pedal connects or disconnects. It can be turned off. |

### 3.4 Configuration and lifecycle
| ID | Requirement |
|----|-------------|
| FR-30 | Settings are stored in `%APPDATA%\foot-pedal-driver\config.toml`, which a person can read and edit. Changes made through the UI take effect immediately. |
| FR-31 | Edits made by hand to the config file are picked up when the file changes. |
| FR-32 | If the config is invalid, fall back to defaults, log the error and show a notification. Never crash. |
| FR-33 | "Start with Windows" writes or removes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. No admin rights needed. |
| FR-34 | Only one instance runs at a time (named mutex). Starting a second copy does nothing. |
| FR-35 | Log to a rolling file at `%LOCALAPPDATA%\foot-pedal-driver\logs\`. The log level can be set in config. |

Example config:
```toml
sentinel_key = "F24"
paused = false
notifications = true
log_level = "info"

[mapping]
key = "S"
modifiers = ["Ctrl"]
```

### 3.5 Installer
| ID | Requirement |
|----|-------------|
| FR-40 | Ship a single `FootPedalDriver-Setup-<version>.exe` installer built with **NSIS**. `makensis` runs on macOS, so the installer is built on the Mac along with the app (NFR-8). |
| FR-41 | **Per-user install, no admin prompt:** install to `%LOCALAPPDATA%\Programs\FootPedalDriver\`, add a Start Menu shortcut, and register in Settings → Apps through `HKCU\...\Uninstall`. |
| FR-42 | The final installer page has "Start with Windows" (checked by default) and "Launch now" options. |
| FR-43 | **Uninstaller:** quit the running app, remove the Run key, shortcuts and program files, and offer to (a) restore the pedal's factory key and (b) delete settings and logs. |
| FR-44 | **Upgrades:** running a newer installer over an existing install quits the running app, replaces the files, keeps the user's settings and relaunches the app. |

---

## 4. Non-functional requirements

| ID | Requirement |
|----|-------------|
| NFR-1 | **Latency:** under 5 ms added between the sentinel arriving and the mapped key being sent. |
| NFR-2 | **Idle cost:** about 0% CPU (event-driven, no polling loops) and under 15 MB of working memory. |
| NFR-3 | **Footprint:** the app is one statically linked `.exe` under 5 MB with no extra DLLs; the installer is under 5 MB. |
| NFR-4 | **Privileges:** installs and runs as a standard user. No admin and no drivers. |
| NFR-5 | **Robustness:** the LL hook callback must return quickly. Windows silently removes hooks that time out (`LowLevelHooksTimeout`, about 300 ms to 1 s), so do no I/O or locking in the callback; pass work to another thread. Re-install the hook if Windows removes it. |
| NFR-6 | **Privacy:** the hook only looks at the sentinel key. It never logs or stores any other keystrokes. |
| NFR-7 | **Code quality:** stable Rust (MSRV pinned in `rust-toolchain.toml`), `cargo clippy -D warnings`, `cargo fmt`. Keep `unsafe` confined to the Win32 FFI modules. |
| NFR-8 | **Build:** all development and builds happen on macOS. The app cross-compiles to `x86_64-pc-windows-msvc` with `cargo xwin build --release`, and the installer is built with `makensis`. The Windows machine is used only to run and test the installer and app with the real pedal. Platform-independent logic (config parsing, key-name tables, the press/repeat/release state machine) is unit-tested natively on macOS with `cargo test`. |

---

## 5. Known platform limitations (document, don't fix)

- **UIPI:** a standard-user process can't inject keys into **elevated** windows (admin apps, Task Manager). The pedal won't work while one of those has focus.
- **Secure desktop:** the pedal won't work on the lock screen, at UAC prompts or at Ctrl+Alt+Del.
- **Some anti-cheat games** ignore or flag injected input.
- **App not running:** once programmed, the pedal sends F24, which does nothing on its own. If the app is quit or uninstalled without restoring the factory key, the pedal appears dead.
- **Unsigned builds:** Windows SmartScreen will warn when the installer is first run ("More info → Run anyway").

---

## 6. Suggested tech stack

| Concern | Crate / tool |
|---|---|
| Win32 APIs (hooks, SendInput, Raw Input, device notifications, registry) | `windows` (windows-rs) |
| Tray icon + menu | `tray-icon` + `muda` |
| Event loop / small capture window | raw Win32 message loop (or `winit`) |
| Pedal programming over MI_01 | `hidapi` |
| Config | `serde` + `toml`; `notify` for file watching |
| Paths | `directories` |
| Logging | `tracing` + `tracing-appender` |
| Errors | `anyhow` / `thiserror` |
| Cross-compile | `cargo-xwin`, target `x86_64-pc-windows-msvc` |
| Installer | NSIS (`makensis`, from Homebrew) |

Suggested module layout: `main.rs` (message loop) · `tray.rs` · `hook.rs` (LL hook + SendInput) · `device.rs` (discovery, hot-plug) · `pedal_proto.rs` (programming protocol) · `config.rs` · `keys.rs` (key name ↔ VK/scan code) · `remap.rs` (platform-independent press/repeat/release state machine) · `installer/` (NSIS script).

---

## 7. Acceptance criteria

1. On a fresh Windows 11 machine without admin rights, the installer runs without an admin prompt. Afterwards the app is in the Start Menu and in Settings → Apps, and its tray icon is showing.
2. Plugging in the pedal switches the icon to connected within 2 s.
3. With the pedal mapped to `Ctrl+S` in Notepad, a tap saves the file once, and no stray `F24` or factory character appears.
4. Mapped to `A`: 20 rapid taps type exactly 20 `a`s. Holding the pedal in Notepad types `a`, pauses, then repeats at the same delay and rate as holding `A` on the keyboard, and stops as soon as the pedal is released.
5. Mapped to `Shift`: holding the pedal while typing produces capital letters. Releasing the pedal stops it.
6. Unplugging and replugging the pedal 10 times in a row needs no restart.
7. Pause stops all output. Resume brings it back.
8. Quitting the app while the pedal is held leaves no key stuck.
9. After a reboot with "Start with Windows" on, the app is running and the mapping is unchanged.
10. Installing a newer version over the old one keeps the mapping. Uninstalling with "restore factory key" leaves the pedal typing its factory key again, with no files or registry entries left behind (except settings, if the user chose to keep them).
11. Idle for 1 hour: CPU about 0% and memory under 15 MB.

---

## 8. Milestones

1. ✅ **Spike** (done 2026-12-09; see section 1 findings): confirm MI_01 of `3553:B001` opens for read/write from user mode, and work out the programming protocol for this PID. The open-source [`footswitch`](https://github.com/rgerganov/footswitch) project documents the protocol for several PCsensor IDs; check whether it covers `3553:B001` or whether the newer protocol differs. Also set up the Mac cross-compile toolchain (`cargo-xwin`, Windows target) and get a "hello world" tray exe running on the Windows machine.
2. ✅ **Core** (done 2026-12-09): program the sentinel key, add the LL hook and SendInput remapping with tap, hold and auto-repeat, with a hard-coded mapping. Live test: 107 pedal downs / 42 ups → exactly 107 / 42 injected keys, 0–4 ms added latency (one 13 ms outlier), holds repeat at the Windows rate (~500 ms delay, then ~90 ms). Open items: working set measured 17.8 MB vs the 15 MB target (NFR-2); F24 suppression not independently verified (a hook installed later sees F24 before ours does).
3. **Tray:** icon states, menu, pause, quit.
4. **Config + capture dialog:** persistence and the key-capture window.
5. **Polish:** hot-plug, autostart, notifications, logging, restore factory key.
6. **Installer:** NSIS script, per-user install, upgrade and uninstall, README.

---

## 9. Decisions

| # | Question | Decision (2026-12-09) |
|---|---|---|
| Q1 | Background app, or write the key into the pedal's memory and exit? | **Background tray app.** |
| Q2 | Exact model and VID/PID? | PCsensor FootSwitch `3553:B001`, config channel on MI_01 (section 1). |
| Q3 | How many pedals? | **One.** Single-pedal support only in v1. |
| Q4 | Tap or hold? | **Behave like a normal key:** mostly used for taps, but holding must hold and auto-repeat (FR-10 to FR-12). |
| Q5 | Installer or portable exe? | **Installer** (per-user NSIS, section 3.5). |
