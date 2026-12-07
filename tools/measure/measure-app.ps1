# Vendored from the owner's csharp-to-rust skill (scripts\measure-app.ps1), unchanged below this line.
<#
.SYNOPSIS
Measures a Windows desktop app the way the FastTaskMgr C#-vs-Rust benchmark did: start-up
time, CPU time per second, memory, handles, threads, GDI/USER objects and loaded DLLs. It can
also time screen switches, or run a soak test that watches those counts for leaks.

.DESCRIPTION
Modes:
  startup  Launches the app -Runs times. Records the time from process creation to the first
           visible window, and the app's own first-frame line when given -FirstFrameLog (more
           exact: a window can appear before its content is painted). Memory is read 1 s after
           the window appears. (First input-idle is not used: .NET apps reach an idle message
           loop before their main window exists.)
  steady   Launches the app (or attaches with -AttachPid), waits -WarmupSeconds, then measures
           -Seconds: CPU ms per second (cycle counter), user and kernel ms per second, memory
           and object counts at the end.
  switch   Launches the app and clicks each -Click button twice (first visit, then again),
           timing each click until the window has repainted.
  soak     Launches or attaches, then for -Minutes clicks the -Click buttons in turn and
           minimizes and restores the window once a round, recording memory and counts each round.

With -CompareExe (startup, steady, switch), runs alternate between the two apps (A then B, then
B then A) so both see the same machine conditions, and the summary shows medians side by side.

Point -Exe at a test build with its own identity (data folder, single-instance name), never at
an installed copy the user depends on: the script closes every window it launches. Clicking a
window of an elevated process from an unelevated shell is blocked by Windows.

Metrics:
  CpuMsPerSec          QueryProcessCycleTime delta / measured cycle-counter rate / wall time
  User/KernelMsPerSec  Process times: they tick in ~15.6 ms steps, so use them only for the
                       split between user and kernel time, over long windows
  PrivateWorkingSetMB  WorkingSetPrivateSize from NtQuerySystemInformation (Task Manager's Memory)
  WorkingSetMB         GetProcessMemoryInfo working set; PrivateBytesMB is its PrivateUsage
  Handles, Threads     NtQuerySystemInformation; Gdi, User from GetGuiResources
  Dlls                 EnumProcessModulesEx(LIST_MODULES_ALL); -1 when access is denied

.EXAMPLE
pwsh -File measure-app.ps1 -Exe C:\build\AppRust.exe -Env "APP_DEV=bench" -Title "App Rust (bench)" -Mode startup -Runs 10

.EXAMPLE
pwsh -File measure-app.ps1 -Exe C:\build\AppRust.exe -Env "APP_DEV=bench" -CompareExe C:\csbench\App.exe -Mode steady -Runs 3 -Seconds 15 -Width 1180 -Height 760

.EXAMPLE
pwsh -File measure-app.ps1 -AttachPid 1234 -Mode steady -Runs 1 -Seconds 10

.EXAMPLE
pwsh -File measure-app.ps1 -Exe C:\build\AppRust.exe -Mode soak -Minutes 4 -Click "Home,Reports,Settings"
#>
[CmdletBinding()]
param(
    # App A: the executable, its arguments, extra environment ("NAME=value;NAME2=value2"), the
    # exact title of its main window (default: its largest visible top-level window), the file it
    # appends "first_frame_ms=..." lines to, and a label for the results.
    [string]$Exe,
    [string]$Arguments = '',
    [string]$Env = '',
    [string]$Title = '',
    [string]$FirstFrameLog = '',
    [string]$Label = '',

    # App B, measured alternately with A.
    [string]$CompareExe = '',
    [string]$CompareArguments = '',
    [string]$CompareEnv = '',
    [string]$CompareTitle = '',
    [string]$CompareFirstFrameLog = '',
    [string]$CompareLabel = '',

    # Measure a running process instead of launching one (steady and soak only).
    [int]$AttachPid = 0,

    [ValidateSet('startup', 'steady', 'switch', 'soak')]
    [string]$Mode = 'steady',
    [int]$Runs = 3,
    [int]$WarmupSeconds = 5,
    [int]$Seconds = 15,
    [double]$Minutes = 4,
    # Comma-separated texts of the buttons to click (switch and soak).
    [string]$Click = '',
    [int]$SettleMs = 1200,
    # Resize the main window after launch (0 = leave it). Apps may clamp the size.
    [int]$Width = 0,
    [int]$Height = 0,
    [int]$TimeoutSeconds = 20,
    # Also append every record to this file, one JSON object per line.
    [string]$OutFile = ''
)

$ErrorActionPreference = 'Stop'
# pwsh -File passes "a,b" as one string.
$clickTargets = @($Click -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })

if (-not $Exe -and -not $AttachPid) { throw 'Give -Exe, or -AttachPid for a running process.' }
if ($AttachPid -and $Mode -in 'startup', 'switch') { throw "Mode $Mode launches the app; use -Exe." }
if ($AttachPid -and $CompareExe) { throw '-CompareExe needs launched apps; drop -AttachPid.' }
if ($Mode -eq 'soak' -and $CompareExe) { throw 'Soak one app at a time.' }
if ($Mode -in 'switch', 'soak' -and $clickTargets.Count -eq 0) { throw "Mode $Mode needs -Click with the button texts to click." }

if (-not ('MeasureAppNative' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class MeasureAppNative
{
    public sealed class Snapshot
    {
        public long PrivateBytes, WorkingSet, PrivateWorkingSet;
        public int Handles, Threads, Gdi, User, Dlls;
        public ulong Cycles;
        public long KernelTicks, UserTicks;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct ProcessMemoryCounters
    {
        public uint Size, PageFaultCount;
        public UIntPtr PeakWorkingSetSize, WorkingSetSize, QuotaPeakPagedPoolUsage, QuotaPagedPoolUsage,
            QuotaPeakNonPagedPoolUsage, QuotaNonPagedPoolUsage, PagefileUsage, PeakPagefileUsage, PrivateUsage;
    }

    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }

    delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);

    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, EnumProc callback, IntPtr lParam);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] static extern uint GetGuiResources(IntPtr process, uint flags);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr hwnd, int cmd);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] static extern bool RedrawWindow(IntPtr hwnd, IntPtr rect, IntPtr region, uint flags);
    [DllImport("kernel32.dll")] static extern bool QueryProcessCycleTime(IntPtr process, out ulong cycles);
    [DllImport("kernel32.dll")] static extern bool QueryThreadCycleTime(IntPtr thread, out ulong cycles);
    [DllImport("kernel32.dll")] static extern IntPtr GetCurrentThread();
    [DllImport("kernel32.dll")] static extern bool GetProcessTimes(IntPtr process, out long creation, out long exit, out long kernel, out long user);
    [DllImport("kernel32.dll")] static extern void GetSystemTimePreciseAsFileTime(out long time);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle, uint milliseconds);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("psapi.dll")] static extern bool GetProcessMemoryInfo(IntPtr process, ref ProcessMemoryCounters counters, uint size);
    [DllImport("psapi.dll")] static extern bool EnumProcessModulesEx(IntPtr process, IntPtr[] modules, int size, out int needed, uint filter);
    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int infoClass, IntPtr buffer, int length, out int returned);
    [DllImport("winmm.dll")] static extern uint timeBeginPeriod(uint period);
    [DllImport("winmm.dll")] static extern uint timeEndPeriod(uint period);

    /// <summary>100 ns ticks since 1601, like process creation times.</summary>
    public static long Now() { long t; GetSystemTimePreciseAsFileTime(out t); return t; }

    public static long CreationTime(IntPtr process)
    {
        long creation, exit, kernel, user;
        GetProcessTimes(process, out creation, out exit, out kernel, out user);
        return creation;
    }

    /// <summary>A handle good enough for measuring; also works for elevated processes, without DLL counts.</summary>
    public static IntPtr OpenForMeasure(int pid)
    {
        IntPtr handle = OpenProcess(0x0400 | 0x0010, false, pid); // QUERY_INFORMATION | VM_READ
        if (handle == IntPtr.Zero) handle = OpenProcess(0x1000, false, pid); // QUERY_LIMITED_INFORMATION
        return handle;
    }

    /// <summary>The visible top-level window of the process titled exactly <paramref name="title"/>, or,
    /// with no title, its largest visible unowned top-level window with a caption.</summary>
    public static IntPtr FindTopWindow(int pid, string title)
    {
        IntPtr best = IntPtr.Zero;
        long bestArea = -1;
        StringBuilder text = new StringBuilder(512);
        EnumWindows(delegate (IntPtr hwnd, IntPtr l)
        {
            uint owner;
            GetWindowThreadProcessId(hwnd, out owner);
            if (owner != pid || !IsWindowVisible(hwnd)) return true;
            text.Length = 0;
            GetWindowTextW(hwnd, text, text.Capacity);
            string caption = text.ToString();
            if (!string.IsNullOrEmpty(title))
            {
                if (caption == title) { best = hwnd; return false; }
                return true;
            }
            if (caption.Length == 0 || GetWindow(hwnd, 4) != IntPtr.Zero) return true; // GW_OWNER
            Rect r;
            GetWindowRect(hwnd, out r);
            long area = (long)(r.Right - r.Left) * (r.Bottom - r.Top);
            if (area > bestArea) { bestArea = area; best = hwnd; }
            return true;
        }, IntPtr.Zero);
        return best;
    }

    /// <summary>Polls at 1 ms for the window. Returns the time it was found, 0 on timeout, -1 if the process exited.</summary>
    public static long WaitForWindow(IntPtr process, int pid, string title, int timeoutMs, out IntPtr hwnd)
    {
        hwnd = IntPtr.Zero;
        timeBeginPeriod(1);
        try
        {
            long deadline = Now() + (long)timeoutMs * 10000;
            while (Now() < deadline)
            {
                hwnd = FindTopWindow(pid, title);
                if (hwnd != IntPtr.Zero) return Now();
                if (WaitForSingleObject(process, 0) == 0) return -1;
                Thread.Sleep(1);
            }
            return 0;
        }
        finally { timeEndPeriod(1); }
    }

    public static IntPtr FindChild(IntPtr parent, string text)
    {
        IntPtr found = IntPtr.Zero;
        StringBuilder buffer = new StringBuilder(256);
        EnumChildWindows(parent, delegate (IntPtr hwnd, IntPtr l)
        {
            if (!IsWindowVisible(hwnd)) return true;
            buffer.Length = 0;
            GetWindowTextW(hwnd, buffer, buffer.Capacity);
            if (buffer.ToString() != text) return true;
            found = hwnd;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    /// <summary>BM_CLICK, then a forced repaint of the whole window. Milliseconds, or -1 if the click timed out.</summary>
    public static double ClickAndPaint(IntPtr button, IntPtr top, uint timeoutMs)
    {
        long start = Now();
        IntPtr result;
        if (SendMessageTimeoutW(button, 0x00F5, IntPtr.Zero, IntPtr.Zero, 0x0002, timeoutMs, out result) == IntPtr.Zero) return -1;
        RedrawWindow(top, IntPtr.Zero, IntPtr.Zero, 0x0100 | 0x0080); // RDW_UPDATENOW | RDW_ALLCHILDREN
        return (Now() - start) / 10000.0;
    }

    public static void Close(IntPtr hwnd) { PostMessageW(hwnd, 0x0010, IntPtr.Zero, IntPtr.Zero); }

    public static void Show(IntPtr hwnd, int command) { ShowWindow(hwnd, command); }

    public static string Resize(IntPtr hwnd, int width, int height)
    {
        if (width > 0 && height > 0) SetWindowPos(hwnd, IntPtr.Zero, 0, 0, width, height, 0x0002 | 0x0004 | 0x0010);
        return Size(hwnd);
    }

    public static string Size(IntPtr hwnd)
    {
        Rect r;
        GetWindowRect(hwnd, out r);
        return (r.Right - r.Left) + "x" + (r.Bottom - r.Top);
    }

    public static Snapshot Take(IntPtr process, int pid)
    {
        Snapshot s = new Snapshot();
        ProcessMemoryCounters memory = new ProcessMemoryCounters();
        memory.Size = (uint)Marshal.SizeOf(typeof(ProcessMemoryCounters));
        if (GetProcessMemoryInfo(process, ref memory, memory.Size))
        {
            s.PrivateBytes = (long)memory.PrivateUsage.ToUInt64();
            s.WorkingSet = (long)memory.WorkingSetSize.ToUInt64();
        }
        s.Gdi = (int)GetGuiResources(process, 0);
        s.User = (int)GetGuiResources(process, 1);
        QueryProcessCycleTime(process, out s.Cycles);
        long creation, exit;
        GetProcessTimes(process, out creation, out exit, out s.KernelTicks, out s.UserTicks);
        s.Dlls = ModuleCount(process);
        ReadSystemProcessInfo(pid, s);
        return s;
    }

    public static int ModuleCount(IntPtr process)
    {
        int needed;
        if (!EnumProcessModulesEx(process, null, 0, out needed, 3)) return -1; // LIST_MODULES_ALL
        return needed / IntPtr.Size;
    }

    // SYSTEM_PROCESS_INFORMATION on x64: NumberOfThreads at 4, WorkingSetPrivateSize at 8,
    // UniqueProcessId at 0x50, HandleCount at 0x60.
    static void ReadSystemProcessInfo(int pid, Snapshot s)
    {
        int size = 1 << 20;
        for (int attempt = 0; attempt < 6; attempt++)
        {
            IntPtr buffer = Marshal.AllocHGlobal(size);
            try
            {
                int needed;
                int status = NtQuerySystemInformation(5, buffer, size, out needed);
                if (status == unchecked((int)0xC0000004)) { size = Math.Max(size * 2, needed + 65536); continue; }
                if (status != 0) return;
                long offset = 0;
                while (true)
                {
                    IntPtr entry = new IntPtr(buffer.ToInt64() + offset);
                    if (Marshal.ReadIntPtr(entry, 0x50).ToInt64() == pid)
                    {
                        s.Threads = Marshal.ReadInt32(entry, 4);
                        s.PrivateWorkingSet = Marshal.ReadInt64(entry, 8);
                        s.Handles = Marshal.ReadInt32(entry, 0x60);
                        return;
                    }
                    int next = Marshal.ReadInt32(entry, 0);
                    if (next == 0) return;
                    offset += next;
                }
            }
            finally { Marshal.FreeHGlobal(buffer); }
        }
    }

    /// <summary>Ticks per second of the counter QueryProcessCycleTime reports, measured by spinning.</summary>
    public static double CycleHz()
    {
        ulong c0, c1;
        long t0 = Now();
        QueryThreadCycleTime(GetCurrentThread(), out c0);
        while (Now() - t0 < 4000000) { }
        QueryThreadCycleTime(GetCurrentThread(), out c1);
        return (c1 - c0) / ((Now() - t0) / 1e7);
    }
}
'@
}

function ConvertTo-EnvTable([string]$text) {
    $table = [ordered]@{}
    foreach ($pair in ($text -split ';')) {
        if (-not $pair.Trim()) { continue }
        $name, $value = $pair -split '=', 2
        $table[$name.Trim()] = $value
    }
    $table
}

function New-AppSpec([string]$path, [string]$arguments, [string]$envText, [string]$title, [string]$log, [string]$label, [string]$fallback) {
    $full = (Resolve-Path -LiteralPath $path).Path
    [pscustomobject]@{
        Label = if ($label) { $label } else { $fallback }
        Exe = $full; Arguments = $arguments; Env = (ConvertTo-EnvTable $envText); Title = $title; Log = $log
    }
}

$apps = @()
if ($Exe) {
    $apps += New-AppSpec $Exe $Arguments $Env $Title $FirstFrameLog $Label ([IO.Path]::GetFileNameWithoutExtension($Exe))
}
if ($CompareExe) {
    $fallback = [IO.Path]::GetFileNameWithoutExtension($CompareExe)
    if ($fallback -eq $apps[0].Label) { $apps[0].Label = 'A'; $fallback = 'B' }
    $apps += New-AppSpec $CompareExe $CompareArguments $CompareEnv $CompareTitle $CompareFirstFrameLog $CompareLabel $fallback
}

$cycleHz = [MeasureAppNative]::CycleHz()
Write-Host ("Cycle counter: {0:N0} per second. Mode {1}." -f $cycleHz, $Mode)
$records = [System.Collections.Generic.List[object]]::new()

function Save-Record($record) {
    $records.Add([pscustomobject]$record)
    $json = $record | ConvertTo-Json -Compress
    Write-Host $json
    if ($OutFile) { Add-Content -LiteralPath $OutFile -Value $json }
}

function Read-FirstFrame($app, [long]$offset) {
    if (-not $app.Log) { return $null }
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        if (Test-Path -LiteralPath $app.Log) {
            $stream = [IO.File]::Open($app.Log, 'Open', 'Read', 'ReadWrite')
            try {
                if ($stream.Length -gt $offset) {
                    [void]$stream.Seek($offset, 'Begin')
                    $text = [IO.StreamReader]::new($stream).ReadToEnd()
                    $match = [regex]::Match($text, 'first_frame_ms=([\d.]+)(?:\s+cpu_ms=([\d.]+))?(?:\s+private_kb=(\d+))?(?:\s+working_set_kb=(\d+))?')
                    if ($match.Success) {
                        $result = [ordered]@{ FirstFrameMs = [double]$match.Groups[1].Value }
                        if ($match.Groups[2].Success) { $result.FirstFrameCpuMs = [double]$match.Groups[2].Value }
                        if ($match.Groups[3].Success) { $result.FirstFramePrivateMB = [math]::Round([double]$match.Groups[3].Value / 1024, 2) }
                        return $result
                    }
                }
            }
            finally { $stream.Dispose() }
        }
        Start-Sleep -Milliseconds 25
    }
    $null
}

