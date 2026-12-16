@echo off
setlocal EnableExtensions DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
if not exist "RenderTests.exe" goto :missing
if /i "%~1"=="baseline" goto :selected
if /i "%~1"=="cursor444" goto :selected
echo Usage: Run-Stream.cmd baseline ^| cursor444
echo Only run on an Intel Iris Xe client paired to an authorized Windows host.
echo A short physical desktop stream is received and decoded locally. No video is saved.
exit /b 2
:selected
set "FASTDESK_WINLAB_STREAM_MODE=%~1"
powershell.exe -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; if(Get-Process -Name fastdesk-desktop,fastdesk-sidecar -ErrorAction SilentlyContinue){throw 'Exit the local desktop and sidecar before starting this probe.'}; $cfg=Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $env:APPDATA 'FastDesk-WinLab\workspace.json') | ConvertFrom-Json; $peers=@($cfg.known_peers); if($peers.Count -ne 1 -or $cfg.trusted_endpoint_ids -notcontains $peers[0].endpoint_id){throw 'Exactly one trusted Windows host must be paired in WinLab.'}; $env:FASTDESK_WINLAB_PEER_ENDPOINT=$peers[0].endpoint_id; .\RenderTests.exe --exact win_lab_stream::verify_paired_windows_lab_stream --ignored --nocapture --test-threads=1; exit $LASTEXITCODE"
exit /b %ERRORLEVEL%
:missing
echo Extract the entire WinLab ZIP before starting.
exit /b 1
