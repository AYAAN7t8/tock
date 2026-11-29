<p align="center"><img src="assets/thock.png" width="128" alt="Thock icon"></p>

# Thock for Windows

Mechanical keyboard sounds for Windows, synthesized live. There are no recordings: every click and thock is built from damped sines and filtered noise when the app starts.

This is a Windows port of [rashcasm/thock](https://github.com/rashcasm/thock), a macOS menu bar app. It uses the same 13 switches and the same sound design.

- **13 switch sets**: Thock, Silk, Marble (linear) · Pebble, Cocoa (tactile) · Bluebird, Spring, Typewriter (clicky) · Scissor, Felt (quiet) · Bubble, Marimba, Retro (playful)
- Separate press and release sounds, plus heavier ones for space, Enter, Backspace, Tab and Shift
- Spatial audio: keys on the left play on the left
- Optional mouse-click sounds
- Goes softer or silent when another app is using the mic (calls)
- **Ctrl+Alt+Shift+K** turns sound on or off from anywhere
- Live words per minute and a daily key count (key presses only, never the text)

## Light on resources

- About **3 MB of private RAM** (~18 MB working set) and ~0% CPU when idle
- A single ~500 KB `.exe` with no runtime or installer
- A native window drawn with plain GDI (no web view, no UI framework) and a tray icon
- Sounds are stored as 16-bit, and only the selected switch is kept in memory

## Use

Open `Thock.exe` to show the Thock window. Pick a switch (you hear a sample), then set volume, tone and the toggles. Closing the window keeps Thock running in the tray. Left-click the tray icon to reopen the window, or right-click it for a quick menu.

Settings are saved in `%APPDATA%\Thock\settings.txt`. **Launch at login** starts Thock in the tray without opening the window.

## Build

Requires Rust. The MinGW toolchain needs no Visual Studio:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\.thock-build"   # keep the path short
cargo +stable-x86_64-pc-windows-gnu build --release
cargo +stable-x86_64-pc-windows-gnu test --release
```

The MSVC toolchain works too if you have Visual Studio Build Tools. `python tools/make_icon.py` redraws the icon (`assets/`) using only the standard library.

## Limits

- Windows doesn't send key presses from apps running as administrator to a normal app, so those keys stay silent unless Thock also runs as admin.
- Spatial panning assumes a US keyboard layout. Other layouts still make sound.

## Credits

The sound design, switch profiles and features come from [Thock](https://github.com/rashcasm/thock) by rashcasm. This repository is an independent Windows port.
