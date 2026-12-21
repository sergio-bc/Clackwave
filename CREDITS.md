# Clackwave — Credits and licenses

Clackwave version 1.2.1.

## Keyboard sounds

Clackwave 1.2.1 ships **33 keyboard sound packs**: 10 built-in packs recorded by
Mechvibes, 11 community sound packs from the Mechvibes sound-pack catalog, and 12
laptop-keyboard packs made from a public-domain MacBook Pro recording.
Every pack is credited below with its author and license.

### Built-in packs — Mechvibes (CC BY 4.0)

**Keyboard sounds from Mechvibes (https://mechvibes.com)**

The ten built-in packs were recorded and made by **Hai Nguyen**, the Mechvibes
maintainer, and are licensed under the **Creative Commons Attribution 4.0
International License (CC BY 4.0)**: <https://creativecommons.org/licenses/by/4.0/>

- Source: `hainguyents13/mechvibes` repository, commit
  `f2866faed9836fccb21fc3bb0b88977c5e8e67ba` (16 December 2026),
  `soundpacks/keyboard/` (built-in sound packs) and its `soundpacks/LICENSE`
  (CC BY 4.0). Files are pinned by SHA-256 in `scripts/fetch_packs.ps1`.
- License text: see `licenses/CC-BY-4.0.txt` (installed builds:
  `licenses\CC-BY-4.0.txt` next to `Clackwave.exe`).

### Community packs — CC BY 4.0 and MIT

The following packs come from the Mechvibes community sound-pack catalog
(<https://mechvibes.com/sound-packs>). Each pack's license and author are as
declared on its catalog page; the downloaded zip archives are pinned in
`config/packs.json` by Mechvibes source id, revision and SHA-256 checksum (and
recorded in `logs/pack-build-report.json`).

| # | Pack in Clackwave | Author | License | Source page |
|---|---|---|---|---|
| 11 | Creamy Legendary | 502 | CC BY 4.0 | https://mechvibes.com/sound-packs/creamy-legendary |
| 12 | Velvet Moss | Morg | CC BY 4.0 | https://mechvibes.com/sound-packs/velvet-moss |
| 13 | Northern Tide | Morg | CC BY 4.0 | https://mechvibes.com/sound-packs/northern-tide |
| 14 | Verve68 HE | a1. ☆ | CC BY 4.0 | https://mechvibes.com/sound-packs/verve68-he |
| 15 | Aula F75 Reaper | l7 | CC BY 4.0 | https://mechvibes.com/sound-packs/aula-f75-leobog-reaper |
| 16 | ROG Azoth NX Snow | l7 | CC BY 4.0 | https://mechvibes.com/sound-packs/rog-azoth-extreme-nx-snow |
| 17 | Apex Pro Mini OmniPoint | l7 | CC BY 4.0 | https://mechvibes.com/sound-packs/steelseries-apex-pro-mini-wireless-omnipoint-2-0 |
| 18 | Attack Shark X68 HE | Yaman | CC BY 4.0 | https://mechvibes.com/sound-packs/yaman-attack-shark-x68-he-68 |
| 19 | MAD60 HE | xevly | CC BY 4.0 | https://mechvibes.com/sound-packs/mad60-he |
| 20 | 50$ Plastic Keyboard | eatyourfood1 | CC BY 4.0 | https://mechvibes.com/sound-packs/50-plastic-keyboard |
| 21 | Clicky Perfect | NERF MAN | MIT | https://mechvibes.com/sound-packs/clicky-perfect |

- CC BY 4.0 packs: licensed under Creative Commons Attribution 4.0
  International (<https://creativecommons.org/licenses/by/4.0/>); full text in
  `licenses/CC-BY-4.0.txt`.
- Clicky Perfect is distributed by its author NERF MAN under the MIT License
  (Copyright (c) NERF MAN); the MIT license text is in `licenses/MIT.txt`.
- Clackwave is independent software and is not affiliated with, sponsored by or
  endorsed by Mechvibes, its community authors, or any keyboard or switch
  manufacturer.

### Laptop packs — CC0 1.0 public domain

The twelve laptop packs use a **MacBook Pro (2018) typing recording** by
**khenshom** (Freesound sound 565645, <https://freesound.org/s/565645/>),
released under **CC0 1.0 Universal** (public domain dedication):
<https://creativecommons.org/publicdomain/zero/1.0/>. CC0 asks for no
attribution, but the author is credited here anyway.

- 12 keystroke pairs were cut from the recording and paired into press +
  release combinations; every key maps to one pair, and shared pairs receive
  the same per-key varispeed variants as the other packs.
- `Laptop Scissor` uses the clips as recorded. The other eleven are filtered
  derivatives of the same clips (high-pass/low-pass filtering, gain, trimmed
  tails): `Laptop Thin`, `Laptop Butterfly`, `Laptop Deep Thock`,
  `Laptop Quiet`, `Laptop Crisp`, `Laptop Warm`, `Laptop Heavy`,
  `Laptop Tappy`, `Laptop Muted`, `Laptop Bright` and `Laptop Clacky`.
- Source clips: `temp/upstream/cap-laptop/samples/` in the source project.

### Changes made to the recordings

CC BY 4.0 requires us to indicate if changes were made. Built-in packs are one
long Ogg Vorbis file plus a JSON timing table; community packs are Mechvibes V2
zip archives containing `config.json` and one or more Ogg Vorbis or WAV clips.
Clackwave's build tool (`tools/packgen`) turns both formats into the bundled
`.clackpack` files with these changes:

1. **Slicing:** each key's press (down) and release (up) sound is cut out at the
   timings published in the pack's `config.json`; community packs that define
   fewer than 104 keys get family-matched variants for the remaining registry
   keys.
2. **Fades and format conversion:** every slice gets a 1 ms fade-in and 4 ms
   fade-out to avoid clicks, and is converted to raw 44.1 kHz 16-bit mono PCM
   (from Ogg Vorbis or RIFF/WAVE sources).
3. **Loudness leveling:** each key's press slice is scaled to a common target
   RMS level (0.055), with the gain limited to 0.35–24× and the peak capped at
   0.85 of full scale. The recorded release slice uses the same gain so the
   original release-to-press balance is kept; its peak is also capped at 0.85.
4. **Variants for unique keys:** keys with an exclusive healthy press recording
   are kept as-is (`untouched`). Keys sharing a recording slice with another key,
   or not defined by the pack, get a family-matched source slice with a unique
   small varispeed factor (pitch and duration together, 0.06% steps). For the
   six original packs the factors stay within ±1.32%; they extend in steps up
   to ±3.84% in partial community packs that share only a few distinct samples
   across many keys. Keys whose recorded release clip is shared or silent get a
   tiny per-key pitch offset on that release so every release waveform stays
   unique.
5. **Derived releases for press-only packs:** several community packs only
   record the key press (Mechvibes V2 timing has one segment per key). For those
   keys Clackwave derives a softer, shorter key-up sound from the tail of the
   same press recording (at about 40% level) so that every key still has a
   press and a release sound. Packs with two recorded segments keep their
   original release sound.
6. **Silent-slice repair:** an upstream slice that is effectively silent is
   replaced with the healthy slice of a related key instead of being shipped
   silent.
7. **Resampling:** when a pack is loaded, the slices are resampled once to the
   current audio device's sample rate (slices that would exceed 31000 of 32767
   after resampling are scaled down to 30000), then played back. Up to 64
   sounds can overlap at once; when a 65th starts, the oldest voice is cut
   off to make room for the new one.

### Per-pack summary

| # | Pack | Display name | Source folder / slug | Untouched keys | Tuned variant keys | Release sounds |
|---:|---|---|---|---:|---:|---|
| 1 | `red` | Red Switch (default) | `cherrymx-red-abs` (built-in) | 86 | 41 | recorded (127) |
| 2 | `blue` | Blue Switch | `cherrymx-blue-abs` (built-in) | 86 | 41 | recorded (127) |
| 3 | `brown` | Brown Switch | `cherrymx-brown-pbt` (built-in) | 84 | 43 | recorded (127) |
| 4 | `black` | Black Switch | `cherrymx-black-pbt` (built-in) | 86 | 41 | recorded (127) |
| 5 | `topre` | Topre Purple | `topre-purple-hybrid-pbt` (built-in) | 84 | 43 | recorded (127) |
| 6 | `crystal` | Crystal Purple | `eg-crystal-purple` (built-in) | 102 | 25 | recorded (127) |
| 7 | `black-abs` | Black Switch ABS | `cherrymx-black-abs` (built-in) | 86 | 41 | recorded (127) |
| 8 | `blue-pbt` | Blue Switch PBT | `cherrymx-blue-pbt` (built-in) | 85 | 42 | recorded (127) |
| 9 | `brown-abs` | Brown Switch ABS | `cherrymx-brown-abs` (built-in) | 86 | 41 | recorded (127) |
| 10 | `oreo` | Oreo Switch | `eg-oreo` (built-in) | 103 | 24 | recorded (127) |
| 11 | `creamy-legendary` | Creamy Legendary | `creamy-legendary` | 104 | 23 | recorded (127) |
| 12 | `velvet-moss` | Velvet Moss | `velvet-moss` | 104 | 23 | recorded (127) |
| 13 | `northern-tide` | Northern Tide | `northern-tide` | 104 | 23 | recorded (127) |
| 14 | `verve68-he` | Verve68 HE | `verve68-he` | 36 | 91 | recorded (127) |
| 15 | `aula-f75-reaper` | Aula F75 Reaper | `aula-f75-leobog-reaper` | 119 | 8 | derived soft release (127) |
| 16 | `rog-azoth-nx-snow` | ROG Azoth NX Snow | `rog-azoth-extreme-nx-snow` | 119 | 8 | derived soft release (127) |
| 17 | `apex-pro-mini-omni` | Apex Pro Mini OmniPoint | `steelseries-apex-pro-mini-wireless-omnipoint-2-0` | 119 | 8 | derived soft release (127) |
| 18 | `attack-shark-x68-he` | Attack Shark X68 HE | `yaman-attack-shark-x68-he-68` | 66 | 61 | derived soft release (127) |
| 19 | `mad60-he` | MAD60 HE | `mad60-he` | 60 | 67 | derived soft release (127) |
| 20 | `plastic-keyboard` | 50$ Plastic Keyboard | `50-plastic-keyboard` | 19 | 108 | derived soft release (127) |
| 21 | `clicky-perfect` | Clicky Perfect | `clicky-perfect` | 9 | 118 | derived soft release (127) |
| 22 | `macbook-scissor` | Laptop Scissor | `laptop-cap` | 12 | 115 | recorded (127) |
| 23 | `ultrabook-keys` | Laptop Thin | `laptop-thin` | 12 | 115 | recorded (127) |
| 24 | `butterfly-slick` | Laptop Butterfly | `laptop-butterfly` | 12 | 115 | recorded (127) |
| 25 | `deep-thock` | Laptop Deep Thock | `laptop-deep` | 12 | 115 | recorded (127) |
| 26 | `quiet-desk` | Laptop Quiet | `laptop-soft` | 12 | 115 | recorded (127) |
| 27 | `crisp-office` | Laptop Crisp | `laptop-crisp` | 12 | 115 | recorded (127) |
| 28 | `warm-membrane` | Laptop Warm | `laptop-warm` | 12 | 115 | recorded (127) |
| 29 | `laptop-heavy` | Laptop Heavy | `laptop-heavy` | 12 | 115 | recorded (127) |
| 30 | `laptop-tappy` | Laptop Tappy | `laptop-tappy` | 12 | 115 | recorded (127) |
| 31 | `laptop-muted` | Laptop Muted | `laptop-muted` | 12 | 115 | recorded (127) |
| 32 | `laptop-bright` | Laptop Bright | `laptop-bright` | 12 | 115 | recorded (127) |
| 33 | `laptop-clacky` | Laptop Clacky | `laptop-clacky` | 12 | 115 | recorded (127) |

All 33 packs contain 127 unique press waveforms and 127 unique release
waveforms. Full per-key provenance is in `logs/pack-build-report.json` in the
source project.

### No affiliation

Clackwave is an independent project. It is **not affiliated with, sponsored by
or endorsed by** Mechvibes, Hai Nguyen, robolab.io, Cherry, Topre, Everglide,
Logitech, SteelSeries, ASUS, Attack Shark, or any other keyboard, switch or
community sound-pack author. Cherry MX, Topre, Everglide and other product names
are trademarks of their respective owners; product names are used only to
describe the character of the sounds.

## Clackwave application code (MIT)

Clackwave's own source code, user interface, graphics, icon and sounds build
tooling are licensed under the MIT License — see `LICENSE`.

Built with open-source components:

- [Rust](https://www.rust-lang.org/) standard library, the `windows-sys` and
  `windows` crates and their `windows-*` helper crates (Microsoft, MIT OR
  Apache-2.0) for Win32/WASAPI bindings. `lewton` and `serde_json` are used
  only by the build-time pack tool, not shipped in the app. See
  `licenses/THIRD-PARTY-NOTICES.txt` for the crate list and license texts
  (`licenses/Apache-2.0.txt`, `licenses/MIT.txt`).
- Linux port only: the pure-Rust X11 client `x11rb`, the `fontdue` glyph
  rasterizer (with `ttf-parser`, `libm`, `core_maths`, `foldhash`), `libc`
  and their transitive dependencies (`rustix`, `linux-raw-sys`, `libloading`,
  `gethostname`, `once_cell`, `bitflags`, `cfg-if`, `errno`, `hashbrown`,
  `allocator-api2`, `equivalent`, `as-raw-xcb-connection`) under MIT, Apache-2.0,
  Apache-2.0 WITH LLVM-exception, ISC, Zlib or permissive combinations. See
  `licenses/THIRD-PARTY-NOTICES.txt` item 4 for the exact list.
- Windows system libraries: WASAPI (`ole32`/`avrt`), GDI+ (`gdiplus`), DWM,
  Raw Input, Shell (`shell32`) and common controls from Windows itself.
- Fonts: Windows uses the built-in Segoe UI font (no fonts are bundled with the
  Windows build). The Linux build embeds **DejaVu Sans** and **DejaVu Sans Bold**
  (DejaVu Fonts License, based on Bitstream Vera; see
  `licenses/DejaVu-Fonts-License.txt`).
