# Serapis launcher compatibility wrapper (unsigned).
# Sets the runtime paths, optionally runs `serapis init --vendor` for first-run image
# onboarding, and opens the GUI launcher. Preflight, Start/Stop, and readiness polling
# are handled inside serapis-shell.exe.
#
#   powershell -ExecutionPolicy Bypass -File launcher.ps1 [-DataDir <path>] [-Vendor <image-dir>]
#
# Pass -Vendor <dir> once when the data directory has no image yet. Later runs skip init.

param(
    [string]$DataDir = (Join-Path $PSScriptRoot 'data'),
    [string]$Vendor
)

$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'serapis.exe'
$shell = Join-Path $PSScriptRoot 'serapis-shell.exe'
$env:SERAPIS_CROSVM = Join-Path $PSScriptRoot 'crosvm.exe'
$env:SERAPIS_SUPERVISOR = Join-Path $PSScriptRoot 'serapis-supervisor.exe'

Write-Host "Serapis launcher - data dir $DataDir"
$DataDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($DataDir)

if (-not (Test-Path -LiteralPath $shell -PathType Leaf)) {
    Write-Host "serapis-shell.exe is missing beside launcher.ps1; re-extract the package"
    exit 1
}

if ($Vendor) {
    & $exe --data-dir $DataDir init --vendor $Vendor
    if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {
        Write-Host "serapis init failed (exit $LASTEXITCODE); not opening the launcher"
        exit $LASTEXITCODE
    }
}

& $shell --data-dir $DataDir
exit $LASTEXITCODE
