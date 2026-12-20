# Downloads the pinned upstream Mechvibes sound-pack files (CC BY 4.0) into temp\upstream\ and
# verifies every file against a pinned SHA-256 hash. Only needed to regenerate the .clackpack
# assets; the generated packs are already checked in under assets\packs\, so rebuilding the app
# normally needs no network.
#
# Upstream: https://github.com/hainguyents13/mechvibes  commit f2866faed9836fccb21fc3bb0b88977c5e8e67ba
# Credit:   Keyboard sounds from Mechvibes (https://mechvibes.com) - Hai Nguyen, CC BY 4.0
param(
    [switch]$Force
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$commit = 'f2866faed9836fccb21fc3bb0b88977c5e8e67ba'
$base = "https://raw.githubusercontent.com/hainguyents13/mechvibes/$commit"
$up = Join-Path $root 'temp\upstream'
New-Item -ItemType Directory -Force -Path $up, (Join-Path $root 'assets\licenses') | Out-Null

# upstream relative path -> (local relative path under temp\upstream, sha256)
$files = @(
    @('soundpacks/LICENSE', 'mechvibes-soundpacks-LICENSE.txt', '33fd8d077e0088df37faf31ad7387b77d316dc315531b25cd36f79c9ce6b72f1'),
    @('soundpacks/keyboard/cherrymx-red-abs/config.json', 'cherrymx-red-abs/config.json', 'd5fbd9b5a38961fbc68d11cb9724eda971b051a9e291cdec4983391c24648df1'),
    @('soundpacks/keyboard/cherrymx-red-abs/sound.ogg', 'cherrymx-red-abs/sound.ogg', '330f91fc14f5a5232594f17058f02603ea67226fafd362fcf94e90463dbdcb40'),
    @('soundpacks/keyboard/cherrymx-blue-abs/config.json', 'cherrymx-blue-abs/config.json', '580553597e762beec8d0ed0b7b3792cdf095379f6f2ba276043a2e90fce685e8'),
    @('soundpacks/keyboard/cherrymx-blue-abs/sound.ogg', 'cherrymx-blue-abs/sound.ogg', '8cf6f7dc90f869b5544c4ec8d1fdb8d975c057d9383020920b03cf46323b1ca1'),
    @('soundpacks/keyboard/cherrymx-brown-pbt/config.json', 'cherrymx-brown-pbt/config.json', '9b5014751f85cb40ac3effa57a8d5d05227d7d86bb4d5696a7792e82a95a95d2'),
    @('soundpacks/keyboard/cherrymx-brown-pbt/sound.ogg', 'cherrymx-brown-pbt/sound.ogg', '10390a4325fe218b005c509cac28c90bdd21c16bfcc303fe57d51d2588efd047'),
    @('soundpacks/keyboard/cherrymx-black-pbt/config.json', 'cherrymx-black-pbt/config.json', '2a1af240f42f542b90604e6f77cecb0d56ea8a8d480f4696f882ec55eaa56a2d'),
    @('soundpacks/keyboard/cherrymx-black-pbt/sound.ogg', 'cherrymx-black-pbt/sound.ogg', '29f3ce7f6b700db7076831ceb2ef8b616652538195690707763563b4a8805b37'),
    @('soundpacks/keyboard/topre-purple-hybrid-pbt/config.json', 'topre-purple-hybrid-pbt/config.json', '6de7ff110010b0b62807d96e778352386c514be5f5749acbd05e27b54837a90a'),
    @('soundpacks/keyboard/topre-purple-hybrid-pbt/sound.ogg', 'topre-purple-hybrid-pbt/sound.ogg', 'af073650844bced0050df018bf872b16307a1143c8f356be5ea75340e6dc0298'),
    @('soundpacks/keyboard/eg-crystal-purple/config.json', 'eg-crystal-purple/config.json', '92f3c08d939f2cf02885027e7e5ccbb35ae7b6feb11d0fbe5d2fb13fc97dd2ba'),
    @('soundpacks/keyboard/eg-crystal-purple/purple.ogg', 'eg-crystal-purple/purple.ogg', '8f5da33383bcbc610fb510e04571c65d07ef6bd214d82fbc39738ee1810b5d84'),
    # Added in 1.1.0: the remaining built-in Cherry MX variants and Everglide Oreo.
    @('soundpacks/keyboard/cherrymx-black-abs/config.json', 'cherrymx-black-abs/config.json', '4298bcc70c192e0cf1ed7fcae6f44d162ff3b7cd4a1b527b4764c80402328f41'),
    @('soundpacks/keyboard/cherrymx-black-abs/sound.ogg', 'cherrymx-black-abs/sound.ogg', '8c23cf05846e7126c3d3b7cde161395dcbabc084493458716bffbdf491ed14ab'),
    @('soundpacks/keyboard/cherrymx-blue-pbt/config.json', 'cherrymx-blue-pbt/config.json', '8f06f895bc2ee4c3c620589c3f198c212fcf7a1da870d6e235e77752cf44f1d2'),
    @('soundpacks/keyboard/cherrymx-blue-pbt/sound.ogg', 'cherrymx-blue-pbt/sound.ogg', '68d46de5a091e4d6daf468327c87e3e75494e645dacc8d55418d5151aaf84349'),
    @('soundpacks/keyboard/cherrymx-brown-abs/config.json', 'cherrymx-brown-abs/config.json', '41385c5d6d635cf42c73b81c1257452eb63cb29d610e4f1035946dcfe912129b'),
    @('soundpacks/keyboard/cherrymx-brown-abs/sound.ogg', 'cherrymx-brown-abs/sound.ogg', '1a77001c5741aff8102c967ba7b8f42d40771506f185174ff40d0de78a265385'),
    @('soundpacks/keyboard/eg-oreo/config.json', 'eg-oreo/config.json', '0cee46ce3a72573818f19b78b4b71974871b1df744bad4e098371d4dbb626e05'),
    @('soundpacks/keyboard/eg-oreo/oreo.ogg', 'eg-oreo/oreo.ogg', '6e40d3e8acaf32b0b19b777fb628c0f563a7d29dc4b6b652c1dadff31c828a98')
)

$failed = 0
foreach ($f in $files) {
    $url = "$base/$($f[0])"
    $dest = Join-Path $up ($f[1] -replace '/', '\')
    $want = $f[2]
    $have = if (Test-Path $dest) { (Get-FileHash $dest -Algorithm SHA256).Hash.ToLower() } else { '' }
    if ($have -ne $want -or $Force) {
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dest) | Out-Null
        Write-Output "downloading $($f[0])"
        try {
            [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
            Invoke-WebRequest -Uri $url -OutFile $dest -UseBasicParsing -TimeoutSec 120
        } catch {
            Write-Warning "download failed: $url ($($_.Exception.Message))"
            $failed++
            continue
        }
        $have = (Get-FileHash $dest -Algorithm SHA256).Hash.ToLower()
    }
    if ($have -ne $want) {
        Write-Warning "SHA-256 mismatch for $($f[0]): expected $want, got $have"
        $failed++
    } else {
        Write-Output "ok  $($f[1])"
    }
}

# Keep the bundled license copy in sync with the upstream license file.
$licSrc = Join-Path $up 'mechvibes-soundpacks-LICENSE.txt'
if ((Test-Path $licSrc) -and ((Get-FileHash $licSrc -Algorithm SHA256).Hash.ToLower() -eq '33fd8d077e0088df37faf31ad7387b77d316dc315531b25cd36f79c9ce6b72f1')) {
    Copy-Item $licSrc (Join-Path $root 'assets\licenses\CC-BY-4.0.txt') -Force
}
if ($failed -gt 0) { throw "$failed upstream file(s) failed verification" }
Write-Output 'all built-in upstream files verified'

# Community sound packs (added in 1.1.0): config/packs.json entries with a source_id point to a
# Mechvibes community pack. The zip is fetched from the public download endpoint and checked
# against the pinned SHA-256 (source_checksum), then extracted to temp\upstream\<upstream_dir>.
# Note: mechvibes.com sits behind Cloudflare; a browser-like client / cookies may be needed.
$packsJson = Get-Content (Join-Path $root 'config\packs.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$zipDir = Join-Path $up '_zips'
New-Item -ItemType Directory -Force -Path $zipDir | Out-Null
$community = @($packsJson.packs | Where-Object { $_.source_id })
$communityFailed = 0
foreach ($p in $community) {
    $destDir = Join-Path $up $p.upstream_dir
    if (Test-Path (Join-Path $destDir 'config.json')) { continue }
    $zipPath = Join-Path $zipDir ("$($p.source_id).zip")
    $have = if (Test-Path $zipPath) { (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLower() } else { '' }
    if ($have -ne $p.source_checksum.ToLower()) {
        Write-Output "downloading community pack $($p.source_id) ($($p.name))"
        try {
            [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
            $headers = @{ 'User-Agent' = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) ClackwavePackFetch/1.1' }
            Invoke-WebRequest -Uri "https://mechvibes.com/api/sound-packs/$($p.source_id)/download" -OutFile $zipPath -Headers $headers -UseBasicParsing -TimeoutSec 120
        } catch {
            Write-Warning "community pack download failed: $($p.source_id) $($p.name) ($($_.Exception.Message)). Download it in a browser from $($p.source_page) and place the zip at $zipPath."
            $communityFailed++
            continue
        }
        $have = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLower()
    }
    if ($have -ne $p.source_checksum.ToLower()) {
        Write-Warning "SHA-256 mismatch for community pack $($p.source_id): expected $($p.source_checksum), got $have"
        $communityFailed++
        continue
    }
    if (Test-Path $destDir) { Remove-Item $destDir -Recurse -Force }
    Expand-Archive -Path $zipPath -DestinationPath $destDir -Force
    Write-Output "ok  community/$($p.upstream_dir)"
}
if ($communityFailed -gt 0) { throw "$communityFailed community pack(s) missing or failed verification (built-in packs and any already-extracted community packs are ready)" }
Write-Output "all upstream files verified ($($community.Count) community packs)"
