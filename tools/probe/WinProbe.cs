// Window helpers for the PowerShell test scripts (loaded with Add-Type). Development tool only.
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;

public static class WinProbe
{
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string cls, string title);
    [DllImport("user32.dll")] public static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern uint RegisterWindowMessageW(string s);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    // The process that owns the foreground window (0 if none): a test's player must never be it.
    public static uint ForegroundPid() { uint pid = 0; IntPtr h = GetForegroundWindow(); if (h != IntPtr.Zero) GetWindowThreadProcessId(h, out pid); return pid; }
    [StructLayout(LayoutKind.Sequential)] public struct LASTINPUTINFO { public uint cbSize, dwTime; }
    [DllImport("user32.dll")] public static extern bool GetLastInputInfo(ref LASTINPUTINFO li);
    // The tick of the last keyboard or mouse input in the session: a change means someone is using the PC.
    public static uint LastInputTick() { var li = new LASTINPUTINFO { cbSize = 8 }; GetLastInputInfo(ref li); return li.dwTime; }
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern IntPtr GetDC(IntPtr h);
    [DllImport("user32.dll")] public static extern int ReleaseDC(IntPtr h, IntPtr dc);
    [DllImport("gdi32.dll")] public static extern bool BitBlt(IntPtr dst, int x, int y, int w, int h, IntPtr src, int sx, int sy, uint rop);

    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }

    public static IntPtr Find(string title) { return FindWindowW("MediaForm.Main", title); }

    // MediaForm's main window in a process (its title starts with the file's name once one plays).
    public static IntPtr FindByProcess(uint pid)
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows((h, l) => {
            uint owner; GetWindowThreadProcessId(h, out owner);
            if (owner == pid) {
                var sb = new System.Text.StringBuilder(64);
                GetClassNameW(h, sb, sb.Capacity);
                if (sb.ToString() == "MediaForm.Main") { found = h; return false; }
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int n);

    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int i);
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);

    // Off-screen area: to the right of the whole virtual screen.
    public static int OffscreenX() { return GetSystemMetrics(76) + GetSystemMetrics(78) + 400; } // SM_XVIRTUALSCREEN + SM_CXVIRTUALSCREEN
    public static int OffscreenY() { return GetSystemMetrics(77); }                                  // SM_YVIRTUALSCREEN

    // Moves every visible top-level window of a process off-screen without activating it.
    public static int MoveProcessOffscreen(uint pid)
    {
        int moved = 0;
        int right = GetSystemMetrics(76) + GetSystemMetrics(78);
        EnumWindows((h, l) => {
            uint owner; GetWindowThreadProcessId(h, out owner);
            if (owner == pid && IsWindowVisible(h)) {
                RECT r; GetWindowRect(h, out r);
                if (r.Left < right) { SetWindowPos(h, IntPtr.Zero, OffscreenX(), OffscreenY(), 0, 0, 0x0001 | 0x0004 | 0x0010); moved++; }
            }
            return true;
        }, IntPtr.Zero);
        return moved;
    }

    public static uint Dump(IntPtr h)
    {
        uint m = RegisterWindowMessageW("MediaForm.Dump");
        return (uint)SendMessageW(h, m, IntPtr.Zero, IntPtr.Zero).ToInt64();
    }

    public static void Key(IntPtr h, int vk)
    {
        PostMessageW(h, 0x0100, (IntPtr)vk, IntPtr.Zero); // WM_KEYDOWN
        PostMessageW(h, 0x0101, (IntPtr)vk, (IntPtr)unchecked((int)0xC0000001)); // WM_KEYUP
    }

    public static void Resize(IntPtr h, int x, int y, int w, int hh)
    {
        SetWindowPos(h, IntPtr.Zero, x, y, w, hh, 0x0004 | 0x0010); // NOZORDER | NOACTIVATE
    }

    // Client area through PrintWindow with PW_RENDERFULLCONTENT.
    public static Bitmap CapturePrint(IntPtr h)
    {
        RECT wr; GetWindowRect(h, out wr);
        int w = wr.Right - wr.Left, hh = wr.Bottom - wr.Top;
        var bmp = new Bitmap(w, hh, PixelFormat.Format32bppArgb);
        using (var g = Graphics.FromImage(bmp))
        {
            IntPtr dc = g.GetHdc();
            PrintWindow(h, dc, 2);
            g.ReleaseHdc(dc);
        }
        return bmp;
    }

    // Client area copied from the screen (the window must be visible and on top).
    public static Bitmap CaptureScreen(IntPtr h)
    {
        RECT cr; GetClientRect(h, out cr);
        POINT p = new POINT(); ClientToScreen(h, ref p);
        int w = cr.Right - cr.Left, hh = cr.Bottom - cr.Top;
        var bmp = new Bitmap(Math.Max(1, w), Math.Max(1, hh), PixelFormat.Format32bppArgb);
        using (var g = Graphics.FromImage(bmp))
        {
            IntPtr dst = g.GetHdc();
            IntPtr src = GetDC(IntPtr.Zero);
            BitBlt(dst, 0, 0, w, hh, src, p.X, p.Y, 0x00CC0020 | 0x40000000); // SRCCOPY | CAPTUREBLT
            ReleaseDC(IntPtr.Zero, src);
            g.ReleaseHdc(dst);
        }
        return bmp;
    }

    // Mean colour and the share of near-black pixels on a sparse grid.
    public static string Stats(Bitmap b)
    {
        long r = 0, g = 0, bl = 0, n = 0, dark = 0;
        for (int y = 2; y < b.Height; y += 7)
            for (int x = 2; x < b.Width; x += 7)
            {
                var c = b.GetPixel(x, y);
                r += c.R; g += c.G; bl += c.B; n++;
                if (c.R < 12 && c.G < 12 && c.B < 12) dark++;
            }
        if (n == 0) return "empty";
        return string.Format("mean=({0},{1},{2}) dark={3:P0}", r / n, g / n, bl / n, (double)dark / n);
    }
}
