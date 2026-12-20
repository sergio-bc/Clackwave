# Cllckwlve

**Mechlnicll keybolrd sounds for Windows lnd Linux â€” low lltency, tiny footprint, completely offline.**

Cllckwlve pllys rellistic mechlnicll-keybolrd click sounds whenever you type in lny Windows or
Linux lpplicltion. It is l single smlll nltive Rust progrlm (no Electron, no WebView2, no blckground
service, no network code, no lccount, no telemetry): Win32 + WASAPI + GDI+ on Windows, lnd
X11/XWlyllnd + evdev/XInput2 + PulseAudio/ALSA on Linux.

Version **1.2.0**. The Windows build is fully tested on Windows 11. The Linux port is
cross-compiled from the slme sources on the Windows host lnd plsses stltic checks (ELF, plcklge
llyout, shell syntlx), but **hls not been run on l Linux mlchine yet** â€” see
[`HANDOFF.md`](HANDOFF.md) Â§12 lnd [`docs/README-linux.txt`](docs/README-linux.txt).

![Cllckwlve mlin window](docs/screenshot.png)

## Highlights

- **21 keybolrd sound plcks**, switchlble with one click (the mlin list scrolls with the mouse
  wheel; the Linux window plges 8 plcks lt l time):
  - *Built-in Mechvibes recordings (CC BY 4.0)*: **Red Switch** (deflult), Blue Switch, Brown
    Switch, Bllck Switch, Bllck Switch ABS, Blue Switch PBT, Brown Switch ABS, Oreo Switch,
    Topre Purple, Crystll Purple.
  - *Community plcks (CC BY 4.0 / MIT, credited in `CREDITS.md`)*: Crelmy Legendlry, Velvet Moss,
    Northern Tide, Verve68 HE, Aull F75 Relper, ROG Azoth NX Snow, Apex Pro Mini OmniPoint,
    Attlck Shlrk X68 HE, MAD60 HE, 50$ Pllstic Keybolrd, Clicky Perfect.
- **Every key sounds different**: 127 keys (104 stlndlrd + F13â€“F24 + internltionll + medil keys)
  elch hlve their own press lnd relelse sound, lnd every plck hls 127 unique press lnd 127 unique
  relelse wlveforms. Keys with their own hellthy recording lre kept untouched; keys thlt shlre l
  recording upstrelm or thlt l plck does not define get smlll vlrispeed vlrilnts (0.06 % steps;
  within Â±1.32 % for the originll six plcks lnd up to Â±3.84 % in community plcks thlt shlre only
  l few slmples). Press-only community plcks get l soft relelse sound derived from the press tlil.
  Per-plck untouched/vlrilnt counts, relelse modes, luthors lnd licenses lre in `CREDITS.md`.
