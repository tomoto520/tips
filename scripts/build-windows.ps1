# Build tips-app (GPUI 0.3.0) on Windows.
#
# Prerequisites:
#   - Rust stable >= 1.100 (rustup default stable; gpui 0.3.0 uses APIs
#     stabilized after 1.96, verified with 1.100.1 on Linux)
#   - Visual Studio 2022 Build Tools with the "Desktop development with C++"
#     workload (MSVC linker + Windows SDK 10.0.19041+)
#   - WebView2 not required; SQLite is bundled via rusqlite `bundled`
#
# Usage:
#   pwsh -File scripts\build-windows.ps1 [-Debug]
param(
    [switch]$DebugMode
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$CargoArgs = @("build", "-p", "tips-app")
if (-not $DebugMode) {
    $CargoArgs += "--release"
}

Write-Host "==> cargo $($CargoArgs -join ' ')"
& cargo @CargoArgs
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$Profile = if ($DebugMode) { "debug" } else { "release" }
$Exe = Join-Path $Root "target\$Profile\tips-app.exe"
Write-Host "Built: $Exe"
