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

# M3 Task 5 close-window probe.
#
# Starts a three-display session, launches Settings and two fixtures, checks the resize and
# focus baseline, closes a non-focused resized task through serapis app close and then closes
# the focused task window through WM_CLOSE. It asserts closeTask cleanup, task and surface
# removal, package installation, crosvm survival, sibling isolation, focus handoff and a
# relaunch into the freed display slot. Everything is cleaned up in finally.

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
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, EnumProc f, IntPtr l);
    [DllImport("user32.dll")] static extern bool MoveWindow(IntPtr h, int x, int y, int w, int hgt, bool repaint);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);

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

    public static bool SendClick(long handle, int x, int y)
    {
        IntPtr h = new IntPtr(handle);
        return PostMessage(h, 0x0201, new IntPtr(0x0001), PointParam(x, y)) &&
            PostMessage(h, 0x0202, IntPtr.Zero, PointParam(x, y));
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

    public static bool SnapLeft(long handle)
    {
        IntPtr h = new IntPtr(handle);
        bool activated = false;
        for (int i = 0; i < 5; i++)
        {
            SetForegroundWindow(h);
            if (GetForegroundWindow() == h) { activated = true; break; }
            System.Threading.Thread.Sleep(150);
        }
        if (!activated) return false;
        System.Threading.Thread.Sleep(150);
        keybd_event(0x5B, 0, 0, UIntPtr.Zero);
        keybd_event(0x25, 0, 0, UIntPtr.Zero);
        keybd_event(0x25, 0, 2, UIntPtr.Zero);
        keybd_event(0x5B, 0, 2, UIntPtr.Zero);
        return true;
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

    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }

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

    public static double Capture(long handle, string path, out int colors, out int width, out int height, out double edgeNonBlack)
    {
        IntPtr h = new IntPtr(handle);
        RECT cr;
        GetClientRect(h, out cr);
        width = cr.Right - cr.Left;
        height = cr.Bottom - cr.Top;
        colors = 0;
        edgeNonBlack = 0;
        if (width <= 0 || height <= 0) return -1;
        using (var bmp = new Bitmap(width, height, PixelFormat.Format32bppArgb))
        {
            using (var g = Graphics.FromImage(bmp))
            {
                IntPtr hdc = g.GetHdc();
                bool ok = PrintWindow(h, hdc, 3);
                g.ReleaseHdc(hdc);
                if (!ok) return -1;
            }
            var data = bmp.LockBits(new Rectangle(0, 0, width, height), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            int stride = data.Stride;
            byte[] bytes = new byte[stride * height];
            Marshal.Copy(data.Scan0, bytes, 0, bytes.Length);
            bmp.UnlockBits(data);
            int nonBlack = 0;
            int total = 0;
            int edgeTotal = 0;
            int edgeNonBlackCount = 0;
            var set = new HashSet<int>();
            for (int y = 0; y < height; y += 4)
            {
                for (int x = 0; x < width; x += 4)
                {
                    int i = y * stride + x * 4;
                    int b = bytes[i];
                    int gg = bytes[i + 1];
                    int r = bytes[i + 2];
                    total++;
                    bool lit = (b > 8 || gg > 8 || r > 8);
                    if (lit) nonBlack++;
                    if (x < 8 || x >= width - 8 || y < 8 || y >= height - 8)
                    {
                        edgeTotal++;
                        if (lit) edgeNonBlackCount++;
                    }
                    set.Add((r << 16) | (gg << 8) | b);
                }
            }
            colors = set.Count;
            edgeNonBlack = edgeTotal == 0 ? 0 : (double)edgeNonBlackCount / edgeTotal;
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
$sessionStarted = $false
$dataDirPrepared = $false

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$result = [ordered]@{
    gpu_argument = $GpuArgument
    free_gb_before = $null
    disk_copy_sha256 = $null
    boot_ready_ms = $null
    windows = @()
    display_lines = @()
    shell_task_windows = @()
    tasks = $null
    baseline_resizes = @()
    focus_checks = @()
    key_checks = @()
    crosvm_snapshot_before = $null
    unlock_attempts = @()
    launch = $null
    gateA = $null
    gateB = $null
    gateC = $null
    windowbridge_lines = @()
    resize_task_lines = @()
    resize_clear_lines = @()
    close_task_lines = @()
    close_verify_lines = @()
    fixture_config_lines = @()
    systemui_lines = @()
    crash_lines = @()
    error = $null
    leftover_after_stop = $null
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

function Get-TrackedProcessIds {
    return @(Get-TrackedProcessSnapshots | ForEach-Object { $_.ProcessId })
}

function Get-TrackedCrosvmPids {
    $ids = @(Get-TrackedProcessIds)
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

function Get-ChildSize([long]$HostHandle) {
    $child = [M3Window]::FirstCrosvmChild($HostHandle)
    if ($child -eq 0) { return $null }
    $cw = 0
    $ch = 0
    if (-not [M3Window]::ClientSizeOf($child, [ref]$cw, [ref]$ch)) { return $null }
    return [ordered]@{ handle = $child; width = $cw; height = $ch }
}

function Describe-Window($Row, [string]$Tag) {
    $colors = 0
    $w = 0
    $h = 0
    $edge = 0.0
    $png = Join-Path $OutDir ("{0}-{1}-{2}-{3}x{4}.png" -f $Tag, $Row.Pid, $Row.Handle, $Row.ClientWidth, $Row.ClientHeight)
    $fraction = [M3Window]::Capture($Row.Handle, $png, [ref]$colors, [ref]$w, [ref]$h, [ref]$edge)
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
        edge_non_black_fraction = [math]::Round($edge, 4)
        distinct_colors = $colors
        png = $pngOut
    }
}

function Describe-Windows {
    param([object[]]$Rows, [string]$Tag)
    $out = @()
    foreach ($r in $Rows) {
        $out += Describe-Window $r $Tag
    }
    return $out
}

function Get-TaskRow([object[]]$Rows, [int]$TaskId) {
    return ($Rows | Where-Object { $_.Title -eq "Serapis task $TaskId" } | Select-Object -First 1)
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

function Get-LastResizeTask([string]$LogPath, [int]$TaskId) {
    $pattern = "WINDOWBRIDGE: resize_task task=$TaskId display=(\d+) width=(\d+) height=(\d+) dpi=(\d+)"
    $text = Get-LogText $LogPath
    $matches = [regex]::Matches($text, $pattern)
    if ($matches.Count -eq 0) { return $null }
    $m = $matches[$matches.Count - 1]
    return [ordered]@{
        line = $m.Value
        display_id = [int]$m.Groups[1].Value
        width = [int]$m.Groups[2].Value
        height = [int]$m.Groups[3].Value
        dpi = [int]$m.Groups[4].Value
    }
}

function Activate-ForFocus([long]$Handle) {
    for ($attempt = 0; $attempt -lt 5; $attempt++) {
        if ([M3Window]::Foreground() -eq $Handle) { return $true }
        if ([M3Window]::Activate($Handle)) { return $true }
        Start-Sleep -Milliseconds 200
    }
    return ([M3Window]::Foreground() -eq $Handle)
}

function Wait-ResizeTask([string]$LogPath, [int]$TaskId, [int]$Width, [int]$Height, [int]$Dpi, [int]$BeforeOffset, [int]$Seconds = 15) {
    $pattern = "WINDOWBRIDGE: resize_task task=$TaskId display=\d+ width=$Width height=$Height dpi=$Dpi"
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $text = Get-LogText $LogPath
        if ($text) {
            $start = [math]::Min($BeforeOffset, $text.Length)
            if ($text.Substring($start) -match $pattern) { return $true }
        }
        Start-Sleep -Milliseconds 250
    }
    return $false
}

function Wait-ChildMatchesHost([long]$HostHandle, [int]$Seconds = 8) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $rows = @(Get-ShellTaskWindows)
        $row = $rows | Where-Object { $_.Handle -eq $HostHandle } | Select-Object -First 1
        if ($null -ne $row) {
            $child = Get-ChildSize $HostHandle
            if ($null -ne $child -and $child.width -eq $row.ClientWidth -and $child.height -eq $row.ClientHeight) {
                return [ordered]@{ host = $row; child = $child }
            }
        }
        Start-Sleep -Milliseconds 200
    }
    return $null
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

function Wait-ChildHidden([long]$ChildHandle, [int]$Seconds = 10) {
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        if (-not [M3Window]::IsShown($ChildHandle)) { return $true }
        Start-Sleep -Milliseconds 200
    }
    return $false
}

function Get-CrosvmSnapshots {
    return @(Get-TrackedProcessSnapshots | Where-Object { $_.Name -like 'crosvm*' })
}

function Get-AppList([string]$SerapisExe, [string]$DataDirPath) {
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = (& $SerapisExe --data-dir $DataDirPath app list --json 2>&1 | Out-String).Trim()
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevEap
    }
    if ($code -ne 0) { return $null }
    try {
        $value = $out | ConvertFrom-Json
        if ($value -is [string]) { $value = $value | ConvertFrom-Json }
        return @($value.packages)
    } catch {
        return $null
    }
}

function Get-CurrentFocus([string]$SerapisExe, [string]$DataDirPath) {
    $prevEap = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = (& $SerapisExe --data-dir $DataDirPath app focus --json 2>&1 | Out-String).Trim()
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevEap
    }
    if ($code -ne 0) { return $null }
    try {
        return ($out | ConvertFrom-Json)
    } catch {
        return $null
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
    $supervisorOut = Join-Path $OutDir 'supervisor.out.log'
    $supervisorErr = Join-Path $OutDir 'supervisor.err.log'
    $supervisorProcess = Start-Process -FilePath $supervisor -ArgumentList $supArgLine -PassThru `
        -WindowStyle Hidden -RedirectStandardOutput $supervisorOut -RedirectStandardError $supervisorErr
    $sessionStarted = $true
    $started = Get-Date

    $ready = $false
    $deadline = $started.AddSeconds($BootTimeoutSec)
    $status = ''
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Seconds 2
        if (-not (Get-Process -Id $supervisorProcess.Id -ErrorAction SilentlyContinue)) {
            $tail = ''
            try { $tail = (Get-Content $supervisorErr -Tail 5 -ErrorAction SilentlyContinue | Out-String).Trim() } catch { }
            $exitCode = 'unknown'
            try { if ($null -ne $supervisorProcess.ExitCode) { $exitCode = $supervisorProcess.ExitCode } } catch { }
            throw "supervisor exited with code $exitCode before ready: $tail"
        }
        try {
            $prevEap = $ErrorActionPreference
            $ErrorActionPreference = 'Continue'
            try {
                $out = (& $serapis --data-dir $DataDir status --json 2>&1 | Out-String).Trim()
            } finally {
                $ErrorActionPreference = $prevEap
            }
            $status = $out
        } catch {
            $status = "$_"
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
    $result.windows = @(Describe-Windows -Rows $windows -Tag 'before')

    $paintDeadline = (Get-Date).AddSeconds(90)
    $allPainted = $false
    while ((Get-Date) -lt $paintDeadline) {
        $allPainted = $true
        foreach ($row in $windows) {
            $colors = 0
            $captureWidth = 0
            $captureHeight = 0
            $edge = 0.0
            $fraction = [M3Window]::Capture($row.Handle, '', [ref]$colors, [ref]$captureWidth, [ref]$captureHeight, [ref]$edge)
            if ($fraction -lt 0.05) {
                $allPainted = $false
                break
            }
        }
        if ($allPainted) { break }
        Start-Sleep -Seconds 1
        $windows = @(Get-GuestWindows)
        if ($windows.Count -lt $MinWindows) {
            throw "found $($windows.Count) visible CROSVM windows while waiting for paint, expected at least $MinWindows"
        }
    }
    if (-not $allPainted) { throw "not every display scanout painted before launching apps" }

    $hvc2 = Join-Path $DataDir 'hvc2.log'
    if ($UnlockAttempts -gt 0 -and $windows.Count -gt 0) {
        $unlockLog = @()
        $unlockTarget = $windows | Select-Object -First 1
        if ($windows.Count -gt 1) {
            $secondWindow = $windows | Select-Object -Skip 1 -First 1
            if (($unlockTarget.ClientWidth * $unlockTarget.ClientHeight) -le ($secondWindow.ClientWidth * $secondWindow.ClientHeight)) {
                throw "cannot choose the unlock window: the largest client area is not unique"
            }
        }
        $lockLogPath = Join-Path $DataDir 'hvc2.log'
        $lockDeadline = (Get-Date).AddSeconds(45)
        $lockSettled = $false
        while ((Get-Date) -lt $lockDeadline) {
            $lockText = Get-LogText $lockLogPath
            if ($lockText -match 'FINISHED transition:.*to=LOCKSCREEN') {
                $lockSettled = $true
                break
            }
            Start-Sleep -Milliseconds 500
        }
        if (-not $lockSettled) { throw "boot keyguard did not finish its LOCKSCREEN transition" }
        Start-Sleep -Seconds 2
        $swipeX = [int]($unlockTarget.ClientWidth / 2)
        $swipeFromY = [int]($unlockTarget.ClientHeight * 0.9)
        $swipeToY = [int]($unlockTarget.ClientHeight * 0.15)
        if ($swipeX -le 0 -or $swipeFromY -le $swipeToY) {
            throw "unlock window $($unlockTarget.Handle) has no usable client size"
        }
        $anySent = $false
        for ($attempt = 0; $attempt -lt $UnlockAttempts; $attempt++) {
            [void][M3Window]::Activate($unlockTarget.Handle)
            Start-Sleep -Milliseconds 250
            $sent = [M3Window]::SendSwipe($unlockTarget.Handle, $swipeX, $swipeFromY, $swipeX, $swipeToY)
            $anySent = $anySent -or $sent
            $unlockLog += [ordered]@{
                attempt = $attempt + 1
                handle = $unlockTarget.Handle
                from = @($swipeX, $swipeFromY)
                to = @($swipeX, $swipeToY)
                sent = $sent
            }
            Start-Sleep -Milliseconds 1500
            $lockLogPath = Join-Path $DataDir 'hvc2.log'
            $lockText = Get-LogText $lockLogPath
            if ($lockText -match 'FINISHED transition:.*from=LOCKSCREEN, to=GONE') { break }
        }
        $result.unlock_attempts = $unlockLog
        if (-not $anySent) { throw "unlock swipe was not posted to any CROSVM window" }
        $unlockDeadline = (Get-Date).AddSeconds(30)
        $unlocked = $false
        while ((Get-Date) -lt $unlockDeadline) {
            $lockText = Get-LogText $lockLogPath
            if ($lockText -match 'FINISHED transition:.*from=LOCKSCREEN, to=GONE') {
                $unlocked = $true
                break
            }
            Start-Sleep -Milliseconds 500
        }
        if (-not $unlocked) {
            throw "keyguard did not finish the LOCKSCREEN to GONE transition after the unlock swipe"
        }
    }

    foreach ($apk in @($InstallApkTwo, $InstallApkThree)) {
        if (-not $apk) { continue }
        $installOut = (& $serapis --data-dir $DataDir app install $apk --reinstall --json 2>&1 | Out-String).Trim()
        if ($LASTEXITCODE -ne 0) { throw "fixture install failed: $installOut" }
    }
    $shellArgs = @('--data-dir', $DataDir)
    foreach ($package in $Packages) {
        $shellArgs += @('--launch', $package)
    }
    $shellArgLine = ($shellArgs | ForEach-Object {
        if ($_ -match '[\s"]') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ }
    }) -join ' '
    $shellProcess = Start-Process -FilePath $shell -ArgumentList $shellArgLine -PassThru `
        -RedirectStandardOutput (Join-Path $OutDir 'shell.out.log') `
        -RedirectStandardError $shellErr
    $result.launch = @($Packages)

    $deadline = (Get-Date).AddSeconds(45)
    $allDrawn = $false
    while ((Get-Date) -lt $deadline) {
        if (-not (Get-Process -Id $shellProcess.Id -ErrorAction SilentlyContinue)) {
            throw "shell exited before all task windows were drawn"
        }
        $text = Get-LogText $hvc2
        if ($text) {
            $allDrawn = $true
            foreach ($package in $Packages) {
                if ($text -notmatch [regex]::Escape("Displayed $package/")) {
                    $allDrawn = $false
                    break
                }
            }
        }
        if ($allDrawn) { break }
        Start-Sleep -Milliseconds 500
    }
    if (-not $allDrawn) { throw "not every package reached Displayed before the deadline" }
    Start-Sleep -Seconds 2

    $shellWindows = @(Get-ShellTaskWindows)
    $result.shell_task_windows = @(Describe-Windows -Rows $shellWindows -Tag 'task')
    if ($shellWindows.Count -ne $Packages.Count) {
        throw "found $($shellWindows.Count) shell task windows, expected $($Packages.Count)"
    }
    $taskByPackage = @{}
    foreach ($line in @(Get-Content $shellErr -ErrorAction SilentlyContinue)) {
        if ($line -match 'registered (\S+) as task (\d+)') {
            $taskByPackage[$Matches[1]] = [int]$Matches[2]
        }
    }
    $pkgTwo = 'dev.serapis.fixture.two'
    $pkgThree = 'dev.serapis.fixture.three'
    $pkgSettings = 'com.android.settings'
    foreach ($pkg in @($pkgSettings, $pkgTwo, $pkgThree)) {
        if (-not $taskByPackage.ContainsKey($pkg)) { throw "no registered task for $pkg" }
    }
    $taskZero = [int]$taskByPackage[$pkgSettings]
    $taskTwo = [int]$taskByPackage[$pkgTwo]
    $taskThree = [int]$taskByPackage[$pkgThree]
    $displayTwo = 2
    $displayThree = 3
    $result.tasks = [ordered]@{
        settings = $taskZero
        fixture_two = $taskTwo
        fixture_three = $taskThree
    }

    $displayLines = @(Get-Lines $hvc2 'WINDOWBRIDGE: display id=')
    $result.display_lines = $displayLines
    $displayIds = @()
    foreach ($line in $displayLines) {
        if ($line -match 'WINDOWBRIDGE: display id=(\d+)') { $displayIds += [int]$Matches[1] }
    }
    $displayIds = @($displayIds | Sort-Object -Unique)
    if (($displayIds -join ',') -ne '0,2,3') {
        throw "guest displays are [$($displayIds -join ', ')], expected [0, 2, 3]"
    }

    $baseline = @()
    foreach ($spec in @(
        @{ pkg = $pkgTwo; task = $taskTwo; display = $displayTwo },
        @{ pkg = $pkgThree; task = $taskThree; display = $displayThree }
    )) {
        $pattern = "WINDOWBRIDGE: resize_task task=$($spec.task) display=$($spec.display) width=\d+ height=\d+ dpi=\d+"
        if (-not (Wait-Pattern $hvc2 $pattern 20)) {
            throw "baseline resize_task for task $($spec.task) display $($spec.display) was not logged"
        }
        $entry = Get-LastResizeTask $hvc2 $spec.task
        $baseline += [ordered]@{
            package = $spec.pkg
            task_id = $spec.task
            display_id = $entry.display_id
            width = $entry.width
            height = $entry.height
            dpi = $entry.dpi
            line = $entry.line
        }
    }
    $result.baseline_resizes = $baseline

    foreach ($spec in @(
        @{ pkg = $pkgSettings; task = $taskZero },
        @{ pkg = $pkgTwo; task = $taskTwo },
        @{ pkg = $pkgThree; task = $taskThree }
    )) {
        $row = Get-TaskRow $shellWindows $spec.task
        if ($null -eq $row) { throw "missing host window for task $($spec.task)" }
        $focusPattern = "WINDOWBRIDGE: focused task=$($spec.task) "
        $before = Count-Pattern $hvc2 $focusPattern
        if (-not (Activate-ForFocus $row.Handle)) {
            throw "cannot activate task $($spec.task) host window"
        }
        $ok = Wait-NewPattern $hvc2 $focusPattern $before 15
        $result.focus_checks += [ordered]@{ package = $spec.pkg; task_id = $spec.task; focused = $ok }
        if (-not $ok) { throw "task $($spec.task) did not become guest-focused" }
    }

    foreach ($spec in @(
        @{ pkg = $pkgTwo; task = $taskTwo; key = 65; scan = 30; code = 29 },
        @{ pkg = $pkgThree; task = $taskThree; key = 66; scan = 48; code = 30 }
    )) {
        $row = Get-TaskRow $shellWindows $spec.task
        $focusPattern = "WINDOWBRIDGE: focused task=$($spec.task) "
        $before = Count-Pattern $hvc2 $focusPattern
        if (-not (Activate-ForFocus $row.Handle)) {
            throw "cannot activate task $($spec.task) for keyboard baseline"
        }
        if (-not (Wait-NewPattern $hvc2 $focusPattern $before 12)) {
            throw "focus did not settle for task $($spec.task)"
        }
        Start-Sleep -Milliseconds 500
        $child = [M3Window]::FirstCrosvmChild($row.Handle)
        if ($child -eq 0) { throw "no crosvm child for task $($spec.task)" }
        [void][M3Window]::SendKey($child, $spec.key, $spec.scan)
        $pattern = "INPUT_FIXTURE: pkg=" + [regex]::Escape($spec.pkg) + " key=" + $spec.code + " count=1"
        $ok = Wait-Pattern $hvc2 $pattern 10
        $result.key_checks += [ordered]@{ package = $spec.pkg; task_id = $spec.task; key_code = $spec.code; delivered = $ok }
        if (-not $ok) { throw "baseline key was not delivered to $($spec.pkg)" }
    }
    $keyLog = Get-LogText $hvc2
    if (($keyLog -match "pkg=$([regex]::Escape($pkgTwo)) key=30") -or
        ($keyLog -match "pkg=$([regex]::Escape($pkgThree)) key=29")) {
        throw "baseline stray keyboard event reached the non-focused fixture"
    }

    $crosvmBefore = @(Get-CrosvmSnapshots)
    if ($crosvmBefore.Count -lt 1) {
        throw "no tracked crosvm process was found"
    }
    $result.crosvm_snapshot_before = [ordered]@{
        count = $crosvmBefore.Count
        pids = @($crosvmBefore | ForEach-Object { $_.ProcessId })
    }

    # Gate A: host window close on a non-focused resized task.
    $rowZero = Get-TaskRow $shellWindows $taskZero
    $rowTwo = Get-TaskRow $shellWindows $taskTwo
    $rowThree = Get-TaskRow $shellWindows $taskThree
    if ($null -eq $rowZero -or $null -eq $rowTwo -or $null -eq $rowThree) {
        throw "one of the three baseline task windows is missing"
    }
    $focusBefore = Count-Pattern $hvc2 "WINDOWBRIDGE: focused task=$taskTwo "
    if (-not (Activate-ForFocus $rowTwo.Handle)) { throw "cannot focus task $taskTwo before Gate A (foreground=$([M3Window]::Foreground()))" }
    if (-not (Wait-NewPattern $hvc2 "WINDOWBRIDGE: focused task=$taskTwo " $focusBefore 12)) {
        throw "task $taskTwo did not become focused before Gate A"
    }

    $resizeThreeBeforeOffset = Get-LogLength $hvc2
    $resizeThreeBeforeConfig = Count-Pattern $hvc2 "INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.three"
    $gateResizeOut = (& $serapis --data-dir $DataDir app resize $taskThree --width 600 --height 1100 --dpi 300 --json 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw "Gate A app resize failed: $gateResizeOut" }
    $gateResize = $gateResizeOut | ConvertFrom-Json
    if ($gateResize.task_id -ne $taskThree -or $gateResize.display_id -ne $displayThree -or
        $gateResize.width -ne 600 -or $gateResize.height -ne 1100 -or $gateResize.dpi -ne 300) {
        throw "Gate A app resize returned an unexpected state: $gateResizeOut"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: resize_task task=$taskThree display=$displayThree width=600 height=1100 dpi=300" $resizeThreeBeforeOffset 15)) {
        throw "Gate A resize_task line was not logged"
    }
    if (-not (Wait-NewPattern $hvc2 "INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.three" $resizeThreeBeforeConfig 12)) {
        throw "Gate A fixture.three did not log onConfigurationChanged after resize"
    }

    $childThree = [M3Window]::FirstCrosvmChild($rowThree.Handle)
    if ($childThree -eq 0) { throw "Gate A task $taskThree has no crosvm child" }
    $siblingTwoBefore = Describe-Window $rowTwo 'gateA-before-taskTwo'
    $siblingZeroBefore = Describe-Window $rowZero 'gateA-before-settings'
    $listBefore = Get-AppList $serapis $DataDir
    if ($null -eq $listBefore -or ($listBefore -notcontains $pkgThree)) {
        throw "Gate A package list does not contain $pkgThree before close"
    }

    $gateACloseOffset = Get-LogLength $hvc2
    $gateAShellOffset = Get-LogLength $shellErr
    if (-not [M3Window]::PostClose($rowThree.Handle)) {
        throw "Gate A could not post WM_CLOSE to the non-focused host window"
    }
    if (-not (Wait-RegexAfter $shellErr "shell close worker started for task $taskThree" $gateAShellOffset 15)) {
        throw "host close path did not start the close worker for task $taskThree"
    }
    if (-not (Wait-RegexAfter $shellErr "closed task $taskThree" $gateAShellOffset 20)) {
        throw "shell did not log closing task $taskThree"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: close_task task=$taskThree display=$displayThree package=dev\.serapis\.fixture\.three cleared=true stopped=true installed=true" $gateACloseOffset 20)) {
        throw "Gate A close_task log line was not recorded"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: resize_clear display=$displayThree size_cleared=true density_cleared=true cleared=true" $gateACloseOffset 15)) {
        throw "Gate A resize_clear line for display $displayThree was not recorded"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: close_verify task=$taskThree package=dev\.serapis\.fixture\.three task_present=false surface_present=false queries_ok=true" $gateACloseOffset 20)) {
        throw "Gate A close_verify did not report the task and surface gone"
    }
    if (-not (Wait-TaskWindowGone $taskThree 15)) {
        throw "Gate A host window for task $taskThree did not disappear"
    }
    if (-not (Wait-ChildHidden $childThree 10)) {
        throw "Gate A crosvm child $childThree is still visible after close"
    }
    $childThreeAlive = [M3Window]::IsAlive($childThree)
    if (-not $childThreeAlive) { throw "Gate A crosvm child $childThree was destroyed" }
    $crosvmAfterA = @(Get-CrosvmSnapshots)
    $crosvmAliveA = $true
    foreach ($snap in $crosvmBefore) {
        if (-not (Test-SnapshotAlive $snap)) { $crosvmAliveA = $false }
    }
    if (-not $crosvmAliveA -or $crosvmAfterA.Count -ne $crosvmBefore.Count) {
        throw "Gate A crosvm process did not stay alive"
    }
    $rowsAfterA = @(Get-ShellTaskWindows)
    $rowTwoAfterA = Get-TaskRow $rowsAfterA $taskTwo
    $rowZeroAfterA = Get-TaskRow $rowsAfterA $taskZero
    if ($null -eq $rowTwoAfterA -or $null -eq $rowZeroAfterA) {
        throw "Gate A sibling host window disappeared"
    }
    if ($rowTwoAfterA.Handle -ne $rowTwo.Handle -or $rowZeroAfterA.Handle -ne $rowZero.Handle -or
        $rowTwoAfterA.ClientWidth -ne $rowTwo.ClientWidth -or $rowTwoAfterA.ClientHeight -ne $rowTwo.ClientHeight -or
        $rowZeroAfterA.ClientWidth -ne $rowZero.ClientWidth -or $rowZeroAfterA.ClientHeight -ne $rowZero.ClientHeight) {
        throw "Gate A sibling window geometry or handle changed"
    }
    $siblingTwoAfter = Describe-Window $rowTwoAfterA 'gateA-after-taskTwo'
    $siblingZeroAfter = Describe-Window $rowZeroAfterA 'gateA-after-settings'
    if ($siblingTwoAfter.non_black_fraction -lt 0.05 -or $siblingZeroAfter.non_black_fraction -lt 0.05) {
        throw "Gate A sibling window capture went black"
    }
    $listAfterA = Get-AppList $serapis $DataDir
    if ($null -eq $listAfterA -or ($listAfterA -notcontains $pkgThree)) {
        throw "Gate A package $pkgThree disappeared from app list"
    }
    $result.gateA = [ordered]@{
        passed = $true
        close_path = 'wm_close'
        resized = $gateResize
        host_handle = $rowThree.Handle
        child_handle = $childThree
        child_alive = $childThreeAlive
        child_hidden = $true
        crosvm_snapshots_after = @($crosvmAfterA | ForEach-Object { $_.ProcessId })
        siblings = [ordered]@{
            task_two_before = $siblingTwoBefore
            task_two_after = $siblingTwoAfter
            settings_before = $siblingZeroBefore
            settings_after = $siblingZeroAfter
        }
        package_installed_after = $true
    }

    # Gate B: host window close on the focused task, then focus handoff.
    $rowsB = @(Get-ShellTaskWindows)
    $rowTwo = Get-TaskRow $rowsB $taskTwo
    $rowZero = Get-TaskRow $rowsB $taskZero
    if ($null -eq $rowTwo -or $null -eq $rowZero) { throw "Gate B is missing a task window" }
    $resizeTwoBeforeOffset = Get-LogLength $hvc2
    $resizeTwoBeforeConfig = Count-Pattern $hvc2 "INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.two"
    $gateBResizeOut = (& $serapis --data-dir $DataDir app resize $taskTwo --width 600 --height 1100 --dpi 300 --json 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw "Gate B app resize failed: $gateBResizeOut" }
    $gateBResize = $gateBResizeOut | ConvertFrom-Json
    if ($gateBResize.task_id -ne $taskTwo -or $gateBResize.display_id -ne $displayTwo -or
        $gateBResize.width -ne 600 -or $gateBResize.height -ne 1100 -or $gateBResize.dpi -ne 300) {
        throw "Gate B app resize returned an unexpected state: $gateBResizeOut"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: resize_task task=$taskTwo display=$displayTwo width=600 height=1100 dpi=300" $resizeTwoBeforeOffset 15)) {
        throw "Gate B resize_task line was not logged"
    }
    if (-not (Wait-NewPattern $hvc2 "INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.two" $resizeTwoBeforeConfig 12)) {
        throw "Gate B fixture.two did not log onConfigurationChanged after resize"
    }

    if (-not (Activate-ForFocus $rowTwo.Handle)) { throw "cannot focus task $taskTwo before Gate B (foreground=$([M3Window]::Foreground()))" }
    $focusDeadline = (Get-Date).AddSeconds(15)
    $focusBeforeB = $null
    while ((Get-Date) -lt $focusDeadline) {
        $focusBeforeB = Get-CurrentFocus $serapis $DataDir
        if ($null -ne $focusBeforeB -and [int]$focusBeforeB.task_id -eq $taskTwo) { break }
        Start-Sleep -Milliseconds 300
    }
    if ($null -eq $focusBeforeB -or [int]$focusBeforeB.task_id -ne $taskTwo) {
        throw "task $taskTwo did not become focused before Gate B (foreground=$([M3Window]::Foreground()), focus=$($focusBeforeB | ConvertTo-Json -Compress))"
    }
    $childTwo = [M3Window]::FirstCrosvmChild($rowTwo.Handle)
    if ($childTwo -eq 0) { throw "Gate B task $taskTwo has no crosvm child" }
    $settingsBeforeB = Describe-Window $rowZero 'gateB-before-settings'
    $fixtureTwoKeysBefore = Count-Pattern $hvc2 "INPUT_FIXTURE: pkg=dev\.serapis\.fixture\.two key="
    $fixtureThreeKeysBefore = Count-Pattern $hvc2 "INPUT_FIXTURE: pkg=dev\.serapis\.fixture\.three key="
    $gateBCloseOffset = Get-LogLength $hvc2
    $gateBShellOffset = Get-LogLength $shellErr
    if (-not [M3Window]::PostClose($rowTwo.Handle)) {
        throw "Gate B could not post WM_CLOSE to the focused host window"
    }
    if (-not (Wait-RegexAfter $shellErr "shell close worker started for task $taskTwo" $gateBShellOffset 15)) {
        throw "host close path did not start the close worker for task $taskTwo"
    }
    if (-not (Wait-RegexAfter $shellErr "closed task $taskTwo" $gateBShellOffset 20)) {
        throw "shell did not log closing task $taskTwo"
    }
    if (-not (Wait-TaskWindowGone $taskTwo 20)) {
        throw "Gate B host window for task $taskTwo did not disappear"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: close_task task=$taskTwo display=$displayTwo package=dev\.serapis\.fixture\.two cleared=true stopped=true installed=true" $gateBCloseOffset 20)) {
        throw "Gate B close_task log line was not recorded"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: resize_clear display=$displayTwo size_cleared=true density_cleared=true cleared=true" $gateBCloseOffset 15)) {
        throw "Gate B resize_clear line for display $displayTwo was not recorded"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: close_verify task=$taskTwo package=dev\.serapis\.fixture\.two task_present=false surface_present=false queries_ok=true" $gateBCloseOffset 20)) {
        throw "Gate B close_verify did not report the task and surface gone"
    }
    if (-not (Wait-ChildHidden $childTwo 10)) {
        throw "Gate B crosvm child $childTwo is still visible after close"
    }
    $childTwoAlive = [M3Window]::IsAlive($childTwo)
    if (-not $childTwoAlive) { throw "Gate B crosvm child $childTwo was destroyed" }
    $crosvmAfterB = @(Get-CrosvmSnapshots)
    $crosvmAliveB = $true
    foreach ($snap in $crosvmBefore) {
        if (-not (Test-SnapshotAlive $snap)) { $crosvmAliveB = $false }
    }
    if (-not $crosvmAliveB -or $crosvmAfterB.Count -ne $crosvmBefore.Count) {
        throw "Gate B crosvm process did not stay alive"
    }
    $rowsAfterB = @(Get-ShellTaskWindows)
    $rowZeroAfterB = Get-TaskRow $rowsAfterB $taskZero
    if ($null -eq $rowZeroAfterB) { throw "Gate B surviving settings window disappeared" }
    if ($rowZeroAfterB.Handle -ne $rowZero.Handle -or
        $rowZeroAfterB.ClientWidth -ne $rowZero.ClientWidth -or $rowZeroAfterB.ClientHeight -ne $rowZero.ClientHeight) {
        throw "Gate B surviving settings window changed geometry or handle"
    }
    $settingsAfterB = Describe-Window $rowZeroAfterB 'gateB-after-settings'
    if ($settingsAfterB.non_black_fraction -lt 0.05) { throw "Gate B surviving settings capture went black" }

    $focusDeadline = (Get-Date).AddSeconds(20)
    $focusAfter = $null
    while ((Get-Date) -lt $focusDeadline) {
        $focusAfter = Get-CurrentFocus $serapis $DataDir
        if ($null -ne $focusAfter -and [int]$focusAfter.task_id -eq $taskZero) { break }
        Start-Sleep -Milliseconds 300
    }
    if ($null -eq $focusAfter -or [int]$focusAfter.task_id -ne $taskZero) {
        throw "Gate B focus did not hand off to task ${taskZero}: $($focusAfter | ConvertTo-Json -Compress)"
    }
    $foregroundDeadline = (Get-Date).AddSeconds(10)
    $foregroundMatch = $false
    while ((Get-Date) -lt $foregroundDeadline) {
        if ([M3Window]::Foreground() -eq $rowZero.Handle) { $foregroundMatch = $true; break }
        Start-Sleep -Milliseconds 200
    }
    $settingsChild = [M3Window]::FirstCrosvmChild($rowZero.Handle)
    if ($settingsChild -eq 0) { throw "Gate B surviving settings task has no crosvm child" }
    [void][M3Window]::SendKey($settingsChild, 67, 46)
    Start-Sleep -Milliseconds 700
    $fixtureTwoKeysAfter = Count-Pattern $hvc2 "INPUT_FIXTURE: pkg=dev\.serapis\.fixture\.two key="
    $fixtureThreeKeysAfter = Count-Pattern $hvc2 "INPUT_FIXTURE: pkg=dev\.serapis\.fixture\.three key="
    if ($fixtureTwoKeysAfter -ne $fixtureTwoKeysBefore -or $fixtureThreeKeysAfter -ne $fixtureThreeKeysBefore) {
        throw "Gate B stray keyboard event reached a closed fixture"
    }
    $listAfterB = Get-AppList $serapis $DataDir
    if ($null -eq $listAfterB -or ($listAfterB -notcontains $pkgTwo)) {
        throw "Gate B package $pkgTwo disappeared from app list"
    }
    $result.gateB = [ordered]@{
        passed = $true
        resized = $gateBResize
        host_handle = $rowTwo.Handle
        child_handle = $childTwo
        child_alive = $childTwoAlive
        child_hidden = $true
        crosvm_snapshots_after = @($crosvmAfterB | ForEach-Object { $_.ProcessId })
        surviving = [ordered]@{
            before = $settingsBeforeB
            after = $settingsAfterB
        }
        focus_after = $focusAfter
        foreground_matches_settings = $foregroundMatch
        stray_keys = $false
        package_installed_after = $true
    }

    # Gate C: relaunch the closed app on its freed display slot, then close the new task.
    $relaunchPattern = "WINDOWBRIDGE: launched display=$displayThree package=dev\.serapis\.fixture\.three task=(\d+)"
    $relaunchCountBefore = Count-Pattern $hvc2 $relaunchPattern
    $displayedCountBefore = Count-Pattern $hvc2 "Displayed dev\.serapis\.fixture\.three/"
    $relaunchOut = (& $serapis --data-dir $DataDir app launch $pkgThree --display $displayThree --json 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw "Gate C relaunch failed: $relaunchOut" }
    if (-not (Wait-NewPattern $hvc2 $relaunchPattern $relaunchCountBefore 25)) {
        throw "Gate C relaunch did not log a new task id on display $displayThree"
    }
    $relaunchMatches = [regex]::Matches((Get-LogText $hvc2), $relaunchPattern)
    if ($relaunchMatches.Count -le $relaunchCountBefore) {
        throw "Gate C relaunch match was not readable"
    }
    $newTaskId = [int]$relaunchMatches[$relaunchCountBefore].Groups[1].Value
    if ($newTaskId -le 0) { throw "Gate C relaunch did not log a positive task id" }
    if ($newTaskId -eq $taskThree) { throw "Gate C relaunch reused the closed task id $taskThree" }
    if (-not (Wait-NewPattern $hvc2 "Displayed dev\.serapis\.fixture\.three/" $displayedCountBefore 20)) {
        throw "Gate C relaunch did not reach Displayed"
    }
    $listAfterC = Get-AppList $serapis $DataDir
    if ($null -eq $listAfterC -or ($listAfterC -notcontains $pkgThree)) {
        throw "Gate C package $pkgThree is not installed after relaunch"
    }
    $gateCCloseOffset = Get-LogLength $hvc2
    $gateCCloseOut = (& $serapis --data-dir $DataDir app close $newTaskId --json 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw "Gate C close of relaunched task failed: $gateCCloseOut" }
    $gateCClose = $gateCCloseOut | ConvertFrom-Json
    if ($gateCClose.task_id -ne $newTaskId -or $gateCClose.display_id -ne $displayThree -or
        $gateCClose.cleared -ne $true -or $gateCClose.stopped -ne $true) {
        throw "Gate C close returned an unexpected state: $gateCCloseOut"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: close_task task=$newTaskId display=$displayThree package=dev\.serapis\.fixture\.three cleared=true stopped=true installed=true" $gateCCloseOffset 20)) {
        throw "Gate C close_task log line was not recorded"
    }
    if (-not (Wait-RegexAfter $hvc2 "WINDOWBRIDGE: close_verify task=$newTaskId package=dev\.serapis\.fixture\.three task_present=false surface_present=false queries_ok=true" $gateCCloseOffset 20)) {
        throw "Gate C close_verify did not report the task and surface gone"
    }
    $result.gateC = [ordered]@{
        passed = $true
        relaunch = [ordered]@{
            package = $pkgThree
            display_id = $displayThree
            task_id = $newTaskId
            status = 'launched'
        }
        close_cli = $gateCClose
        package_installed_after = $true
    }

    $guestLines = @(Get-Content $hvc2 -ErrorAction SilentlyContinue)
    $result.windowbridge_lines = @($guestLines | Where-Object {
        $_ -match 'WINDOWBRIDGE: (launched|resize_task|resize_clear|close_task|close_verify|focused)'
    } | ForEach-Object { $_.Trim() })
    $result.resize_task_lines = @(Get-Lines $hvc2 'WINDOWBRIDGE: resize_task ')
    $result.resize_clear_lines = @(Get-Lines $hvc2 'WINDOWBRIDGE: resize_clear ')
    $result.close_task_lines = @(Get-Lines $hvc2 'WINDOWBRIDGE: close_task ')
    $result.close_verify_lines = @(Get-Lines $hvc2 'WINDOWBRIDGE: close_verify ')
    $result.fixture_config_lines = @(Get-Lines $hvc2 'INPUT_FIXTURE: config ')
    $result.systemui_lines = @(Get-Lines $hvc2 'com\.android\.systemui')
    $result.crash_lines = @(Get-Lines $hvc2 'am_crash')
    $systemuiCrashes = @($result.crash_lines | Where-Object { $_ -match 'com\.android\.systemui' })
    if ($systemuiCrashes.Count -gt 0) { throw "com.android.systemui crashed" }
    $badCrashes = @($result.crash_lines | Where-Object { $_ -notmatch 'com\.android\.bluetooth' })
    if ($badCrashes.Count -gt 0) { throw "unexpected crash lines: $($badCrashes -join '; ')" }
    $shellCloseFailures = @(Get-Lines $shellErr 'close failed for task|closeTask failed for task|the close worker for task|did not match the registered task|window cleanup warnings')
    if ($shellCloseFailures.Count -gt 0) { throw "shell reported close failures: $($shellCloseFailures -join '; ')" }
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
    if ($null -ne $shellProcess -and (Get-Process -Id $shellProcess.Id -ErrorAction SilentlyContinue)) {
        Stop-Process -Id $shellProcess.Id -Force -ErrorAction SilentlyContinue
    }
    Start-Sleep -Seconds 2
    if ($dataDirPrepared) {
        try {
            $hvc2Src = Join-Path $DataDir 'hvc2.log'
            if (Test-Path $hvc2Src) { Copy-Item $hvc2Src (Join-Path $OutDir 'hvc2.log') -Force }
        } catch { }
    }
    $result.leftover_after_stop = @($trackedSnapshots | Where-Object { Test-SnapshotAlive $_ }).Count
    if ($null -ne $shellProcess -and (Get-Process -Id $shellProcess.Id -ErrorAction SilentlyContinue)) {
        $result.leftover_after_stop += 1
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
    $freePath = if ($dataDirPrepared) { $DataDir } else { $OutDir }
    $freeDrive = New-Object System.IO.DriveInfo([System.IO.Path]::GetPathRoot([System.IO.Path]::GetFullPath($freePath)))
    $result.free_gb_after = [math]::Round($freeDrive.AvailableFreeSpace / 1GB, 2)
    $json = $result | ConvertTo-Json -Depth 12
    [System.IO.File]::WriteAllText((Join-Path $OutDir 'probe-result.json'), $json, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host $json
}
if ($result.error) { exit 1 }
exit 0
