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

# M3 Task 4 resize and per-window DPI probe.
#
# Starts a three-display session, launches Settings and two fixtures, checks the resize API
# path (Gate 1), then snaps/resizes the second fixture window through real Win32 snap with a
# deterministic MoveWindow client-resize fallback (Gate 2). It verifies child geometry, guest
# resize_task logs, configuration changes, non-black captures, per-window isolation, restore
# and a second snap cycle, then repeats the Task 3 focus/keyboard/touch invariants. Everything
# is cleaned up in finally.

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
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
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

    static IntPtr PointParam(int x, int y)
    {
        return new IntPtr((y << 16) | (x & 0xFFFF));
    }

    public static bool Activate(long handle)
    {
        return SetForegroundWindow(new IntPtr(handle));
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
    gate1 = $null
    baseline_resizes = @()
    snap_cycles = @()
    restore = $null
    isolation = $null
    focus_checks = @()
    key_checks = @()
    touch_checks = @()
    touch_association = $null
    unlock_attempts = @()
    launch = $null
    windowbridge_lines = @()
    resize_task_lines = @()
    fixture_config_lines = @()
    on_configuration_changed_lines = @()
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
        if ([M3Window]::Activate($Handle)) { return $true }
        Start-Sleep -Milliseconds 200
    }
    return $false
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

