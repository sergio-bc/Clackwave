# Runs the full automated verification suite against the existing dist\ artifacts:
#   1. cargo test --release
#   2. selftest on dist\Clackwave.exe (real WASAPI + Raw Input + SendInput)
#   3. UI smoke test on dist\Clackwave.exe
#   4. installer test: silent install, installed selftest + UI smoke, reinstall while running
#      (settings preserved), silent uninstall (removes Run value, keeps settings)
#   5. portable ZIP test: extract, selftest + UI smoke using <exe folder>\data\settings.ini
# Writes logs\verify-summary.json. Nothing is rebuilt; run build-app.ps1 / build-installer.ps1 /
# package.ps1 first if dist\ is stale.
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify.ps1
param(
    [switch]$SkipUnitTests,
    [switch]$SkipUiSmoke,
    [switch]$SkipInstaller,
    [switch]$SkipPortable
)
$ErrorActionPreference = 'Stop'
if (Test-Path 'D:\Temp') { $env:TEMP = 'D:\Temp'; $env:TMP = 'D:\Temp' }
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
. (Join-Path $PSScriptRoot 'rust-env.ps1')
New-Item -ItemType Directory -Force -Path (Join-Path $root 'logs') | Out-Null

$results = [ordered]@{}
$timings = [ordered]@{}
function Step([string]$name, [scriptblock]$body) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    Write-Output "== $name =="
    $ok = $false
    try {
        # The body writes informational lines and ends with `return <bool>`; PowerShell puts the
        # returned value last in the output array, so only the last item is the pass/fail result.
        # (Casting the whole array to [bool] would be true whenever any info line was printed.)
        $out = @(& $body)
        if ($out.Count -gt 0) {
            for ($i = 0; $i -lt $out.Count - 1; $i++) { Write-Output $out[$i] }
            $lastItem = $out[$out.Count - 1]
            $ok = ($lastItem -is [bool]) -and $lastItem
        }
    } catch { Write-Output ("  ERROR: " + $_.Exception.Message); $ok = $false }
    $sw.Stop()
    $results[$name] = $ok
    $timings[$name] = [int]$sw.Elapsed.TotalSeconds
    Write-Output ("-> {0} ({1}s)" -f $(if ($ok) { 'PASS' } else { 'FAIL' }), [int]$sw.Elapsed.TotalSeconds)
}

$distExe = Join-Path $root 'dist\Clackwave.exe'
if (-not (Test-Path $distExe)) { throw 'dist\Clackwave.exe missing; run scripts\build-app.ps1 first.' }

if (-not $SkipUnitTests) {
    Step 'unit_tests' {
        $prev = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'   # cargo writes progress to stderr
        $out = & cargo test --release 2>&1
        $code = $LASTEXITCODE
        $ErrorActionPreference = $prev
        $out | Set-Content (Join-Path $root 'logs\cargo-test.log')
        $summary = ($out | Select-String -Pattern 'test result:' | Select-Object -Last 1).Line
        Write-Output ("  " + $summary)
        return [bool](($code -eq 0) -and ($summary -match 'passed'))
    }
}

