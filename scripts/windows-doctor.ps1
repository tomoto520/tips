# Diagnostics for the gpui/embed-resource rc.exe failure on Windows.
#
# Usage:
#   just doctor-windows
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\windows-doctor.ps1
#
# Prints:
#   - the repository .cargo/config.toml RC hook and current RC* env values
#   - every Visual Studio / Windows SDK candidate found (and which was selected)
#   - the final rc.exe path, its source, SDK version and INCLUDE
#   - the exact command embed-resource 3.0.12 would run for gpui.rc, including
#     rc.exe's stdout, stderr and exit code
#   - an end-to-end re-run through scripts\win-rc-launcher.cmd on Windows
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
    foreach ($line in ($Text -split "`r?`n")) {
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
Write-Host '  说明: 普通 cargo run 时 Cargo 会用 .cargo/config.toml 的绝对路径覆盖 RC_x86_64-pc-windows-msvc。'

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
    Write-Host '选中的 VS: (无可用 vcvars64.bat 的 Visual Studio Build Tools)'
}

Write-TipsSection 'rc.exe 候选（vswhere/注册表 KitsRoot10/KitsRoot81/KitsRoot/CurrentInstallFolder/PATH）'
if (@($toolchain.RcCandidates).Count -eq 0) {
    Write-Host '  (无候选)'
} else {
    foreach ($candidate in @($toolchain.RcCandidates)) {
        $sdkInfo = ''
        if ($candidate.SdkRoot) {
            $sdkInfo = '  SDK=' + $candidate.SdkRoot
            if ($candidate.SdkVersion) { $sdkInfo += ' ' + $candidate.SdkVersion }
        }
        Write-Host ("  - " + $candidate.Path + "  [来源: " + $candidate.Source + ", 架构: " + $candidate.Arch + "]" + $sdkInfo)
    }
}
$selectedRcLabel = '(未找到)'
if ($toolchain.RcPath) { $selectedRcLabel = [string]$toolchain.RcPath }
Write-Host ("最终选中的 rc.exe: " + $selectedRcLabel)
if ($toolchain.RcPath) {
    Write-Host ("  来源: " + $toolchain.RcSource + "  架构: " + $toolchain.RcArch)
    Write-Host ("  SDK: " + $toolchain.SdkRoot + " 版本: " + $toolchain.SdkVersion)
}
foreach ($warning in @($toolchain.Warnings)) {
    if ($warning) { Write-Host ("WARN: " + $warning) -ForegroundColor Yellow }
}

Write-TipsSection 'INCLUDE（rc.exe 子进程环境）'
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
    if ($trimmed -match 'Windows Kits|MSVC|Visual Studio|\\x64\\|/x64/') { $pathMatches += $trimmed }
}
if ($pathMatches.Count -eq 0) {
    Write-Host '  (无)'
} else {
    foreach ($entry in $pathMatches) { Write-Host ("  " + $entry) }
}

Write-TipsSection '模拟 embed-resource 3.0.12 调用 gpui.rc'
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

    if (-not $toolchain.RcPath) {
        Write-Host 'ERROR: 没有可用的 rc.exe，无法模拟调用。' -ForegroundColor Red
        $exitCode = 1
    } else {
        $argLine = Join-TipsArguments -Arguments $rcArgs
        Write-Host ("完整命令: `"" + $toolchain.RcPath + "`" " + $argLine)
        $sim = Invoke-TipsRcExe -RcPath $toolchain.RcPath -Arguments $rcArgs -WorkingDirectory $workDir
        Write-Host ("退出码: " + $sim.ExitCode)
        if ($sim.Error) { Write-Host ("启动错误: " + $sim.Error) }
        Write-TipsOutputBlock -Label 'stdout' -Text $sim.StdOut
        Write-TipsOutputBlock -Label 'stderr' -Text $sim.StdErr
        if (Test-TipsFile $outLib) {
            $size = (Get-Item -LiteralPath $outLib).Length
            Write-Host ("输出文件: " + $outLib + " (" + $size + " bytes)")
        } else {
            Write-Host ("输出文件: 未生成 (" + $outLib + ")")
        }
        if ($sim.ExitCode -ne 0 -or $sim.Error) {
            $exitCode = 1
        }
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

    if ($exitCode -ne 0) {
        Write-TipsSection '诊断结论'
        Write-Host '本次模拟调用失败。请把上面完整输出（尤其是 rc.exe 的 stderr、选中的路径与 INCLUDE）回传。' -ForegroundColor Yellow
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
