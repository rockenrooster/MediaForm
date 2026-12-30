<#
.SYNOPSIS
Builds the release program into dist\win-x64 (PLAN M7.1): MediaForm.exe, the pinned engine, notices and
build-info.json; checks that the C runtime is linked statically and that the program starts its engine; with
-Zip also writes dist\MediaForm-<version>-windows-x64.zip.

.DESCRIPTION
-Installer also builds dist\MediaForm-Setup.exe with Inno Setup 6. -Sign (implies -Installer) writes the update
manifest and its signature beside it (plans/03-platform-release.md §8-§10), with the private key from
MEDIAFORM_UPDATE_SIGNING_PRIVATE_KEY_PEM (the release workflow's secret) or keys\mediaform-update-signing.private.pem;
it fails if there is no key or if the key is not the one the build trusts (crates\mf-core\src\update\public_key.pem).
Nothing here ever creates a key.

.EXAMPLE
pwsh -File scripts\build.ps1 -Zip
pwsh -File scripts\build.ps1 -Zip -Sign
#>
[CmdletBinding()]
param([switch]$Zip, [switch]$SkipBuild, [switch]$Installer, [switch]$Sign)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$version = (Get-Content (Join-Path $root "VERSION") -Raw).Trim()
$lock = Get-Content (Join-Path $root "engine\engine.lock.json") -Raw | ConvertFrom-Json
$dll = Join-Path $root "engine\bin\libmpv-2.dll"
if (-not (Test-Path $dll)) { throw "The engine is missing: run scripts\fetch-engine.ps1 first." }
if ((Get-FileHash $dll -Algorithm SHA256).Hash.ToLowerInvariant() -ne $lock.dll.sha256) { throw "engine\bin\libmpv-2.dll does not match engine.lock.json" }

# The distributed program is built in its own target folder with the build machine's paths rewritten, so panic
# locations name `cargo\…` and `mediaform\…` instead of a user profile (plan rule 9, gate G7.5). The prefixes are
# computed here, never committed; `--config` adds them to .cargo\config.toml's flags (the static C runtime) instead
# of replacing them, as RUSTFLAGS would. The last matching prefix wins in rustc, so the most specific comes last.
$distTarget = Join-Path (& (Join-Path $PSScriptRoot "build-dir.ps1")) "dist"
if (-not $SkipBuild) {
    $env:CARGO_INCREMENTAL = "0"
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
    $remap = @("$($env:USERPROFILE)=home", "$root=mediaform", "$cargoHome=cargo") | ForEach-Object { "'--remap-path-prefix=$_'" }
    & cargo build --release -p mf-app -p mf-thumbs --target-dir $distTarget --config "target.x86_64-pc-windows-msvc.rustflags=[$($remap -join ', ')]"
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    # The JPEG XL decoder in a profile of its own, whose panics unwind to its caller (DEC-070).
    & cargo build --profile jxl -p mf-jxl --target-dir $distTarget --config "target.x86_64-pc-windows-msvc.rustflags=[$($remap -join ', ')]"
    if ($LASTEXITCODE -ne 0) { throw "cargo build of mf_jxl.dll failed" }
}
$exe = Join-Path $distTarget "release\MediaForm.exe"
$jxl = Join-Path $distTarget "jxl\mf_jxl.dll"
# Explorer's thumbnail handler (DEC-072).
$thumbs = Join-Path $distTarget "release\mf_thumbs.dll"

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
$crt = @($imports) + @(Get-PeImports $jxl) + @(Get-PeImports $thumbs) | Where-Object { $_ -match '^(vcruntime|msvcp|api-ms-win-crt-|ucrtbase)' }
if ($crt) { throw "MediaForm.exe, mf_jxl.dll or mf_thumbs.dll imports the C runtime dynamically: $($crt -join ', ')" }

# THIRD-PARTY-NOTICES.md (plans/03-platform-release.md §14): the crates linked into MediaForm.exe,
# mf_jxl.dll and mf_thumbs.dll, from cargo metadata (normal dependencies of mf-app, mf-jxl and mf-thumbs; procedural macros only run at build time and are left out), then the
# engine's section, kept by hand: it must name the locked engine. The engine's per-library notices are made by its own
# build (engine\build\package.py) and ship beside it as THIRD-PARTY-ENGINE.txt (DEC-050).
function Write-Notices([string]$path) {
    $meta = & cargo metadata --format-version 1 --locked 2>$null | ConvertFrom-Json
    if (-not $meta) { throw "cargo metadata failed" }
    $byId = @{}; foreach ($p in $meta.packages) { $byId[$p.id] = $p }
    $nodes = @{}; foreach ($n in $meta.resolve.nodes) { $nodes[$n.id] = $n }
    $isMacro = { param($p) @($p.targets | Where-Object { $_.kind -contains "proc-macro" }).Count -gt 0 }
    $seen = @{}
    $queue = [System.Collections.Generic.Queue[string]]::new()
    foreach ($ours in "mf-app", "mf-jxl", "mf-thumbs") { $queue.Enqueue(($meta.packages | Where-Object name -eq $ours).id) }
    while ($queue.Count -gt 0) {
        foreach ($d in $nodes[$queue.Dequeue()].deps) {
            $normal = @($d.dep_kinds | Where-Object { $null -eq $_.kind -and ($null -eq $_.target -or $_.target -match 'windows') }).Count -gt 0
            if ($normal -and -not $seen.ContainsKey($d.pkg) -and -not (& $isMacro $byId[$d.pkg])) { $seen[$d.pkg] = 1; $queue.Enqueue($d.pkg) }
        }
    }
    $crates = $meta.packages | Where-Object { $seen.ContainsKey($_.id) -and $_.source } | Sort-Object name, version
    $old = Get-Content $path -Raw
    $engine = $old.Substring($old.IndexOf("## The playback engine"))
    if (-not $engine.Contains($lock.name)) { throw "THIRD-PARTY-NOTICES.md's engine section does not name the locked engine $($lock.name)." }
    $lines = @("# Third-party notices", "",
        "MediaForm's own code is under the MIT licence (``LICENSE.txt``). MediaForm.exe is written in Rust and links the Rust",
        "standard library (MIT or Apache-2.0) and these crates statically, as does its JPEG XL decoder ``mf_jxl.dll``; this list",
        "is made by ``scripts\build.ps1`` from the dependency graph.", "", "| Crate | Version | Licence |", "|---|---|---|")
    $lines += $crates | ForEach-Object { "| ``$($_.name)`` | $($_.version) | $($_.license) |" }
    # The BSD licence asks for its text beside the program.
    $jxlCrate = $crates | Where-Object name -eq "jxl"
    $licence = Get-Content (Join-Path (Split-Path $jxlCrate.manifest_path) "LICENSE") -Raw
    $lines += @("", "## The JPEG XL decoder: ``mf_jxl.dll``", "",
        "``mf_jxl.dll`` is a thin layer of MediaForm's own over the ``jxl`` crates (jxl-rs, https://github.com/libjxl/jxl-rs),",
        "which are under this licence:", "", "``````text", ($licence -replace "`r", "").TrimEnd(), "``````")
    $lines += @("", $engine.TrimEnd())
    Set-Content $path -Value ($lines -join "`n") -Encoding utf8NoBOM
}
Write-Notices (Join-Path $root "THIRD-PARTY-NOTICES.md")

$dist = Join-Path $root "dist\win-x64"
Remove-Item $dist -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $dist | Out-Null
Copy-Item $exe $dist
Copy-Item $dll $dist
Copy-Item $jxl $dist
Copy-Item $thumbs $dist
Copy-Item (Join-Path $root "LICENSE") (Join-Path $dist "LICENSE.txt")
Copy-Item (Join-Path $root "THIRD-PARTY-NOTICES.md") $dist
# The engine's licence and per-library notices, when its lock lists them (the own build does; DEC-050).
$engineNotices = [ordered]@{ "LICENSE.LGPL-2.1.txt" = "LICENSE.LGPL-2.1.txt"; "THIRD-PARTY.txt" = "THIRD-PARTY-ENGINE.txt" }
foreach ($n in $engineNotices.Keys) {
    if (@($lock.notices) -notcontains $n) { continue }
    $src = Join-Path $root "engine\bin\$n"
    if (-not (Test-Path $src)) { throw "engine\bin\$n is missing: run scripts\fetch-engine.ps1" }
    Copy-Item $src (Join-Path $dist $engineNotices[$n])
}
# The shader cache a fresh install starts with (DEC-035; made by scripts\make-shader-seed.ps1).
$seed = Join-Path $root "assets\shader-cache"
if (Test-Path $seed) { Copy-Item $seed (Join-Path $dist "shader-cache") -Recurse }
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

# The program loads the engine from its own folder and starts a core, and its JPEG XL decoder decodes a picture.
$p = Start-Process (Join-Path $dist "MediaForm.exe") -ArgumentList "--self-check" -Wait -PassThru -WindowStyle Hidden
if ($p.ExitCode -ne 0) { throw "MediaForm.exe --self-check failed with exit code $($p.ExitCode)" }

# The thumbnail mode that mf_thumbs.dll uses gives the 96 x 64 test picture: 12 bytes of head and its pixels (DEC-072).
$raw = Join-Path $root "dist\thumbnail-check.bin"
$p = Start-Process (Join-Path $dist "MediaForm.exe") -ArgumentList "--thumbnail", "`"$(Join-Path $root "crates\mf-jxl\testdata\srgb.jxl")`"", "256" -Wait -PassThru -WindowStyle Hidden -RedirectStandardOutput $raw
$size = (Get-Item $raw).Length
Remove-Item $raw
if ($p.ExitCode -ne 0 -or $size -ne 12 + 96 * 64 * 4) { throw "MediaForm.exe --thumbnail failed: exit code $($p.ExitCode), $size bytes" }

$exeMB = [math]::Round((Get-Item (Join-Path $dist "MediaForm.exe")).Length / 1MB, 2)
"dist\win-x64 ready: MediaForm.exe $exeMB MB (budget B14 1.5 MB), version $version, commit $($commit.Substring(0, 10))$(if ($dirty) { ' (dirty)' })"
if ($Zip) {
    $zipPath = Join-Path $root "dist\MediaForm-$version-windows-x64.zip"
    Remove-Item $zipPath -ErrorAction SilentlyContinue
    Compress-Archive -Path (Join-Path $dist "*") -DestinationPath $zipPath -CompressionLevel Optimal
    "zip: $zipPath ($([math]::Round((Get-Item $zipPath).Length / 1MB, 1)) MB)"
}

if ($Installer -or $Sign) {
    $iscc = @((Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source, "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if (-not $iscc) { throw "Inno Setup 6 (ISCC.exe) is needed for the installer." }
    $out = Join-Path $root "dist"
    & $iscc /Q "/DAppVersion=$version" "/DSourceDir=$dist" "/DOutputDir=$out" (Join-Path $root "installer\MediaForm.iss")
    if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }
    $setup = Join-Path $out "MediaForm-Setup.exe"
    $setupHash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLowerInvariant()
    "$setupHash  MediaForm-Setup.exe" | Set-Content "$setup.sha256" -Encoding ascii
    "installer: $setup ($([math]::Round((Get-Item $setup).Length / 1MB, 1)) MB)"
}

if ($Sign) {
    $pem = $env:MEDIAFORM_UPDATE_SIGNING_PRIVATE_KEY_PEM
    $keyFile = Join-Path $root "keys\mediaform-update-signing.private.pem"
    if ([string]::IsNullOrWhiteSpace($pem) -and (Test-Path $keyFile)) { $pem = Get-Content $keyFile -Raw }
    if ([string]::IsNullOrWhiteSpace($pem)) { throw "No signing key: set MEDIAFORM_UPDATE_SIGNING_PRIVATE_KEY_PEM or put the owner's key in keys\ (scripts\new-signing-key.ps1, run once by the owner)." }
    $committed = Get-Content (Join-Path $root "crates\mf-core\src\update\public_key.pem") -Raw
    $rsa = [System.Security.Cryptography.RSA]::Create()
    try {
        $rsa.ImportFromPem($pem)
        $flat = { param($t) ($t -replace '\s', '') }
        if ((& $flat $rsa.ExportSubjectPublicKeyInfoPem()) -ne (& $flat $committed)) { throw "The signing key does not match crates\mf-core\src\update\public_key.pem: this build would reject the update." }
        $manifestPath = "$setup.manifest.json"
        $manifest = [ordered]@{
            schemaVersion = 1
            version = $version
            tag = "v$version"
            assetName = "MediaForm-Setup.exe"
            downloadUrl = "https://github.com/rockenrooster/MediaForm/releases/download/v$version/MediaForm-Setup.exe"
            sha256 = $setupHash
            sizeBytes = (Get-Item $setup).Length
            createdUtc = [DateTime]::UtcNow.ToString("o")
        } | ConvertTo-Json -Compress
        [IO.File]::WriteAllText($manifestPath, $manifest, [Text.UTF8Encoding]::new($false))
        $bytes = [IO.File]::ReadAllBytes($manifestPath)
        $signature = $rsa.SignData($bytes, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)
        [IO.File]::WriteAllBytes("$setup.manifest.sig", $signature)
        # The signature verifies with the key the build trusts.
        $check = [System.Security.Cryptography.RSA]::Create()
        try {
            $check.ImportFromPem($committed)
            if (-not $check.VerifyData($bytes, $signature, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)) { throw "The manifest signature does not verify." }
        } finally { $check.Dispose() }
    } finally { $rsa.Dispose() }
    "signed: $setup.manifest.json and .sig"
}
