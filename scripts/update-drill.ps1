<#
.SYNOPSIS
The update drill (plans/03-platform-release.md §11, gate G7.1): the eight scenarios, end to end, against a local
stand-in for the release host.

.DESCRIPTION
- Builds version N (VERSION) and N+1 (fourth part plus one) and an installer for each with Inno Setup.
- Signs the manifests with a throwaway RSA key made in memory for this run, and a second one for "signed with another
  key". Only the public half is written, to the drill's temporary folder; the owner's signing key is never read or
  made (DEC-027).
- Installs N silently into a temporary folder and runs every copy as the development instance "drill", off-screen and
  silent, pointed at the local host (`mfcheck update-host`). The installers are built with /DDrill: an AppId of their
  own, no shortcuts, no file-type steps, so an installed MediaForm is never touched (DEC-067); the drill checks that.
- Uninstalls and deletes everything it made, also when a scenario fails.
Prints one PASS/FAIL line per scenario and writes them to scoreboard\local\update-drill.txt. Exit code 1 on any
failure.
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [int]$Port = 8123
)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
# The drill's installers have an AppId of their own (installer\MediaForm.iss, /DDrill; DEC-067).
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{5928F6A1-AF9F-4AEA-A384-9332ADB9C898}_is1"
# An installed MediaForm must come out of the drill as it went in: its uninstall entry, its Start-menu shortcut and the
# file-type registration.
function Get-InstalledState {
    $k = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{7C526CFF-4677-4054-BDC4-4DCDFF987AC8}_is1"
    $lnk = Join-Path ([Environment]::GetFolderPath("Programs")) "MediaForm.lnk"
    $reg = "HKCU:\Software\MediaForm"
    @(
        $(if (Test-Path $k) { "entry " + (Get-ItemProperty $k).DisplayVersion } else { "no entry" }),
        $(if (Test-Path $lnk) { "shortcut " + (Get-FileHash $lnk).Hash.Substring(0, 12) } else { "no shortcut" }),
        # The registered program's path holds the user's profile folder: only a digest of it is reported.
        $(if (Test-Path $reg) { "file types " + (Get-FileHash -InputStream ([IO.MemoryStream]::new([Text.Encoding]::UTF8.GetBytes([string](Get-ItemProperty $reg).RegisteredExe)))).Hash.Substring(0, 12) } else { "no file types" })
    ) -join "; "
}
$installedBefore = Get-InstalledState
$work = Join-Path ([IO.Path]::GetTempPath()) "mediaform-drill"
$hostRoot = Join-Path $work "host"
$appDir = Join-Path $work "app"
$hostLog = Join-Path $work "host.log"
$pubKey = Join-Path $work "drill-public.pem"
$roaming = Join-Path $env:APPDATA "MediaForm.drill"
$local = Join-Path $env:LOCALAPPDATA "MediaForm.drill"
$updates = Join-Path $roaming "updates"
$build = & (Join-Path $PSScriptRoot "build-dir.ps1")
$mfcheck = Join-Path $build "release\mfcheck.exe"
$iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 (ISCC.exe) is needed to build the installers." }
Add-Type -Path (Join-Path $root "tools\probe\WinProbe.cs") -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Private.Windows.GdiPlus, System.Private.Windows.Core, System.Runtime.InteropServices, System.Runtime, System.Collections

$versionN = (Get-Content (Join-Path $root "VERSION") -Raw).Trim()
$p = $versionN.Split('.') | ForEach-Object { [int]$_ }
$versionN1 = "$($p[0]).$($p[1]).$($p[2]).$($p[3] + 1)"
$versionOld = "0.0.0.1"
$results = [System.Collections.Generic.List[string]]::new()
function Report([string]$Name, [bool]$Ok, [string]$Detail) {
    $line = "{0} {1}: {2}" -f $(if ($Ok) { "PASS" } else { "FAIL" }), $Name, $Detail
    $results.Add($line)
    Write-Host $line -ForegroundColor $(if ($Ok) { "Green" } else { "Red" })
}

