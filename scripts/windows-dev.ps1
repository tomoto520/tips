# Windows native development wrapper for Tips (GPUI 0.3.0).
#
# NOTE: A plain `cargo run` in Windows PowerShell/CMD now works on its own:
#   .cargo/config.toml sets RC_x86_64-pc-windows-msvc / RC_x86_64_pc_windows_msvc
#   (embed-resource 3.0.12 priority: RC_<TARGET> > RC_<TARGET with _> > RC >
#   Windows SDK registry/PATH; force=true) to scripts/win-rc-launcher.cmd, which
#   first uses a valid $env:RC, then locates Windows SDK rc.exe (including
#   custom A:\Apps installs), keeps/completes INCLUDE, and runs candidates in
#   priority order with stdout/stderr/exit code and TIPS-RC-ERROR diagnostics.
# This wrapper remains for explicit preflight and x64 environment setup.
#
# Usage (from any directory):
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo run -p tips-app
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo build -p tips-app
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo test --workspace
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --check-only
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --help
#
# Diagnostics (recommended when plain `cargo run` still fails):
#   just doctor-windows
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-doctor.ps1
#
# With `just` installed:
#   just run-windows / build-windows / check-windows / test-windows / doctor-windows
#
# No param() block on purpose: tokens such as `-p` must reach cargo untouched
# (a param block would make PowerShell try to bind `-p` as a script parameter).
# Compatible with Windows PowerShell 5.1 and PowerShell 7+.

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
if ($Root) {
    Set-Location -LiteralPath $Root
}
. (Join-Path $PSScriptRoot 'windows-env.ps1')

function Show-Usage {
    Write-Host @'
用法:
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 <cargo 命令及参数...>
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --check-only
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --help

示例:
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo run -p tips-app
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo build -p tips-app
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo test --workspace
  just run-windows
  just doctor-windows

说明:
  普通 PowerShell/CMD 中直接执行 cargo run 现在已可用（仓库 .cargo/config.toml 会自动
  通过 scripts\win-rc-launcher.cmd 探测 VS Build Tools / Windows SDK 并调用 x64 rc.exe）。
  本包装脚本保留用于显式预检与初始化 x64 环境；不带参数时默认执行: cargo run -p tips-app。
  --check-only 只做 VS Build Tools x64 环境与 rc.exe 预检，不执行 cargo。
  若直接 cargo run 仍失败，请运行 just doctor-windows（或 scripts\windows-doctor.ps1）并回传输出。
'@
}

function Show-PreflightGuidance {
    param([string]$Reason)

    Write-Host ""
    if ($Reason) {
        Write-Host "ERROR: $Reason" -ForegroundColor Red
        Write-Host ""
    }
    foreach ($line in @(Get-TipsWindowsGuidanceLines)) {
        Write-Host $line
    }
}

$rawArgs = @($args | ForEach-Object { [string]$_ })

if ($rawArgs.Count -gt 0 -and $rawArgs[0] -in @('--help', '-h', '/?', '-?')) {
    Show-Usage
    exit 0
}

$checkOnly = $false
if ($rawArgs.Count -gt 0 -and $rawArgs[0] -in @('--check-only', '-CheckOnly')) {
    $checkOnly = $true
    if ($rawArgs.Count -gt 1) {
        $rawArgs = @($rawArgs[1..($rawArgs.Count - 1)])
    } else {
        $rawArgs = @()
    }
}

$cargoArgs = @($rawArgs)
if (-not $checkOnly -and $cargoArgs.Count -eq 0) {
    $cargoArgs = @('cargo', 'run', '-p', 'tips-app')
}

Write-Host "==> Tips Windows dev environment preflight"

$toolchain = $null
try {
    $toolchain = Resolve-TipsWindowsToolchain
} catch {
    Show-PreflightGuidance ("解析 Visual Studio / Windows SDK 环境失败: " + $_.Exception.Message)
    exit 1
}

if ($toolchain.VsWhere) {
    Write-Host "==> vswhere: $($toolchain.VsWhere)"
} else {
    Write-Host "==> vswhere: (未找到；将回退到注册表/环境/PATH 探测)"
}
foreach ($candidate in @($toolchain.VsCandidates)) {
    Write-Host ("==> VS 候选: $($candidate.Path) [来源: $($candidate.Source), vcvars64=$($candidate.HasVcVars64)]")
}

if (-not $toolchain.Vs) {
    if (@($toolchain.VsCandidates).Count -gt 0) {
        Write-Host 'WARN: 找到候选 Visual Studio 目录，但缺少 VC\Auxiliary\Build\vcvars64.bat；将不导入 vcvars64，继续使用已有的 $env:RC / 自定义 SDK rc.exe。' -ForegroundColor Yellow
    } else {
        Write-Host 'WARN: 未找到 Visual Studio Build Tools 2022/2026（vswhere 与注册表均未返回可用实例）；将使用已有的 $env:RC / 自定义 SDK rc.exe。' -ForegroundColor Yellow
    }
} else {
    Write-Host "==> Visual Studio: $($toolchain.Vs.Path) [来源: $($toolchain.Vs.Source)]"
    Write-Host "==> vcvars64.bat: $($toolchain.VcVarsPath)"
    if ($toolchain.VcVarsResult) {
        if (-not $toolchain.VcVarsResult.Ok) {
            Write-Host ("WARN: vcvars64.bat 初始化失败（退出码 $($toolchain.VcVarsResult.ExitCode): $($toolchain.VcVarsResult.Reason)）；继续使用已有的 $env:RC / 自定义 SDK rc.exe。") -ForegroundColor Yellow
        } else {
            Write-Host "==> vcvars64 导入环境变量数量: $($toolchain.VcVarsResult.Imported)"
        }
    }
}

