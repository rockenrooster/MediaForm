<#
.SYNOPSIS
Makes the shader cache that ships with MediaForm (assets\shader-cache, DEC-035, budget B3).

.DESCRIPTION
Plays a dozen corpus clips that cover the common picture formats (8- and 10-bit 4:2:0, 4:2:2, 4:4:4, HDR10, cover
art; GPU and software decoding) in an off-screen, silent development instance, each for a few seconds, and keeps the
shader cache the renderer wrote. The program copies it into an empty cache folder before its first picture, so a
fresh install starts as fast as a warm one. Run on the reference PC after an engine change (the cache belongs to the
engine's renderer version); needs the corpus (tools\corpus\make-corpus.ps1) and the release build.

-Merge keeps the entries already in assets\shader-cache and adds the new ones: the renderer's shaders also depend on
the display the picture goes to (its bit depth sets the dithering, for one), so the shipped cache is the union of the
setups it was made on (DEC-045). Without -Merge (after an engine change) it is replaced.
#>
[CmdletBinding()]
param([switch]$Merge)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$exe = Join-Path (& (Join-Path $PSScriptRoot "build-dir.ps1")) "release\MediaForm.exe"
if (-not (Test-Path $exe)) { throw "Build first: cargo build --release -p mf-app" }
$out = Join-Path $root "tools\corpus\out"
$cache = Join-Path $env:LOCALAPPDATA "MediaForm.seed\shader_cache"
$dest = Join-Path $root "assets\shader-cache"
$clips = @(
    "perf\startup-magenta-1080p30-h264.mp4", "perf\perf-1080p30-h264.mp4", "video\h264.mp4", "video\h264-10bit.mkv",
    "video\h264-444.mkv", "video\hevc.mp4", "video\hevc-10bit.mkv", "video\hevc-hdr10.mkv", "video\av1.mkv",
    "video\av1-10bit.mkv", "video\vp9.webm", "video\vp9-10bit.webm", "video\mpeg2.mpg", "video\mjpeg.avi",
    "video\prores.mov", "tracks\cover.mp3", "ui\white.mp4"
)
Remove-Item (Join-Path $env:LOCALAPPDATA "MediaForm.seed"), (Join-Path $env:APPDATA "MediaForm.seed") -Recurse -Force -ErrorAction SilentlyContinue
foreach ($c in $clips) {
    $file = Join-Path $out $c
    if (-not (Test-Path $file)) { throw "$c is missing: run tools\corpus\make-corpus.ps1" }
    $psi = New-Object System.Diagnostics.ProcessStartInfo $exe
    $psi.ArgumentList.Add($file)
    $psi.UseShellExecute = $false
    $psi.Environment["MEDIAFORM_DEV"] = "seed"
    $psi.Environment["MEDIAFORM_DEV_OFFSCREEN"] = "1"
    $psi.Environment["MEDIAFORM_ENGINE_DIR"] = Join-Path $root "engine\bin"
    $p = [System.Diagnostics.Process]::Start($psi)
    Start-Sleep -Seconds 3
    $p.CloseMainWindow() | Out-Null
    if (-not $p.WaitForExit(5000)) { $p.Kill() }
    "{0,-40} {1} entries" -f $c, @(Get-ChildItem $cache -File -ErrorAction SilentlyContinue).Count
}
$before = @(Get-ChildItem $dest -File -ErrorAction SilentlyContinue).Count
if (-not $Merge) { Remove-Item $dest -Recurse -Force -ErrorAction SilentlyContinue }
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item (Join-Path $cache "*") $dest -Force
if ($Merge) { "merged: {0} entries before, {1} after" -f $before, @(Get-ChildItem $dest -File).Count }
$f = Get-ChildItem $dest -File
"assets\shader-cache: {0} entries, {1:N0} KB" -f $f.Count, (($f | Measure-Object Length -Sum).Sum / 1KB)
Remove-Item (Join-Path $env:LOCALAPPDATA "MediaForm.seed"), (Join-Path $env:APPDATA "MediaForm.seed") -Recurse -Force -ErrorAction SilentlyContinue
