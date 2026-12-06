@echo off
rem Windows entry point for scripts\reset-vault.ps1.
rem Forwards every argument to the PowerShell script.
rem The content stays ASCII-only so cmd decodes it the same on every system locale;
rem the Chinese description lives in the .ps1 header.
setlocal
set "PS1=%~dp0reset-vault.ps1"
if not exist "%PS1%" (
    echo Missing reset-vault.ps1 next to %~f0
    pause
    exit /b 1
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%PS1%" %*
set "code=%errorlevel%"
rem A double-click starts its own console and passes no arguments; without this
rem the window closes the instant the script ends and the result is unreadable.
rem A run that passes arguments (-DryRun, -All) stays non-interactive so a
rem terminal, a script or a test can call it without waiting for a key press.
if "%~1"=="" (
    echo.
    pause
)
exit /b %code%
