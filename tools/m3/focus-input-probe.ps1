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
    [int]$UnlockAttempts = 1,
    [int]$MemorySamples = 3,
    [int]$MinWindows = 3
)

# M3 Task 2 task-window probe.
#
# Starts the supervisor with a three-display fixed pool, dismisses the keyguard on display 0,
# starts the shell with three shell-initiated launches, waits for every package to report
# Displayed/Fully drawn, and captures each shell-owned task window. It also records the guest
# display ids and crash lines. Everything is cleaned up in finally.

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
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, EnumProc f, IntPtr l);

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

    public static double Capture(long handle, string path, out int colors, out int width, out int height)
    {
        IntPtr h = new IntPtr(handle);
        RECT cr;
        GetClientRect(h, out cr);
        width = cr.Right - cr.Left;
        height = cr.Bottom - cr.Top;
        colors = 0;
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
$sessionStarted = $false
$dataDirPrepared = $false

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$result = [ordered]@{
    gpu_argument = $GpuArgument
    free_gb_before = $null
    disk_copy_sha256 = $null
    boot_ready_ms = $null
    windows = @()
    windows_after = @()
    display_lines = @()
    shell_task_windows = @()
    focus_checks = @()
    key_checks = @()
    touch_checks = @()
    unlock_attempts = @()
    launch = $null
    windowbridge_lines = @()
    crash_lines = @()
    memory_samples = $null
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
    if ($null -ne $rootProc) {
        $matched += [pscustomobject]@{ ProcessId = $rootId; CreationDate = $rootProc.CreationDate; Name = $rootProc.Name }
        [void]$seen.Add($rootId)
    }
    $frontier = @($rootId)
    while ($frontier.Count -gt 0) {
        $next = @()
        foreach ($parentPid in $frontier) {
            foreach ($proc in $all) {
                $procId = [int]$proc.ProcessId
                if ([int]$proc.ParentProcessId -eq $parentPid -and $seen.Add($procId)) {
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

function Describe-Windows {
    param([object[]]$Rows, [string]$Tag)
    $out = @()
    foreach ($r in $Rows) {
        $colors = 0
        $w = 0
        $h = 0
        $png = Join-Path $OutDir ("{0}-{1}-{2}-{3}x{4}.png" -f $Tag, $r.Pid, $r.Handle, $r.ClientWidth, $r.ClientHeight)
        $fraction = [M3Window]::Capture($r.Handle, $png, [ref]$colors, [ref]$w, [ref]$h)
        $pngOut = if (Test-Path $png) { $png } else { $null }
        $out += [ordered]@{
            handle = $r.Handle
            pid = $r.Pid
            class_name = $r.ClassName
            title = $r.Title
            width = $r.Width
            height = $r.Height
            client_width = $r.ClientWidth
            client_height = $r.ClientHeight
            capture_width = $w
            capture_height = $h
            non_black_fraction = [math]::Round($fraction, 4)
            distinct_colors = $colors
            png = $pngOut
        }
    }
    return $out
}

try {
    $resolvedData = [System.IO.Path]::GetFullPath($DataDir)
    $tempRoot = [System.IO.Path]::GetFullPath([System.IO.Path]::GetTempPath())
    $outFull = [System.IO.Path]::GetFullPath($OutDir)
    $repoFull = [System.IO.Path]::GetFullPath($RepoDir)
    $sep = [System.IO.Path]::DirectorySeparatorChar
    $leafIsSession = [System.IO.Path]::GetFileName($resolvedData).StartsWith('session-')
    $inOut = $resolvedData.StartsWith($outFull.TrimEnd($sep) + $sep, [System.StringComparison]::OrdinalIgnoreCase) -and $leafIsSession
    $inTemp = $resolvedData.StartsWith($tempRoot, [System.StringComparison]::OrdinalIgnoreCase) -and $leafIsSession
    $inRepo = $resolvedData.Equals($repoFull, [System.StringComparison]::OrdinalIgnoreCase) -or
        $resolvedData.StartsWith($repoFull.TrimEnd($sep) + $sep, [System.StringComparison]::OrdinalIgnoreCase)
    $outInsideData = $outFull.Equals($resolvedData, [System.StringComparison]::OrdinalIgnoreCase) -or
        $outFull.StartsWith($resolvedData.TrimEnd($sep) + $sep, [System.StringComparison]::OrdinalIgnoreCase)
    if ($inRepo -or $outInsideData -or -not ($inOut -or $inTemp)) {
        throw "DataDir must be a throwaway session- directory under the system temp root or under OutDir: $resolvedData"
    }
    if ($PreLaunchPackage -and -not $LaunchPackage) {
        throw "-PreLaunchPackage requires -LaunchPackage"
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
            $fraction = [M3Window]::Capture($row.Handle, '', [ref]$colors, [ref]$captureWidth, [ref]$captureHeight)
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
    if (-not $allPainted) {
        throw "not every display scanout painted before launching apps"
    }

    if ($MemorySamples -gt 0) {
        $samples = @()
        for ($i = 0; $i -lt $MemorySamples; $i++) {
            $ws = [long]0
            $priv = [long]0
            foreach ($trackedPid in @(Get-TrackedCrosvmPids)) {
                $p = Get-Process -Id $trackedPid -ErrorAction SilentlyContinue
                if ($p) {
                    $ws += $p.WorkingSet64
                    $priv += $p.PrivateMemorySize64
                }
            }
            $samples += [ordered]@{ working_set = $ws; private_bytes = $priv }
            if ($i -lt $MemorySamples - 1) { Start-Sleep -Seconds 1 }
        }
        $result.memory_samples = $samples
    }

    if ($Packages.Count -gt 0) {
        if ($UnlockAttempts -gt 0 -and $windows.Count -gt 0) {
            # crosvm forwards left-button drags on the display window as touch events, so a swipe
            # up from the bottom edge dismisses the insecure keyguard. Get-GuestWindows sorts by
            # client area descending, so the first window is the primary display; refuse a tie.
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
                if (Test-Path $lockLogPath) {
                    $lockText = Get-Content $lockLogPath -Raw -ErrorAction SilentlyContinue
                    if ($lockText -match 'FINISHED transition:.*to=LOCKSCREEN') {
                        $lockSettled = $true
                        break
                    }
                }
                Start-Sleep -Milliseconds 500
            }
            if (-not $lockSettled) {
                throw "boot keyguard did not finish its LOCKSCREEN transition"
            }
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
            }
            $result.unlock_attempts = $unlockLog
            if (-not $anySent) {
                throw "unlock swipe was not posted to any CROSVM window"
            }
            $unlockLogPath = Join-Path $DataDir 'hvc2.log'
            $unlockDeadline = (Get-Date).AddSeconds(30)
            $unlocked = $false
            while ((Get-Date) -lt $unlockDeadline) {
                if (Test-Path $unlockLogPath) {
                    $unlockText = Get-Content $unlockLogPath -Raw -ErrorAction SilentlyContinue
                    if ($unlockText -match 'FINISHED transition:.*from=LOCKSCREEN, to=GONE') {
                        $unlocked = $true
                        break
                    }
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
            -RedirectStandardError (Join-Path $OutDir 'shell.err.log')
        $result.launch = @($Packages)

        $hvc2 = Join-Path $DataDir 'hvc2.log'
        $deadline = (Get-Date).AddSeconds(40)
        $allDrawn = $false
        while ((Get-Date) -lt $deadline) {
            if (-not (Get-Process -Id $shellProcess.Id -ErrorAction SilentlyContinue)) {
                throw "shell exited before all task windows were drawn"
            }
            if (Test-Path $hvc2) {
                $logText = (Get-Content $hvc2 -Raw -ErrorAction SilentlyContinue)
                $allDrawn = $true
                foreach ($package in $Packages) {
                    if ($logText -notmatch [regex]::Escape("Displayed $package/")) {
                        $allDrawn = $false
                        break
                    }
                }
            }
            if ($allDrawn) { break }
            Start-Sleep -Milliseconds 500
        }
        if (-not $allDrawn) {
            $result.error = "not every package reached Displayed before the deadline"
            Write-Host "WARN: $($result.error)"
        }
        Start-Sleep -Seconds 2

        $shellWindows = @(Get-ShellTaskWindows)
        $result.shell_task_windows = @(Describe-Windows -Rows $shellWindows -Tag 'task')
        if ($shellWindows.Count -ne $Packages.Count) {
            throw "found $($shellWindows.Count) shell task windows, expected $($Packages.Count)"
        }
        $titles = @($shellWindows | ForEach-Object { $_.Title })
        if (@($titles | Select-Object -Unique).Count -ne $Packages.Count) {
            throw "shell task window titles are not unique: $($titles -join ', ')"
        }

        $taskByPackage = @{}
        $shellErrPath = Join-Path $OutDir 'shell.err.log'
        foreach ($line in @(Get-Content $shellErrPath -ErrorAction SilentlyContinue)) {
            if ($line -match 'registered (\S+) as task (\d+)') {
                $taskByPackage[$Matches[1]] = [int]$Matches[2]
            }
        }
        $pkgTwo = 'dev.serapis.fixture.two'
        $pkgThree = 'dev.serapis.fixture.three'
        foreach ($pkg in @($pkgTwo, $pkgThree)) {
            if (-not $taskByPackage.ContainsKey($pkg)) { throw "no registered task for $pkg" }
        }

        function Wait-Hvc2([string]$Pattern, [int]$Seconds = 12) {
            $path = Join-Path $DataDir 'hvc2.log'
            $deadline = (Get-Date).AddSeconds($Seconds)
            while ((Get-Date) -lt $deadline) {
                if (Test-Path $path) {
                    $text = Get-Content $path -Raw -ErrorAction SilentlyContinue
                    if ($text -match $Pattern) { return $true }
                }
                Start-Sleep -Milliseconds 300
            }
            return $false
        }

        foreach ($pkg in @('com.android.settings', $pkgTwo, $pkgThree)) {
            $taskId = $taskByPackage[$pkg]
            $row = $shellWindows | Where-Object { $_.Title -eq "Serapis task $taskId" } | Select-Object -First 1
            if ($null -eq $row) { throw "missing window for task $taskId ($pkg)" }
            [void][M3Window]::Activate($row.Handle)
            $ok = Wait-Hvc2 ("WINDOWBRIDGE: focused task=" + $taskId + " ") 15
            $result.focus_checks += [ordered]@{ package = $pkg; task_id = $taskId; focused = $ok }
            if (-not $ok) { throw "task $taskId ($pkg) did not become guest-focused" }
        }

        function Wait-NewFocus([int]$TaskId, [int]$Before, [int]$Seconds = 15) {
            $path = Join-Path $DataDir 'hvc2.log'
            $pattern = "WINDOWBRIDGE: focused task=$TaskId "
            $deadline = (Get-Date).AddSeconds($Seconds)
            while ((Get-Date) -lt $deadline) {
                if (Test-Path $path) {
                    $text = Get-Content $path -Raw -ErrorAction SilentlyContinue
                    if ([regex]::Matches($text, [regex]::Escape($pattern)).Count -gt $Before) {
                        return $true
                    }
                }
                Start-Sleep -Milliseconds 300
            }
            return $false
        }

        foreach ($spec in @(
            @{ pkg = $pkgTwo; key = 65; scan = 30; code = 29; expected = 1 },
            @{ pkg = $pkgThree; key = 66; scan = 48; code = 30; expected = 1 }
        )) {
            $taskId = $taskByPackage[$spec.pkg]
            $row = $shellWindows | Where-Object { $_.Title -eq "Serapis task $taskId" } | Select-Object -First 1
            $liveLog = Join-Path $DataDir 'hvc2.log'
            $focusPattern = "WINDOWBRIDGE: focused task=$taskId "
            $before = 0
            if (Test-Path $liveLog) {
                $before = [regex]::Matches((Get-Content $liveLog -Raw -ErrorAction SilentlyContinue), [regex]::Escape($focusPattern)).Count
            }
            [void][M3Window]::Activate($row.Handle)
            if (-not (Wait-NewFocus $taskId $before 12)) {
                throw "focus did not settle for $($spec.pkg)"
            }
            Start-Sleep -Milliseconds 500
            $child = [M3Window]::FirstCrosvmChild($row.Handle)
            if ($child -eq 0) { throw "no crosvm child for task $taskId" }
            [void][M3Window]::SendKey($child, $spec.key, $spec.scan)
            $pattern = "INPUT_FIXTURE: pkg=" + [regex]::Escape($spec.pkg) + " key=" + $spec.code + " count=$($spec.expected)"
            $ok = Wait-Hvc2 $pattern 10
            $result.key_checks += [ordered]@{ package = $spec.pkg; task_id = $taskId; key_code = $spec.code; delivered = $ok }
            if (-not $ok) { throw "key was not delivered to $($spec.pkg)" }
        }
        $keyLog = Get-Content (Join-Path $DataDir 'hvc2.log') -Raw -ErrorAction SilentlyContinue
        $stray = ($keyLog -match "pkg=$([regex]::Escape($pkgTwo)) key=30") -or
            ($keyLog -match "pkg=$([regex]::Escape($pkgThree)) key=29")
        if ($stray) { throw "stray keyboard event reached the non-focused fixture" }

        foreach ($spec in @(@{ pkg = $pkgTwo; x = 220; y = 360 }, @{ pkg = $pkgThree; x = 260; y = 420 })) {
            $taskId = $taskByPackage[$spec.pkg]
            $row = $shellWindows | Where-Object { $_.Title -eq "Serapis task $taskId" } | Select-Object -First 1
            $liveLog = Join-Path $DataDir 'hvc2.log'
            $focusPattern = "WINDOWBRIDGE: focused task=$taskId "
            $before = 0
            if (Test-Path $liveLog) {
                $before = [regex]::Matches((Get-Content $liveLog -Raw -ErrorAction SilentlyContinue), [regex]::Escape($focusPattern)).Count
            }
            [void][M3Window]::Activate($row.Handle)
            if (-not (Wait-NewFocus $taskId $before 12)) {
                throw "focus did not settle for touch $($spec.pkg)"
            }
            Start-Sleep -Milliseconds 500
            $child = [M3Window]::FirstCrosvmChild($row.Handle)
            [void][M3Window]::SendClick($child, $spec.x, $spec.y)
            $pattern = "INPUT_FIXTURE: pkg=" + [regex]::Escape($spec.pkg) + " action=0"
            $ok = Wait-Hvc2 $pattern 10
            $result.touch_checks += [ordered]@{ package = $spec.pkg; task_id = $taskId; x = $spec.x; y = $spec.y; delivered = $ok }
            if (-not $ok) { throw "touch was not delivered to $($spec.pkg)" }
        }
    }

    $hvc2 = Join-Path $DataDir 'hvc2.log'
    if (Test-Path $hvc2) {
        $guestLines = @(Get-Content $hvc2 -ErrorAction SilentlyContinue)
        $result.display_lines = @($guestLines | Where-Object { $_ -match 'WINDOWBRIDGE: display id=' } | ForEach-Object { $_.Trim() })
        $result.windowbridge_lines = @($guestLines | Where-Object { $_ -match 'WINDOWBRIDGE: launched' } | ForEach-Object { $_.Trim() })
        $result.crash_lines = @($guestLines | Where-Object { $_ -match 'am_crash' } | ForEach-Object { $_.Trim() })
        if (@($result.crash_lines | Where-Object { $_ -match 'com\.android\.systemui' }).Count -gt 0) {
            throw "com.android.systemui crashed"
        }
    }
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
    $json = $result | ConvertTo-Json -Depth 8
    [System.IO.File]::WriteAllText((Join-Path $OutDir 'probe-result.json'), $json, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host $json
}
if ($result.error) { exit 1 }
exit 0
