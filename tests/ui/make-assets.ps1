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
"ready $ten"