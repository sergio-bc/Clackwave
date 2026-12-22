# Builds the update manifest the app's updater reads from
# https://github.com/sergio-bc/Clackwave/releases/latest/download/updates.json
#
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\make-update-manifest.ps1 `
#       -Version 1.2.1 -SetupExe dist\Clackwave-1.2.1-Setup-x64.exe `
#       -LinuxDeb dist\Clackwave-1.2.1-linux-x64.deb -Notes "What changed in this release"
#
# The JSON is written as UTF-8 without BOM (the app's parser rejects a BOM). The "linux"
# entry is omitted when -LinuxDeb is not given.
param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$SetupExe,
    [string]$LinuxDeb = '',
    [string]$Notes = '',
    [string]$OutFile = 'dist\updates.json'
)
$ErrorActionPreference = 'Stop'

$repo = 'sergio-bc/Clackwave'
$releasesUrl = "https://github.com/$repo/releases"

# Returns an ordered entry with the release download URL, lowercase SHA-256 and size in bytes.
function New-ArtifactEntry([string]$FilePath, [string]$Label) {
    if (-not (Test-Path -LiteralPath $FilePath -PathType Leaf)) {
        throw "$Label not found: $FilePath"
    }
    $file = Get-Item -LiteralPath $FilePath
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    return [ordered]@{
        url    = "$releasesUrl/download/v$Version/$($file.Name)"
        sha256 = $hash
        size   = [long]$file.Length
    }
}

$Version = $Version.Trim()
if (-not $Version) { throw 'Version is empty.' }
if ($Version.StartsWith('v')) { throw "Version must not start with 'v' (got '$Version')." }

$manifest = [ordered]@{
    version = $Version
    notes   = $Notes
    page    = "$releasesUrl/tag/v$Version"
    windows = New-ArtifactEntry $SetupExe 'Setup executable'
}
if ($LinuxDeb) {
    $manifest['linux'] = New-ArtifactEntry $LinuxDeb 'Linux .deb package'
}

if ([IO.Path]::IsPathRooted($OutFile)) {
    $outFull = $OutFile
} else {
    $outFull = Join-Path (Get-Location).Path $OutFile
}
$outDir = Split-Path -Parent $outFull
if ($outDir -and -not (Test-Path -LiteralPath $outDir)) {
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
}

$json = ($manifest | ConvertTo-Json -Depth 5)
[IO.File]::WriteAllText($outFull, $json + "`n", (New-Object System.Text.UTF8Encoding($false)))
Write-Output "wrote $outFull (version $Version)"
