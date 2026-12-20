# End-to-end UI smoke test for Clackwave (standalone, installed or portable exe).
# Drives the real window with posted mouse clicks, real SendInput keystrokes and tray
# messages, then verifies settings.ini, the HKCU Run entry, tray behavior and the trace.
#
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui_smoke.ps1 -Exe dist\Clackwave.exe -Report logs\ui-smoke.json
# Notes:
#  * Start it only in a controlled session: the SendInput phase types a few harmless keys
#    (A, B, Space, ArrowLeft, ShiftRight, Numpad8 and Ctrl+Alt+M) into the focused window.
#  * Stop any running Clackwave first (the app is single-instance).
#  * Use -UseDefaultDataDir for the portable package: settings then land in <exe folder>\data,
#    which also verifies the portable.flag behavior.
param(
    [string]$Exe = '',
    [string]$Report = 'logs\ui-smoke.json',
    [string]$DataDir = '',
    [string]$TraceFile = '',
    [string]$ShotsDir = '',
    [switch]$UseDefaultDataDir,
    [int]$StartupTimeoutMs = 15000,
    [switch]$NoShots,
    [switch]$KeepOpen
)
$ErrorActionPreference = 'Stop'
if (Test-Path 'D:\Temp') { $env:TEMP = 'D:\Temp'; $env:TMP = 'D:\Temp' }
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ClackSmoke {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT { public ushort wVk, wScan; public uint dwFlags, time; public UIntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Explicit, Size=40)] public struct INPUT { [FieldOffset(0)] public uint type; [FieldOffset(8)] public KEYBDINPUT ki; }
    [DllImport("user32.dll", EntryPoint="FindWindowW", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, IntPtr title);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern uint SendInput(uint n, INPUT[] inputs, int size);

    public static IntPtr WaitWindow(uint pid, int timeoutMs) {
        int waited = 0;
        while (waited < timeoutMs) {
            IntPtr h = FindWindowW("ClackwaveMainWindow", IntPtr.Zero);
            if (h != IntPtr.Zero) {
                uint p; GetWindowThreadProcessId(h, out p);
                if (p == pid) return h;
            }
            System.Threading.Thread.Sleep(100); waited += 100;
        }
        return IntPtr.Zero;
    }
    public static string Info(IntPtr h) {
        RECT w, c; GetWindowRect(h, out w); GetClientRect(h, out c);
        return (w.Right - w.Left) + "x" + (w.Bottom - w.Top) + " client=" + c.Right + "x" + c.Bottom + " dpi=" + GetDpiForWindow(h)
            + " visible=" + IsWindowVisible(h);
    }
    public static bool Click(IntPtr h, int x, int y) {
        IntPtr lp = (IntPtr)((y << 16) | (x & 0xFFFF));
        bool a = PostMessageW(h, 0x0200, IntPtr.Zero, lp); System.Threading.Thread.Sleep(70);
        bool b = PostMessageW(h, 0x0201, (IntPtr)1, lp); System.Threading.Thread.Sleep(45);
        bool c = PostMessageW(h, 0x0202, IntPtr.Zero, lp);
        return a && b && c;
    }
    public static uint Send(ushort scan, bool ext, bool up) {
        INPUT[] a = new INPUT[1]; a[0].type = 1; a[0].ki.wScan = scan;
        uint f = 0x0008; if (ext) f |= 0x0001; if (up) f |= 0x0002; a[0].ki.dwFlags = f;
        return SendInput(1, a, Marshal.SizeOf(typeof(INPUT)));
    }
    public static bool Tap(ushort scan, bool ext, int holdMs, int gapMs) {
        uint a = Send(scan, ext, false); System.Threading.Thread.Sleep(holdMs);
        uint b = Send(scan, ext, true); System.Threading.Thread.Sleep(gapMs);
        return a == 1 && b == 1;
    }
    public static bool HotkeyMute() {
        uint r = 0;
        r += Send(0x1D, false, false); System.Threading.Thread.Sleep(30);   // Ctrl down
        r += Send(0x38, false, false); System.Threading.Thread.Sleep(30);   // Alt down
        r += Send(0x32, false, false); System.Threading.Thread.Sleep(45);   // M down
        r += Send(0x32, false, true);  System.Threading.Thread.Sleep(30);   // M up
        r += Send(0x38, false, true);  System.Threading.Thread.Sleep(30);   // Alt up
        r += Send(0x1D, false, true);                                       // Ctrl up
        return r == 6;
    }
}
"@

