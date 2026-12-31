# Non-interactive isolated Cargo wrapper for VERIDEX
# Usage: .\scripts\cargo-env.ps1 <cargo args...>

$RepoRoot = Split-Path -Parent $PSScriptRoot
$EnvRoot = Join-Path $RepoRoot ".rust-env"

$env:CARGO_HOME = Join-Path $EnvRoot "cargo"
$env:CARGO_TARGET_DIR = Join-Path $EnvRoot "target"
$env:VERIDEX_DATA_DIR = Join-Path $EnvRoot "data"

New-Item -ItemType Directory -Force -Path $env:CARGO_HOME | Out-Null
New-Item -ItemType Directory -Force -Path $env:CARGO_TARGET_DIR | Out-Null
New-Item -ItemType Directory -Force -Path $env:VERIDEX_DATA_DIR | Out-Null

& cargo @args
exit $LASTEXITCODE
