<#
.SYNOPSIS
Gate G6.3: MediaForm's start-up and playing cost on its own engine against the prebuilt (plans/04-quality.md §6, M6).

.DESCRIPTION
The same MediaForm.exe runs with each engine folder in turn (MEDIAFORM_ENGINE_DIR), off-screen and silent:
- start-up: one warm-up and -Runs alternating first-frame measurements each (mfcheck firstframe), median compared;
- playing: 1080p30 H.264 with GPU decoding, CPU and private working set over -SteadySeconds after a warm-up, -Rounds
  alternating rounds each (measure-app.ps1), medians compared: one round taken during other load on the PC (a video playing elsewhere, Explorer busy) cannot decide the verdict (DEC-049).
Passes when neither is worse than the prebuilt by more than 5 %. Prints one line per measure and a verdict.

.EXAMPLE
tools\measure\compare-engines.ps1 -Own engine\build\out
(the prebuilt is fetched into engine\prebuilt by scripts\fetch-engine.ps1 -Lock engine\engine.prebuilt.lock.json -Bin engine\prebuilt)
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Own,
    [string]$Prebuilt = "",
    [int]$Runs = 10,
    [int]$Rounds = 10,
    [int]$SteadySeconds = 30
)
$ErrorActionPreference = "Stop"
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
if (-not $Prebuilt) { $Prebuilt = Join-Path $root "engine\prebuilt" }
$engines = [ordered]@{ prebuilt = (Resolve-Path $Prebuilt).Path; own = (Resolve-Path $Own).Path }
$build = & (Join-Path $root "scripts\build-dir.ps1")
$mfcheck = Join-Path $build "release\mfcheck.exe"
$mf = Join-Path $build "release\MediaForm.exe"
$perf = Join-Path $root "tools\corpus\out\perf"
$magenta = Join-Path $perf "startup-magenta-1080p30-h264.mp4"
$play1080 = Join-Path $perf "perf-1080p30-h264.mp4"
Add-Type -Path (Join-Path $root "tools\probe\WinProbe.cs") -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Private.Windows.GdiPlus, System.Private.Windows.Core, System.Runtime.InteropServices, System.Runtime, System.Collections
$scratch = Join-Path ([IO.Path]::GetTempPath()) "mediaform-compare-engines"
New-Item -ItemType Directory -Force $scratch | Out-Null

foreach ($k in $engines.Keys) { "{0,-9} {1} ({2:N1} MB)" -f $k, $engines[$k], ((Get-Item (Join-Path $engines[$k] "libmpv-2.dll")).Length / 1MB) }

$first = @{ prebuilt = [System.Collections.Generic.List[double]]::new(); own = [System.Collections.Generic.List[double]]::new() }
for ($r = -1; $r -lt $Runs; $r++) {
    $order = if ($r % 2 -eq 0) { @("prebuilt", "own") } else { @("own", "prebuilt") }
    foreach ($k in $order) {
        $line = & $mfcheck firstframe --runs 1 --env MEDIAFORM_DEV=bench --env MEDIAFORM_DEV_OFFSCREEN=1 --env "MEDIAFORM_ENGINE_DIR=$($engines[$k])" -- $mf $magenta | Select-String "first_frame_ms=([0-9.]+)"
        if ($r -ge 0 -and $line) { $first[$k].Add([double]$line.Matches[0].Groups[1].Value) }
    }
}
function Get-Median($v) { $s = @($v | Sort-Object); if ($s.Count) { $s[[int][math]::Floor($s.Count / 2)] } else { [double]::NaN } }

$cpu = @{ prebuilt = [System.Collections.Generic.List[double]]::new(); own = [System.Collections.Generic.List[double]]::new() }
$ws = @{ prebuilt = [System.Collections.Generic.List[double]]::new(); own = [System.Collections.Generic.List[double]]::new() }
for ($r = 0; $r -lt $Rounds; $r++) {
    $order = if ($r % 2 -eq 0) { @("prebuilt", "own") } else { @("own", "prebuilt") }
    foreach ($k in $order) {
        $psi = New-Object System.Diagnostics.ProcessStartInfo $mf
        $psi.ArgumentList.Add($play1080)
        $psi.Environment["MEDIAFORM_DEV"] = "bench"
        $psi.Environment["MEDIAFORM_DEV_OFFSCREEN"] = "1"
        $psi.Environment["MEDIAFORM_ENGINE_DIR"] = $engines[$k]
        $psi.UseShellExecute = $false
        $proc = [System.Diagnostics.Process]::Start($psi)
        try {
            $until = (Get-Date).AddSeconds(4)
            while ((Get-Date) -lt $until) { [WinProbe]::MoveProcessOffscreen([uint32]$proc.Id) | Out-Null; Start-Sleep -Milliseconds 2 }
            $file = Join-Path $scratch "steady-$k-$r.jsonl"
            Remove-Item $file -ErrorAction SilentlyContinue
            & pwsh -NoProfile -File (Join-Path $PSScriptRoot "measure-app.ps1") -AttachPid $proc.Id -Mode steady -Runs 1 -WarmupSeconds 4 -Seconds $SteadySeconds -Width 1280 -Height 720 -OutFile $file | Out-Null
            $row = Get-Content $file | Select-Object -Last 1 | ConvertFrom-Json
            $cpu[$k].Add([double]$row.CpuMsPerSec); $ws[$k].Add([double]$row.PrivateWorkingSetMB)
        } finally {
            if (-not $proc.HasExited) { $proc.CloseMainWindow() | Out-Null; if (-not $proc.WaitForExit(5000)) { $proc.Kill() } }
            Start-Sleep -Seconds 2
        }
    }
}

$fP = Get-Median $first.prebuilt; $fO = Get-Median $first.own
$cP = Get-Median $cpu.prebuilt; $cO = Get-Median $cpu.own
$wP = Get-Median $ws.prebuilt; $wO = Get-Median $ws.own
"first frame median: prebuilt {0:N1} ms, own {1:N1} ms ({2:+0.0;-0.0}%) (n={3})" -f $fP, $fO, (100 * ($fO / $fP - 1)), $first.own.Count
"playing 1080p30 CPU median: prebuilt {0:N2} ms/s, own {1:N2} ms/s ({2:+0.0;-0.0}%) (rounds={3}; prebuilt {4}; own {5})" -f $cP, $cO, (100 * ($cO / $cP - 1)), $cpu.own.Count, (($cpu.prebuilt | ForEach-Object { "{0:N1}" -f $_ }) -join " "), (($cpu.own | ForEach-Object { "{0:N1}" -f $_ }) -join " ")
"playing 1080p30 private working set: prebuilt {0:N1} MB, own {1:N1} MB" -f $wP, $wO
$ok = ($fO -le 1.05 * $fP) -and ($cO -le 1.05 * $cP)
"{0} G6.3 cost: start-up and playing not worse than the prebuilt by more than 5 %" -f $(if ($ok) { "PASS" } else { "FAIL" })
if ($ok) { exit 0 } else { exit 1 }
