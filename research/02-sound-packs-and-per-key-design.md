# 02 — Sound packs, licensing and per-key design

- **Date:** 2026-12-18
- **Purpose:** Select legally reusable recordings, define the bundled packs and the Red Switch pack, and design how every key gets its own sound.
- **Status:** Research complete; decisions feed the pack builder (`tools/packgen`).
- **Note (2026-12-19):** Design-time research kept for history. Where this document differs from the shipped 1.0.0 implementation (for example leveling constants, final file names such as `CREDITS.md`, or variant factor generation), the source code, `logs/pack-build-report.json`, `CREDITS.md` and `HANDOFF.md` are authoritative.

## Sources consulted

- Mechvibes repository (pinned commit `f2866faed9836fccb21fc3bb0b88977c5e8e67ba`, 16 Dec 2026) — <https://github.com/hainguyents13/mechvibes/tree/f2866faed9836fccb21fc3bb0b88977c5e8e67ba>
- Mechvibes built-in sound pack license (CC BY 4.0) — `soundpacks/LICENSE` in that repo
- Mechvibes CREDITS — `CREDITS.md`
- Mechvibes V2 soundpack format — `docs/soundpack-config-v2.md`
- Mechvibes system architecture — `docs/system-architecture.md`
- Creative Commons Attribution 4.0 — <https://creativecommons.org/licenses/by/4.0/>
- KeyCream (per-key authenticity, leveling, natural typing) — <https://projects.halit.org/keycream/>
- Mechvibes Red switch pages / listings — e.g. <https://mechvibes.com/sound-packs/switch/cherry-mx-red>

## Licensing finding (why Mechvibes built-in packs)

Mechvibes 3's bundled keyboard/mouse packs are explicitly licensed **CC BY 4.0**, separate from its MIT code:

> "Everything in this folder … was recorded and made by the Mechvibes maintainer, Hai Nguyen. … Licensed under the Creative Commons Attribution 4.0 International License. … Please credit them as: `Keyboard sounds from Mechvibes (https://mechvibes.com)`"

CC BY 4.0 allows sharing and adaptation, including commercially, provided we give appropriate credit, link to the license, **indicate changes**, and keep the notice. Our obligations and how we meet them:

| Requirement | How Clackwave meets it |
|---|---|
| Credit the creator as requested | `CREDITS.md`, in-app Credits panel, and `docs/CREDITS.txt` next to the installed exe state: "Keyboard sounds from Mechvibes (https://mechvibes.com)". |
| Link to license | Full CC BY 4.0 text in `assets/licenses/CC-BY-4.0.txt` and `CC-BY-4.0.url`-style link text in Credits; installer ships licenses. |
| Indicate changes | Credits and pack metadata state the recordings were **sliced per key, loudness-leveled, fade-trimmed, and supplemented with custom-tuned per-key variants** for duplicated or missing keys, and converted from Ogg Vorbis to raw 44.1 kHz mono PCM. |
| No endorsement implication | Credits state Clackwave is not affiliated with or endorsed by Mechvibes, robolab.io, or switch manufacturers. |
| No extra restrictions | Sound files in the portable/project ZIP are accompanied by `CREDITS.md` and the CC BY 4.0 license text. |

Mechvibes 3 itself (2026) uses offline pre-slicing and loading into memory before typing — the same performance principle we adopt, though implemented independently here with native Windows audio.

## Upstream packs selected

Pin: `hainguyents13/mechvibes` @ `f2866faed9836fccb21fc3bb0b88977c5e8e67ba` (maintainer recordings, CC BY 4.0).

Each upstream pack defines all **104 standard keys** (W3C `KeyboardEvent.code` names) inside one `sound.ogg`. Every key has two timing slices: `[down_start_ms, down_end_ms]` and `[up_start_ms, up_end_ms]`. The full files also contain un-sliced material and other keys; we only extract the configured slices.

| # | Upstream folder | Upstream name | Audio file | Raw bytes | Our display name | Character | Default? |
|---|---|---|---|---|---|---|---|
| 1 | `cherrymx-red-abs` | CherryMX Red - ABS keycaps | `sound.ogg` | 2,330,601 | **Red Switch** | Linear · light & smooth | **Yes** |
| 2 | `cherrymx-blue-abs` | CherryMX Blue - ABS keycaps | `sound.ogg` | 2,063,096 | **Blue Switch** | Clicky · sharp & bright | No |
| 3 | `cherrymx-brown-pbt` | CherryMX Brown - PBT keycaps | `sound.ogg` | 1,941,031 | **Brown Switch** | Tactile · quiet bump | No |
| 4 | `cherrymx-black-pbt` | CherryMX Black - PBT keycaps | `sound.ogg` | 1,978,897 | **Black Switch** | Linear · heavy & deep | No |
| 5 | `topre-purple-hybrid-pbt` | Topre Purple Hybrid - PBT keycaps | `sound.ogg` | 1,600,647 | **Topre Purple** | Tactile · deep thock | No |
| 6 | `eg-crystal-purple` | EG Crystal Purple | `purple.ogg` | 331,138 | **Crystal Purple** | Tactile · crisp & clear | No |

