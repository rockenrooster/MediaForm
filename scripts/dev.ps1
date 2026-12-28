<#
.SYNOPSIS
Builds MediaForm and runs a development instance (plans/03-platform-release.md §5).

.DESCRIPTION
The instance is called "dev" unless -Name says otherwise: it keeps its own folders (%APPDATA%\MediaForm.dev,
%LOCALAPPDATA%\MediaForm.dev) and its own single-instance slot, has the test hooks, and never checks for
updates, so it cannot disturb an installed copy. It opens on screen and plays sound, for a person to use; the
automated runs use off-screen, silent instances instead (DEC-018, DEC-023).

.EXAMPLE
scripts\dev.ps1 D:\Videos\clip.mkv
scripts\dev.ps1 -Release -Name demo
#>
[CmdletBinding()]
param(
    [switch]$Release,
    [ValidatePattern('^[A-Za-z0-9_-]{1,32}$')][string]$Name = "dev",
    [Parameter(ValueFromRemainingArguments)][string[]]$Files = @()
)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    $profileArgs = if ($Release) { @("--release") } else { @() }
    & cargo build @profileArgs -p mf-app -p mf-jxl
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    $engine = Join-Path $root "engine\bin"
    if (-not (Test-Path (Join-Path $engine "libmpv-2.dll"))) { throw "The engine is missing: run scripts\fetch-engine.ps1 first." }
    $exe = Join-Path (& (Join-Path $PSScriptRoot "build-dir.ps1")) ("{0}\MediaForm.exe" -f $(if ($Release) { "release" } else { "debug" }))
    $env:MEDIAFORM_DEV = $Name
    $env:MEDIAFORM_ENGINE_DIR = $engine
    $paths = @($Files | ForEach-Object { (Resolve-Path -LiteralPath $_).Path })
    if ($paths.Count -gt 0) {
        Start-Process -FilePath $exe -ArgumentList ($paths | ForEach-Object { '"' + $_ + '"' })
    } else {
        Start-Process -FilePath $exe
    }
}
finally {
    Remove-Item Env:MEDIAFORM_DEV -ErrorAction SilentlyContinue
    Pop-Location
}
