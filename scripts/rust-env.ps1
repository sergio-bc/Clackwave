# Sets up the Rust build environment for Clackwave.
# Dot-source this file from PowerShell (scripts run with -ExecutionPolicy Bypass do this automatically).
#
# On the original PC everything lives under D:\Tools (rustup GNU toolchain, w64devkit, temp on D:).
# On another PC: install Rust from https://rustup.rs and make sure `cargo` is on PATH; the
# D:\Tools overrides below are skipped automatically when those folders do not exist.

# NOTE: do not change $ErrorActionPreference here - callers dot-source this file and rely on 'Stop'.
$rustRoot = 'D:\Tools\rust'
if (Test-Path (Join-Path $rustRoot 'cargo\bin\cargo.exe')) {
    $env:CARGO_HOME = Join-Path $rustRoot 'cargo'
    $env:RUSTUP_HOME = Join-Path $rustRoot 'rustup'
    $env:PATH = "$(Join-Path $rustRoot 'cargo\bin');$env:PATH"
}

$w64bin = 'D:\Tools\w64devkit-sfx\w64devkit\bin'
if (Test-Path (Join-Path $w64bin 'dlltool.exe')) {
    $env:PATH = "$w64bin;$env:PATH"
}

if (Test-Path 'D:\Temp') {
    $env:TEMP = 'D:\Temp'
    $env:TMP = 'D:\Temp'
}

$linker = 'D:\Tools\rust\rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained\x86_64-w64-mingw32-gcc.exe'
if (Test-Path $linker) {
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $linker
}

if (Test-Path (Join-Path $rustRoot 'cargo\bin\cargo.exe')) {
    $env:CARGO = Join-Path $rustRoot 'cargo\bin\cargo.exe'
} elseif (-not $env:CARGO) {
    $env:CARGO = 'cargo'
}

$env:PYTHONPYCACHEPREFIX = Join-Path (Split-Path -Parent $PSScriptRoot) 'temp\pycache'
