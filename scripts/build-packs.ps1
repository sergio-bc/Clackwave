# Regenerates assets\packs\*.clackpack, src\generated_packs.rs and logs\pack-build-report.json
# from temp\upstream\ (run scripts\fetch_packs.ps1 first if temp\upstream is empty).
# The generated files are part of the project; run this only after changing config\keys.txt,
# config\packs.json or tools\packgen\src\main.rs.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
. (Join-Path $PSScriptRoot 'rust-env.ps1')

if (-not (Test-Path 'temp\upstream\cherrymx-red-abs\sound.ogg')) {
    & (Join-Path $PSScriptRoot 'fetch_packs.ps1')
}

$target = Join-Path $root 'temp\packgen-target'
New-Item -ItemType Directory -Force -Path (Join-Path $root 'logs'), $target | Out-Null
$env:CARGO_TARGET_DIR = $target
Write-Output '== building and running packgen =='
$prev = $ErrorActionPreference
$ErrorActionPreference = 'Continue'   # cargo writes progress to stderr
& cargo run --release --manifest-path (Join-Path $root 'tools\packgen\Cargo.toml') 2>&1 | Tee-Object -FilePath (Join-Path $root 'logs\packgen.log') | Select-Object -Last 30
$code = $LASTEXITCODE
$ErrorActionPreference = $prev
if ($code -ne 0) { throw "packgen failed (exit $code); see logs\packgen.log" }
Remove-Item Env:\CARGO_TARGET_DIR -ErrorAction SilentlyContinue
Write-Output 'packs rebuilt: assets\packs\*.clackpack, src\generated_packs.rs, logs\pack-build-report.json'
Write-Output 'Rebuild the app (scripts\build-app.ps1) so the new pack data is embedded.'