# ---------------------------------------------------------------- paths & setup
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not $Exe) { $Exe = Join-Path $root 'dist\Clackwave.exe' }
if (-not [System.IO.Path]::IsPathRooted($Exe)) { $Exe = Join-Path $root $Exe }
if (-not (Test-Path -LiteralPath $Exe)) { throw "exe not found: $Exe" }
$Exe = (Resolve-Path -LiteralPath $Exe).Path
$exeDir = Split-Path -Parent $Exe

if (-not $DataDir) { $DataDir = Join-Path $root 'temp\qa\ui-smoke-data' }
if (-not [System.IO.Path]::IsPathRooted($DataDir)) { $DataDir = Join-Path $root $DataDir }
if (-not $TraceFile) { $TraceFile = Join-Path $root 'temp\qa\ui-smoke-trace.log' }
if (-not [System.IO.Path]::IsPathRooted($TraceFile)) { $TraceFile = Join-Path $root $TraceFile }
if (-not $ShotsDir) { $ShotsDir = Join-Path $root 'logs\smoke-shots' }
if (-not [System.IO.Path]::IsPathRooted($ShotsDir)) { $ShotsDir = Join-Path $root $ShotsDir }
if (-not [System.IO.Path]::IsPathRooted($Report)) { $Report = Join-Path $root $Report }

if (-not $UseDefaultDataDir) {
    if (Test-Path -LiteralPath $DataDir) { Remove-Item -Recurse -Force -LiteralPath $DataDir }
    New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
}
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $TraceFile), $ShotsDir, (Split-Path -Parent $Report) | Out-Null
Remove-Item -Force -ErrorAction SilentlyContinue $TraceFile

$existing = [ClackSmoke]::FindWindowW('ClackwaveMainWindow', [IntPtr]::Zero)
if ($existing -ne [IntPtr]::Zero) {
    throw 'A Clackwave window (class ClackwaveMainWindow) is already open. Quit it first (tray > Quit), then rerun the smoke test.'
}

function Get-SettingsPath {
    if ($UseDefaultDataDir) { return (Join-Path $exeDir 'data\settings.ini') }
    return (Join-Path $DataDir 'settings.ini')
}
function Read-Settings {
    $h = @{}
    $p = Get-SettingsPath
    if (Test-Path -LiteralPath $p) {
        foreach ($line in (Get-Content -LiteralPath $p -ErrorAction SilentlyContinue)) {
            if ($line -match '^\s*([A-Za-z_]+)=(.*)$') { $h[$Matches[1]] = $Matches[2].Trim() }
        }
    }
    return $h
}
function Read-Trace {
    if (Test-Path -LiteralPath $TraceFile) { return [string](Get-Content -LiteralPath $TraceFile -Raw -ErrorAction SilentlyContinue) }
    return ''
}
function Wait-Until([scriptblock]$Cond, [int]$TimeoutMs = 4000, [int]$StepMs = 60) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        if (& $Cond) { return $true }
        if ($sw.ElapsedMilliseconds -ge $TimeoutMs) { return $false }
        Start-Sleep -Milliseconds $StepMs
    }
}
$checks = New-Object System.Collections.ArrayList
function Add-Check([string]$Name, [bool]$Pass, [string]$Detail = '') {
    [void]$checks.Add([ordered]@{ name = $Name; pass = $Pass; detail = $Detail })
    $tag = if ($Pass) { 'PASS' } else { 'FAIL' }
    Write-Output ("[{0}] {1}{2}" -f $tag, $Name, $(if ($Detail) { " - $Detail" } else { '' }))
}
function Save-Shot([IntPtr]$H, [string]$Name) {
    if ($NoShots -or $H -eq [IntPtr]::Zero) { return }
    $r = New-Object ClackSmoke+RECT
    [void][ClackSmoke]::GetWindowRect($H, [ref]$r)
    $ww = $r.Right - $r.Left; $hh = $r.Bottom - $r.Top
    if ($ww -le 0 -or $hh -le 0) { return }
    $bmp = New-Object System.Drawing.Bitmap $ww, $hh
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $hdc = $g.GetHdc()
    try { [void][ClackSmoke]::PrintWindow($H, $hdc, 2) } finally { $g.ReleaseHdc($hdc) }
    $g.Dispose()
    $path = Join-Path $ShotsDir $Name
    $bmp.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}

$RunKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
function Get-RunValue {
    try {
        $v = Get-ItemProperty -Path $RunKey -Name 'Clackwave' -ErrorAction Stop
        return [string]$v.Clackwave
    } catch { return $null }
}

# ---------------------------------------------------------------- start the app
$argStr = ''
if (-not $UseDefaultDataDir) { $argStr += "--data-dir `"$DataDir`" " }
$argStr += "--trace-file `"$TraceFile`" --allow-injected"
$proc = Start-Process -FilePath $Exe -ArgumentList $argStr -PassThru
$hwnd = [ClackSmoke]::WaitWindow([uint32]$proc.Id, $StartupTimeoutMs)
if ($hwnd -eq [IntPtr]::Zero) {
    try { if (-not $proc.HasExited) { $proc.Kill() } } catch {}
    throw "Clackwave window did not appear within $StartupTimeoutMs ms (exited=$($proc.HasExited))."
}
Start-Sleep -Milliseconds 900

try {
    # ------------------------------------------------------------ window & frame
    $infoStr = [ClackSmoke]::Info($hwnd)
    $outerOk = $false; $logicalW = 0.0; $logicalH = 0.0; $scale = 1.0
    if ($infoStr -match '^(\d+)x(\d+) client=(\d+)x(\d+) dpi=(\d+) visible=(\w+)') {
        $outerW = [int]$Matches[1]; $outerH = [int]$Matches[2]
        $clientW = [int]$Matches[3]; $clientH = [int]$Matches[4]; $dpi = [int]$Matches[5]
        $scale = [double]$dpi / 96.0
        $logicalW = $clientW / $scale; $logicalH = $clientH / $scale
        $outerOk = ($outerH -gt $clientH) -and ($outerW -ge $clientW)
    }
    Add-Check 'window_appears_with_caption' ($outerOk -and ([ClackSmoke]::IsWindowVisible($hwnd))) $infoStr

    $traceOk = Wait-Until { (Read-Trace) -match 'ui: window created client=\d+x\d+ outer=' } 3000
    Add-Check 'trace_window_geometry_logged' $traceOk ''
    $audioOk = Wait-Until { (Read-Trace) -match 'audio: device open rate=\d+ ch=\d+' } 3000
    Add-Check 'audio_device_opened' $audioOk ''

    # ------------------------------------------------------------ layout (logical 96-dpi units, see src/ui.rs)
    $w = $logicalW; $h = $logicalH
    $mainW = $w - 264.0
    $contentW = [Math]::Max(320.0, [Math]::Min(1000.0, $mainW - 96.0))
    $contentX = 264.0 + ($mainW - $contentW) / 2.0
    $top = 30.0
    $heroY = $top + 96.0
    $heroBottom = $heroY + 176.0
    $kbY = $heroBottom + 18.0
    $kbH = 48.0 + 5.0 * 42.0 + 4.0 * 6.0 + 18.0
    $packsTitleY = $kbY + $kbH + 24.0
    $cardsTop = $packsTitleY + 34.0
    $cardW = ($contentW - 24.0) / 3.0
    function CardCenter([int]$i) {
        $col = $i % 3; $row = [Math]::Floor($i / 3)
        return @(($contentX + $col * ($cardW + 12.0) + $cardW / 2.0), ($cardsTop + $row * (66.0 + 10.0) + 33.0))
    }
    # Sidebar navigation item centers (Home / Settings / About).
    function NavCenter([int]$i) {
        return @(132.0, (122.0 + $i * (46.0 + 6.0) + 23.0))
    }
    function ToPhys([double]$lx, [double]$ly) {
        return @([int][Math]::Round($lx * $scale), [int][Math]::Round($ly * $scale))
    }
    function ClickLogical([double]$lx, [double]$ly) {
        $p = ToPhys $lx $ly
        return [ClackSmoke]::Click($hwnd, $p[0], $p[1])
    }

    # ------------------------------------------------------------ pack switch click
    $bc = CardCenter 1
    [void](ClickLogical $bc[0] $bc[1])
    $packSwitched = Wait-Until { (Read-Settings)['pack'] -eq 'blue' } 3000
    $packTrace = Wait-Until { $t = Read-Trace; ($t -match 'ui: select_pack blue \(Blue Switch\)') -and ($t -match 'audio: SetPack 1 rate=') } 3000
    Add-Check 'click_pack_card_switches_to_blue' ($packSwitched -and $packTrace) "settings pack=$((Read-Settings)['pack'])"
    Save-Shot $hwnd '02-blue-pack.png'

    # ------------------------------------------------------------ preview button + keycap click
    [void](ClickLogical ($contentX + $contentW - 160.0 + 68.0) ($heroY + 112.0 + 17.0))
    $pv = Wait-Until { (Read-Trace) -match 'target=PreviewBtn' } 2000
    Add-Check 'click_hear_preview' $pv ''
    $unit = ($contentW - 40.0 + 6.0) / 16.0
    $spaceX = $contentX + 20.0 + (3.75 + 6.25 / 2.0) * $unit
    $spaceY = $kbY + 48.0 + 4.0 * 48.0 + 21.0
    [void](ClickLogical $spaceX $spaceY)
    $kp = Wait-Until { (Read-Trace) -match 'target=Key\(69\)' } 2000
    Add-Check 'click_on_screen_space_key' $kp ''

    # ------------------------------------------------------------ about page round-trip
    $nav = NavCenter 2
    [void](ClickLogical $nav[0] $nav[1])
    Start-Sleep -Milliseconds 250
    Save-Shot $hwnd '04-about.png'
    $nav = NavCenter 0
    [void](ClickLogical $nav[0] $nav[1])

    # ------------------------------------------------------------ real SendInput keystrokes
    [void][ClackSmoke]::SetForegroundWindow($hwnd)
    Start-Sleep -Milliseconds 200
    $keySeq = @(@('KeyA', 0x1E, $false), @('KeyB', 0x30, $false), @('Space', 0x39, $false), @('ArrowLeft', 0x4B, $true), @('ShiftRight', 0x36, $false), @('Numpad8', 0x48, $false))
    $allTaps = $true
    foreach ($k in $keySeq) { $allTaps = [ClackSmoke]::Tap([uint16]$k[1], [bool]$k[2], 35, 45) -and $allTaps }
    $keysTraceOk = Wait-Until {
        $t = Read-Trace
        $ok = $true
        foreach ($k in $keySeq) {
            $code = $k[0]
            if ($t -notmatch ("input key_id=\d+ code=$code down=1 injected=1")) { $ok = $false }
            if ($t -notmatch ("input key_id=\d+ code=$code down=0 injected=1")) { $ok = $false }
            if ($t -notmatch ("play key_id=\d+ code=$code stroke=down pack=1 ")) { $ok = $false }
            if ($t -notmatch ("play key_id=\d+ code=$code stroke=up pack=1 ")) { $ok = $false }
        }
        $ok
    } 4000
    Add-Check 'sendinput_keys_heard_and_played_on_blue_pack' ($allTaps -and $keysTraceOk) "taps=$allTaps trace=$keysTraceOk"

    # ------------------------------------------------------------ Ctrl+Alt+M hotkey (mute/unmute)
    [void][ClackSmoke]::SetForegroundWindow($hwnd)
    [void][ClackSmoke]::HotkeyMute()
    $hk1 = Wait-Until { (Read-Settings)['muted'] -eq '1' } 2500
    Start-Sleep -Milliseconds 150
    [void][ClackSmoke]::HotkeyMute()
    $hk0 = Wait-Until { (Read-Settings)['muted'] -eq '0' } 2500
    $hkTrace = Wait-Until { $t = Read-Trace; ($t -match 'input key_id=66 code=ControlLeft down=1 injected=1') -and ($t -match 'input key_id=68 code=AltLeft down=1 injected=1') -and ($t -notmatch 'code=KeyM ') } 2500
    Add-Check 'hotkey_ctrl_alt_m_toggles_without_m_sound' ($hk1 -and $hk0 -and $hkTrace) "mute=$hk1 unmute=$hk0 trace=$hkTrace"

    # ------------------------------------------------------------ keyboard language selector
    # Settings page: three buttons under "Keyboard language" - Español -> English -> Auto.
    $nav = NavCenter 1
    [void](ClickLogical $nav[0] $nav[1])
    Start-Sleep -Milliseconds 250
    $langY = $top + 96.0 + 104.0 + 14.0 + 50.0 + 13.0
    [void](ClickLogical ($contentX + 232.0 + 48.0) $langY)
    $lEs = Wait-Until { (Read-Settings)['language'] -eq 'spanish' } 2500
    $lEsTr = Wait-Until { (Read-Trace) -match 'ui: language=spanish layout=' } 2000
    [void](ClickLogical ($contentX + 128.0 + 48.0) $langY)
    $lEn = Wait-Until { (Read-Settings)['language'] -eq 'english' } 2500
    $lEnTr = Wait-Until { (Read-Trace) -match 'ui: language=english layout=English \(US\)' } 2000
    [void](ClickLogical ($contentX + 24.0 + 48.0) $langY)
    $lAuto = Wait-Until { (Read-Settings)['language'] -eq 'auto' } 2500
    $lAutoTr = Wait-Until { (Read-Trace) -match 'ui: language=auto layout=' } 2000
    Add-Check 'language_selector_switches_and_persists' ($lEs -and $lEsTr -and $lEn -and $lEnTr -and $lAuto -and $lAutoTr) "es=$lEs/$lEsTr en=$lEn/$lEnTr auto=$lAuto/$lAutoTr"

    # ------------------------------------------------------------ volume slider click (50% then back to 75%)
    # (each value is retried up to 3 times with a 2.5 s wait, because a posted click can be
    # processed late when the test PC is under heavy load)
    $v50 = $false
    for ($try = 0; $try -lt 3 -and -not $v50; $try++) {
        [void](ClickLogical ($contentX + 24.0 + 0.5 * ($contentW - 150.0)) ($top + 159.0))
        $v50 = Wait-Until { (Read-Settings)['volume'] -eq '50' } 2500
    }
    $v75 = $false
    for ($try = 0; $try -lt 3 -and -not $v75; $try++) {
        [void](ClickLogical ($contentX + 24.0 + 0.75 * ($contentW - 150.0)) ($top + 159.0))
        $v75 = Wait-Until { (Read-Settings)['volume'] -eq '75' } 2500
    }
    Add-Check 'volume_slider_click_sets_value' ($v50 -and $v75) "v50=$v50 v75=$v75 value=$((Read-Settings)['volume'])"

    # ------------------------------------------------------------ Start with Windows toggle
    [void](ClickLogical ($contentX + $contentW / 2.0) ($top + 350.0))
    $sw1 = Wait-Until { (Read-Settings)['start_with_windows'] -eq '1' } 2500
    $runOn = Get-RunValue
    $runOk = ($runOn -ne $null) -and ($runOn -like "*$Exe*") -and ($runOn -like '*--background*')
    [void](ClickLogical ($contentX + $contentW / 2.0) ($top + 350.0))
    $sw0 = Wait-Until { (Read-Settings)['start_with_windows'] -eq '0' } 2500
    Start-Sleep -Milliseconds 200
    $runOff = Get-RunValue
    Add-Check 'start_with_windows_toggle_and_run_key' ($sw1 -and $runOk -and $sw0 -and ($runOff -eq $null)) "on=$sw1 run=$runOn off=$sw0 run_after=$runOff"
    if ((Read-Settings)['start_with_windows'] -eq '1') { Remove-ItemProperty -Path $RunKey -Name 'Clackwave' -ErrorAction SilentlyContinue }

    # ------------------------------------------------------------ close hides to tray
    [void][ClackSmoke]::PostMessageW($hwnd, 0x0010, [IntPtr]0, [IntPtr]0)   # WM_CLOSE
    $hid = Wait-Until { -not [ClackSmoke]::IsWindowVisible($hwnd) } 2500
    Start-Sleep -Milliseconds 300
    $aliveHidden = -not $proc.HasExited
    $hint = Wait-Until { (Read-Settings)['close_hint_shown'] -eq '1' } 2000
    Add-Check 'close_hides_to_tray_and_remembers_hint' ($hid -and $aliveHidden -and $hint) "hidden=$hid alive=$aliveHidden hint=$hint"

    # ------------------------------------------------------------ second instance re-shows the window
    $p2args = ''
    if (-not $UseDefaultDataDir) { $p2args = "--data-dir `"$DataDir`"" }
    if ($p2args) { $p2 = Start-Process -FilePath $Exe -ArgumentList $p2args -PassThru }
    else { $p2 = Start-Process -FilePath $Exe -PassThru }
    $p2Exit = $p2.WaitForExit(5000)
    $p2Code = if ($p2Exit) { $p2.ExitCode } else { -999 }
    $reshown = Wait-Until { [ClackSmoke]::IsWindowVisible($hwnd) } 3000
    if (-not $p2Exit) { try { $p2.Kill() } catch {} }
    Add-Check 'second_instance_shows_running_window' ($p2Exit -and $p2Code -eq 0 -and $reshown -and (-not $proc.HasExited)) "second_exit=$p2Exit code=$p2Code reshown=$reshown"
    Start-Sleep -Milliseconds 400

    # ------------------------------------------------------------ minimized window restores via tray "Open"
    [void][ClackSmoke]::ShowWindow($hwnd, 6)   # SW_MINIMIZE
    $wasMin = Wait-Until { [ClackSmoke]::IsIconic($hwnd) } 2000
    Start-Sleep -Milliseconds 200
    [void][ClackSmoke]::PostMessageW($hwnd, 0x800E, [IntPtr]101, [IntPtr]0)   # CMD_TRAY_OPEN
    $restored = Wait-Until { (-not [ClackSmoke]::IsIconic($hwnd)) -and [ClackSmoke]::IsWindowVisible($hwnd) } 2500
    Add-Check 'minimized_window_restored_by_tray_open' ($wasMin -and $restored) "minimized=$wasMin restored=$restored"
    Start-Sleep -Milliseconds 300

    # ------------------------------------------------------------ tray sound toggle command
    [void][ClackSmoke]::PostMessageW($hwnd, 0x800E, [IntPtr]102, [IntPtr]0)
    $tr1 = Wait-Until { (Read-Settings)['muted'] -eq '1' } 2500
    [void][ClackSmoke]::PostMessageW($hwnd, 0x800E, [IntPtr]102, [IntPtr]0)
    $tr0 = Wait-Until { (Read-Settings)['muted'] -eq '0' } 2500
    Add-Check 'tray_sound_toggle_command' ($tr1 -and $tr0) "muted=$tr1 unmuted=$tr0"

    Save-Shot $hwnd '05-before-quit.png'

    # ------------------------------------------------------------ quit via tray, clean exit
    if (-not $KeepOpen) {
        [void][ClackSmoke]::PostMessageW($hwnd, 0x800E, [IntPtr]103, [IntPtr]0)
        $quit = $proc.WaitForExit(5000)
        $qc = if ($quit) { $proc.ExitCode } else { -999 }
        $traceExit = Wait-Until { (Read-Trace) -match 'app: exit code=0' -and (Read-Trace) -match 'audio: thread exit' } 2000
        Add-Check 'tray_quit_exits_cleanly' ($quit -and $qc -eq 0 -and $traceExit) "exited=$quit code=$qc trace=$traceExit"
    }
}
finally {
    if ($proc -and (-not $proc.HasExited) -and (-not $KeepOpen)) {
        try { [void][ClackSmoke]::PostMessageW($hwnd, 0x800E, [IntPtr]103, [IntPtr]0) } catch {}
        Start-Sleep -Milliseconds 600
        try { if (-not $proc.HasExited) { $proc.Kill() } } catch {}
    }
    # Safety: never leave a Clackwave autostart entry behind if the test did not turn it off.
    try {
        $leftover = Get-RunValue
        if ($leftover -and ($leftover -like "*$Exe*") -and ((Read-Settings)['start_with_windows'] -ne '1')) {
            Remove-ItemProperty -Path $RunKey -Name 'Clackwave' -ErrorAction SilentlyContinue
        }
    } catch {}
}

$failed = @($checks | Where-Object { -not $_.pass })
$passed = ($failed.Count -eq 0) -and ($checks.Count -gt 0)
$reportObj = [ordered]@{
    test            = 'clackwave-ui-smoke'
    pass            = $passed
    timestamp       = (Get-Date).ToString('o')
    exe             = $Exe
    exe_version     = (Get-Item -LiteralPath $Exe).VersionInfo.FileVersion
    exe_sha256      = (Get-FileHash -LiteralPath $Exe -Algorithm SHA256).Hash
    data_dir        = $(if ($UseDefaultDataDir) { Join-Path $exeDir 'data' } else { $DataDir })
    trace_file      = $TraceFile
    shots_dir       = $ShotsDir
    checks_total    = $checks.Count
    checks_failed   = $failed.Count
    checks          = @($checks)
}
$reportObj | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $Report -Encoding UTF8
Write-Output ("UI smoke {0}: {1}/{2} checks passed -> {3}" -f $(if ($passed) { 'PASS' } else { 'FAIL' }), ($checks.Count - $failed.Count), $checks.Count, $Report)
if ($passed) { exit 0 } else { exit 1 }
