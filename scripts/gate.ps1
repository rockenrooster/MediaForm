<#
.SYNOPSIS
Runs a milestone's gates (plans/04-quality.md §6) and writes its scoreboard entry (§2).

.DESCRIPTION
Writes scoreboard\<yyyy-MM-dd>-<Mn>-<commit>\ with summary.md (gate, threshold, measured, verdict), results.json
and the raw output of every tool, and adds a line to scoreboard\SUMMARY.md. Everything runs off-screen and silent
(DEC-011, DEC-018, DEC-023). Gates that only the owner can judge (looks, sound, the jump list) get the verdict
"owner" and do not count as passed. Paths in raw output are shortened to <repo> and %USERPROFILE%.

-Rerun marks the independent re-run from a clean checkout (§2, re-verification).

.EXAMPLE
scripts\gate.ps1 M1
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet("M1", "M2", "M3", "M4", "M5", "M6", "M9", "release")][string]$Milestone,
    [switch]$Rerun
)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Push-Location $root
try {
    $env:MEDIAFORM_ENGINE_DIR = Join-Path $root "engine\bin"
    $commit = (& git rev-parse --short HEAD).Trim()
    # The scoreboard is this script's own output: an entry not yet committed does not make the code dirty.
    $dirty = [bool](& git status --porcelain --untracked-files=no -- . ":!scoreboard")
    $dir = Join-Path $root ("scoreboard\{0}-{1}-{2}" -f (Get-Date -Format "yyyy-MM-dd"), $Milestone, $commit)
    New-Item -ItemType Directory -Force $dir | Out-Null
    $build = & (Join-Path $PSScriptRoot "build-dir.ps1")
    $mfcheck = Join-Path $build "release\mfcheck.exe"
    $perf = Join-Path $root "tools\corpus\out\perf"
    $started = Get-Date

    Write-Host "building the release build" -ForegroundColor DarkGray
    & cargo build --release -p mf-app -p mf-jxl -p mf-check 2>&1 | Select-Object -Last 1 | Write-Host
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

    $gates = [System.Collections.Generic.List[object]]::new()

    function Save-Raw([string]$Name, [string]$Text) {
        $t = $Text.Replace($root, "<repo>")
        if ($env:USERPROFILE) { $t = $t.Replace($env:USERPROFILE, "%USERPROFILE%") }
        Set-Content -LiteralPath (Join-Path $dir $Name) -Value $t -Encoding utf8NoBOM
    }
    function Invoke-Step([string]$Name, [scriptblock]$Run) {
        Write-Host "-- $Name" -ForegroundColor DarkGray
        $lines = @(& $Run 2>&1 | ForEach-Object { "$_" })
        $code = $LASTEXITCODE
        Save-Raw "$Name.txt" ($lines -join "`n")
        return [pscustomobject]@{ Exit = $code; Lines = $lines }
    }
    function Add-Gate([string]$Id, [string]$Threshold, [string]$Measured, [string]$Verdict) {
        $gates.Add([ordered]@{ gate = $Id; threshold = $Threshold; measured = $Measured; verdict = $Verdict })
        $color = switch ($Verdict) { "pass" { "Green" } "owner" { "Yellow" } default { "Red" } }
        Write-Host ("{0,-5} {1,-5} {2}" -f $Id, $Verdict, $Measured) -ForegroundColor $color
    }
    function V([bool]$Ok) { if ($Ok) { "pass" } else { "fail" } }
    function Get-Line($R, [string]$Pattern) {
        $m = $R.Lines | Select-String -Pattern $Pattern | Select-Object -Last 1
        if ($m) { $m.Line.Trim() } else { "(no result line; exit $($R.Exit))" }
    }
    # cargo test prints one result line per test binary; the sum is the meaningful figure.
    function Get-TestTotal($R) {
        $p = 0; $f = 0
        foreach ($m in ($R.Lines | Select-String 'test result: \w+\. (\d+) passed; (\d+) failed')) { $p += [int]$m.Matches[0].Groups[1].Value; $f += [int]$m.Matches[0].Groups[2].Value }
        "$p tests passed, $f failed"
    }
    function Get-Median([double[]]$Values) {
        if ($Values.Count -eq 0) { return [double]::NaN }
        $s = $Values | Sort-Object
        return $s[[int][math]::Floor($s.Count / 2)]
    }
    # Interface cases by number ("25") or "all".
    function Invoke-Cases([string]$Name, [string[]]$Cases) {
        # Always an array: a single path left as a string would be splatted character by character.
        [string[]]$paths = @(if ($Cases -contains "all") { "tests\ui" } else {
                $Cases | ForEach-Object { (Get-ChildItem tests\ui -Filter "$_-*.json" | Select-Object -First 1).FullName }
            })
        # The whole suite runs side by side; the cases that measure say "alone" and follow one by one.
        [string[]]$jobs = @(if ($Cases -contains "all") { "--jobs", "10" })
        Invoke-Step $Name { & $mfcheck ui run @jobs @paths }
    }
    function Add-CaseGate([string]$Id, [string]$Threshold, [string]$Name, [string[]]$Cases) {
        $r = Invoke-Cases $Name $Cases
        Add-Gate $Id $Threshold (Get-Line $r '^ui: ') (V ($r.Exit -eq 0))
        return $r
    }
    function Get-Printed($R, [string]$Key) {
        $m = $R.Lines | Select-String -Pattern ("^\s+" + [regex]::Escape($Key) + " = (.+)$") | Select-Object -Last 1
        if ($m) { $m.Matches[0].Groups[1].Value.Trim('"') } else { $null }
    }
    # A value that was not printed is NaN, so every comparison with it fails.
    function Get-Number($Text) {
        $v = 0.0
        if ($null -ne $Text -and [double]::TryParse([string]$Text, [Globalization.NumberStyles]::Float, [Globalization.CultureInfo]::InvariantCulture, [ref]$v)) { $v } else { [double]::NaN }
    }
    function Get-TimingValues([string]$Instance, [int]$Skip, [string]$Key) {
        $log = Join-Path $env:APPDATA "MediaForm.$Instance\dev-timing.log"
        if (-not (Test-Path $log)) { return @() }
        @(Get-Content $log | Select-Object -Skip $Skip | ForEach-Object { if ($_ -match "(?:^| )$Key=([0-9.]+)") { [double]$Matches[1] } })
    }
    function Get-LineCount([string]$Instance) {
        $log = Join-Path $env:APPDATA "MediaForm.$Instance\dev-timing.log"
        if (Test-Path $log) { @(Get-Content $log).Count } else { 0 }
    }

    # The budgets of plans/04-quality.md §7 that are measured by the release build against the floor and VLC.
    function Measure-Budgets {
        # The program as shipped (dist), for B3; before the baselines so that its build does not disturb them.
        $db = Invoke-Step "build-dist" { pwsh -NoProfile -File scripts\build.ps1 }
        if ($db.Exit -ne 0) { Add-Gate "build" "scripts\build.ps1 makes dist" "exit $($db.Exit)" "fail" }
        $benchSkip = Get-LineCount "bench"
        $b = Invoke-Step "baselines" { pwsh -NoProfile -File tools\measure\baselines.ps1 }
        if ($b.Exit -ne 0) { Add-Gate "B1-B8" "baselines.ps1 runs" "exit $($b.Exit)" "fail"; return }
        $bjText = Get-Content scoreboard\local\baselines\baselines.json -Raw
        Save-Raw "baselines.json" $bjText
        $bj = $bjText | ConvertFrom-Json
        $win = Get-TimingValues "bench" $benchSkip "window_ms"
        $b1 = Get-Median $win
        Add-Gate "B1" "process start to window visible <= 100 ms" ("median {0:N1} ms (n={1})" -f $b1, $win.Count) (V ($win.Count -gt 0 -and $b1 -le 100))
        $mf = [double]$bj.startup.MediaForm.median; $fl = [double]$bj.startup.'mpv-floor'.median; $vl = [double]$bj.startup.VLC.median
        Add-Gate "B2" "first frame <= floor and <= 0.5 x VLC" ("MediaForm {0:N1} ms, floor {1:N1} ms, VLC {2:N1} ms" -f $mf, $fl, $vl) (V ($mf -gt 0 -and $mf -le $fl -and $mf -le 0.5 * $vl))

        # B3: an empty shader cache, as on a fresh install. The program as shipped (dist, with the shader cache it
        # seeds an empty folder with, DEC-035) is the verdict; the bare build with nothing to seed is reported beside it.
        # The floor runs with --no-config and keeps no shader cache, so its median is its first-run figure.
        $magenta = Join-Path $perf "startup-magenta-1080p30-h264.mp4"
        $mfExe = Join-Path $build "release\MediaForm.exe"
        $shipped = Join-Path $root "dist\win-x64\MediaForm.exe"
        function Measure-Cold([string]$Exe) {
            $times = [System.Collections.Generic.List[double]]::new()
            $raw = [System.Collections.Generic.List[string]]::new()
            for ($i = 0; $i -lt 5; $i++) {
                Remove-Item (Join-Path $env:LOCALAPPDATA "MediaForm.bench\shader_cache") -Recurse -Force -ErrorAction SilentlyContinue
                $line = & $mfcheck firstframe --runs 1 --env MEDIAFORM_DEV=bench --env MEDIAFORM_DEV_OFFSCREEN=1 --env "MEDIAFORM_ENGINE_DIR=$env:MEDIAFORM_ENGINE_DIR" -- $Exe $magenta 2>&1 | ForEach-Object { "$_" }
                $raw.AddRange([string[]]$line)
                $hit = $line | Select-String "first_frame_ms=([0-9.]+)" | Select-Object -First 1
                if ($hit) { $times.Add([double]$hit.Matches[0].Groups[1].Value) }
            }
            [pscustomobject]@{ Times = $times.ToArray(); Raw = ($raw -join "`n") }
        }
        $seeded = Measure-Cold $shipped
        $bare = Measure-Cold $mfExe
        Save-Raw "b3-cold-start.txt" ("shipped (dist, seeded):`n" + $seeded.Raw + "`n`nbare build (no seed):`n" + $bare.Raw)
        $b3 = Get-Median $seeded.Times
        Add-Gate "B3" "first frame with an empty shader cache (a fresh install) <= floor's first run + 60 ms" ("median {0:N1} ms (n={1}) vs floor {2:N1} + 60 ms; without the shipped cache {3:N1} ms" -f $b3, $seeded.Times.Count, $fl, (Get-Median $bare.Times)) (V ($seeded.Times.Count -gt 0 -and $b3 -le $fl + 60))

        $s = $bj.steady
        $play = $s.'playing-1080p30/MediaForm'; $playF = $s.'playing-1080p30/mpv-floor'
        $paused = $s.'paused-1080p30/MediaForm'; $idle = $s.'idle/MediaForm'; $idleF = $s.'idle/mpv-floor'
        Add-Gate "B5" "CPU playing 1080p30 <= floor + 1.0 ms/s" ("{0:N2} ms/s vs floor {1:N2}" -f $play.CpuMsPerSec, $playF.CpuMsPerSec) (V ($play.CpuMsPerSec -le $playF.CpuMsPerSec + 1.0))
        Add-Gate "B6" "CPU paused <= 0.5 ms/s" ("{0:N2} ms/s" -f $paused.CpuMsPerSec) (V ($paused.CpuMsPerSec -le 0.5))
        Add-Gate "B7" "CPU idle <= 0.2 ms/s" ("{0:N2} ms/s" -f $idle.CpuMsPerSec) (V ($idle.CpuMsPerSec -le 0.2))
        Add-Gate "B8" "private working set idle <= floor + 5 MB; playing <= floor + 20 MB" ("idle {0:N1} vs {1:N1} MB; playing {2:N1} vs {3:N1} MB" -f $idle.PrivateWorkingSetMB, $idleF.PrivateWorkingSetMB, $play.PrivateWorkingSetMB, $playF.PrivateWorkingSetMB) (V ($idle.PrivateWorkingSetMB -le $idleF.PrivateWorkingSetMB + 5 -and $play.PrivateWorkingSetMB -le $playF.PrivateWorkingSetMB + 20))

        # B9: frames dropped by MediaForm's own video output over 60 s, GPU decoding (cases 36 and 37).
        $r = Invoke-Cases "b9-dropped-frames" @("36", "37")
        $drops = @($r.Lines | Select-String '^\s+counters\.frame-drop-count = (\S+)' | ForEach-Object { $_.Matches[0].Groups[1].Value })
        $hwdecs = @($r.Lines | Select-String '^\s+counters\.hwdec-current = (\S+)' | ForEach-Object { $_.Matches[0].Groups[1].Value.Trim('"') })
        $text = if ($drops.Count -eq 2) { "1080p60 H.264: $($drops[0]) dropped ($($hwdecs[0])); 2160p60 HEVC 10-bit: $($drops[1]) dropped ($($hwdecs[1]))" } else { Get-Line $r '^ui: ' }
        Add-Gate "B9" "0 frames dropped by the output over 60 s (1080p60 H.264, 2160p60 HEVC 10-bit)" $text (V ($r.Exit -eq 0))

        $r = Invoke-Cases "b10-ui-thread" @("32")
        $flush = Get-Number (Get-Printed $r "flush_worst_ms"); $inputMs = Get-Number (Get-Printed $r "input_worst_ms")
        $at = Get-Number (Get-Printed $r "flush_worst_at")
        Add-Gate "B10" "after start-up: worst flush() <= 4 ms; input to commit <= 8 ms" ("flush {0:N2} ms (at {2:N1} s), input {1:N2} ms" -f $flush, $inputMs, $at) (V ($r.Exit -eq 0 -and $flush -le 4 -and $inputMs -le 8))
        $r = Invoke-Cases "b11-surfaces" @("33")
        $bytes = Get-Number (Get-Printed $r "surface_bytes")
        Add-Gate "B11" "interface surfaces at 2560x1440 with everything open <= 16 MB" ("{0:N1} MB" -f ($bytes / 1MB)) (V ($r.Exit -eq 0 -and $bytes -le 16MB))
        $exe = (Get-Item $mfExe).Length
        Add-Gate "B14" "MediaForm.exe <= 1.5 MB" ("{0:N2} MB" -f ($exe / 1MB)) (V ($exe -le 1.5MB))
    }

    switch ($Milestone) {
        "M1" {
            $sw = Invoke-Step "corpus-sw" { & $mfcheck corpus --json (Join-Path $dir "corpus-sw.json") }
            $hw = Invoke-Step "corpus-hw" { & $mfcheck corpus --hw --json (Join-Path $dir "corpus-hw.json") }
            $swl = Get-Line $sw 'rows: '; $hwl = Get-Line $hw 'rows: '
            $clean = { param($l) $l -match ' 0 failed, 0 not covered' }
            Add-Gate "G1.1" "every row passes in software and in hardware decoding; not covered counts as failed" "software: $swl | hardware: $hwl" (V ($sw.Exit -eq 0 -and $hw.Exit -eq 0 -and (& $clean $swl) -and (& $clean $hwl)))

            $t = Invoke-Step "cargo-test-mf-core" { cargo test -p mf-core }
            $seeds = foreach ($seed in 1, 2, 3) {
                $r = Invoke-Step "fuzz-seed-$seed" { & $mfcheck fuzz --seconds 300 --seed $seed --repeat }
                [pscustomobject]@{ Seed = $seed; Exit = $r.Exit; Line = (Get-Line $r '^(PASS|FAIL) fuzz') }
            }
            $measured = "cargo test -p mf-core: $(Get-TestTotal $t) | " + (($seeds | ForEach-Object { $_.Line }) -join " | ")
            Add-Gate "G1.2" "reducer tests pass; fuzz invariants hold for seeds 1-3 (handles +-16, private bytes +30 MB over the replayed pass, DEC-036; no crash or hang)" $measured (V ($t.Exit -eq 0 -and @($seeds | Where-Object { $_.Exit -ne 0 }).Count -eq 0))

            Add-CaseGate "G1.3" "natural-order folder queue; queue ends; several files open as exactly that set; 10-minute file resumes within 1 s, 2-minute file does not" "ui-g1.3" @("04", "16", "25", "26", "27", "28") | Out-Null

            & cargo build -p mf-app -p mf-jxl 2>&1 | Select-Object -Last 1 | Write-Host
            $d = Invoke-Step "debug-every-file" { & $mfcheck ui soak --every --exe (Join-Path $build "debug\MediaForm.exe") }
            Add-Gate "G1.4" "debug build opens every corpus file; the blocking-call assertion (plans/01-engine.md 6.4) never fires" (Get-Line $d '(PASS|FAIL) (every file|soak)') (V ($d.Exit -eq 0))
        }
        "M2" {
            Measure-Budgets
            $u = Invoke-Cases "ui-all" @("all")
            Add-Gate "G2.3" "every interface case passes; the denominator is every case file" (Get-Line $u '^ui: ') (V ($u.Exit -eq 0))
            Add-Gate "G2.4" "the looks checklist of plans/02-ui.md 11" "owner: demo 1" "owner"
            # B12 on each activity of the soak alone, over everyday files (DEC-037, DEC-042): opening files, and the
            # window's sizes and full screen; each after a warm-up of 200 opens (DEC-040), the lowest of eight
            # reference readings at each end (DEC-041). 5 minutes of mixed use run too (every soak at most 5 minutes,
            # DEC-044): they must finish without a failed step, an exit or an error logged; their memory is reported.
            $o = Invoke-Step "soak-200-opens" { & $mfcheck ui soak --opens 200 --set typical }
            $w = Invoke-Step "soak-window" { & $mfcheck ui soak --minutes 1.5 --set typical --only window }
            $kt = Invoke-Step "soak-5min-mixed" { & $mfcheck ui soak --minutes 5 --set typical --report }
            Add-Gate "G2.5" "B12 over everyday files, each activity alone (DEC-042): private bytes <= +5 MB after a warm-up of 200 opens (DEC-040), the lowest of seven (opens) or five (window) reference readings at each end (DEC-041, DEC-047); handles, GDI, USER flat (+-8); error.log empty. 5 minutes of mixed use finish cleanly (DEC-044)" ("opens: " + (Get-Line $o '(PASS|FAIL) soak') + " | window: " + (Get-Line $w '(PASS|FAIL) soak') + " | mixed use: " + (Get-Line $kt '(PASS|FAIL) soak')) (V ($o.Exit -eq 0 -and $w.Exit -eq 0 -and $kt.Exit -eq 0))
        }
        "M3" {
            Add-CaseGate "G3.1" "tracks and subtitles through the interface; an external subtitle dropped on the window is added and shown" "ui-g3.1" @("19", "20") | Out-Null
            Add-CaseGate "G3.2" "queue sheet: play, remove, clear, loop, shuffle; rows match the engine's playlist" "ui-g3.2" @("21") | Out-Null
            Add-CaseGate "G3.3" "every setting applies at once and survives a restart; a corrupt settings file falls back to defaults" "ui-g3.3" @("22", "23", "35") | Out-Null
            Add-Gate "G3.4" "the looks checklist for flyouts, sheets and the audio view" "owner: demo 1" "owner"
        }
        "M4" {
            $skip = Get-LineCount "uitest"
            $r = Invoke-Cases "ui-g4.1" @("16", "17", "34")
            $life = @($r.Lines | Select-String 'hand-over process lifetime: median ([0-9.]+) ms' | ForEach-Object { [double]$_.Matches[0].Groups[1].Value })
            $ff = Get-TimingValues "uitest" $skip "handover_first_frame_ms"
            $worstLife = ($life | Measure-Object -Maximum).Maximum; $worstFf = ($ff | Measure-Object -Maximum).Maximum
            Add-Gate "G4.1" "twenty launches make one queue of exactly those files; separate windows with the setting off; B4: forwarding process <= 30 ms, hand-over to first frame <= 250 ms" ("{0}; process lifetime worst median {1:N1} ms; first frame worst {2:N1} ms" -f (Get-Line $r '^ui: '), $worstLife, $worstFf) (V ($r.Exit -eq 0 -and $life.Count -gt 0 -and $worstLife -le 30 -and $ff.Count -gt 0 -and $worstFf -le 250))
            $p = Invoke-Step "smtc-probe" { & $mfcheck smtc-probe }
            Add-Gate "G4.2" "the media overlay shows the session, title, artist and status, and pauses and resumes through it" (Get-Line $p '(PASS|FAIL)') (V ($p.Exit -eq 0))
            $f = Invoke-Step "filetypes" { pwsh -NoProfile -File scripts\test-filetypes.ps1 -Exe (Join-Path $build "release\MediaForm.exe") }
            Add-Gate "G4.3" "--register then --unregister restores the touched keys exactly; listed as a handler; UserChoice untouched" (Get-Line $f '(PASS|FAIL)') (V ($f.Exit -eq 0))
            $t = Invoke-Step "cargo-test-power" { cargo test -p mf-core power }
            Add-Gate "G4.4" "power-state unit tests; taskbar buttons and jump list checked by the owner" ((Get-TestTotal $t) + "; owner: demo 2") "owner"
        }
        "M5" {
            Add-CaseGate "G5.1" "mini player: in and out by key, button and double-click; playback continues; topmost requested; aspect kept; placement restored" "ui-g5.1" @("24") | Out-Null
            $r = Add-CaseGate "G5.2" "B13: hover to picture median <= 150 ms, p95 <= 400 ms, <= 60 MB extra; no thumbnail engine 6 s after leaving" "ui-g5.2" @("29")
            Measure-Budgets
            # As G2.5 (DEC-042, DEC-044), with the whole corpus's opens reported.
            $o = Invoke-Step "soak-200-opens" { & $mfcheck ui soak --opens 200 --set typical }
            $w = Invoke-Step "soak-window" { & $mfcheck ui soak --minutes 1.5 --set typical --only window }
            $k = Invoke-Step "soak-5min-mixed" { & $mfcheck ui soak --minutes 5 --set typical --report }
            $oc = Invoke-Step "soak-200-opens-corpus" { & $mfcheck ui soak --opens 200 }
            Add-Gate "G5.4" "B12 over 200 consecutive opens of everyday files (DEC-037) and over the window's activity alone (DEC-042; thumbnails by case 29, B13), each after a warm-up of 200 opens (DEC-040), the lowest of seven (opens) or five (window) reference readings at each end (DEC-041, DEC-047); 5 minutes of mixed use finish cleanly (DEC-044)" ("opens: " + (Get-Line $o '(PASS|FAIL) soak') + " | window: " + (Get-Line $w '(PASS|FAIL) soak') + " | mixed use: " + (Get-Line $k '(PASS|FAIL) soak') + " | whole corpus, reported: " + (Get-Line $oc '(PASS|FAIL) soak')) (V ($o.Exit -eq 0 -and $w.Exit -eq 0 -and $k.Exit -eq 0))
            Add-CaseGate "G5.5a" "every action reachable by keyboard; high contrast" "ui-g5.5" @("14", "30") | Out-Null
            Add-Gate "G5.5b" "the looks checklist at three scales including high contrast" "owner: demo 2" "owner"
            Add-Gate "G5.3" "every budget of 7 measured on the release build" "B1-B11, B13, B14 above; B12 in G5.4; B15-B16: M6 and G1.1" (V (@($gates | Where-Object { $_.gate -like 'B*' -and $_.verdict -ne 'pass' }).Count -eq 0))
        }
        "M9" {
            # Photos (plans/05-photos.md §6). The browsing folders come from tools\corpus\make-photos.ps1; the cases read
            # them from the file cache (`warm`), so the drive is not measured (DEC-058).
            $p = Invoke-Step "make-photos" { pwsh -NoProfile -File tools\corpus\make-photos.ps1 }
            if ($p.Exit -ne 0) { throw "tools\corpus\make-photos.ps1 failed" }
            Add-CaseGate "G9.1" "held Right through 120 24-MP JPEGs: >= 18 photos a second (cap 20), gaps <= 150 ms, sharp within 300 ms of letting go; 24 HEICs: gaps <= 300 ms, sharp within 600 ms" "ui-g9.1" @("52", "53") | Out-Null
            Add-CaseGate "G9.2" "a handed-over 24-MP JPEG sharp within 250 ms; a cold start's first photo within 400 ms of the process starting" "ui-g9.2" @("56") | Out-Null
            Add-CaseGate "G9.3" "every format the photo view registers that this PC can write, and EXIF orientations 1-8: the red block top-left, grey in the middle; a non-picture gets its sentence" "ui-g9.3" @("58") | Out-Null
            Add-CaseGate "G9.4" "next/previous/ends, zoom about the pointer, pan, turn, slideshow, a chosen set, photo and media switching, a narrow bar" "ui-g9.4" @("51", "54", "57") | Out-Null
            Add-CaseGate "G9.5" "browsing 120 photos twice under +200 MB private; leaving the photo view gives it back to +10 MB" "ui-g9.5" @("55") | Out-Null
            Add-Gate "G9.6" "G7.3 with the photo types: install, upgrade, uninstall restore the registry exactly" "owner: needs a PC without an installed MediaForm (scripts\test-installer.ps1 refuses otherwise)" "owner"
            Add-Gate "G9.7" "the photo bar, zoom, turn and the codec sentence" "owner: looks" "owner"
        }
        "M6" {
            # MediaForm's own engine (plans/03-platform-release.md §6), built in WSL with Podman (DEC-049), against the
            # prebuilt it replaced (engine\engine.prebuilt.lock.json, fetched into engine\prebuilt; DEC-050).
            $prebuilt = Join-Path $root "engine\prebuilt"
            $f = Invoke-Step "fetch-prebuilt" { pwsh -NoProfile -File scripts\fetch-engine.ps1 -Lock engine\engine.prebuilt.lock.json -Bin $prebuilt }
            if ($f.Exit -ne 0) { throw "The prebuilt engine could not be fetched for the comparison." }
            $wslRoot = ($root -replace '^([A-Za-z]):', { '/mnt/' + $_.Groups[1].Value.ToLower() }) -replace '\\', '/'
            $base = "/root/mf-engine/gate"
            $r1 = Invoke-Step "g6.1-reproduce" { & wsl.exe -d Ubuntu-24.04 -u root -- bash "$wslRoot/engine/build/reproduce.sh" $base }
            Add-Gate "G6.1" "two runs of the recipe from the lock give the same file list, configuration and feature list" (Get-Line $r1 '(PASS|FAIL) G6.1') (V ($r1.Exit -eq 0))
            # The first run's output is the engine measured below (engine\build\out, git-ignored).
            $own = Join-Path $root "engine\build\out"
            Remove-Item $own -Recurse -Force -ErrorAction SilentlyContinue
            New-Item -ItemType Directory -Force $own | Out-Null
            & wsl.exe -d Ubuntu-24.04 -u root -- bash -c "cp -r $base/run1/. $wslRoot/engine/build/out/"
            Copy-Item (Join-Path $own "engine.json"), (Join-Path $own "THIRD-PARTY.txt"), (Join-Path $own "commands.txt") $dir
            $saved = $env:MEDIAFORM_ENGINE_DIR
            $env:MEDIAFORM_ENGINE_DIR = $own
            try {
                $sw = Invoke-Step "corpus-sw" { & $mfcheck corpus --json (Join-Path $dir "corpus-sw.json") }
                $hw = Invoke-Step "corpus-hw" { & $mfcheck corpus --hw --json (Join-Path $dir "corpus-hw.json") }
                $d = Invoke-Step "doctor" { & $mfcheck doctor }
            } finally { $env:MEDIAFORM_ENGINE_DIR = $saved }
            $swl = Get-Line $sw 'rows: '; $hwl = Get-Line $hw 'rows: '
            $clean = { param($l) $l -match ' 0 failed, 0 not covered' }
            Add-Gate "G6.2" "every corpus row that passed with the prebuilt passes with the own build (rows in engine\dropped.md excepted: none)" "software: $swl | hardware: $hwl" (V ($sw.Exit -eq 0 -and $hw.Exit -eq 0 -and (& $clean $swl) -and (& $clean $hwl)))
            Add-Gate "G6.2b" "the owner reads engine\dropped.md (what the own build does not do)" "owner" "owner"
            $size = (Get-Item (Join-Path $own "libmpv-2.dll")).Length
            $c = Invoke-Step "g6.3-compare" { pwsh -NoProfile -File tools\measure\compare-engines.ps1 -Own $own -Prebuilt $prebuilt }
            Add-Gate "B15" "engine DLL size: own build <= 45 MB (provisional)" ("{0:N2} MB ({1:N0} bytes); prebuilt {2:N2} MB" -f ($size / 1e6), $size, ((Get-Item (Join-Path $prebuilt "libmpv-2.dll")).Length / 1e6)) (V ($size -le 45e6))
            Add-Gate "G6.3" "B15; start-up and playing cost not worse than the prebuilt by more than 5 %" ((Get-Line $c 'first frame median') + " | " + (Get-Line $c 'playing 1080p30 CPU median')) (V ($c.Exit -eq 0 -and $size -le 45e6))
            # G6.4: the licence audit of plans/03-platform-release.md §6.4.
            $cmds = Get-Content (Join-Path $own "commands.txt") -Raw
            $ffLine = (Get-Content (Join-Path $own "commands.txt") | Where-Object { $_ -like 'ffmpeg *configure*' }) -join ' '
            $features = Get-Line $d 'enabled features:'
            $tp = Get-Content (Join-Path $own "THIRD-PARTY.txt") -Raw
            $linked = Get-Content (Join-Path $own "linked-packages.txt") | ForEach-Object { ($_ -split ' ')[0] }
            $names = @{ "libass" = "libass"; "libplacebo" = "libplacebo"; "dav1d" = "dav1d"; "freetype2" = "FreeType"; "fribidi" = "FriBidi"; "harfbuzz" = "HarfBuzz"; "shaderc" = "shaderc"; "spirv-cross-c" = "SPIRV-Cross"; "spirv-cross-c-shared" = "SPIRV-Cross"; "zlib" = "zlib" }
            $missing = @($linked | Where-Object { -not $names.ContainsKey($_) -or -not $tp.Contains($names[$_]) })
            $noGpl = ($features -notmatch '\bgpl\b') -and ($cmds -match '-Dgpl=false') -and ($ffLine -ne '') -and ($ffLine -notmatch '--enable-(gpl|version3|nonfree)')
            Add-Gate "G6.4" "no gpl among the engine's features; FFmpeg configured without --enable-gpl, --enable-version3, --enable-nonfree; THIRD-PARTY.txt names every linked library; the second run rebuilt the same files (G6.1)" ("features: " + ($features -replace '^.*enabled features: ', '') + " | linked: " + ($linked -join ', ') + $(if ($missing) { " | missing from THIRD-PARTY.txt: " + ($missing -join ', ') } else { " | all named in THIRD-PARTY.txt" })) (V ($noGpl -and $missing.Count -eq 0 -and $r1.Exit -eq 0))
        }
        "release" {
            # What scripts\release.ps1 needs before it tags (plans/03-platform-release.md §10).
            $c = Invoke-Step "check" { pwsh -NoProfile -File scripts\check.ps1 }
            Add-Gate "check" "format, lint, tests, privacy scan of the tracked files" (Get-Line $c 'check: ') (V ($c.Exit -eq 0))
            $key = (Get-Content crates\mf-core\src\update\public_key.pem -Raw) -notmatch 'NO KEY YET'
            Add-Gate "key" "the update public key is committed (owner action O8)" $(if ($key) { "present" } else { "placeholder: the owner runs scripts\new-signing-key.ps1" }) (V $key)
            $b = Invoke-Step "build" { pwsh -NoProfile -File scripts\build.ps1 -Zip -Installer }
            Add-Gate "build" "dist, zip and installer build; static C runtime; --self-check" (Get-Line $b 'installer: ') (V ($b.Exit -eq 0))
            $h = Invoke-Step "privacy-history" { pwsh -NoProfile -File scripts\privacy-scan.ps1 -History }
            $bin = Invoke-Step "privacy-binaries" { pwsh -NoProfile -File scripts\privacy-scan.ps1 -Binaries "dist\win-x64" }
            Add-Gate "G7.5" "privacy scan clean on the history and the release binaries (tracked files: check)" ("history: " + (Get-Line $h 'privacy scan') + "; binaries: " + (Get-Line $bin 'privacy scan')) (V ($h.Exit -eq 0 -and $bin.Exit -eq 0))
            # G7.2: the portable folder copied to another drive, into a folder with spaces and non-ASCII characters.
            $port = Join-Path ([IO.Path]::GetTempPath()) "MediaForm portable Ünï 测试"
            Remove-Item $port -Recurse -Force -ErrorAction SilentlyContinue
            Copy-Item (Join-Path $root "dist\win-x64") $port -Recurse
            # The copy must use its own engine: the gate's engine folder is hidden from it.
            $savedEngine = $env:MEDIAFORM_ENGINE_DIR
            Remove-Item Env:MEDIAFORM_ENGINE_DIR -ErrorAction SilentlyContinue
            try {
                # A GUI program: wait for it explicitly and collect what it prints.
                $scOut = Join-Path ([IO.Path]::GetTempPath()) "mediaform-self-check.txt"
                $scP = Start-Process (Join-Path $port "MediaForm.exe") -ArgumentList "--self-check" -Wait -PassThru -WindowStyle Hidden -RedirectStandardOutput $scOut
                $scText = (Get-Content $scOut -Raw -ErrorAction SilentlyContinue)
                Remove-Item $scOut -ErrorAction SilentlyContinue
                Save-Raw "portable-self-check.txt" ("exit $($scP.ExitCode)`n$scText")
                $magenta = Join-Path $perf "startup-magenta-1080p30-h264.mp4"
                $pl = Invoke-Step "portable-play" { & $mfcheck firstframe --runs 1 --env MEDIAFORM_DEV=portable --env MEDIAFORM_DEV_OFFSCREEN=1 -- (Join-Path $port "MediaForm.exe") $magenta }
                $drive = (Split-Path $port -Qualifier) -ne (Split-Path $root -Qualifier)
                $ff = Get-Line $pl 'first_frame_ms='
                Add-Gate "G7.2" "the portable folder on another drive, in a path with spaces and non-ASCII characters, passes --self-check and plays a clip with its own engine" ("other drive: $drive; self-check exit $($scP.ExitCode): $("$scText".Trim()); $ff") (V ($drive -and $scP.ExitCode -eq 0 -and $ff -match 'first_frame_ms=[0-9]'))
            } finally {
                if ($savedEngine) { $env:MEDIAFORM_ENGINE_DIR = $savedEngine }
                Remove-Item $port -Recurse -Force -ErrorAction SilentlyContinue
                Remove-Item (Join-Path $env:APPDATA "MediaForm.portable"), (Join-Path $env:LOCALAPPDATA "MediaForm.portable") -Recurse -Force -ErrorAction SilentlyContinue
            }
        }
    }

    # The record (plans/04-quality.md §2).
    $os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    $gpu = Get-CimInstance Win32_VideoController | Select-Object -First 1
    $lockFile = Join-Path $root "engine\engine.lock.json"
    $lock = Get-Content $lockFile -Raw | ConvertFrom-Json
    $dpi = (Get-ItemProperty 'HKCU:\Control Panel\Desktop\WindowMetrics' -ErrorAction SilentlyContinue).AppliedDPI
    $record = [ordered]@{
        milestone = $Milestone
        commit = $commit + $(if ($dirty) { " (uncommitted changes)" } else { "" })
        run = if ($Rerun) { "independent re-run from a clean checkout" } else { "first run" }
        started = $started.ToString("yyyy-MM-dd HH:mm")
        minutes = [math]::Round(((Get-Date) - $started).TotalMinutes, 1)
        engine = [ordered]@{ name = $lock.name; version = $lock.version; lock_sha256 = (Get-FileHash $lockFile -Algorithm SHA256).Hash.ToLowerInvariant() }
        windows = "$($os.DisplayVersion) build $($os.CurrentBuild).$($os.UBR)"
        gpu = "$($gpu.Name), driver $($gpu.DriverVersion)"
        display = "$($gpu.CurrentHorizontalResolution)x$($gpu.CurrentVerticalResolution) at $($gpu.CurrentRefreshRate) Hz, $(if ($dpi) { [math]::Round($dpi / 96 * 100) } else { '?' })% scale"
        gates = $gates
    }
    Save-Raw "results.json" ($record | ConvertTo-Json -Depth 6)
    $passed = @($gates | Where-Object { $_.verdict -eq "pass" }).Count
    $owner = @($gates | Where-Object { $_.verdict -eq "owner" }).Count
    $failed = $gates.Count - $passed - $owner
    $md = [System.Collections.Generic.List[string]]::new()
    $md.Add("# $Milestone gate run, $($record.started)")
    $md.Add("")
    $md.Add("Commit $($record.commit), $($record.run). Engine $($lock.name) (lock $($record.engine.lock_sha256.Substring(0, 12))). Windows $($record.windows); $($record.gpu); $($record.display). $($record.minutes) minutes.")
    $md.Add("")
    $md.Add("**$passed passed, $failed failed, $owner for the owner** (of $($gates.Count)).")
    $md.Add("")
    $md.Add("| Gate | Threshold | Measured | Verdict |")
    $md.Add("|---|---|---|---|")
    foreach ($g in $gates) { $md.Add("| $($g.gate) | $($g.threshold) | $($g.measured.Replace('|', '/')) | $($g.verdict) |") }
    Save-Raw "summary.md" ($md -join "`n")
    $summary = Join-Path $root "scoreboard\SUMMARY.md"
    $entry = "- $($record.started) $Milestone at $($record.commit) ($($record.run)): $passed passed, $failed failed, $owner owner -> [$(Split-Path $dir -Leaf)]($(Split-Path $dir -Leaf)/summary.md)"
    $old = if (Test-Path $summary) { @(Get-Content $summary | Select-Object -Skip 2) } else { @() }
    Set-Content $summary -Value (@("# Gate runs (newest first)", "", $entry) + $old) -Encoding utf8NoBOM
    Write-Host "$Milestone`: $passed passed, $failed failed, $owner owner -> $dir"
    if ($failed -gt 0) { exit 1 }
}
finally {
    Pop-Location
}
