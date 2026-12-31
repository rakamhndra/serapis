# Read-only preflight for the Serapis Windows alpha host (v0.6.0-alpha, ADR-0013).
#
# It changes nothing: it reads the OS, the hypervisor, the disk, and the build toolchain and the
# Android SDK, then prints PASS, FAIL, or WARN per check.
#
# Required checks are what a user needs to run the alpha: the Windows build, WHPX, CPU
# virtualization, free disk space, and the Microsoft Visual C++ 2015-2022 (x64) runtime.
# The disk floor is 24 GB before `init` writes the archive, extracted vendor files, and 20 GiB image
# set, and 5 GB once the data
# directory is complete (the four files `init` itself checks); pass -DataDir or -Initialized to
# select the post-install floor.
# Developer checks are needed only to build from source or to run the developer examples:
# rustup, cargo, cmake, ninja, protoc, git, ANDROID_HOME, build-tools 35.
# On an end-user machine the developer checks print WARN and do not change the exit code,
# unless -RequireDevTools is passed.
#
# It looks on PATH first, then in the local install root `%USERPROFILE%\serapis-tools`, because a
# shell that is already open does not see a PATH changed by another process.
#
#   powershell -ExecutionPolicy Bypass -File tools/windows/preflight-windows.ps1
#   powershell -ExecutionPolicy Bypass -File tools/windows/preflight-windows.ps1 -RequireDevTools
#   powershell -ExecutionPolicy Bypass -File tools/windows/preflight-windows.ps1 -DataDir .\data

param(
    [switch]$RequireDevTools,
    [string]$DataDir,
    [switch]$Initialized
)

$ErrorActionPreference = 'Continue'
$script:failed = 0
$script:warned = 0
$localRoot = Join-Path $env:USERPROFILE 'serapis-tools'

function Check {
    param([string]$Name, [bool]$Ok, [string]$Detail, [switch]$Developer, [switch]$WarnOnly)
    $soft = $WarnOnly -or ($Developer -and -not $RequireDevTools)
    $tag = if ($Ok) {
        'PASS'
    } elseif ($soft) {
        'WARN'
    } else {
        'FAIL'
    }
    if (-not $Ok) {
        if ($soft) {
            $script:warned++
        } else {
            $script:failed++
        }
    }
    '{0,-4} {1,-26} {2}' -f $tag, $Name, $Detail
}

function Find-Tool {
    param([string]$Name, [string]$Fallback)
    $cmd = Get-Command $Name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    if ($Fallback) {
        $hit = Get-ChildItem $Fallback -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($hit) { return $hit.FullName }
    }
    return $null
}

# OS: Windows 10 22H2 (build 19045) or newer, AMD64. The alpha ships AMD64 binaries only, so a
# 32-bit or ARM64 Windows must fail here rather than reach the CRT probes.
$os = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
$build = if ($os) { [int]$os.BuildNumber } else { $null }
$arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
$isX64 = ($arch -eq 'AMD64')
$osDetail = if ($null -eq $build) {
    'unknown (CIM query failed)'
} elseif ($isX64) {
    'Windows build {0}, x64' -f $build
} elseif ([Environment]::Is64BitOperatingSystem) {
    'Windows build {0}, {1}; the alpha is x64 only' -f $build, $arch
} else {
    'Windows build {0}, 32-bit; the alpha is x64 only' -f $build
}
Check 'os' ($null -ne $build -and $build -ge 19045 -and $isX64) $osDetail

# Hypervisor: the Windows Hypervisor Platform must be running.
$hv = (Get-CimInstance Win32_ComputerSystem).HypervisorPresent
Check 'hypervisor (WHPX)' ([bool]$hv) ("HypervisorPresent={0}" -f $hv)

# CPU virtualization. With WHPX active, `VirtualizationFirmwareEnabled` can read False because
# the hypervisor owns VT-x, so either signal is enough.
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$vtx = [bool]$cpu.VirtualizationFirmwareEnabled
Check 'cpu virtualization' ($vtx -or [bool]$hv) ("VirtualizationFirmwareEnabled={0}, HypervisorPresent={1}" -f $vtx, $hv)

