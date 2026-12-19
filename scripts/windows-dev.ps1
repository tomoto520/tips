# Windows native development wrapper for Tips (GPUI 0.3.0).
#
# Why this exists:
#   gpui 0.3.0 enables the default `windows-manifest` feature. Its build.rs
#   calls embed-resource to compile resources/windows/gpui.rc with rc.exe.
#   Running `cargo run` from a plain PowerShell/cmd usually has no VS x64
#   environment (rc.exe missing from PATH, or only the x86/ARM64 SDK is
#   found), so gpui panics with:
#     Failed("RC.EXE failed to compile specified resource file")
#
# What it does:
#   1. Locate VS 2022 Build Tools via vswhere.exe.
#   2. Import the x64 environment from VC\Auxiliary\Build\vcvars64.bat.
#   3. Verify `where.exe rc.exe` resolves to an x64 rc.exe and export RC so
#      embed-resource uses that exact compiler. Fail early with copyable
#      setup instructions when rc.exe is missing or non-x64.
#   4. Run the cargo command passed on the command line.
#
# Usage (from the repository root):
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo run -p tips-app
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo build -p tips-app
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo test --workspace
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --check-only
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --help
#
# With `just` installed:
#   just run-windows
#   just build-windows
#   just check-windows
#
# No param() block on purpose: tokens such as `-p` must reach cargo untouched
# (a param block would make PowerShell try to bind `-p` as a script parameter).
# Compatible with Windows PowerShell 5.1 and PowerShell 7+.

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
if ($Root) {
    Set-Location -LiteralPath $Root
}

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
  just build-windows

说明:
  不带参数时默认执行: cargo run -p tips-app
  --check-only 只做 VS 2022 x64 环境与 rc.exe 预检，不执行 cargo。
  脚本会通过 vswhere.exe 定位 VS 2022 Build Tools，调用 vcvars64.bat 初始化 x64 环境，
  校验 where.exe rc.exe 指向 x64，并将 x64 路径写入 RC 供 gpui/embed-resource 使用。
'@
}

function Show-PreflightGuidance {
    param([string]$Reason)

    Write-Host ""
    Write-Host "ERROR: $Reason" -ForegroundColor Red
    Write-Host ""
    Write-Host "原因：gpui 0.3.0 默认启用 windows-manifest，其 build.rs 会通过 embed-resource 调用 rc.exe 编译"
    Write-Host "      resources/windows/gpui.rc。若未初始化 VS 2022 x64 环境，rc.exe 不在 PATH 或仅命中 x86 SDK，"
    Write-Host '      就会在 build.rs 中报 Failed("RC.EXE failed to compile specified resource file")。'
    Write-Host ""
    Write-Host "修复步骤（任选其一，复制到 PowerShell 执行）："
    Write-Host ""
    Write-Host "  [A] 使用本项目包装脚本（自动 vswhere -> vcvars64.bat -> 校验 x64 rc.exe -> 执行 cargo）："
    Write-Host "      powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo run -p tips-app"
    Write-Host "      powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 cargo build -p tips-app"
    Write-Host "      powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --check-only"
    Write-Host ""
    Write-Host "  [B] 安装/修复 Visual Studio 2022 Build Tools 组件（一次修复后可直接 cargo run）："
    Write-Host "      1. 打开 Visual Studio Installer -> Build Tools 2022 -> 修改"
    Write-Host "      2. 勾选「使用 C++ 的桌面开发」(Desktop development with C++)，并确保包含："
    Write-Host "         - MSVC v143 - VS 2022 C++ x64/x86 生成工具 (Microsoft.VisualStudio.Component.VC.Tools.x86.x64)"
    Write-Host "         - Windows 10/11 SDK，以及 Windows SDK for Desktop C++ x64/x86 组件（提供 x64\rc.exe）"
    Write-Host "      3. 安装完成后关闭并重新打开终端，再执行："
    Write-Host "         powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-dev.ps1 --check-only"
    Write-Host "         where.exe rc.exe"
    Write-Host "         应看到 ...\Windows Kits\10\bin\<版本>\x64\rc.exe"
    Write-Host ""
    Write-Host "  [C] 不改安装，改从开始菜单打开 x64 Native Tools 命令行："
    Write-Host '      开始菜单搜索并打开 "x64 Native Tools Command Prompt for VS 2022"，进入仓库目录执行：'
    Write-Host "      where.exe rc.exe"
    Write-Host "      cargo run -p tips-app"
    Write-Host ""
    Write-Host "  [D] 尚未安装 VS 2022 Build Tools 时，可先执行："
    Write-Host '      winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"'
    Write-Host ""
}

function Get-VsWherePath {
    $candidates = @()
    $pf86 = [Environment]::GetEnvironmentVariable('ProgramFiles(x86)')
    if ($pf86) {
        $candidates += (Join-Path $pf86 'Microsoft Visual Studio\Installer\vswhere.exe')
    }
    $pf = [Environment]::GetEnvironmentVariable('ProgramFiles')
    if ($pf) {
        $candidates += (Join-Path $pf 'Microsoft Visual Studio\Installer\vswhere.exe')
    }
    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate) {
            return $candidate
        }
    }
    $cmd = Get-Command 'vswhere.exe' -ErrorAction SilentlyContinue
    if ($cmd -and $cmd.Source) {
        return $cmd.Source
    }
    return $null
}

