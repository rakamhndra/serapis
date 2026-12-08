# Serapis alpha launcher (unsigned). Sets the runtime paths, then starts the session.
#
#   powershell -ExecutionPolicy Bypass -File launcher.ps1 [-DataDir <path>] [-Vendor <image-dir>]
#
# The guest image is not shipped. Pass -Vendor <dir> (boot.img, vendor_boot.img, super.img, ...)
# once and `serapis init` assembles the boot disk; later runs skip init.

param(
    [string]$DataDir = (Join-Path $PSScriptRoot 'data'),
    [string]$Vendor
)

$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'serapis.exe'
$env:SERAPIS_CROSVM = Join-Path $PSScriptRoot 'crosvm.exe'
$env:SERAPIS_SENSORS_HOST = Join-Path $PSScriptRoot 'sensors_host_win.py'
$env:SERAPIS_SUPERVISOR = Join-Path $PSScriptRoot 'serapis-supervisor.exe'

Write-Host "Serapis alpha - data dir $DataDir"

$preflight = Join-Path $PSScriptRoot 'preflight-windows.ps1'
if (Test-Path $preflight) { & $preflight }

if ($Vendor) { & $exe --data-dir $DataDir init --vendor $Vendor }

& $exe --data-dir $DataDir session start
& $exe --data-dir $DataDir status
Write-Host "The guest window is crosvm's own window; run launcher.ps1 again to see status."
