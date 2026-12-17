# Run tips-app on Windows with the M0 verification report + peer window.
#
# Usage:
#   pwsh -File scripts\run-windows.ps1 [-Release] [-Locale zh-CN] [-NoBuild]
param(
    [switch]$Release,
    [string]$Locale = "zh-CN",
    [switch]$NoBuild
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

if (-not $NoBuild) {
    if ($Release) {
        & (Join-Path $PSScriptRoot "build-windows.ps1")
    } else {
        & (Join-Path $PSScriptRoot "build-windows.ps1") -DebugMode
    }
}

$Profile = if ($Release) { "release" } else { "debug" }
$Exe = Join-Path $Root "target\$Profile\tips-app.exe"
$Out = Join-Path $Root "m0-output\windows"
New-Item -ItemType Directory -Force -Path $Out | Out-Null

$AppArgs = @(
    "--data-dir", (Join-Path $Out "data"),
    "--report", (Join-Path $Out "report.json"),
    "--locale", $Locale,
    "--peer-window"
)

Write-Host "==> $Exe $($AppArgs -join ' ')"
& $Exe @AppArgs
