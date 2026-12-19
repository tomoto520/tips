@echo off
rem Repository rc.exe launcher for Windows MSVC builds (see .cargo/config.toml).
rem
rem embed-resource 3.0.12 (used by gpui 0.3.0's build.rs) runs RC.EXE with
rem `.status()`, so it needs a real executable that returns rc.exe's exit code.
rem Rust's std::process::Command on Windows runs *.cmd/*.bat files through
rem cmd.exe (argument quoting fixed in Rust 1.77.2; this repo requires >= 1.100),
rem so pointing RC_x86_64-pc-windows-msvc at this launcher is valid.
rem
rem The PowerShell script locates VS Build Tools + Windows SDK, imports the x64
rem environment, picks the newest x64 rc.exe and forwards stdout/stderr/exit code.
rem No absolute paths are hard-coded here or in the scripts.
setlocal
set "TIPS_PS=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
if not exist "%TIPS_PS%" set "TIPS_PS=powershell.exe"
"%TIPS_PS%" -NoProfile -ExecutionPolicy Bypass -File "%~dp0win-rc.ps1" %*
set "TIPS_RC=%ERRORLEVEL%"
exit /b %TIPS_RC%
