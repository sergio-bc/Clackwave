# Clackwave - Handoff Document

| Item | Detail |
|---|---|
| **Project** | Clackwave - mechanical keyboard sounds for Windows and Linux |
| **Version** | **1.2.1** (`Cargo.toml`, `src\win.rs`, `src\linux\platform.rs`, `assets\win\app.rc`, `assets\win\app.manifest`, `scripts\installer\Clackwave.iss`, `scripts\linux\install.sh` and `uninstall.sh` all say 1.2.1; the release workflow enforces it) |
| **Repository** | <https://github.com/sergio-bc/Clackwave> - current work on branch `feature/linux-installer-updater` (**not yet merged** into `main`), tagged **v1.2.1**; release page <https://github.com/sergio-bc/Clackwave/releases/tag/v1.2.1> |
| **Workspace on this PC** | `C:\Users\timie\Projects\Clackwave` (second computer, **only a C: drive**); the older copy at `C:\Users\timie\Documents\AI\Clackwave` is stale - do not work there |
| **Workspace on the original PC** | `D:\AI\Custom Mechakeys` (machine-specific; see §8) |
| **Status** | 1.2.1 builds and unit tests pass on Windows. The Windows in-app updater, the release workflow and the Linux installer packaging live on `feature/linux-installer-updater`; Linux `.deb`/`.tar.gz` packages were built and statically checked. The **live update flow, the GitHub Actions workflow and the Linux binary on real Linux are unverified** (see §11). |

This document is written so that a fresh AI session with no prior conversation can continue the project. Read `MEMORY.md` first (it is the short, current working memory) and use this file for the detailed state, environment and history. Update both at the end of every work round.

---

## 1. Objective and what Clackwave is

The user asked for a **native desktop app** that plays mechanical-keyboard switch sounds **system-wide** while typing, with:

1. Multiple selectable sound packs (initially a Red Switch pack).
2. A distinct sound for every key, with realistic press and release strokes.
3. No perceptible delay.
4. Minimal CPU, RAM and install size.
5. A Windows app plus a real installer, and later a **native Linux port + installer**.
6. Spanish keyboard support and a large library of packs (follow-up requests).
7. A redesigned, polished GUI and an optional administrator mode (1.2.x requests).

Clackwave is now a single native Rust program - no Electron, no WebView2, no background service, no account, no telemetry; the only network access is the optional update check:

- **Windows backend:** Win32 window + GDI+ custom-drawn UI, WASAPI shared-mode audio, Raw Input keyboard listener, tray icon.
- **Linux port:** pure-Rust X11 UI (`x11rb`, software framebuffer + `fontdue` text), evdev keyboard reader with XInput2 fallback, PulseAudio/ALSA through `dlopen` - no GTK/Qt.

It lives in the notification area on Windows, plays a press and a release sound for every key in any application, and stores its settings in a plain-text `settings.ini`.

## 2. Current version and status

**v1.2.1** is the current release (tagged `v1.2.1` on GitHub; v1.2.0 and older releases are superseded). The 1.2.x line brought:

- The **redesigned GUI** - sidebar with Home / Settings / About, live keyboard, pack grid, preview (§3.2).
- **Administrator mode** - optional elevated relaunch so sounds also play in elevated windows (§3.3).
- **Start with Windows** via a highest-privilege logon task when elevated, HKCU Run otherwise (§3.4).
- **12 new "Laptop ..." packs** (33 total) made from a CC0 MacBook Pro recording (§3.1).
- **Headless rendering** (`--shot`) for screenshots and UI inspection without a window (§3.5).
- **The Windows in-app updater** (branch `feature/linux-installer-updater`, not yet merged) - startup check, Settings > Updates card and a SHA-256-verified silent update (§3.11).

### 2.1 Verified in this session (2026-12-21, second PC, only C:)

| Check | Result |
|---|---|
| `cargo check` | OK |
| `cargo test --release` | **35 passed, 0 failed** (`logs\cargo-test.log`) |
| Headless shots | Home, Settings and About rendered with `--shot` to `temp\shot-home.png`, `temp\shot-settings.png`, `temp\shot-about.png` (no window shown); Home was visually inspected, Settings and About rendered successfully (file sizes checked) |
| `scripts\build-app.ps1` | Produced `dist\Clackwave.exe`, **70,086,656 bytes (66.84 MiB)**, FileVersion 1.2.1 |
| `scripts\build-installer.ps1` | Produced `dist\Clackwave-1.2.1-Setup-x64.exe`, **41,274,487 bytes (39.36 MiB)** |

### 2.2 Not verified for 1.2.1

- `tests\ui_smoke.ps1` (GUI smoke suite) - **not yet run for 1.2.1**; it needs no other Clackwave instance running (single-instance mutex).
- `tests\verify_installer.ps1` and `tests\verify_portable.ps1` - not run in this session (no portable ZIP exists yet, and installer tests should only run on a machine where installs are acceptable).
- Full `scripts\verify.ps1` suite, portable ZIP and project ZIP - not produced for 1.2.1 in this workspace (the Linux packages now exist - see §2.3).
- Linux runtime - never tested on a real Linux machine.
- A human listening test of the audio.

### 2.3 Updater and Linux packaging (2026-12-23, branch `feature/linux-installer-updater`)

- **Windows in-app updater** (new in 1.2.1, not yet merged): startup check with a 24 h throttle, the Settings > Updates card and a SHA-256-verified silent install - see §3.11.
- **Release tooling:** `scripts\make-update-manifest.ps1` generates `updates.json`; `.github\workflows\release.yml` builds the Windows and Linux artifacts, enforces one version across the project and publishes the release with `updates.json` and `.sha256` sidecars - see §3.10 and §13.
- **Linux packages built on this C:-only PC** with `scripts\build-linux.ps1` (Zig cross linker, glibc 2.28): `dist\Clackwave-1.2.1-linux-x64.deb` and `dist\Clackwave-1.2.1-linux-x64.tar.gz`. The package checks passed **52/52** and the highest required GLIBC symbol version is **2.28**. Sizes and SHA-256: see `dist\SHA256SUMS.txt` (the packages are rebuilt often). The Linux binary was still never executed on real Linux.
- `scripts\linux\install.sh` / `uninstall.sh` now say **1.2.1**.

