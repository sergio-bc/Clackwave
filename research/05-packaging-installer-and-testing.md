# 05 — Packaging, installer, portability and testing research

- **Date:** 2026-12-18
- **Purpose:** Plan how Clackwave is built, packaged, installed, updated and verified on Windows using only tools and caches on D:.
- **Status:** Research complete; tool versions confirmed before implementation.
- **Note (2026-12-19):** Design-time research kept for history. The final scripts are `scripts\build-app.ps1`, `scripts\build-installer.ps1`, `scripts\package.ps1`, `scripts\verify.ps1` and `tests\*.ps1`; where this plan differs from what shipped, `HANDOFF.md` is authoritative.

## Sources consulted

- Inno Setup downloads (official) — <https://jrsoftware.org/isdl.php> (Inno Setup 7.1.1 x64, 28 Oct 2026; 6.7.4 also available)
- Inno Setup 7.1.1 release assets — <https://github.com/jrsoftware/issrc/releases/tag/is-7_1_1>
- Inno Setup documentation — setup command-line parameters (`/DIR=`, `/VERYSILENT`, `/CURRENTUSER`, `/PORTABLE=1`), `PrivilegesRequiredOverridesAllowed`, `ArchitecturesAllowed`, `OutputBaseFilename`, `[Registry]`, `[Run]`, `[Tasks]`, `SetupIconFile` — <https://jrsoftware.org/ishelp/>
- Rustup official installer + SHA-256 verification — <https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-gnu/rustup-init.exe>
- Rust platform support / `x86_64-pc-windows-gnu` bundled MinGW linker (`rust-mingw` component) — <https://doc.rust-lang.org/rustc/platform-support/windows-gnu.html>
- Microsoft Learn — application manifests, DPI awareness, `Shell_NotifyIcon`, `HKCU...\Run`
- Windows code signing / SmartScreen notes from Mechvibes README (unsigned installers show SmartScreen "More info → Run anyway") — <https://github.com/hainguyents13/mechvibes>
- Local machine rules: `D:\AGENTS.md` and `D:\AI\AGENTS.md` (everything on D:, research folder, portable project ZIP, installer + standalone exe, test final artifacts, independent review, USB copy if available).

## Build toolchain decision (D:-only)

The machine has no system-wide Rust or Visual Studio C++ Build Tools installed. Installing MSVC Build Tools would place the installer and package caches on C:, which the machine rules forbid. Instead:

- **Rust via rustup, entirely on D::**
  - `RUSTUP_HOME=D:\Tools\rust\rustup`, `CARGO_HOME=D:\Tools\rust\cargo`.
  - Official `rustup-init.exe` from `static.rust-lang.org` (x86_64-pc-windows-gnu host), SHA-256 verified before execution.
  - Default toolchain `stable-x86_64-pc-windows-gnu`, profile minimal. Verified: rustc 1.100.1 (2026-11-25), cargo 1.100.1.
  - The GNU target bundles its own small linker (`rust-mingw` component includes `x86_64-w64-mingw32-gcc.exe`, `ld.exe`, `dlltool.exe`). A hello-world compile + run succeeded with **no** MSVC and **no** external MinGW installation.
  - `llvm-tools` component added for `llvm-objdump`/`llvm-readobj` (inspect DLL imports, binary sections).
- **Cargo caches / target:** `CARGO_HOME` lives on D:; project `.cargo/config.toml` sets `build.target-dir = "build/cargo-target"` so build outputs stay inside the project on D:. `TEMP`/`TMP` are overridden to `D:\Temp` for all tool invocations.
- **Rust edition:** 2021 (safe, widely documented); code avoids recent nightly features.
- **GNU runtime DLL check:** final `Clackwave.exe` will be inspected with `llvm-objdump -p` to confirm imports are only Windows system DLLs (no `libgcc_s_seh-1.dll`, no `libwinpthread-1.dll`). If any MinGW runtime appears, link statically or use `-C target-feature=+crt-static`/panic=abort as needed.
- **MSVC toolchain considered:** would require ~3–6 GB Build Tools + Windows SDK install; installer bootstrapper itself typically writes to C:\Program Files (x86) and ProgramData package cache, violating the D:-only rule. GNU path is self-contained and already verified.

### Compiler/build sequence

