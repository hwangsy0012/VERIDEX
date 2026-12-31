# Builds VERIDEX v1.0.0 release binary and packages dist/VERIDEX-v1.0.0-windows-x64/
$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$Version = "1.0.0"
$PackageName = "VERIDEX-v$Version-windows-x64"
$DistDir = Join-Path $RepoRoot "dist\$PackageName"
$ExeSource = Join-Path $RepoRoot ".rust-env\target\release\veridex.exe"

Write-Host "[1/3] Building release binary (veridex-pc)..."
& (Join-Path $PSScriptRoot "cargo-env.ps1") build --release -p veridex-pc
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

if (!(Test-Path $ExeSource)) {
    throw "Release binary not found at $ExeSource"
}

Write-Host "[2/3] Packaging $DistDir..."
if (Test-Path $DistDir) {
    Remove-Item -Recurse -Force $DistDir
}
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

Copy-Item $ExeSource (Join-Path $DistDir "veridex.exe")
foreach ($doc in @("README.md", "USER_GUIDE.md", "CHANGELOG.md")) {
    $src = Join-Path $RepoRoot $doc
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $DistDir $doc)
    }
}

Write-Host "[3/3] Generating SHA256SUMS.txt..."
$checksums = Get-ChildItem -File $DistDir | Sort-Object Name | ForEach-Object {
    $hash = (Get-FileHash -Algorithm SHA256 -Path $_.FullName).Hash.ToLowerInvariant()
    "$hash  $($_.Name)"
}
Set-Content -Path (Join-Path $DistDir "SHA256SUMS.txt") -Value $checksums -Encoding UTF8

$sizeMb = [math]::Round((Get-Item (Join-Path $DistDir "veridex.exe")).Length / 1MB, 2)
Write-Host "Release package ready: $DistDir (veridex.exe: ${sizeMb} MB)"
