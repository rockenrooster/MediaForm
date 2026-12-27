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
$mfcheck = Join-Path (& (Join-Path $PSScriptRoot "build-dir.ps1")) "release\mfcheck.exe"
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
        # A GUI program: waited for explicitly, its output collected from a file.
        $scP = Start-Process (Join-Path $d "MediaForm.exe") -ArgumentList "--self-check" -Wait -PassThru -WindowStyle Hidden -RedirectStandardOutput (Join-Path $work "$case.txt")
        $sc = "$(Get-Content (Join-Path $work "$case.txt") -Raw -ErrorAction SilentlyContinue)".Trim()
        $scOk = $scP.ExitCode -ne 0 -and $sc -match 'libmpv-2\.dll'
        $pr = Start-App $d -Arguments @($clip)
        $st = $null
        $shown = Wait-Until { $script:st = Get-State $pr; $script:st -and $script:st.failed } 15
        $closed = Close-App $pr
        Report "engine $case" (V ($scOk -and $shown -and $closed -and $pr.ExitCode -eq 0)) ("--self-check: '{0}'; the window says: '{1}'; closed cleanly: {2} (exit {3})" -f $sc, $(if ($script:st) { $script:st.failed } else { "nothing" }), $closed, $pr.ExitCode)
    }
    # Too old: a stand-in DLL that exports every function the loader looks for and reports client API 1.0. It is
    # never called beyond the version, so its functions are empty. Built from source here with the pinned rustc.
    Clear-Data
    $d = New-Copy "engine-too-old"
    $syms = [regex]::Matches((Get-Content (Join-Path $root "crates\mf-engine\src\sys.rs") -Raw), '"(mpv_[a-z0-9_]+)"') | ForEach-Object { $_.Groups[1].Value } | Select-Object -Unique
    $src = Join-Path $work "old-engine.rs"
    $body = @("// A stand-in for an old libmpv: client API 1.0. Test only (scripts\test-robustness.ps1).")
    foreach ($s in $syms) {
        if ($s -eq "mpv_client_api_version") { $body += "#[no_mangle] pub extern `"C`" fn $s() -> u32 { 1 << 16 }" }
        else { $body += "#[no_mangle] pub extern `"C`" fn $s() -> usize { 0 }" }
    }
    Set-Content $src -Value ($body -join "`n") -Encoding utf8NoBOM
    Remove-Item (Join-Path $d "libmpv-2.dll")
    Push-Location $root
    try { & rustc --edition 2021 --crate-type cdylib -C opt-level=1 -C target-feature=+crt-static -o (Join-Path $d "libmpv-2.dll") $src 2>&1 | Out-Null } finally { Pop-Location }
    $scP = Start-Process (Join-Path $d "MediaForm.exe") -ArgumentList "--self-check" -Wait -PassThru -WindowStyle Hidden -RedirectStandardOutput (Join-Path $work "old.txt")
    $sc = (Get-Content (Join-Path $work "old.txt") -Raw -ErrorAction SilentlyContinue)
    $pr = Start-App $d -Arguments @($clip)
    $script:st = $null
    $shown = Wait-Until { $script:st = Get-State $pr; $script:st -and $script:st.failed } 15
    $closed = Close-App $pr
    $ok = $scP.ExitCode -ne 0 -and "$sc" -match 'too old' -and $shown -and "$($script:st.failed)" -match 'too old' -and $closed
    Report "engine too old" (V $ok) ("--self-check exit {0}: '{1}'; the window says: '{2}'; closed cleanly: {3}" -f $scP.ExitCode, "$sc".Trim(), $(if ($script:st) { $script:st.failed } else { "nothing" }), $closed)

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

    # 9. Closing while a slow source loads: a local named pipe stands in for a stalled network share (nothing leaves
    # the PC). It sends the first 64 KB of a clip, then stalls; MediaForm opens the pipe as a file and is closed while
    # it waits. The window must go at once and the process end within 3 s.
    Clear-Data
    $pipeName = "mediaform-slow-$PID.mp4" # Without a file type it would first be looked at as a folder.
    $bytes = [IO.File]::ReadAllBytes((Join-Path $root "tools\corpus\out\perf\perf-1080p30-h264.mp4"))
    $server = Start-ThreadJob -ArgumentList $pipeName, $bytes -ScriptBlock {
        param($name, $data)
        $s = [System.IO.Pipes.NamedPipeServerStream]::new($name, "Out")
        $s.WaitForConnection()
        try { $s.Write($data, 0, 65536); $s.Flush(); Start-Sleep -Seconds 40 } catch {} finally { $s.Dispose() }
    }
    Start-Sleep -Milliseconds 500
    $pr = Start-App $dist -Arguments @("\\.\pipe\$pipeName")
    $loading = Wait-Until { $s = Get-State $pr; $s -and $s.phase -eq "Loading" } 10
    Start-Sleep -Seconds 1
    $t0 = Get-Date
    $h = [WinProbe]::FindByProcess([uint32]$pr.Id)
    [WinProbe]::PostMessageW($h, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) | Out-Null # WM_CLOSE
    $gone = Wait-Until { -not [WinProbe]::IsWindowVisible($h) } 3
    $windowMs = ((Get-Date) - $t0).TotalMilliseconds
    $ended = $pr.WaitForExit(3000)
    $exitMs = ((Get-Date) - $t0).TotalMilliseconds
    if (-not $ended) { $pr.Kill() }
    Stop-Job $server -ErrorAction SilentlyContinue; Remove-Job $server -Force -ErrorAction SilentlyContinue
    Report "closing while a slow source loads" (V ($loading -and $gone -and $ended)) ("was loading: {0}; window gone after {1:N0} ms; process ended within 3 s: {2} ({3:N0} ms)" -f $loading, $windowMs, $ended, $exitMs)

    # 5 (in part). The source goes away while playing: the pipe sends the first 4 MB of a clip at full speed, then
    # closes. Playback must end on its own and the window keep answering; a pulled drive (a read error rather than
    # the end of the data) still needs a person.
    Clear-Data
    $pipeName = "mediaform-gone-$PID.mkv"
    # Matroska streams without seeking (an MP4's index may sit at its end, which a pipe cannot reach).
    $mkv = [IO.File]::OpenRead((Join-Path $root "tools\corpus\out\perf\perf-2160p60-hevc10.mkv"))
    $part = [byte[]]::new(4MB); [void]$mkv.Read($part, 0, $part.Length); $mkv.Dispose()
    $server = Start-ThreadJob -ArgumentList $pipeName, $part -ScriptBlock {
        param($name, $data)
        $s = [System.IO.Pipes.NamedPipeServerStream]::new($name, "Out")
        $s.WaitForConnection()
        try { $s.Write($data, 0, 4MB); $s.Flush() } catch {} finally { $s.Dispose() }
    }
    Start-Sleep -Milliseconds 500
    $pr = Start-App $dist -Arguments @("\\.\pipe\$pipeName")
    $played = Wait-Until { $s = Get-State $pr; $s -and $s.phase -eq "Playing" } 10
    $ended = Wait-Until { $s = Get-State $pr; $s -and $s.phase -in "Ended", "Error" } 30
    $answers = $null -ne (Get-State $pr)
    $closed = Close-App $pr
    Remove-Job $server -Force -ErrorAction SilentlyContinue
    Report "source gone while playing (pipe closed)" (V ($played -and $ended -and $answers -and $closed)) ("played: {0}; playback ended on its own: {1}; window still answering: {2}; closed cleanly: {3}" -f $played, $ended, $answers, $closed)

    # 4. Settings unreadable or from a newer version: interface cases 23 and 35.
    $env:MEDIAFORM_ENGINE_DIR = Join-Path $root "engine\bin"
    $u = & $mfcheck ui run (Join-Path $root "tests\ui\23-corrupt-settings.json") (Join-Path $root "tests\ui\35-newer-settings.json") 2>&1 | ForEach-Object { "$_" }
    Report "settings unreadable or newer" (V ($LASTEXITCODE -eq 0)) (($u | Select-String '^ui: ').Line)

    # 5. The video device lost while playing, paused, on a file without sound and in an empty window, simulated by the
    # render thread itself (DEC-056): interface cases 49 and 50.
    $u = & $mfcheck ui run (Join-Path $root "tests\ui\49-device-loss.json") (Join-Path $root "tests\ui\50-device-loss-empty.json") 2>&1 | ForEach-Object { "$_" }
    Report "video device lost (simulated)" (V ($LASTEXITCODE -eq 0)) (($u | Select-String '^ui: ').Line)

    foreach ($row in @(
            "GPU driver restarted while playing (a real one): needs a driver reset (TDR), which an unprivileged test cannot cause; the recovery itself passes simulated (row above)",
            "file deleted or drive removed while playing: the engine holds the file open without delete sharing, so a test cannot delete it; a USB drive pulled by hand",
            "monitor unplugged while fullscreen: needs the cable",
            "sleep and resume, lock and unlock, remote desktop: would interrupt the owner's session")) {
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
