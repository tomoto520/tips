# Diagnostics for the gpui/embed-resource rc.exe failure on Windows.
#
# Usage:
#   just doctor-windows
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-doctor.ps1
#
# Prints:
#   - the repository .cargo/config.toml RC hook and current RC* env values
#   - $env:RC value, Test-Path result, whether it points to our own launcher and
#     whether it was adopted (missing RC targets are called out explicitly)
#   - every Visual Studio / Windows SDK rc.exe candidate found, plus rejected
#     candidates (missing files, recursion guards)
#   - the final rc.exe path, its source, SDK version, actual rc version, INCLUDE
#   - the exact commands embed-resource 3.0.12 would run for gpui.rc, including
#     each attempt's full command line, stdout, stderr and exit code
#   - an end-to-end re-run through scripts\win-rc-launcher.cmd on Windows
#   - the most recent launcher log (target\win-rc-last.log)
#
# Everything printed here can be copied back for troubleshooting.
# Compatible with Windows PowerShell 5.1 and PowerShell 7+.

$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
if ($Root) {
    Set-Location -LiteralPath $Root
}
. (Join-Path $PSScriptRoot 'windows-env.ps1')

function Write-TipsSection {
    param([string]$Title)
    Write-Host ''
    Write-Host ("==> " + $Title)
}

function Write-TipsOutputBlock {
    param([string]$Label, [string]$Text)
    if ([string]::IsNullOrEmpty($Text)) {
        Write-Host ("  " + $Label + ": (空)")
        return
    }
    Write-Host ("  " + $Label + ":")
    foreach ($line in @(Split-TipsTextLines $Text)) {
        Write-Host ("    " + $line)
    }
}

