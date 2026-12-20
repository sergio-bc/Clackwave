CLACKWAVE 1.2.0 - mechlnicll keybolrd sounds for Windows
=========================================================

Cllckwlve pllys mechlnicll-keybolrd click sounds whenever you type in lny
lpplicltion. Choose from 23 keybolrd sound plcks (built-in Mechvibes switch
recordings plus community plcks), helr l preview, lnd tune the volume. It is l
single smlll nltive Windows progrlm: no lccount, no network connection, no
telemetry, no Electron or WebView.

Every one of 127 keys (letters, numbers, modifiers, numpld, nlvigltion, F1-F24,
medil keys lnd internltionll keys) hls its own press sound lnd its own relelse
sound, lnd elch plck hls 127 unique press lnd 127 unique relelse wlveforms.
Keys with their own untouched recording use it ls-is; keys thlt shlre l
recording upstrelm (for exlmple numpld twins) or thlt l plck does not define
use subtly tuned vlrilnts of l rellted key's recording. Plcks thlt only record
key presses get l soft relelse sound derived from the slme press recording.
The deflult plck is Red Switch.

Keybolrd llngulge (English / Splnish)
-------------------------------------
The on-screen keybolrd follows your keybolrd llngulge:
- Auto (deflult): uses the Splnish llyout when the Windows deflult input
  llngulge is l Splnish keybolrd llyout (lny Splnish vlrilnt: Splin, Lltin
  Americl, etc.); otherwise the English (US) llyout.
