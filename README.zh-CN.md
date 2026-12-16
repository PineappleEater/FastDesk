<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/brand-lockup-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/brand-lockup-light.svg" />
    <img src="assets/github/brand-lockup-light.svg" alt="FastDesk" width="230" />
  </picture>
  <p>
    <strong>120Hz HEVC 10-bit 4:4:4 跨平台远程桌面，显存零拷贝渲染与直连优先加密 P2P。</strong>
  </p>
  <p>
    <a href="https://github.com/PineappleEater/FastDesk/releases/latest"><img src="https://img.shields.io/github/v/release/PineappleEater/FastDesk?style=flat&labelColor=1f2328&color=0071e3&label=release" alt="最新版本" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-57606a?style=flat&labelColor=1f2328" alt="GPL-3.0 协议" /></a>
    <a href="https://github.com/PineappleEater/FastDesk/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/PineappleEater/FastDesk/release.yml?style=flat&labelColor=1f2328&label=build" alt="构建状态" /></a>
  </p>
  <p>
    <a href="https://fastdesk.pages.dev">在线交互演示</a>
    &nbsp;&middot;&nbsp;
    <a href="#下载安装">下载安装</a>
    &nbsp;&middot;&nbsp;
    <a href="#系统架构">系统架构</a>
    &nbsp;&middot;&nbsp;
    <a href="#硬件管线实测数据">硬件实测</a>
    &nbsp;&middot;&nbsp;
    <a href="CHANGELOG.md">更新日志</a>
    &nbsp;&middot;&nbsp;
    <a href="README.md">English</a>
  </p>
</div>

<p align="center">
  <a href="https://fastdesk.pages.dev">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/github/hero-dark.webp" />
      <source media="(prefers-color-scheme: light)" srcset="assets/github/hero-light.webp" />
      <img src="assets/github/hero-light.webp" alt="FastDesk 120Hz 10-bit 4:4:4 远程桌面串流与控制中心" width="100%" />
    </picture>
  </a>
</p>
<p align="center">
  <sub>原生 120Hz GPU 渲染窗口、半透明控制中心、虚拟显示器与实时遥测 &middot; <a href="https://fastdesk.pages.dev">在浏览器中体验交互演示 &rarr;</a></sub>
</p>

## 为什么做 FastDesk

多数远程桌面工具很难同时兼顾办公体验与高刷画质：商业客户端免费版通常将帧率限制在 30–60 fps，使用 4:2:0 色度压缩并经由云端中继转发；传统游戏串流工具（如 Moonlight 与 Sunshine）具备高刷硬件视频管线，但缺少多设备发现、图文剪贴板与文件传输、Cmd↔Ctrl 快捷键映射以及移动端办公交互。

FastDesk 将**自研单路 QUIC 120Hz 原生硬件媒体内核（`FastDesk Core`）**与**本地优先的跨端控制台**结合在同一套工具中：

