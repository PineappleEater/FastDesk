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

FastDesk 将**游戏串流级硬件视频管线**与**本地优先的跨端控制台**结合在同一套工具中：

- **显存零拷贝 120Hz 视频管线** — 硬件解码画面直接呈现至原生 GPU 表面（macOS 经 `VideoToolbox → AVSampleBufferDisplayLayer`，Windows 经 `D3D11VA → DXGI SwapChain`），视频帧不经过 WebView 与 CPU 内存拷贝。
- **10-bit 4:4:4 全范围色彩还原** — 在 Apple Silicon 客户端完整保留色度分辨率（`yuv444p10le`，Full Range Rec.709），避免 4:2:0 带来的红蓝发虚与发灰，深色编辑器代码、细笔画中文与 1px 界面边线保持锐利（Windows 客户端当前采用 D3D11VA `NV12` 硬解呈现，10-bit 4:4:4 呈现列入后续计划）。
- **内置后台 `Sidecar` 服务（`:27995`）** — macOS 与 Windows 安装包均内置主控端与无窗口后台 `Sidecar`，提供双向图文剪贴板、文件快传、实时桌面预览与远端控制；在 Windows 主机端配合 Apollo 提供 `SudoVDA` 独立虚拟显示器、物理防窥黑屏与远端 DPI 缩放。
- **直连优先、端到端加密 P2P** — 并发探测局域网 `mDNS`、路由局域网 / 校园网三层直连与 `iroh` QUIC 点对点通道。本地 125-bit 随机密钥经 `PBKDF2-100k`、`BLAKE3` 与 `ChaCha20Poly1305` 派生加密，结合 `Ed25519` 设备白名单校验，无需注册第三方账号。默认情况下 `iroh` 会使用 n0 公共 STUN/中继信令辅助 NAT 穿透（业务流全程端到端 QUIC 加密）；开启**仅直连**或部署**自建盲中继**即可完全不经过第三方中继。
- **原生 iOS、iPadOS 与 Android 客户端** — 共享同一套 Rust P2P 内核，Apple 端采用 SwiftUI 与 `AVSampleBufferDisplayLayer` 硬解，Android 端采用 Jetpack Compose 与 `MediaCodec` 硬解。

### 方案定位对比

| 能力项 | FastDesk | Moonlight + Apollo | RustDesk / Parsec |
| --- | :---: | :---: | :---: |
| 免费 120Hz HEVC 10-bit 4:4:4 | 支持（macOS 客户端） | 支持 | 付费 / 默认 4:2:0 |
| 显存零拷贝原生 GPU 窗口 | 支持 | 支持 | 部分支持 |
| 本地密钥 P2P + 自建盲中继 | 内置 | 需自行配 VPN / 端口映射 | 云端中继 / 自建 |
| 剪贴板、文件、虚拟屏与 Cmd↔Ctrl | 内置（`Sidecar`） | 仅主机端 / 手动配置 | 部分支持 |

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

编解码微基准在 Apple M4 Pro（macOS，`ScreenCaptureKit` `32BGRA` IOSurface 零 CPU 色彩转换输入）上实测；跨平台码流硬件解码兼容性在 Windows 11（NVIDIA RTX 5090 Laptop GPU）经 FFmpeg `D3D11VA` / `NVDEC` 验证通过（`RC=0`，零警告）。完整探针源码与 `ffprobe` 输出见 [docs/PROBE_RESULTS.md](docs/PROBE_RESULTS.md)。

| 编码配置 | `ffprobe` 真实码流格式 | 编码表现 | CPU | 硬解（VT）\*\* |
| --- | --- | ---: | ---: | --- |
| `Main44410 · 2560×1600 (LL)` | `yuv444p10le · Full · bt709` | **11.01 ms**（110.4 fps） | **3.4%** | **6.98 ms** · D3D11VA&nbsp;✓ |
| `Main44410 · 2560×1600 (Std)` | `yuv444p10le · tv` | **157.5 fps** | **5.5%** | **4.50 ms** · D3D11VA&nbsp;✓ |
| `Main44410 · 3024×1964 (LL)` | `yuv444p10le · Full · bt709` | **15.25 ms**（76.9 fps） | — | **10.8 ms** |
| `Main444 8-bit · 2560×1600 (LL)` | Apple Silicon 会静默降级为 `4:2:0 tv`\* | 12.24 ms（83.5 fps） | 2.7% | — |