1. `scripts/fetch_packs.ps1` (only needed to regenerate packs) downloads pinned upstream CC BY 4.0 packs to `temp/upstream/`, SHA-256 verified.
2. `tools/packgen` (separate Cargo crate, dependencies `lewton`, `serde_json`) decodes, slices, tunes, levels and writes `assets/packs/*.clackpack` + `logs/pack-build-report.json`. Its target dir is `temp/packgen-target` so no dev artifacts pollute the app build.
3. Windows resources: version info + manifest + icon. `rust-mingw` has no `windres`; options considered:
   - `tauri-winres` build script → requires `windres`/`rc` anyway.
   - Download `w64devkit` (portable, official GitHub release) for `windres`, compile `assets/win/app.rc` into `assets/win/app_res.o`, commit that object, and link it from `build.rs` with `cargo:rustc-link-arg`. This way any later `cargo build` on another PC needs no resource compiler. `scripts/build-resource.ps1` documents/regenerates it.
   - If windres cannot be obtained, fall back to runtime-set icon/title and no version resource (app still works), documented as degradation. Not expected.
4. `scripts/build.ps1`:
   - sets D: env vars, runs `cargo test --release` (unit tests), `cargo build --release`, copies `build/cargo-target/release/clackwave.exe` to `dist/Clackwave.exe` (standalone app) and stages portable files.
5. `scripts/build-installer.ps1`:
   - downloads Inno Setup 7.1.1 x64 official installer (verified signature), installs it portably to `D:\Tools\InnoSetup7` (`/PORTABLE=1 /VERYSILENT /DIR=... /CURRENTUSER /SUPPRESSMSGBOXES /NORESTART` with TEMP on D:), compiles `scripts/installer/Clackwave.iss` with `ISCC.exe`.
   - Output: `dist/Clackwave-1.0.0-Setup-x64.exe`.
6. `scripts/package.ps1`:
   - builds portable application zip `dist/Clackwave-1.0.0-portable-win64.zip` containing `Clackwave.exe`, `portable.flag`, `README.txt`, `CREDITS.md`, `licenses/`.
   - builds portable project ZIP `dist/Clackwave-1.0.0-project.zip` containing source, Cargo manifests/locks, scripts, tools, tests, research, docs, HANDOFF.md, config, licenses, generated pack assets, plus the latest stable standalone exe + installer + portable app package (no build caches, temp, or secrets).
   - verifies archives by extracting to a clean folder and running tests/build/portable smoke runs from the extraction.

## Standalone exe, portable package and installer

Per machine rules every app project needs:

1. **A normal `.exe`** that launches the app directly (`dist/Clackwave.exe`).
2. **A real installer** (`dist/Clackwave-1.0.0-Setup-x64.exe`).
3. **A portable application package** (`dist/Clackwave-1.0.0-portable-win64.zip`): extract anywhere on D: (or a USB stick on another PC), run `Clackwave.exe`; `portable.flag` makes settings live in `data\settings.ini` beside the exe, so nothing is installed and no AppData is written.
4. **A portable project ZIP** (`dist/Clackwave-1.0.0-project.zip`) for continuing development on the other PC.

All four must contain the exact same version (1.0.0). Windows file-version resource, app UI footer, installer `AppVersion`, package names and docs will all say 1.0.0.

### Installer design (`scripts/installer/Clackwave.iss`)