## 3. Implemented features (v1.2.1)

### 3.1 Sound packs - 33 embedded packs

All packs are pre-sliced PCM `.clackpack` files embedded into the executable (`assets\packs\`, **33 files, 66.21 MiB / 69.4 MB** in total).

- **21 original Mechvibes packs** (CC BY 4.0 / MIT, credited in `CREDITS.md`):
  - 10 built-in recordings by Hai Nguyen (`hainguyents13/mechvibes`, pinned commit `f2866faed9836fccb21fc3bb0b88977c5e8e67ba`): Red Switch (default), Blue Switch, Brown Switch, Black Switch, Topre Purple, Crystal Purple, Black Switch ABS, Blue Switch PBT, Brown Switch ABS, Oreo Switch.
  - 11 community packs from the Mechvibes catalog: Creamy Legendary, Velvet Moss, Northern Tide, Verve68 HE, Aula F75 Reaper, ROG Azoth NX Snow, Apex Pro Mini OmniPoint, Attack Shark X68 HE, MAD60 HE, 50$ Plastic Keyboard, Clicky Perfect.
- **12 "Laptop ..." packs** derived from a **CC0 MacBook Pro 2018 typing recording by khenshom** (Freesound sound 565645, <https://freesound.org/s/565645/>): Laptop Scissor, Laptop Thin, Laptop Butterfly, Laptop Deep Thock, Laptop Quiet, Laptop Crisp, Laptop Warm, Laptop Heavy, Laptop Tappy, Laptop Muted, Laptop Bright, Laptop Clacky. Eleven are filtered/gain/trim variants of the same source clips.

Technical properties (exercised by the passing test suite):

- **127-key registry** (`config\keys.txt`): 104 standard keys + F13-F24 + international keys + 7 media keys. Every pack has 127 unique press and 127 unique release waveforms (the per-pack uniqueness test iterates all packs and passed for 33). Keys with an exclusive healthy recording are untouched; shared/missing keys get deterministic family-matched varispeed variants (0.06 % pitch+duration steps; the historical spread is ±1.32 % for the original six packs and up to ±3.84 % in partial packs - see `CREDITS.md` for the current 33-pack numbers); press-only packs get a soft release derived from the press tail.
- `.clackpack` format: 24-byte header (`CLKPK01\0`, version 1, 44100 Hz, 127 keys), 127 x 24-byte directory, i16 LE mono PCM; resampled once at load to 48 kHz.
- Provenance (source id, revision, SHA-256, page URL) is pinned in `config\packs.json`; per-pack credits are in `CREDITS.md`; the build report is `logs\pack-build-report.json`.

### 3.2 User interface - the 1.2.x redesign

One custom-drawn Win32 window (GDI+ into a 32-bpp DIB back buffer, dark theme, DWM dark titlebar), with a fixed neutral accent colour: switching packs never re-themes the interface.

- **Sidebar:** brand (logo, "Clackwave", "Mechanical keyboard sounds") and three navigation entries: **Home**, **Settings**, **About**.
- **Home:** title/subtitle, "Now playing" hero (pack artwork, name, kind/material pills, description, unique-key stats, live signal bars, **Hear preview**), the **live on-screen keyboard** (clickable keycaps, live press highlight, English US and Spanish ISO legends), and the **All sound packs** grid (3 columns, scrollable, "Loaded" badge).
- **Settings:** Master volume slider, **Keyboard language** (Auto / English / Español), **Start with Windows** toggle, the ENGINE status card (Listening/Muted, buffer and period, key map, output format, input mode), the **Administrator mode** card with a **Restart as administrator** button and the **Updates** card (§3.11).
- **About:** app card (logo, name, version, key-press counter), the "Stays on this PC" privacy card, and **Quit Clackwave**. There is intentionally **no credits UI**.
- Tray-first on Windows: closing hides to the tray and keeps playing (one-time hint); quit from the tray menu or the About page.
- The old 1.1.0 layout (sidebar volume/language controls, modal credits) has been replaced. `docs\screenshot.png` now shows the 1.2.1 UI (regenerated from a headless render).

### 3.3 Administrator mode

- Optional card on the **Settings** page plus `Target::Elevate` in the UI.
- "Restart as administrator" calls `win::restart_elevated`, i.e. `ShellExecuteW` with the **"runas"** verb, passing **`--elevated-relaunch`**.
- The process manifest deliberately stays **`asInvoker`**. A `highestAvailable` manifest made `cargo test` fail with **OS error 740**, and it would also change how the app starts normally.
- The elevated child **waits for the previous instance's single-instance mutex** instead of asking the old instance to show a window; this is why the app no longer vanishes during the handover.
- Why it exists: Raw Input/UIPI cannot hear keys typed into elevated windows (Task Manager, admin cmd/PowerShell) while Clackwave runs at normal privilege.
- Related fix: `ChangeWindowMessageFilterEx` lets a non-elevated launch (e.g. the taskbar pin) post the show message to an elevated instance.

### 3.4 Start with Windows

- `win::set_autostart` prefers a **logon scheduled task** (`schtasks /Create /SC ONLOGON /RL HIGHEST`) so the app starts elevated when administrator mode is in use.
- Creating that task needs elevation; without it the app falls back to the per-user **HKCU Run** value (`"<exe>" --background`).
- The toggle is on the Settings page. Enabling the task migrates away from the old Run value so the app never starts twice; disabling deletes the task (best effort) and always clears the Run value.
- `--background` starts hidden in the tray.

### 3.5 Headless rendering (`--shot`)

```powershell
clackwave.exe --shot <file.png> [--shot-page home|settings|about|credits]
```

- Renders one frame offscreen to a PNG and exits; **no window is shown**, no tray icon, no input listener. Headless renders bypass the single-instance guard on purpose.
- Use **`Start-Process -Wait`** (the `&` call operator intermittently loses the saved file) and **one shot per process**.
- Verified this session for `home`, `settings` and `about`.

### 3.6 Self-test mode

```powershell
clackwave.exe --selftest [--report <file.json>] [--allow-injected]
```

- Opens audio and the input path without a window, pushes direct ring events (12 down + 12 up), plays previews, switches pack, checks mute, starts the Raw Input listener and - with `--allow-injected` - exercises OS SendInput injection.
- Exit code **0** = pass, **2** = no audio output device, **1** = a check failed; a bad command line also exits 2. The JSON report uses `overall_pass`, `audio.*`, `timing.*`, `input.*` keys (`scripts\verify.ps1` parses it).

### 3.7 Audio and input engine (core engine from the 1.x line)

- Dedicated audio thread with MMCSS "Pro Audio" priority, WASAPI shared event-driven stream, `IAudioClient3::InitializeSharedAudioStream` at the device minimum period with a classic fallback, lock-free SPSC ring from the Raw Input thread, 64-voice mixer, soft clip, quadratic master gain.
- Follows the Windows default output device (endpoint checked roughly every 900 ms; reopens on change; retries after stream errors).
- Raw Input listener on its own thread (hidden window, `RIDEV_INPUTSINK`, auto-repeat suppressed, injected keys ignored unless `--allow-injected`), Ctrl+Alt+M mute hotkey, UI key highlighting via posted messages.
- Historical measurements from the original test PC (1.0.0/1.1.0 rounds, **not re-measured for 1.2.1**): 48 kHz stereo float, 480-frame (10 ms) period, 1056-frame (22 ms) buffer, trigger-to-mix average ~4.5-5.5 ms, max ~10 ms, mix callback 20-60 µs; roughly 27-32 ms until the sound starts once the shared-mode buffer queue is included. No human latency-perception test was done.

### 3.8 Settings, data folder and CLI

- `settings.ini` (plain text, atomic tmp+replace writes): `version=1`, `pack`, `volume`, `muted`, `start_with_windows`, `close_hint_shown`, `language=auto|english|spanish`, `key_presses`, plus the updater keys `last_update_check` (unix time of the last successful check), `dismissed_version` (version skipped in the update modal) and `auto_update_check` (on by default).
- Data folder priority: `--data-dir` > `<exe folder>\data` when `portable.flag` sits next to the exe > `%APPDATA%\Clackwave` (Linux: `$XDG_CONFIG_HOME/Clackwave` or `~/.config/Clackwave`).
- CLI: `--version`, `--help`, `--background`, `--data-dir <dir>`, `--trace-file <file>`, `--selftest [--report <file>]`, `--allow-injected`, `--shot <file> [--shot-page <name>]`, `--check-update [--report <file>]`, `--update-url <url>`, `--no-update-check`, and the internal `--elevated-relaunch`.

### 3.9 Linux port (present, never run on Linux)

`src\linux\`: `audio.rs` (PulseAudio/ALSA via `dlopen`, same mixer), `input.rs` (evdev + XInput2 fallback), `ui.rs` (X11 window, software UI), `render.rs` (Canvas + embedded DejaVu fonts), `selftest.rs`, `platform.rs` (compiled as `crate::win` on Linux; XDG autostart). It shares the same packs, key registry and settings code. Linux installers: `scripts\linux\install.sh` / `uninstall.sh`, `.deb` and `.tar.gz` builders. **Static checks only in the past; no Linux runtime has ever executed it** - see §11.

### 3.10 Packaging

- `dist\Clackwave.exe` - standalone app.
- `dist\Clackwave-1.2.1-Setup-x64.exe` - Inno Setup 7 installer (`scripts\installer\Clackwave.iss`): admin by default with `/CURRENTUSER` override, x64, Windows 10 1809+, default dir `D:\Program Files\Clackwave` (admin) or `D:\Clackwave` (non-admin) when D: exists, otherwise `{autopf}\Clackwave` or `%LOCALAPPDATA%\Programs\Clackwave`, politely closes a running Clackwave before replacing files, keeps user settings on uninstall, post-install launch uses `runasoriginaluser`.
- `scripts\package.ps1` - portable ZIP, project ZIP and `SHA256SUMS.txt` (not yet run for 1.2.1 here; `dist\SHA256SUMS.txt` currently covers the exe and the Linux packages).
- `scripts\build-linux.ps1` - Linux ELF + `.deb` + `.tar.gz` (Zig cross linker, glibc 2.28). It works on this PC without a D: drive: Zig 0.17.1 and Python 3.12 are installed with winget and found automatically (a `D:\Tools\zig` layout is still used when D: exists).
- `scripts\make-update-manifest.ps1` - builds `updates.json` (version, notes, page, `windows`/`linux` URL + SHA-256 + size) from the dist artifacts.
- `.github\workflows\release.yml` - on a `v*` tag: version guard across all version files, Windows build (Inno Setup) and Linux build (Zig glibc 2.28), then a GitHub release with the Setup, `.deb`, `.tar.gz`, `updates.json` and `.sha256` sidecars, followed by a re-download verification.

### 3.11 In-app updater (Windows, new in 1.2.1)

- **Startup check:** on Windows the app checks for updates shortly after startup, at most once every **24 h** (the time of the last successful check is persisted as `last_update_check`). `--no-update-check` disables the automatic check for the session; the Settings toggle disables it permanently.
- **Manifest:** <https://github.com/sergio-bc/Clackwave/releases/latest/download/updates.json> - `{version, notes, page, windows:{url,sha256,size}, linux:{url,sha256,size}}`. GitHub API parsing exists only for tests/tools; the app itself uses this manifest.
- **Settings > Updates card:** status line, **Check now**, **Update now** when an update can be installed, and the **Check for updates automatically** toggle (settings key `auto_update_check`, on by default, persisted).
- **Update modal:** **Later**, **Skip this version** (stored in `dismissed_version`) or **Update now**.
- **Install:** the downloaded installer is written to `%TEMP%`, its **SHA-256 is verified against the manifest** before it runs, and it is launched **directly (never through `cmd.exe`)** with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP- /LAUNCH=1` plus `/CURRENTUSER` or `/ALLUSERS` (matching the existing install) and `/DIR=<current exe folder>`. The **installer** closes Clackwave (not the app itself) and its `[Run]` entry starts the new version again when `/LAUNCH=1` (`UpdateLaunchRequested` in `Clackwave.iss`).
- **CLI:** `--check-update` (exit **0** = up to date, **2** = update available, **1** = check failed; `--report <file>` writes the result), `--update-url <url>` (use another manifest), `--no-update-check` (no automatic check this session).
- **Pending update marker:** if the installer closed the app but the install failed, the next start warns about it.
- **Linux has no automatic update check yet:** `--no-update-check` is accepted for compatibility and the Linux help text says so; Linux users update from the release `.deb`/`.tar.gz`.

## 4. Important decisions

| Topic | Decision | Why |
|---|---|---|
| Name | **Clackwave** | "Clacksmith" already exists as a macOS app. |
| Stack | Native Rust; Win32 + GDI+ + WASAPI on Windows; pure-Rust X11 + evdev + Pulse/ALSA on Linux | Minimal footprint, no Electron/WebView; offline except the optional update check. |
| Credits UI | **No credits UI in the About page** in the 1.2.x design; credits live in `CREDITS.md` and `licenses\` | The redesigned reference UI keeps the app chrome minimal. |
| Pack storage | **Packs embedded in the exe** (33 `.clackpack`, 66.21 MiB / 69.4 MB) with `include_bytes!` | One portable executable, no runtime decoders, fast load. Only the loaded pack is read at runtime. |
| 33 packs | 21 original Mechvibes packs + 12 laptop packs from the CC0 MacBook recording | User asked for many packs; only properly licensed sources were used. |
| Laptop packs | One CC0 recording, filtered/gain/trim variants, all clearly labelled "Laptop ..." | Cheap, legally clean variety with a real laptop character. |
| Per-key uniqueness | 127-key registry, varispeed variants for shared/missing keys, derived releases for press-only packs | Every key has a press and release waveform without fabricating recordings. |
| GDI+ linking | **Static `vendor\libgdiplus.a`** generated with `dlltool` from `assets\win\gdiplus.def`, linked by `build.rs` | The rust-mingw sysroot has no GDI+ import library. |
| Manifest / admin mode | Stay **`asInvoker`**; elevate on request with `ShellExecute "runas"` + `--elevated-relaunch` | `highestAvailable` broke `cargo test` (OS error 740) and normal startup; the handover keeps the app alive. |
| Start with Windows | Scheduled task `/RL HIGHEST` when elevated, HKCU Run fallback otherwise | Admin mode should also autostart elevated, but a non-elevated toggle must still work. |
| Tray-first | Close hides to tray; quit from tray/About | "Always on" typing sounds without losing playback. |
| Settings | Plain-text `settings.ini`, atomic writes, portable flag support | Transparent, portable and upgrade/uninstall safe. |
| Installer | Inno Setup 7, D:-first default only when D: exists, `runasoriginaluser` launch | Matches the original PC's D:-drive rule while staying usable on a C:-only PC. |
| Linux | Native port, cross-compiled on Windows | The user explicitly chose "native Linux port + installer"; no Linux runtime was available to test it. |
| Updates | Windows in-app updater from `updates.json` on the latest GitHub release; Linux updates stay manual (`.deb`/`.tar.gz`) | Users get fixes without hunting for installers; the Linux port has no update UI yet. |
| Update trust | SHA-256 from the same manifest as the download URL; no Authenticode or independent signature | No code-signing certificate is available; the manifest is served over HTTPS from GitHub. |
| Silent update install | Setup runs with `/LAUNCH=1`; the installer closes Clackwave and the `[Run]` entry restarts it | Avoids a half-closed app and two instances fighting over the files. |

## 5. Fixed errors and hard-won gotchas (do not repeat)

1. **`WM_ERASEBKGND` catch-all (critical UI bug).** A match arm used a constant that was not imported; Rust treated it as a fresh catch-all binding and silently swallowed every later window message (mouse, timers, close). Watch for "unreachable pattern" / non-snake-case "variable" warnings and import every constant used as a pattern.
2. **GNU toolchain / `dlltool`.** rust-mingw's bundled `dlltool.exe` is not usable here; MinGW-w64's `dlltool`/`windres`/`gcc` must be on PATH (see §7). `vendor\libgdiplus.a` is regenerated with `dlltool -d gdiplus.def -l libgdiplus.a -k`.
3. **`highestAvailable` manifest breaks tests.** With it, `cargo test` fails with OS error 740 (requires elevation). The manifest stays `asInvoker`; elevation is only the explicit relaunch.
4. **Elevated handover.** The elevated child must wait for the old instance's mutex (`--elevated-relaunch`); otherwise the old instance exits and the app appears to close. Also allow the show message through UIPI (`ChangeWindowMessageFilterEx`) so the taskbar pin works while elevated.
5. **Headless shots.** Use `Start-Process -Wait`; the `&` operator intermittently loses the saved PNG. One shot per process.
6. **Every exe copy must be refreshed after a rebuild:** `dist\Clackwave.exe` is the taskbar-pin copy, plus any installed copy. If the running instance is elevated, a normal shell cannot replace `dist\Clackwave.exe` - use a UAC-approved helper. Restart the running instance so no stale version is left.
7. **PowerShell 5.1 with native tools.** `$ErrorActionPreference='Stop'` turns stderr into a terminating error; scripts wrap native calls (temporarily `Continue`) and restore it afterwards. `rust-env.ps1` must not change the caller's preference.
8. **`Start-Process -ArgumentList` quoting.** Array elements are joined with spaces without quoting - pass one pre-quoted string when a path contains spaces. `-ArgumentList ''` throws; branch when there are no extra arguments.
9. **Do not run two `cargo`, two builds, two UI smoke tests or two selftests at once.** They fight over the Cargo lock, or two selftests hear each other's SendInput keys and report inflated counts.
10. **Fat LTO builds need ~1-2 GB free RAM** and are single-threaded. A running `Clackwave.exe` locks `dist\Clackwave.exe`, so close it before rebuilding.
11. **Selftest JSON schema:** keys are `overall_pass`, `audio.sample_rate_hz`, `audio.buffer_latency_ms`, `audio.wasapi_shared_low_latency`, `timing.trigger_to_mix_avg_us`, `input.os_injection_status`, ... - not `pass`. `verify.ps1` parses these.
12. **Inno Setup 7 notes:** the installer finds the running app by window class `ClackwaveMainWindow` and posts the tray-quit command, waiting up to 6 s; there is no `AppMutex` and `CloseApplications=no`. `/NOICONS` in a silent install does not suppress `[Icons]` entries.
13. **Pack count assumptions:** tests must use `PACK_INFOS.len()` / `pack_count()`, never a hard-coded count (a 1.1.0 test assumed 6).
14. **Community pack sourcing:** only CC BY 4.0 / MIT / CC0 catalog entries are reusable; Mechvibes downloads sit behind Cloudflare, so `fetch_packs.ps1` may need manual downloads. Save/print JSON and docs as UTF-8 (non-ASCII author names break the cp1252 console).
15. **Version bumps touch many files:** `src\win.rs`, `src\linux\platform.rs`, `assets\win\app.rc`, `assets\win\app.manifest`, `Cargo.toml`/`Cargo.lock`, `scripts\installer\Clackwave.iss`, `scripts\build-installer.ps1`, Linux scripts, installer/portable tests, docs and `README.md`/`CREDITS.md`/`docs\HANDOFF.md`. `scripts\verify.ps1` and `scripts\package.ps1` read the version from `src\win.rs`; the UI uses `APP_VERSION`. Rebuild `assets\win\app_res.o` afterwards.
16. **Research is never deleted.** Keep `research\` and `logs\pack-build-report.json` in the project.

## 6. Verification evidence

### 6.1 This session (2026-12-21, second PC with only C:)

- `cargo check` - OK.
- `cargo test --release` - **35 passed; 0 failed** (`logs\cargo-test.log`, last line: `test result: ok. 35 passed; ...`). This covers the Windows engine tests, evdev key mapping, layout/Spanish labels, XKB parsing, config/XDG resolution, ring buffer, resampler, pack parsing and 33-pack header checks, per-pack unique waveforms, mixer/gain, and the software-renderer tests.
- `--shot` renders - `temp\shot-home.png`, `temp\shot-settings.png`, `temp\shot-about.png`; Home visually inspected (Blue Switch loaded, Spanish ISO keyboard, pack grid); Settings and About rendered successfully (file sizes checked).
- `scripts\build-app.ps1` - `dist\Clackwave.exe`, 70,086,656 bytes, FileVersion/ProductVersion 1.2.1, ProductName Clackwave.
- `scripts\build-installer.ps1` - `dist\Clackwave-1.2.1-Setup-x64.exe`, 41,274,487 bytes.

Everything else below about tests/audio is **historical** and must be re-run for 1.2.1 before being claimed again.

### 6.2 Historical evidence (1.1.0 and earlier rounds, original PC - not re-run for 1.2.1)

- The 1.1.0 round passed the full suite: 35 unit tests, engine selftest, UI smoke (the then-current 18 checks), installer test 14/14, portable ZIP test 8/8, and the Linux bundle static checks (22 PowerShell + 52 Python checks). Reports from that era are in `logs\` (some were overwritten by this session's logs).
- The Linux ELF and packages were cross-compiled and statically inspected, but never executed.

### 6.3 Untested areas

See §11. In short: the 1.2.1 GUI smoke suite, 1.2.1 installer/portable artifacts, everything Linux at runtime, a human listening test, and latency re-measurement on 1.2.1.

### 6.4 Evidence added on 2026-12-23 (updater and Linux packages)

- Linux bundle/package verification: **52/52 checks passed**; the highest required GLIBC symbol version is **2.28**.
- `dist\Clackwave-1.2.1-linux-x64.deb` and `dist\Clackwave-1.2.1-linux-x64.tar.gz` were produced by `scripts\build-linux.ps1` on this C:-only PC (sizes and SHA-256: see `dist\SHA256SUMS.txt`).
- **Not verified:** the live update flow (it needs a public release with `updates.json`), the GitHub Actions release workflow, and running the Linux binary on real Linux.

## 7. Environment setup - this second computer (no D: drive)

This PC has **only C:**. Nothing needs a D: drive; `scripts\rust-env.ps1` now guards every `D:\Tools` probe with `[System.IO.Directory]::Exists('D:\')`, so the D:-specific overrides are skipped automatically.

- **Workspace:** `C:\Users\timie\Projects\Clackwave`. The old copy at `C:\Users\timie\Documents\AI\Clackwave` is stale - do not work there.
- **Rust:** installed with rustup under `C:\Users\timie\.cargo` (and `C:\Users\timie\.rustup`). Default toolchain `stable-x86_64-pc-windows-gnu`; **rustc 1.100.1** (verified). `cargo`/`rustc` live in `C:\Users\timie\.cargo\bin`.
- **MinGW-w64:** WinLibs POSIX UCRT installed with winget at
  `C:\Users\timie\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin`
  (provides `gcc`, `dlltool`, `windres`). **Add that folder to PATH before building** if `cargo` complains:
  ```powershell
  $env:PATH = 'C:\Users\timie\AppData\Local\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin;' + $env:PATH
  ```
- **Inno Setup 7:** installed per-user at `C:\Users\timie\AppData\Local\Programs\Inno Setup 7\ISCC.exe`; pass `-Iscc` to `scripts\build-installer.ps1`.
- **Zig:** **0.17.1** installed with winget (`winget install zig.zig`) for the Linux cross build; `scripts\build-linux.ps1` finds `zig.exe` under `%LOCALAPPDATA%\Microsoft\WinGet\Packages` (or set `CLACKWAVE_ZIG_EXE`).
- **Python 3:** **Python 3.12** installed with winget for the Linux packaging scripts (`scripts\linux\*.py`, `scripts\make_icon.py`). `scripts\build-linux.ps1` finds it under `%LOCALAPPDATA%\Programs\Python`.
- Cargo target directory is `build\cargo-target` (`.cargo\config.toml`). Temporary files can stay in the normal user temp folder; do not point TEMP at `D:\Temp` here.

## 8. Original development PC layout (machine-specific - the other computer)

Documented for completeness; **do not try to recreate it on the C:-only PC**:

- Workspace: `D:\AI\Custom Mechakeys`.
- Rust: rustup + cargo/rustc 1.100.1 (`stable-x86_64-pc-windows-gnu`) with `CARGO_HOME=D:\Tools\rust\cargo`, `RUSTUP_HOME=D:\Tools\rust\rustup`.
- MinGW helpers: w64devkit at `D:\Tools\w64devkit-sfx\w64devkit`.
- Inno Setup 7: `D:\Tools\InnoSetup7`.
- Zig (Linux cross-build): `D:\Tools\zig`.
- MSYS2 bash (Linux script syntax checks): `D:\AI\tools\msys64`.
- Temp: `D:\Temp`. GitHub CLI: `D:\Tools\gh\gh.exe`.
- Rule on that PC: everything (files, builds, caches, tests, logs) stays on **D:**. That rule is why the scripts contain D: candidates; they are simply skipped when D: does not exist.

## 9. Build, test and debug commands

From the project root (`C:\Users\timie\Projects\Clackwave`):

```powershell
# Unit tests / plain build
cargo test --release
cargo build --release

# Full Windows build pipeline (tests + release build + dist\Clackwave.exe)
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-app.ps1
# add -SkipTests or -NoDist if needed

# Installer (Inno Setup 7; pass -Iscc when it is not in a default location)
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-installer.ps1 -Iscc "C:\Users\timie\AppData\Local\Programs\Inno Setup 7\ISCC.exe"

# Portable ZIP + project ZIP + SHA256SUMS.txt
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package.ps1

# Full automated verification against the existing dist\ artifacts
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify.ps1

# Linux cross-build (Zig cross linker; works with or without a D: drive)
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-linux.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File tests\verify_linux_bundle.ps1
```

Manual app-level checks:

```powershell
.\dist\Clackwave.exe --version
.\dist\Clackwave.exe --selftest --allow-injected --report logs\selftest.json
.\dist\Clackwave.exe --check-update --report logs\update-check.json   # exit 0 up to date, 2 update available, 1 failed

# Headless screenshots - Start-Process -Wait, ONE shot per process
Start-Process -FilePath .\dist\Clackwave.exe -ArgumentList '--shot', 'temp\shot-home.png' -Wait
Start-Process -FilePath .\dist\Clackwave.exe -ArgumentList '--shot', 'temp\shot-settings.png', '--shot-page', 'settings' -Wait
Start-Process -FilePath .\dist\Clackwave.exe -ArgumentList '--shot', 'temp\shot-about.png', '--shot-page', 'about' -Wait

# GUI smoke / installer / portable tests
powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui_smoke.ps1 -Exe dist\Clackwave.exe -Report logs\ui-smoke.json
powershell -NoProfile -ExecutionPolicy Bypass -File tests\verify_installer.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File tests\verify_portable.ps1
```

Regenerating assets (optional; network only for upstream packs):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\fetch_packs.ps1   # downloads pinned upstream sources to temp\upstream
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-packs.ps1   # rebuilds assets\packs\*.clackpack, src\generated_packs.rs, logs\pack-build-report.json
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-resource.ps1 # windres -> assets\win\app_res.o
python -B scripts\make_icon.py                                                 # assets\icons\app.ico / app.png
```

## 10. Troubleshooting

- **`cargo` fails in `dlltool`/`ld` (GNU toolchain):** the MinGW-w64 `bin` folder is not on PATH. Add the WinLibs path from §7 (on the original PC: `D:\Tools\w64devkit-sfx\w64devkit\bin`).
- **`libgdiplus` not found at link time:** `vendor\libgdiplus.a` must exist relative to `build.rs`; regenerate it from `assets\win\gdiplus.def` with `dlltool -d gdiplus.def -l libgdiplus.a -k`.
- **Linker warning `.rsrc merge failure: multiple non-default manifests`:** this is a **warning only** - the resource object already contains the app manifest, and the link still succeeds. Do not "fix" it by removing the manifest.
- **`ISCC.exe was not found`:** install Inno Setup 7 and pass `-Iscc <full path>` (the script only probes default locations).
- **No D: drive:** never set `TEMP`/`TMP` to `D:\Temp`; `rust-env.ps1` already skips D: paths. If a script hard-codes D:, fix the script instead of creating a fake drive.
- **Selftest exit 2:** no audio output device (or a bad command line); exit 1 means a check failed - read the JSON `failures`.
- **UI smoke says "A Clackwave window ... already open":** quit the running Clackwave from the tray first (single-instance mutex).
- **Headless shot file missing:** use `Start-Process -Wait`, one shot per process, and quote paths that contain spaces.
- **Installer cannot replace files:** a Clackwave instance is still running; Setup asks it to quit and waits up to 6 s, otherwise quit it yourself.
- **Build seems stalled:** check free RAM and other `cargo`/`rustc` processes; fat LTO is slow and single-threaded. Do not start a second build.
- **`dist\Clackwave.exe` is locked:** close the running app (tray Quit) before rebuilding; an elevated instance needs an elevated helper to replace the pin copy.

## 11. Known limitations and unresolved issues

### Current (1.2.1)

- **GUI smoke suite not run for 1.2.1.** `tests\ui_smoke.ps1` has to run with no other Clackwave instance open; it was written for the previous UI generation and may need updates for the 1.2.x redesign.
- **Linux port never run on real Linux.** It was cross-compiled and statically checked in earlier rounds (ELF/glibc/dependencies, `bash -n`, `--help`, package layout), but no X server, audio stack, evdev device or `dpkg` install has ever executed it. Expect possible runtime bugs in FFI struct layouts, X11 event handling, evdev ioctls and audio pacing. The Linux-only modules are compile-checked only on Windows.
- **Documentation repaired in this session.** `README.md`, `docs\README.txt` (previously corrupted), `CREDITS.md` (now 1.2.1 / 33 packs), `docs\INSTALL_NOTES.txt`, `docs\README-linux.txt` and `docs\screenshot.png` (regenerated from a 1.2.1 `--shot`) are up to date; re-check them after future changes.
- **`src\linux\platform.rs` version drift was fixed in this session** (`APP_VERSION` was 1.1.0, now 1.2.1). Any version bump must update both `src\win.rs` and `src\linux\platform.rs`; `build-linux.ps1` checks they agree.
- **No human listening test** - audio correctness is verified programmatically (rendered voices, non-zero buffers, peak caps, timing), but subjective sound quality across 33 packs has not been judged by ear. Test at moderate volume, never full volume.
- **Unsigned binaries:** no code-signing certificate; SmartScreen may warn on other PCs ("More info - Run anyway"). No antivirus scan was run.
- **Windows 10 1809+ x64 only.** ARM64 and 32-bit Windows are unsupported. `IAudioClient3` is used when present with a classic fallback that was never exercised.
- **Default output device only** (shared mode): no device picker; device-change handling exists but is not covered by an automated test. Exclusive mode/ASIO are not used; Bluetooth latency cannot be removed.
- **Latency figures are historical** (from the original PC) and include no human perception test. Re-measure on 1.2.1 if latency is claimed again.
- **Injected input is ignored by default.** Software-generated keystrokes (IME, automation, remote desktop) do not trigger sounds unless the test-only `--allow-injected` is used. Raw Input cannot see the secure desktop; administrator mode is the workaround for elevated windows.
- **Media/special keys** work only when the keyboard reports them on the standard keyboard collection. Pause (E1), NumLock and media-key mappings are unit/synthetic-tested, not hardware-tested. On layouts where AltGr is Ctrl+Alt, AltGr+M toggles sounds and swallows that character.
- **Spanish layout changes legends only** (labels and the ISO on-screen row); it does not change which sound a physical key plays. **Auto** follows the OS default input language, not the focused window; the Auto-to-Spanish path was not tested end-to-end on a Spanish-default machine, and Linux XKB detection is untested.
- **Tray/Explorer restart:** `TaskbarCreated` re-adds the icon, but a real Explorer restart was never exercised; the tray menu is exercised through posted messages, not a physical right-click.
- **Single-instance edge cases:** if an elevated instance starts first, a normal-privilege launch may fail to open the mutex (`ERROR_ACCESS_DENIED`) and continues without single-instance protection. The elevated-first path is untested.
- **Per-account autostart cleanup:** uninstall removes the Run value only for the account that runs the uninstall.
- **Accessibility:** the UI is one custom-drawn canvas - no UI Automation/MSAA tree, no screen-reader labels, no Tab navigation.
- **No pack import/editor and no per-app profiles.** Adding a pack requires `config\packs.json` + upstream source + packgen + rebuild.
- **High-DPI/multi-monitor** is DPI-scaled and handles `WM_DPICHANGED`, but was only tested at 100 % on a single 1920x1080 display.
- **Installer wizard / desktop-icon task** were automated silently; the interactive wizard was not clicked through. The admin per-machine install default was not exercised in this session.
- **Toolchain coverage:** only `x86_64-pc-windows-gnu` was built/tested; `-msvc` is plausible but unverified.
- **In-app updater (Windows only, new in 1.2.1):**
  - **Release blocker - the repository/release must be publicly readable.** On 2026-12-23 an anonymous request to the release download returned **404**, so the updater cannot download anything until the GitHub repository is public (or the releases are publicly readable). The owner must resolve this.
  - **`updates.json` must be attached to the v1.2.1 release** (generate it with `scripts\make-update-manifest.ps1`); without it every update check fails.
  - **The live update flow is unverified** (check -> download -> SHA-256 -> installer -> relaunch); it was not exercised against a published release.
  - **Linux has no automatic update check**; Linux users update from the release `.deb`/`.tar.gz`.
  - **Trust model:** the SHA-256 comes from the same manifest as the URL (HTTPS from GitHub); there is no Authenticode or independent signature, so a compromised release or manifest would not be detected.
  - **Residual TOCTOU:** the installer in `%TEMP%` is hashed first and launched by path afterwards; a local attacker could swap the file in between.
  - **The GitHub Actions release workflow is unverified** - it has never run.
- **1.2.1 distribution in this workspace:** `dist\` has the exe, the two Linux packages and `SHA256SUMS.txt`; the Setup exe, portable ZIP and project ZIP are not present right now, so there is no 1.2.1 USB-transfer package yet.

### Linux port specifics (historical, still true)

- X11/XWayland only (no native Wayland surface); no tray icon on Linux (closing quits); PulseAudio/ALSA default output only, loaded with `dlopen` (the `.deb` only recommends them); evdev needs read access to `/dev/input/event*` (usually the `input` group); glibc >= 2.28, x86-64 only; the `.deb` was assembled in pure Python and never installed with `dpkg`/`apt`; `install.sh`/`uninstall.sh` were only syntax-checked and run with `--help`.

## 12. Workspace map

- `src\` - Windows modules (`main.rs`, `ui.rs`, `audio.rs`, `input.rs`, `packs.rs`, `config.rs`, `keys.rs`, `layout.rs`, `gfx.rs`, `ring.rs`, `tray.rs`, `trace.rs`, `update.rs`, `win.rs`, `selftest.rs`, `generated_packs.rs`) and `src\linux\` (`audio.rs`, `input.rs`, `ui.rs`, `render.rs`, `selftest.rs`, `platform.rs`).
- `tools\packgen\` - pack generator crate (its output is `src\generated_packs.rs`).
- `config\keys.txt`, `config\packs.json` - single sources of truth (127 keys, 33 packs with provenance).
- `assets\packs\*.clackpack` (33 files, 66.21 MiB), `assets\icons\`, `assets\win\` (rc, manifest, prebuilt `app_res.o`, `gdiplus.def`), `assets\licenses\`, `assets\fonts\` (DejaVu for the Linux renderer).
- `vendor\libgdiplus.a` - static GDI+ import library.
- `licenses\` - CC-BY-4.0, MIT, Apache-2.0, THIRD-PARTY-NOTICES, DejaVu fonts license.
- `research\01..05-*.md` - preserved design research (never delete).
- `docs\` - `README.txt` (Windows guide, 1.2.1), `README-linux.txt`, `INSTALL_NOTES.txt`, `HANDOFF.md` (this document), `screenshot.png` (1.2.1 UI).
- `scripts\` - `rust-env.ps1`, `build-app.ps1`, `build-installer.ps1`, `build-resource.ps1`, `build-packs.ps1`, `fetch_packs.ps1`, `package.ps1`, `verify.ps1`, `build-linux.ps1`, `make-update-manifest.ps1`, `make_icon.py`, `installer\Clackwave.iss`, `linux\*`.
- `.github\workflows\release.yml` - tag-driven release automation (see §3.10).
- `tests\` - `ui_smoke.ps1`, `verify_installer.ps1`, `verify_portable.ps1`, `verify_linux_bundle.ps1`, `ui_probe.ps1`, `send_keys.ps1`, `capture_window.ps1`.
- `logs\` - test/build reports (`cargo-test.log`, `cargo-build.log`, `installer-build.log`, `pack-build-report.json`, old 1.1.0 reports and independent reviews).
- `temp\` - disposable (this PC currently only has the three `shot-*.png` renders; upstream pack sources are not cached here).
- `build\` - Cargo target dir (disposable). `dist\` - final artifacts. `.cargo\config.toml` sets the target dir.

## 13. Release and distribution record

**v1.2.1** is published at <https://github.com/sergio-bc/Clackwave/releases/tag/v1.2.1> (installer asset `Clackwave-1.2.1-Setup-x64.exe`; per `MEMORY.md` it was re-uploaded with `--clobber` after fixes). The current work is on branch `feature/linux-installer-updater` (not yet merged into `main`); the earlier documentation repairs were committed as `f839438` and pushed to `origin/main`.

**Release blockers for the updater:** the v1.2.1 release does not yet carry `updates.json` (the updater's manifest), and on 2026-12-23 an anonymous request to the release download returned **404** - the repository must be public (or the releases publicly readable) before the updater can download anything. See §11.

Local artifacts in this workspace (2026-12-23):

| Artifact | Note |
|---|---|
| `dist\Clackwave.exe` | Windows app |
| `dist\Clackwave-1.2.1-linux-x64.deb` | Linux package |
| `dist\Clackwave-1.2.1-linux-x64.tar.gz` | Linux portable bundle |

Sizes and SHA-256: see `dist\SHA256SUMS.txt` (regenerated after each build; the earlier exe/installer hashes from 2026-12-21 are superseded by the rebuild). The Setup exe, portable ZIP and project ZIP are not in `dist\` right now.

Standing user rules for distribution: keep the app and installer at the same latest version; upload the latest installer to the user's Google Drive; never overwrite the last known working version without a recoverable copy; copy the project ZIP to the USB drive when available; do not ship research/temp/dev files in app packages.

## 14. Remaining tasks and next recommended steps

1. **Run the GUI smoke suite** with every Clackwave instance closed: `tests\ui_smoke.ps1 -Exe dist\Clackwave.exe`. Fix the script or the UI if the 1.2.x redesign broke selectors/coordinates, then re-run.
2. **Run `tests\verify_installer.ps1`** on a machine where installing is acceptable, then produce a **portable ZIP** (`scripts\package.ps1`) and run `tests\verify_portable.ps1`. Finally run the full `scripts\verify.ps1`.
3. **Updater release blocker:** make the GitHub repository/releases publicly readable and attach `updates.json` to the v1.2.1 release (`scripts\make-update-manifest.ps1`).
4. **Verify the live update flow** against a published release: startup check, Check now, Update now, a wrong SHA-256 rejection, installer close + relaunch, and the pending-update warning.
5. **Run `.github\workflows\release.yml`** on a test tag and confirm the published assets, `updates.json` and the verification step.
6. **Merge `feature/linux-installer-updater`** into `main` once the updater work is reviewed.
7. **Release docs:** `docs\screenshot.png`, `README.md`, `docs\README.txt`, `CREDITS.md`, `docs\INSTALL_NOTES.txt` and `docs\README-linux.txt` were regenerated for 1.2.1 in this session - keep them in sync with future changes.
8. **Produce the 1.2.1 project ZIP** (with research) and copy it to the USB drive when attached; upload the installer to Google Drive.
9. **Optional but valuable:** run the Linux build on a real Linux machine (X11 and Wayland/XWayland, PulseAudio/PipeWire and ALSA, with/without the `input` group), fix runtime issues, then rebuild the Linux packages.
10. **Optional polish:** human listening pass; code signing; accessibility tree/Tab navigation; pack import; per-app profiles; high-DPI/multi-monitor tests; tests for default-device switching and `TaskbarCreated`.
11. **After any rebuild:** update every copy of the exe (dist taskbar pin, installed copy), restart the running instance, and update this document + `MEMORY.md`.

## 15. Handoff notes for the next session

- This PC is the **C:-only second computer** and the project lives at `C:\Users\timie\Projects\Clackwave` (the copy at `C:\Users\timie\Documents\AI\Clackwave` is stale - do not work there). The D: paths in scripts and old logs are for the original PC and are skipped automatically. Do not create or use a D: drive here.
- The git clone is at the workspace root (`.git\` present). Current branch `feature/linux-installer-updater` (not yet merged); tag `v1.2.1` exists. The docs commit `f839438` was pushed to `origin/main` earlier; check `git status` before new work.
- No secrets belong in the workspace or in any ZIP. The GitHub CLI login from the original PC is machine-specific.
- `README.md` / `docs\README.txt` were rewritten and committed in `f839438`; re-read files before editing since work continues.
- Start by reading `MEMORY.md`, then this document, then `research\01..05` if you need the original design rationale.
