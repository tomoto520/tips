# Real rc.exe launcher used by scripts/win-rc-launcher.cmd (RC_x86_64-pc-windows-msvc).
#
# Started by embed-resource 3.0.12 from gpui 0.3.0's build.rs with the exact
# arguments embed-resource would have passed to rc.exe:
#   rc.exe /fo <OUT_DIR>\gpui.lib /I <OUT_DIR> /I resources\windows resources\windows\gpui.rc
#
# This script:
#   1. Locates Visual Studio Build Tools + Windows SDK (no hard-coded paths).
#   2. Imports the x64 environment (vcvars64.bat) or builds INCLUDE from
#      MSVC + Windows SDK headers itself.
#   3. Picks the newest x64 rc.exe (x86 only as a last-resort fallback).
#   4. Runs it with stdout/stderr/exit code preserved. On failure it prints the
#      exact rc.exe path, INCLUDE, command line and rc.exe's own stderr so the
#      panic in gpui/build.rs no longer hides the real diagnostic.
#
# Compatible with Windows PowerShell 5.1 and PowerShell 7+.

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'windows-env.ps1')

function Write-TipsStderr {
    param([string]$Text)
    [Console]::Error.WriteLine($Text)
}

$rcArgs = @($args | ForEach-Object { [string]$_ })

try {
    $toolchain = Resolve-TipsWindowsToolchain
} catch {
    Write-TipsStderr ("TIPS-WIN-RC: 解析 Visual Studio / Windows SDK 环境失败: " + $_.Exception.Message)
    foreach ($line in @(Get-TipsWindowsGuidanceLines)) { Write-TipsStderr $line }
    exit 1
}

if (-not $toolchain.RcPath) {
    Write-TipsStderr 'TIPS-WIN-RC: 找不到可用的 rc.exe。'
    foreach ($warning in @($toolchain.Warnings)) {
        if ($warning) { Write-TipsStderr ("TIPS-WIN-RC: " + $warning) }
    }
    foreach ($line in @(Get-TipsWindowsGuidanceLines)) { Write-TipsStderr $line }
    exit 1
}

if ($toolchain.RcArch -eq 'x86') {
    Write-TipsStderr ("TIPS-WIN-RC: 警告：未找到 x64 rc.exe，回退使用 x86 版本: " + $toolchain.RcPath)
}

$workingDir = (Get-Location).Path
$run = Invoke-TipsRcExe -RcPath $toolchain.RcPath -Arguments $rcArgs -WorkingDirectory $workingDir

if ($run.Error) {
    Write-TipsStderr ("TIPS-WIN-RC: 启动 rc.exe 失败: " + $run.Error)
    Write-TipsStderr ("  rc.exe: " + $toolchain.RcPath + " (来源: " + $toolchain.RcSource + ")")
    Write-TipsStderr ("  命令: `"" + $toolchain.RcPath + "`" " + $run.ArgumentLine)
    exit 1
}

if ($run.StdOut) { [Console]::Out.Write($run.StdOut) }
if ($run.StdErr) { [Console]::Error.Write($run.StdErr) }

if ($run.ExitCode -ne 0) {
    Write-TipsStderr ''
    Write-TipsStderr ("TIPS-WIN-RC: rc.exe 退出码 " + $run.ExitCode)
    Write-TipsStderr ("  rc.exe: " + $toolchain.RcPath + " (来源: " + $toolchain.RcSource + ")")
    Write-TipsStderr ("  INCLUDE: " + $toolchain.Include)
    Write-TipsStderr ("  命令: `"" + $toolchain.RcPath + "`" " + $run.ArgumentLine)
    Write-TipsStderr '  请运行并回传诊断输出: just doctor-windows'
}

exit $run.ExitCode
