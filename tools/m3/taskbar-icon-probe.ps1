param(
    [Parameter(Mandatory = $true)][string]$RepoDir,
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$DataDir,
    [Parameter(Mandatory = $true)][string]$DiskSource,
    [Parameter(Mandatory = $true)][string]$KernelSource,
    [Parameter(Mandatory = $true)][string]$OutDir,
    [string]$GpuArgument = 'displays=[[mode=windowed[720,1280]],[mode=windowed[700,1240]],[mode=windowed[680,1200]]],backend=2d',
    [string]$PristineSha = '',
    [string[]]$Packages = @('com.android.settings', 'dev.serapis.fixture.two', 'dev.serapis.fixture.three'),
    [string]$InstallApkTwo = '',
    [string]$InstallApkThree = '',
    [int]$BootTimeoutSec = 180,
    [int]$UnlockAttempts = 3,
    [int]$MinWindows = 3
)

# M3 Task 6 taskbar-icon probe.
#
# Starts a three-display session, launches Settings and two fixtures through the shell, and
# verifies distinct per-window AppUserModelID values, distinct ICON_BIG HICON pixel hashes,
# real guest icon extraction for every package (including a non-BitmapDrawable), a taskbar
# screenshot, GDI/USER handle counts across close and three open/close cycles, and the Tasks
# 1-5 regression checks. Everything is cleaned up in finally.

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$source = @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;

