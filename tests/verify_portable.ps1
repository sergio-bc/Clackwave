# Verifies the portable application ZIP: extracts it to a clean folder, checks contents and hashes,
# runs the engine selftest and the full UI smoke test with the default (portable) data folder,
# and confirms settings are stored in <extracted folder>\data\settings.ini.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File tests\verify_portable.ps1 -Zip dist\Clackwave-1.2.1-portable-win64.zip
param(
    [string]$Zip = 'dist\Clackwave-1.2.1-portable-win64.zip',
    [string]$ExtractDir = 'D:\Temp\Clackwave-portable-test',
    [string]$Report = 'logs\portable-test.json',
    [switch]$SkipUiSmoke,
    [switch]$KeepExtracted
)
$ErrorActionPreference = 'Stop'
if (Test-Path 'D:\Temp') { $env:TEMP = 'D:\Temp'; $env:TMP = 'D:\Temp' }
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
if (-not [IO.Path]::IsPathRooted($Zip)) { $Zip = Join-Path $root $Zip }
$Zip = (Resolve-Path -LiteralPath $Zip).Path
if (-not [IO.Path]::IsPathRooted($Report)) { $Report = Join-Path $root $Report }
New-Item -ItemType Directory -Force -Path 'logs', 'temp\qa', (Split-Path -Parent $Report) | Out-Null

$checks = New-Object System.Collections.ArrayList
function Add-Check([string]$Name, [bool]$Pass, [string]$Detail = '') {
    [void]$checks.Add([ordered]@{ name = $Name; pass = $Pass; detail = $Detail })
    Write-Output ("[{0}] {1}{2}" -f $(if ($Pass) { 'PASS' } else { 'FAIL' }), $Name, $(if ($Detail) { " - $Detail" } else { '' }))
}

