# Compiles the Clackwave installer with Inno Setup (ISCC.exe).
# Needs dist\Clackwave.exe (run scripts\build-app.ps1 first) and Inno Setup 7.
# On this PC: D:\Tools\InnoSetup7\ISCC.exe. On another PC: pass -Iscc <path> or install Inno Setup 6.3+/7.
# Output: dist\Clackwave-1.2.0-Setup-x64.exe
param(
    [string]$Iscc = ''
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
. (Join-Path $PSScriptRoot 'rust-env.ps1')
New-Item -ItemType Directory -Force -Path (Join-Path $root 'logs'), (Join-Path $root 'dist') | Out-Null

$exe = Join-Path $root 'dist\Clackwave.exe'
if (-not (Test-Path $exe)) {
    throw 'dist\Clackwave.exe is missing. Run scripts\build-app.ps1 first.'
}

if (-not $Iscc) {
    $candidates = @(
        'D:\Tools\InnoSetup7\ISCC.exe',
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 7\ISCC.exe'),
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
        (Join-Path $env:ProgramFiles 'Inno Setup 7\ISCC.exe'),
        (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
    )
    foreach ($c in $candidates) { if ($c -and (Test-Path $c)) { $Iscc = $c; break } }
}
if (-not $Iscc -or -not (Test-Path $Iscc)) {
    throw 'ISCC.exe (Inno Setup) was not found. Install Inno Setup 7 from https://jrsoftware.org/isdl.php and pass -Iscc <path to ISCC.exe>.'
}

$iss = Join-Path $root 'scripts\installer\Clackwave.iss'
$log = Join-Path $root 'logs\installer-build.log'
Write-Output "compiler: $Iscc"
$prev = $ErrorActionPreference
$ErrorActionPreference = 'Continue'   # native tools may write progress to stderr
$out = & $Iscc $iss 2>&1
$code = $LASTEXITCODE
$ErrorActionPreference = $prev
$out | Set-Content -Path $log -Encoding UTF8
$out | Select-Object -Last 8
if ($code -ne 0) { throw "ISCC failed (exit $code); see logs\installer-build.log" }

$setup = Join-Path $root 'dist\Clackwave-1.2.0-Setup-x64.exe'
if (-not (Test-Path $setup)) { throw "installer output missing: $setup" }
$size = (Get-Item $setup).Length
Write-Output ("installer: {0} ({1:N0} bytes, {2:N2} MB)" -f $setup, $size, ($size / 1MB))
