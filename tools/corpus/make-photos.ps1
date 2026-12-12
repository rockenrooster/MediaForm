<#
.SYNOPSIS
Makes the photo view's browsing folders (plans/05-photos.md §5) in tools\corpus\out\photos\ (git-ignored) with the
ffmpeg on PATH and, for HEIC, WIC's own HEIF encoder through `mfcheck photo-spike`.

.DESCRIPTION
- browse-jpeg\: 120 photo-like 24-MP JPEGs (6000x4000, 4:2:0, about 11 MB each, like a camera's).
- browse-heic\: 24 12-MP HEICs made from the first JPEGs (only where Windows can encode HEIF).
Existing folders are kept unless -Force.
#>
[CmdletBinding()]
param([switch]$Force)
$ErrorActionPreference = "Stop"
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$out = Join-Path $PSScriptRoot "out\photos"
$jpeg = Join-Path $out "browse-jpeg"
if ($Force -and (Test-Path $jpeg)) { Remove-Item -Recurse -Force $jpeg }
if (-not (Test-Path (Join-Path $jpeg "IMG_0120.jpg"))) {
    New-Item -ItemType Directory -Force $jpeg | Out-Null
    # Smooth gradients with grain the size of a few pixels: about the entropy of a real photo.
    $src = "gradients=s=1500x1000:speed=0.02:rate=1:n=6:seed=7,noise=alls=30:allf=t,scale=6000:4000:flags=bicubic,noise=alls=1:allf=t,format=yuvj420p"
    & ffmpeg -hide_banner -loglevel error -y -f lavfi -i $src -frames:v 120 -q:v 4 (Join-Path $jpeg "IMG_%04d.jpg")
    if ($LASTEXITCODE -ne 0) { throw "ffmpeg failed" }
}
$heic = Join-Path $out "browse-heic"
if ($Force -and (Test-Path $heic)) { Remove-Item -Recurse -Force $heic }
if (-not (Test-Path (Join-Path $heic "IMG_0024.heic"))) {
    # photo-spike --heic-browse writes <folder>\browse-heic from <folder>\browse; point it at a staging folder.
    $stage = Join-Path $out "_heic-stage"
    New-Item -ItemType Directory -Force (Join-Path $stage "browse") | Out-Null
    Get-ChildItem $jpeg -Filter *.jpg | Sort-Object Name | Select-Object -First 24 | Copy-Item -Destination (Join-Path $stage "browse")
    & (Join-Path $root "target\release\mfcheck.exe") photo-spike $stage --heic-browse --no-measure | Out-Host
    if (Test-Path (Join-Path $stage "browse-heic")) {
        if (Test-Path $heic) { Remove-Item -Recurse -Force $heic }
        Move-Item (Join-Path $stage "browse-heic") $heic
    }
    Remove-Item -Recurse -Force $stage
}
Get-ChildItem $out -Directory | ForEach-Object { "{0}: {1} files" -f $_.Name, (Get-ChildItem $_.FullName -File).Count }
