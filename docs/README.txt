CLACKWAVE 1.2.0 - mechanical keyboard sounds for Windows
=========================================================

Clackwave plays mechanical-keyboard click sounds whenever you type in any
application. Choose from 23 keyboard sound packs (built-in Mechvibes switch
recordings plus community packs), hear a preview, and tune the volume. It is a
single small native Windows program: no account, no network connection, no
telemetry, no Electron or WebView.

Every one of 127 keys (letters, numbers, modifiers, numpad, navigation, F1-F24,
media keys and international keys) has its own press sound and its own release
sound, and each pack has 127 unique press and 127 unique release waveforms.
Keys with their own untouched recording use it as-is; keys that share a
recording upstream (for example numpad twins) or that a pack does not define
use subtly tuned variants of a related key's recording. Packs that only record
key presses get a soft release sound derived from the same press recording.
The default pack is Red Switch.

Keyboard language (English / Spanish)
-------------------------------------
The on-screen keyboard follows your keyboard language:
- Auto (default): uses the Spanish layout when the Windows default input
  language is a Spanish keyboard layout (any Spanish variant: Spain, Latin
  America, etc.); otherwise the English (US) layout.
- English: English (US) labels.
- EspaÃ±ol: Spanish (Spain, ISO) labels, including the Ã‘, Ã‡, Â¡, Â¿, Â´ Â¨ and ` ^
  keys, AltGr on the right Alt key, and the extra < > key next to the left
  Shift in the on-screen keyboard.

Choose Auto, English or EspaÃ±ol under "KEYBOARD LANGUAGE" in the sidebar. The
choice is saved as language=auto / english / spanish in settings.ini. Sounds
themselves are tied to physical keys, so they work the same in every layout;
the setting changes the keyboard legends and labels. On layouts where AltGr is
sent as Ctrl+Alt, AltGr+M triggers the mute hotkey.

System requirements
-------------------
- Windows 10 or Windows 11, 64-bit (x64).
- Any working audio output device (shared-mode WASAPI). Headphones recommended
  for the best experience and so the sounds do not disturb others.

Getting started (portable ZIP)
------------------------------
1. Extract the whole ZIP folder to a writable place, for example D:\Apps\Clackwave.
   Keep all files together.
2. Start Clackwave.exe.
3. Pick a sound card ("All sound packs"; use the mouse wheel to scroll through
   the full list) and press "Hear preview", or just start typing.
4. Closing the window keeps Clackwave running in the notification area
   (system tray, near the clock). Left-click the tray icon to reopen it,
   right-click it to switch sounds on/off or to quit.

In the portable package, settings are saved in a "data" folder next to the
program (made possible by the small "portable.flag" marker file that ships in
the ZIP). Nothing is installed and nothing is written to AppData.

Getting started (installer)
---------------------------
1. Run Clackwave-1.2.0-Setup-x64.exe.
2. Choose where to install it. The suggested folder is D:\Program Files\Clackwave
   when drive D: exists, otherwise the standard Program Files folder. You can
   change it.
3. Optional: clear the desktop shortcut task if you do not want a desktop icon.
4. Start Clackwave from the Start Menu or the desktop shortcut.

The uninstaller is in Settings > Apps (Installed apps) or in the Start Menu
folder. Uninstalling keeps your settings in %APPDATA%\Clackwave, so a later
reinstall remembers your pack, language and volume. Delete that folder yourself
if you want a completely clean removal.

Using Clackwave
---------------
- Volume: drag the "Master volume" slider in the left sidebar.
- Keyboard language: choose Auto, English or EspaÃ±ol in the sidebar.
- Sounds on/off: click the switch in the top-right corner, right-click the tray
  icon, or press Ctrl+Alt+M in any application.
- Sound packs: click a card. It loads immediately and plays a short preview
  (unless sounds are off); scroll the main area with the mouse wheel to reach
  all 28 packs.
- Live keyboard: click any keycap on the on-screen keyboard to hear that key;
  physical key presses light up as you type. The title shows the active layout
  (English (US) or EspaÃ±ol (ES)).
- Start with Windows: switch it on to let Clackwave start hidden in the tray
  when you sign in. It only plays sounds; the window stays hidden until you
  open it.
- Credits & licenses: shows the sound recording credits and license details.

Settings file
-------------
Portable package:  <folder containing Clackwave.exe>\data\settings.ini
Installed version: %APPDATA%\Clackwave\settings.ini

The file is plain text (pack, volume, muted, start_with_windows,
close_hint_shown, language). It can be edited while Clackwave is closed. You
can also start Clackwave with --data-dir <folder> to use a different settings
folder.

Privacy
-------
Clackwave reads physical key presses only to choose a sound and light up the
on-screen keyboard. Keys are never stored, sent or turned into text. There is
no network code, no account, no cloud and no telemetry. Software-injected
keystrokes (for example from on-screen keyboards or automation) are ignored by
default. Only the optional diagnostic switches --trace-file and
--allow-injected (meant for testing) write timing or key IDs, and only to the
file and folder you specify. Clackwave cannot see keys typed on the secure
desktop (Ctrl+Alt+Del, UAC prompts, the lock screen) or in elevated
(administrator) windows, because Windows blocks lower-privilege apps from
receiving that input. The seven media keys work when your keyboard sends them
as standard keyboard keys (most do); keyboards and laptops that report media
keys only as separate consumer-control buttons may not trigger sounds for them.

Troubleshooting
---------------
- No sound? Check that the Sounds switch says "Sounds On", volume is up, the
  Windows volume mixer is not muted for Clackwave, and an output device is
  connected. Clackwave plays through your current default playback device and
  follows it when you switch devices (for example plugging in headphones) within
  about a second; if a device disappears, playback resumes when a default device
  is available again.
- Delay or crackle? Close other heavy audio applications; Clackwave requests
  the smallest shared-mode buffer your audio driver supports (often about
  10-22 ms). The sound has to wait for that shared-mode buffer to play, so the
  total delay from key press to sound is roughly the input time plus buffer
  (about 27-32 ms on the test PC). Bluetooth headphones add their own wireless
  delay that no app can remove; use wired speakers or headphones for the
  tightest feel.
- Playing on the wrong device after plugging in headphones? Clackwave checks
  the Windows default playback device about once per second and switches to the
  new default; give it a second. There is no device picker in the app.
- Spanish keyboard shows English labels in Auto mode? If Windows' default input
  language is set to a non-Spanish layout, choose "EspaÃ±ol" in the sidebar;
  "Auto" follows the default input language (Settings > Time & language >
  Language & region), not the active window's layout.
- AltGr+M on layouts where AltGr is Ctrl+Alt? That key combination is the
  mute/unmute hotkey, so use the Sounds switch or the tray menu instead.
- Start with Windows does not work? Turn the switch off and on again; it
  writes the standard HKCU\Software\Microsoft\Windows\CurrentVersion\Run entry.
- "Windows protected your PC" when starting the installer or app: builds are
  not code-signed (no certificate is available for this project). Click
  "More info" then "Run anyway".
- Antivirus or corporate policy blocking it? Clackwave installs nothing hidden
  and uses only standard Windows APIs. You can also run the portable ZIP.
- Running Clackwave on a PC without installing: copy the portable ZIP folder
  and run Clackwave.exe; keep the licenses and CREDITS.md with it.

Command line switches
---------------------
  --version            Print the version and exit.
  --help               Print help and exit.
  --background         Start hidden in the tray (used by Start with Windows).
  --data-dir <folder>  Store settings.ini in <folder>.
  --trace-file <file>  Testing/diagnostics: write a timing + key-ID trace.
  --selftest           Run automated audio/input checks and exit (0 pass, 1 fail,
                       2 no audio device).
  --report <file>      With --selftest: write the JSON report to <file>.
  --allow-injected     Testing only: also react to software-injected keystrokes.

Credits and licenses
--------------------
Keyboard sounds from Mechvibes (https://mechvibes.com), recorded by Hai Nguyen
(10 built-in packs, CC BY 4.0), plus 11 community sound packs under CC BY 4.0 or
MIT (authors: 502, Morg, a1. â˜†, l7, Yaman, xevly, eatyourfood1 and NERF MAN), and 2 laptop packs made from a CC0 MacBook Pro recording by khenshom.
Recordings were sliced per key, trimmed, loudness leveled; duplicate or missing
keys received tuned per-key variants, and press-only packs received derived soft
release sounds. Per-pack credits, source links and license details are in
CREDITS.md. Full license texts: licenses\CC-BY-4.0.txt, licenses\MIT.txt and
licenses\Apache-2.0.txt. The open-source Rust crates linked into the program and
their license texts are listed in licenses\THIRD-PARTY-NOTICES.txt. Clackwave's
own code is MIT licensed. Clackwave is not affiliated with or endorsed by
Mechvibes, robolab.io, community pack authors or any switch or keyboard
manufacturer.

Version 1.2.0 - Offline by design.
