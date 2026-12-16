@echo off
setlocal EnableExtensions DisableDelayedExpansion
cd /d "%~dp0" || exit /b 1
set "MODE=desktop"
set "WANT_Y410=0"
:options
if "%~1"=="" goto :start
if /i "%~1"=="--check" (
  if not "%MODE%"=="desktop" goto :usage
  set "MODE=check"
) else if /i "%~1"=="--synthetic" (
  if not "%MODE%"=="desktop" goto :usage
  set "MODE=synthetic"
) else if /i "%~1"=="--y410" (
  set "WANT_Y410=1"
) else (
  goto :usage
)
shift
goto :options
:start
if "%MODE%"=="check" if "%WANT_Y410%"=="1" goto :usage
set "RANDOM="
set "RUN=Run-%RANDOM%-%RANDOM%"
md "%RUN%" 2>nul || goto :unwritable
set "REPORT=GPU-Report-%RUN%.txt"
set "PERF=C:\ProgramData\FastDesk\core_perf.log"
set "FASTDESK_FORCE_MF_ENCODER="
set "FASTDESK_MF_ENCODER_VENDOR="
set "RUST_BACKTRACE=0"
set "RC=0"
> "%REPORT%" echo FastDesk Windows x64 / GPU and cursor lab v3 mode=%MODE% synthetic_y410=%WANT_Y410%
if exist "BUILD.txt" type "BUILD.txt" >> "%REPORT%"
echo Checking Windows display adapters...
powershell.exe -NoProfile -NonInteractive -Command "$ErrorActionPreference='Stop'; $g=@(Get-CimInstance Win32_VideoController); foreach($v in $g){'GPU: '+$v.Name+' driver='+$v.DriverVersion+' status_code='+$v.ConfigManagerErrorCode}; $ok=@($g | Where-Object { $_.ConfigManagerErrorCode -eq 0 }); if(-not ($ok.PNPDeviceID -match 'VEN_10DE')){exit 3}; if(-not ($ok.PNPDeviceID -match 'VEN_8086')){exit 2}; exit 0" >> "%REPORT%" 2>"%RUN%\gpu.err"
set "GPU=%ERRORLEVEL%"
if not exist "HostTests.exe" goto :missing
if not exist "RenderTests.exe" goto :missing
if "%MODE%"=="synthetic" goto :probe
echo Checking cursor conversion...
call :runtest cursor HostTests.exe tests::windows_cursor_conversion_and_delivery
:probe
echo Checking per-adapter HEVC capabilities...
call :runtest probe RenderTests.exe tests::probe_win_444_test_readiness --ignored
set "PROBE=%ERRORLEVEL%"
if "%MODE%"=="check" goto :done
if "%GPU%"=="3" goto :absent
if not "%GPU%"=="2" if not "%GPU%"=="0" goto :detectfailed
call :pattern
set "PATTERN=%ERRORLEVEL%"
if "%WANT_Y410%"=="1" (
  call :pattern_y410
) else (
  >> "%REPORT%" echo SKIP synthetic Y410 readback - use --y410 to run it.
)
if "%MODE%"=="synthetic" goto :done
echo.
echo This test briefly captures the desktop and system playback in memory.
echo Close private windows, stop other streams, then move a blank window during capture.
echo No upload or pairing. Close this window now to cancel.
pause
if exist "%PERF%" (
  copy /b "%PERF%" "%RUN%\previous-core_perf.log" >nul || goto :backupfailed
)
echo Testing local capture and encoding...
call :runtest capture HostTests.exe tests::windows_native_capture_and_hw_encode_produces_real_idr_frames
if errorlevel 1 goto :noframes
findstr.exe /l /c:"[WIN_CAPTURE] backend=nvenc_" "%RUN%\capture.log" >nul || goto :noframes
>> "%REPORT%" echo NVENC OUTPUT VERIFIED - real desktop capture. See backend, mode and IDR counts above.
goto :intel
:noframes
>> "%REPORT%" echo NVENC OUTPUT NOT VERIFIED - check actual backend, errors and driver version.
if "%RC%"=="0" set "RC=2"
:intel
if "%GPU%"=="2" goto :nointel
echo Testing Intel MF capture and decode...
call :runtest intel RenderTests.exe tests::verify_win_intel_igpu_mf_encode_and_decode --ignored
if not "%PROBE%"=="0" goto :unavailable
findstr.exe /l /c:"[WIN_444_GATE] ready=1 " "%RUN%\probe.log" >nul || goto :unavailable
echo Testing dual-GPU HEVC 10-bit 4:4:4 decode...
call :runtest dual RenderTests.exe tests::verify_win_intel_igpu_encode_and_444_decode --ignored
goto :done