$failures = New-Object System.Collections.ArrayList
try {
    # ------------------------------------------------------------ clean extraction
    $old = [System.Diagnostics.Process]::GetProcessesByName('Clackwave')
    if ($old.Count -gt 0) { throw 'A Clackwave process is already running. Quit it before running this test.' }
    if (Test-Path -LiteralPath $ExtractDir) { Remove-Item -LiteralPath $ExtractDir -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $ExtractDir | Out-Null
    $zipSha = (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash.ToLower()
    [System.IO.Compression.ZipFile]::ExtractToDirectory($Zip, $ExtractDir)
    $entries = @()
    $za = [System.IO.Compression.ZipFile]::OpenRead($Zip)
    try { $entries = @($za.Entries | ForEach-Object { $_.FullName }) } finally { $za.Dispose() }
    Add-Check 'portable_zip_extracts' ($entries.Count -gt 0) ("entries=" + $entries.Count + " zip_sha256=" + $zipSha)

    $badEntries = @($entries | Where-Object { $_ -match '(^|/)(src|temp|build|tools|research|config|scripts|tests|\.cargo|\.git)(/|$)' -or $_ -match '\.(rs|pdb|log|ini|part)$' })
    Add-Check 'portable_zip_contains_no_dev_or_temp_files' ($badEntries.Count -eq 0) ($(if ($badEntries.Count) { $badEntries -join ', ' } else { 'only app, docs and licenses' }))

    $exe = Get-ChildItem -LiteralPath $ExtractDir -Recurse -Filter 'Clackwave.exe' | Select-Object -First 1
    if (-not $exe) { throw 'Clackwave.exe not found in the extracted portable ZIP' }
    $exePath = $exe.FullName
    $pkgDir = Split-Path -Parent $exePath
    $required = @('Clackwave.exe', 'portable.flag', 'README.txt', 'CREDITS.md', 'LICENSE.txt', 'licenses\CC-BY-4.0.txt', 'licenses\MIT.txt', 'licenses\THIRD-PARTY-NOTICES.txt', 'licenses\Apache-2.0.txt')
    $missing = @($required | Where-Object { -not (Test-Path (Join-Path $pkgDir $_)) })
    Add-Check 'portable_package_has_required_files' ($missing.Count -eq 0) ("missing=" + ($missing -join ',') + " dir=" + $pkgDir)

    $distExe = Join-Path $root 'dist\Clackwave.exe'
    $exeSha = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLower()
    $distSha = (Get-FileHash -LiteralPath $distExe -Algorithm SHA256).Hash.ToLower()
    Add-Check 'portable_exe_matches_dist_exe' ($exeSha -eq $distSha) "version=$($exe.VersionInfo.FileVersion) sha256=$exeSha"
    $vi = $exe.VersionInfo
    Add-Check 'portable_exe_version_1.2.1' ($vi.FileVersion -like '1.2.1*' -and $vi.ProductName -eq 'Clackwave') "FileVersion=$($vi.FileVersion) Product=$($vi.ProductName)"

    # ------------------------------------------------------------ selftest from the extracted copy
    $selfReport = Join-Path $root 'logs\portable-selftest.json'
    Remove-Item -Force -ErrorAction SilentlyContinue $selfReport
    $sp = Start-Process -FilePath $exePath -ArgumentList "--selftest --allow-injected --report `"$selfReport`"" -PassThru -Wait
    $selfOk = ($sp.ExitCode -eq 0) -and (Test-Path $selfReport) -and ((Get-Content -Raw $selfReport) -match '"overall_pass":\s*true')
    $selfInfo = ''
    if (Test-Path $selfReport) {
        $sr = Get-Content -Raw $selfReport | ConvertFrom-Json
        $selfInfo = "rate=$($sr.audio.sample_rate_hz) Hz period=$($sr.audio.period_frames) frames buffer=$($sr.audio.buffer_frames) frames ($($sr.audio.buffer_latency_ms) ms) low_latency=$($sr.audio.wasapi_shared_low_latency) trigger_to_mix_avg=$($sr.timing.trigger_to_mix_avg_us)us max=$($sr.timing.trigger_to_mix_max_us)us injection=$($sr.input.os_injection_status)"
    }
    Add-Check 'portable_selftest_passes' $selfOk "exit=$($sp.ExitCode) $selfInfo"

    # ------------------------------------------------------------ UI smoke from the extracted copy (portable data folder)
    if (-not $SkipUiSmoke) {
        $uiReport = Join-Path $root 'logs\ui-smoke-portable.json'
        Remove-Item -Force -ErrorAction SilentlyContinue $uiReport
        $uiOut = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root 'tests\ui_smoke.ps1') -Exe $exePath -UseDefaultDataDir -Report $uiReport -TraceFile (Join-Path $root 'temp\qa\ui-smoke-portable-trace.log') -ShotsDir (Join-Path $root 'logs\smoke-shots-portable') 2>&1
        $uiCode = $LASTEXITCODE
        $uiOut | Set-Content (Join-Path $root 'logs\ui-smoke-portable.out.log')
        $uiOut | Select-Object -Last 3 | ForEach-Object { Write-Output "    $_" }
        Add-Check 'portable_ui_smoke_passes' ($uiCode -eq 0) "exit=$uiCode report=$uiReport"
    } else { Write-Output '  (UI smoke skipped)' }

    $dataDir = Join-Path $pkgDir 'data'
    $settingsFile = Join-Path $dataDir 'settings.ini'
    $sOk = Test-Path -LiteralPath $settingsFile
    $sText = if ($sOk) { Get-Content -Raw -LiteralPath $settingsFile } else { '' }
    $sExpected = ($sText -match '(?m)^pack=blue\r?$') -and ($sText -match '(?m)^volume=75\r?$') -and ($sText -match '(?m)^muted=0\r?$') -and ($sText -match '(?m)^close_hint_shown=1\r?$')
    Add-Check 'portable_settings_live_in_exe_folder_data' ($sOk -and ($sExpected -or $SkipUiSmoke)) "path=$settingsFile exists=$sOk content=$(($sText -replace '\r?\n', ' | ').Trim())"
} catch {
    [void]$failures.Add($_.Exception.Message)
    Write-Output ("ERROR: " + $_.Exception.Message)
}

$failed = @($checks | Where-Object { -not $_.pass })
$passed = ($failed.Count -eq 0) -and ($failures.Count -eq 0) -and ($checks.Count -gt 0)
$obj = [ordered]@{
    test = 'clackwave-portable-test'
    pass = $passed
    timestamp = (Get-Date).ToString('o')
    zip = $Zip
    zip_sha256 = $(if (Test-Path $Zip) { (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash.ToLower() } else { '' })
    extract_dir = $ExtractDir
    checks_total = $checks.Count
    checks_failed = $failed.Count
    errors = @($failures)
    checks = @($checks)
}
$obj | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $Report -Encoding UTF8
if ($passed -and -not $KeepExtracted) {
    try { Remove-Item -LiteralPath $ExtractDir -Recurse -Force -ErrorAction SilentlyContinue } catch {}
}
Write-Output ("Portable test {0}: {1}/{2} checks passed -> {3}" -f $(if ($passed) { 'PASS' } else { 'FAIL' }), ($checks.Count - $failed.Count), $checks.Count, $Report)
if ($passed) { exit 0 } else { exit 1 }
