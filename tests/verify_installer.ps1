# End-to-end test of the Clackwave installer:
#   silent per-user install -> file/version checks -> selftest + UI smoke on the installed exe
#   -> reinstall while the installed app is running (setup asks it to quit) + settings preserved
#   -> silent uninstall (removes files, Start with Windows Run value and uninstall entry; keeps settings).
# Run from the project root. Uses only D: paths (install dir under D:\Temp).
param(
    [string]$SetupExe = 'dist\Clackwave-1.2.0-Setup-x64.exe',
    [string]$InstallDir = 'D:\Temp\Clackwave-install-test',
    [string]$Report = 'logs\installer-test.json',
    [switch]$SkipUiSmoke
)
$ErrorActionPreference = 'Stop'
if (Test-Path 'D:\Temp') { $env:TEMP = 'D:\Temp'; $env:TMP = 'D:\Temp' }
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not [IO.Path]::IsPathRooted($SetupExe)) { $SetupExe = Join-Path $root $SetupExe }
$SetupExe = (Resolve-Path -LiteralPath $SetupExe).Path
if (-not [IO.Path]::IsPathRooted($Report)) { $Report = Join-Path $root $Report }
New-Item -ItemType Directory -Force -Path 'logs', 'logs\installer', 'temp\qa' | Out-Null

Add-Type @"
using System; using System.Runtime.InteropServices;
public static class ClackInst {
    [DllImport("user32.dll", EntryPoint="FindWindowW", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, IntPtr title);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint msg, IntPtr wp, IntPtr lp);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
}
"@

