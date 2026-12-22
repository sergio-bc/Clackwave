CLACKWAVE 1.2.1
Mechanical keyboard sounds for Windows and Linux
================================================

Clackwave plays mechanical keyboard switch sounds while you type, in any
application. It is a native desktop app written in Rust - no browser engine,
no account, no telemetry.

Project: https://github.com/sergio-bc/Clackwave


What you get
------------
- Mechanical keyboard sounds system-wide, as you type.
- 33 embedded sound packs: 21 original Mechvibes packs plus 12 "Laptop ..."
  packs made from a CC0 MacBook Pro 2018 recording by khenshom
  (Freesound 565645).
- A live on-screen keyboard: press keys or click keys to play them, and use
  "Hear preview" for the current pack.
- Optional in-app updates on Windows: Clackwave checks GitHub for a newer
  release at startup (at most once a day) and can install it from
  Settings > Updates after verifying the download's SHA-256. The automatic
  check can be turned off in Settings > Updates.


Using Clackwave
---------------
1. Run Clackwave.exe (on Linux, the clackwave binary).
2. On Windows, Clackwave keeps running in the notification area (the tray).
3. Choose a sound pack and type anywhere.

The sidebar has three pages:

- Home     Live on-screen keyboard, sound pack grid and "Hear preview".
- Settings Volume, pack selection, start with Windows, administrator mode,
           updates (check now, update now, automatic checks on/off).
- About    The version and a key-press counter.


Administrator mode
------------------
Administrator mode is optional. When it is enabled, Clackwave restarts
elevated so sounds also play when you type into elevated windows (for
example Task Manager or an administrator command prompt). Clackwave starts
normally; the elevated copy is launched on request with ShellExecute
"runas".

When administrator mode is on, "start with Windows" prefers a logon
scheduled task with the highest privileges. Otherwise it uses the HKCU Run
key.


System requirements
-------------------
- Windows 10 or 11 (64-bit), or a Linux desktop with X11.
- A working audio output device.
- Headphones are recommended so the sounds do not disturb others.


Troubleshooting
---------------
- No sound? Check that sounds are on, the volume is up, and the Windows
  volume mixer is not muting Clackwave.
- No sound in elevated windows? Turn on administrator mode in Settings.
- Delay or crackle? Bluetooth headphones add wireless delay that no app can
  remove; use wired output for the tightest feel.


Credits and licenses
--------------------
Keyboard sounds from Mechvibes (https://mechvibes.com) and community
authors, plus 12 laptop packs derived from a CC0 recording by khenshom
(Freesound 565645). Sound packs have their own licenses; full credits,
source links and license texts are in CREDITS.md and the licenses folder.

Clackwave's own code is MIT licensed (see LICENSE).