public class M3Window
{
    public delegate bool EnumProc(IntPtr h, IntPtr l);

    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int command);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern void SwitchToThisWindow(IntPtr h, bool altTab);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool attach);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] static extern IntPtr SetFocus(IntPtr h);
    [DllImport("user32.dll")] static extern bool BringWindowToTop(IntPtr h);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, EnumProc f, IntPtr l);
    [DllImport("user32.dll")] static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hgt, bool repaint);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern IntPtr SendMessage(IntPtr h, uint msg, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
    [DllImport("user32.dll")] static extern uint GetGuiResources(IntPtr hProcess, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string cls, string title);
    [DllImport("user32.dll")] static extern bool GetIconInfo(IntPtr hIcon, out ICONINFO info);
    [DllImport("gdi32.dll")] static extern int GetObject(IntPtr h, int c, out BITMAP bm);
    [DllImport("gdi32.dll")] static extern int GetDIBits(IntPtr dc, IntPtr hbmp, uint start, uint lines, byte[] bits, ref BITMAPINFOHEADER bi, uint usage);
    [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr h);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("shell32.dll")] static extern int SHGetPropertyStoreForWindow(IntPtr hwnd, ref Guid iid, out IPropertyStore store);
    [DllImport("ole32.dll")] static extern int PropVariantClear(ref PROPVARIANT pv);
    [DllImport("ole32.dll")] static extern int CoInitializeEx(IntPtr reserved, uint mode);

    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPropertyStore
    {
        void GetCount(out uint cProps);
        void GetAt(uint iProp, out PROPERTYKEY pkey);
        void GetValue(ref PROPERTYKEY key, out PROPVARIANT pv);
        void SetValue(ref PROPERTYKEY key, ref PROPVARIANT pv);
        void Commit();
    }

    [StructLayout(LayoutKind.Sequential, Pack = 4)] struct PROPERTYKEY { public Guid fmtid; public uint pid; }
    [StructLayout(LayoutKind.Sequential)] struct PROPVARIANT { public ushort vt; public ushort r1; public ushort r2; public ushort r3; public IntPtr p; public IntPtr pad; }
    [StructLayout(LayoutKind.Sequential)] struct ICONINFO { public int fIcon; public uint xHotspot; public uint yHotspot; public IntPtr hbmMask; public IntPtr hbmColor; }
    [StructLayout(LayoutKind.Sequential)] struct BITMAP { public int bmType; public int bmWidth; public int bmHeight; public int bmWidthBytes; public ushort bmPlanes; public ushort bmBitsPixel; public IntPtr bmBits; }
    [StructLayout(LayoutKind.Sequential)] struct BITMAPINFOHEADER { public int biSize; public int biWidth; public int biHeight; public ushort biPlanes; public ushort biBitCount; public uint biCompression; public uint biSizeImage; public int biXPelsPerMeter; public int biYPelsPerMeter; public uint biClrUsed; public uint biClrImportant; }
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }

    static M3Window()
    {
        try { CoInitializeEx(IntPtr.Zero, 0x2); } catch { }
    }

    public static string GetAumid(long handle)
    {
        Guid iid = new Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99");
        IPropertyStore store = null;
        int hr = SHGetPropertyStoreForWindow(new IntPtr(handle), ref iid, out store);
        if (hr != 0 || store == null) return null;
        try
        {
            PROPERTYKEY key;
            key.fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3");
            key.pid = 5;
            PROPVARIANT pv;
            store.GetValue(ref key, out pv);
            try
            {
                if (pv.vt == 31 && pv.p != IntPtr.Zero) return Marshal.PtrToStringUni(pv.p);
                return null;
            }
            finally
            {
                PropVariantClear(ref pv);
            }
        }
        finally
        {
            Marshal.ReleaseComObject(store);
        }
    }

    public static long GetWindowIcon(long handle, int which)
    {
        return SendMessage(new IntPtr(handle), 0x007F, new IntPtr(which), IntPtr.Zero).ToInt64();
    }

    public static string GetIconPixelHash(long handle, int which)
    {
        IntPtr icon = SendMessage(new IntPtr(handle), 0x007F, new IntPtr(which), IntPtr.Zero);
        if (icon == IntPtr.Zero) return null;
        ICONINFO info;
        if (!GetIconInfo(icon, out info)) return null;
        try
        {
            BITMAP bm;
            if (GetObject(info.hbmColor, Marshal.SizeOf(typeof(BITMAP)), out bm) == 0) return null;
            int w = bm.bmWidth;
            int h = bm.bmHeight;
            if (w <= 0 || h <= 0) return null;
            BITMAPINFOHEADER bi = new BITMAPINFOHEADER();
            bi.biSize = 40;
            bi.biWidth = w;
            bi.biHeight = -h;
            bi.biPlanes = 1;
            bi.biBitCount = 32;
            bi.biCompression = 0;
            bi.biSizeImage = (uint)(w * h * 4);
            byte[] pixels = new byte[w * h * 4];
            IntPtr dc = GetDC(IntPtr.Zero);
            try
            {
                if (GetDIBits(dc, info.hbmColor, 0, (uint)h, pixels, ref bi, 0) == 0) return null;
            }
            finally
            {
                ReleaseDC(IntPtr.Zero, dc);
            }
            using (SHA256 sha = SHA256.Create())
            {
                byte[] hash = sha.ComputeHash(pixels);
                StringBuilder sb = new StringBuilder();
                for (int i = 0; i < hash.Length; i++) sb.Append(hash[i].ToString("x2"));
                return sb.ToString();
            }
        }
        finally
        {
            if (info.hbmColor != IntPtr.Zero) DeleteObject(info.hbmColor);
            if (info.hbmMask != IntPtr.Zero) DeleteObject(info.hbmMask);
        }
    }

    public static int GuiResources(int pid, int flags)
    {
        IntPtr h = OpenProcess(0x1400, false, pid);
        if (h == IntPtr.Zero) return -1;
        try { return (int)GetGuiResources(h, (uint)flags); }
        finally { CloseHandle(h); }
    }

    public static bool CaptureScreenRect(long handle, string path)
    {
        RECT r;
        if (!GetWindowRect(new IntPtr(handle), out r)) return false;
        int w = r.Right - r.Left;
        int h = r.Bottom - r.Top;
        if (w <= 0 || h <= 0) return false;
        using (Bitmap bmp = new Bitmap(w, h, PixelFormat.Format32bppArgb))
        {
            using (Graphics g = Graphics.FromImage(bmp))
            {
                g.CopyFromScreen(r.Left, r.Top, 0, 0, new Size(w, h));
            }
            bmp.Save(path, ImageFormat.Png);
        }
        return true;
    }

    public static bool CaptureTaskbar(string path)
    {
        IntPtr bar = FindWindow("Shell_TrayWnd", null);
        if (bar == IntPtr.Zero) return false;
        return CaptureScreenRect(bar.ToInt64(), path);
    }

    public static long FirstCrosvmChild(long host)
    {
        IntPtr found = IntPtr.Zero;
        EnumChildWindows(new IntPtr(host), (h, l) =>
        {
            var cb = new StringBuilder(256);
            GetClassName(h, cb, 256);
            if (cb.ToString().StartsWith("CROSVM"))
            {
                found = h;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found.ToInt64();
    }

    public static bool SendKey(long handle, int virtualKey, int scanCode)
    {
        IntPtr h = new IntPtr(handle);
        long down = 1L | ((long)(scanCode & 0xFF) << 16);
        long up = down | (1L << 30) | (1L << 31);
        return PostMessage(h, 0x0100, new IntPtr(virtualKey), new IntPtr(down)) &&
            PostMessage(h, 0x0101, new IntPtr(virtualKey), new IntPtr(up));
    }

    public static bool EnableDpiAwareness()
    {
        try { return SetProcessDpiAwarenessContext(new IntPtr(-4)); }
        catch { return false; }
    }

    public static bool IsAlive(long handle) { return IsWindow(new IntPtr(handle)); }
    public static bool IsShown(long handle) { return IsWindowVisible(new IntPtr(handle)); }
    public static bool PostClose(long handle) { return PostMessage(new IntPtr(handle), 0x0010, IntPtr.Zero, IntPtr.Zero); }
    public static long Foreground() { return GetForegroundWindow().ToInt64(); }

    static IntPtr PointParam(int x, int y)
    {
        return new IntPtr((y << 16) | (x & 0xFFFF));
    }

    public static bool Activate(long handle)
    {
        IntPtr h = new IntPtr(handle);
        if (GetForegroundWindow() == h) return true;
        bool ok = SetForegroundWindow(h);
        if (!ok && GetForegroundWindow() != h)
        {
            keybd_event(0x12, 0, 0, UIntPtr.Zero);
            keybd_event(0x12, 0, 2, UIntPtr.Zero);
            ok = SetForegroundWindow(h);
        }
        if (!ok && GetForegroundWindow() != h)
        {
            try { SwitchToThisWindow(h, true); } catch { }
        }
        return GetForegroundWindow() == h;
    }

    public static bool ShowScanout(long handle)
    {
        IntPtr h = new IntPtr(handle);
        if (!IsWindow(h)) return false;
        if (!IsWindowVisible(h)) ShowWindow(h, 8);
        return IsWindowVisible(h);
    }

    public static bool ResizeClient(long handle, int width, int height)
    {
        IntPtr h = new IntPtr(handle);
        RECT wr, cr;
        if (!GetWindowRect(h, out wr) || !GetClientRect(h, out cr)) return false;
        int frameW = (wr.Right - wr.Left) - (cr.Right - cr.Left);
        int frameH = (wr.Bottom - wr.Top) - (cr.Bottom - cr.Top);
        return MoveWindow(h, wr.Left, wr.Top, width + frameW, height + frameH, true);
    }

    public static bool ForceForeground(long handle)
    {
        IntPtr h = new IntPtr(handle);
        if (GetForegroundWindow() == h) return true;
        IntPtr previous = GetForegroundWindow();
        uint dummy;
        uint previousThread = previous == IntPtr.Zero ? 0 : GetWindowThreadProcessId(previous, out dummy);
        uint self = GetCurrentThreadId();
        bool attached = false;
        if (previousThread != 0 && previousThread != self) attached = AttachThreadInput(self, previousThread, true);
        bool ok = SetForegroundWindow(h);
        BringWindowToTop(h);
        SetFocus(h);
        if (attached) AttachThreadInput(self, previousThread, false);
        return GetForegroundWindow() == h;
    }

    public static bool ClientSizeOf(long handle, out int width, out int height)
    {
        width = 0;
        height = 0;
        RECT cr;
        if (!GetClientRect(new IntPtr(handle), out cr)) return false;
        width = cr.Right - cr.Left;
        height = cr.Bottom - cr.Top;
        return width > 0 && height > 0;
    }

    public static bool SendSwipe(long handle, int x1, int y1, int x2, int y2)
    {
        IntPtr h = new IntPtr(handle);
        bool ok = PostMessage(h, 0x0201, new IntPtr(0x0001), PointParam(x1, y1));
        int steps = 12;
        for (int i = 1; i <= steps; i++) {
            int x = x1 + (x2 - x1) * i / steps;
            int y = y1 + (y2 - y1) * i / steps;
            ok = PostMessage(h, 0x0200, new IntPtr(0x0001), PointParam(x, y)) && ok;
            System.Threading.Thread.Sleep(20);
        }
        ok = PostMessage(h, 0x0202, IntPtr.Zero, PointParam(x2, y2)) && ok;
        return ok;
    }

    public class Row
    {
        public long Handle;
        public int Pid;
        public bool Visible;
        public string Title;
        public string ClassName;
        public int Width;
        public int Height;
        public int ClientWidth;
        public int ClientHeight;
    }

    public static List<Row> Find(int[] pids)
    {
        var list = new List<Row>();
        EnumWindows((h, l) =>
        {
            uint pid;
            GetWindowThreadProcessId(h, out pid);
            if (Array.IndexOf(pids, (int)pid) < 0) return true;
            var sb = new StringBuilder(256);
            GetWindowText(h, sb, 256);
            var cb = new StringBuilder(256);
            GetClassName(h, cb, 256);
            RECT wr, cr;
            GetWindowRect(h, out wr);
            GetClientRect(h, out cr);
            list.Add(new Row
            {
                Handle = h.ToInt64(),
                Pid = (int)pid,
                Visible = IsWindowVisible(h),
                Title = sb.ToString(),
                ClassName = cb.ToString(),
                Width = wr.Right - wr.Left,
                Height = wr.Bottom - wr.Top,
                ClientWidth = cr.Right - cr.Left,
                ClientHeight = cr.Bottom - cr.Top
            });
            return true;
        }, IntPtr.Zero);
        return list;
    }

    public static double Capture(long handle, string path, out int colors, out int width, out int height)
    {
        IntPtr h = new IntPtr(handle);
        RECT cr;
        GetClientRect(h, out cr);
        width = cr.Right - cr.Left;
        height = cr.Bottom - cr.Top;
        colors = 0;
        if (width <= 0 || height <= 0) return -1;
        using (Bitmap bmp = new Bitmap(width, height, PixelFormat.Format32bppArgb))
        {
            using (Graphics g = Graphics.FromImage(bmp))
            {
                IntPtr hdc = g.GetHdc();
                bool ok = PrintWindow(h, hdc, 3);
                g.ReleaseHdc(hdc);
                if (!ok) return -1;
            }
            BitmapData data = bmp.LockBits(new Rectangle(0, 0, width, height), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            int stride = data.Stride;
            byte[] bytes = new byte[stride * height];
            Marshal.Copy(data.Scan0, bytes, 0, bytes.Length);
            bmp.UnlockBits(data);
            int nonBlack = 0;
            int total = 0;
            HashSet<int> set = new HashSet<int>();
            for (int y = 0; y < height; y += 4)
            {
                for (int x = 0; x < width; x += 4)
                {
                    int i = y * stride + x * 4;
                    int b = bytes[i];
                    int gg = bytes[i + 1];
                    int r = bytes[i + 2];
                    total++;
                    if (b > 8 || gg > 8 || r > 8) nonBlack++;
                    set.Add((r << 16) | (gg << 8) | b);
                }
            }
            colors = set.Count;
            if (!string.IsNullOrEmpty(path)) bmp.Save(path, ImageFormat.Png);
            return total == 0 ? -1 : (double)nonBlack / total;
        }
    }
}
'@

Add-Type -TypeDefinition $source -ReferencedAssemblies System.Drawing
try { [void][M3Window]::EnableDpiAwareness() } catch { }

$serapis = Join-Path $RepoDir 'target\release\serapis.exe'
$supervisor = Join-Path $RepoDir 'target\release\serapis-supervisor.exe'
$shell = Join-Path $RepoDir 'target\release\serapis-shell.exe'
$crosvm = Join-Path $BinDir 'crosvm.exe'
$supervisorProcess = $null
$shellProcess = $null
$shellProcesses = @()
$sessionStarted = $false
$dataDirPrepared = $false
$started = $null

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$result = [ordered]@{
    gpu_argument = $GpuArgument
    free_gb_before = $null
    disk_copy_sha256 = $null
    pristine_sha_after = $null
    boot_ready_ms = $null
    windows = @()
    shell_task_windows = @()
    tasks = $null
    aumid_checks = @()
    icon_checks = @()
    distinct_icon_checks = @()
    distinct_icon_wave = $null
    app_icon_lines = @()
    taskbar_capture = $null
    handle_baseline = $null
    handle_after_launch = $null
    handle_after_close_all = $null
    handle_cycles = @()
    focus_checks = @()
    key_checks = @()
    resize_check = $null
    close_check = $null
    crosvm_snapshot_before = $null
    unlock_attempts = @()
    windowbridge_lines = @()
    close_task_lines = @()
    close_verify_lines = @()
    systemui_lines = @()
    crash_lines = @()
    shell_identity_lines = @()
    shell_icon_lines = @()
    shell_failures = @()
    scanout_reshows = @()
    error = $null
    leftover_after_stop = $null
    stray_processes = $null
    data_dir_exists = $null
    free_gb_after = $null
}

function Get-TrackedProcessSnapshots {
    if ($null -eq $supervisorProcess) { return @() }
    $all = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue |
        Select-Object ProcessId, ParentProcessId, CreationDate, Name)
    $rootId = [int]$supervisorProcess.Id
    $matched = @()
    $seen = New-Object System.Collections.Generic.HashSet[int]
    $rootProc = $all | Where-Object { [int]$_.ProcessId -eq $rootId } | Select-Object -First 1
    if ($null -eq $rootProc -or $rootProc.Name -notlike 'serapis-supervisor*') {
        return @()
    }
    $matched += [pscustomobject]@{ ProcessId = $rootId; CreationDate = $rootProc.CreationDate; Name = $rootProc.Name }
    [void]$seen.Add($rootId)
    $frontier = @($rootId)
    while ($frontier.Count -gt 0) {
        $next = @()
        foreach ($parentPid in $frontier) {
            foreach ($proc in $all) {
                $procId = [int]$proc.ProcessId
                if ([int]$proc.ParentProcessId -eq $parentPid -and -not $seen.Contains($procId)) {
                    if ($null -ne $started -and $proc.CreationDate -lt $started) { continue }
                    [void]$seen.Add($procId)
                    $matched += [pscustomobject]@{ ProcessId = $procId; CreationDate = $proc.CreationDate; Name = $proc.Name }
                    $next += $procId
                }
            }
        }
        $frontier = $next
    }
    return @($matched)
}

function Test-SnapshotAlive {
    param($Snapshot)
    $current = Get-CimInstance Win32_Process -Filter "ProcessId=$($Snapshot.ProcessId)" -ErrorAction SilentlyContinue
    if ($null -eq $current) { return $false }
    return ($current.CreationDate -eq $Snapshot.CreationDate)
}

function Get-TrackedCrosvmPids {
    $ids = @(Get-TrackedProcessSnapshots | ForEach-Object { $_.ProcessId })
    if ($ids.Count -eq 0) { return @() }
    return @(Get-Process crosvm -ErrorAction SilentlyContinue |
        Where-Object { $ids -contains $_.Id } |
        ForEach-Object { $_.Id })
}

function Get-GuestWindows {
    $rows = @()
    $pids = @(Get-TrackedCrosvmPids)
    if ($pids.Count -eq 0) { return $rows }
    $all = [M3Window]::Find($pids)
    foreach ($r in $all) {
        if (-not $r.Visible) { continue }
        if ($r.ClassName -notlike 'CROSVM*') { continue }
        if ($r.ClientWidth -le 100 -or $r.ClientHeight -le 100) { continue }
        $rows += $r
    }
    return @($rows | Sort-Object { $_.ClientWidth * $_.ClientHeight } -Descending)
}

function Get-ShellTaskWindows {
    if ($null -eq $shellProcess) { return @() }
    $all = [M3Window]::Find(@([int]$shellProcess.Id))
    return @($all | Where-Object { $_.Visible -and $_.Title -like 'Serapis task *' } |
        Sort-Object Title)
}

function Get-LogText([string]$Path) {
    if (-not (Test-Path $Path)) { return '' }
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        try {
            $text = Get-Content $Path -Raw -ErrorAction Stop
            if ($null -eq $text) { return '' }
            return $text
        } catch {
            Start-Sleep -Milliseconds 100
        }
    }
    throw "cannot read $Path"
}

function Get-LogLength([string]$Path) {
    if (-not (Test-Path $Path)) { return 0 }
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        try {
            $text = Get-Content $Path -Raw -ErrorAction Stop
            if ($null -eq $text) { $text = '' }
            return $text.Length
        } catch {
            Start-Sleep -Milliseconds 100
        }
    }
    throw "cannot read $Path"
}

