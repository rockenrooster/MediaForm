<#
.SYNOPSIS
Puts the pinned playback engine (libmpv-2.dll) into engine\bin (plans/01-engine.md §2.2).

.DESCRIPTION
Reads engine\engine.lock.json. Uses the archive kept in engine\cache\ when present, otherwise
downloads it from the first URL that answers. Verifies the archive's size and SHA-256, extracts it
with 7-Zip into an empty temporary folder, verifies the DLL's size and SHA-256, then replaces
engine\bin\ in one move. Fails closed on any mismatch and never tries another source silently.
Idempotent: a bin folder whose marker matches the lock is left alone. The archive is kept in
engine\cache\ for good (upstream nightlies are pruned). The files the lock lists as "notices" (licence
texts, the engine's build record) come out of the archive too, for scripts\build.ps1 to ship beside the DLL.

.EXAMPLE
scripts\fetch-engine.ps1
scripts\fetch-engine.ps1 -Lock engine\engine.prebuilt.lock.json -Bin engine\prebuilt   # the prebuilt, for gate M6
#>
[CmdletBinding()]
param(
    [string]$Lock = "",
    [string]$Bin = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
if (-not $Lock) { $Lock = Join-Path $root "engine\engine.lock.json" }
$binDir = if (-not $Bin) { Join-Path $root "engine\bin" } elseif ([IO.Path]::IsPathRooted($Bin)) { $Bin } else { Join-Path $root $Bin }
$cacheDir = Join-Path $root "engine\cache"
$lockData = Get-Content $Lock -Raw | ConvertFrom-Json

foreach ($field in @("archive", "urls", "sha256", "sizeBytes", "dll")) {
    if (-not $lockData.$field) { throw "engine.lock.json has no '$field'." }
}
if ($lockData.sha256 -notmatch '^[0-9a-f]{64}$') { throw "engine.lock.json: sha256 must be 64 lower-case hex digits." }

$marker = Join-Path $binDir ".lock-sha256"
if ((Test-Path $marker) -and ((Get-Content $marker -Raw).Trim() -eq $lockData.sha256) -and (Test-Path (Join-Path $binDir $lockData.dll.name))) {
    Write-Host "Engine $($lockData.name) is already in $binDir"
    return
}

$sevenZip = @("$env:ProgramFiles\7-Zip\7z.exe", "${env:ProgramFiles(x86)}\7-Zip\7z.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $sevenZip) { $sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source }
if (-not $sevenZip) { throw "7-Zip is needed to extract the engine archive (7z.exe not found)." }

New-Item -ItemType Directory -Force $cacheDir | Out-Null
if (-not (Test-Path (Join-Path $cacheDir ".gitignore"))) { [IO.File]::WriteAllText((Join-Path $cacheDir ".gitignore"), "*`n") }
$archive = Join-Path $cacheDir $lockData.archive

function Test-Archive([string]$path) {
    $item = Get-Item $path
    if ($item.Length -ne [long]$lockData.sizeBytes) { throw "Size mismatch for $($lockData.archive): expected $($lockData.sizeBytes) bytes, got $($item.Length). Nothing was extracted." }
    $hash = (Get-FileHash $path -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($hash -ne $lockData.sha256) { throw "SHA-256 mismatch for $($lockData.archive): expected $($lockData.sha256), got $hash. Nothing was extracted." }
}

if (Test-Path $archive) {
    Test-Archive $archive
} else {
    $download = "$archive.download"
    $ok = $false
    foreach ($url in $lockData.urls) {
        Write-Host "Downloading $url"
        & curl.exe -sS -L --fail --max-time 900 -o $download $url
        if ($LASTEXITCODE -eq 0) { $ok = $true; break }
        Write-Warning "Download failed from $url (curl exit $LASTEXITCODE)"
    }
    if (-not $ok) { Remove-Item $download -ErrorAction SilentlyContinue; throw "The engine archive could not be downloaded from any URL in the lock." }
    try { Test-Archive $download } catch { Remove-Item $download -ErrorAction SilentlyContinue; throw }
    Move-Item $download $archive
}

$work = Join-Path ([IO.Path]::GetTempPath()) ("mediaform-engine-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $work | Out-Null
try {
    & $sevenZip x $archive "-o$work" -y | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "7-Zip failed to extract the engine archive (exit $LASTEXITCODE)." }
    $dll = Join-Path $work $lockData.dll.name
    if (-not (Test-Path $dll)) { throw "The archive does not contain $($lockData.dll.name) at its top level." }
    if ((Get-Item $dll).Length -ne [long]$lockData.dll.sizeBytes) { throw "$($lockData.dll.name) size does not match the lock." }
    $dllHash = (Get-FileHash $dll -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($dllHash -ne $lockData.dll.sha256) { throw "$($lockData.dll.name) SHA-256 does not match the lock: got $dllHash." }

    $staging = Join-Path $work "bin"
    New-Item -ItemType Directory -Path $staging | Out-Null
    Move-Item $dll $staging
    foreach ($name in @($lockData.notices | Where-Object { $_ })) {
        $file = Join-Path $work $name
        if (-not (Test-Path $file)) { throw "The archive does not contain $name, which the lock lists among its notices." }
        Move-Item $file $staging
    }
    [IO.File]::WriteAllText((Join-Path $staging ".gitignore"), "*`n")
    Remove-Item $binDir -Recurse -Force -ErrorAction SilentlyContinue
    Move-Item $staging $binDir
    [IO.File]::WriteAllText($marker, $lockData.sha256)
    Write-Host "Engine $($lockData.name) is in $binDir" -ForegroundColor Green
}
finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
