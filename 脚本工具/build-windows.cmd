@echo off
rem Find Git Bash and forward every argument to build-windows.sh next to this file.
rem The script itself is bash; this wrapper only exists so the build can be started by double
rem click without opening a Git Bash window first.
setlocal
set "BASH=%ProgramFiles%\Git\bin\bash.exe"
if not exist "%BASH%" set "BASH=%LOCALAPPDATA%\Programs\Git\bin\bash.exe"
if not exist "%BASH%" (
    echo Git Bash was not found. Install Git for Windows, then run this from Git Bash:
    echo   bash "%~dp0build-windows.sh"
    pause
    exit /b 1
)
"%BASH%" "%~dp0build-windows.sh" %*
set code=%errorlevel%
if not "%code%"=="0" (
    echo.
    echo build-windows.sh exited with code %code%.
    pause
)
exit /b %code%