function Invoke-SnapCycle {
    param(
        [int]$Cycle,
        [long]$HostHandle,
        [int]$BaseWidth,
        [int]$BaseHeight,
        [int]$BaseDpi,
        [int]$TaskId,
        [int]$DisplayId,
        [int]$BaseDpWidth,
        [string]$FixturePackage,
        [string]$Hvc2
    )
    $beforeOffset = Get-LogLength $Hvc2
    $beforeConfig = Count-Pattern $Hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=" + [regex]::Escape($FixturePackage))
    $snapSent = [M3Window]::SnapLeft($HostHandle)
    Start-Sleep -Milliseconds 1200
    $rows = @(Get-ShellTaskWindows)
    $row = $rows | Where-Object { $_.Handle -eq $HostHandle } | Select-Object -First 1
    $method = 'move_window_fallback'
    $targetWidth = [int]($BaseWidth / 2)
    $targetHeight = $BaseHeight
    $snapChanged = ($null -ne $row) -and
        (([math]::Abs($row.ClientWidth - $BaseWidth) -ge 40) -or ([math]::Abs($row.ClientHeight - $BaseHeight) -ge 40))
    if ($snapSent -and $snapChanged) {
        $method = 'win32_snap_left'
    }
    if (-not $snapChanged) {
        $ok = [M3Window]::ResizeClient($HostHandle, $targetWidth, $targetHeight)
        if (-not $ok) { throw "snap cycle $Cycle could not resize task $TaskId host window" }
        Start-Sleep -Milliseconds 700
        $rows = @(Get-ShellTaskWindows)
        $row = $rows | Where-Object { $_.Handle -eq $HostHandle } | Select-Object -First 1
    }
    if ($null -eq $row) { throw "task $TaskId host window vanished during snap cycle $Cycle" }
    $newWidth = [int]$row.ClientWidth
    $newHeight = [int]$row.ClientHeight
    if (([math]::Abs($newWidth - $BaseWidth) -lt 40) -and ([math]::Abs($newHeight - $BaseHeight) -lt 40)) {
        throw "snap cycle $Cycle did not change task $TaskId window: ${newWidth}x${newHeight} vs ${BaseWidth}x${BaseHeight}"
    }
    $match = Wait-ChildMatchesHost $HostHandle 8
    if ($null -eq $match) { throw "task $TaskId crosvm child did not follow host client rect" }
    $expectedWidth = [math]::Min([math]::Max($newWidth, 160), 4096)
    $expectedHeight = [math]::Min([math]::Max($newHeight, 160), 4096)
    $rawDpi = [int][math]::Round([double]$BaseDpi * $expectedWidth / $BaseWidth, [MidpointRounding]::AwayFromZero)
    $expectedDpi = [math]::Min([math]::Max($rawDpi, 120), 640)
    $expectedDpWidth = [int][math]::Round([double]$expectedWidth * 160.0 / $expectedDpi)
    $logged = Wait-ResizeTask $Hvc2 $TaskId $expectedWidth $expectedHeight $expectedDpi $beforeOffset 15
    if (-not $logged) {
        $actual = Get-LastResizeTask $Hvc2 $TaskId
        throw "snap cycle $Cycle resize_task mismatch: expected width=$expectedWidth height=$expectedHeight dpi=$expectedDpi got $($actual | ConvertTo-Json -Compress)"
    }
    $configChanged = Wait-NewPattern $Hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=" + [regex]::Escape($FixturePackage)) $beforeConfig 12
    if (-not $configChanged) { throw "fixture $FixturePackage did not log onConfigurationChanged in snap cycle $Cycle" }
    Start-Sleep -Milliseconds 500
    $config = Get-LastFixtureConfig $Hvc2 $FixturePackage
    if ($null -eq $config) { throw "fixture $FixturePackage has no configuration log in snap cycle $Cycle" }
    if ([math]::Abs($config.width_dp - $expectedDpWidth) -gt 4) {
        throw "snap cycle $Cycle dp width mismatch: expected=$expectedDpWidth now=$($config.width_dp)"
    }
    $capture = Describe-Window $row "snap$Cycle"
    if ($capture.non_black_fraction -lt 0.05) { throw "snap cycle $Cycle capture is mostly black: $($capture.non_black_fraction)" }
    if ($capture.edge_non_black_fraction -lt 0.01) { throw "snap cycle $Cycle capture is letterboxed: edge=$($capture.edge_non_black_fraction)" }
    $last = Get-LastResizeTask $Hvc2 $TaskId
    if ($null -eq $last -or $last.display_id -ne $DisplayId) {
        throw "snap cycle $Cycle resize_task display mismatch: expected display $DisplayId got $($last | ConvertTo-Json -Compress)"
    }
    return [ordered]@{
        cycle = $Cycle
        method = $method
        snap_sent = $snapSent
        host_handle = $HostHandle
        client_width = $newWidth
        client_height = $newHeight
        child_handle = $match.child.handle
        child_width = $match.child.width
        child_height = $match.child.height
        child_matches_host = ($match.child.width -eq $newWidth -and $match.child.height -eq $newHeight)
        requested_width = $targetWidth
        requested_height = $targetHeight
        expected_width = $expectedWidth
        expected_height = $expectedHeight
        expected_dpi = $expectedDpi
        expected_dp_width = $expectedDpWidth
        base_dp_width = $BaseDpWidth
        resize_task = $last
        on_configuration_changed = $configChanged
        fixture_config = $config
        dp_width_delta = [math]::Abs($config.width_dp - $expectedDpWidth)
        capture = $capture
    }
}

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
            $unlockLogPath = Join-Path $DataDir 'hvc2.log'
            $lockText = Get-LogText $unlockLogPath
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
    $shellErr = Join-Path $OutDir 'shell.err.log'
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
    foreach ($pkg in @('com.android.settings', $pkgTwo, $pkgThree)) {
        if (-not $taskByPackage.ContainsKey($pkg)) { throw "no registered task for $pkg" }
    }
    $taskTwo = [int]$taskByPackage[$pkgTwo]
    $taskThree = [int]$taskByPackage[$pkgThree]
    $displayTwo = 2
    $displayThree = 3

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
        $configPattern = "INPUT_FIXTURE: config pkg=" + [regex]::Escape($spec.pkg) + " event="
        if (-not (Wait-Pattern $hvc2 $configPattern 15)) {
            throw "fixture $($spec.pkg) did not log its configuration after baseline resize"
        }
    }
    $result.baseline_resizes = $baseline
    $baselineTwo = $baseline | Where-Object { $_.task_id -eq $taskTwo } | Select-Object -First 1
    if ($null -eq $baselineTwo) { throw "no baseline resize entry for task $taskTwo" }

    $permissionLines = @(Get-Lines $hvc2 'WINDOWBRIDGE: resize_permission ')
    $allGranted = $permissionLines.Count -ge 2
    foreach ($line in $permissionLines) {
        if ($line -notmatch 'write_secure_settings=true') { $allGranted = $false }
    }
    $resizeApiOk = $true
    foreach ($entry in $baseline) {
        if ($entry.width -le 0 -or $entry.height -le 0 -or $entry.dpi -le 0) { $resizeApiOk = $false }
    }
    $configLines = @(Get-Lines $hvc2 'INPUT_FIXTURE: config ')
    $fixtureTwoConfig = @($configLines | Where-Object { $_ -match 'pkg=dev\.serapis\.fixture\.two ' }).Count -gt 0
    $fixtureThreeConfig = @($configLines | Where-Object { $_ -match 'pkg=dev\.serapis\.fixture\.three ' }).Count -gt 0
    $beforeCliConfig = Count-Pattern $hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.two")
    $beforeCliOffset = Get-LogLength $hvc2
    $cliResizeOut = (& $serapis --data-dir $DataDir app resize $taskTwo --width 600 --height 1100 --dpi 300 --json 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw "app resize CLI failed: $cliResizeOut" }
    $cliResize = $cliResizeOut | ConvertFrom-Json
    if ($cliResize.task_id -ne $taskTwo -or $cliResize.display_id -ne $displayTwo -or
        $cliResize.width -ne 600 -or $cliResize.height -ne 1100 -or $cliResize.dpi -ne 300) {
        throw "app resize CLI returned an unexpected state: $cliResizeOut"
    }
    $onConfigOk = Wait-NewPattern $hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.two") $beforeCliConfig 12
    if (-not $onConfigOk) { throw "fixture.two did not log onConfigurationChanged after app resize" }
    if (-not (Wait-ResizeTask $hvc2 $taskTwo 600 1100 300 $beforeCliOffset 12)) {
        throw "app resize CLI did not log resize_task task=$taskTwo width=600 height=1100 dpi=300"
    }
    $cliResizeTask = Get-LastResizeTask $hvc2 $taskTwo
    if ($null -eq $cliResizeTask -or $cliResizeTask.display_id -ne $displayTwo) {
        throw "app resize CLI logged the wrong display: $($cliResizeTask | ConvertTo-Json -Compress)"
    }
    $cliConfigDeadline = (Get-Date).AddSeconds(12)
    $cliConfig = $null
    while ((Get-Date) -lt $cliConfigDeadline) {
        $candidate = Get-LastFixtureConfig $hvc2 'dev.serapis.fixture.two'
        if ($null -ne $candidate -and $candidate.density_dpi -eq 300 -and
            [math]::Abs($candidate.width_dp - 320) -le 2) {
            $cliConfig = $candidate
            break
        }
        Start-Sleep -Milliseconds 250
    }
    if ($null -eq $cliConfig) {
        throw "fixture.two did not report width_dp=320 density_dpi=300 after app resize"
    }
    $beforeRestoreCliConfig = Count-Pattern $hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.two")
    $beforeRestoreCliOffset = Get-LogLength $hvc2
    $cliRestoreOut = (& $serapis --data-dir $DataDir app resize $taskTwo --width $baselineTwo.width --height $baselineTwo.height --dpi $baselineTwo.dpi --json 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw "app resize restore CLI failed: $cliRestoreOut" }
    $cliRestore = $cliRestoreOut | ConvertFrom-Json
    if ($cliRestore.task_id -ne $taskTwo -or $cliRestore.display_id -ne $displayTwo -or
        $cliRestore.width -ne $baselineTwo.width -or $cliRestore.height -ne $baselineTwo.height -or
        $cliRestore.dpi -ne $baselineTwo.dpi) {
        throw "app resize restore CLI returned an unexpected state: $cliRestoreOut"
    }
    if (-not (Wait-NewPattern $hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.two") $beforeRestoreCliConfig 12)) {
        throw "fixture.two did not log onConfigurationChanged after app resize restore"
    }
    if (-not (Wait-ResizeTask $hvc2 $taskTwo $baselineTwo.width $baselineTwo.height $baselineTwo.dpi $beforeRestoreCliOffset 12)) {
        throw "app resize restore CLI did not log the baseline resize_task"
    }
    $restoreCliTask = Get-LastResizeTask $hvc2 $taskTwo
    if ($null -eq $restoreCliTask -or $restoreCliTask.display_id -ne $displayTwo) {
        throw "app resize restore CLI logged the wrong display: $($restoreCliTask | ConvertTo-Json -Compress)"
    }
    $expectedBaseDp = [int][math]::Round([double]$baselineTwo.width * 160.0 / $baselineTwo.dpi)
    $restoreConfigDeadline = (Get-Date).AddSeconds(12)
    $restoreConfig = $null
    while ((Get-Date) -lt $restoreConfigDeadline) {
        $candidate = Get-LastFixtureConfig $hvc2 'dev.serapis.fixture.two'
        if ($null -ne $candidate -and $candidate.density_dpi -eq $baselineTwo.dpi -and
            [math]::Abs($candidate.width_dp - $expectedBaseDp) -le 2) {
            $restoreConfig = $candidate
            break
        }
        Start-Sleep -Milliseconds 250
    }
    if ($null -eq $restoreConfig) {
        throw "fixture.two did not return to width_dp=$expectedBaseDp density_dpi=$($baselineTwo.dpi) after app resize restore"
    }
    Start-Sleep -Milliseconds 500
    $onConfigLines = @(Get-Lines $hvc2 'INPUT_FIXTURE: onConfigurationChanged ')
    $systemuiCrashLines = @(Get-Lines $hvc2 'am_crash.*com\.android\.systemui|Process: com\.android\.systemui|com\.android\.systemui.*has died')
    $systemuiDeathLines = @(Get-Lines $hvc2 'am_proc_died.*com\.android\.systemui|Killing.*com\.android\.systemui')
    $allowlistLines = @(Get-Lines $hvc2 'not in privileged permission allowlist|WRITE_SECURE_SETTINGS.*(denied|not granted)')
    $shellResizeErrors = @(Get-Lines $shellErr 'resize failed for task')
    $gate1Pass = $allGranted -and $resizeApiOk -and $fixtureTwoConfig -and $fixtureThreeConfig -and
        $onConfigOk -and ($systemuiCrashLines.Count -eq 0) -and
        ($systemuiDeathLines.Count -eq 0) -and ($allowlistLines.Count -eq 0) -and ($shellResizeErrors.Count -eq 0)
    $result.gate1 = [ordered]@{
        passed = $gate1Pass
        write_secure_settings_granted = $allGranted
        permission_lines = $permissionLines
        set_forced_display_api_ok = $resizeApiOk
        cli_resize = $cliResize
        cli_restore = $cliRestore
        cli_resize_config = $cliConfig
        cli_restore_config = $restoreConfig
        fixture_two_config_observed = $fixtureTwoConfig
        fixture_three_config_observed = $fixtureThreeConfig
        on_configuration_changed_observed = $onConfigOk
        on_configuration_changed_lines = $onConfigLines
        systemui_crash_lines = $systemuiCrashLines
        systemui_death_lines = $systemuiDeathLines
        allowlist_errors = $allowlistLines
        shell_resize_errors = $shellResizeErrors
    }
    if (-not $gate1Pass) {
        throw "Gate 1 resize API checks failed: $($result.gate1 | ConvertTo-Json -Compress)"
    }

    $rowTwo = Get-TaskRow $shellWindows $taskTwo
    $rowThree = Get-TaskRow $shellWindows $taskThree
    if ($null -eq $rowTwo) { throw "missing host window for task $taskTwo" }
    if ($null -eq $rowThree) { throw "missing host window for task $taskThree" }
    $baseHostWidth = [int]$rowTwo.ClientWidth
    $baseHostHeight = [int]$rowTwo.ClientHeight
    if ($baseHostWidth -le 0 -or $baseHostHeight -le 0) { throw "task $taskTwo host client size is not positive" }
    $baseResizeTwo = Get-LastResizeTask $hvc2 $taskTwo
    if ($null -eq $baseResizeTwo) { throw "task $taskTwo has no baseline resize_task" }
    if ($baseResizeTwo.width -ne $baseHostWidth -or $baseResizeTwo.height -ne $baseHostHeight) {
        throw "task $taskTwo baseline resize_task does not match host client ${baseHostWidth}x${baseHostHeight}: $($baseResizeTwo.line)"
    }
    $baseDpTwo = Get-LastFixtureConfig $hvc2 $pkgTwo
    if ($null -eq $baseDpTwo) { throw "fixture.two has no baseline config line" }
    $baseDpWidth = [int]$baseDpTwo.width_dp

    $threeHostBefore = [ordered]@{
        client_width = [int]$rowThree.ClientWidth
        client_height = [int]$rowThree.ClientHeight
        child = Get-ChildSize $rowThree.Handle
        resize_task_count = Count-Pattern $hvc2 ("WINDOWBRIDGE: resize_task task=$taskThree ")
        config = Get-LastFixtureConfig $hvc2 $pkgThree
        config_changed_count = Count-Pattern $hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.three")
    }

    $cycles = @()
    $cycles += Invoke-SnapCycle -Cycle 1 -HostHandle $rowTwo.Handle -BaseWidth $baseHostWidth -BaseHeight $baseHostHeight `
        -BaseDpi $baseResizeTwo.dpi -TaskId $taskTwo -DisplayId $displayTwo -BaseDpWidth $baseDpWidth -FixturePackage $pkgTwo -Hvc2 $hvc2
    $result.snap_cycles = $cycles

    $beforeRestoreOffset = Get-LogLength $hvc2
    $restoreOk = [M3Window]::ResizeClient($rowTwo.Handle, $baseHostWidth, $baseHostHeight)
    if (-not $restoreOk) { throw "restore MoveWindow failed for task $taskTwo" }
    Start-Sleep -Milliseconds 700
    $rowsAfterRestore = @(Get-ShellTaskWindows)
    $rowRestored = Get-TaskRow $rowsAfterRestore $taskTwo
    if ($null -eq $rowRestored) { throw "task $taskTwo window missing after restore" }
    $restoredMatch = Wait-ChildMatchesHost $rowTwo.Handle 8
    if ($null -eq $restoredMatch) { throw "task $taskTwo child did not follow host after restore" }
    $restoreLogged = Wait-ResizeTask $hvc2 $taskTwo $baseHostWidth $baseHostHeight $baseResizeTwo.dpi $beforeRestoreOffset 15
    if (-not $restoreLogged) {
        $actualRestore = Get-LastResizeTask $hvc2 $taskTwo
        throw "restore resize_task mismatch: expected ${baseHostWidth}x${baseHostHeight}@$($baseResizeTwo.dpi) got $($actualRestore | ConvertTo-Json -Compress)"
    }
    $restoreCapture = Describe-Window $rowRestored 'restore'
    $result.restore = [ordered]@{
        client_width = [int]$rowRestored.ClientWidth
        client_height = [int]$rowRestored.ClientHeight
        child_matches_host = ($restoredMatch.child.width -eq $rowRestored.ClientWidth -and $restoredMatch.child.height -eq $rowRestored.ClientHeight)
        resize_task = Get-LastResizeTask $hvc2 $taskTwo
        capture = $restoreCapture
    }

    $cycles += Invoke-SnapCycle -Cycle 2 -HostHandle $rowTwo.Handle -BaseWidth $baseHostWidth -BaseHeight $baseHostHeight `
        -BaseDpi $baseResizeTwo.dpi -TaskId $taskTwo -DisplayId $displayTwo -BaseDpWidth $baseDpWidth -FixturePackage $pkgTwo -Hvc2 $hvc2
    $result.snap_cycles = $cycles

    if (-not (@($result.snap_cycles | Where-Object { $_.method -eq 'win32_snap_left' }).Count -gt 0)) {
        throw "no snap cycle verified the real Win32 snap path"
    }

    $rowsAfterCycle = @(Get-ShellTaskWindows)
    $rowThreeAfter = Get-TaskRow $rowsAfterCycle $taskThree
    if ($null -eq $rowThreeAfter) { throw "missing host window for task $taskThree after the resize cycles" }
    $threeHostAfter = [ordered]@{
        client_width = [int]$rowThreeAfter.ClientWidth
        client_height = [int]$rowThreeAfter.ClientHeight
        child = Get-ChildSize $rowThreeAfter.Handle
        resize_task_count = Count-Pattern $hvc2 ("WINDOWBRIDGE: resize_task task=$taskThree ")
        config = Get-LastFixtureConfig $hvc2 $pkgThree
        config_changed_count = Count-Pattern $hvc2 ("INPUT_FIXTURE: onConfigurationChanged pkg=dev\.serapis\.fixture\.three")
    }
    if ($null -eq $threeHostBefore.child -or $null -eq $threeHostAfter.child) {
        throw "task $taskThree crosvm child was not resolvable during the isolation check"
    }
    $isolationOk = ($threeHostBefore.client_width -eq $threeHostAfter.client_width) -and
        ($threeHostBefore.client_height -eq $threeHostAfter.client_height) -and
        ($threeHostBefore.resize_task_count -eq $threeHostAfter.resize_task_count) -and
        ($threeHostBefore.config_changed_count -eq $threeHostAfter.config_changed_count) -and
        ($threeHostBefore.child.width -eq $threeHostAfter.child.width) -and
        ($threeHostBefore.child.height -eq $threeHostAfter.child.height)
    $result.isolation = [ordered]@{
        passed = $isolationOk
        before = $threeHostBefore
        after = $threeHostAfter
    }
    if (-not $isolationOk) { throw "task $taskThree window changed during task $taskTwo resize cycles" }

    $beforeFinalRestoreOffset = Get-LogLength $hvc2
    [void][M3Window]::ResizeClient($rowTwo.Handle, $baseHostWidth, $baseHostHeight)
    Start-Sleep -Milliseconds 700
    if ($null -eq (Wait-ChildMatchesHost $rowTwo.Handle 8)) {
        throw "task $taskTwo child did not follow host after final restore"
    }
    if (-not (Wait-ResizeTask $hvc2 $taskTwo $baseHostWidth $baseHostHeight $baseResizeTwo.dpi $beforeFinalRestoreOffset 15)) {
        throw "task $taskTwo final restore did not reach the baseline resize_task"
    }

    $focusTasks = @(
        @{ pkg = 'com.android.settings'; task = [int]$taskByPackage['com.android.settings']; row = (Get-TaskRow $shellWindows ([int]$taskByPackage['com.android.settings'])) },
        @{ pkg = $pkgTwo; task = $taskTwo; row = (Get-TaskRow $shellWindows $taskTwo) },
        @{ pkg = $pkgThree; task = $taskThree; row = (Get-TaskRow $shellWindows $taskThree) }
    )
    foreach ($spec in $focusTasks) {
        $focusPattern = "WINDOWBRIDGE: focused task=$($spec.task) "
        $before = Count-Pattern $hvc2 $focusPattern
        if (-not (Activate-ForFocus $spec.row.Handle)) {
            throw "cannot activate task $($spec.task) ($($spec.pkg)) host window"
        }
        $ok = Wait-NewPattern $hvc2 $focusPattern $before 15
        $result.focus_checks += [ordered]@{ package = $spec.pkg; task_id = $spec.task; focused = $ok }
        if (-not $ok) { throw "task $($spec.task) ($($spec.pkg)) did not become guest-focused" }
    }

    foreach ($spec in @(
        @{ pkg = $pkgTwo; key = 65; scan = 30; code = 29 },
        @{ pkg = $pkgThree; key = 66; scan = 48; code = 30 }
    )) {
        $taskId = $taskByPackage[$spec.pkg]
        $row = Get-TaskRow $shellWindows $taskId
        $focusPattern = "WINDOWBRIDGE: focused task=$taskId "
        $before = Count-Pattern $hvc2 $focusPattern
        if (-not (Activate-ForFocus $row.Handle)) {
            throw "cannot activate task $taskId ($($spec.pkg)) host window"
        }
        if (-not (Wait-NewPattern $hvc2 $focusPattern $before 12)) {
            throw "focus did not settle for $($spec.pkg)"
        }
        Start-Sleep -Milliseconds 500
        $child = [M3Window]::FirstCrosvmChild($row.Handle)
        if ($child -eq 0) { throw "no crosvm child for task $taskId" }
        [void][M3Window]::SendKey($child, $spec.key, $spec.scan)
        $pattern = "INPUT_FIXTURE: pkg=" + [regex]::Escape($spec.pkg) + " key=" + $spec.code + " count=1"
        $ok = Wait-Pattern $hvc2 $pattern 10
        $result.key_checks += [ordered]@{ package = $spec.pkg; task_id = $taskId; key_code = $spec.code; delivered = $ok }
        if (-not $ok) { throw "key was not delivered to $($spec.pkg)" }
    }
    $keyLog = Get-LogText $hvc2
    if (($keyLog -match "pkg=$([regex]::Escape($pkgTwo)) key=30") -or
        ($keyLog -match "pkg=$([regex]::Escape($pkgThree)) key=29")) {
        throw "stray keyboard event reached the non-focused fixture"
    }

    foreach ($spec in @(@{ pkg = $pkgTwo; x = 220; y = 360 }, @{ pkg = $pkgThree; x = 260; y = 420 })) {
        $taskId = $taskByPackage[$spec.pkg]
        $row = Get-TaskRow $shellWindows $taskId
        $focusPattern = "WINDOWBRIDGE: focused task=$taskId "
        $before = Count-Pattern $hvc2 $focusPattern
        if (-not (Activate-ForFocus $row.Handle)) {
            throw "cannot activate task $taskId ($($spec.pkg)) host window for touch"
        }
        if (-not (Wait-NewPattern $hvc2 $focusPattern $before 12)) {
            throw "focus did not settle for touch $($spec.pkg)"
        }
        Start-Sleep -Milliseconds 500
        $child = [M3Window]::FirstCrosvmChild($row.Handle)
        [void][M3Window]::SendClick($child, $spec.x, $spec.y)
        $pattern = "INPUT_FIXTURE: pkg=" + [regex]::Escape($spec.pkg) + " action=0"
        $ok = Wait-Pattern $hvc2 $pattern 10
        $result.touch_checks += [ordered]@{ package = $spec.pkg; task_id = $taskId; x = $spec.x; y = $spec.y; delivered = $ok }
        if (-not $ok) { throw "touch was not delivered to $($spec.pkg)" }
    }

    $associationLines = @(Get-Lines $hvc2 'WINDOWBRIDGE: touch_bind_count=|WINDOWBRIDGE: touch_bind device=|InputReader: Device reconfigured: .*Crosvm Virtio Multitouch Touchscreen')
    $boundLine = @($associationLines | Where-Object { $_ -match 'WINDOWBRIDGE: touch_bind_count=3 devices=\d+ displays=\[0, 2, 3\]' })
    $inputReader2 = @($associationLines | Where-Object { $_ -match 'InputReader: Device reconfigured: .*Touchscreen 1.*display id 2' })
    $inputReader3 = @($associationLines | Where-Object { $_ -match 'InputReader: Device reconfigured: .*Touchscreen 2.*display id 3' })
    $associationOk = ($boundLine.Count -gt 0) -and ($inputReader2.Count -gt 0) -and ($inputReader3.Count -gt 0)
    $result.touch_association = [ordered]@{
        passed = $associationOk
        bound_line = $boundLine | Select-Object -Last 1
        display_2_bound = ($inputReader2.Count -gt 0)
        display_3_bound = ($inputReader3.Count -gt 0)
    }
    if (-not $associationOk) { throw "touchscreen association [0, 2, 3] was not established" }

    $guestLines = @(Get-Content $hvc2 -ErrorAction SilentlyContinue)
    $result.windowbridge_lines = @($guestLines | Where-Object { $_ -match 'WINDOWBRIDGE: launched|WINDOWBRIDGE: resize_task|WINDOWBRIDGE: resize_permission' } | ForEach-Object { $_.Trim() })
    $result.resize_task_lines = @(Get-Lines $hvc2 'WINDOWBRIDGE: resize_task ')
    $result.fixture_config_lines = @(Get-Lines $hvc2 'INPUT_FIXTURE: config ')
    $result.on_configuration_changed_lines = @(Get-Lines $hvc2 'INPUT_FIXTURE: onConfigurationChanged ')
    $result.systemui_lines = @(Get-Lines $hvc2 'com\.android\.systemui')
    $result.crash_lines = @(Get-Lines $hvc2 'am_crash')
    $systemuiCrashes = @($result.crash_lines | Where-Object { $_ -match 'com\.android\.systemui' })
    if ($systemuiCrashes.Count -gt 0) { throw "com.android.systemui crashed" }
    $badCrashes = @($result.crash_lines | Where-Object { $_ -notmatch 'com\.android\.bluetooth' })
    if ($badCrashes.Count -gt 0) { throw "unexpected crash lines: $($badCrashes -join '; ')" }
    $shellResizeFailures = @(Get-Lines $shellErr 'resize failed for task|ignoring mismatched resize reply')
    if ($shellResizeFailures.Count -gt 0) { throw "shell reported resize failures: $($shellResizeFailures -join '; ')" }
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
    $json = $result | ConvertTo-Json -Depth 10
    [System.IO.File]::WriteAllText((Join-Path $OutDir 'probe-result.json'), $json, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host $json
}
if ($result.error) { exit 1 }
exit 0
