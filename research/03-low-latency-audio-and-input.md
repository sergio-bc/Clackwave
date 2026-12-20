# 03 — Low-latency audio, input capture and resource architecture

- **Date:** 2026-12-18
- **Purpose:** Choose the Windows input and audio architecture that minimizes click-to-sound delay and resource use.
- **Status:** Research complete. Design implemented in `src/audio.rs`, `src/input.rs`, `src/ring.rs`.
- **Note (2026-12-19):** Design-time research kept for history. Where this document differs from the shipped 1.0.0 implementation (for example buffer sizes, bitset width, `KeyEvent` fields, retry timings or JSON key names), the source code, `logs/pack-build-report.json`, `README.md` and `HANDOFF.md` are authoritative.

## Sources consulted

- Microsoft Learn — Raw Input overview: <https://learn.microsoft.com/en-us/windows/win32/inputdev/about-raw-input>
- Microsoft Learn — `RAWINPUTDEVICE` (`RIDEV_INPUTSINK`): <https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-rawinputdevice>
- Microsoft Learn — `IAudioClient3::InitializeSharedAudioStream`: <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient3-initializesharedaudiostream>
- Microsoft Learn — `IAudioClient3::GetSharedModeEnginePeriod`: <https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient3-getsharedmodeengineperiod>
- Microsoft Learn — Core Audio event-driven shared-mode streams / `AUDCLNT_STREAMFLAGS_EVENTCALLBACK`
- Microsoft Learn — Multimedia Class Scheduler Service (MMCSS) "Pro Audio" / `AvSetMmThreadCharacteristicsW`
- Mechvibes architecture doc (design lessons, not copied): <https://github.com/hainguyents13/mechvibes/blob/main/docs/system-architecture.md>
- Stack Overflow — WASAPI shared-mode latency and IAudioClient3: <https://stackoverflow.com/questions/37468283/how-to-get-below-10ms-latency-using-wasapi-shared-mode>
- KeyCream (per-key samples, holding a key plays once, overlapping voices): <https://projects.halit.org/keycream/>

## Latency budget: where delay comes from

| Stage | Typical desktop-app cost | Clackwave approach |
|---|---|---|
| OS delivers key event | sub-millisecond to low milliseconds (depends on keyboard polling, HID stack) | Raw Input with `RIDEV_INPUTSINK` on a dedicated message-loop thread. No polling, no low-level hook callback chain. |
| App capture → playback decision | variable if UI thread is busy, decoding audio, locking mutexes, or launching a player per key | Input thread writes a compact event into a lock-free SPSC ring immediately. No allocation, no logging, no disk, no lock. |
| Decode / seek / open stream | tens of ms if reading/decoding audio on demand | **Zero at key time.** Packs are pre-sliced at build time and the active pack is decoded/resampled into memory before playback. Triggering a voice is an Arc clone + index push. |
| Audio buffer queue | WASAPI shared mode default period is 10 ms; default buffer is typically 2 periods (~20 ms), plus engine latency | `IAudioClient3::InitializeSharedAudioStream` with the engine's **minimum period** (typically 2.67 ms at 48 kHz = 128 frames; buffer is 2 periods ≈ 5.33 ms). Fallback to classic `IAudioClient::Initialize` if IAudioClient3/minimum period is unavailable. |
| Mix | per-keystroke player creation / dynamic allocation | Dedicated event-driven audio thread, MMCSS "Pro Audio", preallocated buffers, plain incremental voice additions, zero heap allocation in the render callback. |
| Device | hardware/driver latency | Unavoidable; not counted in our buffer figure. |

With the minimum period, the application-side buffer queue is about **5.3 ms at 48 kHz** (2 × 128 frames). Combined with pre-loaded voices and direct Raw Input, click-to-playback is at the "no perceptible delay" threshold (humans generally notice echo/latency above ~20–30 ms; musical monitoring becomes distracting below ~10 ms). We do **not** claim zero nanoseconds; we measure and report the controllable parts.

### Measured things we can verify

