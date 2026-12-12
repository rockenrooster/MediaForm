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
# formats\: one 600x400 picture (grey, a red block in the top-left 150x100) in every format the photo view registers
# that this PC can write, and the same picture stored turned for each EXIF orientation 1-8 (G9.3: the red block must
# show top-left). Not made here: progressive JPEG (ffmpeg's encoder writes baseline only), camera RAW, HEIF without
# Windows' encoder; listed in plans/05-photos.md §5.
$formats = Join-Path $out "formats"
if ($Force -and (Test-Path $formats)) { Remove-Item -Recurse -Force $formats }
if (-not (Test-Path (Join-Path $formats "orient-8.jpg"))) {
    New-Item -ItemType Directory -Force $formats | Out-Null
    $base = "color=c=0x808080:s=600x400,drawbox=x=0:y=0:w=150:h=100:color=0xFF0000:t=fill"
    function Make([string]$name, [string[]]$extra, [string]$vf = "") {
        $ffArgs = @("-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", $base)
        if ($vf) { $ffArgs += @("-vf", $vf) }
        $ffArgs += @("-frames:v", "1") + $extra + @((Join-Path $formats $name))
        & ffmpeg @ffArgs
        if ($LASTEXITCODE -ne 0) { Write-Warning "ffmpeg could not make $name" }
    }
    Make "baseline.jpg" @("-q:v", "2")
    Make "rgb.png" @("-pix_fmt", "rgb24")
    Make "rgb48.png" @("-pix_fmt", "rgb48be")
    Make "picture.bmp" @("-pix_fmt", "bgr24")
    Make "picture.tif" @("-pix_fmt", "rgb24")
    Make "lossy.webp" @("-c:v", "libwebp", "-quality", "90")
    Make "lossless.webp" @("-c:v", "libwebp", "-lossless", "1")
    Make "picture.avif" @("-c:v", "libaom-av1", "-still-picture", "1", "-crf", "20", "-pix_fmt", "yuv444p")
    # An icon is at most 256 pixels: the same layout at 256x171.
    Make "picture.ico" @() "scale=256:171:flags=neighbor"
    $mfcheck = Join-Path $root "target\release\mfcheck.exe"
    foreach ($o in @("picture.heic", "picture.jxr")) {
        & $mfcheck photo-convert (Join-Path $formats "rgb.png") (Join-Path $formats $o)
    }
    # Orientations: the picture stored as the inverse of what each EXIF value does, so that every one shows the same.
    $turn = @{ 1 = ""; 2 = "hflip"; 3 = "hflip,vflip"; 4 = "vflip"; 5 = "transpose=0"; 6 = "transpose=2"; 7 = "transpose=3"; 8 = "transpose=1" }
    foreach ($o in 1..8) {
        $plain = Join-Path $formats "_plain-$o.jpg"
        $vf = $turn[$o]
        $ffArgs = @("-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", $base)
        if ($vf) { $ffArgs += @("-vf", $vf) }
        & ffmpeg @ffArgs -frames:v 1 -q:v 2 $plain
        # EXIF: APP1 "Exif", a little-endian TIFF header and one IFD entry, Orientation (0x0112, SHORT) = $o.
        $app1 = [byte[]](0xFF, 0xE1, 0x00, 0x22, 0x45, 0x78, 0x69, 0x66, 0x00, 0x00, 0x49, 0x49, 0x2A, 0x00, 0x08, 0x00,
            0x00, 0x00, 0x01, 0x00, 0x12, 0x01, 0x03, 0x00, 0x01, 0x00, 0x00, 0x00, [byte]$o, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00)
        $jpeg = [IO.File]::ReadAllBytes($plain)
        $bytes = New-Object byte[] ($jpeg.Length + $app1.Length)
        [Array]::Copy($jpeg, 0, $bytes, 0, 2)
        [Array]::Copy($app1, 0, $bytes, 2, $app1.Length)
        [Array]::Copy($jpeg, 2, $bytes, 2 + $app1.Length, $jpeg.Length - 2)
        [IO.File]::WriteAllBytes((Join-Path $formats "orient-$o.jpg"), $bytes)
        Remove-Item $plain
    }
    # Not pictures at all: text under a photo's name, and a JPEG cut short.
    [IO.File]::WriteAllText((Join-Path $formats "not-a-photo.jpg"), "This is not a picture.")
    $whole = [IO.File]::ReadAllBytes((Join-Path $formats "baseline.jpg"))
    [IO.File]::WriteAllBytes((Join-Path $formats "cut-short.jpg"), $whole[0..([int]($whole.Length / 3))])
}
Get-ChildItem $out -Directory | ForEach-Object { "{0}: {1} files" -f $_.Name, (Get-ChildItem $_.FullName -File).Count }