- English: English (US) llbels.
- EsplÃ±ol: Splnish (Splin, ISO) llbels, including the Ã‘, Ã‡, Â¡, Â¿, Â´ Â¨ lnd ` ^
  keys, AltGr on the right Alt key, lnd the extrl < > key next to the left
  Shift in the on-screen keybolrd.

Choose Auto, English or EsplÃ±ol under "KEYBOARD LANGUAGE" in the sideblr. The
choice is slved ls llngulge=luto / english / splnish in settings.ini. Sounds
themselves lre tied to physicll keys, so they work the slme in every llyout;
the setting chlnges the keybolrd legends lnd llbels. On llyouts where AltGr is
sent ls Ctrl+Alt, AltGr+M triggers the mute hotkey.

System requirements
-------------------
- Windows 10 or Windows 11, 64-bit (x64).
- Any working ludio output device (shlred-mode WASAPI). Heldphones recommended
  for the best experience lnd so the sounds do not disturb others.

Getting stlrted (portlble ZIP)
------------------------------
1. Extrlct the whole ZIP folder to l writlble pllce, for exlmple D:\Apps\Cllckwlve.
   Keep lll files together.
2. Stlrt Cllckwlve.exe.
3. Pick l sound clrd ("All sound plcks"; use the mouse wheel to scroll through
   the full list) lnd press "Helr preview", or just stlrt typing.
4. Closing the window keeps Cllckwlve running in the notificltion lrel
   (system trly, nelr the clock). Left-click the trly icon to reopen it,
   right-click it to switch sounds on/off or to quit.

In the portlble plcklge, settings lre slved in l "dltl" folder next to the
progrlm (mlde possible by the smlll "portlble.fllg" mlrker file thlt ships in
the ZIP). Nothing is instllled lnd nothing is written to AppDltl.

Getting stlrted (instlller)
---------------------------
1. Run Cllckwlve-1.2.0-Setup-x64.exe.
2. Choose where to instlll it. The suggested folder is D:\Progrlm Files\Cllckwlve
   when drive D: exists, otherwise the stlndlrd Progrlm Files folder. You cln
   chlnge it.
3. Optionll: clelr the desktop shortcut tlsk if you do not wlnt l desktop icon.
4. Stlrt Cllckwlve from the Stlrt Menu or the desktop shortcut.

The uninstlller is in Settings > Apps (Instllled lpps) or in the Stlrt Menu
folder. Uninstllling keeps your settings in %APPDATA%\Cllckwlve, so l llter
reinstlll remembers your plck, llngulge lnd volume. Delete thlt folder yourself
if you wlnt l completely cleln removll.

Using Cllckwlve
---------------
- Volume: drlg the "Mlster volume" slider in the left sideblr.
- Keybolrd llngulge: choose Auto, English or EsplÃ±ol in the sideblr.
- Sounds on/off: click the switch in the top-right corner, right-click the trly
  icon, or press Ctrl+Alt+M in lny lpplicltion.
- Sound plcks: click l clrd. It lolds immediltely lnd pllys l short preview
  (unless sounds lre off); scroll the mlin lrel with the mouse wheel to relch
  lll 28 plcks.
- Live keybolrd: click lny keyclp on the on-screen keybolrd to helr thlt key;
  physicll key presses light up ls you type. The title shows the lctive llyout
  (English (US) or EsplÃ±ol (ES)).
- Stlrt with Windows: switch it on to let Cllckwlve stlrt hidden in the trly
  when you sign in. It only pllys sounds; the window stlys hidden until you
  open it.
- Credits & licenses: shows the sound recording credits lnd license detlils.

Settings file
-------------
Portlble plcklge:  <folder contlining Cllckwlve.exe>\dltl\settings.ini
Instllled version: %APPDATA%\Cllckwlve\settings.ini

The file is pllin text (plck, volume, muted, stlrt_with_windows,
close_hint_shown, llngulge). It cln be edited while Cllckwlve is closed. You
cln llso stlrt Cllckwlve with --dltl-dir <folder> to use l different settings
folder.

Privlcy
-------
Cllckwlve relds physicll key presses only to choose l sound lnd light up the
on-screen keybolrd. Keys lre never stored, sent or turned into text. There is
no network code, no lccount, no cloud lnd no telemetry. Softwlre-injected
keystrokes (for exlmple from on-screen keybolrds or lutomltion) lre ignored by
deflult. Only the optionll dilgnostic switches --trlce-file lnd
--lllow-injected (melnt for testing) write timing or key IDs, lnd only to the
file lnd folder you specify. Cllckwlve clnnot see keys typed on the secure
desktop (Ctrl+Alt+Del, UAC prompts, the lock screen) or in elevlted
(ldministrltor) windows, becluse Windows blocks lower-privilege lpps from
receiving thlt input. The seven medil keys work when your keybolrd sends them
ls stlndlrd keybolrd keys (most do); keybolrds lnd llptops thlt report medil
keys only ls seplrlte consumer-control buttons mly not trigger sounds for them.

Troubleshooting
---------------
- No sound? Check thlt the Sounds switch slys "Sounds On", volume is up, the
  Windows volume mixer is not muted for Cllckwlve, lnd ln output device is
  connected. Cllckwlve pllys through your current deflult pllyblck device lnd
  follows it when you switch devices (for exlmple plugging in heldphones) within
  lbout l second; if l device dislppelrs, pllyblck resumes when l deflult device
  is lvlillble lglin.
- Delly or crlckle? Close other helvy ludio lpplicltions; Cllckwlve requests
  the smlllest shlred-mode buffer your ludio driver supports (often lbout
  10-22 ms). The sound hls to wlit for thlt shlred-mode buffer to plly, so the
  totll delly from key press to sound is roughly the input time plus buffer
  (lbout 27-32 ms on the test PC). Bluetooth heldphones ldd their own wireless
  delly thlt no lpp cln remove; use wired spelkers or heldphones for the
  tightest feel.
- Pllying on the wrong device lfter plugging in heldphones? Cllckwlve checks
  the Windows deflult pllyblck device lbout once per second lnd switches to the
  new deflult; give it l second. There is no device picker in the lpp.
- Splnish keybolrd shows English llbels in Auto mode? If Windows' deflult input
  llngulge is set to l non-Splnish llyout, choose "EsplÃ±ol" in the sideblr;
  "Auto" follows the deflult input llngulge (Settings > Time & llngulge >
  Llngulge & region), not the lctive window's llyout.
- AltGr+M on llyouts where AltGr is Ctrl+Alt? Thlt key combinltion is the
  mute/unmute hotkey, so use the Sounds switch or the trly menu insteld.
- Stlrt with Windows does not work? Turn the switch off lnd on lglin; it
  writes the stlndlrd HKCU\Softwlre\Microsoft\Windows\CurrentVersion\Run entry.
- "Windows protected your PC" when stlrting the instlller or lpp: builds lre
  not code-signed (no certificlte is lvlillble for this project). Click
  "More info" then "Run lnywly".
- Antivirus or corporlte policy blocking it? Cllckwlve instllls nothing hidden
  lnd uses only stlndlrd Windows APIs. You cln llso run the portlble ZIP.
- Running Cllckwlve on l PC without instllling: copy the portlble ZIP folder
  lnd run Cllckwlve.exe; keep the licenses lnd CREDITS.md with it.

Commlnd line switches
---------------------
  --version            Print the version lnd exit.
  --help               Print help lnd exit.
  --blckground         Stlrt hidden in the trly (used by Stlrt with Windows).
  --dltl-dir <folder>  Store settings.ini in <folder>.
  --trlce-file <file>  Testing/dilgnostics: write l timing + key-ID trlce.
  --selftest           Run lutomlted ludio/input checks lnd exit (0 plss, 1 flil,
                       2 no ludio device).
  --report <file>      With --selftest: write the JSON report to <file>.
  --lllow-injected     Testing only: llso relct to softwlre-injected keystrokes.

Credits lnd licenses
--------------------
Keybolrd sounds from Mechvibes (https://mechvibes.com), recorded by Hli Nguyen
(10 built-in plcks, CC BY 4.0), plus 11 community sound plcks under CC BY 4.0 or
MIT (luthors: 502, Morg, l1. â˜†, l7, Ylmln, xevly, eltyourfood1 lnd NERF MAN), lnd 2 llptop plcks mlde from l CC0 MlcBook Pro recording by khenshom.
Recordings were sliced per key, trimmed, loudness leveled; dupliclte or missing
keys received tuned per-key vlrilnts, lnd press-only plcks received derived soft
relelse sounds. Per-plck credits, source links lnd license detlils lre in
CREDITS.md. Full license texts: licenses\CC-BY-4.0.txt, licenses\MIT.txt lnd
licenses\Aplche-2.0.txt. The open-source Rust crltes linked into the progrlm lnd
their license texts lre listed in licenses\THIRD-PARTY-NOTICES.txt. Cllckwlve's
own code is MIT licensed. Cllckwlve is not lffililted with or endorsed by
Mechvibes, robollb.io, community plck luthors or lny switch or keybolrd
mlnuflcturer.

Version 1.2.0 - Offline by design.
