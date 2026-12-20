# Sends synthetic keystrokes through SendInput (scancode events) for QA.
# Use only in a controlled session: the keys also reach whichever window has keyboard focus.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File tests\send_keys.ps1 [-Keys KeyA,Space,ArrowLeft]
param(
    [string[]]$Keys = @('KeyA', 'KeyB', 'Space', 'Enter', 'ArrowLeft', 'ArrowUp', 'Numpad8', 'ShiftRight', 'F9'),
    [int]$HoldMs = 40,
    [int]$GapMs = 45
)
$ErrorActionPreference = 'Stop'
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class ClackSendKeys {
    [StructLayout(LayoutKind.Sequential)] public struct KEYBDINPUT { public ushort wVk; public ushort wScan; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT { public int dx, dy; public uint mouseData, dwFlags, time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Explicit)] public struct INPUTUNION { [FieldOffset(0)] public KEYBDINPUT ki; [FieldOffset(0)] public MOUSEINPUT mi; }
    [StructLayout(LayoutKind.Sequential)] public struct INPUT { public uint type; public INPUTUNION u; }
    [DllImport("user32.dll", SetLastError=true)] public static extern uint SendInput(uint n, INPUT[] inputs, int size);
    public static uint Send(ushort scan, bool extended, bool up) {
        uint flags = 0x0008; // KEYEVENTF_SCANCODE
        if (extended) flags |= 0x0001; // KEYEVENTF_EXTENDEDKEY
        if (up) flags |= 0x0002; // KEYEVENTF_KEYUP
        INPUT[] a = new INPUT[1];
        a[0].type = 1; a[0].u.ki.wScan = scan; a[0].u.ki.dwFlags = flags;
        return SendInput(1, a, Marshal.SizeOf(typeof(INPUT)));
    }
}
"@
# code -> scan make code, extended flag (Set 1, E0 prefix where needed)
$map = @{
    'KeyA' = @(0x1E, $false); 'KeyB' = @(0x30, $false); 'KeyC' = @(0x2E, $false); 'KeyD' = @(0x20, $false)
    'KeyE' = @(0x12, $false); 'KeyQ' = @(0x10, $false); 'KeyS' = @(0x1F, $false); 'KeyW' = @(0x11, $false)
    'Space' = @(0x39, $false); 'Enter' = @(0x1C, $false); 'Escape' = @(0x01, $false); 'Tab' = @(0x0F, $false)
    'Backspace' = @(0x0E, $false); 'Digit1' = @(0x02, $false); 'Digit2' = @(0x03, $false)
    'Minus' = @(0x0C, $false); 'Equal' = @(0x0D, $false); 'BracketLeft' = @(0x1A, $false); 'BracketRight' = @(0x1B, $false)
    'Backslash' = @(0x2B, $false); 'Semicolon' = @(0x27, $false); 'Quote' = @(0x28, $false); 'Comma' = @(0x33, $false)
    'Period' = @(0x34, $false); 'Slash' = @(0x35, $false); 'ShiftLeft' = @(0x2A, $false); 'ShiftRight' = @(0x36, $false)
    'ControlLeft' = @(0x1D, $false); 'ControlRight' = @(0x1D, $true); 'AltLeft' = @(0x38, $false); 'AltRight' = @(0x38, $true)
    'ContextMenu' = @(0x5D, $true); 'MetaLeft' = @(0x5B, $true)
    'ArrowLeft' = @(0x4B, $true); 'ArrowRight' = @(0x4D, $true); 'ArrowUp' = @(0x48, $true); 'ArrowDown' = @(0x50, $true)
    'Delete' = @(0x53, $true); 'Insert' = @(0x52, $true); 'Home' = @(0x47, $true); 'End' = @(0x4F, $true)
    'PageUp' = @(0x49, $true); 'PageDown' = @(0x51, $true)
    'Numpad8' = @(0x48, $false); 'Numpad0' = @(0x52, $false); 'NumpadEnter' = @(0x1C, $true)
    'F1' = @(0x3B, $false); 'F9' = @(0x43, $false); 'F10' = @(0x44, $false); 'F13' = @(0x64, $false); 'F24' = @(0x76, $false)
    'PrintScreen' = @(0x37, $true); 'Pause' = @(0x45, $false)
}
$sent = 0
foreach ($k in $Keys) {
    if (-not $map.ContainsKey($k)) { Write-Warning "no scan-code mapping in this helper for $k"; continue }
    $scan = [uint16]$map[$k][0]; $ext = [bool]$map[$k][1]
    $n1 = [ClackSendKeys]::Send($scan, $ext, $false)
    Start-Sleep -Milliseconds $HoldMs
    $n2 = [ClackSendKeys]::Send($scan, $ext, $true)
    if ($n1 -eq 1 -and $n2 -eq 1) { $sent += 1 } else { Write-Warning "SendInput failed for $k" }
    Start-Sleep -Milliseconds $GapMs
}
Write-Output "sent $sent key press/release pair(s)"
