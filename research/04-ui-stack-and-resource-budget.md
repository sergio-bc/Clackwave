# 04 — UI stack, visual design and resource footprint

- **Date:** 2026-12-18
- **Purpose:** Choose the UI framework and visual direction for a polished, low-resource Windows app.
- **Status:** Research complete.
- **Note (2026-12-19):** Design-time research kept for history. Where this document differs from the shipped 1.0.0 implementation (final layout, colours, sizes and measurements), the source code, `docs\screenshot.png`, `README.md` and `HANDOFF.md` are authoritative.

## Sources consulted

- Microsoft Learn — Windows GDI+, GDI, DWM window attributes (`DwmSetWindowAttribute`, dark mode/caption color/corner preference), Raw Input, `Shell_NotifyIcon`.
- egui/eframe project — <https://github.com/emilk/egui> (immediate-mode GUI, winit/wgpu/glow backend)
- Slint — <https://slint.dev/> (declarative native Rust UI toolkit)
- Tauri — <https://tauri.app/> (WebView2-based)
- Dioxus — <https://dioxuslabs.com/> (used by Mechvibes 3 for its desktop UI)
- Clacky Microsoft Store description (for feature comparison only) — <https://www.microsoft.com/en-gb/p/clacky-mechanical-keyboard-sounds/9nw9rbq8t4j8>
- KeyCream product page (visual/UX reference for a live keyboard and one-glance switch packs) — <https://projects.halit.org/keycream/>

## Framework comparison

| Option | Runtime footprint | Pros | Cons | Verdict |
|---|---|---|---|---|
| Electron / Tauri (WebView2) | 60–150+ MB RAM, separate renderer/GPU processes, C: WebView2 dependency; Electron installer 70+ MB | Fast rich UI; web styling | Heavy for a utility whose whole job is a few milliseconds of audio; WebView2 can conflict with Raw Input (Mechvibes needs a second process); white-window/GPU failure classes; not "as few resources as possible" | Rejected |
| Dioxus desktop (Mechvibes 3) | WebView2-based; same class as above | Rust end-to-end; reactive | Same webview costs; heavy build tooling (`dx`) | Rejected |
| egui / eframe | 40–100 MB RAM typical, GPU/OpenGL context, winit event loop; 10–20 MB binary | Pure Rust, quick UI | Immediate-mode redraws/animations want continuous CPU/GPU; default look is hard to make uniquely polished without custom painting; extra winit/event-loop integration with Raw Input and tray | Rejected for this utility |
| Slint | ~20–50 MB RAM, native renderer options | Declarative DSL, good looking | Extra compiler/tooling + runtime; software renderer text quality; control over native tray/window behavior still requires Win32 glue; larger dependency tree than needed | Rejected |
| **Native Win32 + GDI+ (custom drawn)** | **~10–20 MB working set, no GPU, one exe, ~0% idle CPU** | Zero external runtime; direct control over message loop, Raw Input, tray, DWM titlebar, hotkeys; GDI+ gives antialiased rounded shapes, gradients and Segoe UI text; predicable, fast event-driven repaints; smallest binary | All controls/layout/hit-testing must be written by hand; no accessibility tree/tab navigation by default; high-DPI handling is manual | **Chosen** |

Native Win32 with GDI+ is the only option that is both a true native Windows app (one exe, no runtime, no GPU context) and gives complete visual control without a heavyweight abstraction. Mechvibes' own architecture notes show how webview event loops complicate global input; our native message loop avoids that whole class of bugs.

## Windows integration decisions