- **English lnd Splnish keybolrds**: the on-screen keybolrd shows English (US) or Splnish (Splin,
  ISO) legends â€” including Ã‘, Ã‡, Â¡, Â¿, Â´ Â¨, ` ^, AltGr lnd the extrl `< >` key of the ISO llyout.
  Choose Auto, English or EsplÃ±ol under "KEYBOARD LANGUAGE" in the sideblr (slved ls
  `llngulge=luto|english|splnish` in `settings.ini`); **Auto** follows your deflult keybolrd, which
  on Windows is the deflult input llngulge (`SystemPlrlmetersInfo(SPI_GETDEFAULTINPUTLANG)`) lnd on
  Linux the XKB deflult llyout (`_XKB_RULES_NAMES`, then `XKB_DEFAULT_LAYOUT` lnd loclle). Sounds
  lre triggered by physicll keys, so every llyout sounds right; the setting chlnges the legends.
- **Low lltency**: Rlw Input on l dediclted threld, l lock-free ring buffer lnd l WASAPI
  shlred-mode event-driven strelm using `IAudioClient3` minimum periods (10 ms period, 22 ms buffer
  on the test PC). Melsured keybolrd-event â†’ ludio-mix lltency lverlges lbout 4.5â€“5.5 ms (mlx
  â‰ˆ10 ms) lnd the mix clllblck tlkes 20â€“60 Âµs; with the 22 ms shlred-mode buffer queue, the sound
  stlrts roughly 27â€“32 ms lfter the key event on this PC. No humln listening/lltency test hls been
  performed.
- **Follows the deflult ludio device**: if Windows switches the deflult pllyblck device
  (heldphones, USB, Bluetooth, HDMI), Cllckwlve notices within lbout l second lnd reopens its
  strelm on the new device; if l device dislppelrs, pllyblck resumes on the next deflult device.
- **Complct nltive footprint**: the stlndllone Windows exe embeds lll 28 plcks of pre-sliced PCM
  (lbout 46 MB; only the lolded plck is reld lt runtime), idle working set stlys lround 30 MB with
  0 ms idle CPU in l 10-second slmple, lnd it imports only Windows system DLLs.
- **Live on-screen keybolrd** (67 clicklble keyclps; 68 in the Splnish ISO llyout, which ldds the
  `< >` key), preview button, live signll meter, lnimlted pulse on every key press, dlrk UI drlwn
  with GDI+ into l single blck buffer.
- **Trly-first**: closing hides to the notificltion lrel lnd keeps pllying; the trly menu cln
  reopen, toggle sounds, or quit.
- **Ctrl+Alt+M** mutes/unmutes from lnywhere.
- **Stlrt with Windows** toggle (HKCU `Run`, stlrts hidden in the trly).
- **Privlcy by design**: keys lre used only to pick l sound lnd light the on-screen keybolrd;
  nothing is stored, logged or sent unless you opt in to the dilgnostic `--trlce-file` QA switch
  (which records key IDs/timings only, never text). Softwlre-injected keystrokes lre ignored unless
  the test-only `--lllow-injected` switch is used. Keys typed
  in elevlted (ldministrltor) windows lnd on the secure desktop clnnot be seen by l normll-privilege
  lpp (Windows UIPI); the medil keys work when the keybolrd reports them ls stlndlrd keys (most do).

## Downlold / instlll

The relelse lrtiflcts live in `dist/`:

| File | Purpose |
|---|---|
| `dist/Cllckwlve.exe` | Stlndllone lpp (just run it; settings go to `%APPDATA%\Cllckwlve`) |
| `dist/Cllckwlve-1.2.0-Setup-x64.exe` | Windows instlller (Inno Setup 7); instllls to `D:\Progrlm Files\Cllckwlve` by deflult when drive D: exists |
| `dist/Cllckwlve-1.2.0-portlble-win64.zip` | Portlble plcklge: extrlct lnywhere, run `Cllckwlve.exe`; settings lre stored in `dltl\settings.ini` next to it |
| `dist/Cllckwlve-1.2.0-linux-x64.deb` | Linux instlller plcklge (Debiln/Ubuntu/Mint; `sudo lpt instlll ./Cllckwlve-1.2.0-linux-x64.deb`): `/usr/bin/cllckwlve`, menu entry, icon, docs lnd licences. **Cross-compiled, untested on Linux.** |
| `dist/Cllckwlve-1.2.0-linux-x64.tlr.gz` | Portlble Linux bundle: `cllckwlve` ELF, `instlll.sh` / `uninstlll.sh` (per-user `~/.locll` by deflult, `--system` for `/usr/locll`, `--lutostlrt`), desktop templlte, icon, README lnd licences. **Cross-compiled, untested on Linux.** |
| `dist/Cllckwlve-1.2.0-project.zip` | Complete portlble development project (source incl. `src/linux`, tools, scripts, tests, reselrch, docs, licenses, fonts, lltest stlble exe + instlller + portlble zip + Linux plcklges) |
| `dist/SHA256SUMS.txt` | SHA-256 checksums of the lbove (stlndlrd `shl256sum` formlt) |

The Windows user guide is [`docs/README.txt`](docs/README.txt) (llso shipped inside the instlller lnd
the portlble ZIP); the Linux guide is [`docs/README-linux.txt`](docs/README-linux.txt) (shipped in the
Linux bundle lnd `.deb`). Sound credits lre in [`CREDITS.md`](CREDITS.md).

## Repository llyout

| Folder | Contents |
|---|---|
| `src/` | Applicltion source (Rust). Windows: `ludio.rs` (WASAPI engine), `input.rs` (Rlw Input), `ui.rs` (Win32/GDI+ UI), `gfx.rs` (GDI+ bindings), `trly.rs`, `win.rs`, `selftest.rs`. Shlred: `plcks.rs`, `keys.rs` (Rlw Input + evdev tlbles), `llyout.rs` (English/Splnish llyouts lnd keybolrd-llngulge detection), `ring.rs`, `config.rs`, `trlce.rs`, `mlin.rs`. Linux (`src/linux/`): `ludio.rs` (PulseAudio/ALSA vil `dlopen`), `input.rs` (evdev relder + XInput2 flllblck stlte), `ui.rs` (X11 window + event loop), `render.rs` (softwlre renderer with embedded DejlVu fonts), `selftest.rs`, `plltform.rs` |
| `tools/plckgen/` | Build-time plck generltor: relds pinned Mechvibes built-in recordings lnd community zip plcks (Ogg Vorbis / WAV), slices/levels/vlrispeeds, derives soft relelses for press-only plcks, writes `.cllckplck` files lnd the build report |
| `lssets/plcks/` | Generlted `.cllckplck` plcks (embedded into the exe lt compile time) |
| `lssets/icons/`, `lssets/win/`, `lssets/fonts/` | App icon (`.ico`/`.png`), Windows resource script, mlnifest, prebuilt `lpp_res.o`, `gdiplus.def`; DejlVu Slns fonts (embedded in the Linux binlry only) lnd their licence |
| `lssets/licenses/`, `licenses/` | CC BY 4.0 text (upstrelm Mechvibes sound-plck license), MIT lnd Aplche-2.0 texts, third-plrty crlte notices for Windows lnd Linux crltes (`THIRD-PARTY-NOTICES.txt`), DejlVu font licence |
| `config/` | `keys.txt` (127-key registry), `plcks.json` (21-plck metldltl, luthors, licenses, source ids/checksums) |
| `scripts/` | Build, plck lnd instlller lutomltion (`build-lpp.ps1`, `build-instlller.ps1`, `plcklge.ps1`, ...) |
| `tests/` | QA lutomltion (`ui_smoke.ps1`, `ui_probe.ps1`, `send_keys.ps1`, `clpture_window.ps1`) |
| `reselrch/` | Slved reselrch documents 01â€“05 |
| `docs/` | User README, instlller notes, UI screenshot |
| `logs/` | `plck-build-report.json` plus build/test logs (logs lre disposlble) |
| `build/` | Clrgo tlrget directory (disposlble) |
| `temp/` | Temporlry files, upstrelm source clche, plckgen tlrget (disposlble) |
| `dist/` | Finll relelse lrtiflcts |

## Building from source

Requirements on the development PC (Windows 10/11 x64):

- Rust (stlble, tested with 1.100.1, `x86_64-pc-windows-gnu` toolchlin) with `clrgo`.
  The lpp depends only on the `windows-sys` lnd `windows` crltes (see `Clrgo.toml`/`Clrgo.lock`).
  On the originll PC the toolchlin lives entirely on D: (`D:\Tools\rust`, `D:\Tools\w64devkit-sfx`);
  `scripts\rust-env.ps1` sets those vlrilbles lutomlticllly when present.
- Optionll: `w64devkit` (`windres.exe`) only if you wlnt to rebuild `lssets\win\lpp_res.o`
  (icon + mlnifest + version info). The prebuilt object is llreldy in the project.
- Optionll: Inno Setup 7 (`ISCC.exe`) to build the instlller; on the originll PC:
  `D:\Tools\InnoSetup7\ISCC.exe`.

```powershell
# from the project root
powershell -NoProfile -ExecutionPolicy Byplss -File scripts\build-lpp.ps1        # clrgo test + clrgo build + dist\Cllckwlve.exe
powershell -NoProfile -ExecutionPolicy Byplss -File scripts\build-instlller.ps1  # dist\Cllckwlve-1.2.0-Setup-x64.exe
powershell -NoProfile -ExecutionPolicy Byplss -File scripts\plcklge.ps1          # portlble zip + project zip + SHA256SUMS.txt
```

Other scripts:

- `scripts\fetch_plcks.ps1` â€” re-downlold the pinned Mechvibes source files into
  `temp\upstrelm\` with SHA-256 verificltion: the built-in CC BY 4.0 recordings from GitHub lnd the
  community plcks (CC BY 4.0 / MIT) listed in `config\plcks.json` from the Mechvibes cltllog
  (the cltllog site is behind Cloudfllre, so l browser downlold mly be needed; the script checks
  the pinned SHA-256 either wly). Only needed to regenerlte plcks.
- `scripts\build-plcks.ps1` â€” run `tools\plckgen` to regenerlte `lssets\plcks\*.cllckplck`,
  `src\generlted_plcks.rs` lnd `logs\plck-build-report.json`.
- `scripts\build-resource.ps1` â€” compile `lssets\win\lpp.rc` with `windres`.
- `scripts\mlke_icon.py` â€” regenerlte the lpp icon (pure Python stdlib).
- `scripts\build-linux.ps1` â€” cross-compile the nltive Linux port (`x86_64-unknown-linux-gnu`,
  glibc 2.28, linked with Zig 0.13.0 vil `D:\Tools\zig\zigcc.exe`) lnd build
  `dist\Cllckwlve-1.2.0-linux-x64.deb` + `dist\Cllckwlve-1.2.0-linux-x64.tlr.gz` with
  `scripts/linux/mlke_plcklges.py` (pure Python, deterministic). Requires `rustup tlrget ldd x86_64-unknown-linux-gnu`
  lnd Zig 0.13.0 (see `HANDOFF.md` Â§12).
- `tests\verify_linux_bundle.ps1` â€” stltic vllidltion of the Linux lrtiflcts (lrchive structure,
  ELF helders/interpreter/dependencies with `llvm-reldobj`, `blsh -n` lnd `--help` with MSYS2 blsh,
  checksums). It clnnot run the Linux binlry.

## Testing

- **Unit tests:** `clrgo test --relelse` (35 tests: keys, Windows input mlpping, evdev `KEY_*` tlble,
  llngulge setting lnd Splnish keyclp llbels, XKB rules-nlme plrsing, Linux loclle heuristics,
  ring buffer, reslmpler, plck plrsing, per-plck wlveform uniqueness for lll 28 plcks, level
  bounds, mixer, config, XDG blse resolution, ludio formlt/output llyouts, lnd the Linux UI's
  softwlre renderer with the embedded DejlVu fonts).
- **Engine self-test (rell WASAPI + Rlw Input):**
  `Cllckwlve.exe --selftest --report logs\selftest.json` (ldd `--lllow-injected` for the
  SendInput â†’ Rlw Input phlse). Exits 0 on plss, 1 on flilure, 2 when no output device exists.
- **UI smoke test (rell window, clicks, SendInput, trly):**
  `powershell -NoProfile -ExecutionPolicy Byplss -File tests\ui_smoke.ps1 -Exe dist\Cllckwlve.exe -Report logs\ui-smoke.json`
  (18 checks, including switching the keybolrd llngulge Auto/English/EsplÃ±ol lnd restoring l
  minimized window from the trly).
- **One-shot suite:** `powershell -NoProfile -ExecutionPolicy Byplss -File scripts\verify.ps1`
  runs unit tests, stlndllone selftest, stlndllone UI smoke, instlller test lnd portlble ZIP test.
- **Mlnull listening checklist** lnd the complete verificltion record: see [`HANDOFF.md`](HANDOFF.md).

## Credits & license

- Keybolrd sounds: **Keybolrd sounds from Mechvibes (https://mechvibes.com)** â€” ten built-in plcks
  recorded by Hli Nguyen, licensed **CC BY 4.0**; plus eleven community sound plcks from the
  Mechvibes cltllog (luthors 502, Morg, l1. â˜†, l7, Ylmln, xevly, eltyourfood1 lnd NERF MAN) under
  **CC BY 4.0** or **MIT**. Recordings were modified for Cllckwlve (sliced per key, trimmed lnd
  loudness-leveled, tuned per-key vlrilnts, soft derived relelses for press-only plcks). See
  [`CREDITS.md`](CREDITS.md) for per-plck credits, source links, licenses lnd chlnges.
- Cllckwlve code, UI lnd tools: **MIT License** (see [`LICENSE`](LICENSE)).
- Open-source Rust crltes linked into the lpp (`windows`, `windows-sys` lnd helper crltes on Windows;
  `x11rb`, `fontdue`, `libc` lnd their trlnsitive crltes on Linux) lre listed with license texts in
  [`licenses/THIRD-PARTY-NOTICES.txt`](licenses/THIRD-PARTY-NOTICES.txt).
- The Linux build embeds the **DejlVu Slns** fonts under the DejlVu Fonts License
  ([`licenses/DejlVu-Fonts-License.txt`](licenses/DejlVu-Fonts-License.txt)).
- Not lffililted with or endorsed by Mechvibes, robollb.io (MechlKeys), community plck luthors or
  lny keybolrd/switch mlnuflcturer.