- Engine buffer duration = `GetBufferSize() / mix_format_rate` (reported in the UI as "Engine buffer").
- Period frames requested = `pMinPeriodInFrames` from `GetSharedModeEnginePeriod`; whether low-latency `IAudioClient3` path was used.
- `capture_to_mix_us`: from the input thread's event timestamp to the audio thread incorporating the voice into its next render pass (reported by `--selftest` and internal metrics).
- Audio callback cost (`mix_us`) and active voice count.
- Whether any input ring events were dropped, whether any audio restarts occurred.
- These are app-internal metrics, not an acoustic loopback measurement; the docs will state that clearly.

## Audio architecture decision

### 1. Threading model

Three small threads, all event-driven:

1. **UI thread** — Win32 window, GDI+ painting only on invalidated regions/events, tray icon, settings. Never handles audio callbacks; does no polling when idle.
2. **Input thread** — hidden window with Raw Input registration and a plain `GetMessageW` loop. Each physical keyboard event is mapped to a registry key ID, de-bounced for auto-repeat, optionally checked for the Ctrl+Alt+M hotkey, pushed to the SPSC ring, and posted to the UI window (for on-screen highlight) with `PostMessageW`. It never touches audio.
3. **Audio thread** — owns WASAPI `IAudioClient`/`IAudioClient3`, `IAudioRenderClient`, event handle and all voice buffers. Calls `AvSetMmThreadCharacteristicsW("Pro Audio")` and raises priority to `AVRT_PRIORITY_CRITICAL` when available. Waits on the WASAPI buffer-ready event in an event-driven loop and mixes only the requested frames.

Why not a single thread? A busy UI paint or modal could delay audio; WASAPI callbacks and raw input need separate wait loops. Why not more threads? Three is enough; each is blocked on a kernel wait object almost all the time (0% CPU at idle). We avoid a separate process (Mechvibes needed one only because WebView2 claimed Raw Input in its UI process, which does not apply to our native window).

### 2. WASAPI low-latency shared mode

Steps in the audio thread:

- `CoInitializeEx(COINIT_MULTITHREADED)`.
- `CoCreateInstance(MMDeviceEnumerator)` → `GetDefaultAudioEndpoint(eRender, eConsole)` → `Activate<IAudioClient>`.
- `GetMixFormat`; keep the shared-mode engine mix format (usually 48 kHz, 2 ch, 32-bit float; PCM 16/24/32-bit mix formats are also handled). Using the native mix format avoids extra format-conversion latency.
- Try `IAudioClient3`:
  - `GetSharedModeEnginePeriod(&format, &default_period, &fundamental, &min_period, &max_period)`.
  - Request `pMinPeriodInFrames` (clamped/validated as a multiple of fundamental within [min, max]).
  - `InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, period, &format, None)`.
  - On any failure, fall back to `IAudioClient::Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, 0, 0, &format, None)` which uses the standard engine period/buffer.
- Create an auto-reset event, `SetEventHandle`, pre-allocate mix scratch, request buffer size, fill initial silence, start the client, then loop:
  - `WaitForSingleObject(event, INFINITE)`.
  - Drain SPSC key events + UI command channel (`SetPack`, `Preview`), update voices.
  - `GetCurrentPadding` → `frames = buffer_frames - padding` → `GetBuffer(frames)` → fill → `ReleaseBuffer(frames)`.
  - On any audio error (device invalidated/unplugged/default changed), mark device unavailable, drop the client, wait ~500 ms via interruptible sleeps, reopen the default endpoint, rebuild the active pack at the new rate, refill and restart.
- Never poll the audio device on the hot path; no timers in the event loop.

**Exclusive mode considered and rejected:** exclusive WASAPI could give ~3 ms buffers and bypass the mixer, but it takes the device away from other apps, fails when another app uses the endpoint, and behaves inconsistently across drivers. Shared mode with IAudioClient3 minimum period keeps the app friendly and still reaches ~5 ms buffers on modern Windows 10/11 audio stacks.

**Why not `cpal`/`rodio`?** Those crates are convenient but add generic stream abstractions, format conversion and real-time resampling that we do offline. Calling WASAPI directly through Microsoft's `windows` crate keeps the binary small, gives access to `IAudioClient3` minimum periods and avoids real-time allocations in the audio path. It also matches the "as few resources as possible" constraint.

