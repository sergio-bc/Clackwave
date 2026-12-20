# Clackwave

**Mechanical keyboard sounds for Windows and Linux â€” low latency, tiny footprint, completely offline.**

Clackwave plays realistic mechanical-keyboard click sounds whenever you type in any Windows or
Linux application. It is a single small native Rust program (no Electron, no WebView2, no background
service, no network code, no account, no telemetry): Win32 + WASAPI + GDI+ on Windows, and
X11/XWayland + evdev/XInput2 + PulseAudio/ALSA on Linux.

Version **1.2.0**. The Windows build is fully tested on Windows 11. The Linux port is
cross-compiled from the same sources on the Windows host and passes static checks (ELF, package
layout, shell syntax), but **has not been run on a Linux machine yet** â€” see
[`HANDOFF.md`](HANDOFF.md) Â§12 and [`docs/README-linux.txt`](docs/README-linux.txt).

![Clackwave main window](docs/screenshot.png)

## Highlights

- **21 keyboard sound packs**, switchable with one click (the main list scrolls with the mouse
  wheel; the Linux window pages 8 packs at a time):
  - *Built-in Mechvibes recordings (CC BY 4.0)*: **Red Switch** (default), Blue Switch, Brown
    Switch, Black Switch, Black Switch ABS, Blue Switch PBT, Brown Switch ABS, Oreo Switch,
    Topre Purple, Crystal Purple.
  - *Community packs (CC BY 4.0 / MIT, credited in `CREDITS.md`)*: Creamy Legendary, Velvet Moss,
    Northern Tide, Verve68 HE, Aula F75 Reaper, ROG Azoth NX Snow, Apex Pro Mini OmniPoint,
    Attack Shark X68 HE, MAD60 HE, 50$ Plastic Keyboard, Clicky Perfect.
- **Every key sounds different**: 127 keys (104 standard + F13â€“F24 + international + media keys)
  each have their own press and release sound, and every pack has 127 unique press and 127 unique
  release waveforms. Keys with their own healthy recording are kept untouched; keys that share a
  recording upstream or that a pack does not define get small varispeed variants (0.06 % steps;
  within Â±1.32 % for the original six packs and up to Â±3.84 % in community packs that share only
  a few samples). Press-only community packs get a soft release sound derived from the press tail.
  Per-pack untouched/variant counts, release modes, authors and licenses are in `CREDITS.md`.
