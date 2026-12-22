# Clackwave - working memory

Current status (Dec 21 2026):

- App version **1.2.1** with **33 sound packs**: the 21 original Mechvibes packs plus
  **12 laptop packs** made from the CC0 MacBook Pro 2018 recording by khenshom
  (Freesound 565645), all labeled "Laptop ...": Laptop Scissor, Thin, Butterfly,
  Deep Thock, Quiet, Crisp, Warm, Heavy, Tappy, Muted, Bright, Clacky.
- **GUI matches the Clackwave reference exactly**: sidebar has only the brand
  (logo + "Clackwave" + "Mechanical keyboard sounds") and Home/Settings/About;
  the Home page has only title/subtitle, hero, live keyboard and the pack grid.
  Fixed neutral chrome (`C_ACCENT`) - switching packs never re-themes the interface.
  No credits UI. The key-press counter ("N key presses") lives on the About page.
- **Administrator mode** (Settings page card + `Target::Elevate`): "Restart as
  administrator" relaunches the app via ShellExecute "runas" (`win::restart_elevated`)
  so Raw Input also hears keys typed into Task Manager / cmd / PowerShell (admin).
  The manifest stays asInvoker (a highestAvailable manifest broke `cargo test` with
  os error 740). The elevated child waits for the previous instance's mutex
  (`--elevated-relaunch`) before starting. "Start with Windows" prefers a logon scheduled task with /RL HIGHEST
  (needs elevation) and falls back to the HKCU Run key when not elevated.
- **Headless rendering**: `clackwave.exe --shot <file.png> [--shot-page home|settings|about]`.
  Use `Start-Process -Wait` for shots; the `&` call operator intermittently loses the
  save. One shot per process.
- Build: `scripts\build-app.ps1`; resources: `scripts\build-resource.ps1` (windres);
  packs: `scripts\build-packs.ps1` (needs a trimmed config\packs.json to build a
  subset, then splice generated_packs.rs and restore packs.json - backups in temp\);
  laptop sources: `temp\upstream\laptop-src\make_source.ps1`.
- Tests: `cargo test --release` = 35 passed. `tests/ui_smoke.ps1` needs no running
  Clackwave instance (single-instance mutex) - not yet run for 1.2.1 because the
  user's tray instance was open.

Releases (public repo `sergio-bc/Clackwave`):

- v1.2.1: https://github.com/sergio-bc/Clackwave/releases/tag/v1.2.1 (installer
  Clackwave-1.2.1-Setup-x64.exe, re-uploaded with --clobber after each fix)
- v1.2.0: older release.
- GitHub CLI at `D:\Tools\gh\gh.exe`, authenticated as `sergio-bc`.

Current fixes in 1.2.1 builds:

- "Restart as administrator" no longer closes the app: the elevated child waits
  for the single-instance mutex (`--elevated-relaunch`) instead of exiting.
- Clicking the taskbar pin while Clackwave runs elevated now works: the main
  window allows the show message through UIPI (ChangeWindowMessageFilterEx).
- dist\\Clackwave.exe (taskbar pin copy) must always be refreshed after a rebuild;
  when the running instance is elevated, this needs a UAC-approved helper
  (temp\\update-dist.ps1) because a non-elevated shell cannot replace it.

Next steps:

- Close the running Clackwave to run the GUI smoke suite (`tests\\ui_smoke.ps1`).
- Done: the 1.2.1 docs/changes were committed (`f839438`) and pushed to `origin/main` on Dec 21.

Standing user rule: whenever the app is rebuilt or reopened, update EVERY copy of it
(dist\Clackwave.exe for the taskbar pin, any installed copy) and restart the running
instance so no stale version is left anywhere.

## Second PC (Dec 21 2026) - C: only, no D: drive

- Workspace: `C:\Users\timie\Projects\Clackwave` (git repo; on branch
  `feature/linux-installer-updater` on Dec 23). It moved from
  `C:\Users\timie\Documents\AI\Clackwave`, which is now a stale copy - do not work there.
  There is no D: drive here, so the original `D:\Tools` layout cannot be used.
  `scripts\rust-env.ps1` was fixed to skip the `D:\Tools` probes safely (`Join-Path` on a
  missing drive threw under `$ErrorActionPreference='Stop'`); it now also adds
  `%USERPROFILE%\.cargo\bin` to PATH when cargo is not already available.
- Tool locations on this PC: Rust/rustup in `%USERPROFILE%\.cargo` + `%USERPROFILE%\.rustup`
  (default toolchain stable-x86_64-pc-windows-gnu, rustc 1.100.1); MinGW-w64 (WinLibs POSIX
  UCRT, gcc 16.2.0) from winget at
  `%LOCALAPPDATA%\Microsoft\WinGet\Packages\BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe\mingw64\bin`
  (must be on PATH for dlltool/windres/gcc); Inno Setup 7 at
  `%LOCALAPPDATA%\Programs\Inno Setup 7\ISCC.exe` (pass `-Iscc` to build-installer.ps1).
- Verified in this session: `cargo check` OK; `cargo test --release` = 35 passed; headless
  `--shot` renders for home/settings/about OK; `dist\Clackwave.exe` built and its
  `--selftest` passed (audio 48 kHz stereo, low latency, no dropped events);
  `dist\Clackwave-1.2.1-Setup-x64.exe` built (39.36 MB).
- `src\linux\platform.rs` still had `APP_VERSION = "1.1.0"`; fixed to "1.2.1".
- `README.md` and `docs\README.txt` were corrupted in the committed repo (every 'a' replaced
  by 'l' plus mojibake) and stale; both were rewritten. `HANDOFF.md` was updated from the
  1.1.0 description to the current 1.2.1 state.
- An elevated Clackwave instance (started 17:03) was running and could not be stopped
  without a UAC prompt (UIPI blocks the tray-quit message and taskkill is access denied),
  so the installed copy under `%LOCALAPPDATA%\Programs\Clackwave` could not be updated in
  this session. Quit it from the tray, then rerun the setup to update that copy.
- No Google Drive folder and no USB drive exist on this PC (only C:), so the installer
  upload and the USB transfer must be done from the other computer.
- No `gh` CLI here, but `git` credentials work (Git Credential Manager, sergio-bc).

## Dec 23 2026 - workspace move, 1.2.1 updater branch

- The project now lives at `C:\Users\timie\Projects\Clackwave`; the old copy at
  `C:\Users\timie\Documents\AI\Clackwave` is stale - do not work there.
- Branch `feature/linux-installer-updater` (not merged): Windows in-app updater
  (startup check with a 24 h throttle, Settings > Updates card, `auto_update_check`
  setting, SHA-256-verified silent install with `/LAUNCH=1`), the `updates.json`
  release manifest tooling, and Linux `.deb`/`.tar.gz` packaging on this C:-only PC.
- `HANDOFF.md` moved to `docs\HANDOFF.md` (per AGENTS.md); `scripts\package.ps1`
  was updated so the project ZIP still contains it.
- Zig 0.17.1 and Python 3.12 are installed via winget for the Linux cross build.
- Updater release blockers: the repo/release must be publicly readable (an
  anonymous download returned 404 on Dec 23) and the v1.2.1 release still needs
  `updates.json` attached.