function Get-Lines([string]$Path, [string]$Pattern) {
    $text = Get-LogText $Path
    if (-not $text) { return @() }
    return @($text -split "`r?`n" | Where-Object { $_ -match $Pattern } | ForEach-Object { $_.Trim() })
}

function Wait-Pattern([string]$Path, [string]$Pattern, [int]$Seconds = 15) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $text = Get-LogText $Path
        if ($text -and $text -match $Pattern) { return $true }
        Start-Sleep -Milliseconds 250
    }
    return $false
}

function Wait-NewPattern([string]$Path, [string]$Pattern, [int]$Before, [int]$Seconds = 15) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $text = Get-LogText $Path
        if ($text) {
            $count = [regex]::Matches($text, $Pattern).Count
            if ($count -gt $Before) { return $true }
        }
        Start-Sleep -Milliseconds 250
    }
    return $false
}

function Count-Pattern([string]$Path, [string]$Pattern) {
    $text = Get-LogText $Path
    if (-not $text) { return 0 }
    return [regex]::Matches($text, $Pattern).Count
}

function Wait-RegexAfter([string]$Path, [string]$Pattern, [int]$BeforeOffset, [int]$Seconds = 15) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $text = Get-LogText $Path
        if ($text) {
            $start = [math]::Min($BeforeOffset, $text.Length)
            if ($text.Substring($start) -match $Pattern) { return $true }
        }
        Start-Sleep -Milliseconds 250
    }
    return $false
}

function Wait-TaskWindowGone([int]$TaskId, [int]$Seconds = 15) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $rows = @(Get-ShellTaskWindows)
        $match = $rows | Where-Object { $_.Title -eq "Serapis task $TaskId" } | Select-Object -First 1
        if ($null -eq $match) { return $true }
        Start-Sleep -Milliseconds 200
    }
    return $false
}

function Wait-WindowIcon([long]$Handle, [int]$Which, [int]$Seconds = 20) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        if ([M3Window]::GetWindowIcon($Handle, $Which) -ne 0) { return $true }
        Start-Sleep -Milliseconds 250
    }
    return $false
}

function Get-CrosvmSnapshots {
    return @(Get-TrackedProcessSnapshots | Where-Object { $_.Name -like 'crosvm*' })
}

function Activate-ForFocus([long]$Handle) {
    for ($attempt = 0; $attempt -lt 10; $attempt++) {
        if ([M3Window]::Foreground() -eq $Handle) { return $true }
        if ([M3Window]::Activate($Handle)) { return $true }
        if ([M3Window]::ForceForeground($Handle)) { return $true }
        Start-Sleep -Milliseconds 300
    }
    return ([M3Window]::Foreground() -eq $Handle)
}

function Get-LastFixtureConfig([string]$LogPath, [string]$Package) {
    $pattern = "INPUT_FIXTURE: config pkg=" + [regex]::Escape($Package) +
        " event=(\S+) screenWidthDp=(\d+) screenHeightDp=(\d+) densityDpi=(\d+) viewWidth=(\d+) viewHeight=(\d+)"
    $text = Get-LogText $LogPath
    $matches = [regex]::Matches($text, $pattern)
    if ($matches.Count -eq 0) { return $null }
    $m = $matches[$matches.Count - 1]
    return [ordered]@{
        line = $m.Value
        event = $m.Groups[1].Value
        width_dp = [int]$m.Groups[2].Value
        height_dp = [int]$m.Groups[3].Value
        density_dpi = [int]$m.Groups[4].Value
        view_width = [int]$m.Groups[5].Value
        view_height = [int]$m.Groups[6].Value
    }
}

