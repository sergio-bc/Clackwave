# Packages the portable app ZIP and the portable project ZIP into dist\, then writes SHA256SUMS.txt.
# Expects dist\Clackwave.exe and dist\Clackwave-1.1.0-Setup-x64.exe to exist first
# (scripts\build-app.ps1 and scripts\build-installer.ps1).
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package.ps1
param(
    [switch]$SkipProjectZip
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# Version comes from the app source so every artifact name matches it.
$verLine = Select-String -Path 'src\win.rs' -Pattern 'APP_VERSION:\s*&str\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $verLine) { throw 'Could not read APP_VERSION from src\win.rs' }
$ver = $verLine.Matches[0].Groups[1].Value
Write-Output "version: $ver"

$dist = Join-Path $root 'dist'
$exe = Join-Path $dist 'Clackwave.exe'
$setup = Join-Path $dist "Clackwave-$ver-Setup-x64.exe"
$portableZip = Join-Path $dist "Clackwave-$ver-portable-win64.zip"
$projectZip = Join-Path $dist "Clackwave-$ver-project.zip"

foreach ($f in @($exe, $setup, (Join-Path $root 'CREDITS.md'), (Join-Path $root 'LICENSE'), (Join-Path $root 'docs\README.txt'), (Join-Path $root 'licenses\CC-BY-4.0.txt'), (Join-Path $root 'licenses\MIT.txt'), (Join-Path $root 'licenses\Apache-2.0.txt'), (Join-Path $root 'licenses\THIRD-PARTY-NOTICES.txt'))) {
    if (-not (Test-Path $f)) { throw "required input missing: $f" }
}

function Reset-Dir([string]$path) {
    if (Test-Path $path) { Remove-Item $path -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $path | Out-Null
}
function New-ZipFromDir([string]$srcDir, [string]$zipPath) {
    if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
    [System.IO.Compression.ZipFile]::CreateFromDirectory($srcDir, $zipPath, [System.IO.Compression.CompressionLevel]::Optimal, $true)
    $len = (Get-Item $zipPath).Length
    Write-Output ("wrote {0} ({1:N0} bytes, {2:N2} MB)" -f $zipPath, $len, ($len / 1MB))
}
function Copy-To([string]$from, [string]$toDir) {
    # Copies the *contents* of a folder into $toDir (or a single file into it), so the result is
    # e.g. <toDir>\CC-BY-4.0.txt rather than <toDir>\licenses\CC-BY-4.0.txt.
    New-Item -ItemType Directory -Force -Path $toDir | Out-Null
    $item = Get-Item -LiteralPath $from -Force
    if ($item.PSIsContainer) {
        Get-ChildItem -LiteralPath $from -Force | ForEach-Object {
            Copy-Item -LiteralPath $_.FullName -Destination $toDir -Recurse -Force
        }
    } else {
        Copy-Item -LiteralPath $from -Destination $toDir -Force
    }
}
function Set-TreeTimestamp([string]$treeRoot, [datetime]$when) {
    # Normalize every staged file/directory timestamp before zipping. ZIP entries store the
    # source file's modification time, and fresh copies get "now"; a fixed timestamp makes
    # repeated packaging of unchanged inputs produce byte-identical ZIPs.
    $all = @(Get-ChildItem -LiteralPath $treeRoot -Recurse -Force)
    foreach ($it in @($all | Where-Object { -not $_.PSIsContainer })) { $it.LastWriteTime = $when }
    foreach ($it in @($all | Where-Object { $_.PSIsContainer } | Sort-Object { $_.FullName.Length } -Descending)) { $it.LastWriteTime = $when }
    (Get-Item -LiteralPath $treeRoot -Force).LastWriteTime = $when
}
$ZipTimestamp = [datetime]::new(2026, 12, 19, 0, 0, 0, [System.DateTimeKind]::Local)

# ---------------------------------------------------------------- portable app ZIP
$stageRoot = Join-Path $root 'temp\stage'
$portableName = "Clackwave-$ver-portable-win64"
$portableDir = Join-Path $stageRoot "portable\$portableName"
Reset-Dir $portableDir
Copy-Item $exe (Join-Path $portableDir 'Clackwave.exe')
Copy-Item (Join-Path $root 'docs\README.txt') (Join-Path $portableDir 'README.txt')
Copy-Item (Join-Path $root 'CREDITS.md') (Join-Path $portableDir 'CREDITS.md')
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $portableDir 'LICENSE.txt')
Copy-To (Join-Path $root 'licenses') (Join-Path $portableDir 'licenses')
# The portable.flag file switches settings storage to <exe folder>\data\settings.ini.
$flagPath = Join-Path $portableDir 'portable.flag'
[IO.File]::WriteAllText($flagPath, "Clackwave portable package. Keep this file next to Clackwave.exe so settings are stored in the data folder here.`r`n", (New-Object System.Text.UTF8Encoding($false)))
Set-TreeTimestamp $portableDir $ZipTimestamp
New-ZipFromDir $portableDir $portableZip

# ---------------------------------------------------------------- portable project ZIP
if (-not $SkipProjectZip) {
    $projName = "Clackwave-$ver-project"
    $projDir = Join-Path $stageRoot "project\$projName"
    Reset-Dir $projDir

    # HANDOFF.md lives in docs\ (copied with the docs folder below).
    foreach ($f in @('Cargo.toml', 'Cargo.lock', 'build.rs', '.gitignore', 'README.md', 'CREDITS.md', 'LICENSE')) {
        if (Test-Path (Join-Path $root $f)) { Copy-Item (Join-Path $root $f) (Join-Path $projDir $f) }
        else { Write-Warning "project file missing from workspace: $f" }
    }
    Copy-To (Join-Path $root '.cargo') (Join-Path $projDir '.cargo')
    # Keep the CI workflows (release.yml etc.) in the project ZIP.
    Copy-To (Join-Path $root '.github') (Join-Path $projDir '.github')
    Copy-To (Join-Path $root 'src') (Join-Path $projDir 'src')
    Copy-To (Join-Path $root 'config') (Join-Path $projDir 'config')
    Copy-To (Join-Path $root 'scripts') (Join-Path $projDir 'scripts')
    Copy-To (Join-Path $root 'tests') (Join-Path $projDir 'tests')
    Copy-To (Join-Path $root 'docs') (Join-Path $projDir 'docs')
    Copy-To (Join-Path $root 'research') (Join-Path $projDir 'research')
    Copy-To (Join-Path $root 'licenses') (Join-Path $projDir 'licenses')
    Copy-To (Join-Path $root 'vendor') (Join-Path $projDir 'vendor')

    # assets: icons, licenses, packs and the prebuilt Windows resource object (so windres is optional)
    foreach ($sub in @('assets\icons', 'assets\licenses', 'assets\packs', 'assets\win', 'assets\fonts')) {
        Copy-To (Join-Path $root $sub) (Join-Path $projDir $sub)
    }

    # tools/packgen: only the source crate (no build output)
    $tp = Join-Path $projDir 'tools\packgen'
    New-Item -ItemType Directory -Force -Path (Join-Path $tp 'src') | Out-Null
    Copy-Item (Join-Path $root 'tools\packgen\Cargo.toml') (Join-Path $tp 'Cargo.toml')
    Copy-Item (Join-Path $root 'tools\packgen\Cargo.lock') (Join-Path $tp 'Cargo.lock')
    Copy-Item (Join-Path $root 'tools\packgen\src\main.rs') (Join-Path $tp 'src\main.rs')

    # provenance report + latest stable app artifacts
    $plog = Join-Path $projDir 'logs'
    New-Item -ItemType Directory -Force -Path $plog | Out-Null
    if (Test-Path (Join-Path $root 'logs\pack-build-report.json')) { Copy-Item (Join-Path $root 'logs\pack-build-report.json') (Join-Path $plog 'pack-build-report.json') }
    New-Item -ItemType Directory -Force -Path (Join-Path $projDir 'dist') | Out-Null
    Copy-Item $exe (Join-Path $projDir 'dist\Clackwave.exe') -Force
    Copy-Item $setup (Join-Path $projDir "dist\Clackwave-$ver-Setup-x64.exe") -Force
    Copy-Item $portableZip (Join-Path $projDir "dist\Clackwave-$ver-portable-win64.zip") -Force
    foreach ($linuxName in @("Clackwave-$ver-linux-x64.deb", "Clackwave-$ver-linux-x64.tar.gz")) {
        $lp = Join-Path $dist $linuxName
        if (Test-Path $lp) { Copy-Item $lp (Join-Path $projDir "dist\$linuxName") -Force }
    }

    # stale project zip inside old staging is never copied (Reset-Dir above).
    Set-TreeTimestamp $projDir $ZipTimestamp
    New-ZipFromDir $projDir $projectZip
}

# ---------------------------------------------------------------- checksums
$sums = @()
foreach ($name in @('Clackwave.exe', "Clackwave-$ver-Setup-x64.exe", "Clackwave-$ver-portable-win64.zip", "Clackwave-$ver-linux-x64.deb", "Clackwave-$ver-linux-x64.tar.gz", "Clackwave-$ver-project.zip")) {
    $p = Join-Path $dist $name
    if (Test-Path $p) {
        $h = (Get-FileHash $p -Algorithm SHA256).Hash.ToLower()
        # Standard sha256sum text format: "<hex hash><two spaces><file name>" (usable with sha256sum -c).
        $sums += ("{0}  {1}" -f $h, $name)
    }
}
$sumsFile = Join-Path $dist 'SHA256SUMS.txt'
[IO.File]::WriteAllText($sumsFile, (($sums -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))
Write-Output '--- dist ---'
Get-ChildItem $dist -File | ForEach-Object { Write-Output ("{0,-36} {1,12:N0} bytes  {2}" -f $_.Name, $_.Length, $_.LastWriteTime.ToString('HH:mm:ss')) }
$sums | ForEach-Object { Write-Output $_ }
