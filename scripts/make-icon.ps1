<#
.SYNOPSIS
Draws MediaForm's drafted icon (PLAN M2.8) and writes assets\MediaForm.ico with PNG images at every size Windows
asks for. The owner approves or replaces it at demo 1.

.DESCRIPTION
A rounded square with a blue-to-violet diagonal gradient and a white play triangle with softened corners.
Re-running the script reproduces the same file.
#>
[CmdletBinding()]
param([string]$Out = "")
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
$root = Split-Path $PSScriptRoot -Parent
if (-not $Out) { $Out = Join-Path $root "assets\MediaForm.ico" }
New-Item -ItemType Directory -Force (Split-Path $Out -Parent) | Out-Null

function New-RoundedRect([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function New-IconImage([int]$s) {
    $bmp = New-Object System.Drawing.Bitmap $s, $s, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    # Small sizes use the whole square so the shape stays readable.
    $m = if ($s -le 24) { 0.5 } else { $s * 0.06 }
    $box = $s - 2 * $m
    $bg = New-RoundedRect $m $m $box $box ($box * 0.22)
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush (New-Object System.Drawing.PointF 0, 0), (New-Object System.Drawing.PointF $s, $s), ([System.Drawing.Color]::FromArgb(255, 40, 120, 255)), ([System.Drawing.Color]::FromArgb(255, 138, 63, 252))
    $g.FillPath($brush, $bg)
    # A faint highlight along the top edge gives the square some depth at large sizes.
    if ($s -ge 48) {
        $hi = New-Object System.Drawing.Drawing2D.LinearGradientBrush (New-Object System.Drawing.PointF 0, ($m - 1)), (New-Object System.Drawing.PointF 0, ($m + $box + 1)), ([System.Drawing.Color]::FromArgb(44, 255, 255, 255)), ([System.Drawing.Color]::FromArgb(0, 255, 255, 255))
        $g.FillPath($hi, $bg)
    }
    # The play triangle, its visual centre slightly right of the box centre.
    $c = $s / 2
    $tw = $box * 0.40
    $th = $box * 0.46
    $cx = $c + $tw * 0.10
    $pts = [System.Drawing.PointF[]]@(
        (New-Object System.Drawing.PointF ($cx - $tw / 2), ($c - $th / 2)),
        (New-Object System.Drawing.PointF ($cx + $tw / 2), $c),
        (New-Object System.Drawing.PointF ($cx - $tw / 2), ($c + $th / 2))
    )
    $tri = New-Object System.Drawing.Drawing2D.GraphicsPath
    $tri.AddPolygon($pts)
    $white = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::White)
    $g.FillPath($white, $tri)
    if ($s -ge 32) {
        $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::White), ([single]($s * 0.035))
        $pen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
        $g.DrawPath($pen, $tri)
    }
    $g.Dispose()
    return $bmp
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
$images = foreach ($s in $sizes) {
    $bmp = New-IconImage $s
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    , $ms.ToArray()
}
$fs = [System.IO.File]::Create($Out)
$w = New-Object System.IO.BinaryWriter $fs
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]
    $dim = if ($s -ge 256) { 0 } else { $s }
    $w.Write([byte]$dim); $w.Write([byte]$dim); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$images[$i].Length); $w.Write([uint32]$offset)
    $offset += $images[$i].Length
}
foreach ($img in $images) { $w.Write($img) }
$w.Close()
"wrote $Out ($((Get-Item $Out).Length) bytes, sizes $($sizes -join ', '))"
# A preview strip for review (git-ignored folder).
$prev = Join-Path $root "scoreboard\local\icon-preview.png"
New-Item -ItemType Directory -Force (Split-Path $prev -Parent) | Out-Null
$strip = New-Object System.Drawing.Bitmap 760, 280
$g = [System.Drawing.Graphics]::FromImage($strip)
$g.Clear([System.Drawing.Color]::FromArgb(255, 32, 32, 32))
$x = 8
foreach ($s in $sizes) { $b = New-IconImage $s; $g.DrawImage($b, $x, 8, $s, $s); $x += $s + 8; $b.Dispose(); if ($x -gt 740) { break } }
$g.Dispose(); $strip.Save($prev); $strip.Dispose()
"preview $prev"
