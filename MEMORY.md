# Clackwave - working memory

Current status (Dec 20 2026):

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
- Optional: commit the 1.2.1 changes and push the source to the repo.

Standing user rule: whenever the app is rebuilt or reopened, update EVERY copy of it
(dist\Clackwave.exe for the taskbar pin, any installed copy) and restart the running
instance so no stale version is left anywhere.