- Inno Setup 7.1.1, 64-bit installer mode (`ArchitecturesAllowed=x64compatible`, `ArchitecturesInstallIn64BitMode=x64compatible`), `WizardStyle=modern`, dark setup colors if supported, `SetupIconFile=assets/icons/app.ico`, `OutputDir=dist`, `OutputBaseFilename=Clackwave-1.0.0-Setup-x64`, `Compression=lzma2/max` (or ultra64, benchmark), `SolidCompression=yes`.
- **AppId:** stable GUID for upgrades.
- **Default install dir:** machine rule wants programs on D:. Installer code returns `D:\Program Files\Clackwave` when drive `D:` exists, otherwise the standard 64-bit Program Files constant. `/DIR=` still overrides. Tests install with `/CURRENTUSER /DIR=D:\...` to avoid elevation prompts.
- `PrivilegesRequired=admin`, `PrivilegesRequiredOverridesAllowed=dialog commandline` so a non-admin user can choose per-user install (on D: path if writable) without UAC; default admin install uses D:.
- **Files:** `Clackwave.exe`, `README.txt`, `CREDITS.md`, `licenses\CC-BY-4.0.txt`, `licenses\MIT.txt`, `LICENSE` (app license). No research docs, no dev files.
- **Tasks:** desktop icon (checked), Start Menu shortcut. Start with Windows is handled in-app (HKCU Run) to keep one source of truth.
- **Icons:** Start Menu + optional desktop shortcut.
- **Run:** launch `Clackwave.exe` after install (checked, `nowait`, skip if silent maybe `Flags: nowait postinstall skipifsilent`).
- **Upgrade behavior:** same AppId, `UsePreviousAppDir=yes`; installer closes running app (`CloseApplications=yes` or `AppMutex`/Restart Manager); settings in `%APPDATA%\Clackwave` are never deleted. Uninstaller removes only installed files, shortcuts, uninstall registry entries, and the HKCU Run value (via `[Registry]`/uninstall code) so no stale autostart remains.
- **Uninstall display:** name/version/icon/publisher "Clackwave". Uninstaller signed? No code signing certificate available; setup and exe are unsigned → SmartScreen may warn on other PCs ("More info → Run anyway"). Documented in README/HANDOFF; cannot be eliminated without a purchased Authenticode certificate.
- **Attribution in installer:** `InfoBeforeFile`? Optional; in-app Credits + installed CREDITS.md + license files suffice. Could include a short `docs/INSTALL_NOTES.txt` displayed before install noting Mechvibes CC BY 4.0 sounds and offline/privacy behavior.
- **Testing the final installer:** silent install with `/CURRENTUSER /DIR=D:\Temp\ClackwaveInstallTest /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=D:\...`; verify files + version resource, launch, UI screenshot / functional smoke test (`--selftest --data-dir D:\Temp\... --report ...`), settings preservation across upgrade reinstall (seed settings file, reinstall, confirm unchanged), uninstall, verify installed files removed (user settings preserved, Reboot folder empty). Also test interactive launch/isWindow visible maybe via UI screenshot of installed exe. Inno log saved under `logs/`.

## Application data and update-safety

- Config path resolution: `--data-dir` > `<exe_dir>\data` when `portable.flag` exists > `%APPDATA%\Clackwave`.
- Settings file `settings.ini` plain text, versioned (`version=1`), unknown keys ignored, defaults filled for missing/invalid values. Atomic write: `settings.ini.tmp` → `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`.
- Settings preserved across app upgrades/installer uninstall by design (only the test harness cleans its own temp data dirs). Portable package writes only under its own folder.
- Autostart Run entry points at the current exe path and is rewritten on launch when enabled.

## Testing strategy

1. **Unit tests (`cargo test --release`, host GNU):** key registry a

nd Raw Input mapping (left/right modifiers, E0/E1, VK fallback), registry vs `config/keys.txt` sync, SPSC ring wrap/full/FIFO, resampler accuracy (length, DC, sine SNR, no clipping), pack files parse and all 127×2 samples non-empty, per-pack waveform uniqueness (press and release), level/peak bounds, voice mixer logic (down/up, polyphony, eviction, master gain, soft limiter), volume curve, config parse/save round-trip, hotkey state machine.
2. **Pack verification tool/test:** `tools/packgen` build report + a test reading every embedded pack ensures counts, unchanged vs variant stats, and hashes match the report.
3. **Self-test mode (real OS APIs, no window):** `Clackwave.exe --selftest --allow-injected --report <json> --data-dir <dir>`:
   - initializes input thread/Raw Input registration and audio engine with the Red pack;
   - sends synthetic events through the ring and command channel (and optionally tests synthetic input via a `PostMessage`/direct path; real external `SendInput` is tested separately);
   - verifies engine info (sample rate, channels, period frames, buffer frames, latency ms, low-latency path), rendered voice counts, nonzero PCM in output? (Audio thread can track last non-silent frame count/peak); reports capture→mix timings, dropped events, restarts;
   - exits with code 0 on pass, non-zero with error text otherwise.
