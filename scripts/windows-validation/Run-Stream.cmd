@echo off
setlocal EnableExtensions DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
if not exist "RenderTests.exe" goto :missing
set "FASTDESK_WINLAB_STREAM_MODE="
if /i "%~1"=="baseline" set "FASTDESK_WINLAB_STREAM_MODE=baseline"
if /i "%~1"=="cursor444" set "FASTDESK_WINLAB_STREAM_MODE=cursor444"
if defined FASTDESK_WINLAB_STREAM_MODE goto :selected
echo Usage: Run-Stream.cmd baseline ^| cursor444
echo Only run on an Intel Iris Xe client paired to an authorized Windows host.
echo A short physical desktop stream is received and decoded locally. No video is saved.
exit /b 2
:selected
powershell.exe -NoProfile -NonInteractive -Command ^
  "$ErrorActionPreference='Stop';" ^
  "if(Get-Process -Name fastdesk-desktop,fastdesk-sidecar -ErrorAction SilentlyContinue){throw 'Exit the local desktop and sidecar before starting this probe.'};" ^
  "try {$cfg=Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $env:APPDATA 'FastDesk-WinLab\workspace.json') | ConvertFrom-Json} catch {throw 'Could not read the WinLab workspace.'};" ^
  "$peers=@($cfg.known_peers);" ^
  "if($peers.Count -ne 1 -or $peers[0].os -ne 'windows' -or $cfg.trusted_endpoint_ids -notcontains $peers[0].endpoint_id){throw 'Exactly one trusted Windows host must be paired in WinLab.'};" ^
  "$env:FASTDESK_WINLAB_PEER_ENDPOINT=$peers[0].endpoint_id;" ^
  "$ErrorActionPreference='Continue'; $LASTEXITCODE=1;" ^
  "$lines=@(.\RenderTests.exe --exact win_lab_stream::verify_paired_windows_lab_stream --ignored --nocapture --test-threads=1 2>&1); $testExit=$LASTEXITCODE;" ^
  "$ErrorActionPreference='Stop';" ^
  "$lines=@($lines | ForEach-Object {$_.ToString()});" ^
  "$mode=$env:FASTDESK_WINLAB_STREAM_MODE;" ^
  "$cursor='false'; $format='Nv12'; $hostExt='(?:true|false)';" ^
  "if($mode -eq 'cursor444'){$cursor='true'; $format='Y410'; $hostExt='true'};" ^
  "$helloPrefix='^(?:test win_lab_stream::verify_paired_windows_lab_stream \.\.\. )?\[WINLAB_HELLO\] ';" ^
  "$hello=$helloPrefix + 'mode=' + $mode + ' host_hevc=(?:true|false) host_444=' + $hostExt + ' host_10bit=' + $hostExt + ' codec=Hevc chroma444=' + $cursor + ' ten_bit=' + $cursor + ' cursor_sync=' + $cursor + ' width=\d+ height=\d+ fps=\d+$';" ^
  "$result='^\[WINLAB_RESULT\] mode=' + $mode + ' adapter=Intel_Iris_Xe format=' + $format + ' frames=[1-9]\d* keyframes=[1-9]\d* decoded=(?:[3-9]|[1-9]\d+) cursor_window_prepared=' + $cursor + '$';" ^
  "$runs=@($lines -cmatch '^running \d+ tests?$'); $hellos=@($lines -cmatch $helloPrefix);" ^
  "$results=@($lines -cmatch '^\[WINLAB_RESULT\] '); $summaries=@($lines -cmatch '^test result: ');" ^
  "$runs; $lines -cmatch '^(?:WINLAB_LAN paired=[01](?: added=\d+)?|WINLAB_RV (?:unavailable|paired=[01](?: added=\d+)?))$';" ^
  "$hellos -cmatch $hello; $results -cmatch $result;" ^
  "$summaries -cmatch '^test result: (?:ok|FAILED)\. \d+ passed; \d+ failed; \d+ ignored; \d+ measured; \d+ filtered out; finished in \d+(?:\.\d+)?s$';" ^
  "if($testExit -ne 0){$lines -cmatch '^WinLab stream: [A-Za-z0-9 ,.-]+$'; [Console]::Error.WriteLine('WinLab test process exited with code ' + $testExit + '.'); exit $testExit};" ^
  "$passed='^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; \d+ filtered out; finished in \d+(?:\.\d+)?s$';" ^
  "if($runs.Count -ne 1 -or $runs[0] -cne 'running 1 test' -or $hellos.Count -ne 1 -or $hellos[0] -cnotmatch $hello -or $results.Count -ne 1 -or $results[0] -cnotmatch $result -or $summaries.Count -ne 1 -or $summaries[0] -cnotmatch $passed){[Console]::Error.WriteLine('WinLab did not report one passing test with matching ' + $mode + ' negotiation and decode results.'); exit 1};" ^
  "exit 0"
exit /b %ERRORLEVEL%
:missing
echo Extract the entire WinLab ZIP before starting.
exit /b 1