- **FastDesk Core 原生单路 120Hz 内核（默认）** — 内置跨平台原生采集与硬件编码（Windows 经 `DXGI Desktop Duplication → NVENC / MediaFoundation`，双显卡本内置单 pass 24-bit RGB 紧致打包 + 3-slot `STAGING` DMA 稳跑 110–120Hz 物理屏；macOS 经 `ScreenCaptureKit → VideoToolbox`），解码端显存零拷贝直出（macOS `VideoToolbox → AVSampleBufferDisplayLayer`，Windows `MediaFoundation D3D11VA Y410 → DXGI SwapChain`）；单条加密 `iroh` QUIC 连接承载全部视音频、键鼠与控制信令，内置交错 XOR-FEC 与抗抖动自适应码率，**无需额外安装 Sunshine/Apollo**，并保留 Apollo 兼容引擎作一键后备。
- **超级屏 / 物理隐私屏双主力模式与逐屏开关（Windows 被控端）** — 原生集成 `SudoVDA` 虚拟显示驱动，默认进入单一 120Hz **超级屏**（匹配客户端分辨率/120Hz 并自动熄灭远端物理屏），支持 `<3 s` 自由往返热切 **物理屏**（顶栏盾牌 `<5 ms` 切换 `WDA_EXCLUDEFROMCAPTURE` 系统防窥黑幕），折叠区按需提供 **虚拟扩展屏**，控制中心内置每个显示器的独立开启/关闭开关；断开会话时自动清理虚拟屏并恢复物理显示器。
- **多显示器顶栏 Tab 热切与双窗口同时看多屏** — 自动枚举 Windows 与 macOS 被控端全部活跃与已关闭显示器；支持 Liquid Glass 顶栏标签或快捷键（`⌃⌘1..9` / `Ctrl+Alt+1..9`）`<10 ms` 无断线切换，并支持一键弹出**独立原生副窗口**同时观看并操作多个远端屏幕（接入双显示器时自动停靠到本机副屏）。
- **跨平台真 10-bit 4:4:4 全范围色彩 + 专业编解码规则** — 建连前自动探测本机真实硬件解码能力：**Apple Silicon**（`VideoToolbox` + Metal）与 **Windows x64**（`D3D11VA` `DXGI_FORMAT_Y410`，已在 NVIDIA RTX 与 Intel Core Ultra 真机验证）均原生硬解 `HEVC 10-bit 4:4:4` Full Range（`yuv444p10le`，Rec.709），老显卡与 Intel Mac 自动回落 `4:2:0` 或 `H.264` 杜绝黑屏；折叠区内置可选专业编解码规则（`HEVC / H.264 / AV1`、色深、色度、色彩范围、FEC、VFR）零重启即时生效。
- **内置后台 `Sidecar` 服务（`:27995`）与 `~0.7 s` 锁屏免密解锁** — 提供双向图文剪贴板、文件快传、实时桌面预览、远端 DPI 缩放，以及本地加密凭据驱动的 Windows 11 锁屏一键快速解锁（约 `0.7 s`，键入期间自动屏蔽远端意外输入，凭据永不离机）。
- **直连优先、端到端加密 P2P** — 并发探测局域网 `mDNS`、路由局域网和 `iroh` QUIC 点对点通道，支持物理网卡绕过 VPN TUN。本地 125-bit 随机密钥经 `PBKDF2-100k`、`BLAKE3` 与 `ChaCha20Poly1305` 派生加密，结合 `Ed25519` 设备白名单校验，无需注册第三方账号。桌面端可关闭中继转发，也可[配置自建中继](#可选自建盲中继)。
- **原生 iOS、iPadOS 与 Android 客户端** — 共享同一套 Rust P2P 内核，Apple 端采用 SwiftUI 与 `AVSampleBufferDisplayLayer` 硬解，Android 端采用 Jetpack Compose 与 `MediaCodec` 硬解。

### 方案定位对比

| 能力项 | FastDesk | Moonlight + Apollo | RustDesk / Parsec |
| --- | :---: | :---: | :---: |
| 免费 120Hz HEVC 10-bit 4:4:4 | 支持（Apple Silicon + Windows `Y410`，其余机型自动协商回落） | 支持 | 付费 / 默认 4:2:0 |
| 内置单路 QUIC 原生被控内核（Win + Mac） | 支持（`FastDesk Core` + Apollo 后备） | 需另装宿主端 | 内置 |
| 超级屏 + 隐私盾牌 + 多屏 Tab / 双窗口 / 逐屏开关 | 内置 | 仅主机端 / 单窗口 | 部分支持 / 付费 |
| 本地密钥 P2P + 自建盲中继 | 内置 | 需自行配 VPN / 端口映射 | 云端中继 / 自建 |
| 剪贴板、文件、DPI 与 Cmd↔Ctrl | 内置（`Sidecar`） | 仅主机端 / 手动配置 | 部分支持 |

## 10-bit 4:4:4 与 4:2:0 画质对比

常见远控默认采用 `4:2:0` 色度抽样：亮度（`Y`）虽保持原分辨率，但水平与垂直色度（`Cb/Cr`）分辨率各减半，深色编辑器里的高饱和红、蓝、青字符及细笔画中文容易出现色度溢色与发虚。下图基于真实 `libx265` HEVC 编解码回环生成（`yuv444p10le` Full Range 对比 `yuv420p` Limited Range），底部两张放大图截取自完全相同的坐标区域（4× 像素邻近放大）。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/chroma-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/chroma-light.webp" />
    <img src="assets/github/chroma-light.webp" alt="真实 libx265 HEVC 10-bit 4:4:4 与 8-bit 4:2:0 子像素文字与中文清晰度对比" width="100%" />
  </picture>
</p>

## 硬件管线实测数据

编解码微基准在 Apple Silicon（macOS，`ScreenCaptureKit` `32BGRA` IOSurface 零 CPU 色彩转换输入）上实测；跨平台码流硬件解码兼容性在 Windows 11 NVIDIA RTX 显卡上经 FFmpeg `D3D11VA` / `NVDEC` 验证通过（`RC=0`，零警告）。完整探针源码与 `ffprobe` 输出见 [docs/PROBE_RESULTS.md](docs/PROBE_RESULTS.md)。

| 编码配置 | `ffprobe` 真实码流格式 | 编码表现 | CPU | 硬解（VT）\*\* |
| --- | --- | ---: | ---: | --- |
| `Main44410 · 2560×1600 (LL)` | `yuv444p10le · Full · bt709` | **11.01 ms**（110.4 fps） | **3.4%** | **6.98 ms** · D3D11VA&nbsp;✓ |
| `Main44410 · 2560×1600 (Std)` | `yuv444p10le · tv` | **157.5 fps** | **5.5%** | **4.50 ms** · D3D11VA&nbsp;✓ |
| `Main44410 · 3024×1964 (LL)` | `yuv444p10le · Full · bt709` | **15.25 ms**（76.9 fps） | — | **10.8 ms** |
| `Main444 8-bit · 2560×1600 (LL)` | Apple Silicon 会静默降级为 `4:2:0 tv`\* | 12.24 ms（83.5 fps） | 2.7% | — |

<sub>\* 在 Apple Silicon 上开启低延迟码控 `(LL)` 时，8-bit 4:4:4 与 10-bit 4:2:2 会静默降级为 `Main 4:2:0 Limited Range`。Apple Silicon 编码探针锁定为 `HEVC_Main44410_AutoLevel`，以保证真 4:4:4 Full Range 输出。<br />\*\* 硬解耗时为 macOS 本地 VideoToolbox 实测值；`D3D11VA ✓` 表示已在 Windows 11 NVIDIA RTX 显卡上通过 FFmpeg 零警告硬解验证。</sub>

## 系统架构

FastDesk 将**实时 GPU 媒体数据面**与**控制台界面控制面**解耦。桌面端视频流直接渲染在原生 `NSWindow`（macOS）或 `Win32` 窗口（Windows）中，Tauri v2 仅负责设备控制台与透明子窗口控制条，不介入视频帧传输与绘制。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/architecture-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/architecture-light.svg" />
    <img src="assets/github/architecture-light.svg" alt="FastDesk 双平面显存零拷贝架构图" width="100%" />
  </picture>
</p>

<details>
<summary><strong>界面预览：桌面控制台与 iPadOS / iPhone 原生客户端</strong></summary>
<br />
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/console-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/console-light.webp" />
    <img src="assets/github/console-light.webp" alt="FastDesk 桌面设备控制台" width="100%" />
  </picture>
</p>
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/mobile-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/mobile-light.webp" />
    <img src="assets/github/mobile-light.webp" alt="FastDesk iPadOS 与 iPhone 原生客户端" width="92%" />
  </picture>
</p>
</details>

完整的侧通道 HTTP REST 接口、传输隧道与加密域隔离规范见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) 与 [apps/mobile/README.md](apps/mobile/README.md)。

