# Windows host MF D3D11 input

Set `FASTDESK_MF_D3D11_INPUT=1` in the capture process environment to opt in to D3D11 surface input when the host uses Media Foundation on an Intel capture adapter. The option preserves existing NVENC selection. Intel MF must be selected through the existing host rules, or explicitly requested with `FASTDESK_FORCE_MF_ENCODER=1` and `FASTDESK_MF_ENCODER_VENDOR=intel` for local testing.

The host uses the capture adapter LUID to select the hardware encoder and binds Media Foundation to the capture device. The D3D11 video processor converts BGRA to NV12. A GPU copy into an MF-allocated sample allows the capture thread to reuse its conversion surface while the encoder retains the submitted sample. Idle frames can reuse the last converted image. D3D11 input selection and fallback are logged to `stderr` (`[FastDesk MF] Selected same-adapter Intel <codec> D3D11 input MFT (LUID=...)`, `[FastDesk MF] Same-adapter Intel D3D11 input unavailable; using CPU input`, and `[FastDesk MF] Switching to CPU input after ...`).

Failures, missing hardware support and DXGI device recreation use CPU input with the negotiated codec. When possible, the host reads back the last valid NV12 image to start the CPU-input encoder immediately. The host can retry surface input after a capture generation or session restarts. The default MF input is a CPU buffer.

## Synthetic integration test

From the repository root, build and run the integration test in an x64 Developer PowerShell with MSVC and the Windows SDK. It needs an Intel D3D11 video device with H.264 and HEVC hardware MFTs. It verifies default selection and unsupported-device fallback, encodes changing synthetic textures through the production converter and pooled samples, requests a mid-stream keyframe, changes bitrate, and injects an invalid surface to verify same-codec CPU recovery. The test creates no desktop capture session.

```powershell
$testDir = Join-Path ([System.IO.Path]::GetTempPath()) 'fastdesk-mf-d3d11-integration'
New-Item -ItemType Directory -Force -Path $testDir | Out-Null
$testFlags = @(
    '/nologo', '/std:c++17', '/EHsc', '/O2', '/MT', '/Gy',
    "/Fo$testDir\integration.obj", "/Fe$testDir\integration.exe", 'probes/win-mf-d3d11/integration.cpp',
    '/link', '/OPT:REF', 'd3d11.lib', 'dxgi.lib', 'mfplat.lib', 'mfuuid.lib', 'ole32.lib',
    'oleaut32.lib', 'user32.lib', 'gdi32.lib', 'avrt.lib', 'winmm.lib', 'advapi32.lib',
    'wtsapi32.lib', 'userenv.lib', 'setupapi.lib'
)
cl @testFlags
if ($LASTEXITCODE -eq 0) { & "$testDir\integration.exe" }
```

The test verifies that the encoder accepts the live bitrate change and continues to output frames. The standalone [NV12 input probe](../../probes/win-mf-d3d11/README.md) compares the two input paths with preloaded textures.
