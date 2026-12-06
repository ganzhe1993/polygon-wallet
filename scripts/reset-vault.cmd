@echo off
setlocal
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0reset-vault.ps1" %*
exit /b %errorlevel%
