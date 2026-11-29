<p align="center"><img src="assets/tock.png" width="128" alt="Tock icon"></p>

# Tock

Mechanical keyboard sounds for Windows, synthesized live. There are no recordings: every click and thock is built from damped sines and filtered noise when the app starts.

**[Download Tock.exe](https://github.com/AYAAN7t8/tock/releases/latest)** for Windows 10 and Windows 11, 64-bit. There's nothing to install: download the file and run it.

<p align="center"><img src="assets/screenshot.png" width="640" alt="The Tock window: switch sets on the left, volume, tone and toggles on the right, over a translucent acrylic background"></p>

Tock is a Windows port of [Thock](https://github.com/rashcasm/thock), a macOS menu bar app by rashcasm.

- **13 switch sets**: Thock, Silk, Marble (linear) · Pebble, Cocoa (tactile) · Bluebird, Spring, Typewriter (clicky) · Scissor, Felt (quiet) · Bubble, Marimba, Retro (playful)
- Separate press and release sounds, plus heavier ones for space, Enter, Backspace, Tab and Shift
- Spatial audio: keys on the left play on the left
- Optional mouse-click sounds
- Goes softer or silent when another app is using the mic (calls)
- **Ctrl+Alt+Shift+K** turns sound on or off from anywhere
- Live words per minute and a daily key count (key presses only, never the text)

## Light on resources

- About **5 MB of private RAM** (~20 MB working set) and ~0% CPU when idle
- A single ~500 KB `.exe` with no runtime or installer
- A native window drawn with GDI+ (no web view, no UI framework) and a tray icon
- Translucent acrylic background on Windows 11; a solid background on Windows 10
- Sounds are stored as 16-bit, and only the selected switch is kept in memory

## Use

Open `Tock.exe` to show the Tock window. Pick a switch (you hear a sample), then set volume, tone and the toggles. Closing the window keeps Tock running in the tray. Left-click the tray icon to reopen the window, or right-click it for a quick menu.

Settings are saved in `%APPDATA%\Tock\settings.txt`. **Launch at login** starts Tock in the tray without opening the window.

> The exe isn't code-signed, so Windows SmartScreen may show "Windows protected your PC" the first time. Click **More info → Run anyway**.

## Build

Requires Rust. The MinGW toolchain needs no Visual Studio:

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu --profile minimal
$env:CARGO_TARGET_DIR = "$env:USERPROFILE\.tock-build"   # keep the path short
cargo +stable-x86_64-pc-windows-gnu build --release
cargo +stable-x86_64-pc-windows-gnu test --release
```

The MSVC toolchain works too if you have Visual Studio Build Tools. `python tools/make_icon.py` redraws the icon (`assets/`) using only the standard library.

## Limits

- Windows doesn't send key presses from apps running as administrator to a normal app, so those keys stay silent unless Tock also runs as admin.
- Spatial panning assumes a US keyboard layout. Other layouts still make sound.

## Contributing

Pull requests, forks and remixes are welcome: change whatever you like.

## License

[MIT](LICENSE). Sound design, switch profiles and features come from [Thock](https://github.com/rashcasm/thock) by rashcasm.
