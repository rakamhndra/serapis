# Serapis alpha launcher (unsigned). Sets the runtime paths, starts the session, waits for ready,
# and opens serapis-shell.exe against the same data directory.
#
#   powershell -ExecutionPolicy Bypass -File launcher.ps1 [-DataDir <path>] [-Vendor <image-dir>]
#
# The guest image is not shipped. Pass -Vendor <dir> (boot.img, vendor_boot.img, super.img, ...)
# once and `serapis init` assembles the boot disk; later runs skip init.
#
# The preflight uses a 20 GB disk floor before the install and 5 GB afterwards, so it is told
# which data directory this run uses; it derives the phase from the directory's own contents,
# because `init` skips its work only when the directory is already complete.
# A failing preflight stops the launcher before `init` or `session start` runs.
# Closing serapis-shell.exe leaves the session running until `serapis session stop` runs.

param(
    [string]$DataDir = (Join-Path $PSScriptRoot 'data'),
    [string]$Vendor
)

$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'serapis.exe'
$shell = Join-Path $PSScriptRoot 'serapis-shell.exe'
$env:SERAPIS_CROSVM = Join-Path $PSScriptRoot 'crosvm.exe'
$env:SERAPIS_SUPERVISOR = Join-Path $PSScriptRoot 'serapis-supervisor.exe'

Write-Host "Serapis alpha - data dir $DataDir"
$DataDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($DataDir)

if (-not (Test-Path -LiteralPath $shell -PathType Leaf)) {
    Write-Host "serapis-shell.exe is missing beside launcher.ps1; re-extract the package"
    exit 1
}

$preflight = Join-Path $PSScriptRoot 'preflight-windows.ps1'
if (Test-Path $preflight) {
    & $preflight -DataDir $DataDir
    if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {
        Write-Host "preflight failed (exit $LASTEXITCODE); stopping before the install"
        exit $LASTEXITCODE
    }
}

if ($Vendor) { & $exe --data-dir $DataDir init --vendor $Vendor }

& $exe --data-dir $DataDir session start
if ($LASTEXITCODE -ne 0) {
    Write-Host "session start failed (exit $LASTEXITCODE); not opening serapis-shell.exe"
    exit $LASTEXITCODE
}

$readyDeadline = (Get-Date).AddSeconds(120)
do {
    Start-Sleep -Seconds 2
    $statusJson = (& $exe --data-dir $DataDir status --json | Out-String).Trim()
    $statusExit = $LASTEXITCODE
    if ($statusExit -ne 0) {
        Write-Host "status failed (exit $statusExit); not opening serapis-shell.exe"
        Write-Host "the session may still be running; stop it with: serapis.exe --data-dir $DataDir session stop"
        exit $statusExit
    }
    try {
        $state = ($statusJson | ConvertFrom-Json).state
    } catch {
        Write-Host "cannot parse status JSON ($statusJson); not opening serapis-shell.exe"
        Write-Host "the session may still be running; stop it with: serapis.exe --data-dir $DataDir session stop"
        exit 1
    }
} while (($state -notin @('ready', 'failed', 'stopped', 'shutting_down')) -and ((Get-Date) -lt $readyDeadline))
if ($state -ne 'ready') {
    Write-Host "session did not reach ready (state: $state, status: $statusJson); not opening serapis-shell.exe"
    Write-Host "the session may still be running; stop it with: serapis.exe --data-dir $DataDir session stop"
    exit 1
}

& $shell --data-dir $DataDir
exit $LASTEXITCODE
