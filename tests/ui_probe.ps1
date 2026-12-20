# QA helper: finds the running Clackwave window and sends posted mouse clicks / messages to it.
# Usage examples (run from the project root):
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui_probe.ps1 -Find
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui_probe.ps1 -ClickX 703 -ClickY 628
#   powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui_probe.ps1 -PostHex 800E -WParam 103
param(
    [switch]$Find,
    [int]$ClickX = -1,
    [int]$ClickY = -1,
    [string]$PostHex = '',
    [long]$WParam = 0,
    [long]$LParam = 0,
    [switch]$Topmost,
    [switch]$Close
)
$ErrorActionPreference = 'Stop'
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class ClackProbe {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll", EntryPoint="FindWindowW", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, IntPtr title);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    public static string Info(IntPtr h) {
        RECT w, c; GetWindowRect(h, out w); GetClientRect(h, out c);
        uint pid; GetWindowThreadProcessId(h, out pid);
        return "hwnd=0x" + h.ToInt64().ToString("X") + " pid=" + pid + " visible=" + IsWindowVisible(h)
            + " win=" + w.Left + "," + w.Top + ".." + w.Right + "," + w.Bottom + " client=" + c.Right + "x" + c.Bottom
            + " dpi=" + GetDpiForWindow(h);
    }
    public static bool Click(IntPtr h, int x, int y) {
        IntPtr lp = (IntPtr)((y << 16) | (x & 0xFFFF));
        bool a = PostMessageW(h, 0x0200, IntPtr.Zero, lp);
        System.Threading.Thread.Sleep(80);
        bool b = PostMessageW(h, 0x0201, (IntPtr)1, lp);
        System.Threading.Thread.Sleep(50);
        bool c2 = PostMessageW(h, 0x0202, IntPtr.Zero, lp);
        return a && b && c2;
    }
}
"@
$hwnd = [ClackProbe]::FindWindowW('ClackwaveMainWindow', [IntPtr]::Zero)
if ($hwnd -eq [IntPtr]::Zero) { Write-Output 'Clackwave window not found'; exit 3 }
if ($Find) { [ClackProbe]::Info($hwnd) }
if ($Topmost) {
    [void][ClackProbe]::SetWindowPos($hwnd, [IntPtr](-1), 0, 0, 0, 0, 0x0053)
    [void][ClackProbe]::SetForegroundWindow($hwnd)
    Start-Sleep -Milliseconds 250
    Write-Output 'topmost set'
}
if ($ClickX -ge 0 -and $ClickY -ge 0) {
    $ok = [ClackProbe]::Click($hwnd, $ClickX, $ClickY)
    Write-Output "click $ClickX,$ClickY posted=$ok"
}
if ($PostHex) {
    $m = [Convert]::ToUInt32($PostHex, 16)
    $r = [ClackProbe]::PostMessageW($hwnd, $m, [IntPtr]$WParam, [IntPtr]$LParam)
    Write-Output "post 0x$($m.ToString('X')) wp=$WParam lp=$LParam ok=$r"
}
if ($Close) {
    $r = [ClackProbe]::PostMessageW($hwnd, 0x0010, [IntPtr]0, [IntPtr]0)
    Write-Output "wm_close posted=$r"
}