# ---- processes ----------------------------------------------------------------------------------------------------
function Get-DrillProcesses { @(Get-Process MediaForm -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($appDir, [StringComparison]::OrdinalIgnoreCase) }) }
function Stop-DrillApps {
    foreach ($pr in Get-DrillProcesses) {
        $pr.CloseMainWindow() | Out-Null
        if (-not $pr.WaitForExit(5000)) { $pr.Kill(); $pr.WaitForExit(3000) | Out-Null }
    }
}
function Wait-Until([scriptblock]$Condition, [int]$Seconds) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) { if (& $Condition) { return $true }; Start-Sleep -Milliseconds 200 }
    return [bool](& $Condition)
}
$script:seq = 1000
function Get-State([System.Diagnostics.Process]$Pr) {
    $h = [WinProbe]::FindByProcess([uint32]$Pr.Id)
    if ($h -eq [IntPtr]::Zero) { return $null }
    $script:seq++
    [WinProbe]::SendMessageW($h, [WinProbe]::RegisterWindowMessageW("MediaForm.Dump"), [IntPtr]$script:seq, [IntPtr]::Zero) | Out-Null
    $f = Join-Path $roaming "state.json"
    try { $s = Get-Content $f -Raw | ConvertFrom-Json } catch { return $null }
    if ($s.seq -eq $script:seq) { $s } else { $null }
}
function Send-Command([System.Diagnostics.Process]$Pr, [int]$Code, [long]$Arg = 0) {
    $h = [WinProbe]::FindByProcess([uint32]$Pr.Id)
    [WinProbe]::PostMessageW($h, 0x8006, [IntPtr]$Code, [IntPtr]$Arg) | Out-Null # msg::COMMAND = WM_APP + 6
}
function Start-App([string[]]$Arguments = @()) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo (Join-Path $appDir "MediaForm.exe")
    foreach ($a in $Arguments) { $psi.ArgumentList.Add($a) }
    $psi.UseShellExecute = $false
    return [System.Diagnostics.Process]::Start($psi)
}
function Invoke-UpdateNow {
    $out = & (Join-Path $appDir "MediaForm.exe") --update-now 2>&1 | ForEach-Object { "$_" }
    return [pscustomobject]@{ Exit = $LASTEXITCODE; Text = ($out -join " / ") }
}

# ---- the release host ---------------------------------------------------------------------------------------------
$script:hostProc = $null
function Start-Host([long]$Throttle = 0) {
    Stop-Host
    $a = @("update-host", "--root", $hostRoot, "--port", "$Port", "--log", $hostLog)
    if ($Throttle -gt 0) { $a += @("--throttle", "$Throttle") }
    $script:hostProc = Start-Process $mfcheck -ArgumentList $a -PassThru -WindowStyle Hidden
    if (-not (Wait-Until { try { $c = [Net.Sockets.TcpClient]::new("127.0.0.1", $Port); $c.Dispose(); $true } catch { $false } } 10)) { throw "the drill host did not start" }
}
function Stop-Host { if ($script:hostProc -and -not $script:hostProc.HasExited) { $script:hostProc.Kill(); $script:hostProc.WaitForExit(3000) | Out-Null } }
function Get-HostLines { if (Test-Path $hostLog) { @(Get-Content $hostLog) } else { @() } }

