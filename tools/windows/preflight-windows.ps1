# Read-only preflight for the Serapis Windows alpha host (v0.1.0-alpha, ADR-0013).
#
# It changes nothing: it reads the OS, the hypervisor, the disk, the toolchain and the Android
# SDK, prints PASS/FAIL per check, and exits 1 when a required check fails.
#
#   powershell -ExecutionPolicy Bypass -File tools/windows/preflight-windows.ps1

$ErrorActionPreference = 'Continue'
$script:failed = 0

function Check {
    param([string]$Name, [bool]$Ok, [string]$Detail)
    $tag = if ($Ok) { 'PASS' } else { 'FAIL' }
    if (-not $Ok) { $script:failed++ }
    '{0,-4} {1,-26} {2}' -f $tag, $Name, $Detail
}

# OS: Windows 10 22H2 (build 19045) or newer.
$os = Get-CimInstance Win32_OperatingSystem
$build = [int]$os.BuildNumber
Check 'os' ($build -ge 19045) ("Windows build {0}" -f $build)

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
foreach ($tool in 'rustup', 'cargo', 'cmake', 'ninja', 'protoc', 'git') {
    $cmd = Get-Command $tool -ErrorAction SilentlyContinue
    Check ("tool: {0}" -f $tool) ($null -ne $cmd) ($(if ($cmd) { $cmd.Source } else { 'not found' }))
}

# Android SDK, for the mini APK used in the install row.
$sdk = $env:ANDROID_HOME
Check 'ANDROID_HOME' ([bool]$sdk) ($(if ($sdk) { $sdk } else { 'not set' }))

if ($script:failed -gt 0) {
    Write-Host ("{0} check(s) failed" -f $script:failed)
    exit 1
}
Write-Host 'preflight OK'
exit 0