### 3. Playback/mixing

- Active pack stored as `Arc<LoadedPack>`, containing `{ rate, samples: Vec<Sample> }`, indexed by `key_id * 2 + (0=down, 1=up)`. Each sample is `Box<[i16]>` (mono, already at the device sample rate).
- On load (UI thread, when selecting a pack): read embedded `.clackpack`, copy slices and **offline sinc-resample** from 44.1 kHz to the device rate (if different), producing i16 mono buffers. Only the active pack is kept; old pack is dropped once its voices finish. Switching uses `Arc`, so in-flight voices keep the old pack alive until they finish.
- Voice trigger: `Cmd`/event references (key_id, down/up). If muted, ignored. If playing, clone the `Arc<LoadedPack>`, push `Voice { pack, sample_idx, pos: 0, len }`. Voice gain is 1.0 (loudness leveling happens at build time), master volume is applied once to the mixed sum.
- Up to 64 simultaneous voices; if exceeded (only possible with synthetic input), the oldest is removed. Keys are tracked for auto-repeat suppression, so a held key produces one down click and one up click (on release). Separate down/up recordings play naturally, overlapping in fast typing.
- Mixing loop: zero a preallocated `f32` mono scratch buffer, for each active voice accumulate `i16 as f32 * (gain)` sample-by-sample; remove finished voices with a `retain` pass (the shipped code uses `Vec::retain`). Then apply master volume and soft limiter once per frame, duplicate mono to all channels (supports 1, 2, or multichannel float/PCM output formats). No allocations, locks, syscalls, or formatting in the callback in normal operation (trace formatting is guarded by `tracer.enabled()`, and events older than 150 ms are dropped after an output-device outage).
- Master volume and mute are lock-free atomics (`volume` 0–100, `muted`), read once per callback. Gain curve is quadratic (`(v/100)^2`, default 75 → 0.5625) to feel even on a slider; 100 → unity.
- Mute drops existing voices immediately; unmuting takes effect on the next callback. Preview key/click events go through the same voice path via mpsc commands.
- Resampler: custom offline windowed-sinc (16 taps, 8 each side, 256-phase quantized kernel table, unity-normalized per phase, cutoff `min(1, dst/src)` for anti-aliasing on downsampling). Runs only at pack load; no real-time resampling.

### 4. Raw Input details

- Register `RAWINPUTDEVICE { usUsagePage = 0x01 (Generic Desktop), usUsage = 0x06 (Keyboard), dwFlags = RIDEV_INPUTSINK, hwndTarget = hidden window }`.
- The hidden window is a real (never shown) top-level window on its own thread with class `ClackwaveRawInputSink`; no taskbar button.
- `WM_INPUT`: call `GetRawInputData` twice (size query, then read into a 64-byte stack buffer). Check `header.dwType == RIM_TYPEKEYBOARD`.
- Key state: the flags live in `RAWKEYBOARD.Flags` (u16): `RI_KEY_MAKE = 0x0000` (key down), `RI_KEY_BREAK = 0x0001` (key up), `RI_KEY_E0 = 0x0002` (E0 scan-code prefix, e.g. arrows, right Ctrl/Alt, numpad Enter), `RI_KEY_E1 = 0x0004` (E1 prefix, used by Pause). So down = `(flags & RI_KEY_BREAK) == 0`, E0 = `(flags & RI_KEY_E0) != 0`, E1 = `(flags & RI_KEY_E1) != 0`; the E0/E1 bits describe the prefix of this key's own scan code.
- Scan-code mapping: `(E1 ? Pause : E0 ? e0_table[make] : base_table[make])`; fallback via `VKey` lookup; if still unknown, ignore (or fallback key). Map covers 127 registry keys including numpad, left/right modifiers, PrintScreen/Pause, international keys, F13–F24, and media keys.
- Auto-repeat: Raw Input can deliver repeated key-down reports while a key is held. A 128-bit `pressed` bitset (two `u64`s) suppresses a down that is already down and ignores an up that wasn't down. Releasing always clears the bit. This is also how a held key plays exactly one click (KeyCream behavior), and avoids machine-gun sounds on held keys.
- Injected input: events whose `header.hDevice` is null (software-injected: IMEs, SendInput, on-screen keyboard, remote automation) are ignored by default, matching Mechvibes' Phase 7 behavior and preventing double sounds from IMEs. A test-only CLI flag `--allow-injected` permits them for automated end-to-end testing.
- Raw Input does not see keys consumed by OS-level secure shortcuts (Ctrl+Alt+Del, Win+L, etc.). That is acceptable for typing sound and avoids a global low-level hook, which would put our callback in every keystroke path and can be blocked by protected processes.
- Hotkey Ctrl+Alt+M: tracked from the registry state of ControlLeft/AltLeft/KeyM. On M-down while Ctrl+Alt are held, the input thread posts a UI message; the UI toggles mute, updates the tray tooltip and shows a toast. M's down/up are not sent as sounds for that chord. Holding M does not re-toggle because of auto-repeat suppression.