function Get-WhereExePath {
    $systemRoot = [Environment]::GetEnvironmentVariable('SystemRoot')
    if ($systemRoot) {
        $candidate = Join-Path $systemRoot 'System32\where.exe'
        if (Test-Path -LiteralPath $candidate) {
            return $candidate
        }
    }
    return 'where.exe'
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

# --- 1. Locate VS 2022 Build Tools via vswhere.exe -------------------------
$vswhere = Get-VsWherePath
if (-not $vswhere) {
    Show-PreflightGuidance '未找到 vswhere.exe（Visual Studio Installer 未安装），无法定位 Visual Studio 2022 Build Tools。'
    exit 1
}
Write-Host "==> vswhere: $vswhere"

$prevEap = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
try {
    $vsInstallRaw = @(& $vswhere -latest -products '*' -version '[17.0,18.0)' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null)
    $anyVsRaw = @(& $vswhere -latest -products '*' -version '[17.0,18.0)' -property installationPath 2>$null)
} finally {
    $ErrorActionPreference = $prevEap
}

$vsInstalls = @($vsInstallRaw | ForEach-Object { ("$_").Trim() } | Where-Object { $_ -ne '' })
$anyVsInstalls = @($anyVsRaw | ForEach-Object { ("$_").Trim() } | Where-Object { $_ -ne '' })

if ($vsInstalls.Count -eq 0) {
    if ($anyVsInstalls.Count -gt 0) {
        Show-PreflightGuidance "找到 Visual Studio 2022 ($($anyVsInstalls[0]))，但缺少 C++ x64/x86 生成工具组件 (Microsoft.VisualStudio.Component.VC.Tools.x86.x64)。"
    } else {
        Show-PreflightGuidance '未找到 Visual Studio 2022 Build Tools（版本 17.x）。'
    }
    exit 1
}

$vsPath = $vsInstalls[0]
Write-Host "==> Visual Studio 2022: $vsPath"

$vcvars = Join-Path $vsPath 'VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path -LiteralPath $vcvars)) {
    Show-PreflightGuidance "Visual Studio 2022 已找到，但缺少 vcvars64.bat: $vcvars（请修复 Build Tools 的 C++ x64/x86 组件）。"
    exit 1
}

# --- 2. Import x64 environment from vcvars64.bat ---------------------------
Write-Host "==> Importing x64 environment via vcvars64.bat"
$prevEap = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
try {
    $envLines = @(& cmd.exe /d /s /c 'call' $vcvars '>nul' '&&' 'set')
    $vcvarsExit = $LASTEXITCODE
} finally {
    $ErrorActionPreference = $prevEap
}

if ($null -eq $vcvarsExit) {
    $vcvarsExit = 0
}
if ($vcvarsExit -ne 0) {
    Show-PreflightGuidance "vcvars64.bat 初始化失败（退出码 $vcvarsExit）。请修复 Visual Studio 2022 Build Tools 的 C++ x64/x86 组件。"
    exit 1
}

$imported = 0
foreach ($line in $envLines) {
    if (("$line") -match '^([A-Za-z_][A-Za-z0-9_()]*)=(.*)$') {
        [Environment]::SetEnvironmentVariable($matches[1], $matches[2], 'Process')
        $imported++
    }
}
if ($imported -eq 0) {
    Show-PreflightGuidance 'vcvars64.bat 已执行，但没有导出任何环境变量（环境初始化异常）。'
    exit 1
}

$targetArch = [Environment]::GetEnvironmentVariable('VSCMD_ARG_TGT_ARCH')
Write-Host "==> VSCMD_ARG_TGT_ARCH: $targetArch"
if ($targetArch -and ($targetArch -ne 'x64')) {
    Show-PreflightGuidance "vcvars64.bat 初始化后的目标架构是 $targetArch，而不是 x64。"
    exit 1
}

# --- 3. Verify x64 rc.exe via where.exe ------------------------------------
$whereExe = Get-WhereExePath
$prevEap = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
try {
    $whereRaw = @(& $whereExe rc.exe 2>$null)
} catch {
    $whereRaw = @()
} finally {
    $ErrorActionPreference = $prevEap
}

$rcCandidates = @($whereRaw | ForEach-Object { ("$_").Trim().Trim('"') } | Where-Object { $_ -ne '' -and $_ -notmatch '^INFO:' })

$rcX64 = $null
foreach ($candidate in $rcCandidates) {
    if ($candidate -match '[\\/]x64[\\/]rc\.exe$') {
        $rcX64 = $candidate
        break
    }
}

if (-not $rcX64) {
    if ($rcCandidates.Count -eq 0) {
        Show-PreflightGuidance 'where.exe rc.exe 没有找到 rc.exe。'
    } else {
        Show-PreflightGuidance "where.exe rc.exe 只返回了非 x64 路径：$($rcCandidates -join '; ')"
    }
    exit 1
}

if ($rcCandidates[0] -ne $rcX64) {
    Write-Host "WARN: where.exe rc.exe 的第一个结果不是 x64，将显式使用 x64 路径。" -ForegroundColor Yellow
}

Write-Host "==> where.exe rc.exe:"
foreach ($candidate in $rcCandidates) {
    Write-Host "    $candidate"
}
Write-Host "==> Using x64 rc.exe: $rcX64"

# Pin rc.exe for embed-resource (it checks RC_$TARGET / RC and falls back to PATH).
[Environment]::SetEnvironmentVariable('RC', $rcX64, 'Process')
[Environment]::SetEnvironmentVariable('RC_x86_64-pc-windows-msvc', $rcX64, 'Process')
[Environment]::SetEnvironmentVariable('RC_x86_64_pc_windows_msvc', $rcX64, 'Process')
Write-Host "==> RC=$($env:RC)"

if ($checkOnly) {
    Write-Host '==> Preflight OK (check-only); environment is ready for gpui/embed-resource.'
    exit 0
}

# --- 4. Run the requested cargo command ------------------------------------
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