## 下载安装

所有平台安装包均由 GitHub Actions 自动构建并附带 `SHA256SUMS.txt`，桌面端内置应用内检查与校验更新。

| 平台 | 下载包 | 系统要求与说明 |
| --- | --- | --- |
| **macOS**（Apple Silicon） | [FastDesk-macOS-arm64.dmg](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg) | macOS 13+，静态链接 OpenSSL/Opus（无外部依赖）。尚未经 Apple 公证，首次打开请在「系统设置 → 隐私与安全性」允许一次（或执行 `xattr -cr /Applications/FastDesk.app`）。 |
| **Windows**（x64） | [FastDesk-Setup-x64.exe](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe) / [绿色压缩包](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Windows-x64.zip) | Windows 10/11。`Setup.exe` 自动引导 Apollo、SudoVDA 虚拟屏与无窗口 `Sidecar` 服务；绿色压缩包作被控端时需手动运行 `bootstrap_host.ps1` 或已有 Apollo/Sunshine。 |
| **iOS / iPadOS** | [FastDesk-iOS.ipa](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa) | iOS 16+ 未签名 `.ipa`，可使用个人免费 Apple ID 通过 Sideloadly、AltStore 或 SideStore 签名安装，或使用 Xcode 编译直装。 |
| **Android** | [FastDesk-Android-universal.apk](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk) | Android 8.0+（`minSdk 26`，`arm64-v8a` 与 `x86_64`），内置 Rust P2P 内核与 `MediaCodec` 硬解。签名证书变化时无法覆盖安装。请先妥善保存工作区信息，再卸载旧版、安装新版并重新配对。详见[安卓升级说明](apps/mobile/ANDROID_RELEASE.md)。 |
| **Linux 盲中继**（可选） | [fastdesk-server-linux-x64](https://github.com/PineappleEater/FastDesk/releases/latest/download/fastdesk-server-linux-x64) | 可选部署的自建盲信令（`:3341`）与 `iroh` 中继服务（`:3340`），用于严格对称 NAT 环境。Linux 桌面端暂未支持。 |

### 快速上手

1. **安装应用**：在主控与被控设备上安装 FastDesk（被控端要求见下方支持矩阵）。
2. **扫码配对**：打开右上角盾牌图标进入工作区面板，使用自动生成的 125-bit 本地密钥，在另一台设备上扫描二维码或粘贴 `fastdesk://join?data=...` 链接。
3. **开始连接**：设备会自动通过局域网 `mDNS` 或点对点链路上线，点击设备预览卡片即可进入 120Hz 远控窗口。

### 硬件与系统兼容性矩阵

FastDesk Core 会在启动和建连握手时自动探测本机硬件编解码能力。下表明确区分**真机实测验证通过**与**基于标准系统接口自动适配（欢迎社区反馈）**：

| 角色 / 平台 | 验证状态 | 编解码与显示能力说明 |
| --- | :---: | --- |
| **Windows 11 被控端（NVIDIA RTX / NVENC）** | **真机验证** | 原生 `DXGI → NVENC` 零拷贝（同卡 120Hz）与双显卡本单 pass 24-bit RGB 紧致打包 + 3-slot `STAGING` DMA（`111+ fps`），实测 `2560×1600 @ 120Hz` HEVC 10-bit 4:4:4 / 4:2:0 / H.264；单一 `SudoVDA` 超级屏、`<5 ms` 物理防窥黑幕（`WDA_EXCLUDEFROMCAPTURE`）、逐屏开关、多屏 Tab 热切与双窗口并发采集；Session 0 系统服务与 `~0.7 s` 锁屏一键解锁。 |
| **Windows 10/11 被控端（Intel 核显 / AMD）** | **Intel 真机验证 / AMD 自动回退** | 自动启用 MediaFoundation 硬件 HEVC/H.264 编码与 `ICodecAPI` 动态码率（已在 Intel Core Ultra 核显 `VEN_8086` 真机验证），欢迎 AMD 社区反馈。 |
| **macOS 被控端（Apple Silicon，macOS 13+）** | **真机验证** | 应用进程内原生 `ScreenCaptureKit → VideoToolbox`（`FastDesk Core`），输出真 Full-Range BT.709 HEVC 10-bit 4:4:4 / 4:2:0 / H.264 与多显示器采集；仅需授予录屏与辅助功能权限，无需额外安装 Sunshine。 |
| **macOS 主控端（Apple Silicon）** | **真机验证** | `VideoToolbox → AVSampleBufferDisplayLayer` 零拷贝 120Hz HEVC 10-bit 4:4:4，支持独立原生副窗口（双窗口同时看多屏）。 |
| **macOS 主控端（Intel）** | **自动协商** | 根据 `VTIsHardwareDecodeSupported` 自动降级为 `HEVC 10-bit/8-bit 4:2:0` 或 `H.264`。 |
| **Windows 主控端（x64）** | **真机验证（NVIDIA + Intel）** | 零拷贝 `MediaFoundation D3D11VA → DXGI SwapChain` 原生主窗口与独立副窗口；自动协商**真 10-bit 4:4:4 Full-Range（`DXGI_FORMAT_Y410`）**全真原色硬解（RTX 5090 实测 `1.0 ms/帧`，Intel Core Ultra 核显 `4.7 ms/帧`），老显卡自动回落 `P010` 4:2:0 或 `H.264`。 |
| **iOS / iPadOS / Android 客户端** | **构建与核心验证** | 共享 Rust 内核优先连接 FastDesk Core，兼容 Apollo/Moonlight 回退。iOS 使用 `AVSampleBufferDisplayLayer`，Android 使用 `MediaCodec`。 |
| **Linux** | **仅自建中继** | 提供独立 `fastdesk-server` 盲中继与信令二进制（`x86_64`）；Linux 桌面主/被控端暂未支持。 |

## 跨系统键鼠映射

| 连接方向 | 映射策略 |
| --- | --- |
| **macOS → Windows** | `Cmd` 自动映射为 `Ctrl`，覆盖 18 个常用快捷键（`A B C F I K L N O P R S T V W X Y Z`）；物理 `Ctrl + C / D / Z` 原样透传至远端终端；`Cmd + Q / H / Tab` 默认保留在本机。 |
| **Windows → macOS** | `Ctrl` 自动映射为 `Cmd`，覆盖相同的 18 个快捷键；物理 `Alt` 映射为 `Option`；`Alt + Tab` 默认保留在本机。 |
| **同系统互控**（`macOS ↔ macOS`、`Win ↔ Win`） | 原生键位透传，随时可在控制中心切换为物理键位直通或开启应用切换键透传。 |

## 可选自建盲中继

FastDesk 优先直连。默认工作区通过 `http://39.108.69.118:3341` 进行盲化设备发现，并启用深圳（阿里云）公共盲中继 `http://39.108.69.118:3340` 转发端到端加密的 QUIC 流量。

桌面端开启**仅点对点直连**会关闭中继转发。设备发现和 STUN 探测仍可能访问公共服务。单独停用默认公共节点后，如果没有其他候选节点，或自动探测全部失败，客户端仍可回退到 `iroh` 默认公共中继。

如需在 Linux VPS 上自建中继与信令服务，可运行以下脚本。

```bash
# 在你的本地电脑运行（通过 SSH 自动部署并配置 Linux VPS 的 systemd；
# 请提前在 VPS 防火墙放行 TCP 3340 中继与 3341 盲信令端口）
bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10
```

也可不克隆仓库，直接在 VPS 上运行下载好的独立二进制（运行本身仅占约 15–30 MB 内存；若用部署脚本在低内存机器部署且 GitHub 下载受限，可传 `--bin ./fastdesk-server-linux-x64`）：

```bash
chmod +x fastdesk-server-linux-x64
./fastdesk-server-linux-x64 --print-example-config > /etc/fastdesk/server.toml
# 修改 /etc/fastdesk/server.toml 中的 public_relay_url 与 invite_codes 后启动：
./fastdesk-server-linux-x64 --config /etc/fastdesk/server.toml
```

配置好 `public_relay_url` 后，服务启动时（或执行 `./fastdesk-server-linux-x64 --config /etc/fastdesk/server.toml --print-uri`）会直接打印 `fastdesk://relay?data=...` 导入链接。在**工作区 → 自建中继服务器**粘贴导入即可。导入会开启中继转发并保留已有节点。要使用自建服务，请在每台桌面设备上手动选中私有节点、停用公共节点，并核对**信令发现地址**。该地址留空时仍使用公共信令服务。

## 从源码构建

<details>
<summary><strong>macOS、Windows、iOS 与 Android 构建命令</strong></summary>

### 依赖环境

- Rust `1.91+`（`rustup`）、Node.js `20+`、CMake `3.20+`、Git
- **macOS** 桌面端使用 `brew install openssl@3 opus` 安装依赖。
- **Windows** 桌面端需要 Visual Studio Build Tools（MSVC x64）、OpenSSL Win64（`OPENSSL_ROOT_DIR`）与通过 `vcpkg install opus:x64-windows-static-md` 安装的 Opus（`OPUS_ROOT_DIR`）。

### 构建桌面端

```bash
git clone https://github.com/PineappleEater/FastDesk.git
cd FastDesk
bash scripts/setup-deps.sh   # 递归拉取固定版本的 third_party/moonlight-common-c

# 构建前端资源
cd apps/desktop && npm ci && npm run build && cd ../..

# 编译桌面应用与后台 Sidecar
cargo build --release -p fastdesk-desktop -p fastdesk-sidecar
```

macOS 可运行打包脚本生成零外部动态库依赖的 `.app` 与 `.dmg`：

```bash
bash installers/macos/build_dmg.sh
```

### 运行单元测试

```bash
# macOS
cargo test --workspace --exclude fastdesk-render-win

# Windows
cargo test --workspace --exclude fastdesk-render-mac

# 移动端 Rust 核心测试（加密、盲信令、iroh 回环隧道与 C ABI）
(cd apps/mobile/rust-core && cargo test --all-targets)
```

iOS（`xcodegen`）与 Android（`cargo-ndk`）构建说明见 [CONTRIBUTING.md](CONTRIBUTING.md) 与 [apps/mobile/README.md](apps/mobile/README.md)。

</details>

## 致谢

FastDesk 的底层媒体与网络能力得益于以下开源项目：

- [moonlight-common-c](https://github.com/moonlight-stream/moonlight-common-c) — 低延迟 RTP / ENet / FEC 串流协议栈，用于桌面端和移动端的 Apollo/Moonlight 兼容回退
- [Apollo](https://github.com/ClassicOldSong/Apollo)（`SudoVDA` 虚拟显示器驱动协议）与 [Sunshine](https://github.com/LizardByte/Sunshine) — 高刷虚拟显示驱动与兼容主机生态（GPL-3.0）
- [iroh](https://github.com/n0-computer/iroh) — 直连优先的 QUIC 点对点网络与穿透框架
- [Tauri](https://tauri.app) — 轻量跨平台控制台与悬浮覆盖层框架

## 开源协议

FastDesk 基于 **GNU General Public License v3.0** 协议开源，完整条款见 [LICENSE](LICENSE)；面向 iOS / iPadOS App Store 分发的附加例外条款见 [LICENSE-EXCEPTIONS.md](LICENSE-EXCEPTIONS.md)。