$checks = New-Object System.Collections.ArrayList
function Add-Check([string]$Name, [bool]$Pass, [string]$Detail = '') {
    [void]$checks.Add([ordered]@{ name = $Name; pass = $Pass; detail = $Detail })
    Write-Output ("[{0}] {1}{2}" -f $(if ($Pass) { 'PASS' } else { 'FAIL' }), $Name, $(if ($Detail) { " - $Detail" } else { '' }))
}
function Wait-Until([scriptblock]$Cond, [int]$TimeoutMs = 20000, [int]$StepMs = 250) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
        if (& $Cond) { return $true }
        if ($sw.ElapsedMilliseconds -ge $TimeoutMs) { return $false }
        Start-Sleep -Milliseconds $StepMs
    }
}
function Run-Setup([string]$LogName) {
    $logPath = Join-Path $root "logs\installer\$LogName"
    if (Test-Path $logPath) { Remove-Item -Force $logPath }
    $argLine = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER /MERGETASKS=`"!desktopicon`" /DIR=`"$InstallDir`" /LOG=`"$logPath`""
    $p = Start-Process -FilePath $SetupExe -ArgumentList $argLine -PassThru
    $done = $p.WaitForExit(120000)
    return @{ exited = $done; code = $(if ($done) { $p.ExitCode } else { -1 }); log = $logPath }
}
function Get-UninstallEntry {
    $keys = @('HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*', 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*')
    foreach ($k in $keys) {
        Get-ItemProperty -Path $k -ErrorAction SilentlyContinue | Where-Object { $_.DisplayName -like 'Clackwave*' } | Select-Object -First 1
    }
}

$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$exeName = 'Clackwave.exe'
$installedExe = Join-Path $InstallDir $exeName
$distExe = Join-Path $root 'dist\Clackwave.exe'
$expectedHash = (Get-FileHash -LiteralPath $distExe -Algorithm SHA256).Hash

# Clean slate: ask any leftover test install window to quit, remove old test dir.
$old = [ClackInst]::FindWindowW('ClackwaveMainWindow', [IntPtr]::Zero)
if ($old -ne [IntPtr]::Zero) { [void][ClackInst]::PostMessageW($old, 0x800E, [IntPtr]103, [IntPtr]0); Start-Sleep -Milliseconds 800 }
if (Test-Path -LiteralPath $InstallDir) {
    # only delete if it looks like a previous test install (unins000.exe or Clackwave.exe or empty)
    $items = @(Get-ChildItem -LiteralPath $InstallDir -Force -ErrorAction SilentlyContinue)
    if ($items.Count -eq 0 -or (Test-Path (Join-Path $InstallDir 'unins000.exe')) -or (Test-Path $installedExe)) { Remove-Item -LiteralPath $InstallDir -Recurse -Force }
    else { throw "InstallDir exists and does not look like a Clackwave test install: $InstallDir" }
}

# ---------------------------------------------------------------- 1) silent install
$setupVer = (Get-Item -LiteralPath $SetupExe).VersionInfo
$r1 = Run-Setup 'install-1.log'
Add-Check 'setup_version_1.2.0' ($setupVer.FileVersion -like '1.2.0*' -or $setupVer.ProductVersion -like '1.2.0*') "setup file version=$($setupVer.FileVersion) product=$($setupVer.ProductVersion)"
$files = @('Clackwave.exe', 'README.txt', 'CREDITS.md', 'LICENSE.txt', 'licenses\CC-BY-4.0.txt', 'licenses\MIT.txt', 'licenses\THIRD-PARTY-NOTICES.txt', 'licenses\Apache-2.0.txt')
$missing = @($files | Where-Object { -not (Test-Path (Join-Path $InstallDir $_)) })
Add-Check 'silent_install_succeeds' ($r1.exited -and $r1.code -eq 0 -and $missing.Count -eq 0) "exit=$($r1.code) missing=$($missing -join ',')"
if ($missing.Count -gt 0) { throw "install did not produce expected files: $($missing -join ', ')" }
$instVer = (Get-Item -LiteralPath $installedExe).VersionInfo
$instHash = (Get-FileHash -LiteralPath $installedExe -Algorithm SHA256).Hash
Add-Check 'installed_exe_matches_dist' ($instHash -eq $expectedHash -and $instVer.FileVersion -like '1.2.0*') "version=$($instVer.FileVersion) product=$($instVer.ProductName) sha_match=$($instHash -eq $expectedHash)"
$entry1 = Get-UninstallEntry
Add-Check 'uninstall_entry_registered' ($null -ne $entry1 -and $entry1.DisplayName -like 'Clackwave 1.2.0*') "DisplayName=$($entry1.DisplayName) DisplayVersion=$($entry1.DisplayVersion)"
$unins = Join-Path $InstallDir 'unins000.exe'
Add-Check 'uninstaller_present' (Test-Path -LiteralPath $unins) ''

# ---------------------------------------------------------------- 2) selftest + UI smoke on the installed exe
$selfReport = Join-Path $root 'logs\installer\installed-selftest.json'
Remove-Item -Force -ErrorAction SilentlyContinue $selfReport
$sp = Start-Process -FilePath $installedExe -ArgumentList "--selftest --report `"$selfReport`"" -PassThru -Wait
$selfOk = ($sp.ExitCode -eq 0) -and (Test-Path $selfReport) -and ((Get-Content -Raw $selfReport) -match '"overall_pass":\s*true')
Add-Check 'installed_selftest_passes' $selfOk "exit=$($sp.ExitCode) report=$selfReport"

$uiReport = Join-Path $root 'logs\ui-smoke-installed.json'
$uiOk = $true
if (-not $SkipUiSmoke) {
    $uiOut = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root 'tests\ui_smoke.ps1') -Exe $installedExe -Report $uiReport -DataDir (Join-Path $root 'temp\qa\ui-smoke-installed-data') -TraceFile (Join-Path $root 'temp\qa\ui-smoke-installed-trace.log') -ShotsDir (Join-Path $root 'logs\smoke-shots-installed') 2>&1
    $uiCode = $LASTEXITCODE
    $uiOut | Set-Content (Join-Path $root 'logs\ui-smoke-installed.out.log')
    $uiOk = ($uiCode -eq 0)
    Add-Check 'installed_ui_smoke_passes' $uiOk "exit=$uiCode report=$uiReport"
    $uiOut | Select-Object -Last 2 | ForEach-Object { Write-Output "    $_" }
} else { Write-Output '  (UI smoke skipped)' }

$settingsUsed = Join-Path $root 'temp\qa\ui-smoke-installed-data\settings.ini'
$settingsHashBefore = if (Test-Path $settingsUsed) { (Get-FileHash -LiteralPath $settingsUsed -Algorithm SHA256).Hash } else { '' }

# ---------------------------------------------------------------- 3) reinstall while the installed app is running
$upgData = Join-Path $root 'temp\qa\upgrade-data'
if (Test-Path $upgData) { Remove-Item -Recurse -Force $upgData }
New-Item -ItemType Directory -Force -Path $upgData | Out-Null
$running = Start-Process -FilePath $installedExe -ArgumentList "--data-dir `"$upgData`"" -PassThru
$win = [IntPtr]::Zero
$shown = Wait-Until { $script:win = [ClackInst]::FindWindowW('ClackwaveMainWindow', [IntPtr]::Zero); $script:win -ne [IntPtr]::Zero } 10000 150
Add-Check 'installed_app_launches_interactively' ($shown -and -not $running.HasExited) "hwnd=$win pid=$($running.Id)"
$r2 = Run-Setup 'install-2-while-running.log'
$closedBySetup = $false
if ($shown) { $closedBySetup = $running.WaitForExit(8000) }
if (-not $closedBySetup -and -not $running.HasExited) { try { $running.Kill() } catch {} }
$winAfter = [ClackInst]::FindWindowW('ClackwaveMainWindow', [IntPtr]::Zero)
$hashAfterUpgrade = (Get-FileHash -LiteralPath $installedExe -Algorithm SHA256).Hash
Add-Check 'reinstall_closes_running_app_and_replaces_files' ($r2.exited -and $r2.code -eq 0 -and $closedBySetup -and $winAfter -eq [IntPtr]::Zero -and $hashAfterUpgrade -eq $expectedHash) "setup_exit=$($r2.code) app_closed=$closedBySetup window_gone=$($winAfter -eq [IntPtr]::Zero)"
$settingsHashAfter = if (Test-Path $settingsUsed) { (Get-FileHash -LiteralPath $settingsUsed -Algorithm SHA256).Hash } else { '' }
Add-Check 'upgrade_preserves_user_settings' ($settingsHashBefore -ne '' -and $settingsHashAfter -eq $settingsHashBefore) "settings=$settingsUsed unchanged=$($settingsHashAfter -eq $settingsHashBefore)"

# ---------------------------------------------------------------- 4) uninstall
# Seed a "Start with Windows" Run value to prove the uninstaller removes it.
Set-ItemProperty -Path $runKey -Name 'Clackwave' -Value "`"$installedExe`" --background" -Type String
$logU = Join-Path $root 'logs\installer\uninstall.log'
if (Test-Path $logU) { Remove-Item -Force $logU }
$up = Start-Process -FilePath $unins -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=`"$logU`"" -PassThru
[void]$up.WaitForExit(30000)
$removed = Wait-Until { (-not (Test-Path -LiteralPath $installedExe)) -and (-not (Test-Path -LiteralPath $unins)) } 30000 250
Start-Sleep -Milliseconds 600
$entryAfter = Get-UninstallEntry
$runAfter = $null
try { $runAfter = (Get-ItemProperty -Path $runKey -Name 'Clackwave' -ErrorAction Stop).Clackwave } catch {}
$dirLeft = if (Test-Path -LiteralPath $InstallDir) { @(Get-ChildItem -LiteralPath $InstallDir -Force -ErrorAction SilentlyContinue).Count } else { 0 }
$settingsStill = Test-Path -LiteralPath $settingsUsed
Add-Check 'uninstall_removes_program_and_uninstaller' $removed "exe_gone=$(-not (Test-Path -LiteralPath $installedExe)) unins_gone=$(-not (Test-Path -LiteralPath $unins)) dir_items_left=$dirLeft"
Add-Check 'uninstall_removes_uninstall_entry' ($null -eq $entryAfter) "DisplayName=$($entryAfter.DisplayName)"
Add-Check 'uninstall_removes_start_with_windows_value' ($null -eq $runAfter) "run_value=$runAfter"
Add-Check 'uninstall_keeps_user_settings' $settingsStill "settings_path=$settingsUsed"
if (Test-Path -LiteralPath $InstallDir) { Remove-Item -LiteralPath $InstallDir -Recurse -Force -ErrorAction SilentlyContinue }

# ---------------------------------------------------------------- report
$failed = @($checks | Where-Object { -not $_.pass })
$passed = ($failed.Count -eq 0) -and ($checks.Count -gt 0)
$obj = [ordered]@{
    test = 'clackwave-installer-test'
    pass = $passed
    timestamp = (Get-Date).ToString('o')
    setup_exe = $SetupExe
    setup_sha256 = (Get-FileHash -LiteralPath $SetupExe -Algorithm SHA256).Hash
    install_dir = $InstallDir
    checks_total = $checks.Count
    checks_failed = $failed.Count
    checks = @($checks)
}
$obj | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $Report -Encoding UTF8
Write-Output ("Installer test {0}: {1}/{2} checks passed -> {3}" -f $(if ($passed) { 'PASS' } else { 'FAIL' }), ($checks.Count - $failed.Count), $checks.Count, $Report)
if ($passed) { exit 0 } else { exit 1 }
