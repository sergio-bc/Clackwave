# Clackwave

**Mechanical keyboard sounds for Windows and Linux.**

Clackwave is a native desktop app, written in Rust, that plays mechanical
keyboard switch sounds system-wide while you type.

Version **1.2.1** · [github.com/sergio-bc/Clackwave](https://github.com/sergio-bc/Clackwave)

## Features

- **System-wide keyboard sounds** - every key you press plays a switch sound, in any application.
- **33 embedded sound packs** - 21 original Mechvibes packs plus 12 "Laptop ..." packs made from a CC0 MacBook Pro 2018 recording by khenshom (Freesound 565645).
- **Live on-screen keyboard** - press keys or click keycaps to play them, and "Hear preview" the current pack.
- **Three-page UI** - a sidebar with Home, Settings and About. Home holds the live keyboard and the sound pack grid; Settings has volume, pack selection, start with Windows, administrator mode and updates; About shows the version and a key-press counter.
- **Administrator mode (optional)** - relaunches Clackwave elevated so sounds also play when you type into elevated windows.
- **Tray-first on Windows** - Clackwave keeps running in the notification area.
- **In-app updates (Windows)** - Clackwave checks GitHub for a newer release at startup (at most once a day) and can install it from the Settings > Updates card, after verifying the download's SHA-256. The automatic check can be turned off there.
- **Native and lightweight** - Win32 + GDI+ UI and WASAPI audio on Windows; a pure-Rust X11 port on Linux (x11rb, XDG autostart, no GTK or Qt).

## Platforms

| Platform | Implementation |
|---|---|
| Windows | Native Win32 + GDI+ UI, WASAPI audio |
| Linux | Pure-Rust X11 port: X11 via x11rb, XDG autostart, no GTK or Qt |

## Usage

Run `Clackwave.exe` (on Linux, the `clackwave` binary). It lives in the tray on
Windows; choose a sound pack and type anywhere.

## Building from source (Windows)

Requirements:

- Rust 1.88+ with the GNU toolchain
- MinGW-w64 (`gcc`, `dlltool`, `windres`) on `PATH`

Scripts:

| Script | Purpose |
|---|---|
| `scripts\build-app.ps1` | Runs the tests and a release build, producing `dist\Clackwave.exe` |
| `scripts\build-installer.ps1` | Builds the Inno Setup 7 installer, `dist\Clackwave-1.2.1-Setup-x64.exe` |
| `scripts\build-resource.ps1` | Builds the icon and manifest resources |
| `scripts\build-packs.ps1` | Regenerates the embedded sound packs |

Tests: `cargo test --release` (35 tests).

## Sound packs and credits

The 21 original packs come from Mechvibes: 10 built-in recordings plus 11
community packs. The 12 "Laptop ..." packs are derived from a CC0 MacBook Pro
2018 typing recording by khenshom (Freesound 565645). See
[CREDITS.md](CREDITS.md) for per-pack credits, source links and licenses.

## License

Clackwave's code is MIT licensed - see [LICENSE](LICENSE). The sound packs have
their own licenses (CC BY 4.0, MIT and CC0); see [CREDITS.md](CREDITS.md) and
the `licenses/` folder for the full texts.

Clackwave is independent software and is not affiliated with Mechvibes or any
keyboard or switch manufacturer.
