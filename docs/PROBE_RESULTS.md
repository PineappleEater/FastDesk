# Hardware Video Pipeline Benchmarks

Date: 2026-12-06  
Test Hardware:

- **macOS (Apple Silicon)**: Apple M4 Pro · macOS 27.0.1 · Built-in Liquid Retina XDR (`3024×1964`)
- **Windows (Blackwell)**: Windows 11 Workstation · NVIDIA GeForce RTX 5090 Laptop GPU · FFmpeg 9.0.1 · Apollo v0.4.6

Standalone benchmark source: [probes/probe1-mac-vt444/](../probes/probe1-mac-vt444/)

---

## 1. Apple Silicon `VideoToolbox` HEVC 4:4:4 Hardware Encode & Local Decode

Input: `ScreenCaptureKit`-compatible `32BGRA` `IOSurface` (zero CPU colorspace conversion), `RealTime = YES`, `AllowFrameReordering = NO`, target bitrate `80 Mbps`. Every output bitstream was inspected directly with `ffprobe` to verify actual chroma subsampling and color range rather than trusting encoder return codes.

| Profile & Resolution | Low-Latency RC | Verified Bitstream (`ffprobe`) | Encode Latency (avg / max) | Sustained Throughput | Process CPU (1-core %) | Local VideoToolbox Decode |
| --- | :---: | --- | ---: | ---: | ---: | ---: |
| `HEVC_Main_AutoLevel` (`2560×1600`) | Off | `Main / yuv420p / tv` | — | **192.1 fps** | 4.5% | 3.60 ms |
| `HEVC_Main444_AutoLevel` 8-bit (`2560×1600`) | Off | `Rext / yuv444p / tv` | — | **191.7 fps** | 4.8% | 4.60 ms |
| `HEVC_Main44410_AutoLevel` 10-bit (`2560×1600`) | Off | `Rext / yuv444p10le / tv` | — | **157.5 fps** | 5.5% | 4.50 ms |
| `HEVC_Main444_AutoLevel` 8-bit (`2560×1600`) | On | Silently downgrades to `Main / yuv420p / tv` | 12.24 / 12.80 ms | 83.5 fps | 2.7% | Verified |
| `HEVC_Main42210_AutoLevel` 10-bit (`2560×1600`) | On | Silently downgrades to `Main / yuv420p / tv` | 10.65 / 10.80 ms | 109.6 fps | — | Verified |
| **`HEVC_Main44410_AutoLevel` 10-bit (`2560×1600`)** | **On** | **`Rext / yuv444p10le / pc (Full) / bt709`** | **11.01 / 12.81 ms** | **110.4 fps** | **3.4%** | **6.98 ms** |
| `HEVC_Main44410_AutoLevel` 10-bit (`3024×1964`) | On | `Rext / yuv444p10le / pc (Full) / bt709` | 15.25 / 16.44 ms | 76.9 fps | — | 10.80 ms |

### Key Platform Findings

1. **Silent 4:2:0 Downgrade under Low-Latency Rate Control**: When `kVTVideoEncoderSpecification_EnableLowLatencyRateControl = YES` is enabled on Apple Silicon, `HEVC_Main444_AutoLevel` (8-bit 4:4:4) and `HEVC_Main42210_AutoLevel` succeed without error while silently emitting `Main 4:2:0 Limited Range (tv)`. **Only `HEVC_Main44410_AutoLevel` (10-bit 4:4:4) preserves true 4:4:4 chroma and outputs Full Range (`pc`) Rec.709**, avoiding limited-range contrast washout.
2. **Hardware Acceleration Property False Negative**: With `EnableLowLatencyRateControl` enabled, `VTSessionCopyProperty(UsingHardwareAcceleratedVideoEncoder)` returns `-12900` (`kVTPropertyNotSupportedErr`), yet measured single-core CPU usage is **3.4%** at `2560×1600 @ 110.4 fps`, confirming dedicated Apple Media Engine hardware execution.

---

## 2. Cross-Platform Hardware Decode Interoperability

### macOS Encode → Windows Hardware Decode

Both M4 Pro bitstreams (`m4_hevc_444_10bit.h265` as `Rext / yuv444p10le / pc / bt709` and `hevc_444_bgra_hw.h265` as `Rext / yuv444p`) were transferred to the Windows RTX 5090 workstation and decoded with FFmpeg 9.0.1:

- `ffmpeg -hwaccel d3d11va` (Windows native D3D11VA path): **Exit code 0, 0 warnings** on both bitstreams.
- `ffmpeg -hwaccel cuda` (NVIDIA NVDEC path): **Exit code 0, 0 warnings** on both bitstreams.

### Windows NVENC Encode → macOS Hardware Decode

- Windows RTX 5090 Apollo host advertises `ServerCodecModeSupport = 2032385` (`0x1F0301`), supporting **HEVC 10-bit YUV 4:4:4 + RFI + Spatial AQ** and **AV1 10-bit**.
- Live streaming sessions (`2560×1600 @ 120 Hz`, `HEVC 10-bit 4:4:4`) decode natively on Apple M4 Pro via `VideoToolbox` / `AVSampleBufferDisplayLayer` (local decode benchmark `4.50–6.98 ms/frame`, live decode verified at `117.8 fps` with zero dropped frames).

---

## 3. macOS `CGVirtualDisplay` Runtime Verification

Runtime reflection checks on macOS 27.0.1 confirm availability of the core virtual display classes (`CGVirtualDisplay`, `CGVirtualDisplayDescriptor`, `CGVirtualDisplaySettings`, `CGVirtualDisplayMode`, including HiDPI, custom refresh rates, and color transfer functions) for planned native macOS host integration.
