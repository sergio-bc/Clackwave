Clackwave 1.2.0 for Linux
=========================

Clackwave plays mechanical-keyboard click sounds while you type in any application on your
desktop. It is a native Rust application (no Electron, no browser engine, no background
telemetry) with 23 keyboard sound packs and a distinct sound for every key.

Contents
--------
- Native Linux port: X11 / XWayland window drawn in software, evdev keyboard listener (with an
  XInput2 fallback), audio through PulseAudio/PipeWire (libpulse-simple) or ALSA via libasound.
- The same 33 sound packs and 127-key sound registry as the Windows version: ten Mechvibes
  built-in packs (Red Switch is the default, plus Blue, Brown, Black and more) and eleven
  community packs (creamy, thocky, clicky, magnetic and novelty sounds) and twelve laptop packs (MacBook Scissor, Ultrabook Keys), all credited in
  CREDITS.md.
- English (US) and Spanish (ES) on-screen keyboard layouts. Choose Auto, English or EspaÃ±ol under
  "KEYBOARD LANGUAGE" in the sidebar: Auto reads the XKB default layout from the X server
  (_XKB_RULES_NAMES), then XKB_DEFAULT_LAYOUT and the locale; otherwise it uses English.
- Installers: a Debian/Ubuntu .deb package, and a portable .tar.gz bundle with install.sh /
  uninstall.sh for other distributions.


Requirements
------------
- x86_64 Linux with glibc 2.28 or newer.
- An X11 desktop session (Xorg) or an XWayland-capable Wayland desktop. Clackwave opens a normal
  X11 window; a native Wayland surface is not implemented.
- Audio: PulseAudio or PipeWire's pulse layer (libpulse-simple.so.0) is used first; if that
  library or server is unavailable, Clackwave falls back to ALSA (libasound.so.2) on the
  "default" device. Both libraries are loaded at runtime, so they are not hard package
  dependencies of the binary.
- Keyboard input: read access to /dev/input/event* (usually membership in the "input" group).
  Without it, Clackwave tries XInput2 raw key events on X11 as a fallback (this requires an X11
  session; it does not work on pure Wayland).


Install from the .deb package (Debian, Ubuntu, Linux Mint, ...)
---------------------------------------------------------------
    sudo apt install ./Clackwave-1.1.0-linux-x64.deb

or

    sudo dpkg -i Clackwave-1.1.0-linux-x64.deb
    sudo apt-get -f install

This installs /usr/bin/clackwave, a menu entry (/usr/share/applications/clackwave.desktop),
the icon and documentation/licences under /usr/share/doc/clackwave/. Remove it with:

    sudo apt remove clackwave      (or: sudo dpkg -r clackwave)

Settings stay in your home folder and are not removed.


Install from the portable .tar.gz bundle
----------------------------------------
Extract and run the installer:

    tar xzf Clackwave-1.1.0-linux-x64.tar.gz
    cd Clackwave-1.1.0-linux-x64
    ./install.sh

By default this installs for the current user only:
    ~/.local/bin/clackwave
    ~/.local/share/applications/clackwave.desktop
    ~/.local/share/icons/hicolor/256x256/apps/clackwave.png
    ~/.local/share/doc/clackwave/

Options:
    ./install.sh --system       Install to /usr/local (run with sudo)
    ./install.sh --prefix DIR   Install to a custom prefix
    ./install.sh --autostart    Also enable "Start at login" for this user
    ./install.sh --no-desktop   Skip the menu entry and icon
    ./install.sh --uninstall    Remove a previous install (settings are kept)
    ./uninstall.sh [--prefix DIR | --system]

The bundle can also be run without installing: execute ./clackwave directly from the extracted
folder. Settings are then stored in ~/.config/Clackwave (or in data/ next to the binary when a
portable.flag file exists beside it, which the bundle enables).


Keyboard access (recommended)
-----------------------------
To hear every key in every application, Clackwave reads the kernel input devices directly.
Add your user to the "input" group once, then log out and back in:

    sudo usermod -aG input "$USER"

If you skip this, Clackwave still works on X11 desktops by listening to XInput2 raw key events
inside the X server, but that fallback cannot see keys on some configurations and is not
available under native Wayland. The ENGINE card in the window shows which input source is active.


Using Clackwave
---------------
- Pick a sound pack: the pack grid shows 8 cards per page; use the "<" / ">" buttons next to
  "Sound packs" (or the mouse wheel) to flip pages through all 33 packs. Red Switch is the
  default. The choice is saved.
- Keyboard language: choose Auto, English or EspaÃ±ol in the sidebar. The on-screen keyboard
  shows the active layout's legends (the Spanish layout adds the Ã‘, Ã‡, Â¡, Â¿, Â´ Â¨ and ` ^ keys,
  AltGr on right Alt and the extra < > key next to the left Shift).
