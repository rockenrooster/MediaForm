<#
.SYNOPSIS
Builds the release program into dist\win-x64 (PLAN M7.1): MediaForm.exe, the pinned engine, notices and
build-info.json; checks that the C runtime is linked statically and that the program starts its engine; with
-Zip also writes dist\MediaForm-<version>-windows-x64.zip.

.EXAMPLE
pwsh -File scripts\build.ps1 -Zip
#>
[CmdletBinding()]
param([switch]$Zip, [switch]$SkipBuild)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$version = (Get-Content (Join-Path $root "VERSION") -Raw).Trim()
$lock = Get-Content (Join-Path $root "engine\engine.lock.json") -Raw | ConvertFrom-Json
$dll = Join-Path $root "engine\bin\libmpv-2.dll"
if (-not (Test-Path $dll)) { throw "The engine is missing: run scripts\fetch-engine.ps1 first." }
if ((Get-FileHash $dll -Algorithm SHA256).Hash.ToLowerInvariant() -ne $lock.dll.sha256) { throw "engine\bin\libmpv-2.dll does not match engine.lock.json" }

if (-not $SkipBuild) {
    $env:CARGO_INCREMENTAL = "0"
    & cargo build --release -p mf-app
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
}
$exe = Join-Path $root "target\release\MediaForm.exe"

# The C runtime must be linked statically: no vcruntime, msvcp or universal-CRT imports (PLAN §3).
function Get-PeImports([string]$path) {
    $b = [IO.File]::ReadAllBytes($path)
    $pe = [BitConverter]::ToInt32($b, 0x3C)
    $sections = [BitConverter]::ToUInt16($b, $pe + 6)
    $optSize = [BitConverter]::ToUInt16($b, $pe + 20)
    $opt = $pe + 24
    $importRva = [BitConverter]::ToUInt32($b, $opt + 112 + 8)
    $secTable = $opt + $optSize
    function RvaToOff([uint32]$rva) {
        for ($i = 0; $i -lt $sections; $i++) {
            $s = $secTable + 40 * $i
            $va = [BitConverter]::ToUInt32($b, $s + 12); $size = [BitConverter]::ToUInt32($b, $s + 8); $raw = [BitConverter]::ToUInt32($b, $s + 20)
            if ($rva -ge $va -and $rva -lt $va + [Math]::Max($size, 1)) { return $raw + ($rva - $va) }
        }
        return -1
    }
    $names = @()
    $d = RvaToOff $importRva
    while ($d -gt 0) {
        $nameRva = [BitConverter]::ToUInt32($b, $d + 12)
        if ($nameRva -eq 0) { break }
        $o = RvaToOff $nameRva; $e = $o
        while ($b[$e] -ne 0) { $e++ }
        $names += [Text.Encoding]::ASCII.GetString($b, $o, $e - $o)
        $d += 20
    }
    return $names
}
$imports = Get-PeImports $exe
$crt = $imports | Where-Object { $_ -match '^(vcruntime|msvcp|api-ms-win-crt-|ucrtbase)' }
if ($crt) { throw "MediaForm.exe imports the C runtime dynamically: $($crt -join ', ')" }

$dist = Join-Path $root "dist\win-x64"
Remove-Item $dist -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $dist | Out-Null
Copy-Item $exe $dist
Copy-Item $dll $dist
Copy-Item (Join-Path $root "LICENSE") (Join-Path $dist "LICENSE.txt")
Copy-Item (Join-Path $root "THIRD-PARTY-NOTICES.md") $dist
$git = "C:\Program Files\Git\cmd\git.exe"
$commit = (& $git -C $root rev-parse HEAD).Trim()
$commitDate = (& $git -C $root show -s --format=%cI HEAD).Trim()
$dirty = [bool](& $git -C $root status --porcelain --untracked-files=no)
$info = [ordered]@{
    product = "MediaForm"
    version = $version
    commit = $commit
    commitDate = $commitDate
    dirty = $dirty
    rustc = (& rustc --version).Trim()
    engine = [ordered]@{ name = $lock.name; mpv = $lock.mpvVersion; commit = $lock.mpvCommit; dllSha256 = $lock.dll.sha256 }
    imports = $imports
}
$info | ConvertTo-Json -Depth 4 | Set-Content (Join-Path $dist "build-info.json") -Encoding utf8NoBOM

# The program loads the engine from its own folder and starts a core.
$p = Start-Process (Join-Path $dist "MediaForm.exe") -ArgumentList "--self-check" -Wait -PassThru -WindowStyle Hidden
if ($p.ExitCode -ne 0) { throw "MediaForm.exe --self-check failed with exit code $($p.ExitCode)" }

$exeMB = [math]::Round((Get-Item (Join-Path $dist "MediaForm.exe")).Length / 1MB, 2)
"dist\win-x64 ready: MediaForm.exe $exeMB MB (budget B14 1.5 MB), version $version, commit $($commit.Substring(0, 10))$(if ($dirty) { ' (dirty)' })"
if ($Zip) {
    $zipPath = Join-Path $root "dist\MediaForm-$version-windows-x64.zip"
    Remove-Item $zipPath -ErrorAction SilentlyContinue
    Compress-Archive -Path (Join-Path $dist "*") -DestinationPath $zipPath -CompressionLevel Optimal
    "zip: $zipPath ($([math]::Round((Get-Item $zipPath).Length / 1MB, 1)) MB)"
}
