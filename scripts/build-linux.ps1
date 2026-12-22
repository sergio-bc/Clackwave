# Builds the Linux (x86_64) port of Clackwave from this Windows host and packages it:
#   dist\Clackwave-<ver>-linux-x64.tar.gz   portable bundle with install.sh / uninstall.sh
#   dist\Clackwave-<ver>-linux-x64.deb      Debian package (assembled in pure Python)
#
# Cross compilation uses the Rust target x86_64-unknown-linux-gnu (glibc 2.28) and the Zig C
# compiler as linker driver through zigcc.exe (D:\Tools\zig on PCs with a D: drive; on a D:-less
# PC it is compiled into temp\zigcc from scripts\linux\zigcc.rs). See the Linux notes in HANDOFF.md.
# The Linux binary cannot be executed on this Windows host; run `clackwave --selftest` on Linux.
#
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-linux.ps1 [-SkipBuild]
param(
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# ---- environment: D: toolchain when the drive exists, otherwise locally installed tools ----
$hasD = [System.IO.Directory]::Exists('D:\')
if ($hasD) {
    $env:CARGO_HOME = 'D:\Tools\rust\cargo'
    $env:RUSTUP_HOME = 'D:\Tools\rust\rustup'
    $env:TEMP = 'D:\Temp'
    $env:TMP = 'D:\Temp'
    $env:PATH = "D:\Tools\rust\cargo\bin;D:\Tools\w64devkit-sfx\w64devkit\bin;$env:PATH"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = 'D:\Tools\rust\rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained\x86_64-w64-mingw32-gcc.exe'
    $zigcc = 'D:\Tools\zig\zigcc.exe'
} else {
    # PC without a D: drive: use cargo from %USERPROFILE%\.cargo and winget-installed tools.
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if ((Test-Path $cargoBin) -and -not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:PATH = "$cargoBin;$env:PATH" }
    $pkgRoot = Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Packages'
    if (-not $env:CLACKWAVE_ZIG_EXE) {
        $zigExe = Get-ChildItem -Path $pkgRoot -Directory -Filter 'zig.zig_*' -ErrorAction SilentlyContinue |
            ForEach-Object { Get-ChildItem -Path $_.FullName -Recurse -Filter 'zig.exe' -ErrorAction SilentlyContinue } |
            Select-Object -First 1
        if ($zigExe) { $env:CLACKWAVE_ZIG_EXE = $zigExe.FullName }
    }
    if (-not $env:CLACKWAVE_ZIG_EXE) { throw 'zig.exe not found (install with: winget install zig.zig)' }
    $mingwGcc = Get-ChildItem -Path $pkgRoot -Directory -Filter 'BrechtSanders.WinLibs*' -ErrorAction SilentlyContinue |
        ForEach-Object { Get-ChildItem -Path $_.FullName -Recurse -Filter 'gcc.exe' -ErrorAction SilentlyContinue } |
        Where-Object { $_.DirectoryName -match 'mingw64\\bin$' } | Select-Object -First 1
    if ($mingwGcc) { $env:PATH = "$($mingwGcc.DirectoryName);$env:PATH" }
    $pyExe = Get-ChildItem -Path (Join-Path $env:LOCALAPPDATA 'Programs\Python') -Recurse -Filter 'python.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($pyExe) { $env:PATH = "$($pyExe.DirectoryName);$env:PATH" }
    $zigcc = Join-Path $root 'temp\zigcc\zigcc.exe'
    if (-not (Test-Path $zigcc)) {
        $rustc = Get-Command rustc -ErrorAction SilentlyContinue
        if (-not $rustc) { throw "rustc not found, cannot compile zigcc.rs to $zigcc" }
        New-Item -ItemType Directory -Force -Path (Split-Path $zigcc) | Out-Null
        & $rustc.Source -O -o $zigcc (Join-Path $root 'scripts\linux\zigcc.rs')
        if ($LASTEXITCODE -ne 0) { throw "Failed to compile zigcc.rs (exit $LASTEXITCODE)" }
    }
}
if (-not (Test-Path $zigcc)) { throw "Zig cc wrapper missing: $zigcc (see HANDOFF.md Linux cross-build notes)" }
$env:CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER = $zigcc

$verLine = Select-String -Path 'src\linux\platform.rs' -Pattern 'APP_VERSION:\s*&str\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $verLine) { throw 'Could not read APP_VERSION from src\linux\platform.rs' }
$ver = $verLine.Matches[0].Groups[1].Value
$winVerLine = Select-String -Path 'src\win.rs' -Pattern 'APP_VERSION:\s*&str\s*=\s*"([^"]+)"' | Select-Object -First 1
if ($winVerLine -and $winVerLine.Matches[0].Groups[1].Value -ne $ver) {
    throw "Version mismatch: src\linux\platform.rs=$ver vs src\win.rs=$($winVerLine.Matches[0].Groups[1].Value)"
}
Write-Output "linux version: $ver"

$target = 'x86_64-unknown-linux-gnu'
if (-not $SkipBuild) {
    Write-Output "== cargo build --release --target $target =="
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'   # cargo writes progress to stderr
    & cmd.exe /c "cargo build --release --target $target > logs\linux-build.log 2>&1"
    $code = $LASTEXITCODE
    $ErrorActionPreference = $prev
    if ($code -ne 0) {
        Get-Content logs\linux-build.log -Tail 25
        throw "Linux build failed (exit $code); see logs\linux-build.log"
    }
    Write-Output 'build ok'
}

$bin = Join-Path $root "build\cargo-target\$target\release\clackwave"
if (-not (Test-Path $bin)) { throw "Linux binary not found: $bin (run without -SkipBuild first)" }
$binLen = (Get-Item $bin).Length
Write-Output ("binary: {0} ({1:N0} bytes)" -f $bin, $binLen)

# sanity: ELF magic
$fs = [IO.File]::OpenRead($bin)
try {
    $magic = New-Object byte[] 4
    [void]$fs.Read($magic, 0, 4)
} finally { $fs.Close() }
if (-not ($magic[0] -eq 0x7F -and $magic[1] -eq 0x45 -and $magic[2] -eq 0x4C -and $magic[3] -eq 0x46)) {
    throw "Output is not an ELF binary: $bin"
}

# ---- stage the portable bundle ----
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$bundleName = "Clackwave-$ver-linux-x64"
$stageBase = Join-Path $root 'temp\linux-stage'
$stage = Join-Path $stageBase $bundleName
if (Test-Path $stageBase) { Remove-Item $stageBase -Recurse -Force }
New-Item -ItemType Directory -Force -Path $stage | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage 'licenses') | Out-Null

Copy-Item $bin (Join-Path $stage 'clackwave')
Copy-Item 'scripts\linux\install.sh' (Join-Path $stage 'install.sh')
Copy-Item 'scripts\linux\uninstall.sh' (Join-Path $stage 'uninstall.sh')
Copy-Item 'scripts\linux\clackwave.desktop.template' (Join-Path $stage 'clackwave.desktop.template')
Copy-Item 'assets\icons\app.png' (Join-Path $stage 'clackwave.png')
Copy-Item 'docs\README-linux.txt' (Join-Path $stage 'README-linux.txt')
Copy-Item 'CREDITS.md' (Join-Path $stage 'CREDITS.md')
Copy-Item 'LICENSE' (Join-Path $stage 'LICENSE')
Get-ChildItem 'licenses' -File | ForEach-Object { Copy-Item $_.FullName (Join-Path $stage 'licenses') }
$flag = "Clackwave portable bundle. Keep this file next to the clackwave binary so settings are stored in the data folder here.`n"
[IO.File]::WriteAllText((Join-Path $stage 'portable.flag'), $flag, (New-Object System.Text.UTF8Encoding($false)))

# ---- tar.gz + deb (deterministic, pure Python) ----
$tarOut = Join-Path $dist "$bundleName.tar.gz"
$debOut = Join-Path $dist "$bundleName.deb"
foreach ($f in @($tarOut, $debOut)) { if (Test-Path $f) { Remove-Item $f -Force } }
$pyArgs = @('-B', 'scripts\linux\make_packages.py', '--stage', $stage, '--version', $ver, '--tar-out', $tarOut, '--deb-out', $debOut)
$prev = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
$pyOut = & python @pyArgs 2>&1
$pyCode = $LASTEXITCODE
$ErrorActionPreference = $prev
$pyOut | ForEach-Object { Write-Output $_ }
if ($pyCode -ne 0) { throw "make_packages.py failed (exit $pyCode)" }
if (-not (Test-Path $tarOut) -or -not (Test-Path $debOut)) { throw 'Linux packages were not created' }

# ---- refresh SHA256SUMS.txt (same order as scripts\package.ps1) ----
$sums = @()
foreach ($name in @('Clackwave.exe', "Clackwave-$ver-Setup-x64.exe", "Clackwave-$ver-portable-win64.zip", "$bundleName.deb", "$bundleName.tar.gz", "Clackwave-$ver-project.zip")) {
    $p = Join-Path $dist $name
    if (Test-Path $p) {
        $h = (Get-FileHash $p -Algorithm SHA256).Hash.ToLower()
        $sums += ("{0}  {1}" -f $h, $name)
    }
}
$sumsFile = Join-Path $dist 'SHA256SUMS.txt'
[IO.File]::WriteAllText($sumsFile, (($sums -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))
Write-Output '--- linux artifacts ---'
foreach ($name in @("$bundleName.deb", "$bundleName.tar.gz")) {
    $p = Join-Path $dist $name
    Write-Output ("{0,-34} {1,12:N0} bytes  sha256 {2}" -f $name, (Get-Item $p).Length, (Get-FileHash $p -Algorithm SHA256).Hash.ToLower())
}
Write-Output "SHA256SUMS.txt updated: $sumsFile"
