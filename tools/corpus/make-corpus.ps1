<#
.SYNOPSIS
Makes the test corpus from tools\corpus\rows.json with the ffmpeg on PATH (plans/04-quality.md §3.1)
and writes tools\corpus\corpus.lock.json (per row: file, size, SHA-256, or "ungenerated").

.DESCRIPTION
Files go to tools\corpus\out\ (git-ignored). Existing files are kept unless -Force. A row whose encoder
is missing is recorded as ungenerated with ffmpeg's message; it counts as "not covered" in every summary.
#>
[CmdletBinding()]
param(
    [switch]$Force,
    [string]$Only = ""
)
$ErrorActionPreference = "Stop"
$here = $PSScriptRoot
$out = Join-Path $here "out"
$spec = Get-Content (Join-Path $here "rows.json") -Raw -Encoding utf8 | ConvertFrom-Json
New-Item -ItemType Directory -Force $out | Out-Null
$work = Join-Path $out "_work"
New-Item -ItemType Directory -Force $work | Out-Null

# Shared side inputs.
$sub = Join-Path $work "cue.srt"
[IO.File]::WriteAllText($sub, "1`r`n00:00:01,000 --> 00:00:02,500`r`nMEDIAFORM`r`n`r`n")
$chapters = Join-Path $work "chapters.txt"
[IO.File]::WriteAllText($chapters, ";FFMETADATA1`ntitle=Corpus Chapters`n[CHAPTER]`nTIMEBASE=1/1000`nSTART=0`nEND=1000`ntitle=One`n[CHAPTER]`nTIMEBASE=1/1000`nSTART=1000`nEND=2000`ntitle=Two`n[CHAPTER]`nTIMEBASE=1/1000`nSTART=2000`nEND=3000`ntitle=Three`n")

$cover = Join-Path $work "cover.jpg"
if (-not (Test-Path $cover)) { & ffmpeg -hide_banner -loglevel error -y -f lavfi -i "color=c=0x2060C0:s=300x300:d=1" -frames:v 1 $cover }
# A cover that is not square (16:9), with a pattern that shows any stretching.
$wideCover = Join-Path $work "cover-wide.jpg"
if (-not (Test-Path $wideCover)) { & ffmpeg -hide_banner -loglevel error -y -f lavfi -i "testsrc2=s=640x360:d=1" -frames:v 1 $wideCover }
$subAss = Join-Path $work "cue.ass"
& ffmpeg -hide_banner -loglevel error -y -i $sub $subAss

# A bitmap (PGS) subtitle: ffmpeg cannot turn text into bitmaps, so the .sup file is written here by hand.
# One white 200x40 box at the bottom of a 320x240 picture from 1.0 s to 2.5 s, the times of cue.srt.
function New-PgsSegment([int]$type, [long]$pts, [byte[]]$body) {
    $h = [Collections.Generic.List[byte]]::new()
    $h.AddRange([byte[]](0x50, 0x47))
    # (PowerShell's comma binds tighter than -band: every element is parenthesised.)
    foreach ($v in $pts, 0) { $h.AddRange([byte[]]((($v -shr 24) -band 255), (($v -shr 16) -band 255), (($v -shr 8) -band 255), ($v -band 255))) }
    $h.Add([byte]$type)
    $h.AddRange([byte[]]((($body.Length -shr 8) -band 255), ($body.Length -band 255)))
    $h.AddRange($body)
    return , $h.ToArray()
}
function U16([int]$v) { return [byte[]]((($v -shr 8) -band 255), ($v -band 255)) }
$pgs = Join-Path $work "cue.sup"
$bx, $by, $bw, $bh = 60, 176, 200, 40
$rle = [Collections.Generic.List[byte]]::new()
for ($y = 0; $y -lt $bh; $y++) { $rle.AddRange([byte[]](0x00, (0xC0 -bor ($bw -shr 8)), ($bw -band 255), 0x01, 0x00, 0x00)) }
$window = [byte[]](@(1, 0) + (U16 $bx) + (U16 $by) + (U16 $bw) + (U16 $bh))
$len = $rle.Count + 4
$sup = [Collections.Generic.List[byte]]::new()
# An empty display set at 0 s: ffmpeg moves an input's first timestamp to zero, which would shift the cue.
$sup.AddRange((New-PgsSegment 0x16 0 ([byte[]]((U16 320) + (U16 240) + @(0x10) + (U16 0) + @(0x80, 0, 0, 0)))))
$sup.AddRange((New-PgsSegment 0x80 0 ([byte[]]@())))
$sup.AddRange((New-PgsSegment 0x16 90000 ([byte[]]((U16 320) + (U16 240) + @(0x10) + (U16 1) + @(0x80, 0, 0, 1) + (U16 0) + @(0, 0) + (U16 $bx) + (U16 $by)))))
$sup.AddRange((New-PgsSegment 0x17 90000 $window))
$sup.AddRange((New-PgsSegment 0x14 90000 ([byte[]](0, 0, 1, 235, 128, 128, 255))))
$sup.AddRange((New-PgsSegment 0x15 90000 ([byte[]]((U16 0) + @(0, 0xC0) + @((($len -shr 16) -band 255), (($len -shr 8) -band 255), ($len -band 255)) + (U16 $bw) + (U16 $bh) + $rle.ToArray()))))
$sup.AddRange((New-PgsSegment 0x80 90000 ([byte[]]@())))
$sup.AddRange((New-PgsSegment 0x16 225000 ([byte[]]((U16 320) + (U16 240) + @(0x10) + (U16 2) + @(0x00, 0, 0, 0)))))
$sup.AddRange((New-PgsSegment 0x17 225000 $window))
$sup.AddRange((New-PgsSegment 0x80 225000 ([byte[]]@())))
[IO.File]::WriteAllBytes($pgs, $sup.ToArray())

