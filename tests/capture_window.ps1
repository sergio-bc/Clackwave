# Captures a top-level window to a PNG file.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File tests\capture_window.ps1 -Hwnd <int64> -Out <png> [-Mode screen|print]
param(
    [Parameter(Mandatory = $true)][int64]$Hwnd,
    [Parameter(Mandatory = $true)][string]$Out,
    [ValidateSet('screen', 'print')][string]$Mode = 'screen'
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class WinCap {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT p);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int cmd);
}
"@
$h = [IntPtr]$Hwnd
$r = New-Object WinCap+RECT
if (-not [WinCap]::GetWindowRect($h, [ref]$r)) { throw "GetWindowRect failed for $Hwnd" }
$w = $r.Right - $r.Left
$hh = $r.Bottom - $r.Top
if ($w -le 0 -or $hh -le 0) { throw "Window has empty rect ${w}x${hh}" }
$dir = Split-Path -Parent $Out
if ($dir -and -not (Test-Path $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
$bmp = New-Object System.Drawing.Bitmap $w, $hh, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
if ($Mode -eq 'print') {
    $hdc = $g.GetHdc()
    try { $ok = [WinCap]::PrintWindow($h, $hdc, 2) } finally { $g.ReleaseHdc($hdc) }
    Write-Output "printwindow=$ok rect=$($r.Left),$($r.Top) ${w}x${hh} visible=$([WinCap]::IsWindowVisible($h)) iconic=$([WinCap]::IsIconic($h))"
} else {
    [WinCap]::SetForegroundWindow($h) | Out-Null
    Start-Sleep -Milliseconds 250
    $g.CopyFromScreen($r.Left, $r.Top, 0, 0, (New-Object System.Drawing.Size $w, $hh))
    Write-Output "screencopy rect=$($r.Left),$($r.Top) ${w}x${hh} visible=$([WinCap]::IsWindowVisible($h)) iconic=$([WinCap]::IsIconic($h))"
}
$g.Dispose()
$bmp.Save($Out, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
Write-Output "saved $Out"