function Describe-Window($Row, [string]$Tag) {
    $colors = 0
    $w = 0
    $h = 0
    $png = Join-Path $OutDir ("{0}-{1}-{2}-{3}x{4}.png" -f $Tag, $Row.Pid, $Row.Handle, $Row.ClientWidth, $Row.ClientHeight)
    $fraction = [M3Window]::Capture($Row.Handle, $png, [ref]$colors, [ref]$w, [ref]$h)
    $pngOut = if (Test-Path $png) { $png } else { $null }
    return [ordered]@{
        handle = $Row.Handle
        pid = $Row.Pid
        class_name = $Row.ClassName
        title = $Row.Title
        width = $Row.Width
        height = $Row.Height
        client_width = $Row.ClientWidth
        client_height = $Row.ClientHeight
        capture_width = $w
        capture_height = $h
        non_black_fraction = [math]::Round($fraction, 4)
        distinct_colors = $colors
        png = $pngOut
    }
}

function Get-TaskRow([object[]]$Rows, [int]$TaskId) {
    return ($Rows | Where-Object { $_.Title -eq "Serapis task $TaskId" } | Select-Object -First 1)
}

function Get-GuiCounts([int]$ProcessId) {
    return [ordered]@{
        gdi = [M3Window]::GuiResources($ProcessId, 0)
        user = [M3Window]::GuiResources($ProcessId, 1)
    }
}

# A host-window close hides its crosvm scanout window (ADR-0020); a later shell process needs
# visible scanouts to count the pool, so the probe restores exactly the detached scanout windows
# with SW_SHOWNA, the same exposure attach_window gives a reused slot.
function Show-Scanouts([long[]]$Handles) {
    $shown = 0
    foreach ($handle in $Handles) {
        if ($handle -ne 0 -and [M3Window]::ShowScanout($handle)) { $shown++ }
    }
    return $shown
}

