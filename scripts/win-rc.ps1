# Real rc.exe launcher used by scripts/win-rc-launcher.cmd (RC_x86_64-pc-windows-msvc).
#
# Started by embed-resource 3.0.12 from gpui 0.3.0's build.rs with the exact
# arguments embed-resource would have passed to rc.exe:
#   rc.exe /fo <OUT_DIR>\gpui.lib /I <OUT_DIR> /I resources\windows resources\windows\gpui.rc
#
# This script:
#   1. Uses the user's own RC env var first when it is a real file and not our
#      own launcher (recursion guard); if it fails, falls back to discovery.
#   2. Locates Windows SDK rc.exe via TIPS_RC_PATH -> env RC -> TIPS_WIN_SDK_ROOT
#      -> custom <Apps>\WinSDK / WindowsKits\10 roots -> INCLUDE -> WindowsSdkDir
#      -> registry KitsRoot10/KitsRoot81/KitsRoot -> CurrentInstallFolder -> PATH.
#   3. Keeps any INCLUDE entries already present and completes missing ones from
#      the SDK root (um/shared/ucrt/winrt/cppwinrt) and MSVC include dirs.
#   4. Tries candidates in priority order, preserving every failed attempt.
#   5. Never fails silently: every error prints TIPS-RC-ERROR: lines to BOTH
#      stderr and stdout AND writes target\win-rc-last.log with the selected
#      path, full command line, INCLUDE, raw stdout/stderr and exit code.
#
# Compatible with Windows PowerShell 5.1 and PowerShell 7+.

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'windows-env.ps1')

$rcArgs = @($args | ForEach-Object { [string]$_ })
$workingDir = (Get-Location).Path
$logPath = Get-TipsDefaultLogPath
$toolchain = $null

try {
    $depth = 0
    $depthRaw = Get-TipsEnvVar 'TIPS_RC_LAUNCHER_DEPTH'
    if ($depthRaw) {
        try { $depth = [int]$depthRaw } catch { $depth = 0 }
    }
    if ($depth -gt 4) {
        throw ('launcher recursion detected (TIPS_RC_LAUNCHER_DEPTH=' + $depth + ')')
    }

    $toolchain = Resolve-TipsWindowsToolchain
    $run = Invoke-TipsRcCompile -Toolchain $toolchain -Arguments $rcArgs -WorkingDirectory $workingDir

    if ($run.Success) {
        $last = $run.SelectedAttempt
        if ($last.StdOut) { [Console]::Out.Write($last.StdOut) }
        if ($last.StdErr) { [Console]::Error.Write($last.StdErr) }

        $logLines = @()
        $logLines += ('TIPS-RC-OK: ' + $last.CommandLine)
        $logLines += ('TIPS-RC-OK: cwd=' + $workingDir)
        $logLines += ('TIPS-RC-OK: rc=' + $last.Path + ' source=' + $last.Source + ' arch=' + $last.Arch + ' sdk=' + $last.SdkRoot + ' sdkVersion=' + $last.SdkVersion + ' rcVersion=' + $last.RcVersion + ' exitCode=' + $last.ExitCode)
        $logLines += ('TIPS-RC-OK: INCLUDE=' + $last.Include)

        if ($toolchain) {
            foreach ($rejected in @($toolchain.RejectedCandidates)) {
                $message = 'TIPS-RC-WARN: rejected candidate path=' + [string]$rejected.Path + ' source=' + [string]$rejected.Source + ' reason=' + [string]$rejected.Reason
                $logLines += $message
                if ([string]$rejected.Source -eq 'env:RC' -or [string]$rejected.Source -eq 'TIPS_RC_PATH') {
                    try { [Console]::Error.WriteLine($message) } catch { }
                }
            }
        }

        foreach ($attempt in @($run.Attempts)) {
            if ($attempt.Success) { continue }
            $errFlat = ([string]$attempt.StdErr).Replace("`r", ' ').Replace("`n", ' | ').Trim()
            if ($errFlat.Length -gt 400) { $errFlat = $errFlat.Substring(0, 400) + '...' }
            $outFlat = ([string]$attempt.StdOut).Replace("`r", ' ').Replace("`n", ' | ').Trim()
            if ($outFlat.Length -gt 400) { $outFlat = $outFlat.Substring(0, 400) + '...' }
            $message = 'TIPS-RC-WARN: failed candidate path=' + [string]$attempt.Path + ' source=' + [string]$attempt.Source + ' exitCode=' + [string]$attempt.ExitCode + ' error=' + [string]$attempt.Error + ' stderr=' + $errFlat + ' stdout=' + $outFlat
            $logLines += $message
            try { [Console]::Error.WriteLine($message) } catch { }
        }

        $logText = ($logLines -join "`r`n")
        if ($logText -ne '') { $logText += "`r`n" }
        $null = Write-TipsLogText -Path $logPath -Text $logText
        exit 0
    }

    $reason = '所有 rc.exe 候选均执行失败'
    if (@($run.Attempts).Count -eq 0) {
        $reason = '找不到可用的 rc.exe（没有候选）'
    }
    $lines = @(New-TipsRcFailureLines -Toolchain $toolchain -Attempts @($run.Attempts) -Arguments $rcArgs -WorkingDirectory $workingDir -LogPath $logPath -Reason $reason)
    $null = Write-TipsRcDiagnosticLines -Lines $lines -LogPath $logPath
    $code = [int]$run.ExitCode
    if ($code -le 0) { $code = 1 }
    exit $code
} catch {
    $exceptionText = ($_ | Out-String)
    $lines = @(New-TipsRcFailureLines -Toolchain $toolchain -Attempts @() -Arguments $rcArgs -WorkingDirectory $workingDir -LogPath $logPath -Reason ('未处理异常: ' + $_.Exception.Message) -ExceptionText $exceptionText)
    $null = Write-TipsRcDiagnosticLines -Lines $lines -LogPath $logPath
    exit 1
}