All six pack configs are ~14.9 KB JSON and are fetched by `scripts/fetch_packs.ps1` with SHA-256 verification. File hashes are recorded by that script and in `logs/pack-build-report.json`.

### Why six and not all eleven

The other five built-in Mechvibes packs are mostly duplicate switch types (Black ABS, Blue PBT, Brown ABS, Oreo Classic without upstroke, Oreo). Six covers every character — linear (Red, Black), clicky (Blue), tactile (Brown, Topre, Crystal) — while keeping the embedded payload at about 10 MB of PCM (~1.7 MB per pack).

### Red Switch specifics

- Upstream: `cherrymx-red-abs` → `CherryMX Red - ABS keycaps` (104 key definitions, 86 distinct timing signatures, 18 shared-timing duplicates).
- Timings: about 9.6 s of down material + 9.6 s of up material; individual slices ~60–125 ms.
- Display name: **Red Switch**; default selected pack on first run.
- Character line: "Linear · Light & smooth"; description mentions Cherry MX Red switches, ABS keycaps, clean even clack.

## How slices were measured (upstream + our approach)

Upstream `config.json`:
```json
"KeyA": { "timing": [[27942.0, 28017.5], [28017.5, 28093.0]] }
```
- Values are milliseconds inside one audio file.
- Segment 0 (`[27942.0, 28017.5]`) is the **press** recording; segment 1 is the **release** recording.
- 104 keys × 2 segments = 208 slices per pack. A few packs share one timing signature across keys (e.g., `Numpad1` and `ArrowLeft` use the same source slice).

The Mechvibes engine plays the sliced sample using rodio/cpal and a 32-voice pool with 2 ms fade-in and 10 ms fade-out on eviction. Robots/engines aside, the core data is clean, separated into down/up, and well suited to pre-slicing at build time.

## "Every key must have a different sound" — design

A literal reading of the requirement means no two keys should play the same waveform. The upstream data does not satisfy that by itself: in the Red pack, 18 of the 104 keys share a timing signature with another key (mostly Numpad keys sharing a slice with a navigation/arrow key, plus `ControlRight`/`ContextMenu`, `ShiftRight`/`Numpad0`, `PrintScreen`/`NumLock`, etc.). Some physical keys are also absent entirely (ISO/JIS keys, F13–F24, media keys).

### Key registry (single source of truth: `config/keys.txt`)

- **127 physical keys** in a fixed order (IDs 0–126):
  - the 104 standard full-size keys (same W3C codes as the upstream configs),
  - **12 extended function keys**: F13–F24,
  - **4 international/legacy keys**: IntlBackslash, IntlRo, IntlYen, NumpadEqual,
  - **7 media keys**: AudioVolumeMute, AudioVolumeDown, AudioVolumeUp, MediaTrackNext, MediaTrackPrevious, MediaTrackStop, MediaPlayPause.
- Windows Raw Input scan codes (Set 1 make code + E0 prefix + E1 for Pause) map to these IDs. Virtual-key fallback covers media keys and unusual HID reports.
- The 65% on-screen keyboard in the UI displays the common keys and maps keycaps back to the same IDs for click previews.

### Pack builder algorithm (`tools/packgen`)

For each upstream pack:

1. Decode `sound.ogg` (Ogg Vorbis, `lewton`), downmix to mono, keep source sample rate, and compute the sample index for every timing boundary by rounding `ms × rate / 1000` (clamped to the file).
2. Slice each key's press (segment 0) and release (segment 1) audio.
3. Apply a **1 ms fade-in** and **4 ms fade-out** to each slice to prevent boundary pops.
4. Assign a **source slice** for each of the 127 registry keys:
   - If the key is defined by upstream and its timing signature has not been claimed, use that slice untouched (`pitch factor = 1.000`). A priority order keeps the "primary" key (letter, number, Space, Enter, Backspace, arrows, nav keys, main modifiers) on the original recording and gives the secondary duplicate (normally the Numpad twin) a variation.
   - Otherwise, take a family-appropriate source slice (for missing extras: F13–F24 ← F1–F12; IntlBackslash ← Backslash; IntlRo ← Slash; IntlYen ← Backslash; NumpadEqual ← Equal; media keys ← F-keys) and apply a **unique varispeed factor** (resampling the slice, which changes pitch and duration together like a tiny trim change) within ±3% around 1.0 (the shipped generator uses 0.06% steps and stays within ±1.32%; see `logs/pack-build-report.json`). Duplicate keys get a deterministic factor derived from their key ID, never 1.0 and never equal to another key's factor.
   - Because every key's (source, factor) pair is unique, every key ends with a unique waveform. Keys with an exclusive original recording stay untouched, preserving the authentic character of the board.
