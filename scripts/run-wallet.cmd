@echo off
rem Windows entry point for the Polygon Wallet UI launcher.
rem Runs run-wallet.ps1 next to this file and forwards every argument to it.
rem The content stays ASCII-only so cmd decodes it the same on every system locale;
rem the Chinese description lives in the .ps1 header and in README.txt.
setlocal
set "PS1=%~dp0run-wallet.ps1"
if not exist "%PS1%" (
    echo run-wallet.ps1 is missing next to %~f0
    pause
    exit /b 1
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%PS1%" %*
set code=%errorlevel%
if not "%code%"=="0" (
    echo.
    echo polygon-wallet exited with code %code%.
    pause
)
exit /b %code%