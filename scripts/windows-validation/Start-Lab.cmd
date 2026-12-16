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
set "FASTDESK_WIN_LAB_RUN="
set "REPORT="
if "%FASTDESK_WIN_LAB%"=="host" goto :start_app
set "RANDOM="
:choose_report
set "FASTDESK_WIN_LAB_RUN=%RANDOM%-%RANDOM%"
set "REPORT=Cursor-client-%FASTDESK_WIN_LAB_RUN%.txt"
if exist "%REPORT%" goto :choose_report
echo The app writes fixed client status events directly to %REPORT%.
:start_app
echo Exit FastDesk from its tray menu when finished. Keep this console open.
start "" /b /wait ".\fastdesk-desktop.exe"
set "APP_STATUS=%ERRORLEVEL%"
if not defined REPORT goto :done
if not exist "%REPORT%" goto :no_report
echo.
type "%REPORT%"
echo.
findstr /X /C:"stream_attempt" "%REPORT%" >nul
if errorlevel 1 (
  echo INCOMPLETE - no stream attempt was recorded. Check that the client connected and the folder is writable.
  pause
  exit /b 1
)
echo Review the text report before sharing it. Never share a pairing code.
:done
pause
exit /b %APP_STATUS%
:no_report
echo.
echo The app did not create the client report.
echo Run Start-Lab.cmd and choose B or C from the same updated debug ZIP in a writable folder.
echo Launching fastdesk-desktop.exe directly does not start client reporting.
pause
exit /b 1
:busy
echo Another FastDesk instance or service may be active. No processes were stopped.
pause
exit /b 1
:missing
echo Extract all files from the ZIP before starting.
pause
exit /b 1
