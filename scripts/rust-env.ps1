# Sets up the Rust build environment for Clackwave.
# Dot-source this file from PowerShell (scripts run with -ExecutionPolicy Bypass do this automatically).
#
# On the original PC everything lives under D:\Tools (rustup GNU toolchain, w64devkit, temp on D:).
# On another PC: install Rust from https://rustup.rs and make sure `cargo` is on PATH; the
# D:\Tools overrides below are skipped automatically when those folders do not exist.

# NOTE: do not change $ErrorActionPreference here - callers dot-source this file and rely on 'Stop'.
# Join-Path throws when the drive does not exist (and callers run with $ErrorActionPreference='Stop'),
# so every D:\Tools probe is guarded by a plain .NET drive check first.
$hasD = [System.IO.Directory]::Exists('D:\')
$rustRoot = 'D:\Tools\rust'
if ($hasD -and (Test-Path (Join-Path $rustRoot 'cargo\bin\cargo.exe'))) {
    $env:CARGO_HOME = Join-Path $rustRoot 'cargo'
    $env:RUSTUP_HOME = Join-Path $rustRoot 'rustup'
    $env:PATH = "$(Join-Path $rustRoot 'cargo\bin');$env:PATH"
}

# Default rustup location, used when cargo is not already on PATH (e.g. a PC without D:\Tools).
$defaultCargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue) -and (Test-Path (Join-Path $defaultCargoBin 'cargo.exe'))) {
    $env:PATH = "$defaultCargoBin;$env:PATH"
}

$w64bin = 'D:\Tools\w64devkit-sfx\w64devkit\bin'
if ($hasD -and (Test-Path (Join-Path $w64bin 'dlltool.exe'))) {
    $env:PATH = "$w64bin;$env:PATH"
}

if ($hasD -and (Test-Path 'D:\Temp')) {
    $env:TEMP = 'D:\Temp'
    $env:TMP = 'D:\Temp'
}

$linker = 'D:\Tools\rust\rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained\x86_64-w64-mingw32-gcc.exe'
if ($hasD -and (Test-Path $linker)) {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $linker
}

if ($hasD -and (Test-Path (Join-Path $rustRoot 'cargo\bin\cargo.exe'))) {
    $env:CARGO = Join-Path $rustRoot 'cargo\bin\cargo.exe'
} elseif (-not $env:CARGO) {
    $env:CARGO = 'cargo'
}

$env:PYTHONPYCACHEPREFIX = Join-Path (Split-Path -Parent $PSScriptRoot) 'temp\pycache'
