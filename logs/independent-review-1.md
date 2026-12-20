# Independent review #1 — Clackwave 1.0.0 (returned summary)

- **Reviewer:** independent fresh-context subagent (first review session, `ses_d74495452ffeMmIdPuYD7LsWPT`)
- **Snapshot:** 2026-12-19 ~01:30–01:44 local; artifacts reviewed were the 01:14–01:31 pre-fix build
  (`Clackwave.exe` 12,012,032 bytes sha256 `584d0aeb…`, setup 10,150,306 bytes, portable ZIP 9,232,017 bytes, project ZIP …).
  Its full report file was overwritten by review #2, which wrote to the same path; this is the reviewer's returned summary.
- **Verdict:** CHANGES REQUESTED — no critical or audio/input-engine defects; core claims (Red default, 6 packs,
  127 unique keys, low latency, offline, hashes) hold up.

## Major
1. **Tray icon not re-added after Explorer restart** — `src/tray.rs` `re_add` returned early while `added` was true; the
   `TaskbarCreated` handler never recreated the icon. → Fixed: `re_add` now clears `added` and re-adds.
2. **Project ZIP contained a stale/placeholder `HANDOFF.md`** — the ZIP was packaged before the handoff was finalized.
   → Fixed: final `HANDOFF.md` is written first, then `scripts\package.ps1` is re-run last and the ZIP is re-verified.

## Minor
- Minimized window could not be restored via tray click or second launch (`show_window` only checked `IsWindowVisible`).
  → Fixed: also checks `IsIconic` and calls `ShowWindow(SW_HWNDNORMAL)`; `tests\ui_smoke.ps1` now has a dedicated
  "minimized window restored by tray Open" check.
- HANDOFF inaccuracies: `AppMutex` claim (directive absent), portable ZIP size stale, `verify_portable.ps1` check count,
  MMCSS class name ("Pro Audio" in code), stray §12 reference. → All corrected in the final HANDOFF.
- `scripts\verify.ps1` had a corrupted leftover conditional for the project ZIP hash and a hard-coded version. → Fixed.
- `CREDITS.md` said partial slices may be skipped when sounds overlap; actual behaviour drops the oldest whole voice past
  64 voices. → Fixed (documents the 64-voice cap and oldest-voice eviction).
- `scripts\rust-env.ps1` set `$ErrorActionPreference='Continue'` and weakened callers' error handling. → Removed; native
  tool calls in build/verify scripts now temporarily use `Continue` only around the native invocation (Windows
  PowerShell 5.1 turns native stderr into terminating errors under `Stop`).
- Input limitations not documented: elevated foreground windows (UIPI) and consumer-control-page media keys. → Added to
  HANDOFF §6 and `docs\README.txt`.

## Nitpicks addressed in the fix pass
- Hard-coded "Clackwave 1.0.0" in the Credits modal → uses `APP_VERSION`.
- Selected pack loaded twice at startup → loaded once.
- Startup warnings discarded with `--background` → recorded in the optional trace and shown as a quiet tray balloon.
- Dead `$KeepOpen` variable in `tests\ui_smoke.ps1` → declared as a switch parameter.
- Dead `extended_unused` loop in `src\selftest.rs` → removed.
- Stale packgen header comment (0.92 cap) → 0.85.
- Stale design details in research docs → design-time notes added; 02/03 specific lines corrected.

## Reviewer #2 findings (full report in logs\independent-review.md) and their resolution
- M1 default-device switch not followed while old stream healthy → **fixed**: audio thread compares the current default
  render endpoint id about once per second and reopens on change (plus stale-event drop).
- M2 varispeed variants mostly < 1 % (max ±1.32 %, not "±3 %") → docs now state the measured spread (variant step 0.06 %
  per index, maximum deviation ±1.32 %; 234 of 762 slices are variants; 528 untouched) and do not claim audible
  distinctness beyond unique waveforms.
- M3 `format!` allocations in the input/audio hot path even with tracing off → guarded with `tracer.enabled()`; stale
  ring events dropped; preview delay queue bounded.
- M4 stale project ZIP → rebuilt last from the final HANDOFF.
- m1 latency headline → docs now state event→mix (~4.5–5.5 ms avg, ≈10 ms max) **plus** the shared-mode buffer queue
  (22 ms on the test PC) ⇒ roughly 27–32 ms click-to-ear on this PC, and no human listening/latency test was done.
- m2/m3/m4/m5/m6/m7/m8/nits → tray re-add, stale-event drop, `runasoriginaluser`, 6 s installer close wait, doc
  corrections, third-party crate notices (`licenses\THIRD-PARTY-NOTICES.txt`, `licenses\Apache-2.0.txt`), AltGr+M /
  single-instance wait / MSVC-unverified notes, `SHA256SUMS.txt` in standard `sha256sum` format, etc.
