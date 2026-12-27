<#
.SYNOPSIS
M0.5 baselines (plans/04-quality.md §4): start-up to first frame, steady CPU and memory while playing,
paused and idle, and disk size, for MediaForm, the mpv floor and VLC. Writes raw rows and a summary under
scoreboard\local\baselines\ and prints the medians.

.DESCRIPTION
Runs entirely off-screen and never touches an installed player: VLC runs from a portable copy in
tools\floor\vlc (settings kept in its portable\ folder), mpv from tools\floor\mpv with a portable_config\
folder and --no-config, MediaForm as the off-screen development instance "bench". Every window is kept
beyond all monitors and never activated; pictures are read with PrintWindow.
#>
[CmdletBinding()]
param(
    [int]$Runs = 10,
    [int]$SteadySeconds = 30,
    [switch]$SkipStartup,
    [switch]$SkipSteady
)
$ErrorActionPreference = "Stop"
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$out = Join-Path $root "scoreboard\local\baselines"
New-Item -ItemType Directory -Force $out | Out-Null
$perf = Join-Path $root "tools\corpus\out\perf"
$build = & (Join-Path $root "scripts\build-dir.ps1")
$mfcheck = Join-Path $build "release\mfcheck.exe"
$engine = Join-Path $root "engine\bin"
# Comparison players run as isolated copies (portable VLC, portable mpv): nothing touches the owner's settings.
# Every player decodes sound but sends it to a null output, so nothing is heard and the comparison stays fair (DEC-023).
$vlc = Join-Path $root "tools\floor\vlc\vlc.exe"
if (-not (Test-Path $vlc)) { throw "Make the portable VLC copy first: copy the VLC program folder to tools\floor\vlc and create tools\floor\vlc\portable." }
Add-Type -Path (Join-Path $root "tools\probe\WinProbe.cs") -ReferencedAssemblies System.Drawing.Common, System.Drawing.Primitives, System.Private.Windows.GdiPlus, System.Private.Windows.Core, System.Runtime.InteropServices, System.Runtime, System.Collections
$offX = [WinProbe]::OffscreenX(); $offY = [WinProbe]::OffscreenY()
$mpv = Join-Path $root "tools\floor\mpv\mpv.exe"
$mf = Join-Path $build "release\MediaForm.exe"
$magenta = Join-Path $perf "startup-magenta-1080p30-h264.mp4"
$play1080 = Join-Path $perf "perf-1080p30-h264.mp4"
if (-not (Test-Path $play1080)) {
    & ffmpeg -hide_banner -loglevel error -y -f lavfi -i "testsrc2=size=1920x1080:rate=30" -f lavfi -i "sine=frequency=440:sample_rate=48000" -t 120 -vf "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p" -c:v libx264 -preset veryfast -colorspace bt709 -color_primaries bt709 -color_trc bt709 -c:a aac -shortest $play1080
}

$players = @(
    @{ Name = "MediaForm"; Exe = $mf; Args = @(); Env = @{ MEDIAFORM_DEV = "bench"; MEDIAFORM_DEV_OFFSCREEN = "1"; MEDIAFORM_ENGINE_DIR = $engine }; Pause = "key"; IdleArgs = @() },
    @{ Name = "mpv-floor"; Exe = $mpv; Args = @("--no-config", "--hwdec=auto", "--ao=null", "--geometry=1280x720+$offX+$offY"); Env = @{}; Pause = "--pause"; IdleArgs = @("--idle=yes", "--force-window=yes") },
    @{ Name = "VLC"; Exe = $vlc; Args = @("--no-qt-privacy-ask", "--no-one-instance", "--aout=adummy"); Env = @{}; Pause = "--start-paused"; IdleArgs = @(); Away = 120 }
)
foreach ($p in $players) { $p.Version = (Get-Item $p.Exe).VersionInfo.ProductVersion }

# Every player starts through mfcheck: its first window is shown without activation and beyond every monitor, and
# is kept there for the first 4 seconds; mfcheck exits with 3 if a player ever takes the foreground, and then this
# script stops at once (no test may take the owner's mouse or keyboard). VLC's interface activates its own window
# whatever the start-up hints say, so VLC (Away) starts only after nobody has used the keyboard or mouse for that
# many seconds, and the first input while it runs stops it and this script.
function Assert-NoFocus($code, $what) {
    if ($code -eq 3) { throw "$what took the foreground window: stopped so that no measurement takes the owner's mouse or keyboard." }
}

function Get-AwayArgs($p) { if ($p.Away) { @("--away-secs", "$($p.Away)") } else { @() } }

function Start-Player($p, [string[]]$extra) {
    $envArgs = @(); foreach ($k in $p.Env.Keys) { $envArgs += "--env"; $envArgs += "$k=$($p.Env[$k])" }
    $envArgs += Get-AwayArgs $p
    $line = & $mfcheck launch --watch-ms 4000 @envArgs -- $p.Exe @($p.Args + $extra) | Select-String "pid=([0-9]+)"
    Assert-NoFocus $LASTEXITCODE $p.Name
    if (-not $line) { throw "$($p.Name) did not start" }
    return Get-Process -Id ([int]$line.Matches[0].Groups[1].Value)
}

function Stop-Player($proc) {
    if ($proc.HasExited) { return }
    $proc.CloseMainWindow() | Out-Null
    if (-not $proc.WaitForExit(5000)) { $proc.Kill(); $proc.WaitForExit(3000) | Out-Null }
}

$results = [ordered]@{ date = (Get-Date -Format "yyyy-MM-dd"); players = @{}; startup = @{}; steady = @{}; disk = @{} }
foreach ($p in $players) { $results.players[$p.Name] = $p.Version }

