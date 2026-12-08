# Read-only preflight for the Serapis Windows alpha host (v0.1.0-alpha, ADR-0013).
#
# It changes nothing: it reads the OS, the hypervisor, the disk, the toolchain and the Android
# SDK, prints PASS/FAIL per check, and exits 1 when a required check fails.
#
# It looks on PATH first, then in the local install root `%USERPROFILE%\serapis-tools`, because a
# shell that is already open does not see a PATH changed by another process.
#
#   powershell -ExecutionPolicy Bypass -File tools/windows/preflight-windows.ps1

$ErrorActionPreference = 'Continue'
$script:failed = 0
$localRoot = Join-Path $env:USERPROFILE 'serapis-tools'

function Check {
    param([string]$Name, [bool]$Ok, [string]$Detail)
    $tag = if ($Ok) { 'PASS' } else { 'FAIL' }
    if (-not $Ok) { $script:failed++ }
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

# OS: Windows 10 22H2 (build 19045) or newer.
$os = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
$build = if ($os) { [int]$os.BuildNumber } else { $null }
Check 'os' ($null -ne $build -and $build -ge 19045) ("Windows build {0}" -f $(if ($null -ne $build) { $build } else { 'unknown (CIM query failed)' }))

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

# Toolchain and helpers.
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
    Check ("tool: {0}" -f $tool.Name) ($null -ne $path) ($(if ($path) { $path } else { 'not found' }))
}

# Python 3 runs the sensors responder that `session start` spawns. The Microsoft Store provides a
# `python` alias that exits non-zero, so the check runs the interpreter instead of looking it up.
$python = Find-Tool 'python' $null
$pythonOk = $false
if ($python) {
    & $python -c 'import sys; sys.exit(0 if sys.version_info[0] == 3 else 1)' 2>$null
    $pythonOk = ($LASTEXITCODE -eq 0)
}
Check 'tool: python 3' $pythonOk ($(if ($python) { $python } else { 'not found' }))

# Android SDK, for the mini APK used in the install row.
$sdk = $env:ANDROID_HOME
if (-not $sdk) {
    $candidate = Join-Path $localRoot 'android-sdk'
    if (Test-Path (Join-Path $candidate 'build-tools')) { $sdk = $candidate }
}
$buildTools = if ($sdk) { Join-Path $sdk 'build-tools' } else { $null }
$hasBuildTools = [bool]($buildTools -and (Get-ChildItem $buildTools -Filter '35.*' -ErrorAction SilentlyContinue))
Check 'ANDROID_HOME' ([bool]$sdk) ($(if ($sdk) { $sdk } else { 'not set' }))
Check 'build-tools 35' $hasBuildTools ($(if ($buildTools) { $buildTools } else { 'n/a' }))

if ($script:failed -gt 0) {
    Write-Host ("{0} check(s) failed" -f $script:failed)
    exit 1
}
Write-Host 'preflight OK'
exit 0
