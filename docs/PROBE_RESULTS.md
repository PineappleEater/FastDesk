# Stage 0 技术探针实测报告

日期：2026-12-06  
测试硬件：
* **Mac 端**：Apple M4 Pro · macOS 27.0.1 (Build 26A434) · 内置 Liquid Retina XDR (`3024×1964`)
* **Windows 端**：`laptop-rog-windows` (`win5090`) · NVIDIA GeForce RTX 5090 Laptop GPU (Blackwell) + Intel Graphics · FFmpeg 9.0.1 · Apollo v0.4.6

---

## 探针 1：macOS 虚拟主屏 + VideoToolbox HEVC 4:4:4 硬编 + 跨端 RTX 5090 硬解

源码位置：[probes/probe1-mac-vt444/](../probes/probe1-mac-vt444/)

### 1. `CGVirtualDisplay`（macOS 超级屏底层）
在 macOS 27.0.1 上做无闪烁运行时反射检查，全部核心私有类完好可用：
* `CGVirtualDisplay`（21 个方法，含 `initWithDescriptor:`、`applySettings:`、`displayID`、`hiDPI`、`maxPixelsWide`/`maxPixelsHigh`）
* `CGVirtualDisplayDescriptor`（34 个方法）
* `CGVirtualDisplaySettings`（12 个方法，含 `hiDPI`、`setModes:`）
* `CGVirtualDisplayMode`（7 个方法，含 `initWithWidth:height:refreshRate:transferFunction:`）

**结论**：macOS 自适应虚拟主屏（含 HiDPI / 120Hz）可行性确认。

### 2. M4 Pro `VideoToolbox` HEVC 4:4:4 硬件编码基准（输入 `32BGRA` 零转换 IOSurface）

| 配置（`2560×1600`, RealTime, No-B, 80 Mbps） | LowLatencyRC | `ffprobe` 真实输出格式 | 单帧延迟（avg / max） | 持续吞吐 | 进程 CPU（单核占比） | Mac 本地硬解 |
|---|---:|---|---:|---:|---:|---|
| `HEVC_Main_AutoLevel` | 关闭 | `Main / yuv420p / tv` | — | **192.1 fps** | 4.5% | YES (3.6 ms) |
| `HEVC_Main444_AutoLevel` (8-bit) | **关闭** | **`Rext / yuv444p / tv`** | — | **191.7 fps** | **4.8%** | YES (4.6 ms) |
| `HEVC_Main44410_AutoLevel` (10-bit) | **关闭** | **`Rext / yuv444p10le / tv`** | — | **157.5 fps** | **5.5%** | YES (4.5 ms) |
| `HEVC_Main444_AutoLevel` (8-bit) | 开启 | ⚠️ **静默降级 `Main / yuv420p / tv`** | 12.24 / 12.80 ms | 83.5 fps | 2.7% | YES |
| `HEVC_Main42210_AutoLevel` (10-bit) | 开启 | ⚠️ **静默降级 `Main / yuv420p / tv`** | 10.65 / 10.80 ms | 109.6 fps | — | YES |
| **`HEVC_Main44410_AutoLevel` (10-bit)** | **开启** | **`Rext / yuv444p10le / pc (Full) / bt709`** | **11.01 / 12.81 ms** | **110.4 fps** | **3.4%** | **YES (6.98 ms)** |
| `HEVC_Main44410_AutoLevel` (`3024×1964`) | 开启 | **`Rext / yuv444p10le / pc (Full) / bt709`** | **15.25 / 16.44 ms** | **76.9 fps** | — | YES (10.8 ms) |

### 3. 探针抓出的两个关键工程暗坑（已定死规避规则）
1. **Apple 低延迟码控静默降级坑**：启用 `kVTVideoEncoderSpecification_EnableLowLatencyRateControl = YES` 时，`HEVC_Main444_AutoLevel`（8-bit 4:4:4）与 `HEVC_Main42210_AutoLevel` 会**不报错地静默降级为 4:2:0 Limited Range (`tv`)**；**只有 `HEVC_Main44410_AutoLevel`（10-bit 4:4:4）保持真 4:4:4 且自动输出 Full Range (`pc`) Rec.709**！
2. **属性查询假阴性坑**：开启 `EnableLowLatencyRateControl` 后，`VTSessionCopyProperty(UsingHardwareAcceleratedVideoEncoder)` 返回 `-12900 (kVTPropertyNotSupportedErr)`，但实测进程 CPU 仅 **3.4% 单核** 即可跑出 110 fps @ 2560×1600 10-bit 4:4:4，确认为 100% Apple Media Engine 硬件编码。

**macOS Host 默认编码策略拍板**：
* 优先采用 **`HEVC_Main44410_AutoLevel`（10-bit YUV 4:4:4 Full-Range Rec.709）**——在 `2560×1600` 下稳跑 110–157 fps、全流程零 CPU 色彩转换（直接吃 ScreenCaptureKit `32BGRA` IOSurface）、且从源头根治 Limited Range 发灰问题。

### 4. 跨端真机硬解互通验证（M4 Pro 硬编 → RTX 5090 硬解）
将 M4 Pro 产出的 `m4_hevc_444_10bit.h265`（`Rext / yuv444p10le / pc / bt709`）与 `hevc_444_bgra_hw.h265`（`Rext / yuv444p`）拷贝至 `win5090`，分别使用 FFmpeg 9.0.1 硬件解码验证：
* `ffmpeg -hwaccel d3d11va`（Windows 原生 D3D11VA，FastDesk Windows 控制端实际路径）：**两路均 `RC=0`、0 警告**。
* `ffmpeg -hwaccel cuda`（NVDEC）：**两路均 `RC=0`、0 警告**。

### 5. 反向链路状态（RTX 5090 硬编 → M4 Pro 硬解）
已在同日 Apollo v0.4.6 部署中实测确认：
* `win5090` RTX 5090 NVENC 已广告 `ServerCodecModeSupport = 2032385 (0x1F0301)`，完整支持 **`HEVC 10-bit YUV 4:4:4 + RFI + Spatial AQ`** 与 **`AV1 10-bit`**。
* M4 Pro VideoToolbox 原生硬解 HEVC 10-bit 4:4:4（6.98 ms / 帧）。

---

## 下一步：探针 2 与开发环境准备

1. **本机待补开发工具**（进入 Stage 1 前）：
   * Rust 工具链（`rustup`：`rustc` / `cargo`）
   * `cmake`（编译 `moonlight-common-c`）
2. **探针 2（待执行）**：验证 Tauri v2 + 原生 Metal 120Hz 窗口 + `48×48 pt` 透明跟随悬浮球子窗的焦点与帧率表现。
