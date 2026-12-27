<#
.SYNOPSIS
Off-screen screenshots of MediaForm for visual review (plans/02-ui.md §11). Launches the development
instance "ui" off-screen, drives it with posted messages, and saves PrintWindow captures.

.EXAMPLE
pwsh -File tools\probe\shots.ps1 -Clip tools\corpus\out\perf\perf-1080p30-h264.mp4 -Steps "wait:2;shot:playing;move:640,600;wait:0.4;shot:bars;key:32;wait:0.5;shot:paused"
#>
[CmdletBinding()]
param(
    [string]$Clip = "",
    [string]$Steps = "wait:2;shot:start",
    [int]$Width = 1280,
    [int]$Height = 760,
    [string]$Dpi = "",
    [string]$Name = "ui",
    [string]$OutDir = "",
    [switch]$Keep
)
$ErrorActionPreference = "Stop"
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
if (-not $OutDir) { $OutDir = Join-Path $root "scoreboard\local\shots" }
New-Item -ItemType Directory -Force $OutDir | Out-Null
Add-Type -Path (Join-Path $PSScriptRoot "WinProbe.cs") -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Private.Windows.GdiPlus, System.Private.Windows.Core, System.Runtime.InteropServices, System.Runtime, System.Collections
$exe = Join-Path (& (Join-Path $root "scripts\build-dir.ps1")) "release\MediaForm.exe"
$env:MEDIAFORM_DEV = $Name
$env:MEDIAFORM_DEV_OFFSCREEN = "1"
$env:MEDIAFORM_ENGINE_DIR = Join-Path $root "engine\bin"
if ($Dpi) { $env:MEDIAFORM_DEV_DPI = $Dpi }
$data = Join-Path $env:APPDATA "MediaForm.$Name"
Remove-Item (Join-Path $data "watch_later") -Recurse -Force -ErrorAction SilentlyContinue
$args2 = @(); if ($Clip) { $args2 += "`"$((Resolve-Path $Clip).Path)`"" }
$proc = if ($args2.Count) { Start-Process $exe -ArgumentList $args2 -PassThru } else { Start-Process $exe -PassThru }
function Post($h, [uint32]$msg, [long]$wp, [long]$lp) { [WinProbe]::PostMessageW($h, $msg, [IntPtr]$wp, [IntPtr]$lp) | Out-Null }
try {
    $h = [IntPtr]::Zero
    for ($i = 0; $i -lt 100 -and $h -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 100; $h = [WinProbe]::FindByProcess([uint32]$proc.Id) }
    if ($h -eq [IntPtr]::Zero) { for ($i = 0; $i -lt 50 -and $h -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 100; $h = $proc.MainWindowHandle } }
    if ($h -eq [IntPtr]::Zero) { throw "window not found" }
    [WinProbe]::Resize($h, [WinProbe]::OffscreenX(), [WinProbe]::OffscreenY(), $Width, $Height)
    foreach ($step in ($Steps -split ';')) {
        $kv = $step -split ':', 2; $op = $kv[0]; $arg = if ($kv.Count -gt 1) { $kv[1] } else { "" }
        switch ($op) {
            "wait" { Start-Sleep -Milliseconds ([int]([double]$arg * 1000)) }
            "shot" { $b = [WinProbe]::CapturePrint($h); $p = Join-Path $OutDir "$arg.png"; $b.Save($p); "saved $p" }
            "move" { $xy = $arg -split ','; Post $h 0x0200 0 (([int]$xy[1] -shl 16) -bor ([int]$xy[0] -band 0xffff)) }
            "click" { $xy = $arg -split ','; $lp = (([int]$xy[1] -shl 16) -bor ([int]$xy[0] -band 0xffff)); Post $h 0x0200 0 $lp; Post $h 0x0201 1 $lp; Start-Sleep -Milliseconds 60; Post $h 0x0202 0 $lp }
            "rclick" { $xy = $arg -split ','; $lp = (([int]$xy[1] -shl 16) -bor ([int]$xy[0] -band 0xffff)); Post $h 0x0204 2 $lp; Post $h 0x0205 0 $lp }
            "key" { [WinProbe]::Key($h, [int]$arg) }
            "size" { $wh = $arg -split ','; [WinProbe]::Resize($h, [WinProbe]::OffscreenX(), [WinProbe]::OffscreenY(), [int]$wh[0], [int]$wh[1]) }
            "dump" { [WinProbe]::Dump($h) | Out-Null; Get-Content (Join-Path $data "state.json") -Raw | ConvertFrom-Json | Select-Object phase, paused, mode, bars_visible, flyout, sheet, toast, tooltip, hover, focus, volume, failed | Format-List | Out-String -Width 200 }
        }
    }
}
finally {
    if (-not $Keep) { if (-not $proc.HasExited) { $proc.CloseMainWindow() | Out-Null; if (-not $proc.WaitForExit(5000)) { $proc.Kill() } } }
}
