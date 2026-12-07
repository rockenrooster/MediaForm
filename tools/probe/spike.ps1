<#
.SYNOPSIS
M0.3 video-path spike checks (gate G0.3): plays a clip in a development instance, captures the
window two ways, reads the dropped-frame counters, then runs a resize and fullscreen storm.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Clip,
    [int]$Seconds = 60,
    [string]$Exe = "",
    [string]$OutDir = "",
    [switch]$Storm
)
$ErrorActionPreference = "Stop"
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
if (-not $Exe) { $Exe = Join-Path $root "target\release\MediaForm.exe" }
if (-not $OutDir) { $OutDir = Join-Path $root "scoreboard\local\spike" }
New-Item -ItemType Directory -Force $OutDir | Out-Null
Add-Type -Path (Join-Path $PSScriptRoot "WinProbe.cs") -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Private.Windows.GdiPlus, System.Private.Windows.Core, System.Runtime.InteropServices, System.Runtime, System.Collections

$name = "spike"
$env:MEDIAFORM_DEV = $name
$env:MEDIAFORM_ENGINE_DIR = Join-Path $root "engine\bin"
$data = Join-Path $env:APPDATA "MediaForm.$name"
Remove-Item (Join-Path $data "state.json") -ErrorAction SilentlyContinue
Remove-Item (Join-Path $data "watch_later") -Recurse -Force -ErrorAction SilentlyContinue
$proc = Start-Process $Exe -ArgumentList "`"$Clip`"" -PassThru
try {
    $h = [IntPtr]::Zero
    for ($i = 0; $i -lt 100 -and $h -eq [IntPtr]::Zero; $i++) { Start-Sleep -Milliseconds 100; $h = [WinProbe]::Find("MediaForm ($name)") }
    if ($h -eq [IntPtr]::Zero) { throw "window not found" }
    [WinProbe]::Resize($h, 100, 100, 1280, 760)
    [WinProbe]::SetForegroundWindow($h) | Out-Null
    Start-Sleep -Seconds 3
    $a = [WinProbe]::CapturePrint($h); $a.Save((Join-Path $OutDir "print.png")); "PrintWindow:  " + [WinProbe]::Stats($a)
    $b = [WinProbe]::CaptureScreen($h); $b.Save((Join-Path $OutDir "screen.png")); "Screen copy:  " + [WinProbe]::Stats($b)

    $deadline = (Get-Date).AddSeconds($Seconds - 3)
    while ((Get-Date) -lt $deadline) { Start-Sleep -Seconds 1 }
    [WinProbe]::Dump($h) | Out-Null
    $state = Get-Content (Join-Path $data "state.json") -Raw | ConvertFrom-Json
    "after {0}s: frames presented={1} counters={2}" -f $Seconds, $state.video_frames_presented, ($state.counters | ConvertTo-Json -Compress)

    if ($Storm) {
        $before = $state.counters.'frame-drop-count'
        for ($i = 0; $i -lt 50; $i++) {
            $w = 640 + (($i * 97) % 1100); $hh = 360 + (($i * 53) % 600)
            [WinProbe]::Resize($h, 80 + ($i % 7) * 10, 80, $w, $hh); Start-Sleep -Milliseconds 60
        }
        [WinProbe]::Resize($h, 100, 100, 1280, 760); Start-Sleep -Milliseconds 500
        for ($i = 0; $i -lt 20; $i++) { [WinProbe]::Key($h, 0x7A); Start-Sleep -Milliseconds 400 }
        Start-Sleep -Seconds 1
        [WinProbe]::SetForegroundWindow($h) | Out-Null
        Start-Sleep -Milliseconds 500
        $c = [WinProbe]::CaptureScreen($h); $c.Save((Join-Path $OutDir "after-storm.png")); "After storm:  " + [WinProbe]::Stats($c)
        [WinProbe]::Dump($h) | Out-Null
        $state = Get-Content (Join-Path $data "state.json") -Raw | ConvertFrom-Json
        "after storm: frames presented={0} fullscreen={1} client={2} counters={3}" -f $state.video_frames_presented, $state.fullscreen, ($state.client -join 'x'), ($state.counters | ConvertTo-Json -Compress)
    }
    Get-Content (Join-Path $data "dev-timing.log") -ErrorAction SilentlyContinue | Select-Object -Last 1
}
finally {
    if (-not $proc.HasExited) { $proc.CloseMainWindow() | Out-Null; if (-not $proc.WaitForExit(5000)) { $proc.Kill() } }
    "exit code: $($proc.ExitCode)"
}