$ffver = ((& ffmpeg -hide_banner -version 2>$null) | Select-Object -First 1)
function Expand([string]$s) {
    $s = $s.Replace('$SUBASS', $subAss).Replace('$SUB', $sub).Replace('$CHAPTERS', $chapters).Replace('$WIDECOVER', $wideCover).Replace('$COVER', $cover).Replace('$PGS', $pgs)
    foreach ($k in $spec.sources.PSObject.Properties.Name) { $s = $s.Replace('$' + $k, $spec.sources.$k) }
    return $s
}

$lock = [ordered]@{ ffmpeg = $ffver; rows = [ordered]@{} }
$lockPath = Join-Path $here "corpus.lock.json"
if ((Test-Path $lockPath) -and -not $Force) {
    $old = Get-Content $lockPath -Raw | ConvertFrom-Json
    foreach ($p in $old.rows.PSObject.Properties) { $lock.rows[$p.Name] = $p.Value }
}

foreach ($row in $spec.rows) {
    if ($Only -and $row.id -ne $Only) { continue }
    $path = Join-Path $out ($row.file -replace '/', '\')
    New-Item -ItemType Directory -Force (Split-Path $path -Parent) | Out-Null
    $class = if ($row.class) { $row.class } else { "play" }
    $entry = [ordered]@{ file = $row.file; class = $class }
    if ((Test-Path -LiteralPath $path) -and -not $Force -and $row.kind -notin @("missing")) {
        # keep
    } else {
        $args2 = $null
        switch ($row.kind) {
            "av" { $args2 = @("-f", "lavfi", "-i", (Expand '$V'), "-f", "lavfi", "-i", (Expand '$A1'), "-f", "lavfi", "-i", (Expand '$A2'), "-filter_complex", "[1:a][2:a]amerge=inputs=2[a]", "-map", "0:v", "-map", "[a]") + $row.v + @("-g", "25") + $row.a + @("-t", "3") }
            "a" { $args2 = @("-f", "lavfi", "-i", (Expand '$A1'), "-f", "lavfi", "-i", (Expand '$A2'), "-filter_complex", "[0:a][1:a]amerge=inputs=2[a]", "-map", "[a]") + $row.a + @("-t", "3") }
            "custom" { $args2 = @($row.args | ForEach-Object { Expand $_ }) }
            "empty" { [IO.File]::WriteAllBytes($path, [byte[]]@()) }
            "text" { [IO.File]::WriteAllText($path, "This is a text file with a media extension.`n") }
            "missing" { Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue }
        }
        if ($args2) {
            $tmp = Join-Path $work ("tmp" + [IO.Path]::GetExtension($path))
            $err = & ffmpeg -hide_banner -loglevel error -y @args2 -strict -2 $tmp 2>&1
            # `post`: a second ffmpeg pass over the first output ($IN), such as a remux that adds a display matrix.
            if ($LASTEXITCODE -eq 0 -and $row.post) {
                $tmp2 = Join-Path $work ("post" + [IO.Path]::GetExtension($path))
                $args3 = @($row.post | ForEach-Object { (Expand $_).Replace('$IN', $tmp) })
                $err = & ffmpeg -hide_banner -loglevel error -y @args3 $tmp2 2>&1
                if ($LASTEXITCODE -eq 0) { Move-Item -LiteralPath $tmp2 -Destination $tmp -Force }
            }
            if ($LASTEXITCODE -ne 0 -or -not (Test-Path $tmp)) {
                $entry["ungenerated"] = (($err | Out-String).Trim() -split "`n" | Select-Object -Last 1)
                Write-Warning "$($row.id): not generated: $($entry['ungenerated'])"
                $lock.rows[$row.id] = $entry
                continue
            }
            # `truncate`: keep only this share of the bytes (a file cut short).
            if ($row.truncate) {
                $fs = [IO.File]::Open($tmp, "Open", "ReadWrite")
                try { $fs.SetLength([long][math]::Floor($fs.Length * [double]$row.truncate)) } finally { $fs.Dispose() }
            }
            Move-Item -LiteralPath $tmp -Destination $path -Force
        }
    }
    # `sidecar`: a subtitle file of the same name beside the video (srt or ass).
    if ($row.sidecar) {
        $side = [IO.Path]::ChangeExtension($path, $row.sidecar)
        $from = if ($row.sidecar -eq "ass") { $subAss } else { $sub }
        if ($Force -or -not (Test-Path -LiteralPath $side)) { Copy-Item -LiteralPath $from -Destination $side -Force }
        $entry["sidecar_sha256"] = (Get-FileHash -LiteralPath $side -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    if ($row.kind -eq "missing") {
        $entry["missing"] = $true
    } else {
        $item = Get-Item -LiteralPath $path
        $entry["size"] = $item.Length
        $entry["sha256"] = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    $lock.rows[$row.id] = $entry
    Write-Host ("{0,-22} {1}" -f $row.id, $(if ($entry.size -ne $null) { "$($entry.size) bytes" } else { "ok" }))
}
($lock | ConvertTo-Json -Depth 5) | Set-Content $lockPath -Encoding utf8NoBOM
Write-Host "corpus.lock.json: $($lock.rows.Count) rows"
