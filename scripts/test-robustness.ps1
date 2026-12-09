<#
.SYNOPSIS
Exercises the robustness rows of plans/03-platform-release.md §12 that can run off-screen (gate G7.6), and lists the
ones that need a person.

.DESCRIPTION
Works on a copy of dist\win-x64 (run scripts\build.ps1 first) in a temporary folder, as the off-screen, silent
development instance "robust":
- the engine DLL missing, then truncated: --self-check names it and fails; the window shows the failure sentence
  and closes cleanly;
- no usable GPU (MEDIAFORM_DEV_FORCE_WARP): interface and video draw with WARP and a file plays;
- a panic (MEDIAFORM_DEV_PANIC): error.log gets the message and its location, and the process ends by itself;
- settings unreadable or from a newer version: interface cases 23 and 35.
Writes scoreboard\local\robustness.txt; exit code 1 on any failure.
#>
[CmdletBinding()]
param()
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$dist = Join-Path $root "dist\win-x64"
if (-not (Test-Path (Join-Path $dist "MediaForm.exe"))) { throw "Run scripts\build.ps1 first." }
$work = Join-Path ([IO.Path]::GetTempPath()) "mediaform-robust"
$roaming = Join-Path $env:APPDATA "MediaForm.robust"
$local = Join-Path $env:LOCALAPPDATA "MediaForm.robust"
$clip = Join-Path $root "tools\corpus\out\video\h264.mp4"
Add-Type -Path (Join-Path $root "tools\probe\WinProbe.cs") -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Private.Windows.GdiPlus, System.Private.Windows.Core, System.Runtime.InteropServices, System.Runtime, System.Collections
$results = [System.Collections.Generic.List[string]]::new()
function Report([string]$Name, [string]$Verdict, [string]$Detail) {
    $line = "{0} {1}: {2}" -f $Verdict, $Name, $Detail
    $results.Add($line)
    Write-Host $line -ForegroundColor $(switch ($Verdict) { "PASS" { "Green" } "OWNER" { "Yellow" } default { "Red" } })
}
function V([bool]$Ok) { if ($Ok) { "PASS" } else { "FAIL" } }
function Wait-Until([scriptblock]$Condition, [int]$Seconds) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) { if (& $Condition) { return $true }; Start-Sleep -Milliseconds 200 }
    return [bool](& $Condition)
}
$script:seq = 5000
function Get-State([System.Diagnostics.Process]$Pr) {
    $h = [WinProbe]::FindByProcess([uint32]$Pr.Id)
    if ($h -eq [IntPtr]::Zero) { return $null }
    $script:seq++
    [WinProbe]::SendMessageW($h, [WinProbe]::RegisterWindowMessageW("MediaForm.Dump"), [IntPtr]$script:seq, [IntPtr]::Zero) | Out-Null
    try { $s = Get-Content (Join-Path $roaming "state.json") -Raw | ConvertFrom-Json } catch { return $null }
    if ($s.seq -eq $script:seq) { $s } else { $null }
}
function Start-App([string]$Folder, [hashtable]$Extra = @{}, [string[]]$Arguments = @()) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo (Join-Path $Folder "MediaForm.exe")
    foreach ($a in $Arguments) { $psi.ArgumentList.Add($a) }
    $psi.UseShellExecute = $false
    $psi.Environment["MEDIAFORM_DEV"] = "robust"
    $psi.Environment["MEDIAFORM_DEV_OFFSCREEN"] = "1"
    $psi.Environment.Remove("MEDIAFORM_ENGINE_DIR") | Out-Null
    foreach ($k in $Extra.Keys) { $psi.Environment[$k] = $Extra[$k] }
    return [System.Diagnostics.Process]::Start($psi)
}
function Close-App([System.Diagnostics.Process]$Pr) {
    if ($Pr.HasExited) { return $true }
    $Pr.CloseMainWindow() | Out-Null
    $ok = $Pr.WaitForExit(5000)
    if (-not $ok) { $Pr.Kill(); $Pr.WaitForExit(3000) | Out-Null }
    return $ok
}
function Clear-Data { foreach ($d in $roaming, $local) { Remove-Item $d -Recurse -Force -ErrorAction SilentlyContinue } }
function New-Copy([string]$Name) {
    $d = Join-Path $work $Name
    Copy-Item $dist $d -Recurse
    return $d
}

Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $work | Out-Null
try {
    # 1. The engine missing, then truncated.
    foreach ($case in "missing", "truncated") {
        Clear-Data
        $d = New-Copy "engine-$case"
        $dll = Join-Path $d "libmpv-2.dll"
        if ($case -eq "missing") { Remove-Item $dll } else { $fs = [IO.File]::Open($dll, "Open", "ReadWrite"); try { $fs.SetLength(1MB) } finally { $fs.Dispose() } }
        $sc = (& (Join-Path $d "MediaForm.exe") --self-check 2>&1 | Out-String).Trim()
        $scOk = $LASTEXITCODE -ne 0 -and $sc -match 'libmpv-2\.dll'
        $pr = Start-App $d -Arguments @($clip)
        $st = $null
        $shown = Wait-Until { $script:st = Get-State $pr; $script:st -and $script:st.failed } 15
        $closed = Close-App $pr
        Report "engine $case" (V ($scOk -and $shown -and $closed -and $pr.ExitCode -eq 0)) ("--self-check: '{0}'; the window says: '{1}'; closed cleanly: {2} (exit {3})" -f $sc, $(if ($script:st) { $script:st.failed } else { "nothing" }), $closed, $pr.ExitCode)
    }
    Report "engine too old" "OWNER" "needs an engine build older than client API 2.7; the loader refuses one with a sentence naming the file and both versions (mf-engine loader.rs)"

    # 2. No usable GPU: WARP for the interface and the video.
    Clear-Data
    $d = New-Copy "warp"
    $pr = Start-App $d -Extra @{ MEDIAFORM_DEV_FORCE_WARP = "1" } -Arguments @($clip)
    # The engine's own clock (the interface's position is refreshed only while the bars show).
    $played = Wait-Until { $s = Get-State $pr; $s -and $s.phase -eq "Playing" -and [double]$s.counters.'time-pos' -gt 0.5 } 20
    Close-App $pr | Out-Null
    $log = Get-Content (Join-Path $roaming "logs\mediaform.log") -Raw -ErrorAction SilentlyContinue
    $uiWarp = $log -match 'interface: drawing with WARP'; $videoWarp = $log -match '\(WARP\)'
    Report "no hardware device" (V ($played -and $uiWarp -and $videoWarp)) "played: $played; interface on WARP: $uiWarp; video on WARP: $videoWarp"

    # 8. A panic: error.log gets the message and the place; the process ends by itself.
    Clear-Data
    $d = New-Copy "panic"
    $pr = Start-App $d -Extra @{ MEDIAFORM_DEV_PANIC = "1" }
    $ended = $pr.WaitForExit(10000)
    if (-not $ended) { $pr.Kill() }
    $err = Get-Content (Join-Path $roaming "logs\error.log") -Raw -ErrorAction SilentlyContinue
    $logged = $err -match '(?s)panic:.*MEDIAFORM_DEV_PANIC' -and $err -match 'app\.rs:\d+'
    Report "panic" (V ($ended -and $logged)) ("ended by itself: {0} (exit 0x{1:X8}); error.log: {2}" -f $ended, $(if ($ended) { $pr.ExitCode } else { 0 }), $(if ($err) { $err.Trim() } else { "empty" }))
    Report "panic message box" "OWNER" "an on-screen instance shows where error.log is; off-screen runs only log (to keep the desktop untouched)"

    # 4. Settings unreadable or from a newer version: interface cases 23 and 35.
    $env:MEDIAFORM_ENGINE_DIR = Join-Path $root "engine\bin"
    $u = & (Join-Path $root "target\release\mfcheck.exe") ui run (Join-Path $root "tests\ui\23-corrupt-settings.json") (Join-Path $root "tests\ui\35-newer-settings.json") 2>&1 | ForEach-Object { "$_" }
    Report "settings unreadable or newer" (V ($LASTEXITCODE -eq 0)) (($u | Select-String '^ui: ').Line)

    foreach ($row in @(
            "GPU driver restarted while playing: needs a driver reset (TDR), which an unprivileged test cannot cause",
            "file deleted or drive removed while playing: the engine holds the file open without delete sharing, so a test cannot delete it; a USB drive pulled by hand",
            "monitor unplugged while fullscreen: needs the cable",
            "sleep and resume, lock and unlock, remote desktop: would interrupt the owner's session",
            "closing while loading a slow network file: needs a slow network share")) {
        Report ($row.Split(':')[0]) "OWNER" ($row.Substring($row.IndexOf(':') + 2))
    }
}
finally {
    Clear-Data
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
$out = Join-Path $root "scoreboard\local\robustness.txt"
New-Item -ItemType Directory -Force (Split-Path $out) | Out-Null
$results | Set-Content $out -Encoding utf8NoBOM
$failed = @($results | Where-Object { $_ -like "FAIL*" }).Count
$owner = @($results | Where-Object { $_ -like "OWNER*" }).Count
Write-Host "robustness: $($results.Count - $failed - $owner) passed, $failed failed, $owner for the owner"
if ($failed -gt 0) { exit 1 }
