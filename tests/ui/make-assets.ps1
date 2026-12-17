<#
.SYNOPSIS
Makes the interface test clips (solid white, black and mid-grey frames) into tools\corpus\out\ui.
#>
$ErrorActionPreference = "Stop"
$out = Join-Path (Split-Path (Split-Path $PSScriptRoot -Parent) -Parent) "tools\corpus\out\ui"
New-Item -ItemType Directory -Force $out | Out-Null
foreach ($c in @(@{ n = "white"; v = "white" }, @{ n = "black"; v = "black" }, @{ n = "grey"; v = "0x808080" })) {
    $p = Join-Path $out "$($c.n).mp4"
    if (-not (Test-Path $p)) {
        & ffmpeg -hide_banner -loglevel error -y -f lavfi -i "color=c=$($c.v):s=1280x720:r=25:d=30" -f lavfi -i "anullsrc=r=48000:cl=stereo" -t 30 -vf "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p" -c:v libx264 -preset veryfast -colorspace bt709 -color_primaries bt709 -color_trc bt709 -c:a aac -shortest $p
        if ($LASTEXITCODE -ne 0) { throw "ffmpeg failed for $p" }
    }
    "ready $p"
}
# Ten minutes: long enough for the resume policy (plans/01-engine.md §7.3).
$ten = Join-Path $out "ten-minutes.mp4"
if (-not (Test-Path $ten)) {
    & ffmpeg -hide_banner -loglevel error -y -f lavfi -i "testsrc2=size=320x180:rate=10" -f lavfi -i "sine=frequency=440:sample_rate=48000" -t 600 -c:v libx264 -preset veryfast -g 20 -pix_fmt yuv420p -c:a aac -b:a 48k -shortest $ten
    if ($LASTEXITCODE -ne 0) { throw "ffmpeg failed for $ten" }
}
"ready $ten"# Case 68: an album folder (two tracks and its cover) and a folder that holds photos alone.
$album = Join-Path $out "album"
New-Item -ItemType Directory -Force $album | Out-Null
foreach ($t in @(@{ n = "01 first.mp3"; f = 440 }, @{ n = "02 second.mp3"; f = 660 })) {
    $p = Join-Path $album $t.n
    if (-not (Test-Path $p)) {
        & ffmpeg -hide_banner -loglevel error -y -f lavfi -i "sine=frequency=$($t.f):sample_rate=44100:duration=20" -c:a libmp3lame -b:a 64k $p
        if ($LASTEXITCODE -ne 0) { throw "ffmpeg failed for $p" }
    }
}
$photos = Join-Path $out "photo-folder"
New-Item -ItemType Directory -Force $photos | Out-Null
foreach ($j in @(@{ p = (Join-Path $album "cover.jpg"); s = "300x300" }, @{ p = (Join-Path $photos "a.jpg"); s = "640x480" }, @{ p = (Join-Path $photos "b.jpg"); s = "480x640" })) {
    if (-not (Test-Path $j.p)) {
        & ffmpeg -hide_banner -loglevel error -y -f lavfi -i "testsrc2=size=$($j.s)" -frames:v 1 -q:v 3 $j.p
        if ($LASTEXITCODE -ne 0) { throw "ffmpeg failed for $($j.p)" }
    }
}
"ready $album"
"ready $photos"
