@echo off
setlocal EnableExtensions DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
if not exist "fastdesk-desktop.exe" goto :missing
if not exist "fastdesk-sidecar.exe" goto :missing
echo FastDesk - Windows two-PC lab
echo Fully exit other FastDesk instances first. Keep this console open while testing.
echo This build uses a separate FastDesk-WinLab workspace in your Windows profile.
echo.
echo H = Host on the NVIDIA PC - allow connections from paired devices
echo C = Client on the controlling PC - native cursor sync
echo B = Baseline client - cursor embedded in video
echo Q = Quit
choice /c HCBQ /n /m "Choose H, C, B or Q: "
if errorlevel 4 exit /b 0
if errorlevel 3 goto :baseline
if errorlevel 2 goto :client
if errorlevel 1 goto :host
exit /b 1
:host
set "FASTDESK_WIN_LAB=host"
set "FASTDESK_CURSOR_SYNC="
goto :launch
:client
set "FASTDESK_WIN_LAB=client"
set "FASTDESK_CURSOR_SYNC=1"
goto :launch
:baseline
set "FASTDESK_WIN_LAB=client"
set "FASTDESK_CURSOR_SYNC="
:launch
powershell.exe -NoProfile -NonInteractive -Command "if(Get-Process -Name fastdesk-desktop,fastdesk-sidecar -ErrorAction SilentlyContinue){exit 1}; if(Get-NetTCPConnection -LocalPort 27995 -State Listen -ErrorAction SilentlyContinue){exit 1}; exit 0"
if errorlevel 1 goto :busy
set "FASTDESK_FORCE_MF_ENCODER="
set "FASTDESK_MF_ENCODER_VENDOR="
set "FASTDESK_SIDECAR_CONFIG="
set "REPORT=Cursor-%FASTDESK_WIN_LAB%-%RANDOM%-%RANDOM%.txt"
> "%REPORT%" echo Windows lab role=%FASTDESK_WIN_LAB% cursor_sync=%FASTDESK_CURSOR_SYNC%
if exist "BUILD.txt" type "BUILD.txt" >> "%REPORT%"
echo Exit FastDesk from its tray menu when finished. Keep this console open.
echo Only cursor events are collected. Report: %REPORT%
".\fastdesk-desktop.exe" 2>&1 | findstr.exe /b /l /c:"[FastDesk Cursor]" >> "%REPORT%"
echo.
type "%REPORT%"
echo.
echo Review the text report before sharing it. Never share a pairing code.
pause
exit /b 0
:busy
echo Another FastDesk instance or service may be active. No processes were stopped.
pause
exit /b 1
:missing
echo Extract all files from the ZIP before starting.
pause
exit /b 1
