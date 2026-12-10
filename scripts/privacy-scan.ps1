<#
.SYNOPSIS
Fails if tracked files (or, with -Binaries, built files) contain personal details (PLAN §0 rule 10).

.DESCRIPTION
The patterns are built at run time from this machine's environment (user name, user-profile path,
computer name), so they never appear in the repository. Also flags e-mail addresses (except those in
scripts\privacy-allowlist.txt) and absolute paths under any \Users\ folder.

Default: every tracked and staged file (git ls-files). -Binaries <dir[,dir]>: every file under the
folders, read as ASCII and as UTF-16LE.
#>
[CmdletBinding()]
param(
    [string[]]$Binaries = @(),
    # Scan every commit of the history instead of the working files.
    [switch]$History
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$git = if (Test-Path "C:\Program Files\Git\cmd\git.exe") { "C:\Program Files\Git\cmd\git.exe" } else { "git" }

$patterns = [System.Collections.Generic.List[string]]::new()
foreach ($value in @($env:USERNAME, $env:COMPUTERNAME)) {
    if ($value -and $value.Length -ge 3) { $patterns.Add('(?i)(?<![A-Za-z0-9])' + [regex]::Escape($value) + '(?![A-Za-z0-9])') }
}
if ($env:USERPROFILE) { $patterns.Add('(?i)' + [regex]::Escape($env:USERPROFILE)) }
$patterns.Add('(?i)[A-Z]:\\+Users\\+(?!Public\\|Default\\|<|\*|%)[^\\\s"''<>]+')
$emailPattern = '[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}'
$allowFile = Join-Path $PSScriptRoot "privacy-allowlist.txt"
$allow = if (Test-Path $allowFile) { Get-Content $allowFile | Where-Object { $_ -and -not $_.StartsWith('#') } } else { @() }

function Test-Text([string]$text, [string]$label, [switch]$ThirdParty) {
    $found = @()
    foreach ($p in $patterns) {
        foreach ($m in [regex]::Matches($text, $p)) { $found += "$label : personal pattern near '" + $m.Value.Substring(0, [Math]::Min(3, $m.Value.Length)) + "…'" }
    }
    # Upstream binaries carry their authors' public addresses; only this PC's patterns are looked for in them.
    if (-not $ThirdParty) {
        foreach ($m in [regex]::Matches($text, $emailPattern)) {
            if ($allow -notcontains $m.Value.ToLowerInvariant()) { $found += "$label : e-mail address '$($m.Value)'" }
        }
    }
    return $found
}
# A PNG's own words are its text chunks (tEXt, zTXt, iTXt); its compressed pixels match the patterns only by chance
# (an "e-mail address" in a capture's image data once), and text drawn in a picture is pixels, not bytes.
function Get-PngText([string]$path) {
    $b = [IO.File]::ReadAllBytes($path)
    $sb = [Text.StringBuilder]::new()
    $i = 8
    while ($i + 12 -le $b.Length) {
        $len = ([int]$b[$i] -shl 24) -bor ([int]$b[$i + 1] -shl 16) -bor ([int]$b[$i + 2] -shl 8) -bor [int]$b[$i + 3]
        $type = [Text.Encoding]::ASCII.GetString($b, $i + 4, 4)
        if ($len -lt 0 -or $i + 12 + $len -gt $b.Length) { [void]$sb.Append([Text.Encoding]::ASCII.GetString($b)); break }
        $data = [byte[]]::new($len); [Array]::Copy($b, $i + 8, $data, 0, $len)
        if ($type -eq 'tEXt') { [void]$sb.AppendLine([Text.Encoding]::Latin1.GetString($data)) }
        elseif ($type -eq 'zTXt' -or $type -eq 'iTXt') {
            # Keyword, then (iTXt) flags, language and translated keyword, then the text, compressed or not.
            [void]$sb.AppendLine([Text.Encoding]::UTF8.GetString($data))
            $k = [Array]::IndexOf($data, [byte]0)
            $start = if ($type -eq 'zTXt') { $k + 2 } else { $k + 3 }
            $compressed = ($type -eq 'zTXt') -or ($k -ge 0 -and $data[$k + 1] -eq 1)
            if ($type -eq 'iTXt' -and $k -ge 0) { for ($n = 0; $n -lt 2; $n++) { $start = [Array]::IndexOf($data, [byte]0, $start) + 1 } }
            if ($compressed -and $start -gt 0 -and $start -lt $data.Length) {
                try {
                    $in = [IO.MemoryStream]::new($data, $start, $data.Length - $start)
                    $z = [IO.Compression.ZLibStream]::new($in, [IO.Compression.CompressionMode]::Decompress)
                    $r = [IO.StreamReader]::new($z, [Text.Encoding]::UTF8); [void]$sb.AppendLine($r.ReadToEnd()); $r.Dispose()
                } catch { [void]$sb.AppendLine("(unreadable $type chunk)") }
            }
        }
        if ($type -eq 'IEND') { break }
        $i += 12 + $len
    }
    return $sb.ToString()
}

# The pinned engine (verified by its hash in engine\engine.lock.json) is third-party code.
$engineHash = try { (Get-Content (Join-Path $root "engine\engine.lock.json") -Raw | ConvertFrom-Json).dll.sha256 } catch { "" }

$problems = @()
if ($History) {
    # Every version of every file ever committed (gate G7.5): the full patch text of all commits.
    Push-Location $root
    try {
        # Messages and file contents only: the author fields are the owner's git identity, theirs to publish.
        $log = (& $git log --all --no-color -p --format="commit %H%n%B") -join "`n"
    } finally { Pop-Location }
    # Without the diff markers, so that "+name@host" reads as the line's own text.
    $problems += Test-Text ($log -replace '(?m)^[+\- ]', '') "history"
} elseif ($Binaries.Count -gt 0) {
    foreach ($dir in ($Binaries -split ',')) {
        foreach ($f in Get-ChildItem $dir -Recurse -File) {
            $bytes = [IO.File]::ReadAllBytes($f.FullName)
            $third = $f.Name -eq "libmpv-2.dll" -and $engineHash -and ((Get-FileHash $f.FullName -Algorithm SHA256).Hash -eq $engineHash)
            $problems += Test-Text ([Text.Encoding]::ASCII.GetString($bytes)) $f.FullName -ThirdParty:$third
            $problems += Test-Text ([Text.Encoding]::Unicode.GetString($bytes)) "$($f.FullName) (UTF-16)" -ThirdParty:$third
        }
    }
} else {
    Push-Location $root
    try {
        $files = & $git ls-files --cached --others --exclude-standard
    } finally { Pop-Location }
    foreach ($rel in $files) {
        $path = Join-Path $root $rel
        if (-not (Test-Path $path -PathType Leaf)) { continue }
        if ((Get-Item $path).Length -gt 8MB) { continue }
        $text = if ($rel -match '\.png$') { Get-PngText $path } else { [IO.File]::ReadAllText($path) }
        $problems += Test-Text $text $rel
    }
}

if ($problems.Count -gt 0) {
    $problems | Select-Object -Unique | ForEach-Object { Write-Host $_ -ForegroundColor Red }
    throw "privacy scan: $($problems.Count) finding(s)."
}
Write-Host "privacy scan: clean" -ForegroundColor Green