if (-not $SkipStartup) {
    Write-Host "start-up: 1 warm-up + $Runs alternating runs each"
    $times = @{}
    foreach ($p in $players) { $times[$p.Name] = [System.Collections.Generic.List[double]]::new() }
    for ($r = -1; $r -lt $Runs; $r++) {
        $order = if ($r -lt 0) { $players } else { $k = $r % $players.Count; $players[$k..($players.Count - 1)] + $(if ($k -gt 0) { $players[0..($k - 1)] } else { @() }) }
        foreach ($p in $order) {
            $envArgs = @(); foreach ($k in $p.Env.Keys) { $envArgs += "--env"; $envArgs += "$k=$($p.Env[$k])" }
            $envArgs += Get-AwayArgs $p
            $line = & $mfcheck firstframe --runs 1 @envArgs -- $p.Exe @($p.Args) $magenta | Select-String "first_frame_ms=([0-9.]+)"
            Assert-NoFocus $LASTEXITCODE $p.Name
            if ($r -ge 0 -and $line) { $times[$p.Name].Add([double]$line.Matches[0].Groups[1].Value) }
        }
    }
    foreach ($p in $players) {
        $s = $times[$p.Name] | Sort-Object
        $n = $s.Count
        if ($n -gt 0) {
            $results.startup[$p.Name] = [ordered]@{ median = $s[[int][math]::Floor($n / 2)]; q1 = $s[[int][math]::Floor($n / 4)]; q3 = $s[[int][math]::Floor(3 * $n / 4)]; n = $n; runs = @($times[$p.Name]) }
            "{0,-10} first frame median {1,7:N1} ms  (IQR {2:N1}-{3:N1}, n={4})" -f $p.Name, $results.startup[$p.Name].median, $results.startup[$p.Name].q1, $results.startup[$p.Name].q3, $n
        }
    }
}

if (-not $SkipSteady) {
    $states = @(
        @{ Name = "playing-1080p30"; File = $play1080; Paused = $false },
        @{ Name = "paused-1080p30"; File = $play1080; Paused = $true },
        @{ Name = "idle"; File = $null; Paused = $false }
    )
    foreach ($s in $states) {
        foreach ($p in $players) {
            $extra = @()
            if ($s.File) {
                if ($s.Paused -and $p.Pause -ne "key") { $extra += $p.Pause }
                $extra += $s.File
            } else { $extra += $p.IdleArgs }
            # Start-Player has guarded the first 4 seconds (and, for VLC, waited for an idle PC); from here this does.
            $proc = Start-Player $p $extra
            $input0 = [WinProbe]::LastInputTick()
            try {
                if ($s.Paused -and $p.Pause -eq "key") {
                    $h = [WinProbe]::FindByProcess([uint32]$proc.Id)
                    [WinProbe]::Key($h, 0x20)
                }
                $file = Join-Path $out "steady-$($s.Name)-$($p.Name).jsonl"
                Remove-Item $file -ErrorAction SilentlyContinue
                # The measurement runs beside a guard: a player that takes the foreground (or, for VLC, any keyboard or
                # mouse input since its start) stops the measurement and the player at once.
                $m = Start-Process pwsh -ArgumentList @("-NoProfile", "-File", (Join-Path $PSScriptRoot "measure-app.ps1"), "-AttachPid", $proc.Id, "-Mode", "steady", "-Runs", "1", "-WarmupSeconds", "4", "-Seconds", $SteadySeconds, "-Width", "1280", "-Height", "720", "-OutFile", $file) -NoNewWindow -PassThru -RedirectStandardOutput (Join-Path $out "measure-app.log")
                while (-not $m.HasExited) {
                    $why = if ($p.Away) { if ([WinProbe]::LastInputTick() -ne $input0) { "keyboard or mouse input while $($p.Name) ran" } } elseif ([WinProbe]::ForegroundPid() -eq [uint32]$proc.Id) { "$($p.Name) took the foreground window" }
                    if ($why) { Stop-Process -Id $m.Id -Force -ErrorAction SilentlyContinue; $proc.Kill(); throw "$why while measured: stopped so that no measurement takes the owner's mouse or keyboard." }
                    Start-Sleep -Milliseconds 20
                }
                $row = Get-Content $file | Select-Object -Last 1 | ConvertFrom-Json
                $results.steady["$($s.Name)/$($p.Name)"] = $row
                "{0,-16} {1,-10} CPU {2,7:N2} ms/s  private WS {3,7:N1} MB  private bytes {4,7:N1} MB" -f $s.Name, $p.Name, $row.CpuMsPerSec, $row.PrivateWorkingSetMB, $row.PrivateBytesMB
            } finally { Stop-Player $proc; Start-Sleep -Seconds 2 }
        }
    }
}

$results.disk["MediaForm"] = [math]::Round(((Get-Item $mf).Length + (Get-Item (Join-Path $engine "libmpv-2.dll")).Length) / 1MB, 1)
$results.disk["MediaForm.exe"] = [math]::Round((Get-Item $mf).Length / 1MB, 2)
$results.disk["mpv-floor"] = [math]::Round((Get-ChildItem (Split-Path $mpv) -Recurse -File | Measure-Object Length -Sum).Sum / 1MB, 1)
$results.disk["VLC"] = [math]::Round((Get-ChildItem (Split-Path $vlc) -Recurse -File | Measure-Object Length -Sum).Sum / 1MB, 1)
"disk MB: " + (($results.disk.GetEnumerator() | ForEach-Object { "$($_.Key)=$($_.Value)" }) -join "  ")
$results | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $out "baselines.json") -Encoding utf8NoBOM
