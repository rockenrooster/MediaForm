<#
.SYNOPSIS
Format, lint, tests and the privacy scan. Run before every commit (PLAN §0 rule 7).
#>
[CmdletBinding()]
param(
    [switch]$NoPrivacy
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    $env:CARGO_INCREMENTAL = "0"
    cargo fmt --all -- --check
    if ($LASTEXITCODE -ne 0) { throw "cargo fmt --check failed (run cargo fmt --all)" }
    cargo clippy --workspace --all-targets -- -D warnings
    if ($LASTEXITCODE -ne 0) { throw "cargo clippy failed" }
    cargo test --workspace
    if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }
    if (-not (Test-Path (Join-Path $root "engine\bin\libmpv-2.dll"))) {
        Write-Warning "Engine-backed tests were SKIPPED: engine\bin\libmpv-2.dll is missing. Run scripts\fetch-engine.ps1."
    }
    if (-not $NoPrivacy) { & (Join-Path $PSScriptRoot "privacy-scan.ps1") }
    Write-Host "check: all passed" -ForegroundColor Green
}
finally {
    Pop-Location
}