# Disk: `init` and Setup AOSP write the archive, ~1.95 GB of extracted vendor files, super.raw
# (8 GiB), and gpt.raw (12 GiB) unless the data dir is already complete, so the floor is 24 GB
# before an install and 5 GB once nothing will be written. The exact Rust preflight includes the
# manifest archive size and 1 GiB headroom; 24 GiB is the conservative ceiling for the current image.
# A data dir counts as installed exactly when `init` would skip its work: all four files exist.
# Both the phase and the volume follow the data dir `init` uses, `-DataDir` or the default.
$dataDir = if ($DataDir) { $DataDir } elseif ($env:LOCALAPPDATA) { Join-Path $env:LOCALAPPDATA 'Serapis' } else { '.serapis' }
$installed = [bool](
    (Test-Path -LiteralPath (Join-Path $dataDir 'gpt.raw') -PathType Leaf) -and
    (Test-Path -LiteralPath (Join-Path $dataDir 'session.json') -PathType Leaf) -and
    (Test-Path -LiteralPath (Join-Path $dataDir 'kernel.bin') -PathType Leaf) -and
    (Test-Path -LiteralPath (Join-Path $dataDir 'initramfs.img') -PathType Leaf))
$initialized = $Initialized -or $installed
$floorGb = if ($initialized) { 5 } else { 24 }
$drive = $null
$freeBytes = $null
# `init` writes to -DataDir, or to its own default `%LOCALAPPDATA%\Serapis`, which is not always C:.
$target = $dataDir
try {
    # Resolve against the PowerShell location, not the .NET process directory, so `.\data`
    # is measured on the volume the other probes (and `init`) use.
    $full = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($target)
    $root = [System.IO.Path]::GetPathRoot($full)
    if ($root -and -not $root.StartsWith('\\')) { $drive = $root.TrimEnd('\', '/', ':') }
}
catch { $drive = $null }

# A junction, symlink, or folder mount makes the path text lie about the volume it lands on;
# refuse to measure rather than pass on the wrong one.
if ($drive) {
    $cursor = $full
    while ($cursor) {
        $item = Get-Item -LiteralPath $cursor -Force -ErrorAction SilentlyContinue
        if ($item -and $item.LinkType) { $drive = $null; break }
        $parent = Split-Path -Parent $cursor
        if (-not $parent -or $parent -eq $cursor) { break }
        $cursor = $parent
    }
}
if ($drive) { $freeBytes = (Get-PSDrive -Name $drive -ErrorAction SilentlyContinue).Free }
$phase = if ($initialized) { 'initialized; the image set already occupies about 20 GiB' } else { 'before install' }
if ($null -eq $freeBytes) {
    # Measuring another volume is not a substitute: report the row as failed, not as a green PASS.
    Check ("disk free >= {0} GB" -f $floorGb) $false ("cannot measure free space for {0}; check the target volume manually" -f $target)
}
else {
    $freeGb = [math]::Round($freeBytes / 1GB, 1)
    Check ("disk free >= {0} GB" -f $floorGb) ($freeGb -ge $floorGb) ("{0} GB free on {1}: ({2})" -f $freeGb, $drive, $phase)
}

# The Microsoft Visual C++ 2015-2022 (x64) runtime. The zip does not bundle it.
# crosvm.exe imports vcruntime140.dll; the shipped r8Brain.dll (release build since 2026-12-15)
# imports vcruntime140_1.dll. Neither needs the Visual C++ debug runtime.
# The loader searches the application directory before System32, so probe both.
# `System32` is redirected to `SysWOW64` in a 32-bit process, so use `Sysnative` there.
$crt = @('vcruntime140.dll', 'vcruntime140_1.dll')
if (-not $env:SystemRoot) {
    $crtMissing = $crt
    $crtDetail = 'cannot probe System32 ($env:SystemRoot is empty); check the Microsoft Visual C++ 2015-2022 Redistributable (x64) manually'
}
else {
    $system32 = if ([Environment]::Is64BitProcess -or -not [Environment]::Is64BitOperatingSystem) {
        Join-Path $env:SystemRoot 'System32'
    } else {
        Join-Path $env:SystemRoot 'Sysnative'
    }
    $crtMissing = @($crt | Where-Object {
            -not (Test-Path (Join-Path $system32 $_)) -and -not (Test-Path (Join-Path $PSScriptRoot $_))
        })
    $crtDetail = if ($crtMissing.Count -eq 0) {
        'vcruntime140 and vcruntime140_1 present'
    } else {
        'missing ' + ($crtMissing -join ', ') + '; install the Microsoft Visual C++ 2015-2022 Redistributable (x64)'
    }
}
# The x64 CRT row only means something on an AMD64 host; a 32-bit or ARM64 host already failed the
# OS row, and telling it to install the x64 redistributable would be a second, unfixable failure.
if ($isX64) {
    Check 'vc++ runtime (x64)' ($crtMissing.Count -eq 0) $crtDetail
}

# The Windows App SDK self-contained runtime ships beside serapis-shell.exe in installed and
# extracted packages; a source checkout has no shell binary next to this script, so it warns.
$packagedShell = Join-Path $PSScriptRoot 'serapis-shell.exe'
if (Test-Path -LiteralPath $packagedShell -PathType Leaf) {
    $runtimeFiles = @('Microsoft.WindowsAppRuntime.dll', 'Microsoft.ui.xaml.dll')
    $runtimeMissing = @($runtimeFiles | Where-Object {
            -not (Test-Path -LiteralPath (Join-Path $PSScriptRoot $_) -PathType Leaf)
        })
    $runtimeDetail = if ($runtimeMissing.Count -eq 0) {
        'Windows App SDK runtime present beside serapis-shell.exe'
    } else {
        'missing ' + ($runtimeMissing -join ', ') + ' beside serapis-shell.exe; reinstall Serapis'
    }
    Check 'winui runtime' ($runtimeMissing.Count -eq 0) $runtimeDetail
} else {
    Check 'winui runtime' $false 'no serapis-shell.exe beside this script (source checkout); installed and portable packages include the Windows App SDK runtime' -WarnOnly
}

# Developer toolchain: only needed to build from source or to run the developer examples.
$suffix = if ($RequireDevTools) { 'required for development' } else { 'not needed to run the alpha' }
$tools = @(
    @{ Name = 'rustup'; Fallback = $null },
    @{ Name = 'cargo'; Fallback = $null },
    @{ Name = 'cmake'; Fallback = (Join-Path $localRoot 'cmake-*\bin\cmake.exe') },
    @{ Name = 'ninja'; Fallback = (Join-Path $localRoot 'ninja\ninja.exe') },
    @{ Name = 'protoc'; Fallback = (Join-Path $localRoot 'protoc\bin\protoc.exe') },
    @{ Name = 'git'; Fallback = $null }
)
foreach ($tool in $tools) {
    $path = Find-Tool $tool.Name $tool.Fallback
    $detail = if ($path) { $path } else { "not found ($suffix)" }
    Check ("tool: {0}" -f $tool.Name) ($null -ne $path) $detail -Developer
}

# Android SDK, for the mini APK used in the install row.
$sdk = $env:ANDROID_HOME
if (-not $sdk) {
    $candidate = Join-Path $localRoot 'android-sdk'
    if (Test-Path (Join-Path $candidate 'build-tools')) { $sdk = $candidate }
}
$buildTools = if ($sdk) { Join-Path $sdk 'build-tools' } else { $null }
$hasBuildTools = [bool]($buildTools -and (Get-ChildItem $buildTools -Filter '35.*' -ErrorAction SilentlyContinue))
$sdkOk = [bool]($sdk -and (Test-Path $sdk))
Check 'ANDROID_HOME' $sdkOk ($(
        if ($sdkOk) { $sdk }
        elseif ($sdk) { "$sdk (path not found; $suffix)" }
        else { "not set ($suffix)" }
    )) -Developer
Check 'build-tools 35' $hasBuildTools ($(
        if (-not ($buildTools -and (Test-Path $buildTools))) { "n/a ($suffix)" }
        elseif ($hasBuildTools) { $buildTools }
        else { "$buildTools (no 35.* version; $suffix)" }
    )) -Developer

if ($script:failed -gt 0) {
    Write-Host ("{0} required check(s) failed" -f $script:failed)
    exit 1
}
if ($script:warned -gt 0) {
    Write-Host ("preflight OK ({0} developer check(s) not found; not needed to run the alpha)" -f $script:warned)
} else {
    Write-Host 'preflight OK'
}
exit 0
