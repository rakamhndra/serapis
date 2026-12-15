# Read-only preflight for the Serapis Windows alpha host (v0.1.0-alpha, ADR-0013).
#
# It changes nothing: it reads the OS, the hypervisor, the disk, and the build toolchain and the
# Android SDK, then prints PASS, FAIL, or WARN per check.
#
# Required checks are what a user needs to run the alpha: the Windows build, WHPX, CPU
# virtualization, 20 GB free on C:, and the Microsoft Visual C++ 2015-2022 (x64) runtime.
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

param(
    [switch]$RequireDevTools
)

$ErrorActionPreference = 'Continue'
$script:failed = 0
$script:warned = 0
$localRoot = Join-Path $env:USERPROFILE 'serapis-tools'

function Check {
    param([string]$Name, [bool]$Ok, [string]$Detail, [switch]$Developer)
    $tag = if ($Ok) {
        'PASS'
    } elseif ($Developer -and -not $RequireDevTools) {
        'WARN'
    } else {
        'FAIL'
    }
    if (-not $Ok) {
        if ($Developer -and -not $RequireDevTools) {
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

# Disk: the image and the overlay need room. 20 GB is the alpha floor.
$freeGb = [math]::Round((Get-PSDrive -Name C).Free / 1GB, 1)
Check 'disk free >= 20 GB' ($freeGb -ge 20) ("{0} GB free on C:" -f $freeGb)

# The Microsoft Visual C++ 2015-2022 (x64) runtime. The portable zip does not bundle it.
# The packaged r8Brain.dll is a debug build, so crosvm also needs the Visual C++ debug runtime,
# which the redistributable never installs; that part of the row goes away when r8brain is rebuilt
# with the release runtime (2026-12-15 clean-package evidence, defect 1).
# `System32` is redirected to `SysWOW64` in a 32-bit process, so use `Sysnative` there.
$system32 = if ([Environment]::Is64BitProcess -or -not [Environment]::Is64BitOperatingSystem) {
    Join-Path $env:SystemRoot 'System32'
} else {
    Join-Path $env:SystemRoot 'Sysnative'
}
$crt = @('vcruntime140.dll')
$crtMissing = @($crt | Where-Object { -not (Test-Path (Join-Path $system32 $_)) })
$debugCrt = @('ucrtbased.dll', 'vcruntime140d.dll')
$debugMissing = @($debugCrt | Where-Object {
        -not (Test-Path (Join-Path $system32 $_)) -and -not (Test-Path (Join-Path $PSScriptRoot $_))
    })
$crtOk = ($crtMissing.Count -eq 0) -and ($debugMissing.Count -eq 0)
$crtDetail = if ($crtMissing.Count -gt 0) {
    'missing ' + ($crtMissing -join ', ') + '; install the Microsoft Visual C++ 2015-2022 Redistributable (x64)'
} elseif ($debugMissing.Count -gt 0) {
    'missing ' + ($debugMissing -join ', ') + '; the packaged r8Brain.dll is a debug build, so a clean machine cannot run this alpha until it is rebuilt with the release runtime'
} else {
    'release and debug runtime present'
}
# The x64 CRT row only means something on an AMD64 host; a 32-bit or ARM64 host already failed the
# OS row, and telling it to install the x64 redistributable would be a second, unfixable failure.
if ($isX64) {
    Check 'vc++ runtime (x64)' $crtOk $crtDetail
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