- Volume: drag the Master Volume slider in the sidebar. Volume has a perceptual (squared) curve.
- Sounds switch, or Ctrl+Alt+M, toggles all sounds on and off (the M keystroke is swallowed on
  Linux while the hotkey is active; modifier keys themselves still make sounds).
- Live keyboard: the on-screen keyboard lights up as you press keys. Click any keycap or press
  "Hear preview" to audition the current pack.
- Start at login: writes or removes ~/.config/autostart/clackwave.desktop
  ($XDG_CONFIG_HOME/autostart if set) with the command "<binary> --background".
- Quit: the Quit button, the window close button, or Ctrl+C in a terminal. Unlike the Windows
  version there is no system-tray icon on Linux; closing the window exits the program.

Settings are stored in settings.ini inside your data folder:
    $XDG_CONFIG_HOME/Clackwave/settings.ini  (or ~/.config/Clackwave/settings.ini)
    .../data/settings.ini  when portable.flag sits next to the binary
    --data-dir <folder> overrides the location
The file is plain text (pack, volume, muted, start_with_windows, close_hint_shown, language) and
is written atomically. "start_with_windows" is reused on Linux to remember the autostart switch;
"language" is auto, english or spanish.


Command line
------------
    clackwave --help
    clackwave --version
    clackwave --data-dir <folder>     Use a different settings folder
    clackwave --background            Start without showing the window; a second launch shows it
    clackwave --selftest [--report file.json]
                                      Run audio/mixer/input checks without opening the window
    clackwave --trace-file <file>     Opt-in diagnostic trace (timings and key/sound IDs only,
                                      never typed text)

Starting clackwave again while it is running asks the existing instance to show its window
(single instance through an X11 selection).

The self-test exits with 0 on success, 1 on a failed check, or 2 when no audio output could be
opened. It feeds synthetic key events into the mixer, checks preview taps, a pack switch and
mute, and reports the measured trigger-to-mix latency in its JSON report. The software-injected
keyboard test is Windows-only and is skipped on Linux.


Linux limitations and notes
---------------------------
- This Linux port was cross-compiled on Windows with the Rust toolchain and Zig's C compiler
  (glibc 2.28 target). It has not been run or tested on a Linux machine by the author; treat
  this build as a first release candidate and report anything that does not work.
- No native Wayland windowing: on Wayland desktops the window runs through XWayland, and global
  key capture relies on evdev (/dev/input) rather than X11.
- No tray icon. There is no minimize-to-tray behaviour; closing the window quits.
- Playback uses the default output device at the time the stream is opened. If the device
  disappears or changes, the write fails and Clackwave reopens the "default" output. There is no
  device picker and no per-device latency control beyond the 25 ms PulseAudio buffer request
  (30 ms ALSA latency request) and 5 ms mixing chunks.
- Keys typed into windows owned by other users or into the secure desktop cannot be seen
  (the X server or kernel does not deliver them to your session).
- Media keys work when the keyboard reports them as regular key codes (KEY_PLAYPAUSE etc.);
  keyboards that only emit consumer-control usages may not trigger sounds for them.
- On layouts where AltGr is reported as Ctrl+Alt, pressing AltGr+M triggers the mute hotkey.
- The UI has no accessibility (screen reader) support; all controls are custom-drawn.
- Fonts DejaVu Sans (regular and bold) are embedded in the binary under the Bitstream Vera /
  DejaVu licence (see licenses/DejaVu-Fonts-License.txt).


Troubleshooting
---------------
- No sound: check the ENGINE card in the sidebar. "Opening audio..." with no output means no
  PulseAudio/PipeWire or ALSA default device could be opened. Make sure pipewire-pulse or
  pulseaudio is running, or that ALSA "default" works (speaker-test -c 2), and check the mixer.
- Keys do not make sounds: check which input source the ENGINE card reports. If it says
  "unavailable", add your user to the "input" group and log in again, or run on an X11 session.
- Delay or crackle: Bluetooth audio adds wireless delay that no application can remove; use
  wired output for the tightest feel.
- "Start at login" has no effect: inspect ~/.config/autostart/clackwave.desktop and your
  desktop's autostart settings. The entry runs the binary with --background.
- Settings file location: run "clackwave --help" or look under ~/.config/Clackwave.


Credits and licences
--------------------
Keyboard sounds from Mechvibes (https://mechvibes.com), recorded by Hai Nguyen (10 built-in
packs, CC BY 4.0), plus 11 community sound packs from the Mechvibes catalog under CC BY 4.0 or
MIT, credited by author and source link in CREDITS.md. Clackwave slices, trims, loudness-levels,
tunes and repairs the recordings, and derives soft release sounds for press-only packs. Clackwave
is independent software and is not affiliated with Mechvibes or the community authors. See
CREDITS.md, LICENSE and the licenses/ folder for full notices.