### 5. Lock-free SPSC ring

- Input thread is the sole producer; audio thread is the sole consumer. Fixed capacity 1024 `KeyEvent { key_id: u16, flags: u8, at: Instant }` slots (~24 KB), power-of-two indices with `Relaxed` producer writes and `Release/Acquire` publication.
- `push` never blocks or allocates. Full = drop newest and increment dropped counter. `pop` returns `None` when empty.
- UI commands (pack switch/preview) use `std::sync::mpsc` drained non-blocking by the audio thread each callback; command latency is at most one engine period.

## Resource budget (design targets)

| Metric | Target | How achieved |
|---|---|---|
| Installer download | < 10 MB | Native exe (~11 MB uncompressed with 6 PCM packs) compressed by Inno Setup LZMA2. |
| Installed on-disk | ≤ 15 MB | Single exe + docs/licenses. |
| Idle working set | ~10–20 MB | Native Win32 + GDI+ double buffer (one client-sized DIB, ~4 MB) + active pack (~1.8–2 MB resampled) + small stacks. No webview, GPU, Electron, or web runtime. |
| Idle CPU | ≈ 0% | All three threads blocked on waits; UI repaints only on events; no timers at idle (animation timer runs only while pulse/toast is decaying); no polling loops. |
| Typing CPU | < 1–2% of one core at normal typing | Event-driven audio wakes per period only while active; zero-allocation mixing; UI redraws only small invalidated/whole client on key events (GDI+ full redraw is ~1–2 ms). |
| Startup | well under 1 second to ready | Embedded packs, pre-sliced data, no decoder, no network. |
| Network | none | No networking dependencies or code, no updater, no telemetry. |
| Keystroke data | never stored or transmitted | Events live for microseconds in a stack/ring; no key logging, no history. |
| Process count | 1 | In-process Raw Input works because there is no WebView2; no helper processes. |

## Verification plan

- Rust unit tests: SPSC ring FIFO/wrap/full; key registry scan lookups (left/right modifiers, numpad vs nav, PrintScreen/Pause, media VK fallback); resampler length/DC/sine accuracy; pack loader; voice mixing/eviction/clipping; gain curve.
- `Clackwave.exe --selftest --report <path> --data-dir <dir>`: initializes Raw Input + audio, feeds synthetic key/preview events through the real ring/command path, verifies voices and audio rendering, measures capture→mix timings, writes a JSON report, exits without showing the window or needing a network.
- Automated end-to-end input test: real app with `--allow-injected`, script sends `SendInput` key presses, app's diagnostic title/counters (or `--selftest` Windows input mode) confirm Raw Input delivery. Full OS-level Raw Input delivery is checked using a PowerShell `SendInput` harness while logging counters through a test hook.
- Manual listening checklist (human): different key sounds, Red pack default, no audible lag, held key single click, down+up on slow press, overlap in fast typing, pack switch while typing, mute hotkey, tray behavior, reboot/login autostart optional.
- Measured runtime stats from the final packaged app on this PC: installer/portable size, idle working set, CPU time over 10 s idle (should be ~0), engine buffer frames/rate and path used (IAudioClient3 or fallback), typing latency metrics.
