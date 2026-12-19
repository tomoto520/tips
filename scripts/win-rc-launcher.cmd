@echo off
rem Repository rc.exe launcher for Windows MSVC builds (see .cargo/config.toml).
rem
rem embed-resource 3.0.12 (used by gpui 0.3.0's build.rs) runs RC.EXE with
rem `.status()`, so it needs a real executable that returns rc.exe's exit code.
rem Rust's std::process::Command on Windows runs *.cmd/*.bat files through
rem cmd.exe (argument quoting fixed in Rust 1.77.2; this repo requires >= 1.100),
rem so pointing RC_x86_64-pc-windows-msvc at this launcher is valid.
rem
rem The working directory when Cargo runs the build script is the gpui-0.3.0
rem registry directory, so every path here is resolved via %~dp0 (never the cwd).
rem
rem The PowerShell script uses the user's $env:RC first when valid, otherwise
rem locates Windows SDK rc.exe (including custom A:\Apps installs), keeps and
rem completes INCLUDE, and forwards stdout/stderr/exit code. Every failure is
rem printed as TIPS-RC-ERROR: to stderr and stdout and logged.
setlocal EnableExtensions DisableDelayedExpansion
set "TIPS_RC_LAUNCHER_ACTIVE=%~f0"
set "TIPS_RC_SCRIPT=%~dp0win-rc.ps1"
set "TIPS_RC_LOG_DIR=%~dp0..\target"
set "TIPS_RC_LOG_FILE=%~dp0..\target\win-rc-last.log"

if not defined TIPS_RC_LAUNCHER_DEPTH goto :depth_init
set /a TIPS_RC_LAUNCHER_DEPTH+=1
goto :depth_checked
:depth_init
set "TIPS_RC_LAUNCHER_DEPTH=1"
:depth_checked
if %TIPS_RC_LAUNCHER_DEPTH% GTR 4 goto :recursion

if not exist "%TIPS_RC_SCRIPT%" goto :missing_script

set "TIPS_PS=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
if not exist "%TIPS_PS%" set "TIPS_PS=powershell.exe"

"%TIPS_PS%" -NoProfile -ExecutionPolicy Bypass -File "%TIPS_RC_SCRIPT%" %*
set "TIPS_RC=%ERRORLEVEL%"
if not "%TIPS_RC%"=="0" goto :ps_failed
exit /b 0

:missing_script
set "TIPS_RC=2"
call :report "win-rc.ps1 not found: %TIPS_RC_SCRIPT% [cwd=%CD%]"
exit /b 2

:recursion
set "TIPS_RC=2"
call :report "launcher recursion detected (TIPS_RC_LAUNCHER_DEPTH=%TIPS_RC_LAUNCHER_DEPTH%) [cwd=%CD%]"
exit /b 2

:ps_failed
call :report "win-rc.ps1 failed with exit code %TIPS_RC% [script=%TIPS_RC_SCRIPT%] [cwd=%CD%] [log=%TIPS_RC_LOG_FILE%]"
exit /b %TIPS_RC%

:report
setlocal EnableDelayedExpansion
set "TIPS_RC_MSG=TIPS-RC-ERROR: %~1"
if not exist "%TIPS_RC_LOG_DIR%" mkdir "%TIPS_RC_LOG_DIR%" >nul 2>nul
>>"%TIPS_RC_LOG_FILE%" echo !TIPS_RC_MSG!
echo !TIPS_RC_MSG! 1>&2
echo !TIPS_RC_MSG!
endlocal
exit /b 0
