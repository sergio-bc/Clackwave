# Clackwave - working memory

Current status (Dec 19 2026):

- App version **1.2.0** with **28 sound packs**: the 21 original Mechvibes packs plus 7
  laptop packs made from the CC0 MacBook Pro 2018 recording by khenshom
  (Freesound 565645): macbook-scissor, ultrabook-keys, butterfly-slick, deep-thock,
  quiet-desk, crisp-office, warm-membrane.
- **GUI refurbished** to match the Clackwave reference design: fixed neutral chrome
  (`C_ACCENT`), pack colors only in pack icons/hero art - the interface never re-themes
  when switching packs. Sidebar has only the brand and Home/Settings/About nav.
  No credits UI. Key-press counter lives on the About page (`key_presses` in settings.ini).
- **Headless rendering**: `clackwave.exe --shot <file.png> [--shot-page home|settings|about]`
  renders a page offscreen and saves a PNG. Run one shot per process invocation; back-to-back
  launches in one shell line can intermittently skip the save.
- **Installer**: `dist\Clackwave-1.2.0-Setup-x64.exe` (35.16 MB) was built by temporarily
  pointing `scripts\installer\Clackwave.iss` at `build\cargo-target\release\clackwave.exe`
  because a running Clackwave instance (user's tray app) locks `dist\Clackwave.exe`.
  The .iss was reverted afterwards.
- Tests: `cargo test --release` = 35 passed. `tests/ui_smoke.ps1` needs no running
  Clackwave instance (single-instance mutex) - it could not be run while the user's
  instance was open.

- **Upload**: the installer is published at
  https://github.com/sergio-bc/Clackwave/releases/tag/v1.2.0 (repo `sergio-bc/Clackwave`,
  public). GitHub CLI is installed at `D:\Tools\gh\gh.exe` and authenticated as
  `sergio-bc` - use `gh release create/upload` for future releases.

Next steps:

- Close the running Clackwave to run the full GUI smoke suite or measure background CPU
  of a second instance.
- Optional: push the source to the repo (only a README exists there now).