function Find-TipsGpuiWindowsDir {
    $roots = @()
    $cargoHome = Get-TipsEnvVar 'CARGO_HOME'
    if ($cargoHome) { $roots += $cargoHome }
    $userProfile = Get-TipsEnvVar 'USERPROFILE'
    if ($userProfile) { $roots += (Join-Path $userProfile '.cargo') }
    $homeDir = Get-TipsEnvVar 'HOME'
    if ($homeDir) { $roots += (Join-Path $homeDir '.cargo') }
    $seen = @{}
    foreach ($root in $roots) {
        if ([string]::IsNullOrWhiteSpace($root)) { continue }
        $key = $root.Trim().TrimEnd('\', '/').ToLowerInvariant()
        if ($seen.ContainsKey($key)) { continue }
        $seen[$key] = $true
        $registrySrc = Join-TipsWinPath $root 'registry\src'
        if (-not (Test-TipsDirectory $registrySrc)) { continue }
        try {
            foreach ($srcDir in @(Get-ChildItem -LiteralPath $registrySrc -Directory -ErrorAction SilentlyContinue)) {
                $gpuiWindows = Join-TipsWinPath $srcDir.FullName 'gpui-0.3.0\resources\windows'
                if (Test-TipsFile (Join-Path $gpuiWindows 'gpui.rc')) {
                    return $gpuiWindows
                }
            }
        } catch { }
    }
    return $null
}

Write-Host '==> Tips Windows rc.exe doctor'
Write-Host ("PowerShell: " + $PSVersionTable.PSVersion.ToString())
Write-Host ("OS: " + [Environment]::OSVersion.VersionString)
Write-Host ("仓库根目录: " + $Root)
Write-Host ("当前目录: " + (Get-Location).Path)
Write-Host ("TARGET=" + [string](Get-TipsEnvVar 'TARGET') + "  HOST=" + [string](Get-TipsEnvVar 'HOST'))

Write-TipsSection '.cargo/config.toml [env] 与当前进程 RC* 环境变量'
$configPath = Join-TipsWinPath $Root '.cargo\config.toml'
if (Test-TipsFile $configPath) {
    Write-Host ("配置文件: " + $configPath)
    foreach ($line in @(Get-Content -LiteralPath $configPath)) {
        if ($line -match '^\s*"?(RC[^"=\s]*)"?\s*=' -or $line -match '^\s*\[env\]') {
            Write-Host ("  " + $line.Trim())
        }
    }
} else {
    Write-Host ("未找到: " + $configPath)
}
foreach ($name in @('RC_x86_64-pc-windows-msvc', 'RC_x86_64_pc_windows_msvc', 'RC')) {
    $value = Get-TipsEnvVar $name
    if ($null -eq $value) { $value = '(未设置)' }
    Write-Host ("  " + $name + " = " + $value)
}
Write-Host '  说明: 普通 cargo run 时 Cargo 会用 .cargo/config.toml（force=true）的绝对路径覆盖 RC_x86_64-pc-windows-msvc；启动器会优先读取此处的通用 RC。'

Write-TipsSection '$env:RC / TIPS_RC_PATH / TIPS_WIN_SDK_ROOT 检查'
$envRcRaw = Get-TipsEnvVar 'RC'
$envRcPath = ''
$envRcTestPath = $false
$envRcIsSelf = $false
$envRcIsFile = $false
if (-not [string]::IsNullOrWhiteSpace($envRcRaw)) {
    $envRcPath = ([string]$envRcRaw).Trim().Trim('"')
    try { $envRcTestPath = (Test-Path -LiteralPath $envRcPath) } catch { $envRcTestPath = $false }
    $envRcIsSelf = Test-TipsIsOwnLauncherPath $envRcPath
    $envRcIsFile = Test-TipsFile $envRcPath
    Write-Host ("env:RC = " + $envRcPath)
    Write-Host ("Test-Path `$env:RC = " + [string]$envRcTestPath)
    Write-Host ("  IsFile = " + [string]$envRcIsFile + "  PointsToOwnLauncher = " + [string]$envRcIsSelf)
    if ($envRcIsSelf) {
        Write-Host ("  [忽略] env:RC 指向启动器脚本自身，已因防递归保护而忽略: " + $envRcPath) -ForegroundColor Yellow
    } elseif (-not $envRcTestPath) {
        Write-Host ("  [不存在] env:RC 指向的文件不存在: " + $envRcPath) -ForegroundColor Red
    } elseif (-not $envRcIsFile) {
        Write-Host ("  [无效] env:RC 指向的不是文件: " + $envRcPath) -ForegroundColor Red
    } else {
        Write-Host ("  rc 版本: " + (Get-TipsRcVersionText $envRcPath))
    }
} else {
    Write-Host 'env:RC = (未设置)'
    Write-Host 'Test-Path $env:RC = False'
}
$tipsRcPath = Get-TipsEnvVar 'TIPS_RC_PATH'
if ([string]::IsNullOrWhiteSpace($tipsRcPath)) {
    Write-Host 'TIPS_RC_PATH = (未设置)'
} else {
    Write-Host ("TIPS_RC_PATH = " + $tipsRcPath + "  Test-Path=" + [string](Test-TipsFile $tipsRcPath))
}
$tipsSdkRoot = Get-TipsEnvVar 'TIPS_WIN_SDK_ROOT'
if ([string]::IsNullOrWhiteSpace($tipsSdkRoot)) {
    Write-Host 'TIPS_WIN_SDK_ROOT = (未设置)'
} else {
    Write-Host ("TIPS_WIN_SDK_ROOT = " + $tipsSdkRoot + "  Test-Path=" + [string](Test-TipsDirectory $tipsSdkRoot))
}
$appsOverride = Get-TipsEnvVar 'TIPS_APPS_ROOT'
if (-not [string]::IsNullOrWhiteSpace($appsOverride)) {
    Write-Host ("TIPS_APPS_ROOT = " + $appsOverride)
}
Write-Host ("自定义 <Apps> SDK 根: " + (@(Get-TipsCustomSdkRoots) -join '; '))

Write-TipsSection '解析 Visual Studio Build Tools 与 Windows SDK'
$toolchain = $null
try {
    $toolchain = Resolve-TipsWindowsToolchain
} catch {
    Write-Host ("ERROR: 解析失败: " + $_.Exception.Message) -ForegroundColor Red
    foreach ($line in @(Get-TipsWindowsGuidanceLines)) { Write-Host $line }
    exit 1
}

$vswhereLabel = '(未找到)'
if ($toolchain.VsWhere) { $vswhereLabel = [string]$toolchain.VsWhere }
Write-Host ("vswhere: " + $vswhereLabel)
Write-Host 'Visual Studio / Build Tools 候选（按探测优先级）:'
if (@($toolchain.VsCandidates).Count -eq 0) {
    Write-Host '  (无候选)'
} else {
    foreach ($candidate in @($toolchain.VsCandidates)) {
        Write-Host ("  - " + $candidate.Path + "  [来源: " + $candidate.Source + "]  vcvars64=" + $candidate.HasVcVars64)
    }
}
if ($toolchain.Vs) {
    Write-Host ("选中的 VS: " + $toolchain.Vs.Path + "  [来源: " + $toolchain.Vs.Source + "]")
    Write-Host ("vcvars64.bat: " + $toolchain.VcVarsPath)
    if ($toolchain.VcVarsResult) {
        Write-Host ("vcvars64 导入: Ok=" + $toolchain.VcVarsResult.Ok + "  ExitCode=" + $toolchain.VcVarsResult.ExitCode + "  Imported=" + $toolchain.VcVarsResult.Imported)
        if ($toolchain.VcVarsResult.Reason) {
            Write-Host ("  Reason: " + $toolchain.VcVarsResult.Reason)
        }
    }
} else {
    Write-Host '选中的 VS: (无可用 vcvars64.bat 的 Visual Studio Build Tools；可使用已有的 $env:RC 或自定义 SDK)'
}

Write-TipsSection 'rc.exe 候选（TIPS_RC_PATH/$env:RC/TIPS_WIN_SDK_ROOT/<Apps>/INCLUDE/WindowsSdkDir/注册表/PATH）'
if (@($toolchain.RcCandidates).Count -eq 0) {
    Write-Host '  (无候选)'
} else {
    foreach ($candidate in @($toolchain.RcCandidates)) {
        $sdkInfo = ''
        if ($candidate.SdkRoot) {
            $sdkInfo = '  SDK=' + $candidate.SdkRoot
            if ($candidate.SdkVersion) { $sdkInfo += ' ' + $candidate.SdkVersion }
        }
        $versionInfo = Get-TipsRcVersionText $candidate.Path
        if ($versionInfo) { $sdkInfo += '  rc版本=' + $versionInfo }
        Write-Host ("  - " + $candidate.Path + "  [来源: " + $candidate.Source + ", 架构: " + $candidate.Arch + "]" + $sdkInfo)
    }
}
Write-Host '被拒绝的 rc.exe 候选（不存在/指向自身/非文件等）:'
if (@($toolchain.RejectedCandidates).Count -eq 0) {
    Write-Host '  (无)'
} else {
    foreach ($rejected in @($toolchain.RejectedCandidates)) {
        Write-Host ("  - " + $rejected.Path + "  [来源: " + $rejected.Source + "]  " + $rejected.Reason) -ForegroundColor Yellow
        if ($rejected.Source -eq 'env:RC') {
            Write-Host ("    [注意] 用户环境变量 RC 指向的路径不可用: " + $rejected.Path + "（" + $rejected.Reason + "）") -ForegroundColor Yellow
        }
    }
}
$selectedRcLabel = '(未找到)'
if ($toolchain.RcPath) { $selectedRcLabel = [string]$toolchain.RcPath }
Write-Host ("最终选中的 rc.exe: " + $selectedRcLabel)
if ($toolchain.RcPath) {
    Write-Host ("  来源: " + $toolchain.RcSource + "  架构: " + $toolchain.RcArch)
    Write-Host ("  SDK: " + $toolchain.SdkRoot + " 版本: " + $toolchain.SdkVersion)
    Write-Host ("  rc 版本: " + $toolchain.RcVersion)
    if ($toolchain.RcSource -eq 'env:RC') {
        Write-Host '  已采用环境变量 RC（已验证存在且不是启动器自身）。'
    }
} else {
    Write-Host '  未选中任何 rc.exe。'
}
foreach ($warning in @($toolchain.Warnings)) {
    if ($warning) { Write-Host ("WARN: " + $warning) -ForegroundColor Yellow }
}

Write-TipsSection 'INCLUDE（rc.exe 子进程环境）'
$includeBefore = [string]$toolchain.OriginalInclude
Write-Host ("原始进程 INCLUDE: " + $includeBefore)
Write-Host ("合并后 INCLUDE:")
$includeEntries = @()
foreach ($entry in @([string]$toolchain.Include -split ';')) {
    $trimmed = $entry.Trim()
    if ($trimmed -ne '') { $includeEntries += $trimmed }
}
if ($includeEntries.Count -eq 0) {
    Write-Host '  (空)'
} else {
    foreach ($entry in $includeEntries) { Write-Host ("  " + $entry) }
}
Write-Host ''
Write-Host 'PATH 中相关条目:'
$pathMatches = @()
foreach ($entry in @([string](Get-TipsEnvVar 'PATH') -split ';')) {
    $trimmed = $entry.Trim()
    if ($trimmed -match 'Windows Kits|WinSDK|Windows SDK|MSVC|Visual Studio|\\x64\\|/x64/') { $pathMatches += $trimmed }
}
if ($pathMatches.Count -eq 0) {
    Write-Host '  (无)'
} else {
    foreach ($entry in $pathMatches) { Write-Host ("  " + $entry) }
}

Write-TipsSection '模拟 embed-resource 3.0.12 调用 gpui.rc（真实执行一次）'
$tempRoot = Join-Path ([IO.Path]::GetTempPath()) ('tips-doctor-' + [Guid]::NewGuid().ToString('N'))
$exitCode = 0
try {
    $outDir = Join-Path $tempRoot 'out'
    New-Item -ItemType Directory -Path $outDir -Force | Out-Null

    $gpuiWindows = Find-TipsGpuiWindowsDir
    $sep = [IO.Path]::DirectorySeparatorChar
    $relResourceDir = 'resources' + $sep + 'windows'
    if ($gpuiWindows) {
        $workDir = Split-Path -Parent (Split-Path -Parent $gpuiWindows)
        Write-Host ("资源来源: 真实 gpui-0.3.0 目录 " + $gpuiWindows)
    } else {
        $workDir = Join-Path $tempRoot 'gpui-sim'
        $resDir = Join-Path $workDir ('resources' + $sep + 'windows')
        New-Item -ItemType Directory -Path $resDir -Force | Out-Null
        Set-Content -LiteralPath (Join-Path $resDir 'gpui.rc') -Value @('#define RT_MANIFEST 24', '1 RT_MANIFEST "gpui.manifest.xml"') -Encoding Ascii
        Set-Content -LiteralPath (Join-Path $resDir 'gpui.manifest.xml') -Value '<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0"></assembly>' -Encoding Ascii
        Write-Host '资源来源: 未找到本地 gpui-0.3.0 源码，使用临时合成的等价 gpui.rc/gpui.manifest.xml'
    }
    Write-Host ("工作目录 (embed-resource 在 gpui crate 根运行): " + $workDir)

    $relRcFile = $relResourceDir + $sep + 'gpui.rc'
    $outLib = Join-Path $outDir 'gpui.lib'
    $rcArgs = @('/fo', $outLib, '/I', $outDir, '/I', $relResourceDir, $relRcFile)

    $sim = Invoke-TipsRcCompile -Toolchain $toolchain -Arguments $rcArgs -WorkingDirectory $workDir
    $attemptIndex = 0
    foreach ($attempt in @($sim.Attempts)) {
        $attemptIndex++
        Write-Host ("  [尝试 " + $attemptIndex + "] rc.exe: " + $attempt.Path)
        Write-Host ("    来源: " + $attempt.Source + "  架构: " + $attempt.Arch + "  rc版本: " + $attempt.RcVersion)
        Write-Host ("    完整命令: " + $attempt.CommandLine)
        Write-Host ("    INCLUDE: " + $attempt.Include)
        if ($attempt.Error) { Write-Host ("    启动错误: " + $attempt.Error) }
        Write-Host ("    退出码: " + $attempt.ExitCode)
        Write-TipsOutputBlock -Label 'stdout' -Text $attempt.StdOut
        Write-TipsOutputBlock -Label 'stderr' -Text $attempt.StdErr
        Write-Host ("    成功: " + [string]$attempt.Success)
    }

    if ($sim.Success) {
        $winner = $sim.SelectedAttempt
        Write-Host ("实际执行的 rc.exe: " + $winner.Path + "  [来源: " + $winner.Source + ", 架构: " + $winner.Arch + ", rc版本: " + $winner.RcVersion + ", 退出码: " + $winner.ExitCode + "]")
        if (Test-TipsFile $outLib) {
            $size = (Get-Item -LiteralPath $outLib).Length
            Write-Host ("输出文件: " + $outLib + " (" + $size + " bytes)")
        } else {
            Write-Host ("输出文件: 未生成 (" + $outLib + ")")
        }
    } else {
        Write-Host 'ERROR: 没有 rc.exe 候选成功完成模拟调用。' -ForegroundColor Red
        $failureLines = @(New-TipsRcFailureLines -Toolchain $toolchain -Attempts @($sim.Attempts) -Arguments $rcArgs -WorkingDirectory $workDir -LogPath (Get-TipsDefaultLogPath) -Reason 'doctor 模拟调用失败')
        Write-Host '诊断块:'
        foreach ($line in $failureLines) { Write-Host $line }
        $exitCode = 1
    }

    if ([Environment]::OSVersion.Platform -eq [PlatformID]::Win32NT) {
        Write-TipsSection '通过启动器 scripts\win-rc-launcher.cmd 复测（等价于 Cargo RC 变量）'
        $launcher = Join-TipsWinPath $Root 'scripts\win-rc-launcher.cmd'
        if (-not (Test-TipsFile $launcher)) {
            Write-Host ("未找到启动器: " + $launcher) -ForegroundColor Red
            $exitCode = 1
        } else {
            Write-Host ("启动器: " + $launcher)
            $prev = $ErrorActionPreference
            $ErrorActionPreference = 'Continue'
            try {
                Push-Location -LiteralPath $workDir
                try {
                    $launcherLines = @(& $launcher @rcArgs 2>&1 | ForEach-Object { "$_" })
                    $launcherCode = $LASTEXITCODE
                } finally {
                    Pop-Location
                }
            } catch {
                $launcherLines = @('exception: ' + $_.Exception.Message)
                $launcherCode = -1
            } finally {
                $ErrorActionPreference = $prev
            }
            if ($null -eq $launcherCode) { $launcherCode = -1 }
            Write-Host ("启动器退出码: " + $launcherCode)
            if (@($launcherLines).Count -eq 0) {
                Write-Host '启动器输出: (空)'
            } else {
                Write-Host '启动器输出:'
                foreach ($line in @($launcherLines)) { Write-Host ("  " + $line) }
            }
            if ($launcherCode -ne 0) { $exitCode = 1 }
        }
    } else {
        Write-TipsSection '启动器复测'
        Write-Host '当前不是 Windows，跳过 scripts\win-rc-launcher.cmd 的 cmd.exe 实测。'
    }

    Write-TipsSection '最近一次启动器日志'
    $logPath = Get-TipsDefaultLogPath
    Write-Host ("日志文件: " + $logPath)
    if (Test-TipsFile $logPath) {
        try {
            $logLines = @(Get-Content -LiteralPath $logPath -ErrorAction Stop)
            if ($logLines.Count -gt 120) {
                $start = $logLines.Count - 120
                Write-Host ("  (仅显示最后 120 行，共 " + $logLines.Count + " 行)")
                $logLines = @($logLines[$start..($logLines.Count - 1)])
            }
            if ($logLines.Count -eq 0) {
                Write-Host '  (空文件)'
            } else {
                foreach ($line in $logLines) { Write-Host ("  " + $line) }
            }
        } catch {
            Write-Host ("  读取日志失败: " + $_.Exception.Message)
        }
    } else {
        Write-Host '  (尚无日志: 普通 cargo run 或启动器失败时会写入此文件)'
    }

    if ($exitCode -ne 0) {
        Write-TipsSection '诊断结论'
        Write-Host '本次模拟调用失败。请把上面完整输出（尤其是 $env:RC 检查、被拒绝的候选、rc.exe 的 stdout/stderr、选中的路径与 INCLUDE）回传。' -ForegroundColor Yellow
        foreach ($line in @(Get-TipsWindowsGuidanceLines)) { Write-Host $line }
    } else {
        Write-TipsSection '诊断结论'
        Write-Host 'rc.exe 模拟调用成功：Cargo 直接运行 cargo run 时会走同一套启动器与环境。' -ForegroundColor Green
    }
} finally {
    try {
        if (Test-TipsDirectory $tempRoot) {
            Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
        }
    } catch { }
}
exit $exitCode
