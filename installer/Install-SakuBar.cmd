@echo off
setlocal
title SakuBar Installer
"%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
if errorlevel 1 (
    echo.
    echo Installation encountered an error. Press any key to close.
    pause >nul
    exit /b 1
)
endlocal