5. **Loudness leveling** (KeyCream-style): compute the RMS of the fade-treated press slice and bring every press slice to a common target RMS of **0.055** (≈ −25 dBFS), clamping the gain to **[0.35, 12.0]** and capping the peak at **0.85** to prevent clipping. The release slice reuses the press slice's gain, so the recording's natural release/press balance is preserved, and only its own peak is capped at 0.85. An effectively silent press or release slice is replaced from a healthy neighbour slice of the same family before leveling (for example Topre F8 press, F9 press, Equal release, and NumpadEqual), never shipped as-is. This keeps a key like Backspace or Space from being much louder than letters. No dynamics processing or EQ is applied beyond gain leveling.
6. Convert to 16-bit signed little-endian mono PCM. Varispeed steps use a 16-tap windowed-sinc resampler. If the source rate is not 44.1 kHz, resample all slices to 44.1 kHz for storage, or record the pack's native rate in the header (the loader resamples to the device rate at load time).
8. Write `assets/packs/<id>.clackpack` with a validated directory and data section; write `logs/pack-build-report.json` with per-key provenance, uniqueness checks, RMS/peak stats and hashes.

### Verification tests (automated)

- Every one of the 127 registry keys exists and has non-empty press and release samples.
- Within each pack, all 127 press waveforms are pairwise distinct and all 127 release waveforms are pairwise distinct (hash/full compare).
- No sample exceeds the 0.85 peak cap; RMS and peak are within the documented ranges. At load time, `load_pack` resamples slices to the device rate and scales down any resampled slice whose peak exceeds 31000 (of 32767) to 30000, so sinc overshoot cannot clip.
- `tools/check_packs`/unit tests verify pack headers, magic, directory bounds, sample rate and that the pack loader returns exactly 127 keys.
- A build report lists how many keys came straight from the recording (`unchanged`) and how many are custom-tuned variants (`variant`), so claims made in the UI/credits are auditable.

### Why not "one recording per physical key"?

A real per-key multi-file studio recording of every model is not available under a license we can bundle. Upstream single-file recordings capture the actual board with per-key slices for all 104 standard keys, which already gives authentic differences (e.g., wide keys sound different from 1u keys). For the minority of duplicate timings and extra keys, subtle varispeed variants preserve that authentic material while meeting the literal "different sound for every key" requirement. This is disclosed in Credits and docs.

## File format decision: `.clackpack`

Goal: zero decoding dependencies and zero Ogg/MP3 decoder attack at runtime, minimal load work, safe parsing.

```
offset  size  field
0       8     magic = "CLKWPK1\0" (or "CLKPK01\0")
8       4     format version = 1 (u32 LE)
12      4     sample rate in Hz (u32 LE; 44100)
16      4     key count (u32 LE; must equal 127)
20      4     reserved (0)
24      ...   directory: key_count × 24 bytes, one entry per registry ID in order:
                u32 key_id
                u32 down_offset_samples (relative to data start)
                u32 down_len_samples
                u32 up_offset_samples
                u32 up_len_samples
                u32 flags (0)
...     ...   data: i16 LE mono samples
```

- One header + directory (~3 KB) + ~127×2 short slices (~10 MB total for 6 packs uncompressed; each pack ~1.6–1.8 MB).
- Loader validates magic, version, key count, directory order, offset+length bounds against exact file length before copying any samples.
- Packs are embedded with `include_bytes!` so the exe is a single portable file. The OS demand-pages the sections; only the active pack is decoded/copied/resampled into memory, so idle memory stays low.
- The same format can later be read from disk to support optional external packs, though v1.0.0 only ships the six embedded packs.
- Raw upstream audio is **not** embedded — only extracted, normalized slices in `.clackpack` form, accompanied by credits and license.

## Known risks and mitigations

| Risk | Mitigation |
|---|---|
| Subjective quality: RMS normalization could make some keys feel louder/softer | Press RMS target 0.055 with gain clamped to [0.35, 12.0]; release keeps the natural gain; peaks capped at 0.85; automated stats logged in `logs/pack-build-report.json`; master volume defaults to 75% (quadratic taper). |
| Varispeed variants sound artificial if overdone | Factors limited to ±3%, applied only to duplicated/missing keys (mostly Numpad + extras); 86/104 Red keys stay untouched. |
| Licensing/attribution missing from installed app or portable ZIP | Credits in-app, `docs/CREDITS.txt` installed, CC BY 4.0 text + `CREDITS.md` in portable ZIP and project ZIP; installer displays attribution. |
| Pack format drift if key registry changes | `config/keys.txt` is shared by app and generator; unit tests assert the registry matches; build report records counts and hashes. |
| Upstream repository/commit disappears | Upstream sources are pinned to a commit and fetched into `temp/upstream/` by `scripts/fetch_packs.ps1` (with SHA-256 checks); generated `.clackpack` files live in `assets/packs/` and are embedded in the app, so rebuilding the app needs no network. Raw Ogg/JSON audio is not redistributed in the project ZIP; only the extracted, leveled slices in `.clackpack` form ship, with credits and the CC BY 4.0 license. |
