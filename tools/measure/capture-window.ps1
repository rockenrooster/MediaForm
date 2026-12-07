# Vendored from the owner's csharp-to-rust skill (scripts\capture-window.ps1), unchanged below this line.
<#
.SYNOPSIS
Screenshots an app's main window, and each screen reached by clicking named buttons, for a
side-by-side parity review of the original app and its port.

.DESCRIPTION
Launches -Exe (or uses the running process -AttachPid), waits for its main window, optionally
resizes it, then saves "start.png" and one PNG after clicking each -Click button. PrintWindow
with PW_RENDERFULLCONTENT captures even on a disconnected session or behind other windows. An
app this script launched is closed afterwards.

Set the app's theme and other settings through its settings file before launching; capture
light and dark separately, the original and the port with the same size and settings.

Point -Exe at a test build with its own identity, never at an installed copy the user relies on.

.EXAMPLE
pwsh -File capture-window.ps1 -Exe C:\build\AppRust.exe -Env "APP_DEV=dev" -Title "App Rust (dev)" -Click "Home,Reports,Settings" -Width 1180 -Height 760 -OutDir C:\shots\port-light

.EXAMPLE
pwsh -File capture-window.ps1 -AttachPid 4242 -OutDir C:\shots\now
#>
[CmdletBinding()]
param(
    [string]$Exe,
    [string]$Arguments = '',
    # Extra environment for the launched app: "NAME=value;NAME2=value2".
    [string]$Env = '',
    # Exact title of the main window; default: the largest visible top-level window with a caption.
    [string]$Title = '',
    [int]$AttachPid = 0,
    # Comma-separated texts of the buttons to click, one screenshot after each.
    [string]$Click = '',
    [Parameter(Mandatory)] [string]$OutDir,
    # Prepended to every file name, for example "dark-".
    [string]$Prefix = '',
    [int]$Width = 0,
    [int]$Height = 0,
    [int]$SettleMs = 1500,
    [int]$TimeoutSeconds = 20
)

$ErrorActionPreference = 'Stop'
if (-not $Exe -and -not $AttachPid) { throw 'Give -Exe, or -AttachPid for a running process.' }
$targets = @($Click -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })
Add-Type -AssemblyName System.Drawing

if (-not ('CaptureWindowNative' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class CaptureWindowNative
{
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }

    delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);

    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, EnumProc callback, IntPtr lParam);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(IntPtr hwnd, StringBuilder text, int max);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr hwnd, uint msg, IntPtr w, IntPtr l, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int cx, int cy, uint flags);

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

    /// <summary>BM_CLICK; false if the window did not handle it within the timeout.</summary>
    public static bool Click(IntPtr button)
    {
        IntPtr result;
        return SendMessageTimeoutW(button, 0x00F5, IntPtr.Zero, IntPtr.Zero, 0x0002, 10000, out result) != IntPtr.Zero;
    }

    public static void Resize(IntPtr hwnd, int width, int height)
    {
        if (width > 0 && height > 0) SetWindowPos(hwnd, IntPtr.Zero, 0, 0, width, height, 0x0002 | 0x0004 | 0x0010);
    }

    public static void Close(IntPtr hwnd) { PostMessageW(hwnd, 0x0010, IntPtr.Zero, IntPtr.Zero); }
}
'@
}

function Save-Shot([IntPtr]$hwnd, [string]$name) {
    $rect = New-Object CaptureWindowNative+Rect
    [void][CaptureWindowNative]::GetWindowRect($hwnd, [ref]$rect)
    $width = $rect.Right - $rect.Left; $height = $rect.Bottom - $rect.Top
    $bitmap = [System.Drawing.Bitmap]::new($width, $height)
    try {
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $hdc = $graphics.GetHdc()
        try { [void][CaptureWindowNative]::PrintWindow($hwnd, $hdc, 2) } # PW_RENDERFULLCONTENT
        finally { $graphics.ReleaseHdc($hdc); $graphics.Dispose() }
        $file = Join-Path $OutDir ("$Prefix$name" -replace '[\\/:*?"<>|]', '' -replace '\s+', '_')
        $path = "$file.png"
        $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
        Write-Host "Saved $path (${width}x${height})"
    }
    finally { $bitmap.Dispose() }
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$process = $null
if ($AttachPid) {
    $processId = $AttachPid
}
else {
    $info = [System.Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $Exe).Path, $Arguments)
    $info.UseShellExecute = $false
    $info.WorkingDirectory = Split-Path -Parent $info.FileName
    foreach ($pair in ($Env -split ';')) {
        if (-not $pair.Trim()) { continue }
        $name, $value = $pair -split '=', 2
        $info.Environment[$name.Trim()] = $value
    }
    $process = [System.Diagnostics.Process]::Start($info)
    $processId = $process.Id
}

try {
    $hwnd = [IntPtr]::Zero
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ($hwnd -eq [IntPtr]::Zero -and (Get-Date) -lt $deadline) {
        if ($process -and $process.HasExited) { throw "The app exited with code $($process.ExitCode) before showing a window." }
        $hwnd = [CaptureWindowNative]::FindTopWindow($processId, $Title)
        if ($hwnd -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 50 }
    }
    if ($hwnd -eq [IntPtr]::Zero) { throw "No window$(if ($Title) { " titled '$Title'" }) appeared within $TimeoutSeconds s." }

    [CaptureWindowNative]::Resize($hwnd, $Width, $Height)
    Start-Sleep -Milliseconds $SettleMs
    Save-Shot $hwnd 'start'
    foreach ($target in $targets) {
        $button = [CaptureWindowNative]::FindChild($hwnd, $target)
        if ($button -eq [IntPtr]::Zero) { Write-Warning "No visible control with the text '$target'; skipped."; continue }
        if (-not [CaptureWindowNative]::Click($button)) { Write-Warning "'$target' did not respond within 10 s." }
        Start-Sleep -Milliseconds $SettleMs
        Save-Shot $hwnd $target
    }
}
finally {
    if ($process -and -not $process.HasExited) {
        if ($hwnd -ne [IntPtr]::Zero) { [CaptureWindowNative]::Close($hwnd) }
        if (-not $process.WaitForExit(10000)) { $process.Kill(); Write-Warning 'The app had to be killed.' }
    }
    if ($process) { Write-Host "Exit code: $($process.ExitCode)" }
}
