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
$ffver = ((& ffmpeg -hide_banner -version 2>$null) | Select-Object -First 1)
function Expand([string]$s) {
    $s = $s.Replace('$SUB', $sub).Replace('$CHAPTERS', $chapters).Replace('$COVER', $cover)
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
            if ($LASTEXITCODE -ne 0 -or -not (Test-Path $tmp)) {
                $entry["ungenerated"] = (($err | Out-String).Trim() -split "`n" | Select-Object -Last 1)
                Write-Warning "$($row.id): not generated: $($entry['ungenerated'])"
                $lock.rows[$row.id] = $entry
                continue
            }
            Move-Item -LiteralPath $tmp -Destination $path -Force
        }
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
