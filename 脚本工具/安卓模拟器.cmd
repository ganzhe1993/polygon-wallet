@echo off
rem Windows entry point for the Polygon Wallet Android emulator launcher.
rem Starts/reuses an emulator, builds the APK and installs it; see android-emulator.ps1.
rem The content stays ASCII-only so cmd decodes it the same on every system locale;
rem the Chinese description lives in the .ps1 help and in the folder's documentation.
setlocal
set "PS1=%~dp0android-emulator.ps1"
if not exist "%PS1%" (
    echo android-emulator.ps1 is missing next to %~f0
    pause
    exit /b 1
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%PS1%" %*
set code=%errorlevel%
if not "%code%"=="0" (
    echo.
    echo android emulator launcher exited with code %code%.
    pause
)
exit /b %code%