<sub>\* 在 Apple Silicon 上开启低延迟码控 `(LL)` 时，8-bit 4:4:4 与 10-bit 4:2:2 会静默降级为 `Main 4:2:0 Limited Range`。Apple Silicon 编码探针锁定为 `HEVC_Main44410_AutoLevel`，以保证真 4:4:4 Full Range 输出。<br />\*\* 硬解耗时为 macOS 本地 VideoToolbox 实测值；`D3D11VA ✓` 表示已在 Windows 11 RTX 5090 上通过 FFmpeg 零警告硬解验证。</sub>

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
| **Android** | [FastDesk-Android-universal.apk](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk) | Android 8.0+（`minSdk 26`，`arm64-v8a` 与 `x86_64`），内置 Rust P2P 内核与 `MediaCodec` 硬解。当前 CI 发布调试签名包，后续切换正式签名需覆盖重装。 |
| **Linux 盲中继**（可选） | [fastdesk-server-linux-x64](https://github.com/PineappleEater/FastDesk/releases/latest/download/fastdesk-server-linux-x64) | 可选部署的自建盲信令（`:3341`）与 `iroh` 中继服务（`:3340`），用于严格对称 NAT 环境。Linux 桌面端暂未支持。 |

### 快速上手

1. **安装应用**：在主控与被控设备上安装 FastDesk（被控端要求见下方支持矩阵）。
2. **扫码配对**：打开右上角盾牌图标进入工作区面板，使用自动生成的 125-bit 本地密钥，在另一台设备上扫描二维码或粘贴 `fastdesk://join?data=...` 链接。
3. **开始连接**：设备会自动通过局域网 `mDNS` 或点对点链路上线，点击设备预览卡片即可进入 120Hz 远控窗口。

### 被控端主机支持矩阵

| 被控主机系统 | 当前版本实现状态 |
| --- | --- |
| **Windows 被控端** | `FastDesk-Setup-x64.exe` 自动通过 `winget` 安装 [Apollo](https://github.com/ClassicOldSong/Apollo)，配置 `SudoVDA` 虚拟显示器与防窥黑屏，并注册无窗口 `Sidecar` 服务（`:27995`）。绿色压缩包用户可运行包内根目录的 `bootstrap_host.ps1` 或对接已有 Apollo / Sunshine。 |
| **macOS 被控端** | `.dmg` 内置原生 120Hz 零拷贝**主控客户端**与 `Sidecar`（剪贴板、文件、实时预览、P2P 隧道）。由 macOS 向外推流目前需额外安装 [Sunshine](https://github.com/LizardByte/Sunshine)（`:47989`）并授予录屏与辅助功能权限；原生 `ScreenCaptureKit` / `CGVirtualDisplay` 主机编码已在 `probes/probe1-mac-vt444/` 验证通过，列入后续版本集成计划。 |

## 跨系统键鼠映射

| 连接方向 | 映射策略 |
| --- | --- |
| **macOS → Windows** | `Cmd` 自动映射为 `Ctrl`，覆盖 18 个常用快捷键（`A B C F I K L N O P R S T V W X Y Z`）；物理 `Ctrl + C / D / Z` 原样透传至远端终端；`Cmd + Q / H / Tab` 默认保留在本机。 |
| **Windows → macOS** | `Ctrl` 自动映射为 `Cmd`，覆盖相同的 18 个快捷键；物理 `Alt` 映射为 `Option`；`Alt + Tab` 默认保留在本机。 |
| **同系统互控**（`macOS ↔ macOS`、`Win ↔ Win`） | 原生键位透传，随时可在控制中心切换为物理键位直通或开启应用切换键透传。 |

## 可选自建盲中继

日常家庭宽带、热点与校园网下默认采用点对点直连（`iroh` 默认使用 n0 公共 STUN/中继信令辅助 NAT 打洞，传输内容全程端到端 QUIC 加密）。如需完全避免第三方中继或在严格对称 NAT 环境下使用，可开启**仅直连**，或在自有 Linux VPS 部署轻量盲中继（限制 `128 MB` 内存，仅转发密文，不可见设备名与视频内容）：

```bash
# 在你的本地电脑运行（通过 SSH 自动部署并配置 Linux VPS 的 systemd；
# 请提前在 VPS 防火墙放行 TCP 3340 中继与 3341 盲信令端口）
bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10
```

也可不克隆仓库，直接在 VPS 上运行下载好的独立二进制：

```bash
chmod +x fastdesk-server-linux-x64
./fastdesk-server-linux-x64 --config /etc/fastdesk/server.toml
```

部署脚本会输出一条 `fastdesk://relay?data=...` 导入链接，粘贴到**工作区 → 自建中继服务器**即可生效。

## 从源码构建

<details>
<summary><strong>macOS、Windows、iOS 与 Android 构建命令</strong></summary>

### 依赖环境

- Rust `1.91+`（`rustup`）、Node.js `20+`、CMake `3.20+`、Git
- **macOS**（所有本地构建均必需）：`brew install openssl@3 opus`
- **Windows**（所有本地构建均必需）：Visual Studio Build Tools（MSVC x64）、OpenSSL Win64（`OPENSSL_ROOT_DIR`）与通过 `vcpkg install opus:x64-windows-static-md` 安装的 Opus（`OPUS_ROOT_DIR`）

### 构建桌面端

```bash
git clone https://github.com/PineappleEater/FastDesk.git
cd FastDesk
bash scripts/setup-deps.sh   # 递归拉取 third_party/moonlight-common-c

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
cd apps/mobile/rust-core && cargo test --all-targets
```

iOS（`xcodegen`）与 Android（`cargo-ndk`）构建说明见 [CONTRIBUTING.md](CONTRIBUTING.md) 与 [apps/mobile/README.md](apps/mobile/README.md)。

</details>

## 致谢

FastDesk 的底层媒体与网络能力得益于以下开源项目：

- [moonlight-common-c](https://github.com/moonlight-stream/moonlight-common-c) — 低延迟 RTP / ENet / FEC 串流协议栈
- [Apollo](https://github.com/ClassicOldSong/Apollo) 与 [Sunshine](https://github.com/LizardByte/Sunshine) — 高刷虚拟显示器与主机端 GPU 硬件编码方案
- [iroh](https://github.com/n0-computer/iroh) — 直连优先的 QUIC 点对点网络与穿透框架
- [Tauri](https://tauri.app) — 轻量跨平台控制台与悬浮覆盖层框架

## 开源协议

FastDesk 基于 **GNU General Public License v3.0** 协议开源，完整条款见 [LICENSE](LICENSE)；面向 iOS / iPadOS App Store 分发的附加例外条款见 [LICENSE-EXCEPTIONS.md](LICENSE-EXCEPTIONS.md)。