4. **Real app smoke test (development and packaged):**
   - launch `Clackwave.exe --allow-injected --data-dir D:\...` (or installed exe / portable extracted copy);
   - wait for main window (class `ClackwaveMainWindow`), take screenshot, verify visually via image read;
   - inject `SendInput` keystrokes with PowerShell/C# (A, B, Space, Shift, arrows, numpad) and verify Raw Input hook receives them (via UI highlight screenshot and/or selftest mode exposing counts in window title during test only or a `--diag-port` file? Keep test hook minimal: a `--trace-file <path>` runtime flag writing compact lines for key events, play triggers, timings, and audio engine info; disabled by default. Test launches with trace file, sends keys, reads trace). Trace only stores key IDs/sound IDs/timing, no text typed; used for QA. Actually privacy: writing key IDs to a trace file is opt-in diagnostic only; document.
   - verify pack switching by clicking card (via window messages or screenshot + automation with mouse coordinates; can simulate WM_LBUTTONDOWN/UP through PostMessage to client area at computed coords or use cursor SendInput), check settings file updated, hero/preview updates in screenshot; verify mute hotkey Ctrl+Alt+M via SendInput updates config/trace/screenshot; verify tray icon existence (window style/tool test), close hides window to tray, process remains, second launch shows existing window; Quit exits process.
   - resource measurement: working set/private bytes and CPU time for fresh idle app after 5–10 s (Get-Process), installer size, portable size. Also idle CPU with perf counter or CPU time delta.
5. **Final packaged artifacts:**
   - standalone `dist/Clackwave.exe`, installer, portable zip extracted to clean dir, and project zip extracted to clean dir at `D:\Temp\verify-*` all tested (not just dev build).
   - Build test script automation mostly in PowerShell under `tests/`; results saved in `logs/`.
6. **Independent critical review:** spawn a reviewer subagent (fresh context) after final packaging with instructions to inspect against requirements, run tests from extracted portable/project copies, and report defects. Fix anything found, rebuild, retest, and have review confirm.
7. **USB transfer:** check for removable drive/USB (E: is a small 13.8 GB volume — verify whether it is the designated USB drive, e.g. by drive type via `Get-CimInstance Win32_LogicalDisk` in Windows, not WMI disk). If present and writable, copy the latest `Clackwave-1.0.0-project.zip` and verify SHA-256. If it is not removable/writable/unavailable, report clearly that transfer was not done and give manual copy instructions. Dev work must not run from USB.

## Known limitations to document

- No code signing certificate: SmartScreen may warn on new PCs. Click "More info → Run anyway".
- Windows x64 only (built/tested on Windows; Windows 10 1809+ required for per-monitor V2 and IAudioClient3; falls back gracefully on older builds).
- No auto-update mechanism (offline app; updates via new installer/portable zip).
  - **Note (2026-12-23):** Superseded for Windows 1.2.1 - Clackwave now has an optional in-app updater (Settings > Updates card, startup check at most once a day, SHA-256-verified silent install from the `updates.json` manifest on the latest GitHub release; automatic checks can be turned off). The Linux build still has no automatic update check and updates from the release `.deb`/`.tar.gz`. See `docs\HANDOFF.md` §3.11.
- Custom controls aren't exposed to screen readers / tab navigation in v1.0.0.
- Audio goes to the current default output device only; device switching relies on reopening the default endpoint. Exclusive-mode/device picker not included.
- Physical typing and the audio engine can only be fully verified by a human listening test; automated tests verify the data path, buffer setup, timings and rendered audio, not speaker acoustics. The docs include a short listening checklist.
- Injected/software keystrokes are intentionally ignored by default (except with `--allow-injected` for tests). Raw Input cannot see secure-attention sequences (Ctrl+Alt+Del, Win+L, etc.).

## Machine environment notes

- Workspace: `D:\AI\Custom Mechakeys` (exists).
- D: free ~890 GB; C: is forbidden by both `D:\AGENTS.md` and `D:\AI\AGENTS.md`.
- Tools installed for this project live under `D:\Tools\...` (not in project ZIPs): Rust (`D:\Tools\rust`), Inno Setup (`D:\Tools\InnoSetup7`), w64devkit (`D:\Tools\w64devkit` if needed). Temp under `D:\Temp` and project `temp/`.
- Pre-existing Python on this PC is used only for small helper/analysis scripts (`python -B`, no pip installs); PowerShell 5.1 is available for scripts and C# P/Invoke test harnesses.