function Start-ShellProcess([string[]]$LaunchPackages, [string]$ErrFile, [string]$OutFile) {
    $argList = @('--data-dir', $DataDir)
    foreach ($package in $LaunchPackages) {
        $argList += @('--launch', $package)
    }
    $argLine = ($argList | ForEach-Object {
        if ($_ -match '[\s"]') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ }
    }) -join ' '
    return Start-Process -FilePath $shell -ArgumentList $argLine -PassThru `
        -RedirectStandardOutput $OutFile -RedirectStandardError $ErrFile
}

$shellErr = Join-Path $OutDir 'shell.err.log'

try {
    $resolvedData = [System.IO.Path]::GetFullPath($DataDir)
    $tempRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath())
    $outFull = [System.IO.Path]::GetFullPath($OutDir)
    $repoFull = [System.IO.Path]::GetFullPath($RepoDir)
    $sep = [System.IO.Path]::DirectorySeparatorChar
    $leafIsSession = [System.IO.Path]::GetFileName($resolvedData).StartsWith('session-', [System.StringComparison]::OrdinalIgnoreCase)
    $inOut = $resolvedData.StartsWith($outFull.TrimEnd($sep) + $sep, [System.StringComparison]::OrdinalIgnoreCase) -and $leafIsSession
    $inTemp = $resolvedData.StartsWith($tempRoot, [System.StringComparison]::OrdinalIgnoreCase) -and $leafIsSession
    $inRepo = $resolvedData.Equals($repoFull, [System.StringComparison]::OrdinalIgnoreCase) -or
        $resolvedData.StartsWith($repoFull.TrimEnd($sep) + $sep, [System.StringComparison]::OrdinalIgnoreCase)
    $outInsideData = $outFull.Equals($resolvedData, [System.StringComparison]::OrdinalIgnoreCase) -or
        $outFull.StartsWith($resolvedData.TrimEnd($sep) + $sep, [System.StringComparison]::OrdinalIgnoreCase)
    if ($inRepo -or $outInsideData -or -not ($inOut -or $inTemp)) {
        throw "DataDir must be a throwaway session- directory under the system temp root or under OutDir: $resolvedData"
    }
    $requiredPackages = @('com.android.settings', 'dev.serapis.fixture.two', 'dev.serapis.fixture.three')
    if (($Packages -join ',') -ne ($requiredPackages -join ',')) {
        throw "-Packages must be exactly: $($requiredPackages -join ', ')"
    }
    $DataDir = $resolvedData

    $dataDrive = New-Object System.IO.DriveInfo([System.IO.Path]::GetPathRoot($DataDir))
    $result.free_gb_before = [math]::Round($dataDrive.AvailableFreeSpace / 1GB, 2)
    $requiredGb = [math]::Ceiling((Get-Item $DiskSource).Length / 1GB) + 2
    if ($result.free_gb_before -lt $requiredGb) { throw "free space below the ${requiredGb} GB floor" }

    if (Test-Path $DataDir) { Remove-Item -Recurse -Force $DataDir }
    New-Item -ItemType Directory -Force -Path $DataDir | Out-Null
    $dataDirPrepared = $true
    Copy-Item (Join-Path $KernelSource 'kernel.bin') $DataDir -Force
    Copy-Item (Join-Path $KernelSource 'initramfs.img') $DataDir -Force
    Copy-Item (Join-Path $KernelSource 'bootconfig.txt') $DataDir -Force
    Copy-Item $DiskSource (Join-Path $DataDir 'gpt.raw') -Force

    $diskHash = (Get-FileHash (Join-Path $DataDir 'gpt.raw') -Algorithm SHA256).Hash.ToLower()
    $result.disk_copy_sha256 = $diskHash
    if ($PristineSha -and $diskHash -ne $PristineSha.ToLower()) { throw "disk copy hash mismatch" }

    $stateFile = Join-Path $DataDir 'state.json'
    if (Test-Path $stateFile) { Remove-Item $stateFile -Force }

    $supArgs = @(
        '--crosvm', $crosvm,
        '--root', $DataDir,
        '--kernel', (Join-Path $DataDir 'kernel.bin'),
        '--initrd', (Join-Path $DataDir 'initramfs.img'),
        '--block', (Join-Path $DataDir 'gpt.raw'),
        '--mem', '3072',
        '--session', 'serapis',
        '--profile', 'phone',
        '--sensors',
        '--gpu-argument', $GpuArgument,
        '--display-inputs', '3'
    )
    $supArgLine = ($supArgs | ForEach-Object {
        if ($_ -match '[\s"]') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ }
    }) -join ' '
    $supervisorProcess = Start-Process -FilePath $supervisor -ArgumentList $supArgLine -PassThru `
        -WindowStyle Hidden -RedirectStandardOutput (Join-Path $OutDir 'supervisor.out.log') `
        -RedirectStandardError (Join-Path $OutDir 'supervisor.err.log')
    $sessionStarted = $true
    $started = Get-Date

    $ready = $false
    $deadline = $started.AddSeconds($BootTimeoutSec)
    $status = ''
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if (-not (Get-Process -Id $supervisorProcess.Id -ErrorAction SilentlyContinue)) {
            throw "supervisor exited before ready"
        }
        $prevEap = $ErrorActionPreference
        $ErrorActionPreference = 'Continue'
        try {
            $status = (& $serapis --data-dir $DataDir status --json 2>&1 | Out-String).Trim()
        } catch {
            $status = "$_"
        } finally {
            $ErrorActionPreference = $prevEap
        }
        if ($status -match '"state":"ready"') { $ready = $true; break }
        if ($status -match '"state":"failed"') { break }
    }
    if (-not $ready) { throw "session did not reach ready: $status" }
    $result.boot_ready_ms = [math]::Round(((Get-Date) - $started).TotalMilliseconds, 1)

    Start-Sleep -Seconds 2
    $deadline = (Get-Date).AddSeconds(20)
    $windows = @()
    while ((Get-Date) -lt $deadline) {
        $windows = @(Get-GuestWindows)
        if ($windows.Count -ge $MinWindows) { break }
        Start-Sleep -Milliseconds 500
    }
    if ($windows.Count -lt $MinWindows) {
        throw "found $($windows.Count) visible CROSVM windows, expected at least $MinWindows"
    }
    $result.windows = @($windows | ForEach-Object { Describe-Window $_ 'before' })

    $paintDeadline = (Get-Date).AddSeconds(90)
    $allPainted = $false
    while ((Get-Date) -lt $paintDeadline) {
        $allPainted = $true
        foreach ($row in $windows) {
            $colors = 0
            $cw = 0
            $ch = 0
            $fraction = [M3Window]::Capture($row.Handle, '', [ref]$colors, [ref]$cw, [ref]$ch)
            if ($fraction -lt 0.05) { $allPainted = $false; break }
        }
        if ($allPainted) { break }
        Start-Sleep -Seconds 1
        $windows = @(Get-GuestWindows)
    }
    if (-not $allPainted) { throw "not every display scanout painted before launching apps" }

    $hvc2 = Join-Path $DataDir 'hvc2.log'
    if ($UnlockAttempts -gt 0 -and $windows.Count -gt 0) {
        $unlockLog = @()
        $unlockTarget = $windows | Select-Object -First 1
        $lockLogPath = Join-Path $DataDir 'hvc2.log'
        $lockDeadline = (Get-Date).AddSeconds(45)
        $lockSettled = $false
        while ((Get-Date) -lt $lockDeadline) {
            if ((Get-LogText $lockLogPath) -match 'FINISHED transition:.*to=LOCKSCREEN') { $lockSettled = $true; break }
            Start-Sleep -Milliseconds 500
        }
        if (-not $lockSettled) { throw "boot keyguard did not finish its LOCKSCREEN transition" }
        Start-Sleep -Seconds 2
        $swipeX = [int]($unlockTarget.ClientWidth / 2)
        $swipeFromY = [int]($unlockTarget.ClientHeight * 0.9)
        $swipeToY = [int]($unlockTarget.ClientHeight * 0.15)
        $anySent = $false
        for ($attempt = 0; $attempt -lt $UnlockAttempts; $attempt++) {
            [void][M3Window]::Activate($unlockTarget.Handle)
            Start-Sleep -Milliseconds 250
            $sent = [M3Window]::SendSwipe($unlockTarget.Handle, $swipeX, $swipeFromY, $swipeX, $swipeToY)
            $anySent = $anySent -or $sent
            $unlockLog += [ordered]@{
                attempt = $attempt + 1
                handle = $unlockTarget.Handle
                sent = $sent
            }
            Start-Sleep -Milliseconds 1500
            if ((Get-LogText $lockLogPath) -match 'FINISHED transition:.*from=LOCKSCREEN, to=GONE') { break }
        }
        $result.unlock_attempts = $unlockLog
        if (-not $anySent) { throw "unlock swipe was not posted" }
        $unlocked = $false
        $unlockDeadline = (Get-Date).AddSeconds(30)
        while ((Get-Date) -lt $unlockDeadline) {
            if ((Get-LogText $lockLogPath) -match 'FINISHED transition:.*from=LOCKSCREEN, to=GONE') { $unlocked = $true; break }
            Start-Sleep -Milliseconds 500
        }
        if (-not $unlocked) { throw "keyguard did not finish the LOCKSCREEN to GONE transition" }
    }

    foreach ($apk in @($InstallApkTwo, $InstallApkThree)) {
        if (-not $apk) { continue }
        $installOut = (& $serapis --data-dir $DataDir app install $apk --reinstall --json 2>&1 | Out-String).Trim()
        if ($LASTEXITCODE -ne 0) { throw "fixture install failed: $installOut" }
    }

    $shellProcess = Start-ShellProcess -LaunchPackages $Packages -ErrFile $shellErr -OutFile (Join-Path $OutDir 'shell.out.log')
    $shellProcesses += $shellProcess
    $shellPid = [int]$shellProcess.Id
    $result.handle_baseline = Get-GuiCounts $shellPid

    $deadline = (Get-Date).AddSeconds(45)
    $allDrawn = $false
    while ((Get-Date) -lt $deadline) {
        if (-not (Get-Process -Id $shellPid -ErrorAction SilentlyContinue)) {
            throw "shell exited before all task windows were drawn"
        }
        $text = Get-LogText $hvc2
        if ($text) {
            $allDrawn = $true
            foreach ($package in $Packages) {
                if ($text -notmatch [regex]::Escape("Displayed $package/")) { $allDrawn = $false; break }
            }
        }
        if ($allDrawn) { break }
        Start-Sleep -Milliseconds 500
    }
    if (-not $allDrawn) { throw "not every package reached Displayed before the deadline" }
    Start-Sleep -Seconds 2

    $shellWindows = @(Get-ShellTaskWindows)
    $result.shell_task_windows = @($shellWindows | ForEach-Object { Describe-Window $_ 'task' })
    if ($shellWindows.Count -ne $Packages.Count) {
        throw "found $($shellWindows.Count) shell task windows, expected $($Packages.Count)"
    }
    $taskByPackage = @{}
    foreach ($line in @(Get-Content $shellErr -ErrorAction SilentlyContinue)) {
        if ($line -match 'registered (\S+) as task (\d+)') {
            $taskByPackage[$Matches[1]] = [int]$Matches[2]
        }
    }
    $pkgSettings = 'com.android.settings'
    $pkgTwo = 'dev.serapis.fixture.two'
    $pkgThree = 'dev.serapis.fixture.three'
    foreach ($pkg in @($pkgSettings, $pkgTwo, $pkgThree)) {
        if (-not $taskByPackage.ContainsKey($pkg)) { throw "no registered task for $pkg" }
    }
    $taskZero = [int]$taskByPackage[$pkgSettings]
    $taskTwo = [int]$taskByPackage[$pkgTwo]
    $taskThree = [int]$taskByPackage[$pkgThree]
    $result.tasks = [ordered]@{ settings = $taskZero; fixture_two = $taskTwo; fixture_three = $taskThree }

    # Task 6: three distinct taskbar identities.
    foreach ($spec in @(
        @{ pkg = $pkgSettings; task = $taskZero },
        @{ pkg = $pkgTwo; task = $taskTwo },
        @{ pkg = $pkgThree; task = $taskThree }
    )) {
        $row = Get-TaskRow $shellWindows $spec.task
        if ($null -eq $row) { throw "missing host window for task $($spec.task)" }
        $expected = "Serapis.App." + $spec.pkg
        $deadline = (Get-Date).AddSeconds(20)
        $aumid = $null
        while ((Get-Date) -lt $deadline) {
            $aumid = [M3Window]::GetAumid($row.Handle)
            if ($aumid -eq $expected) { break }
            Start-Sleep -Milliseconds 250
        }
        $result.aumid_checks += [ordered]@{
            package = $spec.pkg
            task_id = $spec.task
            handle = $row.Handle
            aumid = $aumid
            expected = $expected
            matches = ($aumid -eq $expected)
        }
        if ($aumid -ne $expected) { throw "task $($spec.task) AppUserModelID is [$aumid], expected $expected" }
    }
    $aumids = @($result.aumid_checks | ForEach-Object { $_.aumid })
    if (($aumids | Sort-Object -Unique).Count -ne 3) { throw "the three AppUserModelIDs are not distinct" }

    # Task 6: high-resolution ICON_BIG and ICON_SMALL from real guest icons.
    foreach ($spec in @(
        @{ pkg = $pkgSettings; task = $taskZero },
        @{ pkg = $pkgTwo; task = $taskTwo },
        @{ pkg = $pkgThree; task = $taskThree }
    )) {
        $row = Get-TaskRow $shellWindows $spec.task
        if (-not (Wait-WindowIcon $row.Handle 1 25)) { throw "task $($spec.task) has no ICON_BIG" }
        if (-not (Wait-WindowIcon $row.Handle 0 5)) { throw "task $($spec.task) has no ICON_SMALL" }
        $bigIcon = [M3Window]::GetWindowIcon($row.Handle, 1)
        $smallIcon = [M3Window]::GetWindowIcon($row.Handle, 0)
        $bigHash = [M3Window]::GetIconPixelHash($row.Handle, 1)
        $smallHash = [M3Window]::GetIconPixelHash($row.Handle, 0)
        $result.icon_checks += [ordered]@{
            package = $spec.pkg
            task_id = $spec.task
            handle = $row.Handle
            icon_big = $bigIcon
            icon_small = $smallIcon
            icon_big_pixel_sha256 = $bigHash
            icon_small_pixel_sha256 = $smallHash
        }
        if ($bigIcon -eq 0) { throw "task $($spec.task) ICON_BIG is null" }
        if ($null -eq $bigHash) { throw "task $($spec.task) ICON_BIG pixels could not be read" }
    }
    $bigHashes = @($result.icon_checks | ForEach-Object { $_.icon_big_pixel_sha256 })
    $bigHandles = @($result.icon_checks | ForEach-Object { $_.icon_big })
    if (($bigHandles | Sort-Object -Unique).Count -ne 3) {
        throw "the three ICON_BIG handles are not distinct"
    }
    # The two fixtures share the framework default launcher icon, so their pixels match by
    # construction; Settings must still differ, and a later system-app wave asserts three
    # distinct pixel hashes.
    if (($bigHashes | Sort-Object -Unique).Count -lt 2) { throw "Settings and fixture icons do not differ" }

    # Task 6: the guest rendered every icon through the generic Drawable path.
    foreach ($pkg in @($pkgSettings, $pkgTwo, $pkgThree)) {
        $pattern = "WINDOWBRIDGE: app_icon package=" + [regex]::Escape($pkg) + " drawable=(\S+)"
        if (-not (Wait-Pattern $hvc2 $pattern 20)) { throw "guest did not log app_icon for $pkg" }
    }
    $appIconLines = @(Get-Lines $hvc2 'WINDOWBRIDGE: app_icon ')
    $result.app_icon_lines = $appIconLines
    $drawableTypes = @($appIconLines | ForEach-Object {
        if ($_ -match 'app_icon package=\S+ drawable=(\S+)') { $Matches[1] }
    })
    $nonBitmap = @($drawableTypes | Where-Object { $_ -ne 'cached' -and $_ -ne 'BitmapDrawable' })
    if ($nonBitmap.Count -lt 1) {
        throw "no guest app_icon used a non-BitmapDrawable drawable: $($drawableTypes -join ', ')"
    }

    $taskbarPath = Join-Path $OutDir 'taskbar.png'
    $taskbarOk = [M3Window]::CaptureTaskbar($taskbarPath)
    $result.taskbar_capture = [ordered]@{
        captured = $taskbarOk
        png = if (Test-Path $taskbarPath) { $taskbarPath } else { $null }
    }

    $result.handle_after_launch = Get-GuiCounts $shellPid

    # Regression: three distinct non-black windows.
    foreach ($w in $result.shell_task_windows) {
        if ($w.non_black_fraction -lt 0.05) { throw "task window $($w.handle) capture is black" }
    }

    # Regression: focus and keyboard reach only the focused app.
    $rowTwo = Get-TaskRow $shellWindows $taskTwo
    $focusBefore = Count-Pattern $hvc2 "WINDOWBRIDGE: focused task=$taskTwo "
    if (-not (Activate-ForFocus $rowTwo.Handle)) { throw "cannot focus task $taskTwo" }
    if (-not (Wait-NewPattern $hvc2 "WINDOWBRIDGE: focused task=$taskTwo " $focusBefore 12)) {
        throw "task $taskTwo did not become guest-focused"
    }
    $result.focus_checks += [ordered]@{ task_id = $taskTwo; focused = $true }
    $childTwo = [M3Window]::FirstCrosvmChild($rowTwo.Handle)
    if ($childTwo -eq 0) { throw "task $taskTwo has no crosvm child" }
    $threeKeysBefore = Count-Pattern $hvc2 "INPUT_FIXTURE: pkg=dev\.serapis\.fixture\.three key="
    [void][M3Window]::SendKey($childTwo, 65, 30)
    $delivered = Wait-Pattern $hvc2 "INPUT_FIXTURE: pkg=dev\.serapis\.fixture\.two key=29 count=1" 10
    $result.key_checks += [ordered]@{ package = $pkgTwo; key_code = 29; delivered = $delivered }
    if (-not $delivered) { throw "baseline key was not delivered to $pkgTwo" }
    Start-Sleep -Milliseconds 500
    $threeKeysAfter = Count-Pattern $hvc2 "INPUT_FIXTURE: pkg=dev\.serapis\.fixture\.three key="
    if ($threeKeysAfter -ne $threeKeysBefore) { throw "stray keyboard event reached $pkgThree" }

    # Regression: one host-window resize keeps dp width through proportional DPI.
    $configBefore = Get-LastFixtureConfig $hvc2 $pkgTwo
    $configCountBefore = Count-Pattern $hvc2 "INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.two"
    $resizeOffset = Get-LogLength $hvc2
    if (-not [M3Window]::ResizeClient($rowTwo.Handle, 600, 1100)) {
        throw "cannot resize the host window for task $taskTwo"
    }
    $resizePattern = "WINDOWBRIDGE: resize_task task=$taskTwo display=(\d+) width=600 height=1100 dpi=(\d+)"
    if (-not (Wait-RegexAfter $hvc2 $resizePattern $resizeOffset 15)) {
        throw "host resize did not dispatch a proportional resize_task"
    }
    $resizeMatches = [regex]::Matches((Get-LogText $hvc2), $resizePattern)
    $resizeLast = $resizeMatches[$resizeMatches.Count - 1]
    $resizeDisplay = [int]$resizeLast.Groups[1].Value
    $resizeDpi = [int]$resizeLast.Groups[2].Value
    if (-not (Wait-NewPattern $hvc2 "INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.two" $configCountBefore 12)) {
        throw "fixture.two did not log onConfigurationChanged after resize"
    }
    $configAfter = Get-LastFixtureConfig $hvc2 $pkgTwo
    $dpDelta = [math]::Abs($configAfter.width_dp - $configBefore.width_dp)
    $result.resize_check = [ordered]@{
        display_id = $resizeDisplay
        width = 600
        height = 1100
        dpi = $resizeDpi
        expected_dpi = 287
        before_width_dp = $configBefore.width_dp
        after_width_dp = $configAfter.width_dp
        dp_delta = $dpDelta
    }
    if ($resizeDpi -ne 287) { throw "host resize used dpi $resizeDpi, expected the proportional 287" }
    if ($dpDelta -gt 1) { throw "resize changed dp width by $dpDelta (before=$($configBefore.width_dp), after=$($configAfter.width_dp))" }

    # Regression: close one window through WM_CLOSE, siblings and crosvm survive.
    $crosvmBefore = @(Get-CrosvmSnapshots)
    if ($crosvmBefore.Count -lt 1) { throw "no tracked crosvm process was found" }
    $result.crosvm_snapshot_before = [ordered]@{
        count = $crosvmBefore.Count
        pids = @($crosvmBefore | ForEach-Object { $_.ProcessId })
    }
    $rowsNow = @(Get-ShellTaskWindows)
    $rowZero = Get-TaskRow $rowsNow $taskZero
    $rowTwo = Get-TaskRow $rowsNow $taskTwo
    $rowThree = Get-TaskRow $rowsNow $taskThree
    if ($null -eq $rowZero -or $null -eq $rowTwo -or $null -eq $rowThree) { throw "a baseline task window is missing" }
    $scanoutHandles = @($rowZero, $rowTwo, $rowThree | ForEach-Object { [M3Window]::FirstCrosvmChild($_.Handle) })
    $siblingBefore = Describe-Window $rowTwo 'close-before-taskTwo'
    $closeOffset = Get-LogLength $hvc2
    $shellCloseOffset = Get-LogLength $shellErr
    if (-not [M3Window]::PostClose($rowThree.Handle)) { throw "could not post WM_CLOSE to task $taskThree" }
    if (-not (Wait-RegexAfter $shellErr "shell close worker started for task $taskThree" $shellCloseOffset 15)) {
        throw "host close path did not start for task $taskThree"
    }
    if (-not (Wait-RegexAfter $shellErr "closed task $taskThree" $shellCloseOffset 20)) {
        throw "shell did not log closing task $taskThree"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: close_task task=$taskThree display=3 package=dev\.serapis\.fixture\.three cleared=true stopped=true installed=true" $closeOffset 20)) {
        throw "close_task line was not recorded for task $taskThree"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: close_verify task=$taskThree package=dev\.serapis\.fixture\.three task_present=false surface_present=false queries_ok=true" $closeOffset 20)) {
        throw "close_verify did not report task $taskThree gone without a leaked surface"
    }
    if (-not (Wait-TaskWindowGone $taskThree 15)) { throw "host window for task $taskThree did not disappear" }
    $crosvmAlive = $true
    foreach ($snap in $crosvmBefore) {
        if (-not (Test-SnapshotAlive $snap)) { $crosvmAlive = $false }
    }
    if (-not $crosvmAlive) { throw "a crosvm process exited during close" }
    $rowsAfterOne = @(Get-ShellTaskWindows)
    $rowZeroAfter = Get-TaskRow $rowsAfterOne $taskZero
    $rowTwoAfter = Get-TaskRow $rowsAfterOne $taskTwo
    if ($null -eq $rowZeroAfter -or $null -eq $rowTwoAfter) { throw "a sibling host window disappeared" }
    if ($rowTwoAfter.Handle -ne $rowTwo.Handle -or $rowTwoAfter.ClientWidth -ne $rowTwo.ClientWidth -or $rowTwoAfter.ClientHeight -ne $rowTwo.ClientHeight) {
        throw "sibling task window geometry or handle changed"
    }
    $siblingAfter = Describe-Window $rowTwoAfter 'close-after-taskTwo'
    if ($siblingAfter.non_black_fraction -lt 0.05) { throw "sibling capture went black" }
    $result.close_check = [ordered]@{
        closed_task = $taskThree
        close_task_logged = $true
        close_verify_no_surface = $true
        crosvm_alive = $crosvmAlive
        sibling_before = $siblingBefore
        sibling_after = $siblingAfter
    }

    # Task 6: close the two remaining windows, the icon map empties, and the handles return.
    $closeAllOffset = Get-LogLength $shellErr
    foreach ($row in @($rowZero, $rowTwo)) {
        [void][M3Window]::PostClose($row.Handle)
    }
    $goneDeadline = (Get-Date).AddSeconds(25)
    $allGone = $false
    while ((Get-Date) -lt $goneDeadline) {
        if (@(Get-ShellTaskWindows).Count -eq 0) { $allGone = $true; break }
        Start-Sleep -Milliseconds 300
    }
    if (-not $allGone) { throw "closed host windows did not all disappear" }
    if (-not (Wait-RegexAfter $shellErr "icons_remaining=0" $closeAllOffset 10)) {
        throw "shell did not report an empty task icon map after closing all windows"
    }
    Start-Sleep -Milliseconds 500
    $result.handle_after_close_all = Get-GuiCounts $shellPid

    $shellFailures = @(Get-Lines $shellErr 'close failed for task|closeTask failed for task|the close worker for task|window cleanup warnings|keeps the default icon|keeps the default taskbar identity|icon clear failed|did not keep the icon')
    if ($shellFailures.Count -gt 0) { throw "shell reported taskbar or icon failures: $($shellFailures -join '; ')" }

    if (Get-Process -Id $shellPid -ErrorAction SilentlyContinue) {
        Stop-Process -Id $shellPid -Force -ErrorAction SilentlyContinue
    }
    $shellProcess = $null
    Start-Sleep -Seconds 1

    # Task 6: three system apps with different launcher icons must produce three distinct
    # ICON_BIG pixel hashes.
    $reshowWave2 = Show-Scanouts ([long[]]$scanoutHandles)
    $result.scanout_reshows += [ordered]@{ stage = 'before_wave2'; visible = $reshowWave2 }
    if ($reshowWave2 -lt 3) { throw "only $reshowWave2 CROSVM scanout windows could be restored for wave 2" }
    $wave2Packages = @('com.android.settings', 'com.android.deskclock', 'com.android.gallery3d')
    $wave2Err = Join-Path $OutDir 'shell-wave2.err.log'
    $wave2Shell = Start-ShellProcess -LaunchPackages $wave2Packages -ErrFile $wave2Err -OutFile (Join-Path $OutDir 'shell-wave2.out.log')
    $shellProcesses += $wave2Shell
    $shellProcess = $wave2Shell
    $wave2Pid = [int]$wave2Shell.Id
    $deadline = (Get-Date).AddSeconds(60)
    $wave2Rows = @()
    while ((Get-Date) -lt $deadline) {
        $wave2Rows = @(Get-ShellTaskWindows)
        if ($wave2Rows.Count -eq 3) { break }
        Start-Sleep -Milliseconds 500
    }
    if ($wave2Rows.Count -ne 3) {
        Stop-Process -Id $wave2Pid -Force -ErrorAction SilentlyContinue
        throw "wave 2 opened $($wave2Rows.Count) task windows, expected 3"
    }
    foreach ($row in $wave2Rows) {
        if (-not (Wait-WindowIcon $row.Handle 1 25)) {
            Stop-Process -Id $wave2Pid -Force -ErrorAction SilentlyContinue
            throw "wave 2 window $($row.Title) has no ICON_BIG"
        }
        if (-not (Wait-WindowIcon $row.Handle 0 5)) {
            Stop-Process -Id $wave2Pid -Force -ErrorAction SilentlyContinue
            throw "wave 2 window $($row.Title) has no ICON_SMALL"
        }
        $result.distinct_icon_checks += [ordered]@{
            title = $row.Title
            handle = $row.Handle
            aumid = [M3Window]::GetAumid($row.Handle)
            icon_big = [M3Window]::GetWindowIcon($row.Handle, 1)
            icon_big_pixel_sha256 = [M3Window]::GetIconPixelHash($row.Handle, 1)
        }
    }
    $wave2Hashes = @($result.distinct_icon_checks | ForEach-Object { $_.icon_big_pixel_sha256 })
    $wave2Aumids = @($result.distinct_icon_checks | ForEach-Object { $_.aumid })
    if (($wave2Hashes | Where-Object { $_ }).Count -ne 3 -or ($wave2Hashes | Sort-Object -Unique).Count -ne 3) {
        Stop-Process -Id $wave2Pid -Force -ErrorAction SilentlyContinue
        throw "wave 2 ICON_BIG pixel hashes are not three distinct values"
    }
    if (($wave2Aumids | Where-Object { $_ -like 'Serapis.App.*' } | Sort-Object -Unique).Count -ne 3) {
        Stop-Process -Id $wave2Pid -Force -ErrorAction SilentlyContinue
        throw "wave 2 AppUserModelIDs are not three distinct Serapis.App values"
    }
    $scanoutHandles = @($wave2Rows | ForEach-Object { [M3Window]::FirstCrosvmChild($_.Handle) })
    $wave2Before = Get-GuiCounts $wave2Pid
    $wave2CloseOffset = Get-LogLength $wave2Err
    foreach ($row in $wave2Rows) {
        [void][M3Window]::PostClose($row.Handle)
    }
    $goneDeadline = (Get-Date).AddSeconds(25)
    $wave2Gone = $false
    while ((Get-Date) -lt $goneDeadline) {
        if (@(Get-ShellTaskWindows).Count -eq 0) { $wave2Gone = $true; break }
        Start-Sleep -Milliseconds 300
    }
    if (-not $wave2Gone) {
        Stop-Process -Id $wave2Pid -Force -ErrorAction SilentlyContinue
        throw "wave 2 task windows did not all close"
    }
    if (-not (Wait-RegexAfter $wave2Err "icons_remaining=0" $wave2CloseOffset 10)) {
        Stop-Process -Id $wave2Pid -Force -ErrorAction SilentlyContinue
        throw "wave 2 shell did not report icons_remaining=0"
    }
    $wave2Failures = @(Get-Lines $wave2Err 'keeps the default icon|keeps the default taskbar identity|icon clear failed|did not keep the icon|window cleanup warnings')
    if ($wave2Failures.Count -gt 0) {
        Stop-Process -Id $wave2Pid -Force -ErrorAction SilentlyContinue
        throw "wave 2 shell reported failures: $($wave2Failures -join '; ')"
    }
    Start-Sleep -Milliseconds 500
    $result.distinct_icon_wave = [ordered]@{
        before_close = $wave2Before
        after_close = Get-GuiCounts $wave2Pid
        icons_remaining_zero = $true
    }
    if (Get-Process -Id $wave2Pid -ErrorAction SilentlyContinue) {
        Stop-Process -Id $wave2Pid -Force -ErrorAction SilentlyContinue
    }
    $shellProcess = $null
    Start-Sleep -Seconds 1

    # Task 6: three open/close cycles on fresh shell processes.
    for ($cycle = 1; $cycle -le 3; $cycle++) {
        $reshowCycle = Show-Scanouts ([long[]]$scanoutHandles)
        $result.scanout_reshows += [ordered]@{ stage = "before_cycle_$cycle"; visible = $reshowCycle }
        if ($reshowCycle -lt 1) { throw "no CROSVM scanout window could be restored for cycle $cycle" }
        $cycleErr = Join-Path $OutDir ("shell-cycle-{0}.err.log" -f $cycle)
        $cycleOut = Join-Path $OutDir ("shell-cycle-{0}.out.log" -f $cycle)
        $cycleProcess = Start-ShellProcess -LaunchPackages @($pkgTwo) -ErrFile $cycleErr -OutFile $cycleOut
        $shellProcesses += $cycleProcess
        $shellProcess = $cycleProcess
        $cyclePid = [int]$cycleProcess.Id
        $deadline = (Get-Date).AddSeconds(45)
        $row = $null
        while ((Get-Date) -lt $deadline) {
            $rows = @(Get-ShellTaskWindows)
            if ($rows.Count -eq 1) { $row = $rows[0]; break }
            Start-Sleep -Milliseconds 300
        }
        if ($null -eq $row) {
            Stop-Process -Id $cyclePid -Force -ErrorAction SilentlyContinue
            throw "cycle $cycle did not open one task window"
        }
        if (-not (Wait-WindowIcon $row.Handle 1 25)) {
            Stop-Process -Id $cyclePid -Force -ErrorAction SilentlyContinue
            throw "cycle $cycle task window has no ICON_BIG"
        }
        if (-not (Wait-WindowIcon $row.Handle 0 5)) {
            Stop-Process -Id $cyclePid -Force -ErrorAction SilentlyContinue
            throw "cycle $cycle task window has no ICON_SMALL"
        }
        $before = Get-GuiCounts $cyclePid
        $cycleAumid = [M3Window]::GetAumid($row.Handle)
        $cycleChild = [M3Window]::FirstCrosvmChild($row.Handle)
        $cycleCloseOffset = Get-LogLength $cycleErr
        if (-not [M3Window]::PostClose($row.Handle)) {
            Stop-Process -Id $cyclePid -Force -ErrorAction SilentlyContinue
            throw "cycle $cycle could not post WM_CLOSE"
        }
        $deadline = (Get-Date).AddSeconds(25)
        $closed = $false
        while ((Get-Date) -lt $deadline) {
            if (@(Get-ShellTaskWindows).Count -eq 0) { $closed = $true; break }
            Start-Sleep -Milliseconds 300
        }
        if (-not $closed) {
            Stop-Process -Id $cyclePid -Force -ErrorAction SilentlyContinue
            throw "cycle $cycle window did not close"
        }
        if (-not (Wait-RegexAfter $cycleErr "icons_remaining=0" $cycleCloseOffset 10)) {
            Stop-Process -Id $cyclePid -Force -ErrorAction SilentlyContinue
            throw "cycle $cycle shell did not report icons_remaining=0"
        }
        Start-Sleep -Milliseconds 500
        $after = Get-GuiCounts $cyclePid
        $cycleFailures = @(Get-Lines $cycleErr 'keeps the default icon|keeps the default taskbar identity|icon clear failed|did not keep the icon|window cleanup warnings')
        $result.handle_cycles += [ordered]@{
            cycle = $cycle
            task_id = if ($row.Title -match 'Serapis task (\d+)') { [int]$Matches[1] } else { 0 }
            aumid = $cycleAumid
            aumid_matches = ($cycleAumid -eq ("Serapis.App." + $pkgTwo))
            before_close = $before
            after_close = $after
            icons_remaining_zero = $true
            failures = $cycleFailures
        }
        if ($cycleAumid -ne ("Serapis.App." + $pkgTwo)) {
            Stop-Process -Id $cyclePid -Force -ErrorAction SilentlyContinue
            throw "cycle $cycle AppUserModelID is [$cycleAumid]"
        }
        if ($cycleFailures.Count -gt 0) {
            Stop-Process -Id $cyclePid -Force -ErrorAction SilentlyContinue
            throw "cycle $cycle shell reported failures: $($cycleFailures -join '; ')"
        }
        if ($after.gdi -gt $before.gdi -or $after.user -gt $before.user) {
            Stop-Process -Id $cyclePid -Force -ErrorAction SilentlyContinue
            throw "cycle $cycle leaked handles: before=$($before.gdi)/$($before.user) after=$($after.gdi)/$($after.user)"
        }
        if (Get-Process -Id $cyclePid -ErrorAction SilentlyContinue) {
            Stop-Process -Id $cyclePid -Force -ErrorAction SilentlyContinue
        }
        $shellProcess = $null
        $scanoutHandles = @($cycleChild)
        Start-Sleep -Seconds 1
    }

    $result.shell_identity_lines = @(Get-Lines $shellErr 'uses taskbar identity')
    $result.shell_icon_lines = @(Get-Lines $shellErr 'icons_remaining=')
    $result.shell_failures = @(Get-Lines $shellErr 'keeps the default|icon clear failed|did not keep the icon|window cleanup warnings')
    $result.windowbridge_lines = @($result.app_icon_lines + @(Get-Lines $hvc2 'WINDOWBRIDGE: (launched|resize_task|resize_clear|close_task|close_verify|focused)'))
    $result.close_task_lines = @(Get-Lines $hvc2 'WINDOWBRIDGE: close_task ')
    $result.close_verify_lines = @(Get-Lines $hvc2 'WINDOWBRIDGE: close_verify ')
    $result.systemui_lines = @(Get-Lines $hvc2 'com\.android\.systemui')
    $result.crash_lines = @(Get-Lines $hvc2 'am_crash')
    $systemuiCrashes = @($result.crash_lines | Where-Object { $_ -match 'com\.android\.systemui' })
    if ($systemuiCrashes.Count -gt 0) { throw "com.android.systemui crashed" }
    $badCrashes = @($result.crash_lines | Where-Object { $_ -notmatch 'com\.android\.bluetooth' })
    if ($badCrashes.Count -gt 0) { throw "unexpected crash lines: $($badCrashes -join '; ')" }
}
catch {
    if ($result.error) { $result.error = "$($result.error); $_" } else { $result.error = "$_" }
    Write-Host "ERROR: $($result.error)"
}
finally {
    $trackedSnapshots = @(Get-TrackedProcessSnapshots)
    if ($sessionStarted) {
        try { & $serapis --data-dir $DataDir session stop | Out-Null } catch { }
        $deadline = (Get-Date).AddSeconds(20)
        while ((Get-Date) -lt $deadline) {
            $alive = @($trackedSnapshots | Where-Object { Test-SnapshotAlive $_ })
            if ($alive.Count -eq 0) { break }
            Start-Sleep -Milliseconds 500
        }
    }
    $trackedSnapshots = @($trackedSnapshots + @(Get-TrackedProcessSnapshots))
    foreach ($snap in $trackedSnapshots) {
        if (Test-SnapshotAlive $snap) {
            Stop-Process -Id $snap.ProcessId -Force -ErrorAction SilentlyContinue
        }
    }
    foreach ($proc in @($shellProcesses + @($shellProcess))) {
        if ($null -ne $proc -and (Get-Process -Id $proc.Id -ErrorAction SilentlyContinue)) {
            Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
        }
    }
    Start-Sleep -Seconds 2
    if ($dataDirPrepared) {
        try {
            $hvc2Src = Join-Path $DataDir 'hvc2.log'
            if (Test-Path $hvc2Src) { Copy-Item $hvc2Src (Join-Path $OutDir 'hvc2.log') -Force }
        } catch { }
    }
    $result.leftover_after_stop = @($trackedSnapshots | Where-Object { Test-SnapshotAlive $_ }).Count
    foreach ($proc in @($shellProcesses + @($shellProcess))) {
        if ($null -ne $proc -and (Get-Process -Id $proc.Id -ErrorAction SilentlyContinue)) {
            $result.leftover_after_stop += 1
        }
    }
    $stray = @(Get-Process -ErrorAction SilentlyContinue | Where-Object {
        $_.ProcessName -match '^(crosvm|serapis-supervisor|serapis-shell|serapis)$'
    })
    $result.stray_processes = [ordered]@{
        count = $stray.Count
        names = @($stray | ForEach-Object { $_.ProcessName })
    }
    if ($dataDirPrepared) {
        for ($attempt = 0; $attempt -lt 10; $attempt++) {
            if (-not (Test-Path $DataDir)) { break }
            Remove-Item -Recurse -Force $DataDir -ErrorAction SilentlyContinue
            Start-Sleep -Milliseconds 500
        }
        $result.data_dir_exists = Test-Path $DataDir
    } else {
        $result.data_dir_exists = $false
    }
    try {
        $result.pristine_sha_after = (Get-FileHash $DiskSource -Algorithm SHA256).Hash.ToLower()
    } catch { }
    $freePath = if ($dataDirPrepared) { $DataDir } else { $OutDir }
    $freeDrive = New-Object System.IO.DriveInfo([System.IO.Path]::GetPathRoot([System.IO.Path]::GetFullPath($freePath)))
    $result.free_gb_after = [math]::Round($freeDrive.AvailableFreeSpace / 1GB, 2)
    $json = $result | ConvertTo-Json -Depth 12
    [System.IO.File]::WriteAllText((Join-Path $OutDir 'probe-result.json'), $json, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host $json
}
if ($result.error) { exit 1 }
if ($PristineSha -and $result.pristine_sha_after -and $result.pristine_sha_after -ne $PristineSha.ToLower()) { exit 1 }
exit 0