function Start-AppRun($app) {
    $offset = if ($app.Log -and (Test-Path -LiteralPath $app.Log)) { (Get-Item -LiteralPath $app.Log).Length } else { 0 }
    $info = [System.Diagnostics.ProcessStartInfo]::new($app.Exe, $app.Arguments)
    $info.UseShellExecute = $false
    $info.WorkingDirectory = Split-Path -Parent $app.Exe
    foreach ($name in $app.Env.Keys) { $info.Environment[$name] = $app.Env[$name] }
    $process = [System.Diagnostics.Process]::Start($info)
    $created = [MeasureAppNative]::CreationTime($process.Handle)
    $hwnd = [IntPtr]::Zero
    $shownAt = [MeasureAppNative]::WaitForWindow($process.Handle, $process.Id, $app.Title, $TimeoutSeconds * 1000, [ref]$hwnd)
    if ($shownAt -le 0) {
        if (-not $process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $why = if ($shownAt -lt 0) { "exited with code $($process.ExitCode)" } else { "showed no window within $TimeoutSeconds s" }
        throw "$($app.Label) $why$(if ($app.Title) { " (looking for the title '$($app.Title)')" })."
    }
    [pscustomobject]@{
        App = $app; Process = $process; Handle = $process.Handle; Hwnd = $hwnd; LogOffset = $offset
        WindowMs = [math]::Round(($shownAt - $created) / 10000.0, 1)
    }
}

function Stop-AppRun($run) {
    $process = $run.Process
    if (-not $process.HasExited) {
        [MeasureAppNative]::Close($run.Hwnd)
        if (-not $process.WaitForExit(10000)) { $process.Kill(); $process.WaitForExit(); return 'killed' }
    }
    $process.ExitCode
}

function Join-Record($record, $more) {
    foreach ($entry in $more.GetEnumerator()) { $record[$entry.Key] = $entry.Value }
    $record
}

function Get-Counts($handle, [int]$processId) {
    $s = [MeasureAppNative]::Take($handle, $processId)
    [ordered]@{
        PrivateWorkingSetMB = [math]::Round($s.PrivateWorkingSet / 1MB, 2)
        WorkingSetMB = [math]::Round($s.WorkingSet / 1MB, 2)
        PrivateBytesMB = [math]::Round($s.PrivateBytes / 1MB, 2)
        Handles = $s.Handles; Threads = $s.Threads; Gdi = $s.Gdi; User = $s.User; Dlls = $s.Dlls
    }
}

function Measure-Span($handle, [int]$processId, [int]$seconds) {
    $s0 = [MeasureAppNative]::Take($handle, $processId); $t0 = [MeasureAppNative]::Now()
    Start-Sleep -Seconds $seconds
    $s1 = [MeasureAppNative]::Take($handle, $processId); $t1 = [MeasureAppNative]::Now()
    $wall = ($t1 - $t0) / 1e7
    $result = [ordered]@{
        CpuMsPerSec = [math]::Round(($s1.Cycles - $s0.Cycles) / $cycleHz * 1000 / $wall, 3)
        UserMsPerSec = [math]::Round(($s1.UserTicks - $s0.UserTicks) / 1e4 / $wall, 3)
        KernelMsPerSec = [math]::Round(($s1.KernelTicks - $s0.KernelTicks) / 1e4 / $wall, 3)
    }
    foreach ($entry in (Get-Counts $handle $processId).GetEnumerator()) { $result[$entry.Key] = $entry.Value }
    $result
}

# Alternate the order every run so drift on the machine affects both apps alike.
function Get-Order([int]$index) { if ($apps.Count -lt 2 -or $index % 2 -eq 0) { $apps } else { @($apps[1], $apps[0]) } }

function Get-Median([object[]]$values) {
    $numbers = @($values | Where-Object { $null -ne $_ -and $_ -ge 0 } | ForEach-Object { [double]$_ } | Sort-Object)
    if ($numbers.Count -eq 0) { return $null }
    $middle = [int][math]::Floor($numbers.Count / 2)
    if ($numbers.Count % 2) { $numbers[$middle] } else { ($numbers[$middle - 1] + $numbers[$middle]) / 2 }
}

function Write-Summary([string[]]$metrics, [string]$groupBy) {
    $groups = $records | Group-Object { "$($_.$groupBy)" }
    $rows = foreach ($group in $groups) {
        foreach ($metric in $metrics) {
            $row = [ordered]@{ $groupBy = $group.Name; Metric = $metric }
            $medians = @()
            foreach ($app in $apps) {
                $median = Get-Median @($group.Group | Where-Object App -eq $app.Label | ForEach-Object { $_.$metric })
                $row[$app.Label] = if ($null -eq $median) { '' } else { [math]::Round($median, 2) }
                $medians += $median
            }
            if ($apps.Count -eq 2 -and $medians[0] -and $null -ne $medians[1]) { $row["$($apps[1].Label)/$($apps[0].Label)"] = [math]::Round($medians[1] / $medians[0], 2) }
            if (@($row.Values | Select-Object -Skip 2 | Where-Object { $_ -ne '' }).Count) { [pscustomobject]$row }
        }
    }
    Write-Host "`nMedians:"
    $rows | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
}

$counts = 'PrivateWorkingSetMB', 'WorkingSetMB', 'PrivateBytesMB', 'Handles', 'Threads', 'Gdi', 'User', 'Dlls'

switch ($Mode) {
    'startup' {
        for ($i = 0; $i -lt $Runs; $i++) {
            foreach ($app in (Get-Order $i)) {
                $run = Start-AppRun $app
                Start-Sleep -Milliseconds 1000
                $record = [ordered]@{ Mode = 'startup'; App = $app.Label; Run = $i + 1; WindowMs = $run.WindowMs }
                $frame = Read-FirstFrame $app $run.LogOffset
                if ($frame) { foreach ($entry in $frame.GetEnumerator()) { $record[$entry.Key] = $entry.Value } }
                foreach ($entry in (Get-Counts $run.Handle $run.Process.Id).GetEnumerator()) { $record[$entry.Key] = $entry.Value }
                $record.Window = [MeasureAppNative]::Size($run.Hwnd)
                $record.ExitCode = Stop-AppRun $run
                Save-Record $record
                Start-Sleep -Milliseconds 700
            }
        }
        Write-Summary (@('WindowMs', 'FirstFrameMs', 'FirstFrameCpuMs', 'FirstFramePrivateMB') + $counts) 'Mode'
    }
    'steady' {
        if ($AttachPid) {
            $process = Get-Process -Id $AttachPid
            $handle = [MeasureAppNative]::OpenForMeasure($AttachPid)
            if ($handle -eq [IntPtr]::Zero) { throw "Cannot open process $AttachPid for measuring." }
            $apps = @([pscustomobject]@{ Label = $process.ProcessName })
            for ($i = 0; $i -lt $Runs; $i++) {
                $record = [ordered]@{ Mode = 'steady'; App = $process.ProcessName; Run = $i + 1; Pid = $AttachPid }
                foreach ($entry in (Measure-Span $handle $AttachPid $Seconds).GetEnumerator()) { $record[$entry.Key] = $entry.Value }
                Save-Record $record
            }
        }
        else {
            for ($i = 0; $i -lt $Runs; $i++) {
                foreach ($app in (Get-Order $i)) {
                    $run = Start-AppRun $app
                    $size = [MeasureAppNative]::Resize($run.Hwnd, $Width, $Height)
                    Start-Sleep -Seconds $WarmupSeconds
                    $record = [ordered]@{ Mode = 'steady'; App = $app.Label; Run = $i + 1 }
                    foreach ($entry in (Measure-Span $run.Handle $run.Process.Id $Seconds).GetEnumerator()) { $record[$entry.Key] = $entry.Value }
                    $record.Window = $size
                    $record.ExitCode = Stop-AppRun $run
                    Save-Record $record
                    Start-Sleep -Seconds 2
                }
            }
        }
        Write-Summary (@('CpuMsPerSec', 'UserMsPerSec', 'KernelMsPerSec') + $counts) 'Mode'
    }
    'switch' {
        for ($i = 0; $i -lt $Runs; $i++) {
            foreach ($app in (Get-Order $i)) {
                $run = Start-AppRun $app
                [void][MeasureAppNative]::Resize($run.Hwnd, $Width, $Height)
                Start-Sleep -Seconds $WarmupSeconds
                foreach ($pass in 'first', 'again') {
                    foreach ($target in $clickTargets) {
                        $button = [MeasureAppNative]::FindChild($run.Hwnd, $target)
                        if ($button -eq [IntPtr]::Zero) { Stop-AppRun $run | Out-Null; throw "$($app.Label): no visible control with the text '$target'." }
                        $ms = [MeasureAppNative]::ClickAndPaint($button, $run.Hwnd, 10000)
                        Save-Record ([ordered]@{ Mode = 'switch'; App = $app.Label; Run = $i + 1; Target = $target; Pass = $pass; SwitchMs = [math]::Round($ms, 2) })
                        Start-Sleep -Milliseconds $SettleMs
                    }
                }
                Stop-AppRun $run | Out-Null
                Start-Sleep -Seconds 1
            }
        }
        foreach ($record in $records) { $record | Add-Member -NotePropertyName Step -NotePropertyValue "$($record.Target) ($($record.Pass))" }
        Write-Summary @('SwitchMs') 'Step'
    }
    'soak' {
        $owned = -not $AttachPid
        if ($owned) {
            $run = Start-AppRun $apps[0]
            $handle = $run.Handle; $processId = $run.Process.Id; $hwnd = $run.Hwnd; $label = $apps[0].Label
        }
        else {
            $processId = $AttachPid
            $handle = [MeasureAppNative]::OpenForMeasure($AttachPid)
            $hwnd = [MeasureAppNative]::FindTopWindow($AttachPid, $Title)
            $label = (Get-Process -Id $AttachPid).ProcessName
            if ($hwnd -eq [IntPtr]::Zero) { throw "Process $AttachPid has no matching visible window." }
        }
        try {
            [void][MeasureAppNative]::Resize($hwnd, $Width, $Height)
            Save-Record (Join-Record ([ordered]@{ Mode = 'soak'; App = $label; Round = 0 }) (Get-Counts $handle $processId))
            $stop = (Get-Date).AddMinutes($Minutes)
            $round = 0
            while ((Get-Date) -lt $stop) {
                $round++
                foreach ($target in $clickTargets) {
                    $button = [MeasureAppNative]::FindChild($hwnd, $target)
                    if ($button -eq [IntPtr]::Zero) { throw "No visible control with the text '$target'." }
                    [void][MeasureAppNative]::ClickAndPaint($button, $hwnd, 10000)
                    Start-Sleep -Milliseconds $SettleMs
                }
                # Minimize and restore once a round: suspend and resume paths, buffer release.
                [MeasureAppNative]::Show($hwnd, 6); Start-Sleep -Milliseconds 600
                [MeasureAppNative]::Show($hwnd, 9); Start-Sleep -Milliseconds 600
                Save-Record (Join-Record ([ordered]@{ Mode = 'soak'; App = $label; Round = $round }) (Get-Counts $handle $processId))
            }
        }
        finally {
            if ($owned) { $exit = Stop-AppRun $run; Write-Host "Exit code: $exit" }
        }
        # Round 0 is before any screen was opened; lazily created screens make round 1 jump once.
        # Compare from round 1 on: steady growth after every screen exists suggests a leak.
        $rounds = @($records | Where-Object { $_.Round -ge 1 })
        if ($rounds.Count -lt 3) { Write-Warning 'Fewer than 3 rounds: run longer (-Minutes) for a leak verdict.'; return }
        $third = [math]::Max(1, [int][math]::Floor($rounds.Count / 3))
        Write-Host "`nRounds 1-$($rounds.Count): first third vs last third (medians). 'rising' suggests a leak:"
        $rows = foreach ($metric in 'PrivateWorkingSetMB', 'PrivateBytesMB', 'Handles', 'Gdi', 'User', 'Threads') {
            $early = Get-Median @($rounds | Select-Object -First $third | ForEach-Object { $_.$metric })
            $late = Get-Median @($rounds | Select-Object -Last $third | ForEach-Object { $_.$metric })
            $growth = if ($early) { [math]::Round(($late - $early) / $early * 100, 1) } else { $null }
            # Rising: over 10% and more than noise (half a megabyte, or five objects).
            $noise = if ($metric -like '*MB') { 0.5 } else { 5 }
            $verdict = if ($null -ne $growth -and $growth -gt 10 -and ($late - $early) -ge $noise) { 'rising' } else { 'flat' }
            [pscustomobject]@{ Metric = $metric; Early = $early; Late = $late; GrowthPct = $growth; Verdict = $verdict }
        }
        $rows | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
    }
}
