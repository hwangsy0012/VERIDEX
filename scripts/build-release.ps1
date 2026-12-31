# Builds VERIDEX release binaries and packages both:
#   1) VERIDEX-v<version>-windows-x64-setup.exe    (Pure-Rust GUI installer + uninstaller)
#   2) VERIDEX-v<version>-windows-x64-portable.zip (Zero-install portable edition with portable.flag)
# Final distributables are placed in dist/ and copied into releases/v<version>/ for GitHub publishing.
$ErrorActionPreference = "Stop"

Add-Type -AssemblyName System.IO.Compression.FileSystem

$RepoRoot = Split-Path -Parent $PSScriptRoot
$CargoToml = Get-Content -Raw (Join-Path $RepoRoot "Cargo.toml")
if ($CargoToml -match '(?m)^version\s*=\s*"([^"]+)"') {
    $Version = $Matches[1]
} else {
    throw "Could not parse workspace version from Cargo.toml"
}

$BaseName = "VERIDEX-v$Version-windows-x64"
$DistRoot = Join-Path $RepoRoot "dist"
$PortableDir = Join-Path $DistRoot "$BaseName-portable"
$PortableZip = Join-Path $DistRoot "$BaseName-portable.zip"
$PayloadDir = Join-Path $DistRoot "$BaseName-payload"
$PayloadZip = Join-Path $DistRoot "$BaseName-payload.zip"
$SetupExe = Join-Path $DistRoot "$BaseName-setup.exe"
$ReleaseDir = Join-Path $RepoRoot "releases\v$Version"

$AppExeSrc = Join-Path $RepoRoot ".rust-env\target\release\veridex.exe"
$StubExeSrc = Join-Path $RepoRoot ".rust-env\target\release\veridex-setup.exe"

Write-Host "[1/5] Building release binaries (veridex-pc, veridex-setup) for v$Version..."
& (Join-Path $PSScriptRoot "cargo-env.ps1") build --release -p veridex-pc -p veridex-setup
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

foreach ($bin in @($AppExeSrc, $StubExeSrc)) {
    if (!(Test-Path $bin)) {
        throw "Expected release binary not found: $bin"
    }
}

Write-Host "[2/5] Packaging Portable Edition ($BaseName-portable.zip)..."
if (Test-Path $PortableDir) { Remove-Item -Recurse -Force $PortableDir }
if (Test-Path $PortableZip) { Remove-Item -Force $PortableZip }
New-Item -ItemType Directory -Force -Path $PortableDir | Out-Null

Copy-Item $AppExeSrc (Join-Path $PortableDir "veridex.exe")
Set-Content -Path (Join-Path $PortableDir "portable.flag") -Encoding UTF8 -Value @(
    "VERIDEX Portable Mode Marker"
    "이 파일이 veridex.exe와 같은 폴더에 있으면 모든 DB 및 이미지는 .\data\ 폴더에 저장됩니다."
)
foreach ($doc in @("README.md", "USER_GUIDE.md", "CHANGELOG.md")) {
    $src = Join-Path $RepoRoot $doc
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $PortableDir $doc)
    }
}
$portableSums = Get-ChildItem -File $PortableDir | Sort-Object Name | ForEach-Object {
    $hash = (Get-FileHash -Algorithm SHA256 -Path $_.FullName).Hash.ToLowerInvariant()
    "$hash  $($_.Name)"
}
Set-Content -Path (Join-Path $PortableDir "SHA256SUMS.txt") -Value $portableSums -Encoding UTF8

[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $PortableDir,
    $PortableZip,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $true
)

Write-Host "[3/5] Building Setup payload zip..."
if (Test-Path $PayloadDir) { Remove-Item -Recurse -Force $PayloadDir }
if (Test-Path $PayloadZip) { Remove-Item -Force $PayloadZip }
New-Item -ItemType Directory -Force -Path $PayloadDir | Out-Null

Copy-Item $AppExeSrc (Join-Path $PayloadDir "veridex.exe")
foreach ($doc in @("README.md", "USER_GUIDE.md", "CHANGELOG.md")) {
    $src = Join-Path $RepoRoot $doc
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $PayloadDir $doc)
    }
}
$payloadSums = Get-ChildItem -File $PayloadDir | Sort-Object Name | ForEach-Object {
    $hash = (Get-FileHash -Algorithm SHA256 -Path $_.FullName).Hash.ToLowerInvariant()
    "$hash  $($_.Name)"
}
Set-Content -Path (Join-Path $PayloadDir "SHA256SUMS.txt") -Value $payloadSums -Encoding UTF8

[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $PayloadDir,
    $PayloadZip,
    [System.IO.Compression.CompressionLevel]::Optimal,
    $false
)

Write-Host "[4/5] Assembling standalone Setup installer ($BaseName-setup.exe)..."
if (Test-Path $SetupExe) { Remove-Item -Force $SetupExe }

$outStream = [System.IO.File]::Open($SetupExe, [System.IO.FileMode]::Create)
try {
    $stubBytes = [System.IO.File]::ReadAllBytes($StubExeSrc)
    $zipBytes = [System.IO.File]::ReadAllBytes($PayloadZip)
    $lenBytes = [System.BitConverter]::GetBytes([uint64]$zipBytes.LongLength)
    $magicBytes = [System.Text.Encoding]::ASCII.GetBytes("VDXSETUP")

    $outStream.Write($stubBytes, 0, $stubBytes.Length)
    $outStream.Write($zipBytes, 0, $zipBytes.Length)
    $outStream.Write($lenBytes, 0, $lenBytes.Length)
    $outStream.Write($magicBytes, 0, $magicBytes.Length)
} finally {
    $outStream.Dispose()
}

Write-Host "[5/5] Copying final distributables to releases\v$Version\ and computing SHA-256..."
if (Test-Path $ReleaseDir) { Remove-Item -Recurse -Force $ReleaseDir }
New-Item -ItemType Directory -Force -Path $ReleaseDir | Out-Null

$FinalSetup = Join-Path $ReleaseDir "$BaseName-setup.exe"
$FinalPortable = Join-Path $ReleaseDir "$BaseName-portable.zip"
$FinalSums = Join-Path $ReleaseDir "$BaseName-SHA256SUMS.txt"

Copy-Item $SetupExe $FinalSetup
Copy-Item $PortableZip $FinalPortable

$releaseChecksums = @($FinalSetup, $FinalPortable) | ForEach-Object {
    $item = Get-Item $_
    $hash = (Get-FileHash -Algorithm SHA256 -Path $item.FullName).Hash.ToLowerInvariant()
    "$hash  $($item.Name)"
}
Set-Content -Path $FinalSums -Value $releaseChecksums -Encoding UTF8

# Clean intermediate payload artifacts inside dist/
Remove-Item -Recurse -Force $PayloadDir, $PayloadZip

foreach ($artifact in @($FinalSetup, $FinalPortable)) {
    $sizeMb = [math]::Round((Get-Item $artifact).Length / 1MB, 2)
    Write-Host "  -> $(Split-Path -Leaf $artifact) : ${sizeMb} MB"
    if ($sizeMb -gt 50) {
        throw "Artifact exceeds 50 MB limit: $artifact (${sizeMb} MB)"
    }
}
Write-Host "All release packages ready in $ReleaseDir"
