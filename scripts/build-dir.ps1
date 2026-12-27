<#
.SYNOPSIS
Cargo's build folder: CARGO_TARGET_DIR when it is set, <root>\target when not.

.DESCRIPTION
Every script that runs or copies a built program asks here, so none of them tests an old one left in target\ while
Cargo builds somewhere else (on the reference PC the folder is on another drive: PLAN.md §9).

.EXAMPLE
$exe = Join-Path (& scripts\build-dir.ps1) "release\MediaForm.exe"
#>
$root = Split-Path $PSScriptRoot -Parent
if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR, $root) } else { Join-Path $root "target" }
