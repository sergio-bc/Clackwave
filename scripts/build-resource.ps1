# Compiles the Windows resource script (icon + manifest + version info) into assets\win\app_res.o.
# build.rs links that object into Clackwave.exe when present. Requires windres (w64devkit on this PC:
# D:\Tools\w64devkit-sfx\w64devkit\bin\windres.exe; on another PC any MinGW-w64 windres works).
param(
    [string]$Windres = ''
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
. (Join-Path $PSScriptRoot 'rust-env.ps1')

if (-not $Windres) {
    $candidates = @(
        'D:\Tools\w64devkit-sfx\w64devkit\bin\windres.exe',
        (Join-Path $root 'temp\w64devkit\w64devkit\bin\windres.exe')
    )
    $cmd = Get-Command windres.exe -ErrorAction SilentlyContinue
    if ($cmd) { $candidates += $cmd.Source }
    foreach ($c in $candidates) { if ($c -and (Test-Path $c)) { $Windres = $c; break } }
}
if (-not $Windres -or -not (Test-Path $Windres)) {
    throw 'windres.exe was not found. Install w64devkit (or MinGW-w64) and pass -Windres <path>. The app still builds without app_res.o, but then it has no icon/version info/manifest.'
}

$rc = Join-Path $root 'assets\win\app.rc'
$out = Join-Path $root 'assets\win\app_res.o'
if (-not (Test-Path (Join-Path $root 'assets\icons\app.ico'))) {
    & python -B (Join-Path $root 'scripts\make_icon.py')
}
$log = Join-Path $root 'logs\windres.log'
New-Item -ItemType Directory -Force -Path (Join-Path $root 'logs') | Out-Null
$prev = $ErrorActionPreference
$ErrorActionPreference = 'Continue'   # windres may write warnings to stderr
& $Windres -I assets\win -I assets\icons -i assets\win\app.rc -o assets\win\app_res.o -O coff --target=pe-x86-64 2>&1 | Set-Content $log
$code = $LASTEXITCODE
$ErrorActionPreference = $prev
if ($code -ne 0) { throw "windres failed (exit $code); see logs\windres.log" }
$len = (Get-Item $out).Length
Write-Output "resource object built: assets\win\app_res.o ($len bytes)"