- **English and Spanish keyboards**: the on-screen keyboard shows English (US) or Spanish (Spain,
  ISO) legends â€” including Ã‘, Ã‡, Â¡, Â¿, Â´ Â¨, ` ^, AltGr and the extra `< >` key of the ISO layout.
  Choose Auto, English or EspaÃ±ol under "KEYBOARD LANGUAGE" in the sidebar (saved as
  `language=auto|english|spanish` in `settings.ini`); **Auto** follows your default keyboard, which
  on Windows is the default input language (`SystemParametersInfo(SPI_GETDEFAULTINPUTLANG)`) and on
  Linux the XKB default layout (`_XKB_RULES_NAMES`, then `XKB_DEFAULT_LAYOUT` and locale). Sounds
  are triggered by physical keys, so every layout sounds right; the setting changes the legends.
- **Low latency**: Raw Input on a dedicated thread, a lock-free ring buffer and a WASAPI
  shared-mode event-driven stream using `IAudioClient3` minimum periods (10 ms period, 22 ms buffer
  on the test PC). Measured keyboard-event â†’ audio-mix latency averages about 4.5â€“5.5 ms (max
  â‰ˆ10 ms) and the mix callback takes 20â€“60 Âµs; with the 22 ms shared-mode buffer queue, the sound
  starts roughly 27â€“32 ms after the key event on this PC. No human listening/latency test has been
  performed.
- **Follows the default audio device**: if Windows switches the default playback device
  (headphones, USB, Bluetooth, HDMI), Clackwave notices within about a second and reopens its
  stream on the new device; if a device disappears, playback resumes on the next default device.
- **Compact native footprint**: the standalone Windows exe embeds all 28 packs of pre-sliced PCM
  (about 46 MB; only the loaded pack is read at runtime), idle working set stays around 30 MB with
  0 ms idle CPU in a 10-second sample, and it imports only Windows system DLLs.
- **Live on-screen keyboard** (67 clickable keycaps; 68 in the Spanish ISO layout, which adds the
  `< >` key), preview button, live signal meter, animated pulse on every key press, dark UI drawn
  with GDI+ into a single back buffer.
- **Tray-first**: closing hides to the notification area and keeps playing; the tray menu can
  reopen, toggle sounds, or quit.
- **Ctrl+Alt+M** mutes/unmutes from anywhere.
- **Start with Windows** toggle (HKCU `Run`, starts hidden in the tray).
- **Privacy by design**: keys are used only to pick a sound and light the on-screen keyboard;
  nothing is stored, logged or sent unless you opt in to the diagnostic `--trace-file` QA switch
  (which records key IDs/timings only, never text). Software-injected keystrokes are ignored unless
  the test-only `--allow-injected` switch is used. Keys typed
  in elevated (administrator) windows and on the secure desktop cannot be seen by a normal-privilege
  app (Windows UIPI); the media keys work when the keyboard reports them as standard keys (most do).

## Download / install

The release artifacts live in `dist/`:

| File | Purpose |
|---|---|
| `dist/Clackwave.exe` | Standalone app (just run it; settings go to `%APPDATA%\Clackwave`) |
| `dist/Clackwave-1.2.0-Setup-x64.exe` | Windows installer (Inno Setup 7); installs to `D:\Program Files\Clackwave` by default when drive D: exists |
| `dist/Clackwave-1.2.0-portable-win64.zip` | Portable package: extract anywhere, run `Clackwave.exe`; settings are stored in `data\settings.ini` next to it |
| `dist/Clackwave-1.2.0-linux-x64.deb` | Linux installer package (Debian/Ubuntu/Mint; `sudo apt install ./Clackwave-1.2.0-linux-x64.deb`): `/usr/bin/clackwave`, menu entry, icon, docs and licences. **Cross-compiled, untested on Linux.** |
| `dist/Clackwave-1.2.0-linux-x64.tar.gz` | Portable Linux bundle: `clackwave` ELF, `install.sh` / `uninstall.sh` (per-user `~/.local` by default, `--system` for `/usr/local`, `--autostart`), desktop template, icon, README and licences. **Cross-compiled, untested on Linux.** |
| `dist/Clackwave-1.2.0-project.zip` | Complete portable development project (source incl. `src/linux`, tools, scripts, tests, research, docs, licenses, fonts, latest stable exe + installer + portable zip + Linux packages) |
| `dist/SHA256SUMS.txt` | SHA-256 checksums of the above (standard `sha256sum` format) |

The Windows user guide is [`docs/README.txt`](docs/README.txt) (also shipped inside the installer and
the portable ZIP); the Linux guide is [`docs/README-linux.txt`](docs/README-linux.txt) (shipped in the
Linux bundle and `.deb`). Sound credits are in [`CREDITS.md`](CREDITS.md).

## Repository layout

| Folder | Contents |
|---|---|
| `src/` | Application source (Rust). Windows: `audio.rs` (WASAPI engine), `input.rs` (Raw Input), `ui.rs` (Win32/GDI+ UI), `gfx.rs` (GDI+ bindings), `tray.rs`, `win.rs`, `selftest.rs`. Shared: `packs.rs`, `keys.rs` (Raw Input + evdev tables), `layout.rs` (English/Spanish layouts and keyboard-language detection), `ring.rs`, `config.rs`, `trace.rs`, `main.rs`. Linux (`src/linux/`): `audio.rs` (PulseAudio/ALSA via `dlopen`), `input.rs` (evdev reader + XInput2 fallback state), `ui.rs` (X11 window + event loop), `render.rs` (software renderer with embedded DejaVu fonts), `selftest.rs`, `platform.rs` |
| `tools/packgen/` | Build-time pack generator: reads pinned Mechvibes built-in recordings and community zip packs (Ogg Vorbis / WAV), slices/levels/varispeeds, derives soft releases for press-only packs, writes `.clackpack` files and the build report |
| `assets/packs/` | Generated `.clackpack` packs (embedded into the exe at compile time) |
| `assets/icons/`, `assets/win/`, `assets/fonts/` | App icon (`.ico`/`.png`), Windows resource script, manifest, prebuilt `app_res.o`, `gdiplus.def`; DejaVu Sans fonts (embedded in the Linux binary only) and their licence |
| `assets/licenses/`, `licenses/` | CC BY 4.0 text (upstream Mechvibes sound-pack license), MIT and Apache-2.0 texts, third-party crate notices for Windows and Linux crates (`THIRD-PARTY-NOTICES.txt`), DejaVu font licence |
| `config/` | `keys.txt` (127-key registry), `packs.json` (21-pack metadata, authors, licenses, source ids/checksums) |
| `scripts/` | Build, pack and installer automation (`build-app.ps1`, `build-installer.ps1`, `package.ps1`, ...) |
| `tests/` | QA automation (`ui_smoke.ps1`, `ui_probe.ps1`, `send_keys.ps1`, `capture_window.ps1`) |
| `research/` | Saved research documents 01â€“05 |
| `docs/` | User README, installer notes, UI screenshot |
| `logs/` | `pack-build-report.json` plus build/test logs (logs are disposable) |
| `build/` | Cargo target directory (disposable) |
| `temp/` | Temporary files, upstream source cache, packgen target (disposable) |
| `dist/` | Final release artifacts |

## Building from source

Requirements on the development PC (Windows 10/11 x64):

- Rust (stable, tested with 1.100.1, `x86_64-pc-windows-gnu` toolchain) with `cargo`.
  The app depends only on the `windows-sys` and `windows` crates (see `Cargo.toml`/`Cargo.lock`).
  On the original PC the toolchain lives entirely on D: (`D:\Tools\rust`, `D:\Tools\w64devkit-sfx`);
  `scripts\rust-env.ps1` sets those variables automatically when present.
- Optional: `w64devkit` (`windres.exe`) only if you want to rebuild `assets\win\app_res.o`
  (icon + manifest + version info). The prebuilt object is already in the project.
- Optional: Inno Setup 7 (`ISCC.exe`) to build the installer; on the original PC:
  `D:\Tools\InnoSetup7\ISCC.exe`.

```powershell
# from the project root
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-app.ps1        # cargo test + cargo build + dist\Clackwave.exe
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-installer.ps1  # dist\Clackwave-1.2.0-Setup-x64.exe
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package.ps1          # portable zip + project zip + SHA256SUMS.txt
```

Other scripts:

- `scripts\fetch_packs.ps1` â€” re-download the pinned Mechvibes source files into
  `temp\upstream\` with SHA-256 verification: the built-in CC BY 4.0 recordings from GitHub and the
  community packs (CC BY 4.0 / MIT) listed in `config\packs.json` from the Mechvibes catalog
  (the catalog site is behind Cloudflare, so a browser download may be needed; the script checks
  the pinned SHA-256 either way). Only needed to regenerate packs.
- `scripts\build-packs.ps1` â€” run `tools\packgen` to regenerate `assets\packs\*.clackpack`,
  `src\generated_packs.rs` and `logs\pack-build-report.json`.
- `scripts\build-resource.ps1` â€” compile `assets\win\app.rc` with `windres`.
- `scripts\make_icon.py` â€” regenerate the app icon (pure Python stdlib).
- `scripts\build-linux.ps1` â€” cross-compile the native Linux port (`x86_64-unknown-linux-gnu`,
  glibc 2.28, linked with Zig 0.13.0 via `D:\Tools\zig\zigcc.exe`) and build
  `dist\Clackwave-1.2.0-linux-x64.deb` + `dist\Clackwave-1.2.0-linux-x64.tar.gz` with
  `scripts/linux/make_packages.py` (pure Python, deterministic). Requires `rustup target add x86_64-unknown-linux-gnu`
  and Zig 0.13.0 (see `HANDOFF.md` Â§12).
- `tests\verify_linux_bundle.ps1` â€” static validation of the Linux artifacts (archive structure,
  ELF headers/interpreter/dependencies with `llvm-readobj`, `bash -n` and `--help` with MSYS2 bash,
  checksums). It cannot run the Linux binary.

## Testing

- **Unit tests:** `cargo test --release` (35 tests: keys, Windows input mapping, evdev `KEY_*` table,
  language setting and Spanish keycap labels, XKB rules-name parsing, Linux locale heuristics,
  ring buffer, resampler, pack parsing, per-pack waveform uniqueness for all 28 packs, level
  bounds, mixer, config, XDG base resolution, audio format/output layouts, and the Linux UI's
  software renderer with the embedded DejaVu fonts).
- **Engine self-test (real WASAPI + Raw Input):**
  `Clackwave.exe --selftest --report logs\selftest.json` (add `--allow-injected` for the
  SendInput â†’ Raw Input phase). Exits 0 on pass, 1 on failure, 2 when no output device exists.
- **UI smoke test (real window, clicks, SendInput, tray):**
  `powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui_smoke.ps1 -Exe dist\Clackwave.exe -Report logs\ui-smoke.json`
  (18 checks, including switching the keyboard language Auto/English/EspaÃ±ol and restoring a
  minimized window from the tray).
- **One-shot suite:** `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify.ps1`
  runs unit tests, standalone selftest, standalone UI smoke, installer test and portable ZIP test.
- **Manual listening checklist** and the complete verification record: see [`HANDOFF.md`](HANDOFF.md).

## Credits & license

- Keyboard sounds: **Keyboard sounds from Mechvibes (https://mechvibes.com)** â€” ten built-in packs
  recorded by Hai Nguyen, licensed **CC BY 4.0**; plus eleven community sound packs from the
  Mechvibes catalog (authors 502, Morg, a1. â˜†, l7, Yaman, xevly, eatyourfood1 and NERF MAN) under
  **CC BY 4.0** or **MIT**. Recordings were modified for Clackwave (sliced per key, trimmed and
  loudness-leveled, tuned per-key variants, soft derived releases for press-only packs). See
  [`CREDITS.md`](CREDITS.md) for per-pack credits, source links, licenses and changes.
- Clackwave code, UI and tools: **MIT License** (see [`LICENSE`](LICENSE)).
- Open-source Rust crates linked into the app (`windows`, `windows-sys` and helper crates on Windows;
  `x11rb`, `fontdue`, `libc` and their transitive crates on Linux) are listed with license texts in
  [`licenses/THIRD-PARTY-NOTICES.txt`](licenses/THIRD-PARTY-NOTICES.txt).
- The Linux build embeds the **DejaVu Sans** fonts under the DejaVu Fonts License
  ([`licenses/DejaVu-Fonts-License.txt`](licenses/DejaVu-Fonts-License.txt)).
- Not affiliated with or endorsed by Mechvibes, robolab.io (MechaKeys), community pack authors or
  any keyboard/switch manufacturer.
