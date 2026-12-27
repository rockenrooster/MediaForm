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

# Case 71: a file whose folder has sub-folders (with music, deeper music, a picture, nothing), and a season of two long
# episodes.
$sub = Join-Path $out "subfolders"
foreach ($d in @("Extras\More", "Pictures", "Empty")) { New-Item -ItemType Directory -Force (Join-Path $sub $d) | Out-Null }
foreach ($t in @(@{ n = "a.mp3"; s = 3 }, @{ n = "Extras\b.mp3"; s = 20 }, @{ n = "Extras\More\c.mp3"; s = 20 })) {
    $p = Join-Path $sub $t.n
    if (-not (Test-Path $p)) {
        & ffmpeg -hide_banner -loglevel error -y -f lavfi -i "sine=frequency=440:sample_rate=44100:duration=$($t.s)" -c:a libmp3lame -b:a 64k $p
        if ($LASTEXITCODE -ne 0) { throw "ffmpeg failed for $p" }
    }
}
if (-not (Test-Path (Join-Path $sub "Pictures\c.jpg"))) { Copy-Item (Join-Path $photos "a.jpg") (Join-Path $sub "Pictures\c.jpg") }
$season = Join-Path $out "season"
New-Item -ItemType Directory -Force $season | Out-Null
foreach ($e in 1, 2) { if (-not (Test-Path (Join-Path $season "episode $e.mp4"))) { Copy-Item $ten (Join-Path $season "episode $e.mp4") } }
# A shortcut to the album's first song (case 71). It holds this PC's path, so it is made here and never committed.
$link = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $out "first song.lnk"))
$link.TargetPath = Join-Path $album "01 first.mp3"
$link.Save()
"ready $sub"
"ready $season"
# Case 77: an animated GIF among photos.
$gif = Join-Path $out "gif"
New-Item -ItemType Directory -Force (Join-Path $gif "Sub") | Out-Null
foreach ($c in @(@{ f = (Join-Path $photos "a.jpg"); t = "a.jpg" }, @{ f = (Join-Path $photos "b.jpg"); t = "c.jpg" }, @{ f = (Join-Path (Split-Path $out -Parent) "video\anim.gif"); t = "b.gif" })) {
    if (-not (Test-Path (Join-Path $gif $c.t))) { Copy-Item $c.f (Join-Path $gif $c.t) }
}
"ready $gif"

# Cases 84 to 96 (DEC-069).
function Make([string]$Name, [string[]]$Arguments) {
    $p = Join-Path $out $Name
    if (-not (Test-Path $p)) {
        New-Item -ItemType Directory -Force (Split-Path $p) | Out-Null
        & ffmpeg -hide_banner -loglevel error -y @Arguments $p
        if ($LASTEXITCODE -ne 0) { throw "ffmpeg failed for $p" }
    }
    "ready $p"
}
$picture = { param($size, $seconds) @("-f", "lavfi", "-i", "testsrc2=size=${size}:rate=25:duration=$seconds", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=$seconds") }
$encode = @("-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "64k")
# The ten minutes as Matroska, which also plays when it is cut off in its middle.
Make "ten-minutes.mkv" @("-i", $ten, "-c", "copy")
Make "portrait.mp4" (@(& $picture "360x640" 20) + $encode)
# A stream without a container: its length is not known.
Make "no-length.mpg" (@("-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25:duration=20", "-c:v", "libx264", "-preset", "veryfast", "-g", "25", "-pix_fmt", "yuv420p", "-f", "h264"))
# Three subtitle tracks, the second marked as the default; and a video with a subtitle file named like it and another.
$pair = Join-Path $out "pair"
New-Item -ItemType Directory -Force $pair | Out-Null
foreach ($n in "film.en", "other") { Set-Content (Join-Path $pair "$n.srt") -Value "1`n00:00:00,000 --> 00:00:30,000`nSubtitles of $n`n" -Encoding utf8NoBOM }
$srt = Join-Path $pair "other.srt"
Make "three-subs.mkv" (@(& $picture "320x180" 20) + @("-i", $srt, "-i", $srt, "-i", $srt, "-map", "0:v", "-map", "1:a", "-map", "2:s", "-map", "3:s", "-map", "4:s") + $encode + @("-c:s", "srt", "-metadata:s:s:0", "language=eng", "-metadata:s:s:1", "language=ger", "-metadata:s:s:2", "language=jpn", "-disposition:s:0", "0", "-disposition:s:1", "default", "-disposition:s:2", "0"))
Make "pair\film.mkv" (@(& $picture "320x180" 20) + $encode)
# Thirty subtitle tracks: more than a menu has room for.
$languages = "eng ger fre spa ita por dut swe nor dan fin pol rus tur gre ara heb hin tha vie jpn kor chi cze hun rum ukr bul hrv slv".Split(" ")
$inputs = $languages | ForEach-Object { "-i", $srt }
$maps = 1..30 | ForEach-Object { "-map", "$($_ + 1):s" }
$names = 0..29 | ForEach-Object { "-metadata:s:s:$_", "language=$($languages[$_])" }
Make "many-subs.mkv" (@(& $picture "320x180" 20) + $inputs + @("-map", "0:v", "-map", "1:a") + $maps + $encode + @("-c:s", "srt") + $names)
# Names wider than a queue row, in letters twice as wide as Latin ones.
$long = Join-Path $out "long-names"
New-Item -ItemType Directory -Force $long | Out-Null
foreach ($n in "第一話", "第二話") {
    $p = Join-Path $long "映画のとても長いタイトルの動画ファイル$n.mp4"
    if (-not (Test-Path -LiteralPath $p)) { Copy-Item (Join-Path $out "white.mp4") $p }
}
"ready $long"
# A song whose cover is damaged: the picture's data is overwritten behind its first bytes.
$bad = Join-Path $out "damaged-cover.mp3"
if (-not (Test-Path $bad)) {
    $b = [IO.File]::ReadAllBytes((Join-Path (Split-Path $out) "tracks\cover.mp3"))
    $at = [Text.Encoding]::Latin1.GetString($b).IndexOf("APIC")
    $size = $b[$at + 4] * 16777216 + $b[$at + 5] * 65536 + $b[$at + 6] * 256 + $b[$at + 7]
    for ($i = $at + 40; $i -lt $at + 10 + $size; $i++) { $b[$i] = ($i * 37) -band 0x7F }
    [IO.File]::WriteAllBytes($bad, $b)
}
# A song without a cover, long enough to stay while something is looked at.
Make "no-cover.flac" @("-f", "lavfi", "-i", "sine=frequency=330:sample_rate=44100:duration=60", "-c:a", "flac")
