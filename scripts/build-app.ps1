# Builds Clackwave.exe (release) and copies it to dist\Clackwave.exe.
# Usage:  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-app.ps1 [-SkipTests] [-NoDist] [-ForceResource]
#   -ForceResource  always recompile assets\win\app_res.o from app.rc/app.manifest/app.ico
#                   (used by CI so a committed resource object can never go stale)
param(
    [switch]$SkipTests,
    [switch]$NoDist,
    [switch]$ForceResource
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
. (Join-Path $PSScriptRoot 'rust-env.ps1')

New-Item -ItemType Directory -Force -Path (Join-Path $root 'logs'), (Join-Path $root 'dist') | Out-Null

# Runs a native command (cargo writes progress to stderr, which Windows PowerShell 5.1 would turn
# into a terminating error while $ErrorActionPreference is 'Stop'), tees its output to a log file
# and returns its exit code through $script:LastNativeExit.
function Invoke-NativeLogged([string]$exe, [string[]]$arguments, [string]$logPath, [int]$tail) {
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $out = & $exe @arguments 2>&1
    $code = $LASTEXITCODE
    $ErrorActionPreference = $prev
    $lines = @($out | ForEach-Object { "$_" })
    $lines | Set-Content -Path $logPath -Encoding UTF8
    $lines | Select-Object -Last $tail | ForEach-Object { Write-Output $_ }
    $script:LastNativeExit = $code
}

# Resource object (icon + manifest + version info): rebuild when forced, missing or when sources are newer.
$res = Join-Path $root 'assets\win\app_res.o'
$resSrc = @('assets\win\app.rc', 'assets\win\app.manifest', 'assets\icons\app.ico')
$needRes = $ForceResource -or (-not (Test-Path $res))
if (-not $needRes) {
    $rt = (Get-Item $res).LastWriteTime
    foreach ($s in $resSrc) { if ((Test-Path $s) -and ((Get-Item $s).LastWriteTime -gt $rt)) { $needRes = $true } }
}
if ($needRes) {
    try {
        & (Join-Path $PSScriptRoot 'build-resource.ps1')
    } catch {
        # With -ForceResource a failed rebuild must fail the build instead of silently linking the old object.
        if ($ForceResource) { throw "Resource rebuild failed: $($_.Exception.Message)" }
        Write-Warning $_.Exception.Message
    }
}

if (-not $SkipTests) {
    Write-Output '== cargo test --release =='
    Invoke-NativeLogged 'cargo' @('test', '--release') (Join-Path $root 'logs\cargo-test.log') 25
    if ($script:LastNativeExit -ne 0) { throw "cargo test failed (exit $script:LastNativeExit); see logs\cargo-test.log" }
}

Write-Output '== cargo build --release =='
Invoke-NativeLogged 'cargo' @('build', '--release') (Join-Path $root 'logs\cargo-build.log') 8
if ($script:LastNativeExit -ne 0) { throw "cargo build failed (exit $script:LastNativeExit); see logs\cargo-build.log" }

$exe = Join-Path $root 'build\cargo-target\release\clackwave.exe'
if (-not (Test-Path $exe)) { throw "build output missing: $exe" }
$size = (Get-Item $exe).Length
Write-Output ("built: {0} ({1:N0} bytes, {2:N2} MB)" -f $exe, $size, ($size / 1MB))

if (-not $NoDist) {
    Copy-Item $exe (Join-Path $root 'dist\Clackwave.exe') -Force
    Write-Output 'copied to dist\Clackwave.exe'
}
