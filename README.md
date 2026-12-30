<img src="assets/icon.svg" width="64" height="64" alt="">

# foot-pedal-driver

A small Windows tray app, written in Rust, that makes a USB foot pedal act as any key or key combination. A tap is a
keypress, and holding the pedal holds the key.

It is for the single-pedal PCsensor FootSwitch, sold as iKKEGOL (USB `3553:B001`). It needs no kernel driver and no
admin rights.

**Status: in progress.** Remapping works with the real pedal. There is no installer or settings window yet, so the key is
chosen on the command line.

## How it works

1. The app programs the pedal to send F24, a key that hardly anything uses. It asks first and saves the pedal's original
   setting.
2. A low-level keyboard hook catches F24 before other programs get it.
3. The app sends your key instead, with the same press, hold and release.

While the app isn't running, the pedal does nothing useful. "Restore pedal and quit" in the tray menu puts the original
setting back.

## Use it

```powershell
foot-pedal-driver.exe                  # the pedal types 3
foot-pedal-driver.exe --key Ctrl+S     # the pedal presses Ctrl+S
foot-pedal-driver.exe --restore        # put the pedal's original setting back
```

## Build

With [Rust](https://rustup.rs), on Windows:

```sh
cargo build --release
```

Or on a Mac, with [cargo-xwin](https://github.com/rust-cross/cargo-xwin):

```sh
cargo xwin build --release --target x86_64-pc-windows-msvc
```

`cargo test` runs on both. It covers the parts that don't need Windows or a pedal.

## Still to come

- Tray icons for connected, disconnected and paused
- A window for choosing the key, and saved settings
- Reconnecting when the pedal is plugged back in
- Starting with Windows, and an installer

[REQUIREMENTS.md](REQUIREMENTS.md) has the full plan and what was learned about the pedal.

## Thanks

The pedal's protocol is documented by [Treadle](https://github.com/thekdence/treadle-footswitch), which builds on
[footswitch](https://github.com/rgerganov/footswitch).