- **Window:** standard overlapped window with native caption/titlebar, resizable with a sensible minimum size; dark titlebar via `DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE=20)`, caption color (`DWMWA_CAPTION_COLOR=35`) on Windows 11, rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE=33`, value 2) best-effort. No custom-drawn titlebar (keeps snap, accessibility, RTL and multi-monitor behavior intact and reduces bug surface).
- **DPI:** Per-Monitor V2 via embedded manifest (`dpiAwareness=PerMonitorV2`), fallback `SetProcessDpiAwarenessContext` call; logical layout units (96 DPI) scaled by `GetDpiForWindow/96`; GDI+ world transform handles shapes and text; WM_DPICHANGED applies the suggested rect. Window initial size chosen for 1080p at 100–125%.
- **Fonts:** Segoe UI (present on Windows 10/11), Segoe UI Semibold for headings, Segoe UI Bold/Black for numbers, Consolas for tiny technical labels/hotkey. No bundled font files (smaller app, native look). GDI+ text rendering with `TextRenderingHintClearTypeGridFit` when supported on opaque surfaces; antialiased text on transparent overlay panels.
- **Rendering:** Single top-down 32-bpp DIB section sized to the client area, recreated on resize/DPI change. Each WM_PAINT creates a GpGraphics on its memory DC, sets world transform to DPI scale, draws, then BitBlt to the window DC. Invalidating the whole client on interaction is simple and measured to be fast enough for GDI+ (no animations running at idle). No timers run when nothing is moving.
- **Controls (all custom hit-tested):**
  - Pack cards (3×2 grid): hover, selected border in the pack's accent color, tinted background, "Loaded" chip, click selects + previews.
  - "Sounds On/Off" switch in header, tray menu and hotkey all drive one state.
  - Volume slider in sidebar: click/drag with mouse capture, updates atomic immediately, persists on release.
  - "Start with Windows" toggle: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value "Clackwave" (per-user, no admin).
  - "Hear preview" button in hero; keycaps on the live 65% keyboard play down on mouse-down and up on mouse-up while held.
  - Credits link opens an in-window panel (attribution, license, privacy) with buttons to open mechvibes.com, close; Quit button in sidebar and tray menu.
- **Tray icon:** `Shell_NotifyIconW` with the app icon, tooltip reflecting pack + mute state, left click restores window, right-click menu: Open Clackwave, Sounds On/Off (checked), Quit. Closing the window hides to tray and shows a one-time balloon explaining it is still running; tray Quit really exits. `TaskbarCreated` message re-adds the icon after Explorer restarts.
- **Single instance:** named mutex `Local\Clackwave.SingleInstance`; a second launch finds the main window by class name and posts a show message, then exits.
- **Settings:** plain INI-style text (`pack=red`, `volume=70`, `muted=0`, `start_with_windows=0`) written atomically (temp + rename). Location priority: `--data-dir <path>` (testing/advanced) → next to exe under `data\` if `portable.flag` exists (portable package) → `%APPDATA%\Clackwave\settings.ini` (installed app). Updates never delete settings.
- **No network code:** the binary never opens sockets; links in Credits use the system browser only when clicked.

## Visual direction

An "audio hardware for your desk" aesthetic: deep charcoal surfaces, warm off-white type, one saturated red brand accent, and pack-specific accent hues (Red #FF4B4B, Blue #3D8BFF, Brown #C98B5A, Silver/Black #A7B0C0, Topre Purple #B388FF, Crystal Purple #D56BFF). Each pack's accent tints its hero gradient, selected card, active keycaps, waveform pulse and "NOW PLAYING" label, so switching switch type visibly changes the instrument.

### Layout (logical 96-DPI pixels)

```
┌──────────────────────┬───────────────────────────────────────────────────────────────┐
│  ◆ Clackwave         │  Choose your sound                         [● Sounds On]    │
│  MECHANICAL SOUNDS   │  Real switch recordings. A distinct sound for every key.      │
│                      │                                                               │
│  MASTER VOLUME       │  ┌─ NOW PLAYING ───────────────────────────────────────────┐  │
│  ──────●────  70%    │  │ [switch art]  RED SWITCH · Linear · 45 g   |||| pulse  │  │
│                      │  │               Red Switch                    [Hear preview]│  │
│  ENGINE              │  │               description · 104 keys · ↓+↑ strokes      │  │
│  ● Listening         │  └─────────────────────────────────────────────────────────┘  │
│  Latency     5.3 ms  │                                                               │
│  Key map    127 keys │  ┌─ Live keyboard ─────────────────────────────────────────┐  │
│  Output  48k · 2 ch  │  │ Esc 1 2 3 4 5 6 7 8 9 0 - = ⌫                            │  │
│                      │  │ Tab Q W E R T Y U I O P [ ] \ Del                        │  │
│  [✓] Start with Win  │  │ Caps A S D F G H J K L ; ' Enter PgUp                    │  │
│  Credits & licenses  │  │ Shift Z X C V B N M , . / Shift ↑ PgDn                   │  │
│  [Quit]              │  │ Ctrl Win Alt [ Space ] Alt Fn Ctrl ← ↓ →                 │  │
│  v1.0.0 · offline    │  └─────────────────────────────────────────────────────────┘  │
│                      │  All sound packs · 6 included · CC BY 4.0                     │
│                      │  ┌ Red Switch ┐ ┌ Blue Switch ┐ ┌ Brown Switch ┐             │
│                      │  └────────────┘ └─────────────┘ └──────────────┘             │
│                      │  ┌ Black Switch ┐ ┌ Topre Purple ┐ ┌ Crystal Purple ┐        │
│                      │  └──────────────┘ └──────────────┘ └────────────────┘        │
└──────────────────────┴───────────────────────────────────────────────────────────────┘
```

- Sidebar 226 logical px, fixed; main content scrolls vertically with a thin overlay scrollbar when the window is shorter than the content (default window aims to fit everything at 100% on 1080p; scroll works on small/high-DPI screens).
- Live keyboard: 16-unit wide, 5-row 65% layout (61 keys) mapped to registry IDs, 5 px key gaps, key height 40 px, unit width computed from panel width so it never overflows. Keycaps have a subtle 3D lower lip, gradient face and highlight border; pressed state drops 2 px, fills with pack accent and glows; hover lightens.
- Hero: rounded 18 px panel with pack-tinted gradient, custom-drawn stylized mechanical switch illustration (housing, cross stem in pack color, spring/contact hints, soft radial glow), live pulse bars that decay only while active.
- Pack cards: 3 columns, ~82 px tall, color swatch with mini switch glyph, name, character line, material/switch tag, selected check. Hover brightens border. Footer notes source licensing.
- Text hierarchy: header 27 px semibold, pack title 29–30 px bold, section headers 14–15 px semibold, body 12–13 px, micro-labels 10 px uppercase with spacing (manual tracking via per-char draw or simplified uppercase small text).
- Colors:
  - canvas `#0F1116`, sidebar `#13151B`, panel `#181B23`, card `#1C2029`, card hover `#222735`, border `#2A2F3D`
  - primary text `#F3F5FA`, secondary `#9AA3B5`, dim `#6C7588`
  - brand red `#FF4B4B`; success green `#3DDC97`; amber warning `#FFB454`
  - pressed/accent text contrast checked (white on #FF4B4B; for lighter accents use dark text or darker accent variant for fills)
- Accessibility considerations: generous hit targets (≥ 32 px height), visible selected/hover/pressed states, mute not conveyed by color alone (text "Muted"/"Sounds Off", tooltip, toast), keyboard shortcuts through Windows (Alt+F4 closes to tray) documented, high contrast palette; custom controls do not expose UIA names in v1.0.0 (documented limitation).

## UX flow details

1. **First run:** window opens showing Red Switch selected, Sounds On, volume 70, live keyboard; no onboarding gate, no account. Typing immediately makes sounds.
2. **Switch pack:** click a card (or press keyboard while focused) — engine gets the pack immediately; UI updates hero/cards/keyboard accent; a preview click plays through the same engine path so the user hears the new switch.
3. **Volume:** sidebar slider; adjusting while muted updates stored level but stays silent.
4. **Mute:** header switch, tray menu, or Ctrl+Alt+M from any app. Toast confirms. Physical key presses still animate the live keyboard while muted, proving input is alive without sound.
5. **Preview:** "Hear preview" plays a Space click (down+up) on the current pack; clicking keycaps plays key-down on press and key-up on release.
6. **Closing:** X hides to tray with a balloon; continue typing anywhere; tray click reopens; tray Quit exits. `--background` starts hidden (used by Start with Windows).
7. **Credits:** sidebar link opens modal with app privacy statement, Mechvibes attribution, CC BY 4.0 notice, modification note, trademark disclaimer, "Open mechvibes.com" and "Close".
8. **Errors:** audio unavailable → sidebar status "Audio unavailable · retrying" + toast; input registration failure → status "Input unavailable" + toast. App stays open so errors are visible and recoverable.

## Risk register (UI)

| Risk | Mitigation |
|---|---|
| GDI+ loading/linking issues on GNU toolchain | Link `gdiplus` import library statically available in rust-mingw; initialize once on UI thread (`GdiplusStartup`), test paint path in `--selftest`/screenshot. |
| Full-client GDI+ repaint cost on very large 4K windows | Only runs on input/events; measured; double-buffer avoids flicker. Even at 4K, repaints are event-driven. Could cache static layers later if needed. |
| Fonts missing (Segoe UI Semibold) | Resolve families with fallback chain to Segoe UI and generic sans; verify on target Windows 10/11. |
| DPI scaling blur or overflow at 150% | Per-Monitor V2 manifest, logical layout scaled via world transform, min logical width enforced, main content scrolls. Test at 100%/150% via simulated scale or Windows settings if possible. |
| Custom controls inaccessible via keyboard/screen reader | Documented v1 limitation; core state also reachable via tray menu and hotkey; hit targets and contrast are solid. Future: UIA provider or standard controls. |
| Tray icon missing after Explorer restart | Handle `TaskbarCreated` and re-add. |
| Autostart path stale after moving portable app | Run key rewritten whenever app starts with setting on; uninstaller removes Run value. |
| Slider drag lost outside window | `SetCapture`/`ReleaseCapture`; persist only on mouse-up. |