$targetArch = Get-TipsEnvVar 'VSCMD_ARG_TGT_ARCH'
if ($targetArch) {
    Write-Host "==> VSCMD_ARG_TGT_ARCH: $targetArch"
    if ($targetArch -ne 'x64') {
        Show-PreflightGuidance "vcvars64.bat 初始化后的目标架构是 $targetArch，而不是 x64。"
        exit 1
    }
}

Write-Host ("==> env:RC: " + [string]$toolchain.EnvRcPath + " (存在=" + [string]$toolchain.EnvRcExists + ", 指向自身=" + [string]$toolchain.EnvRcIsSelf + ")")
if (@($toolchain.RejectedCandidates).Count -gt 0) {
    Write-Host "==> 被拒绝的 rc.exe 候选:"
    foreach ($rejected in @($toolchain.RejectedCandidates)) {
        Write-Host ("    $($rejected.Path) [来源: $($rejected.Source)] $($rejected.Reason)")
    }
}

if (-not $toolchain.RcPath) {
    $hint = ''
    if (@($toolchain.RcCandidates).Count -gt 0) {
        $paths = @($toolchain.RcCandidates | ForEach-Object { $_.Path + ' (' + $_.Arch + ')' })
        $hint = '候选 rc.exe 均不可用: ' + ($paths -join '; ')
    } else {
        $hint = '未在 $env:RC、TIPS_RC_PATH、TIPS_WIN_SDK_ROOT、自定义 <Apps> SDK 根、INCLUDE、WindowsSdkDir、Windows SDK 注册表 (KitsRoot10/KitsRoot81/KitsRoot)、vcvars64 环境或 PATH 中找到 rc.exe。'
    }
    Show-PreflightGuidance ("找不到可用的 rc.exe: " + $hint)
    exit 1
}

if ($toolchain.RcArch -eq 'x86') {
    Write-Host "WARN: 未找到 x64 rc.exe，回退使用 x86 版本。" -ForegroundColor Yellow
}

Write-Host "==> rc.exe 候选:"
foreach ($candidate in @($toolchain.RcCandidates)) {
    Write-Host ("    $($candidate.Path) [来源: $($candidate.Source), 架构: $($candidate.Arch), SDK: $($candidate.SdkVersion)]")
}
Write-Host "==> Using rc.exe: $($toolchain.RcPath)"
Write-Host "==> INCLUDE: $($toolchain.Include)"
foreach ($warning in @($toolchain.Warnings)) {
    if ($warning) { Write-Host "WARN: $warning" -ForegroundColor Yellow }
}

# Pin rc.exe for embed-resource (it checks RC_$TARGET > RC_${TARGET//-/_} > RC > registry/PATH).
# Note: .cargo/config.toml points the target-specific RC variables at
# scripts\win-rc-launcher.cmd with force=true, so Cargo will still route
# through the launcher; the launcher then adopts this RC value as its first
# candidate.
[Environment]::SetEnvironmentVariable('RC', $toolchain.RcPath, 'Process')
[Environment]::SetEnvironmentVariable('RC_x86_64-pc-windows-msvc', $toolchain.RcPath, 'Process')
[Environment]::SetEnvironmentVariable('RC_x86_64_pc_windows_msvc', $toolchain.RcPath, 'Process')
Write-Host "==> RC=$($env:RC)"

if ($checkOnly) {
    Write-Host '==> Preflight OK (check-only); environment is ready for gpui/embed-resource.'
    exit 0
}

# --- Run the requested cargo command --------------------------------------
$exe = $cargoArgs[0]
$rest = @()
if ($cargoArgs.Count -gt 1) {
    $rest = @($cargoArgs[1..($cargoArgs.Count - 1)])
}

$cmdInfo = Get-Command $exe -ErrorAction SilentlyContinue
if (-not $cmdInfo) {
    Write-Host "ERROR: 找不到命令 '$exe'。请确认已安装 Rust (rustup) 且 cargo 在 PATH 中。" -ForegroundColor Red
    exit 1
}

Write-Host ("==> " + ($cargoArgs -join ' '))
try {
    & $exe @rest
    $exitCode = $LASTEXITCODE
} catch {
    Write-Host "ERROR: 执行命令失败: $($_.Exception.Message)" -ForegroundColor Red
    exit 1
}
if ($null -eq $exitCode) {
    $exitCode = 0
}
exit $exitCode