$keyGood = [System.Security.Cryptography.RSA]::Create(3072)
$keyOther = [System.Security.Cryptography.RSA]::Create(3072)
function Publish([string]$Version, [string]$Installer, [switch]$TamperManifest, [switch]$TamperInstaller, [System.Security.Cryptography.RSA]$Key = $keyGood) {
    Remove-Item $hostRoot -Recurse -Force -ErrorAction SilentlyContinue
    $tag = "v$Version"
    $base = "https://github.com/rockenrooster/MediaForm/releases/download/$tag"
    $dir = Join-Path $hostRoot "github.com\rockenrooster\MediaForm\releases\download\$tag"
    New-Item -ItemType Directory -Force $dir | Out-Null
    $setup = Join-Path $dir "MediaForm-Setup.exe"
    Copy-Item $Installer $setup
    $size = (Get-Item $setup).Length
    $sha = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLowerInvariant()
    $manifest = [ordered]@{ schemaVersion = 1; version = $Version; tag = $tag; assetName = "MediaForm-Setup.exe"; downloadUrl = "$base/MediaForm-Setup.exe"; sha256 = $sha; sizeBytes = $size; createdUtc = [DateTime]::UtcNow.ToString("o") } | ConvertTo-Json -Compress
    $mb = [Text.Encoding]::UTF8.GetBytes($manifest)
    $sig = $Key.SignData($mb, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)
    if ($TamperManifest) { $i = $manifest.IndexOf('"schemaVersion":1') + 16; $mb[$i] = [byte][char]'2' } # one byte, after signing
    [IO.File]::WriteAllBytes((Join-Path $dir "MediaForm-Setup.exe.manifest.json"), $mb)
    [IO.File]::WriteAllBytes((Join-Path $dir "MediaForm-Setup.exe.manifest.sig"), $sig)
    if ($TamperInstaller) {
        # One byte in the middle, after hashing; the size stays the same.
        $fs = [IO.File]::Open($setup, "Open", "ReadWrite"); try { $fs.Position = [long]($size / 2); $b = $fs.ReadByte(); $fs.Position = [long]($size / 2); $fs.WriteByte([byte](($b + 1) % 256)) } finally { $fs.Dispose() }
    }
    # What GitHub serves at releases/latest/download for the release marked latest (DEC-066).
    $latest = Join-Path $hostRoot "github.com\rockenrooster\MediaForm\releases\latest\download"
    New-Item -ItemType Directory -Force $latest | Out-Null
    Copy-Item (Join-Path $dir "MediaForm-Setup.exe.manifest.json"), (Join-Path $dir "MediaForm-Setup.exe.manifest.sig") $latest
}

