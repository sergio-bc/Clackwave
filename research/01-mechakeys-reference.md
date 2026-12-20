# 01 — MechaKeys reference research

- **Date:** 2026-12-18
- **Purpose:** Understand MechaKeys (the project reference) before designing our own Windows keyboard-sound app.
- **Status:** Research complete. No MechaKeys code, assets, or trademarks are copied into this project.
- **Note (2026-12-19):** Reference research from 2026-12-18, kept unchanged for history.

## Sources consulted

- MechaKeys official v1 site — <https://mechakeys.robolab.io/>
- MechaKeys v2 site — <https://v2.robolab.io/> and changelog — <https://v2.robolab.io/changelog>
- MechaKeys distribution repo and releases — <https://github.com/robolab-io/mechakeys-distro/releases> (latest release v2.4.2, 30 Jan 2024; Windows installer ~72 MB)
- Release notes for v2.4.0 (quoted in the GitHub releases API): <https://api.github.com/repos/robolab-io/mechakeys-distro/releases?per_page=3>
- "MechaKeys and Mechvibes: two free keyboard sound apps compared" — <https://mechvibes.com/blog/mechakeys-alternative>
- KeyCream (macOS switch-sound app with per-key recordings) — <https://projects.halit.org/keycream/> and <https://github.com/halitsever/keycream>
- Mechvibes 3 README and architecture document — <https://github.com/hainguyents13/mechvibes>

## What MechaKeys is

MechaKeys is a closed-source desktop keyboard (and later mouse) **sound simulator** made by robolab.io. It listens to real key presses in the background and plays mechanical-keyboard sounds for them, so any keyboard — including a laptop keyboard — sounds like a mechanical board. The Windows/macOS 2.x app was built on Electron; v2.4.2 (January 2024) is the latest release found. It is part of a wider customization app (themes, wallpapers, overlays in v2/v3).

### Feature summary observed

| Area | MechaKeys behavior |
|---|---|
| Core job | Global background listening; plays mechanical keyboard sounds while typing in any app. |
| Sound mapping | "Plays different sounds for each key category." Downstrokes and upstrokes are separated for immersion. |
| Content model | Free app with free and paid HD sound packs; virtual "keycaps" currency earned by typing (leaderboards, accounts) or bought with real money. Community-driven soundpack requests. |
| Accounts / social | Optional account, keystroke counter, weekly keystroke leaderboards, keycap rewards, Discord/Reddit community. |
| Privacy / telemetry | Closed source. The FAQ says the only keystroke data sent is a count and that it can be disabled completely; clearly the default product is network-connected and account-oriented. |
| UI | Electron-style desktop UI; rotating selection of themes, wallpapers, overlays and sound packs. |
| Packaging | Windows installer around 72 MB (Electron runtime); macOS builds also published. |

The v2.4.0 release notes describe a planned v3 direction: **Headless Mode** (remove the render process to improve performance), **Keyboard Mixer** (mix sound packs per key), **Soundpack Creator**, and an open-source direction. This validates two ideas for our own design: the audio engine must be independent of the UI, and per-key sound control is valuable. Our app goes further by being native and headless-capable from day one.

## Lessons that shaped Clackwave

### Adopt

1. **Background operation in every app.** The core value is that typing anywhere sounds right. Our app listens through Windows Raw Input with `RIDEV_INPUTSINK`, independent of focus.
2. **Downstroke and upstroke are separate sounds.** A key press plays the key-down recording; releasing it plays a quieter key-up recording. This is central to the "real keyboard" feel.
3. **Pack selection is the main interaction.** One click swaps the whole sound character. We make it fast (pre-sliced, embedded packs; no downloads, no account).
4. **A live keyboard preview.** MechaKeys/KeyCream-style live keyboards let users see and hear what each key does. We draw a live 65% keyboard that lights up with physical key presses and plays on click (down on press, up on release).
5. **Sound packs are the product.** We ship six real-recorded switch packs, led by a **Red Switch** pack (Cherry MX Red, ABS keycaps).

### Improve or deliberately leave out

| MechaKeys trait | Clackwave decision | Reason |
|---|---|---|
| Electron UI (tens of MB installer, large runtime memory) | Native Win32 + GDI+ UI in Rust, no webview | Minimal installer, memory and idle CPU; instant startup on any Windows 10/11 PC without WebView2. |
| Closed source, account, leaderboard, virtual currency | Open local-only MIT app; no account, no currency, no network code | Privacy and simplicity. There is nothing to log in to and nothing to phone home. |
| Keystroke counts that can be uploaded | Nothing is stored or sent; keys only pick a sound and update the on-screen highlight | "Private by design" like KeyCream, with no telemetry at all. |
| 72 MB Electron installer / rotating store packs | ~10–12 MB single native exe with six embedded packs; installer compresses it further | Resource efficiency and offline use. |
| "Different sound per key category" | **A distinct pre-loaded waveform for every key** (104 standard keys + 23 extra/legacy/media keys), with down and up strokes | Meets the requirement that each key has a different sound and feels more realistic. |
| Paid packs, keycap gating | All six bundled packs are free and included | We are building a focused utility, not a store. |
| Mouse sounds / wallpapers / overlays / themes | Out of scope for v1.0.0 | Keep the app small, focused and fast; the architecture leaves room to add packs later. |

## What "Red Switch" means in this project

Searches for MechaKeys Red Switch packs mostly surface generic "red linear switch" recordings. For an authentic, legally reusable, well-documented Red pack we use the Mechvibes built-in **CherryMX Red – ABS keycaps** recording set (see `02-sound-packs-and-per-key-design.md`). It is a real recording of a Cherry MX Red keyboard (linear switches, light actuation, ABS keycaps), licensed CC BY 4.0. In our UI the pack is called **Red Switch** and is the default pack.

## Trademark and naming note

- The product name **Clackwave** was chosen after searching for existing keyboard-sound apps. **Clacksmith** was rejected because a macOS app with that name exists (2026); `Thock`, `KeyClack`, `Clacky`, `KeyThock`, `Thocky` and similar names are already in use.
- Switch names (Cherry MX, Topre, Everglide) identify switch types. Our Credits screen states that Clackwave is not affiliated with or endorsed by their manufacturers.
- Mechvibes code was **not** copied. Only its built-in CC BY 4.0 sound recordings are used, with the attribution the license requires.

## Open questions / future opportunities

- Custom/user-imported packs (parse Mechvibes V2 config at runtime) — deferred; current pack format is pre-sliced and embedded for speed and zero runtime decoding.
- Output-device picker — deferred; v1.0.0 uses the current Windows default output device and reopens it on device loss.
- Mouse sounds, ambient mixing, multiple keyboards per device — out of scope for v1.0.0.