:pattern
if not "%PROBE%"=="0" goto :pattern_unavailable
findstr.exe /l /c:" nvenc_mode3=1 " "%RUN%\probe.log" >nul || goto :pattern_unavailable
echo Testing synthetic same-device NVIDIA NVENC mode 3 without desktop capture...
call :runtest synthetic HostTests.exe tests::synthetic_nvenc_same_gpu_mode3_produces_idr_and_following_frames --ignored
exit /b %ERRORLEVEL%
:pattern_unavailable
>> "%REPORT%" echo SKIP synthetic NVENC mode 3 - initialization unavailable or probe failed. See WIN_444_GATE.
if "%RC%"=="0" set "RC=2"
exit /b 2

:pattern_y410
if not "%PATTERN%"=="0" goto :pattern_y410_unavailable
findstr.exe /l /c:" mft=1 nvidia_y410=1 " "%RUN%\probe.log" >nul || goto :pattern_y410_unavailable
echo Testing synthetic NVIDIA Y410 decoding and offscreen color readback...
call :runtest synthetic_y410 RenderTests.exe tests::verify_win_nvidia_pattern_y410 --ignored
exit /b %ERRORLEVEL%
:pattern_y410_unavailable
>> "%REPORT%" echo SKIP synthetic Y410 readback - requires successful synthetic mode 3 encoding, HEVC MFT and NVIDIA Y410.
if "%RC%"=="0" set "RC=2"
exit /b 2

:runtest
>> "%REPORT%" echo.
>> "%REPORT%" echo [%~1] %~3
"%~2" --exact "%~3" %~4 --nocapture --test-threads=1 > "%RUN%\%~1.log" 2>&1
set "TESTCODE=%ERRORLEVEL%"
findstr.exe /i /l /c:"test result:" /c:"captured+encoded frames=" /c:"windows host hardware codec mask:" /c:"codec_mode=" /c:"live desktop_state=" /c:"[FastDesk NVENC]" /c:"[FastDesk MF]" /c:"[INTEL_MF_" /c:"[WIN_CAPTURE]" /c:"[WIN_444_" /c:"[WIN_NVENC_PATTERN" /c:"synthetic " /c:"assertion " /c:"expected " /c:"too few frames" /c:"failed:" "%RUN%\%~1.log" >> "%REPORT%"
if not "%TESTCODE%"=="0" goto :testfailed
findstr.exe /l /c:"test result: ok. 1 passed" "%RUN%\%~1.log" >nul || goto :testfailed
if "%~1"=="probe" (
  findstr.exe /l /c:"[WIN_444_GATE] ready=" "%RUN%\%~1.log" >nul || goto :testfailed
  >> "%REPORT%" echo probe COMPLETED - feature availability is listed in WIN_444_GATE.
  exit /b 0
)
if "%~1"=="synthetic" (
  findstr.exe /l /c:"[WIN_NVENC_PATTERN] source=synthetic_nvidia_d3d11 backend=nvenc_same_gpu mode=3 " "%RUN%\%~1.log" >nul || goto :testfailed
  >> "%REPORT%" echo SYNTHETIC SAME-DEVICE NVENC MODE 3 VERIFIED
)
if "%~1"=="synthetic_y410" (
  findstr.exe /l /c:"[WIN_NVENC_PATTERN_Y410] adapter=" "%RUN%\%~1.log" >nul || goto :testfailed
  findstr.exe /l /c:" fmt=Y410 " "%RUN%\%~1.log" >nul || goto :testfailed
  >> "%REPORT%" echo SYNTHETIC NVIDIA Y410 READBACK VERIFIED
)
>> "%REPORT%" echo %~1 TEST PASS
exit /b 0
:testfailed
>> "%REPORT%" echo TEST FAILED OR NOT VERIFIED - process exit %TESTCODE%. Expected one passing test and matching evidence.
set "RC=1"
exit /b 1

:unavailable
>> "%REPORT%" echo SKIP dual - prerequisites not met or probe failed. See WIN_444_GATE.
goto :done
:absent
>> "%REPORT%" echo SKIP NVIDIA synthetic and desktop verification - no enabled NVIDIA display adapter.
if "%RC%"=="0" set "RC=2"
goto :done
:nointel
>> "%REPORT%" echo SKIP dual - no enabled Intel display adapter.
goto :done
:detectfailed
>> "%REPORT%" echo SKIP NVIDIA synthetic and desktop verification - adapter detection failed.
if "%RC%"=="0" set "RC=2"
goto :done
:missing
>> "%REPORT%" echo ERROR - extract the whole ZIP before running.
set "RC=1"
goto :done
:backupfailed
>> "%REPORT%" echo SKIP capture and dual - could not preserve previous performance log.
if "%RC%"=="0" set "RC=2"
goto :done
:usage
echo Usage: Run-GPU.cmd [--check ^| --synthetic] [--y410]
echo --check is probe-only and cannot be combined with --y410.
exit /b 1
:unwritable
echo Extract all files to a writable local folder and retry.
if "%MODE%"=="desktop" pause
exit /b 1
:done
echo.
type "%REPORT%"
echo.
echo Report: %REPORT%
echo Share only the text report after reviewing it.
if "%MODE%"=="desktop" pause
exit /b %RC%
