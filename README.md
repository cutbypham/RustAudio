# RustAudio

<img src="assets/rustaudio.png" width="96" alt="RustAudio icon" />

An ultra-lightweight Windows audio output switcher written in pure Rust + Win32 APIs (no .NET, no WebView, no background polling).

Designed as a tiny alternative to SoundSwitch (~2–5 MB RAM, ~0% CPU at idle).

## Features

- **System tray icon** showing the current output type (headphones, speakers, display/HDMI, or generic) and device name on hover
- **Global hotkey** (default `Ctrl + Alt + F11`, customizable in `%APPDATA%\RustAudio\config.ini`) to cycle through active playback devices
- **Left-click** tray icon to switch to the next output device
- **Right-click** tray menu to pick any active device directly, change notification position, edit/reload config, check for updates, or exit
- **Switch notifications** via a custom 1-second dark floating toast (7 positions: top/bottom left/center/right + center, toggleable)
- **Auto-updater** via GitHub Releases (native WinHTTP, zero extra crates)
- **Event-driven updates** using `IMMNotificationClient` (icon updates automatically even if you switch output in Windows Settings)

## Install

Download `RustAudio-Setup.exe` (installer) or `RustAudio.exe` (portable) from the [latest release](https://github.com/cutbypham/RustAudio/releases/latest).

## Build

Requires Rust on Windows:

```powershell
cargo build --release
```

The standalone binary will be at `target\release\RustAudio.exe`.

## License

MIT
