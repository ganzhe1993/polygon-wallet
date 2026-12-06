@echo off
rem Windows entry point for the Polygon Wallet UI launcher.
rem Finds the .ps1 next to this file and forwards every argument to it.
rem The content stays ASCII-only so cmd decodes it the same on every system locale;
rem the Chinese description lives in the .ps1 header and in 说明.txt.
setlocal
set "PS1="
for %%f in ("%~dp0*.ps1") do set "PS1=%%~ff"
if not defined PS1 (
    echo No .ps1 launcher found next to %~f0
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