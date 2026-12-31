# VERIDEX Isolated Rust Virtual Environment Activator
# Usage: . .\scripts\activate-rust-env.ps1

$RepoRoot = Split-Path -Parent $PSScriptRoot
$EnvRoot = Join-Path $RepoRoot ".rust-env"

$env:CARGO_HOME = Join-Path $EnvRoot "cargo"
$env:CARGO_TARGET_DIR = Join-Path $EnvRoot "target"
$env:VERIDEX_DATA_DIR = Join-Path $EnvRoot "data"

New-Item -ItemType Directory -Force -Path $env:CARGO_HOME | Out-Null
New-Item -ItemType Directory -Force -Path $env:CARGO_TARGET_DIR | Out-Null
New-Item -ItemType Directory -Force -Path $env:VERIDEX_DATA_DIR | Out-Null

$global:VeridexOriginalPrompt = $function:prompt
function global:prompt {
    Write-Host -NoNewline -ForegroundColor Cyan "(veridex-rust) "
    if ($global:VeridexOriginalPrompt) {
        & $global:VeridexOriginalPrompt
    } else {
        "PS $($executionContext.SessionState.Path.CurrentLocation)> "
    }
}

Write-Host "VERIDEX isolated Rust environment activated." -ForegroundColor Green
Write-Host "  CARGO_HOME       = $env:CARGO_HOME"
Write-Host "  CARGO_TARGET_DIR = $env:CARGO_TARGET_DIR"
Write-Host "  VERIDEX_DATA_DIR = $env:VERIDEX_DATA_DIR"
& rustc --version
& cargo --version
