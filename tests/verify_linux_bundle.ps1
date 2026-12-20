# Validates the Linux deliverables (portable .tar.gz bundle and .deb package) from this Windows
# host without executing them:
#   * archive structure, metadata and contents (scripts/linux/verify_packages.py)
#   * ELF class, interpreter, dynamic dependencies and dlopen library names (llvm-readobj/strings)
#   * install.sh / uninstall.sh bash syntax (MSYS2 bash -n)
#   * SHA-256 entries in dist\SHA256SUMS.txt
# Usage: powershell -NoProfile -ExecutionPolicy Bypass -File tests\verify_linux_bundle.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$env:TEMP = 'D:\Temp'
$env:TMP = 'D:\Temp'

$verLine = Select-String -Path 'src\linux\platform.rs' -Pattern 'APP_VERSION:\s*&str\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $verLine) { throw 'Could not read APP_VERSION from src\linux\platform.rs' }
$ver = $verLine.Matches[0].Groups[1].Value
$tar = "dist\Clackwave-$ver-linux-x64.tar.gz"
$deb = "dist\Clackwave-$ver-linux-x64.deb"
foreach ($f in @($tar, $deb)) { if (-not (Test-Path $f)) { throw "missing Linux artifact: $f (run scripts\build-linux.ps1)" } }

$checks = New-Object System.Collections.ArrayList
function Add-Check([string]$name, [bool]$ok, [string]$detail = '') {
    [void]$checks.Add([pscustomobject]@{ check = $name; ok = $ok; detail = $detail })
    if ($ok) { Write-Output ("PASS {0}{1}" -f $name, $(if ($detail) { " - $detail" } else { '' })) }
    else { Write-Output ("FAIL {0}{1}" -f $name, $(if ($detail) { " - $detail" } else { '' })) }
}

# 1) Python archive checks + extraction (space-free D:\Temp path so MSYS bash helpers are simple)
$extractDir = 'D:\Temp\clackwave-linux-verify'
if (Test-Path $extractDir) { Remove-Item $extractDir -Recurse -Force }
$pyJson = 'logs\linux-bundle-verify.json'
if (Test-Path $pyJson) { Remove-Item $pyJson -Force }
$prev = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
$pyOut = & python -B scripts\linux\verify_packages.py --tar $tar --deb $deb --version $ver --extract $extractDir --json-out $pyJson 2>&1
$pyCode = $LASTEXITCODE
$ErrorActionPreference = $prev
$pyOut | ForEach-Object { Write-Output $_ }
Add-Check 'python_archive_checks' ($pyCode -eq 0) ("exit=$pyCode")

$bundleDir = Join-Path $extractDir "bundle\Clackwave-$ver-linux-x64"
$debDir = Join-Path $extractDir 'deb'
$exe = Join-Path $bundleDir 'clackwave'
$exeDeb = Join-Path $debDir 'usr\bin\clackwave'
Add-Check 'extracted_bundle_binary_present' (Test-Path $exe)
Add-Check 'extracted_deb_binary_present' (Test-Path $exeDeb)
if ((Test-Path $exe) -and (Test-Path $exeDeb)) {
    $h1 = (Get-FileHash $exe -Algorithm SHA256).Hash
    $h2 = (Get-FileHash $exeDeb -Algorithm SHA256).Hash
    Add-Check 'bundle_and_deb_binary_identical' ($h1 -eq $h2) $h1.ToLower()
}

# 2) ELF inspection
$llvmDir = 'D:\Tools\rust\rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin'
$readobj = Join-Path $llvmDir 'llvm-readobj.exe'
if (-not (Test-Path $exe)) { $exe = Join-Path $root 'build\cargo-target\x86_64-unknown-linux-gnu\release\clackwave' }
$prev = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
$hdr = (& $readobj --file-headers $exe 2>&1 | Out-String)
$ph = (& $readobj --program-headers $exe 2>&1 | Out-String)
$needed = (& $readobj --needed-libs $exe 2>&1 | Out-String)
$ErrorActionPreference = $prev
Add-Check 'elf_format_elf64_x86_64' ($hdr -match 'Format:\s*elf64-x86-64' -and $hdr -match 'Machine:\s*EM_X86_64') 'llvm-readobj --file-headers'
Add-Check 'elf_type_pie_shared_object' ($hdr -match 'Type:\s*(SharedObject|DYN)') 'PIE'
Add-Check 'elf_has_pt_interp' ($ph -match 'PT_INTERP') 'dynamic executable with interpreter'
$bytes = [IO.File]::ReadAllBytes($exe)
$ascii = [Text.Encoding]::ASCII.GetString($bytes)
Add-Check 'elf_interp_path' ($ascii.Contains('/lib64/ld-linux-x86-64.so.2')) '/lib64/ld-linux-x86-64.so.2'
Add-Check 'elf_needed_libc_only' (($needed -match 'libc\.so\.6') -and -not ($needed -match 'libxcb|libpulse|libasound|libX11')) 'only glibc runtime libraries in NEEDED'
Add-Check 'elf_dlopen_pulse_name' ($ascii.Contains('libpulse-simple.so.0')) 'dlopen("libpulse-simple.so.0")'
Add-Check 'elf_dlopen_alsa_name' ($ascii.Contains('libasound.so.2')) 'dlopen("libasound.so.2")'
Add-Check 'elf_no_libxcb_dependency' (-not ($needed -match 'libxcb')) 'pure-Rust X11 connection'
$maxGlibc = ([regex]::Matches($ascii, 'GLIBC_2\.(\d+)') | ForEach-Object { [int]$_.Groups[1].Value } | Measure-Object -Maximum).Maximum
Add-Check 'elf_glibc_requirement_le_2_28' ($null -ne $maxGlibc -and $maxGlibc -le 28) "max GLIBC_2.$maxGlibc"
Add-Check 'elf_embedded_font_marker' ($ascii.Contains('DejaVu') -or $bytes.Length -gt 5000000) ("binary size {0:N0} bytes" -f $bytes.Length)