function Clear-DrillData { foreach ($d in $roaming, $local) { Remove-Item $d -Recurse -Force -ErrorAction SilentlyContinue } }
# Explorer's host process may hold the thumbnail library while it is replaced or removed (DEC-072): a process that does.
$thumbs = Join-Path $appDir "mf_thumbs.dll"
$holders = [System.Collections.Generic.List[object]]::new()
function Test-ThumbsHeld { try { [IO.File]::Open($thumbs, "Open", "ReadWrite", "None").Dispose(); $false } catch { $true } }
function Start-ThumbsHolder {
    $holders.Add((Start-Process pwsh -ArgumentList "-NoProfile", "-Command", "`"[void][Runtime.InteropServices.NativeLibrary]::Load('$thumbs'); Start-Sleep 600`"" -PassThru -WindowStyle Hidden))
    Wait-Until { Test-ThumbsHeld } 20
}
$envNames = "MEDIAFORM_DEV", "MEDIAFORM_DEV_OFFSCREEN", "MEDIAFORM_DEV_UPDATE_URL", "MEDIAFORM_DEV_UPDATE_KEY", "MEDIAFORM_BUILD_VERSION", "MEDIAFORM_ENGINE_DIR"
$savedEnv = @{}; foreach ($n in $envNames) { $savedEnv[$n] = [Environment]::GetEnvironmentVariable($n) }

Push-Location $root
try {
    Stop-DrillApps
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $work | Out-Null
    Clear-DrillData

    # ---- builds: N from VERSION; N+1 the same files with an exe built at N+1 -------------------------------------
    if (-not $SkipBuild) {
        & (Join-Path $PSScriptRoot "build.ps1")
        if ($LASTEXITCODE -ne 0) { throw "build.ps1 failed" }
        & cargo build --release -p mf-check 2>&1 | Select-Object -Last 1 | Write-Host
    }
    $distN = Join-Path $work "dist-N"; $distN1 = Join-Path $work "dist-N1"
    Copy-Item (Join-Path $root "dist\win-x64") $distN -Recurse
    Copy-Item (Join-Path $root "dist\win-x64") $distN1 -Recurse
    try {
        $env:MEDIAFORM_BUILD_VERSION = $versionN1
        & cargo build --release -p mf-app 2>&1 | Select-Object -Last 1 | Write-Host
        if ($LASTEXITCODE -ne 0) { throw "the N+1 build failed" }
        Copy-Item (Join-Path $build "release\MediaForm.exe") $distN1 -Force
    } finally {
        Remove-Item Env:MEDIAFORM_BUILD_VERSION -ErrorAction SilentlyContinue
        & cargo build --release -p mf-app 2>&1 | Select-Object -Last 1 | Write-Host
    }
    $bi = Get-Content (Join-Path $distN1 "build-info.json") -Raw | ConvertFrom-Json; $bi.version = $versionN1
    $bi | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $distN1 "build-info.json") -Encoding utf8NoBOM
    $iss = Join-Path $root "installer\MediaForm.iss"
    foreach ($b in @(@{ v = $versionN; d = $distN; o = "setup-N" }, @{ v = $versionN1; d = $distN1; o = "setup-N1" })) {
        & $iscc /Q /DDrill "/DAppVersion=$($b.v)" "/DSourceDir=$($b.d)" "/DOutputDir=$(Join-Path $work $b.o)" $iss
        if ($LASTEXITCODE -ne 0) { throw "ISCC failed for $($b.v)" }
    }
    $setupN = Join-Path $work "setup-N\MediaForm-Setup.exe"; $setupN1 = Join-Path $work "setup-N1\MediaForm-Setup.exe"
    [IO.File]::WriteAllText($pubKey, $keyGood.ExportSubjectPublicKeyInfoPem())

    # ---- every copy from here on is the off-screen, silent development instance "drill" ---------------------------
    $env:MEDIAFORM_DEV = "drill"
    $env:MEDIAFORM_DEV_OFFSCREEN = "1"
    $env:MEDIAFORM_DEV_UPDATE_KEY = $pubKey
    Remove-Item Env:MEDIAFORM_ENGINE_DIR -ErrorAction SilentlyContinue # the installed copy uses its own engine
    $env:MEDIAFORM_DEV_UPDATE_URL = "http://127.0.0.1:$Port"
    Start-Host

    # WaitForExit, not -Wait: -Wait also waits for the MediaForm the installer starts after a silent install.
    $i = Start-Process $setupN -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/DIR=`"$appDir`"", "/MERGETASKS=`"!filetypes,!desktopicon`"" -PassThru
    $i.WaitForExit()
    if ($i.ExitCode -ne 0) { throw "installing N failed ($($i.ExitCode))" }
    Wait-Until { (Get-DrillProcesses).Count -gt 0 } 10 | Out-Null # the installer starts the app after a silent install
    Stop-DrillApps
    $v = (& (Join-Path $appDir "MediaForm.exe") --version 2>&1 | Out-String).Trim()
    if ($v -ne "MediaForm $versionN") { throw "the installed copy reports '$v'" }

    # 7. A development instance with no override makes no request.
    Remove-Item Env:MEDIAFORM_DEV_UPDATE_URL
    $before = (Get-HostLines).Count
    $r = Invoke-UpdateNow
    $pr = Start-App; Start-Sleep -Seconds 8; Stop-DrillApps
    $after = (Get-HostLines).Count
    Report "7 dev instance, no override" ($r.Exit -eq 3 -and $after -eq $before) "update-now: $($r.Text); requests to the host: $($after - $before)"
    $env:MEDIAFORM_DEV_UPDATE_URL = "http://127.0.0.1:$Port"

    # 5. An older version is not offered.
    Publish $versionOld $setupN
    $before = (Get-HostLines).Count
    $r = Invoke-UpdateNow
    $setupAsked = @(Get-HostLines | Select-Object -Skip $before | Where-Object { $_ -match 'MediaForm-Setup\.exe ->' }).Count
    Report "5 older version" ($r.Exit -eq 0 -and $r.Text -match 'can_download false' -and $setupAsked -eq 0) $r.Text

    # 2. One byte changed in the manifest.
    Publish $versionN1 $setupN1 -TamperManifest
    $before = (Get-HostLines).Count
    $r = Invoke-UpdateNow
    $setupAsked = @(Get-HostLines | Select-Object -Skip $before | Where-Object { $_ -match 'MediaForm-Setup\.exe ->' }).Count
    Report "2 manifest changed" ($r.Exit -eq 1 -and $r.Text -match 'could not be verified' -and $setupAsked -eq 0 -and -not (Test-Path (Join-Path $updates "MediaForm-Setup.exe"))) "$($r.Text); installer requests: $setupAsked"

    # 4. Signed with another key.
    Publish $versionN1 $setupN1 -Key $keyOther
    $before = (Get-HostLines).Count
    $r = Invoke-UpdateNow
    $setupAsked = @(Get-HostLines | Select-Object -Skip $before | Where-Object { $_ -match 'MediaForm-Setup\.exe ->' }).Count
    Report "4 another key" ($r.Exit -eq 1 -and $r.Text -match 'could not be verified' -and $setupAsked -eq 0) "$($r.Text); installer requests: $setupAsked"

    # 3. One byte changed in the installer: refused after hashing, nothing left behind.
    Publish $versionN1 $setupN1 -TamperInstaller
    $r = Invoke-UpdateNow
    $left = @(Get-ChildItem $updates -File -ErrorAction SilentlyContinue | Where-Object { $_.Name -like "MediaForm-Setup.exe*" }).Count
    Report "3 installer changed" ($r.Exit -eq 1 -and $r.Text -match 'does not match' -and $left -eq 0) "$($r.Text); files left in updates: $left"

    # 6. Download cut off by the process ending: the next start removes the partial file.
    Publish $versionN1 $setupN1
    Start-Host -Throttle (2MB)
    $partial = Join-Path $updates "MediaForm-Setup.exe.download"
    $pr = Start-App @("--update-now")
    $seen = Wait-Until { (Test-Path $partial) -and (Get-Item $partial).Length -gt 1MB } 30
    $pr.Kill(); $pr.WaitForExit(5000) | Out-Null
    $stayed = Test-Path $partial
    $pr = Start-App
    $gone = Wait-Until { -not (Test-Path $partial) } 10
    Stop-DrillApps
    Report "6 interrupted download" ($seen -and $stayed -and $gone) "partial file seen: $seen; left by the killed process: $stayed; removed by the next start: $gone (the retry is scenario 1)"
    Start-Host

    # 8 and 1. Settings and a resume position survive; the update installs, relaunches, and the file continues.
    $media = Join-Path $root "tools\corpus\out\ui\ten-minutes.mp4"
    $a = Join-Path $work "resume-a.mp4"; $b = Join-Path $work "playing-b.mp4"
    Copy-Item $media $a; Copy-Item $media $b
    New-Item -ItemType Directory -Force $roaming | Out-Null
    $settings = Join-Path $roaming "settings.json"
    $s0 = if (Test-Path $settings) { Get-Content $settings -Raw | ConvertFrom-Json } else { [pscustomobject]@{} }
    $s0 | Add-Member -Force volume 37
    $s0 | ConvertTo-Json -Depth 6 | Set-Content $settings -Encoding utf8NoBOM
    $pr = Start-App @($a)
    Wait-Until { $st = Get-State $pr; $st -and $st.phase -eq "Playing" } 15 | Out-Null
    Send-Command $pr 6 200000 # SEEK to 200 s
    Wait-Until { $st = Get-State $pr; $st -and $st.position -ge 199 } 10 | Out-Null
    Stop-DrillApps
    $watch = Join-Path $roaming "watch_later"
    $resumeBefore = @(Get-ChildItem $watch -File -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name)=$((Get-FileHash $_.FullName).Hash)" })
    $settingsBefore = Get-Content $settings -Raw | ConvertFrom-Json
    $pr = Start-App @($b)
    Wait-Until { $st = Get-State $pr; $st -and $st.phase -eq "Playing" } 15 | Out-Null
    Send-Command $pr 6 120000 # SEEK to 120 s
    Wait-Until { $st = Get-State $pr; $st -and $st.position -ge 119 } 10 | Out-Null
    $oldPid = $pr.Id
    $held = Start-ThumbsHolder
    $t0 = Get-Date
    Send-Command $pr 100 # msg::DEV_UPDATE_NOW: check, download, install, quit
    $relaunched = Wait-Until { @(Get-DrillProcesses | Where-Object { $_.Id -ne $oldPid }).Count -gt 0 -and $pr.HasExited } 60
    $new = Get-DrillProcesses | Where-Object { $_.Id -ne $oldPid } | Select-Object -First 1
    $state = $null
    if ($new) { Wait-Until { $script:last = Get-State $new; $script:last -and $script:last.phase -in "Playing", "Paused" -and $script:last.position -gt 0 } 20 | Out-Null; $state = $script:last }
    $seconds = ((Get-Date) - $t0).TotalSeconds
    Stop-DrillApps
    $version = (& (Join-Path $appDir "MediaForm.exe") --version 2>&1 | Out-String).Trim()
    $continued = $state -and ([string]$state.title) -eq "playing-b" -and [math]::Abs([double]$state.position - 120) -le 5
    Report "1 update N to N+1" ($relaunched -and $version -eq "MediaForm $versionN1" -and $seconds -lt 60) ("relaunched: {0}; --version: {1}; {2:N1} s from the request to the continued picture" -f $relaunched, $version, $seconds)
    # The library in the program folder is a new file, which nobody holds; then it is held again for the uninstall below.
    $fresh = (Test-Path $thumbs) -and -not (Test-ThumbsHeld) -and -not $holders[0].HasExited
    Report "9 thumbnail library in use" ($held -and $fresh -and (Start-ThumbsHolder)) "held during the update: $held; replaced all the same: $fresh"
    $resumeAfter = @(Get-ChildItem $watch -File -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Name)=$((Get-FileHash $_.FullName).Hash)" })
    $settingsAfter = Get-Content $settings -Raw | ConvertFrom-Json
    $resumeKept = @($resumeBefore | Where-Object { $resumeAfter -notcontains $_ }).Count -eq 0 -and $resumeBefore.Count -gt 0
    $settingsKept = $settingsAfter.volume -eq $settingsBefore.volume -and $settingsAfter.volume -eq 37
    Report "8 settings, resume, continue" ($resumeKept -and $settingsKept -and $continued) ("resume entries kept: {0} ({1} before); volume {2} -> {3}; continued: {4} at {5:N1} s" -f $resumeKept, $resumeBefore.Count, $settingsBefore.volume, $settingsAfter.volume, $(if ($state) { $state.title } else { "nothing" }), $(if ($state) { [double]$state.position } else { 0 }))
}
finally {
    Stop-DrillApps
    $unins = Join-Path $appDir "unins000.exe"
    if (Test-Path $unins) { Start-Process $unins -ArgumentList "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART" -Wait | Out-Null; Wait-Until { -not (Test-Path (Join-Path $appDir "MediaForm.exe")) } 15 | Out-Null }
    $thumbsLeft = Test-Path $thumbs # while a process still holds it
    foreach ($h in $holders) { if (-not $h.HasExited) { $h.Kill(); $h.WaitForExit(5000) | Out-Null } }
    Remove-Item (Join-Path ([IO.Path]::GetTempPath()) "MediaForm-thumbs-*.tmp") -Force -ErrorAction SilentlyContinue
    Stop-Host
    foreach ($n in $envNames) { [Environment]::SetEnvironmentVariable($n, $savedEnv[$n]) }
    Clear-DrillData
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    Pop-Location
}
Report "clean-up" (-not (Test-Path $uninstallKey) -and -not (Test-Path $appDir) -and -not $thumbsLeft) "thumbnail library removed while in use: $(-not $thumbsLeft); uninstall entry removed: $(-not (Test-Path $uninstallKey)); program folder removed: $(-not (Test-Path $appDir))"
$installedAfter = Get-InstalledState
Report "installed copy untouched" ($installedAfter -eq $installedBefore) "before: $installedBefore; after: $installedAfter"
$out = Join-Path $root "scoreboard\local\update-drill.txt"
New-Item -ItemType Directory -Force (Split-Path $out) | Out-Null
$results | Set-Content $out -Encoding utf8NoBOM
$failed = @($results | Where-Object { $_ -like "FAIL*" }).Count
Write-Host "update drill: $($results.Count - $failed) passed, $failed failed"
if ($failed -gt 0) { exit 1 }
