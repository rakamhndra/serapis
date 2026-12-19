param(
    [Parameter(Mandatory = $true)][string]$RepoDir,
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$DataDir,
    [Parameter(Mandatory = $true)][string]$DiskSource,
    [Parameter(Mandatory = $true)][string]$KernelSource,
    [Parameter(Mandatory = $true)][string]$OutDir,
    [string]$GpuArgument = 'displays=[[mode=windowed[720,1280]],[mode=windowed[700,1240]],[mode=windowed[680,1200]],[mode=windowed[660,1160]],[mode=windowed[640,1120]],[mode=windowed[620,1080]],[mode=windowed[600,1040]],[mode=windowed[580,1000]]],backend=2d',
    [string]$PristineSha = '',
    [string]$InstallApkTwo = '',
    [string]$InstallApkThree = '',
    [string]$InstallApkFour = '',
    [string]$InstallApkFive = '',
    [string]$InstallApkSix = '',
    [int]$MemMb = 3072,
    [int]$DisplayInputs = 8,
    [int]$DurationSec = 1800,
    [switch]$SmokeOnly,
    [int]$BootTimeoutSec = 180,
    [int]$UnlockAttempts = 3,
    [int]$MinWindows = 8
)

# M3 Task 7 stress probe: eight windows, a three-minute smoke gate and a 30-minute soak.
#
# Starts an eight-display session, launches three system apps and five fixtures into eight
# shell task windows, samples SurfaceFlinger layer count and guest memory over
# `getRuntimeStats`, samples host GDI/USER handles, process memory and commit headroom, runs
# focus/key/resize churn, performs a mid-run close-all plus relaunch, and asserts the approved
# leak thresholds. Everything is cleaned up in finally.

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$source = @'
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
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
    [DllImport("user32.dll")] static extern uint GetGuiResources(IntPtr hProcess, uint flags);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool GlobalMemoryStatusEx(ref MEMORYSTATUSEX buffer);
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
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct MEMORYSTATUSEX
    {
        public uint dwLength;
        public uint dwMemoryLoad;
        public ulong ullTotalPhys;
        public ulong ullAvailPhys;
        public ulong ullTotalPageFile;
        public ulong ullAvailPageFile;
        public ulong ullTotalVirtual;
        public ulong ullAvailVirtual;
        public ulong ullAvailExtendedVirtual;
    }

    static M3Window()
    {
        try { CoInitializeEx(IntPtr.Zero, 0x2); } catch { }
    }

    public static long[] MemoryStatus()
    {
        MEMORYSTATUSEX status = new MEMORYSTATUSEX();
        status.dwLength = (uint)Marshal.SizeOf(typeof(MEMORYSTATUSEX));
        if (!GlobalMemoryStatusEx(ref status)) return new long[] { 0, 0, 0, 0 };
        return new long[] {
            (long)status.ullAvailPhys,
            (long)status.ullTotalPhys,
            (long)status.ullAvailPageFile,
            (long)status.ullTotalPageFile
        };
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

    public static int GuiResources(int pid, int flags)
    {
        IntPtr h = OpenProcess(0x1400, false, pid);
        if (h == IntPtr.Zero) return -1;
        try { return (int)GetGuiResources(h, (uint)flags); }
        finally { CloseHandle(h); }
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

    public static bool ShowScanout(long handle)
    {
        IntPtr h = new IntPtr(handle);
        if (!IsWindow(h)) return false;
        if (!IsWindowVisible(h)) ShowWindow(h, 8);
        return IsWindowVisible(h);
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
        SetForegroundWindow(h);
        BringWindowToTop(h);
        SetFocus(h);
        if (attached) AttachThreadInput(self, previousThread, false);
        return GetForegroundWindow() == h;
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
$activeShellPid = 0
$sessionStarted = $false
$dataDirPrepared = $false
$started = $null
$hvc2 = Join-Path $DataDir 'hvc2.log'

$packages = @(
    'com.android.settings',
    'com.android.deskclock',
    'com.android.gallery3d',
    'dev.serapis.fixture.two',
    'dev.serapis.fixture.three',
    'dev.serapis.fixture.four',
    'dev.serapis.fixture.five',
    'dev.serapis.fixture.six'
)
$fixturePackages = @(
    'dev.serapis.fixture.two',
    'dev.serapis.fixture.three',
    'dev.serapis.fixture.four',
    'dev.serapis.fixture.five',
    'dev.serapis.fixture.six'
)
$fixtureKey = @{
    'dev.serapis.fixture.two' = @(65, 30, 29)
    'dev.serapis.fixture.three' = @(66, 48, 30)
    'dev.serapis.fixture.four' = @(67, 46, 31)
    'dev.serapis.fixture.five' = @(68, 32, 32)
    'dev.serapis.fixture.six' = @(69, 18, 33)
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$result = [ordered]@{
    gpu_argument = $GpuArgument
    mode = if ($SmokeOnly) { 'smoke' } else { 'soak' }
    duration_sec = $DurationSec
    mem_mb = $MemMb
    display_inputs = $DisplayInputs
    free_gb_before = $null
    disk_copy_sha256 = $null
    pristine_sha_after = $null
    boot_ready_ms = $null
    guest_windows = @()
    guest_display_ids = $null
    touch_bind_line = $null
    packages = $packages
    tasks = $null
    aumid_checks = @()
    icon_checks = @()
    baseline = $null
    smoke = $null
    wave1 = $null
    churns = @()
    wave2 = $null
    wave3 = $null
    final_close = $null
    trends = $null
    crash_summary = $null
    layer_samples = @()
    host_samples = @()
    focus_events = @()
    key_events = @()
    resize_events = @()
    scanout_reshows = @()
    errors = @()
    supervisor_err_bytes = $null
    hvc2_log_bytes = $null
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

function Get-TrackedPids {
    return @(Get-TrackedProcessSnapshots | ForEach-Object { $_.ProcessId })
}

function Get-TrackedCrosvmPids {
    $ids = @(Get-TrackedPids)
    if ($ids.Count -eq 0) { return @() }
    return @(Get-Process crosvm -ErrorAction SilentlyContinue |
        Where-Object { $ids -contains $_.Id } |
        ForEach-Object { $_.Id } | Sort-Object)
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
    if ($null -eq $shellProcess -or $activeShellPid -eq 0) { return @() }
    $all = [M3Window]::Find(@($activeShellPid))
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

function Get-SliceAfter([string]$Text, [int]$Offset) {
    if ($null -eq $Text) { return '' }
    if ($Offset -le 0) { return $Text }
    if ($Offset -ge $Text.Length) { return '' }
    return $Text.Substring($Offset)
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
            if ((Get-SliceAfter $text $BeforeOffset) -match $Pattern) { return $true }
        }
        Start-Sleep -Milliseconds 250
    }
    return $false
}

function Wait-WindowIcon([long]$Handle, [int]$Which, [int]$Seconds = 25) {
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

function Get-TaskRow([object[]]$Rows, [int]$TaskId) {
    return ($Rows | Where-Object { $_.Title -eq "Serapis task $TaskId" } | Select-Object -First 1)
}

function Get-TaskIdFromTitle([string]$Title) {
    if ($Title -match 'Serapis task (\d+)') { return [int]$Matches[1] }
    return 0
}

function Get-GuiCounts([int]$ProcessId) {
    return [ordered]@{
        gdi = [M3Window]::GuiResources($ProcessId, 0)
        user = [M3Window]::GuiResources($ProcessId, 1)
    }
}

function Get-ProcessBytes([int[]]$Pids) {
    $priv = [long]0
    $ws = [long]0
    foreach ($procId in $Pids) {
        $p = Get-Process -Id $procId -ErrorAction SilentlyContinue
        if ($null -ne $p) {
            $priv += $p.PrivateMemorySize64
            $ws += $p.WorkingSet64
        }
    }
    return [ordered]@{ private = $priv; working_set = $ws }
}

function Get-SessionState {
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = (& $serapis --data-dir $DataDir status --json 2>&1 | Out-String).Trim()
    } finally {
        $ErrorActionPreference = $prevEap
    }
    try {
        $value = $out | ConvertFrom-Json
        if ($value -is [string]) { $value = $value | ConvertFrom-Json }
        if ($null -ne $value.state) { return [string]$value.state }
    } catch { }
    return 'unknown'
}

function Get-GuestStats {
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = (& $serapis --data-dir $DataDir dev stats --json 2>&1 | Out-String).Trim()
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevEap
    }
    if ($code -ne 0) { return $null }
    try {
        $value = $out | ConvertFrom-Json
        if ($value -is [string]) { $value = $value | ConvertFrom-Json }
        return [ordered]@{
            surface_layers = [int]$value.surface_layers
            mem_avail_kb = [long]$value.mem_avail_kb
        }
    } catch {
        return $null
    }
}

function Get-RequiredGuestStats {
    for ($attempt = 0; $attempt -lt 3; $attempt++) {
        $stats = Get-GuestStats
        if ($null -ne $stats) { return $stats }
        Start-Sleep -Milliseconds 500
    }
    throw "serapis dev stats --json returned no runtime stats"
}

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

function Stop-ShellProcess($Process) {
    if ($null -ne $Process) {
        try {
            if (Get-Process -Id $Process.Id -ErrorAction SilentlyContinue) {
                Stop-Process -Id $Process.Id -Force -ErrorAction SilentlyContinue
            }
        } catch { }
    }
}

function Read-TaskMap([string]$ErrFile) {
    $map = @{}
    foreach ($line in @(Get-Content $ErrFile -ErrorAction SilentlyContinue)) {
        if ($line -match 'registered (\S+) as task (\d+)') {
            $map[$Matches[1]] = [int]$Matches[2]
        }
    }
    return $map
}

function Wait-EightTasks([string]$ErrFile, [string]$OutLog, [string]$Phase, [int]$LogOffset = 0) {
    $deadline = (Get-Date).AddSeconds(90)
    $allDrawn = $false
    while ((Get-Date) -lt $deadline) {
        if ($activeShellPid -eq 0 -or -not (Get-Process -Id $activeShellPid -ErrorAction SilentlyContinue)) {
            throw "shell exited before 8 task windows were drawn ($Phase)"
        }
        $text = Get-LogText $hvc2
        if ($text) {
            $slice = Get-SliceAfter $text $LogOffset
            $allDrawn = $true
            foreach ($package in $packages) {
                if ($slice -notmatch [regex]::Escape("Displayed $package/")) { $allDrawn = $false; break }
            }
        }
        $rows = @(Get-ShellTaskWindows)
        if ($allDrawn -and $rows.Count -eq $packages.Count) { break }
        Start-Sleep -Milliseconds 500
    }
    if (-not $allDrawn) { throw "not every package reached Displayed before the deadline ($Phase)" }
    $rows = @(Get-ShellTaskWindows)
    if ($rows.Count -ne $packages.Count) {
        throw "found $($rows.Count) shell task windows, expected $($packages.Count) ($Phase)"
    }
    $map = Read-TaskMap $ErrFile
    foreach ($package in $packages) {
        if (-not $map.ContainsKey($package)) { throw "no registered task for $package ($Phase)" }
    }
    return [ordered]@{ rows = $rows; map = $map }
}

function Verify-TaskIdentity([object[]]$Rows, $TaskMap, [string]$Phase) {
    $aumids = @()
    $iconChecks = @()
    foreach ($package in $packages) {
        $taskId = [int]$TaskMap[$package]
        $row = Get-TaskRow $Rows $taskId
        if ($null -eq $row) { throw "missing host window for task $taskId ($package, $Phase)" }
        $expected = "Serapis.App." + $package
        $deadline = (Get-Date).AddSeconds(20)
        $aumid = $null
        while ((Get-Date) -lt $deadline) {
            $aumid = [M3Window]::GetAumid($row.Handle)
            if ($aumid -eq $expected) { break }
            Start-Sleep -Milliseconds 250
        }
        if ($aumid -ne $expected) { throw "task $taskId AppUserModelID is [$aumid], expected $expected ($Phase)" }
        $aumids += $aumid
        if (-not (Wait-WindowIcon $row.Handle 1 30)) { throw "task $taskId has no ICON_BIG ($Phase)" }
        $iconChecks += [ordered]@{
            package = $package
            task_id = $taskId
            handle = $row.Handle
            aumid = $aumid
            icon_big = [M3Window]::GetWindowIcon($row.Handle, 1)
        }
    }
    if (($aumids | Sort-Object -Unique).Count -ne $packages.Count) {
        throw "the 8 AppUserModelIDs are not distinct ($Phase)"
    }
    return [ordered]@{ aumid_checks = $aumids; icon_checks = $iconChecks }
}

function Get-CurrentFocus {
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = (& $serapis --data-dir $DataDir app focus --json 2>&1 | Out-String).Trim()
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevEap
    }
    if ($code -ne 0) { return $null }
    try {
        $value = $out | ConvertFrom-Json
        if ($value -is [string]) { $value = $value | ConvertFrom-Json }
        return $value
    } catch {
        return $null
    }
}

function Invoke-FocusCheck([int]$TaskId, [string]$Package, [string]$Phase) {
    $rows = @(Get-ShellTaskWindows)
    $row = Get-TaskRow $rows $TaskId
    if ($null -eq $row) { throw "missing host window for task $TaskId ($Phase)" }
    $pattern = "WINDOWBRIDGE: focused task=$TaskId "
    $before = Count-Pattern $hvc2 $pattern
    if (-not (Activate-ForFocus $row.Handle)) { throw "cannot focus task $TaskId ($Phase)" }
    $deadline = (Get-Date).AddSeconds(15)
    $focused = $false
    while ((Get-Date) -lt $deadline) {
        if ((Count-Pattern $hvc2 $pattern) -gt $before) { $focused = $true; break }
        $current = Get-CurrentFocus
        if ($null -ne $current -and [int]$current.task_id -eq $TaskId) { $focused = $true; break }
        Start-Sleep -Milliseconds 300
    }
    if (-not $focused) { throw "task $TaskId did not become guest-focused ($Phase)" }
    return [ordered]@{ phase = $Phase; task_id = $TaskId; package = $Package }
}

function Invoke-KeyCheck([int]$TaskId, [string]$Package, [string]$Phase) {
    $rows = @(Get-ShellTaskWindows)
    $row = Get-TaskRow $rows $TaskId
    if ($null -eq $row) { throw "missing host window for task $TaskId ($Phase)" }
    if (-not (Activate-ForFocus $row.Handle)) { throw "cannot focus task $TaskId for key ($Phase)" }
    $deadline = (Get-Date).AddSeconds(12)
    $focused = $false
    while ((Get-Date) -lt $deadline) {
        $current = Get-CurrentFocus
        if ($null -ne $current -and [int]$current.task_id -eq $TaskId) { $focused = $true; break }
        Start-Sleep -Milliseconds 300
    }
    if (-not $focused) { throw "focus did not settle for task $TaskId ($Phase)" }
    Start-Sleep -Milliseconds 400
    $child = [M3Window]::FirstCrosvmChild($row.Handle)
    if ($child -eq 0) { throw "task $TaskId has no crosvm child ($Phase)" }
    $key = $fixtureKey[$Package]
    $ownPattern = "INPUT_FIXTURE: pkg=" + [regex]::Escape($Package) + " key=" + $key[2] + " "
    $ownBefore = Count-Pattern $hvc2 $ownPattern
    $strayBefore = @{}
    foreach ($fixture in $fixturePackages) {
        if ($fixture -ne $Package) {
            $strayBefore[$fixture] = Count-Pattern $hvc2 ("INPUT_FIXTURE: pkg=" + [regex]::Escape($fixture) + " key=")
        }
    }
    [void][M3Window]::SendKey($child, $key[0], $key[1])
    if (-not (Wait-NewPattern $hvc2 $ownPattern $ownBefore 10)) {
        throw "key was not delivered to $Package ($Phase)"
    }
    Start-Sleep -Milliseconds 400
    foreach ($fixture in $fixturePackages) {
        if ($fixture -eq $Package) { continue }
        $after = Count-Pattern $hvc2 ("INPUT_FIXTURE: pkg=" + [regex]::Escape($fixture) + " key=")
        if ($after -ne $strayBefore[$fixture]) { throw "stray key reached $fixture after $Package ($Phase)" }
    }
    return [ordered]@{ phase = $Phase; task_id = $TaskId; package = $Package; key_code = $key[2]; delivered = $true; stray_keys = 0 }
}

function Invoke-ResizeCheck([int]$TaskId, [string]$Package, [string]$Phase) {
    $rows = @(Get-ShellTaskWindows)
    $row = Get-TaskRow $rows $TaskId
    if ($null -eq $row) { throw "missing host window for task $TaskId ($Phase)" }
    $configBefore = Get-LastFixtureConfig $hvc2 $Package
    if ($null -eq $configBefore) { throw "no configuration baseline for $Package ($Phase)" }
    $configCountBefore = Count-Pattern $hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=" + [regex]::Escape($Package))
    $offset = Get-LogLength $hvc2
    if (-not [M3Window]::ResizeClient($row.Handle, 600, 1100)) {
        throw "cannot resize host window for task $TaskId ($Phase)"
    }
    $pattern = "WINDOWBRIDGE: resize_task task=$TaskId display=(\d+) width=600 height=1100 dpi=(\d+)"
    if (-not (Wait-RegexAfter $hvc2 $pattern $offset 20)) {
        throw "resize_task was not logged for task $TaskId ($Phase)"
    }
    $matches = [regex]::Matches((Get-LogText $hvc2), $pattern)
    $last = $matches[$matches.Count - 1]
    $dpi = [int]$last.Groups[2].Value
    if (-not (Wait-NewPattern $hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=" + [regex]::Escape($Package)) $configCountBefore 15)) {
        throw "no configuration change for $Package ($Phase)"
    }
    $configAfter = Get-LastFixtureConfig $hvc2 $Package
    $dpDelta = [math]::Abs($configAfter.width_dp - $configBefore.width_dp)
    $restoreOffset = Get-LogLength $hvc2
    $restoreConfigBefore = Count-Pattern $hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=" + [regex]::Escape($Package))
    if (-not [M3Window]::ResizeClient($row.Handle, 670, 1200)) {
        throw "cannot restore host window for task $TaskId ($Phase)"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: resize_task task=$TaskId display=\d+ width=670 height=1200 dpi=320" $restoreOffset 20)) {
        throw "restore resize_task was not logged ($Phase)"
    }
    if (-not (Wait-NewPattern $hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=" + [regex]::Escape($Package)) $restoreConfigBefore 15)) {
        throw "no restore configuration change for $Package ($Phase)"
    }
    $configRestored = Get-LastFixtureConfig $hvc2 $Package
    $restoreDelta = [math]::Abs($configRestored.width_dp - $configBefore.width_dp)
    if ($dpi -ne 287) { throw "host resize used dpi $dpi, expected 287 ($Phase)" }
    if ($dpDelta -gt 1) { throw "resize changed dp width by $dpDelta ($Phase)" }
    if ($restoreDelta -gt 1) { throw "restore changed dp width by $restoreDelta ($Phase)" }
    return [ordered]@{
        phase = $Phase
        task_id = $TaskId
        package = $Package
        dpi = $dpi
        before_dp = $configBefore.width_dp
        after_dp = $configAfter.width_dp
        dp_delta = $dpDelta
        restored_dp = $configRestored.width_dp
        restore_delta = $restoreDelta
    }
}

function Invoke-CloseAll([object[]]$Rows, [string]$ErrFile, [string]$Phase) {
    $handles = @()
    foreach ($row in $Rows) {
        $child = [M3Window]::FirstCrosvmChild($row.Handle)
        if ($child -ne 0) { $handles += $child }
    }
    $hvcOffset = Get-LogLength $hvc2
    $shellOffset = Get-LogLength $ErrFile
    foreach ($row in $Rows) {
        [void][M3Window]::PostClose($row.Handle)
    }
    $deadline = (Get-Date).AddSeconds(30)
    $allGone = $false
    while ((Get-Date) -lt $deadline) {
        if (@(Get-ShellTaskWindows).Count -eq 0) { $allGone = $true; break }
        Start-Sleep -Milliseconds 300
    }
    if (-not $allGone) { throw "closed task windows did not all disappear ($Phase)" }
    if (-not (Wait-RegexAfter $ErrFile "icons_remaining=0" $shellOffset 15)) {
        throw "shell did not report icons_remaining=0 ($Phase)"
    }
    $gonePattern = 'WINDOWBRIDGE: close_verify task=\d+ package=\S+ task_present=false surface_present=(true|false) queries_ok=true'
    $absentPattern = 'WINDOWBRIDGE: close_verify task=\d+ package=\S+ task_present=false surface_present=false queries_ok=true'
    $deadline = (Get-Date).AddSeconds(30)
    $goneCount = 0
    $absentCount = 0
    while ((Get-Date) -lt $deadline) {
        $text = Get-LogText $hvc2
        if ($text) {
            $slice = Get-SliceAfter $text $hvcOffset
            $goneCount = [regex]::Matches($slice, $gonePattern).Count
            $absentCount = [regex]::Matches($slice, $absentPattern).Count
            if ($goneCount -ge $packages.Count) { break }
        }
        Start-Sleep -Milliseconds 400
    }
    if ($goneCount -lt $packages.Count) {
        throw "close_verify reported $goneCount of $($packages.Count) tasks gone with queries_ok=true ($Phase)"
    }
    if ($absentCount -lt ($packages.Count - 1)) {
        throw "close_verify reported only $absentCount of 8 tasks without a surface ($Phase)"
    }
    $failLines = @(Get-Lines $ErrFile 'close failed for task|closeTask failed for task|the close worker for task|window cleanup warnings|keeps the default icon|keeps the default taskbar identity|icon clear failed|did not keep the icon')
    if ($failLines.Count -gt 0) {
        throw "shell reported failures during close ($Phase): $($failLines -join '; ')"
    }
    return [ordered]@{
        phase = $Phase
        scanout_handles = $handles
        windows_gone = $true
        icons_remaining_zero = $true
        close_verify_count = $goneCount
        close_verify_surface_absent = $absentCount
        failures = 0
    }
}

function Get-SlopePerHour([double[]]$Xs, [double[]]$Ys) {
    $n = $Xs.Count
    if ($n -lt 2) { return 0.0 }
    $sx = 0.0; $sy = 0.0; $sxx = 0.0; $sxy = 0.0
    for ($i = 0; $i -lt $n; $i++) {
        $sx += $Xs[$i]
        $sy += $Ys[$i]
        $sxx += $Xs[$i] * $Xs[$i]
        $sxy += $Xs[$i] * $Ys[$i]
    }
    $den = ($n * $sxx) - ($sx * $sx)
    if ([math]::Abs($den) -lt 1e-9) { return 0.0 }
    return ((($n * $sxy) - ($sx * $sy)) / $den) * 3600.0
}

function Get-MinMax([double[]]$Values) {
    if ($Values.Count -eq 0) { return [ordered]@{ min = 0.0; max = 0.0 } }
    $min = $Values[0]
    $max = $Values[0]
    foreach ($v in $Values) {
        if ($v -lt $min) { $min = $v }
        if ($v -gt $max) { $max = $v }
    }
    return [ordered]@{ min = $min; max = $max }
}

function Get-CrashFacts {
    $text = Get-LogText $hvc2
    $lines = @()
    if ($text) { $lines = @($text -split "`r?`n") }
    $crashLines = @($lines | Where-Object { $_ -match 'am_crash: \[' } | ForEach-Object { $_.Trim() })
    $badCrashes = @($crashLines | Where-Object { $_ -notmatch 'am_crash: \[\d+,\d+,com\.android\.bluetooth,' })
    $anrLines = @($lines | Where-Object { $_ -match 'am_anr: \[' } | ForEach-Object { $_.Trim() })
    $badAnrs = @($anrLines | Where-Object { $_ -match 'com\.android\.(systemui|settings|deskclock|gallery3d)|dev\.serapis\.fixture\.' })
    $killLines = @($lines | Where-Object { $_ -match 'am_kill: \[|lowmemorykiller.*[Kk]ill|lmkd.*[Kk]ill' } | ForEach-Object { $_.Trim() })
    $ourKills = @($killLines | Where-Object { $_ -match 'com\.android\.(settings|deskclock|gallery3d)|dev\.serapis\.fixture\.' })
    return [ordered]@{
        crash_count = $crashLines.Count
        crash_lines = @($crashLines | Select-Object -First 20)
        bad_crash_count = $badCrashes.Count
        bad_crashes = @($badCrashes | Select-Object -First 10)
        anr_count = $anrLines.Count
        bad_anr_count = $badAnrs.Count
        bad_anrs = @($badAnrs | Select-Object -First 10)
        kill_count = $killLines.Count
        our_kill_count = $ourKills.Count
        our_kills = @($ourKills | Select-Object -First 10)
    }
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
        throw "DataDir must be a throwaway session- directory under the system temp root or under OutDir"
    }
    if ($packages.Count -ne 8) { throw "the probe requires exactly 8 packages" }
    $DataDir = $resolvedData
    $hvc2 = Join-Path $DataDir 'hvc2.log'

    $dataDrive = New-Object System.IO.DriveInfo([System.IO.Path]::GetPathRoot($DataDir))
    $result.free_gb_before = [math]::Round($dataDrive.AvailableFreeSpace / 1GB, 2)
    if ($dataDrive.AvailableFreeSpace -lt 18GB) {
        throw "free space $($result.free_gb_before) GB is below the 18 GB floor"
    }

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

    $supArgs = @(
        '--crosvm', $crosvm,
        '--root', $DataDir,
        '--kernel', (Join-Path $DataDir 'kernel.bin'),
        '--initrd', (Join-Path $DataDir 'initramfs.img'),
        '--block', (Join-Path $DataDir 'gpt.raw'),
        '--mem', $MemMb.ToString(),
        '--session', 'serapis',
        '--profile', 'phone',
        '--sensors',
        '--gpu-argument', $GpuArgument,
        '--display-inputs', $DisplayInputs.ToString()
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
    $deadline = (Get-Date).AddSeconds(30)
    $windows = @()
    while ((Get-Date) -lt $deadline) {
        $windows = @(Get-GuestWindows)
        if ($windows.Count -ge $MinWindows) { break }
        Start-Sleep -Milliseconds 500
    }
    if ($windows.Count -lt $MinWindows) {
        throw "found $($windows.Count) visible CROSVM windows, expected at least $MinWindows"
    }
    $areas = @()
    foreach ($w in $windows) { $areas += [long]($w.ClientWidth * $w.ClientHeight) }
    if (($areas | Sort-Object -Unique).Count -ne $windows.Count) {
        $sizes = ($windows | ForEach-Object { "$($_.ClientWidth)x$($_.ClientHeight)" }) -join ', '
        throw "CROSVM windows do not have distinct client areas: $sizes"
    }
    $result.guest_windows = @($windows | ForEach-Object {
        [ordered]@{ handle = $_.Handle; client_width = $_.ClientWidth; client_height = $_.ClientHeight }
    })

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
        if ($windows.Count -lt $MinWindows) {
            throw "found $($windows.Count) visible CROSVM windows while waiting for paint, expected $MinWindows"
        }
    }
    if (-not $allPainted) { throw "not every display scanout painted before launching apps" }

    if ($UnlockAttempts -gt 0 -and $windows.Count -gt 0) {
        $unlockTarget = $windows | Select-Object -First 1
        $lockDeadline = (Get-Date).AddSeconds(45)
        $lockSettled = $false
        while ((Get-Date) -lt $lockDeadline) {
            if ((Get-LogText $hvc2) -match 'FINISHED transition:.*to=LOCKSCREEN') { $lockSettled = $true; break }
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
            Start-Sleep -Milliseconds 1500
            if ((Get-LogText $hvc2) -match 'FINISHED transition:.*from=LOCKSCREEN, to=GONE') { break }
        }
        if (-not $anySent) { throw "unlock swipe was not posted" }
        $unlocked = $false
        $unlockDeadline = (Get-Date).AddSeconds(30)
        while ((Get-Date) -lt $unlockDeadline) {
            if ((Get-LogText $hvc2) -match 'FINISHED transition:.*from=LOCKSCREEN, to=GONE') { $unlocked = $true; break }
            Start-Sleep -Milliseconds 500
        }
        if (-not $unlocked) { throw "keyguard did not finish the LOCKSCREEN to GONE transition" }
    }
    Start-Sleep -Seconds 3

    $L_boot = (Get-RequiredGuestStats).surface_layers
    $result.baseline = [ordered]@{ L_boot = $L_boot; G_boot = $null; U_boot = $null }

    $fixtureApks = @($InstallApkTwo, $InstallApkThree, $InstallApkFour, $InstallApkFive, $InstallApkSix)
    foreach ($apk in $fixtureApks) {
        if (-not $apk) { continue }
        $installOut = (& $serapis --data-dir $DataDir app install $apk --reinstall --json 2>&1 | Out-String).Trim()
        if ($LASTEXITCODE -ne 0) { throw "fixture install failed: $installOut" }
    }

    $shellProcess = Start-ShellProcess -LaunchPackages $packages -ErrFile $shellErr -OutFile (Join-Path $OutDir 'shell.out.log')
    $shellProcesses += $shellProcess
    $activeShellPid = [int]$shellProcess.Id
    $wave1 = Wait-EightTasks $shellErr (Join-Path $OutDir 'shell.out.log') 'wave1'
    $expectedDisplays = @(0, 2, 3, 4, 5, 6, 7, 8)
    $displayLines = @(Get-Lines $hvc2 'WINDOWBRIDGE: display id=')
    $displayIds = @()
    foreach ($line in $displayLines) {
        if ($line -match 'WINDOWBRIDGE: display id=(\d+)') { $displayIds += [int]$Matches[1] }
    }
    $displayIds = @($displayIds | Sort-Object -Unique)
    $result.guest_display_ids = $displayIds
    if (($displayIds -join ',') -ne ($expectedDisplays -join ',')) {
        throw "guest display ids are [$($displayIds -join ', ')], expected [$($expectedDisplays -join ', ')]"
    }
    if (-not (Wait-Pattern $hvc2 'WINDOWBRIDGE: touch_bind_count=' 30)) {
        throw "agent did not log touch_bind_count"
    }
    $touchLines = @(Get-Lines $hvc2 'WINDOWBRIDGE: touch_bind_count=')
    $touchLine = $touchLines[$touchLines.Count - 1]
    $result.touch_bind_line = $touchLine
    if ($touchLine -notmatch 'touch_bind_count=(\d+) devices=(\d+) displays=\[([^\]]*)\]') {
        throw "unrecognized touch_bind line: $touchLine"
    }
    $touchCount = [int]$Matches[1]
    $touchDevices = [int]$Matches[2]
    $touchDisplays = $Matches[3]
    if ($touchCount -ne $DisplayInputs -or $touchDevices -lt $DisplayInputs) {
        throw "touch binding is count=$touchCount devices=$touchDevices, expected $DisplayInputs touch devices"
    }
    if ($touchDisplays -ne ($expectedDisplays -join ', ')) {
        throw "touch bind displays are [$touchDisplays], expected [$($expectedDisplays -join ', ')]"
    }
    $taskMap = $wave1.map
    $result.tasks = $taskMap
    $identity = Verify-TaskIdentity $wave1.rows $taskMap 'wave1'
    $result.aumid_checks = $identity.aumid_checks
    $result.icon_checks = $identity.icon_checks
    foreach ($row in $wave1.rows) {
        if ($row.ClientWidth -ne 670 -or $row.ClientHeight -ne 1200) {
            throw "task window $($row.Title) is $($row.ClientWidth)x$($row.ClientHeight), expected 670x1200"
        }
        $colors = 0
        $cw = 0
        $ch = 0
        $fraction = [M3Window]::Capture($row.Handle, '', [ref]$colors, [ref]$cw, [ref]$ch)
        if ($fraction -lt 0.05) { throw "task window $($row.Title) capture is black" }
    }
    Start-Sleep -Seconds 8
    $L0 = (Get-RequiredGuestStats).surface_layers
    $gu0 = Get-GuiCounts $activeShellPid
    $G0 = $gu0.gdi
    $U0 = $gu0.user
    $result.baseline = [ordered]@{ L_boot = $L_boot; L0 = $L0; G0 = $G0; U0 = $U0 }
    if ($L0 -le $L_boot) { throw "surface layer count did not rise after launching 8 apps (L_boot=$L_boot L0=$L0)" }
    if ($G0 -le 0 -or $U0 -le 0) { throw "shell handle baseline is invalid (gdi=$G0 user=$U0)" }

    $crosvmPidBaseline = (@(Get-TrackedCrosvmPids) -join '+')
    $supervisorPid = [int]$supervisorProcess.Id

    $smoke = [ordered]@{ passed = $false }
    $taskTwo = [int]$taskMap['dev.serapis.fixture.two']
    $taskThree = [int]$taskMap['dev.serapis.fixture.three']
    $focusEvent = Invoke-FocusCheck $taskTwo 'dev.serapis.fixture.two' 'smoke'
    $result.focus_events += $focusEvent
    $keyEvent = Invoke-KeyCheck $taskTwo 'dev.serapis.fixture.two' 'smoke'
    $result.key_events += $keyEvent
    $resizeEvent = Invoke-ResizeCheck $taskTwo 'dev.serapis.fixture.two' 'smoke'
    $result.resize_events += $resizeEvent
    $smoke.focus = $focusEvent
    $smoke.key = $keyEvent
    $smoke.resize = $resizeEvent
    $smoke.baseline = $result.baseline
    $smoke.display_ids = $displayIds
    $smoke.touch_bind_line = $touchLine

    if ($SmokeOnly) {
        $close = Invoke-CloseAll @(Get-ShellTaskWindows) $shellErr 'smoke'
        $L_close = (Get-RequiredGuestStats).surface_layers
        $afterGu = Get-GuiCounts $activeShellPid
        if (-not ($L_close -le ($L_boot + 4) -and $L_close -lt $L0)) {
            throw "smoke close-all layer count $L_close did not return near L_boot=$L_boot or below L0=$L0"
        }
        $smoke.close_all = [ordered]@{
            scanouts_captured = $close.scanout_handles.Count
            windows_gone = $close.windows_gone
            icons_remaining_zero = $close.icons_remaining_zero
            close_verify_count = $close.close_verify_count
            close_verify_surface_absent = $close.close_verify_surface_absent
            L_close = $L_close
            gdi_after = $afterGu.gdi
            user_after = $afterGu.user
        }
        $smoke.passed = $true
        $result.smoke = $smoke
        $result.wave1 = [ordered]@{ duration_sec = 0; L0 = $L0; note = 'smoke only' }
    } else {
        $result.smoke = $smoke
        $soakStart = Get-Date
        $waveIndex = 1
        $waveBase = @{}
        $waveBase[1] = [ordered]@{ L = $L0; G = $G0; U = $U0 }
        $waveHost = @{}
        $waveLayers = @{}
        $waveHost[1] = @()
        $waveLayers[1] = @()
        $waveLayers[1] += [ordered]@{ t = 0; surface_layers = $L0; mem_avail_kb = (Get-RequiredGuestStats).mem_avail_kb; wave = 'wave1' }
        $result.layer_samples += $waveLayers[1][0]
        $tasksDone = @{}
        $nextHost = 0
        $nextLayer = 0
        $churnEntries = @()
        $waveSummaries = @()
        $scripts = @{}
        if ($DurationSec -ge 1500) {
            $scripts[150] = @('focus', 'dev.serapis.fixture.two')
            $scripts[300] = @('resize', 'dev.serapis.fixture.three')
            $scripts[450] = @('focus', 'com.android.gallery3d')
            $scripts[600] = @('churn', '1')
            $scripts[750] = @('focus', 'dev.serapis.fixture.four')
            $scripts[900] = @('focus', 'dev.serapis.fixture.five')
            $scripts[1080] = @('resize', 'dev.serapis.fixture.two')
            $scripts[1110] = @('focus', 'dev.serapis.fixture.six')
            $scripts[1200] = @('churn', '2')
            $scripts[1350] = @('focus', 'dev.serapis.fixture.three')
            $scripts[1500] = @('focus', 'com.android.deskclock')
            $scripts[1650] = @('resize', 'dev.serapis.fixture.three')
        } else {
            $scripts[[int]($DurationSec / 2)] = @('churn', '1')
        }

        while ($true) {
            $t = [math]::Round(((Get-Date) - $soakStart).TotalSeconds, 1)
            if ($t -ge $DurationSec) { break }
            $waveName = "wave$waveIndex"
            if ($t -ge $nextHost) {
                $mem = [M3Window]::MemoryStatus()
                $shellMem = Get-ProcessBytes @($activeShellPid)
                $crosvmPids = @(Get-TrackedCrosvmPids)
                $crosvmMem = Get-ProcessBytes ([int[]]$crosvmPids)
                $gu = Get-GuiCounts $activeShellPid
                $rowsNow = @(Get-ShellTaskWindows)
                $sample = [ordered]@{
                    t = $t
                    phase = $waveName
                    gdi = $gu.gdi
                    user = $gu.user
                    shell_private_mb = [math]::Round($shellMem.private / 1MB, 2)
                    shell_ws_mb = [math]::Round($shellMem.working_set / 1MB, 2)
                    crosvm_private_mb = [math]::Round($crosvmMem.private / 1MB, 2)
                    crosvm_ws_mb = [math]::Round($crosvmMem.working_set / 1MB, 2)
                    avail_phys_mb = [math]::Round($mem[0] / 1MB, 2)
                    avail_commit_mb = [math]::Round($mem[2] / 1MB, 2)
                    task_windows = $rowsNow.Count
                    session_state = Get-SessionState
                    crosvm_pids = (@($crosvmPids) -join '+')
                    supervisor_alive = [bool](Get-Process -Id $supervisorPid -ErrorAction SilentlyContinue)
                }
                if ($sample.avail_phys_mb -lt 128) { throw "host free physical memory fell to $($sample.avail_phys_mb) MB at t=$t" }
                if ($sample.avail_commit_mb -lt 512) { throw "host commit headroom fell to $($sample.avail_commit_mb) MB at t=$t" }
                if ($sample.session_state -ne 'ready') { throw "session state is $($sample.session_state) at t=$t" }
                if (-not $sample.supervisor_alive) { throw "supervisor exited at t=$t" }
                if ($sample.crosvm_pids -ne $crosvmPidBaseline) { throw "crosvm pid set changed from [$crosvmPidBaseline] to [$($sample.crosvm_pids)] at t=$t" }
                if ($rowsNow.Count -ne $packages.Count) { throw "task window count is $($rowsNow.Count) at t=$t" }
                $baseNow = $waveBase[$waveIndex]
                if ($sample.gdi -gt ($baseNow.G + 8) -or $sample.user -gt ($baseNow.U + 8)) {
                    throw "$waveName shell handles grew past baseline at t=$t (gdi=$($sample.gdi) user=$($sample.user))"
                }
                $waveHost[$waveIndex] += $sample
                $result.host_samples += $sample
                $nextHost = $t + 60
            }
            if ($t -ge $nextLayer) {
                $stats = Get-RequiredGuestStats
                $entry = [ordered]@{ t = $t; wave = $waveName; surface_layers = $stats.surface_layers; mem_avail_kb = $stats.mem_avail_kb }
                $baseL = $waveBase[$waveIndex].L
                if ($stats.surface_layers -gt ($baseL + 2)) {
                    throw "$waveName surface layer count rose to $($stats.surface_layers) above $baseL + 2 at t=$t"
                }
                if ($stats.mem_avail_kb -lt 131072) {
                    throw "guest memory available fell to $($stats.mem_avail_kb) KiB at t=$t"
                }
                $waveLayers[$waveIndex] += $entry
                $result.layer_samples += $entry
                $nextLayer = $t + 120
            }
            foreach ($key in @($scripts.Keys | Sort-Object)) {
                $mark = [int]$key
                if ($t -lt $mark -or $tasksDone.ContainsKey($mark)) { continue }
                $action = $scripts[$key]
                if ($action[0] -eq 'churn') {
                    $churnNo = [int]$action[1]
                    $tasksDone[$mark] = $true
                    $preCloseStats = Get-RequiredGuestStats
                    $rowsClose = @(Get-ShellTaskWindows)
                    $churnClose = Invoke-CloseAll $rowsClose $shellErr "churn$churnNo"
                    $L_close = (Get-RequiredGuestStats).surface_layers
                    $closeGu = Get-GuiCounts $activeShellPid
                    $baseLNow = $waveBase[$waveIndex].L
                    if (-not ($L_close -le ($L_boot + 16) -and $L_close -le ($baseLNow - 8))) {
                        throw "churn $churnNo close-all layer count $L_close did not drop 8 below $baseLNow or stay within L_boot+16 ($($L_boot + 16))"
                    }
                    if ($closeGu.gdi -gt 40 -or $closeGu.user -gt 30) {
                        throw "churn $churnNo closed shell handles are high (gdi=$($closeGu.gdi) user=$($closeGu.user))"
                    }
                    $churnEntry = [ordered]@{
                        churn = $churnNo
                        wave = $waveIndex
                        t = $t
                        L_pre = $preCloseStats.surface_layers
                        L_close = $L_close
                        close_verify_count = $churnClose.close_verify_count
                        close_verify_surface_absent = $churnClose.close_verify_surface_absent
                        icons_remaining_zero = $churnClose.icons_remaining_zero
                        gdi_after_close = $closeGu.gdi
                        user_after_close = $closeGu.user
                        scanouts = $churnClose.scanout_handles.Count
                    }
                    Stop-ShellProcess $shellProcess
                    $shellProcess = $null
                    $activeShellPid = 0
                    Start-Sleep -Seconds 1
                    $shown = Show-Scanouts ([long[]]$churnClose.scanout_handles)
                    $result.scanout_reshows += [ordered]@{ stage = "before_wave$($waveIndex + 1)"; visible = $shown }
                    if ($shown -lt $packages.Count) { throw "only $shown of 8 CROSVM scanouts could be restored after churn $churnNo" }
                    $nextWave = $waveIndex + 1
                    $waveLogOffset = Get-LogLength $hvc2
                    $nextErr = Join-Path $OutDir ("shell-wave{0}.err.log" -f $nextWave)
                    $shellProcess = Start-ShellProcess -LaunchPackages $packages -ErrFile $nextErr -OutFile (Join-Path $OutDir ("shell-wave{0}.out.log" -f $nextWave))
                    $shellProcesses += $shellProcess
                    $activeShellPid = [int]$shellProcess.Id
                    $waveTasks = Wait-EightTasks $nextErr (Join-Path $OutDir ("shell-wave{0}.out.log" -f $nextWave)) "wave$nextWave" $waveLogOffset
                    $taskMap = $waveTasks.map
                    $identityNext = Verify-TaskIdentity $waveTasks.rows $taskMap "wave$nextWave"
                    $shellErr = $nextErr
                    Start-Sleep -Seconds 60
                    $newL = (Get-RequiredGuestStats).surface_layers
                    $newGu = Get-GuiCounts $activeShellPid
                    $tAfter = [math]::Round(((Get-Date) - $soakStart).TotalSeconds, 1)
                    $prevL = $waveBase[$waveIndex].L
                    $waveIndex = $nextWave
                    $waveBase[$waveIndex] = [ordered]@{ L = $newL; G = $newGu.gdi; U = $newGu.user }
                    $waveHost[$waveIndex] = @()
                    $waveLayers[$waveIndex] = @()
                    $churnEntry["L_after"] = $newL
                    $churnEntry["G_after"] = $newGu.gdi
                    $churnEntry["U_after"] = $newGu.user
                    $churnEntry["t_after"] = $tAfter
                    $churnEntries += $churnEntry
                    $result.churns = $churnEntries
                    $result["wave$waveIndex"] = [ordered]@{
                        t_start = $tAfter
                        layer_baseline = $newL
                        gdi_baseline = $newGu.gdi
                        user_baseline = $newGu.user
                        aumids_distinct = $true
                        icons = $identityNext.icon_checks.Count
                    }
                    if (($newL - $L0) -gt 10 -or ($newL - $L0) -lt -4) {
                        throw "wave $waveIndex baseline layer count $newL differs from wave 1 $L0 outside -4..10 after churn $churnNo"
                    }
                    if (($newL - $prevL) -gt 10) {
                        throw "wave $waveIndex baseline layer count $newL jumped $($newL - $prevL) above wave $($waveIndex - 1) $prevL"
                    }
                    $waveLayers[$waveIndex] += [ordered]@{ t = $tAfter; wave = "wave$waveIndex"; surface_layers = $newL; mem_avail_kb = (Get-RequiredGuestStats).mem_avail_kb }
                    $result.layer_samples += $waveLayers[$waveIndex][0]
                    $nextHost = $tAfter
                    $nextLayer = $tAfter + 120
                    continue
                }
                $package = $action[1]
                if ($action[0] -eq 'focus') {
                    $tasksDone[$mark] = $true
                    $taskId = [int]$taskMap[$package]
                    $evt = Invoke-FocusCheck $taskId $package "t$mark"
                    if ($package -in $fixturePackages) {
                        $kevt = Invoke-KeyCheck $taskId $package "t$mark"
                        $result.key_events += $kevt
                    }
                    $result.focus_events += $evt
                } elseif ($action[0] -eq 'resize') {
                    $tasksDone[$mark] = $true
                    $taskId = [int]$taskMap[$package]
                    $revt = Invoke-ResizeCheck $taskId $package "t$mark"
                    $result.resize_events += $revt
                }
            }
            Start-Sleep -Milliseconds 500
        }

        $finalRows = @(Get-ShellTaskWindows)
        $finalClose = Invoke-CloseAll $finalRows $shellErr 'final'
        $L_end = (Get-RequiredGuestStats).surface_layers
        $endGu = Get-GuiCounts $activeShellPid
        $lastWaveL = $waveBase[$waveIndex].L
        if (-not ($L_end -le ($L_boot + 16) -and $L_end -le ($lastWaveL - 8))) {
            throw "final close-all layer count $L_end did not drop 8 below wave $waveIndex baseline $lastWaveL or stay within L_boot+16 ($($L_boot + 16))"
        }
        if ($endGu.gdi -gt 40 -or $endGu.user -gt 30) {
            throw "final closed shell handles are high (gdi=$($endGu.gdi) user=$($endGu.user))"
        }
        $result.final_close = [ordered]@{
            L_end = $L_end
            close_verify_count = $finalClose.close_verify_count
            close_verify_surface_absent = $finalClose.close_verify_surface_absent
            icons_remaining_zero = $finalClose.icons_remaining_zero
            gdi_after_close = $endGu.gdi
            user_after_close = $endGu.user
        }

        $gdiSlopeMax = 0.0
        $userSlopeMax = 0.0
        $layerSlopeMax = 0.0
        $allHostSamples = @()
        for ($w = 1; $w -le $waveIndex; $w++) {
            $wl = @($waveLayers[$w])
            $wh = @($waveHost[$w])
            $allHostSamples += $wh
            $baseLw = $waveBase[$w].L
            $slope = 0.0
            if ($wl.Count -ge 2) {
                $xs = @($wl | ForEach-Object { [double]$_.t })
                $ys = @($wl | ForEach-Object { [double]$_.surface_layers })
                $slope = Get-SlopePerHour $xs $ys
                $range = Get-MinMax $ys
                if ($slope -gt 0.5) { throw "wave $w surface layer slope is $slope layers/hour, above 0.5" }
                if (($range.max - $range.min) -gt 3) { throw "wave $w surface layers varied by more than 3 ($($range.min)..$($range.max))" }
            } else {
                $range = Get-MinMax @([double]$baseLw)
            }
            if ($slope -gt $layerSlopeMax) { $layerSlopeMax = $slope }
            if ($wh.Count -lt 1) { throw "wave $w recorded no host samples" }
            $gSlope = 0.0
            $uSlope = 0.0
            if ($wh.Count -ge 2) {
                $hx = @($wh | ForEach-Object { [double]$_.t })
                $hG = @($wh | ForEach-Object { [double]$_.gdi })
                $hU = @($wh | ForEach-Object { [double]$_.user })
                $gSlope = Get-SlopePerHour $hx $hG
                $uSlope = Get-SlopePerHour $hx $hU
            }
            $sFirst = $wh[0].shell_private_mb
            $sLast = $wh[$wh.Count - 1].shell_private_mb
            $sLimit = [math]::Max(64.0, $sFirst * 0.10)
            if (($sLast - $sFirst) -gt $sLimit) { throw "wave $w shell private bytes grew by $($sLast - $sFirst) MB, above $sLimit MB" }
            $cFirst = $wh[0].crosvm_ws_mb
            $cLast = $wh[$wh.Count - 1].crosvm_ws_mb
            if ($cLast -gt ($cFirst * 1.10)) { throw "wave $w crosvm working set grew past +10% ($cFirst MB to $cLast MB)" }
            $waveSummaries += [ordered]@{
                wave = $w
                steady_host_samples = $wh.Count
                layer_samples = $wl.Count
                layer_baseline = $baseLw
                layer_min = $range.min
                layer_max = $range.max
                layer_slope_per_hour = [math]::Round($slope, 3)
                gdi_slope_per_hour = [math]::Round($gSlope, 3)
                user_slope_per_hour = [math]::Round($uSlope, 3)
                shell_private_first_mb = $sFirst
                shell_private_last_mb = $sLast
                shell_private_growth_mb = [math]::Round(($sLast - $sFirst), 2)
                crosvm_ws_first_mb = $cFirst
                crosvm_ws_last_mb = $cLast
            }
        }

        $ax = @($allHostSamples | ForEach-Object { [double]$_.t })
        $ag = @($allHostSamples | ForEach-Object { [double]$_.gdi })
        $au = @($allHostSamples | ForEach-Object { [double]$_.user })
        $gdiSlopeMax = Get-SlopePerHour $ax $ag
        $userSlopeMax = Get-SlopePerHour $ax $au
        if ($gdiSlopeMax -gt 2.0) { throw "overall shell GDI handle slope is $gdiSlopeMax per hour, above 2" }
        if ($userSlopeMax -gt 2.0) { throw "overall shell USER handle slope is $userSlopeMax per hour, above 2" }
        $allLayerKb = @($result.layer_samples | ForEach-Object { [double]$_.mem_avail_kb })
        $kbRange = Get-MinMax $allLayerKb
        if ($kbRange.min -lt 131072) { throw "guest memory available fell to $($kbRange.min) KiB" }
        $kbFirst = $allLayerKb[0]
        $kbLast = $allLayerKb[$allLayerKb.Count - 1]
        if ($kbLast -lt ($kbFirst - 262144)) {
            throw "guest memory available fell more than 256 MB ($kbFirst KiB to $kbLast KiB)"
        }

        $result.trends = [ordered]@{
            waves = $waveSummaries
            max_layer_slope_per_hour = [math]::Round($layerSlopeMax, 3)
            max_gdi_slope_per_hour = [math]::Round($gdiSlopeMax, 3)
            max_user_slope_per_hour = [math]::Round($userSlopeMax, 3)
            mem_avail_kb_min = $kbRange.min
            mem_avail_kb_max = $kbRange.max
            mem_avail_kb_first = $kbFirst
            mem_avail_kb_last = $kbLast
        }
        $result.wave1 = [ordered]@{
            L0 = $L0
            G0 = $G0
            U0 = $U0
            host_samples = $waveHost[1].Count
            layer_samples = $waveLayers[1].Count
        }
    }

    $facts = Get-CrashFacts
    $result.crash_summary = [ordered]@{
        am_crash_count = $facts.crash_count
        bad_crash_count = $facts.bad_crash_count
        allowed_crash_lines = $facts.crash_lines
        am_anr_count = $facts.anr_count
        bad_anr_count = $facts.bad_anr_count
        bad_anr_lines = $facts.bad_anrs
        kill_event_count = $facts.kill_count
        our_package_kill_count = $facts.our_kill_count
    }
    if ($facts.bad_crash_count -gt 0) { throw "unexpected am_crash lines: $($facts.bad_crashes -join '; ')" }
    if ($facts.bad_anr_count -gt 0) { throw "ANR lines for tracked packages: $($facts.bad_anrs -join '; ')" }
    if ($facts.our_kill_count -gt 0) { throw "guest killed tracked packages: $($facts.our_kills -join '; ')" }
}
catch {
    $detail = "$_"
    try {
        if ($null -ne $_.InvocationInfo) {
            $detail = "$detail | line=$($_.InvocationInfo.ScriptLineNumber) | $($_.InvocationInfo.Line.Trim())"
        }
        $detail = "$detail | stack=$($_.ScriptStackTrace)"
    } catch { }
    if ($result.error) { $result.error = "$($result.error); $detail" } else { $result.error = $detail }
    $result.errors += $detail
    Write-Host "ERROR: $detail"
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
        Stop-ShellProcess $proc
    }
    Start-Sleep -Seconds 2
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
        $hvcLog = Join-Path $DataDir 'hvc2.log'
        if (Test-Path $hvcLog) {
            $result.hvc2_log_bytes = (Get-Item $hvcLog).Length
            if ($result.error) {
                try { Copy-Item $hvcLog (Join-Path $OutDir 'failed-hvc2.log') -Force } catch { }
            }
        }
        for ($attempt = 0; $attempt -lt 10; $attempt++) {
            if (-not (Test-Path $DataDir)) { break }
            Remove-Item -Recurse -Force $DataDir -ErrorAction SilentlyContinue
            Start-Sleep -Milliseconds 500
        }
        $result.data_dir_exists = Test-Path $DataDir
    } else {
        $result.data_dir_exists = $false
    }
    $supErr = Join-Path $OutDir 'supervisor.err.log'
    if (Test-Path $supErr) {
        $result.supervisor_err_bytes = (Get-Item $supErr).Length
        Remove-Item -Force $supErr -ErrorAction SilentlyContinue
    }
    try {
        $result.pristine_sha_after = (Get-FileHash $DiskSource -Algorithm SHA256).Hash.ToLower()
    } catch { }
    $freePath = if ($dataDirPrepared) { $DataDir } else { $OutDir }
    $freeDrive = New-Object System.IO.DriveInfo([System.IO.Path]::GetPathRoot([System.IO.Path]::GetFullPath($freePath)))
    $result.free_gb_after = [math]::Round($freeDrive.AvailableFreeSpace / 1GB, 2)

    if ($result.layer_samples.Count -gt 0) {
        $csv = "t,wave,surface_layers,mem_avail_kb`n" + (($result.layer_samples | ForEach-Object {
            "$($_.t),$($_.wave),$($_.surface_layers),$($_.mem_avail_kb)"
        }) -join "`n")
        [System.IO.File]::WriteAllText((Join-Path $OutDir 'layer-samples.csv'), $csv, (New-Object System.Text.UTF8Encoding($false)))
    }
    if ($result.host_samples.Count -gt 0) {
        $csv = "t,phase,gdi,user,shell_private_mb,shell_ws_mb,crosvm_private_mb,crosvm_ws_mb,avail_phys_mb,avail_commit_mb,task_windows`n" + (($result.host_samples | ForEach-Object {
            "$($_.t),$($_.phase),$($_.gdi),$($_.user),$($_.shell_private_mb),$($_.shell_ws_mb),$($_.crosvm_private_mb),$($_.crosvm_ws_mb),$($_.avail_phys_mb),$($_.avail_commit_mb),$($_.task_windows)"
        }) -join "`n")
        [System.IO.File]::WriteAllText((Join-Path $OutDir 'host-samples.csv'), $csv, (New-Object System.Text.UTF8Encoding($false)))
    }
    $json = $result | ConvertTo-Json -Depth 12
    [System.IO.File]::WriteAllText((Join-Path $OutDir 'probe-result.json'), $json, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host $json
}
if ($result.error) { exit 1 }
if ($PristineSha -and $result.pristine_sha_after -and $result.pristine_sha_after -ne $PristineSha.ToLower()) { exit 1 }
exit 0
