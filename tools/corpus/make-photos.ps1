<#
.SYNOPSIS
Makes the photo view's browsing folders (plans/05-photos.md §5) in tools\corpus\out\photos\ (git-ignored) with the
ffmpeg on PATH and, for HEIC, WIC's own HEIF encoder through `mfcheck photo-spike`.

.DESCRIPTION
- browse-jpeg\: 120 photo-like 24-MP JPEGs (6000x4000, 4:2:0, about 11 MB each, like a camera's).
- browse-heic\: 24 12-MP HEICs made from the first JPEGs (only where Windows can encode HEIF).
- formats\: one small picture in every format Windows decodes; more\: in the formats MediaForm decodes (DEC-070).
Existing folders are kept unless -Force.
#>
[CmdletBinding()]
param([switch]$Force)
$ErrorActionPreference = "Stop"
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$out = Join-Path $PSScriptRoot "out\photos"
$mfcheck = Join-Path (& (Join-Path $root "scripts\build-dir.ps1")) "release\mfcheck.exe"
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
    & $mfcheck photo-spike $stage --heic-browse --no-measure | Out-Host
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
# more\: the same picture in the formats MediaForm decodes itself (DEC-070, case 118): JPEG XL and the engine's. ffmpeg
# writes most of them; Photoshop's, a DXT1 texture and a cursor are written here byte by byte.
$more = Join-Path $out "more"
if ($Force -and (Test-Path $more)) { Remove-Item -Recurse -Force $more }
if (-not (Test-Path (Join-Path $more "done"))) {
    New-Item -ItemType Directory -Force $more | Out-Null
    $base = "color=c=0x808080:s=600x400,drawbox=x=0:y=0:w=150:h=100:color=0xFF0000:t=fill"
    $half = "format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(gt(X,299),0,255)'"
    function MakeMore([string]$name, [string[]]$extra, [string]$vf = "", [string]$from = $base) {
        $ffArgs = @("-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i", $from)
        if ($vf) { $ffArgs += @("-vf", $vf) }
        & ffmpeg @ffArgs -frames:v 1 @extra (Join-Path $more $name)
        if ($LASTEXITCODE -ne 0) { throw "ffmpeg could not make $name" }
    }
    $jxl = @("-c:v", "libjxl")
    MakeMore "lossy.jxl" ($jxl + @("-pix_fmt", "rgb24"))
    MakeMore "lossless.jxl" ($jxl + @("-distance", "0", "-pix_fmt", "rgb24"))
    MakeMore "deep.jxl" ($jxl + @("-pix_fmt", "rgb48le"))
    MakeMore "grey.jxl" ($jxl + @("-pix_fmt", "gray"))
    MakeMore "see-through.jxl" ($jxl + @("-distance", "0", "-pix_fmt", "rgba")) $half
    # Display P3 green, which is 107, 194, 26 in sRGB.
    MakeMore "display-p3.jxl" ($jxl + @("-pix_fmt", "rgb24")) "setparams=color_primaries=smpte432:color_trc=iec61966-2-1:colorspace=gbr" "color=c=0x80C040:s=600x400,format=rgb24"
    MakeMore "picture.tga" @("-pix_fmt", "bgr24")
    MakeMore "see-through.tga" @("-pix_fmt", "bgra") $half
    foreach ($e in "qoi", "ppm", "pam", "pcx", "sgi") { MakeMore "picture.$e" @("-pix_fmt", "rgb24") }
    MakeMore "picture.pgm" @("-pix_fmt", "gray")
    Copy-Item (Join-Path $more "picture.ppm") (Join-Path $more "picture.pnm")
    MakeMore "picture.pbm" @("-pix_fmt", "monob") "" "color=c=black:s=600x400,drawbox=x=0:y=0:w=150:h=100:color=white:t=fill"
    foreach ($e in "jp2", "j2k") { MakeMore "picture.$e" @("-c:v", "libopenjpeg", "-pix_fmt", "rgb24") }
    # These hold light: half of white's is 188 on a screen.
    foreach ($e in "exr", "hdr", "pfm") { MakeMore "light.$e" @("-pix_fmt", "gbrpf32le") }

    $w = 600; $h = 400
    # Photoshop: the header, three empty sections, then the flattened picture as raw planes.
    $psd = [IO.MemoryStream]::new(); $bw = [IO.BinaryWriter]::new($psd)
    $bw.Write([byte[]](0x38, 0x42, 0x50, 0x53, 0, 1, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 1, 0x90, 0, 0, 2, 0x58, 0, 8, 0, 3))
    $bw.Write([byte[]]::new(14))
    foreach ($plane in 255, 0, 0) {
        $line = [byte[]]::new($w); $top = [byte[]]::new($w)
        [Array]::Fill($line, [byte]128); [Array]::Fill($top, [byte]128); [Array]::Fill($top, [byte]$plane, 0, 150)
        for ($y = 0; $y -lt $h; $y++) { $bw.Write([byte[]]($y -lt 100 ? $top : $line)) }
    }
    $bw.Flush()
    [IO.File]::WriteAllBytes((Join-Path $more "picture.psd"), $psd.ToArray())
    # A DirectDraw texture, DXT1: one colour in each block of 4 x 4 (red is 148 pixels wide here).
    $dds = [IO.MemoryStream]::new(); $bw = [IO.BinaryWriter]::new($dds)
    $bw.Write([Text.Encoding]::ASCII.GetBytes("DDS "))
    foreach ($v in 124, 0x81007, $h, $w, ($w * $h / 2), 0, 0) { $bw.Write([int]$v) }
    $bw.Write([byte[]]::new(44))
    $bw.Write([int]32); $bw.Write([int]4); $bw.Write([Text.Encoding]::ASCII.GetBytes("DXT1")); $bw.Write([byte[]]::new(20))
    $bw.Write([int]0x1000); $bw.Write([byte[]]::new(16))
    $red = [byte[]](0x00, 0xF8, 0, 0, 0, 0, 0, 0); $grey = [byte[]](0x10, 0x84, 0, 0, 0, 0, 0, 0)
    for ($y = 0; $y -lt $h / 4; $y++) { for ($x = 0; $x -lt $w / 4; $x++) { $bw.Write([byte[]]($y -lt 25 -and $x -lt 37 ? $red : $grey)) } }
    $bw.Flush()
    [IO.File]::WriteAllBytes((Join-Path $more "picture.dds"), $dds.ToArray())
    # A cursor is an icon that says 2 and names its hot spot.
    $cur = [IO.File]::ReadAllBytes((Join-Path $out "formats\picture.ico"))
    $cur[2] = 2; foreach ($i in 10..13) { $cur[$i] = 0 }
    [IO.File]::WriteAllBytes((Join-Path $more "picture.cur"), $cur)

    # JPEG XL stored turned, 400 x 600 (ffmpeg drops the turn). Its header is the signature (2 bytes), the size (30 bits here),
    # then "all default" and "default transform" (2 bits); in their place comes a full one that names the turn.
    foreach ($o in 5, 6, 8) {
        $plain = Join-Path $more "_plain.jxl"
        & ffmpeg -hide_banner -loglevel error -y -noautorotate -i (Join-Path $out "formats\orient-$o.jpg") -c:v libjxl $plain
        if ($LASTEXITCODE -ne 0) { throw "ffmpeg could not make turned-$o.jxl" }
        $b = [IO.File]::ReadAllBytes($plain); Remove-Item $plain
        $bits = @(foreach ($i in 0..31) { ($b[2 + ($i -shr 3)] -shr ($i -band 7)) -band 1 })
        if (-not ($bits[30] -and $bits[31])) { throw "turned-$o.jxl: ffmpeg wrote another header than expected" }
        $turnBits = @(foreach ($i in 0..2) { (($o - 1) -shr $i) -band 1 })
        # Not all default, extra fields, the turn; no other size, preview or animation; 8 bits, 16-bit buffers do, no extra
        # channels, XYB, default colours, default tones, no extensions; the default transform.
        $bits = $bits[0..29] + @(0, 1) + $turnBits + @(0, 0, 0) + @(0, 0, 0) + @(1) + @(0, 0) + @(1, 1, 1) + @(0, 0) + @(1)
        while ($bits.Count % 8) { $bits += 0 }
        $head = [byte[]]::new($bits.Count / 8)
        for ($i = 0; $i -lt $bits.Count; $i++) { $head[$i -shr 3] = $head[$i -shr 3] -bor ($bits[$i] -shl ($i -band 7)) }
        [IO.File]::WriteAllBytes((Join-Path $more "turned-$o.jxl"), [byte[]]($b[0..1] + $head + $b[6..($b.Length - 1)]))
    }

    # Files that are not what their names say, and damaged ones.
    Copy-Item (Join-Path $more "lossy.jxl") (Join-Path $more "really-jxl.jpg")
    Copy-Item (Join-Path $out "formats\baseline.jpg") (Join-Path $more "really-jpeg.jxl")
    Copy-Item (Join-Path $out "formats\baseline.jpg") (Join-Path $more "really-jpeg.tga")
    foreach ($e in "jxl", "tga", "exr") { [IO.File]::WriteAllText((Join-Path $more "text.$e"), "This is not a picture.") }
    $whole = [IO.File]::ReadAllBytes((Join-Path $more "lossy.jxl"))
    [IO.File]::WriteAllBytes((Join-Path $more "cut-short.jxl"), $whole[0..([int]($whole.Length / 3))])
    Set-Content (Join-Path $more "done") "made by make-photos.ps1"
}
Get-ChildItem $out -Directory | ForEach-Object { "{0}: {1} files" -f $_.Name, (Get-ChildItem $_.FullName -File).Count }
