# RustAudio

An ultra-lightweight Windows audio output switcher written in pure Rust + Win32 APIs (no .NET, no WebView, no background polling).

Designed as a tiny alternative to SoundSwitch (~2–5 MB RAM, ~0% CPU at idle).

## Features

- **System tray icon** showing the current output type (headphones, speakers, display/HDMI, or generic) and device name on hover
- **Global hotkey** (`Ctrl + Alt + F11`) to cycle through active playback devices
- **Left-click** tray icon to switch to the next output device
- **Right-click** tray menu to pick any active device directly, toggle notifications, or exit
- **Switch notifications** via native Windows tray notifications (toggleable)
- **Event-driven updates** using `IMMNotificationClient` (icon updates automatically even if you switch output in Windows Settings)

## Build

Requires Rust on Windows:

```powershell
cargo build --release
```

The standalone binary will be at `target\release\RustAudio.exe`.

## License

MIT
