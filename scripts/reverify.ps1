<#
.SYNOPSIS
The re-verification of plans/04-quality.md §2: a milestone's gates once more, from a clean clone.

.DESCRIPTION
Clones this repository (its committed state only) into a temporary folder, gives the clone the engine archive from
engine\cache (fetch-engine.ps1 then reproduces engine\bin from the lock without downloading), the generated test
files from tools\corpus\out (the corpus run checks every file against corpus.lock.json) and the players the budgets
compare against from tools\floor, runs
`scripts\gate.ps1 <Milestone> -Rerun` there, and copies the scoreboard entry back with its SUMMARY.md line. The clone
is deleted afterwards. Run with nothing else measuring on the PC.

.EXAMPLE
scripts\reverify.ps1 M1
#>
[CmdletBinding()]
param([Parameter(Mandatory)][ValidateSet("M1", "M2", "M3", "M4", "M5", "M6")][string]$Milestone)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
# A temporary folder on the repository's own drive (under target\, which git ignores): the clean checkout is the one
# thing a re-verification changes. From C:\...\Temp the portable VLC first-run gauge started about 30 % faster than from
# the repository's drive while MediaForm barely moved, which alone tipped B2's "half of VLC" (DEC-046). M6 builds the engine
# from the clone's own engine\build\ (WSL reads it under /mnt/<drive>); the sources come from WSL's hash-checked cache.
$clone = Join-Path $root "target\reverify"
# With CARGO_TARGET_DIR set the clone would build into this checkout's own folder: it gets one beside it.
$ownBuild = if ($env:CARGO_TARGET_DIR) { (& (Join-Path $PSScriptRoot "build-dir.ps1")).TrimEnd('\', '/') + "-reverify" }
$savedBuild = $env:CARGO_TARGET_DIR
# Scoreboard entries not yet committed are outputs, not code; anything else must be committed first.
if (& git -C $root status --porcelain --untracked-files=no -- . ":!scoreboard") { throw "Commit first: the clone takes only what is committed." }
Remove-Item $clone -Recurse -Force -ErrorAction SilentlyContinue
& git clone --quiet $root $clone
if ($LASTEXITCODE -ne 0) { throw "git clone failed" }
try {
    if ($ownBuild) { $env:CARGO_TARGET_DIR = $ownBuild }
    New-Item -ItemType Directory -Force (Join-Path $clone "engine\cache") | Out-Null
    Copy-Item (Join-Path $root "engine\cache\*") (Join-Path $clone "engine\cache")
    Copy-Item (Join-Path $root "tools\corpus\out") (Join-Path $clone "tools\corpus\out") -Recurse
    # The players the budgets compare against (the mpv floor and portable VLC, never committed: baselines.ps1).
    if (Test-Path (Join-Path $root "tools\floor")) {
        Copy-Item (Join-Path $root "tools\floor") (Join-Path $clone "tools\floor") -Recurse
    }
    Push-Location $clone
    try {
        & pwsh -NoProfile -File scripts\fetch-engine.ps1
        if ($LASTEXITCODE -ne 0) { throw "fetch-engine.ps1 failed in the clone" }
        & pwsh -NoProfile -File scripts\gate.ps1 $Milestone -Rerun
        $code = $LASTEXITCODE
    } finally { Pop-Location }
    $entry = Get-ChildItem (Join-Path $clone "scoreboard") -Directory | Where-Object { $_.Name -like "*-$Milestone-*" } | Sort-Object LastWriteTime | Select-Object -Last 1
    if (-not $entry) { throw "The clone made no scoreboard entry." }
    $dest = Join-Path $root "scoreboard\$($entry.Name)-rerun"
    # Never replace an earlier re-run: a failed one stays in the record (PLAN.md §0, rule 2).
    if (Test-Path $dest) { throw "scoreboard\$($entry.Name)-rerun exists already; commit something first so this run has its own entry." }
    Copy-Item $entry.FullName $dest -Recurse
    $line = (Get-Content (Join-Path $clone "scoreboard\SUMMARY.md") | Select-Object -Index 2).Replace("[$($entry.Name)]($($entry.Name)/", "[$($entry.Name)-rerun]($($entry.Name)-rerun/")
    $summary = Join-Path $root "scoreboard\SUMMARY.md"
    $lines = @(Get-Content $summary)
    Set-Content $summary -Value (@($lines[0], $lines[1], $line) + $lines[2..($lines.Count - 1)]) -Encoding utf8NoBOM
    Write-Host "re-verification of $Milestone`: exit $code -> scoreboard\$($entry.Name)-rerun"
    exit $code
}
finally {
    $env:CARGO_TARGET_DIR = $savedBuild
    Remove-Item $clone -Recurse -Force -ErrorAction SilentlyContinue
    if ($ownBuild) { Remove-Item $ownBuild -Recurse -Force -ErrorAction SilentlyContinue }
}