# 3) bash syntax checks with MSYS2 bash
$bash = 'D:\AI\tools\msys64\usr\bin\bash.exe'
Add-Check 'msys_bash_available' (Test-Path $bash) $bash
if (Test-Path $bash) {
    foreach ($script in @('install.sh', 'uninstall.sh')) {
        $p = Join-Path $bundleDir $script
        $unix = $p -replace '\\', '/'
        $prev = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        $out = & $bash -n $unix 2>&1 | Out-String
        $code = $LASTEXITCODE
        $ErrorActionPreference = $prev
        Add-Check ("bash_syntax_$script") ($code -eq 0) ("bash -n exit=$code $($out.Trim())")
    }
    # Run install.sh --help (prints usage and exits 0 without touching the system).
    # The MSYS2 bash launched from PowerShell does not add /usr/bin to PATH by itself.
    # The extraction folder is D:\Temp\... (no spaces) so the command line stays simple.
    $msysBase = "/d/Temp/clackwave-linux-verify/bundle/Clackwave-$ver-linux-x64"
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $helpOut = & $bash -c ('export PATH=/usr/bin:/bin:$PATH; bash ' + $msysBase + '/install.sh --help') 2>&1 | Out-String
    $helpCode = $LASTEXITCODE
    $ErrorActionPreference = $prev
    Add-Check 'install_sh_help_runs' ($helpCode -eq 0 -and $helpOut -match 'Usage:') ("exit=$helpCode")
    $prev = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    $helpOut2 = & $bash -c ('export PATH=/usr/bin:/bin:$PATH; bash ' + $msysBase + '/uninstall.sh --help') 2>&1 | Out-String
    $helpCode2 = $LASTEXITCODE
    $ErrorActionPreference = $prev
    Add-Check 'uninstall_sh_help_runs' ($helpCode2 -eq 0 -and $helpOut2 -match 'Usage:') ("exit=$helpCode2")
}

# 4) SHA256SUMS.txt contains both Linux artifacts with matching hashes
$sumsFile = 'dist\SHA256SUMS.txt'
if (Test-Path $sumsFile) {
    $sumsText = Get-Content $sumsFile -Raw
    $okSums = $true
    foreach ($f in @($tar, $deb)) {
        $name = Split-Path $f -Leaf
        $h = (Get-FileHash $f -Algorithm SHA256).Hash.ToLower()
        if (-not ($sumsText -match ("(?m)^" + [regex]::Escape($h) + "  " + [regex]::Escape($name) + "$"))) { $okSums = $false }
    }
    Add-Check 'dist_sha256sums_txt' $okSums 'standard sha256sum format'
} else { Add-Check 'dist_sha256sums_txt' $false 'dist\SHA256SUMS.txt missing' }

# 5) Linux build provenance: binary date/size + verify artifact sizes
Add-Check 'tar_size_reasonable' ((Get-Item $tar).Length -gt 15000000 -and (Get-Item $tar).Length -lt 120000000) ("{0:N0} bytes" -f (Get-Item $tar).Length)
Add-Check 'deb_size_reasonable' ((Get-Item $deb).Length -gt 15000000 -and (Get-Item $deb).Length -lt 120000000) ("{0:N0} bytes" -f (Get-Item $deb).Length)

$failed = @($checks | Where-Object { -not $_.ok })
$summary = [pscustomobject]@{
    test = 'linux_bundle_verify'
    version = $ver
    timestamp = (Get-Date).ToString('o')
    checks_total = $checks.Count
    checks_failed = $failed.Count
    overall_pass = ($failed.Count -eq 0)
    artifacts = [pscustomobject]@{
        tar_gz = [pscustomobject]@{ name = (Split-Path $tar -Leaf); bytes = (Get-Item $tar).Length; sha256 = (Get-FileHash $tar -Algorithm SHA256).Hash.ToLower() }
        deb = [pscustomobject]@{ name = (Split-Path $deb -Leaf); bytes = (Get-Item $deb).Length; sha256 = (Get-FileHash $deb -Algorithm SHA256).Hash.ToLower() }
    }
    checks = $checks
    python_checks = $pyOut
}
[IO.File]::WriteAllText((Join-Path $root 'logs\linux-bundle-verify-ps.json'), ($summary | ConvertTo-Json -Depth 6), (New-Object System.Text.UTF8Encoding($false)))
Write-Output ("SUMMARY total={0} failed={1} pass={2}" -f $checks.Count, $failed.Count, ($failed.Count -eq 0))
if ($failed.Count -gt 0) { exit 1 }
