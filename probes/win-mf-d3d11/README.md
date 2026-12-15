# Windows Media Foundation D3D11 input probe

This standalone probe feeds synthetic 1280×720 NV12 frames at a declared 60 Hz and 8 Mb/s to a hardware H.264 or HEVC Media Foundation encoder. It opens a D3D11 device on the selected adapter without starting desktop capture or changing display settings.

Build from the repository root in an x64 Developer PowerShell with MSVC and the Windows SDK.

```powershell
$probeDir = Join-Path ([System.IO.Path]::GetTempPath()) 'fastdesk-mf-d3d11-probe'
New-Item -ItemType Directory -Force -Path $probeDir | Out-Null
$probeFlags = @(
    '/nologo', '/std:c++17', '/EHsc', '/O2', '/W4', '/WX', '/MT',
    "/Fo$probeDir\probe.obj", "/Fe$probeDir\probe.exe", 'probes/win-mf-d3d11/probe.cpp',
    '/link', 'd3d11.lib', 'dxgi.lib', 'mf.lib', 'mfplat.lib', 'mfuuid.lib', 'ole32.lib'
)
cl @probeFlags
& "$probeDir\probe.exe" --frames 240 --runs 5
```

The probe prints the DXGI adapter indices and LUIDs. By default it prefers the first Intel hardware adapter. Use `--adapter` to select another hardware adapter from the list and `--codec h264` or `--codec hevc` to test only one codec. `--help` lists all options. Each run creates a fresh encoder instance from the same LUID-filtered hardware MFT for both paths. The run order alternates to reduce warmup bias.

- `cpu_buffer` copies the synthetic NV12 bytes into an MF memory buffer per sample.
- `gpu_surface` binds the selected D3D11 device through `IMFDXGIDeviceManager` and wraps a preloaded NV12 texture in an MF DXGI surface buffer per sample. The eight input textures stay alive throughout the probe and are read-only after upload.

Each line reports accepted input frames, nonempty output samples, encoded bytes, clean points, and output format changes. Wall time includes stream start, submission and drain. Process CPU time sums user and kernel time. CPU percent expresses that time relative to one logical CPU. `first_ms` is elapsed time to the first nonempty output sample. A codec or input failure returns a nonzero exit code and names the failing operation and HRESULT. The other path is still attempted where available.

The measurements exclude input generation, initial texture upload, and encoder configuration. The MFT runs as quickly as it accepts input, so output throughput can exceed the frame rate in the media type. Live desktop capture, GPU color conversion and scaling, transport, and driver-internal copies are outside the measurement.