Step 'standalone_selftest' {
    $rep = Join-Path $root 'logs\selftest-standalone.json'
    Remove-Item -Force -ErrorAction SilentlyContinue $rep
    $p = Start-Process -FilePath $distExe -ArgumentList "--selftest --allow-injected --report `"$rep`"" -PassThru -Wait
    if ($p.ExitCode -ne 0 -or -not (Test-Path $rep)) { Write-Output "  selftest exit=$($p.ExitCode)"; return $false }
    $r = Get-Content -Raw $rep | ConvertFrom-Json
    Write-Output ("  rate={0} Hz period={1}f buffer={2}f ({3} ms) low_latency={4} trigger_to_mix avg={5}us max={6}us mix_max={7}us injection={8}" -f $r.audio.sample_rate_hz, $r.audio.period_frames, $r.audio.buffer_frames, $r.audio.buffer_latency_ms, $r.audio.wasapi_shared_low_latency, $r.timing.trigger_to_mix_avg_us, $r.timing.trigger_to_mix_max_us, $r.audio.max_mix_us, $r.input.os_injection_status)
    return [bool]$r.overall_pass
}

if (-not $SkipUiSmoke) {
    Step 'standalone_ui_smoke' {
        $rep = Join-Path $root 'logs\ui-smoke-standalone.json'
        Remove-Item -Force -ErrorAction SilentlyContinue $rep
        $prev = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'   # child may write progress to stderr
        & powershell.exe -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root 'tests\ui_smoke.ps1') -Exe $distExe -Report $rep -ShotsDir (Join-Path $root 'logs\smoke-shots-standalone') *> (Join-Path $root 'logs\ui-smoke-standalone.out.log')
        $code = $LASTEXITCODE
        $ErrorActionPreference = $prev
        $last = Get-Content (Join-Path $root 'logs\ui-smoke-standalone.out.log') -Tail 1
        Write-Output ("  " + $last)
        return [bool]($code -eq 0)
    }
}

if (-not $SkipInstaller) {
    Step 'installer_test' {
        $rep = Join-Path $root 'logs\installer-test.json'
        Remove-Item -Force -ErrorAction SilentlyContinue $rep
        $argList = '-NoProfile -ExecutionPolicy Bypass -File "' + (Join-Path $root 'tests\verify_installer.ps1') + '"'
        if ($SkipUiSmoke) { $argList += ' -SkipUiSmoke' }
        $p = Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -WorkingDirectory $root -RedirectStandardOutput (Join-Path $root 'logs\verify-installer.out.log') -RedirectStandardError (Join-Path $root 'logs\verify-installer.err.log') -NoNewWindow -PassThru -Wait
        Get-Content (Join-Path $root 'logs\verify-installer.out.log') -Tail 6 | ForEach-Object { Write-Output ("  " + $_) }
        return [bool](($p.ExitCode -eq 0) -and (Test-Path $rep))
    }
}

if (-not $SkipPortable) {
    Step 'portable_test' {
        $rep = Join-Path $root 'logs\portable-test.json'
        Remove-Item -Force -ErrorAction SilentlyContinue $rep
        $argList = '-NoProfile -ExecutionPolicy Bypass -File "' + (Join-Path $root 'tests\verify_portable.ps1') + '"'
        if ($SkipUiSmoke) { $argList += ' -SkipUiSmoke' }
        $p = Start-Process -FilePath 'powershell.exe' -ArgumentList $argList -WorkingDirectory $root -RedirectStandardOutput (Join-Path $root 'logs\verify-portable.out.log') -RedirectStandardError (Join-Path $root 'logs\verify-portable.err.log') -NoNewWindow -PassThru -Wait
        Get-Content (Join-Path $root 'logs\verify-portable.out.log') -Tail 8 | ForEach-Object { Write-Output ("  " + $_) }
        return [bool](($p.ExitCode -eq 0) -and (Test-Path $rep))
    }
}

$failed = @($results.GetEnumerator() | Where-Object { -not $_.Value })
$allPass = ($failed.Count -eq 0) -and ($results.Count -gt 0)
$verLine = Select-String -Path (Join-Path $root 'src\win.rs') -Pattern 'APP_VERSION:\s*&str\s*=\s*"([^"]+)"' | Select-Object -First 1
$ver = if ($verLine) { $verLine.Matches[0].Groups[1].Value } else { '0.0.0' }
function Get-ArtifactInfo([string]$path) {
    if (Test-Path -LiteralPath $path) {
        return [ordered]@{ bytes = (Get-Item -LiteralPath $path).Length; sha256 = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLower() }
    }
    return $null
}
$summary = [ordered]@{
    test = 'clackwave-verify'
    pass = $allPass
    timestamp = (Get-Date).ToString('o')
    version = $ver
    results = $results
    timing_seconds = $timings
    artifacts = [ordered]@{
        exe = Get-ArtifactInfo (Join-Path $root 'dist\Clackwave.exe')
        setup = Get-ArtifactInfo (Join-Path $root "dist\Clackwave-$ver-Setup-x64.exe")
        portable_zip = Get-ArtifactInfo (Join-Path $root "dist\Clackwave-$ver-portable-win64.zip")
        project_zip = Get-ArtifactInfo (Join-Path $root "dist\Clackwave-$ver-project.zip")
    }
}
$summary | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $root 'logs\verify-summary.json') -Encoding UTF8
Write-Output '--- verify summary ---'
foreach ($k in $results.Keys) { Write-Output ("  {0,-22} {1}  ({2}s)" -f $k, $(if ($results[$k]) { 'PASS' } else { 'FAIL' }), $timings[$k]) }
Write-Output ("verify overall: {0} -> logs\verify-summary.json" -f $(if ($allPass) { 'PASS' } else { 'FAIL' }))
if ($allPass) { exit 0 } else { exit 1 }
