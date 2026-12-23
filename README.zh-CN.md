<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/brand-lockup-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/brand-lockup-light.svg" />
    <img src="assets/github/brand-lockup-light.svg" alt="FastDesk" width="230" />
  </picture>
  <p><a href="README.md">English</a> &nbsp;|&nbsp; <strong>简体中文</strong></p>
  <p>
    开源远程桌面，支持 Windows、macOS、iOS、iPadOS 和 Android。<br />
    120 Hz、10-bit 4:4:4 色彩，设备之间直连并端到端加密，不需要注册账号。
  </p>
  <p>
    <a href="https://github.com/PineappleEater/FastDesk/releases/latest"><img src="https://img.shields.io/github/v/release/PineappleEater/FastDesk?style=flat&labelColor=1f2328&color=0071e3&label=release" alt="最新版本" /></a>
    <a href="https://github.com/PineappleEater/FastDesk/releases"><img src="https://img.shields.io/github/downloads/PineappleEater/FastDesk/total?style=flat&labelColor=1f2328&color=57606a&label=downloads" alt="下载次数" /></a>
    <a href="#下载"><img src="https://img.shields.io/badge/platform-Windows%20%C2%B7%20macOS%20%C2%B7%20iOS%20%C2%B7%20Android-57606a?style=flat&labelColor=1f2328" alt="支持平台：Windows、macOS、iOS、Android" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-57606a?style=flat&labelColor=1f2328" alt="开源协议：GPL-3.0" /></a>
    <a href="https://linux.do"><img src="https://img.shields.io/badge/LINUX%20DO-community-57606a?style=flat&labelColor=1f2328" alt="LINUX DO 社区" /></a>
  </p>
  <p>
    <a href="https://fastdesk.pages.dev/?lang=zh">官网与在线演示</a>
    &nbsp;&middot;&nbsp;
    <a href="#下载">下载</a>
    &nbsp;&middot;&nbsp;
    <a href="#快速上手">快速上手</a>
    &nbsp;&middot;&nbsp;
    <a href="#自建中继">自建中继</a>
    &nbsp;&middot;&nbsp;
    <a href="CHANGELOG.md">更新日志</a>（英文）
  </p>
</div>

<p align="center">
  <a href="https://fastdesk.pages.dev">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/github/demo-zh-dark.webp" />
      <source media="(prefers-color-scheme: light)" srcset="assets/github/demo-zh-light.webp" />
      <img src="assets/github/demo-zh-light.webp" alt="连接 Windows 主机，打开控制中心，从虚拟屏切换到物理屏" width="100%" />
    </picture>
  </a>
</p>
<p align="center">
  <sub>画面录自 <a href="https://fastdesk.pages.dev">fastdesk.pages.dev</a> 上的交互演示，其中设备与数据均为示例。</sub>
</p>

## 功能

- **120 Hz 下文字依然清楚。** 画面以 HEVC 10-bit 4:4:4 传输，最高 120 帧，代码、小字号和中文笔画都不发虚。设备解不了 4:4:4 时，会自动改用 4:2:0 或 H.264。
- **直连，端到端加密。** 设备在局域网内互相发现，或经 QUIC 点对点直连。传输内容用设备本地生成的密钥端到端加密，不需要注册账号。只有直连失败时才走中继，中继也可以自己部署。
- **按客户端尺寸出画面。** Windows 被控端默认使用虚拟屏：新建一块与客户端分辨率、刷新率一致的虚拟显示器，同时关闭本地物理屏。随时可以切回物理屏，并让被控端屏幕保持黑屏，旁人看不到你在操作什么。
- **多显示器。** 在顶栏或用 `Ctrl+Alt+1..9`（Mac 上为 `⌃⌘1..9`）切换远端显示器，也可以把两块显示器分别放在两个窗口里同时操作。
- **常用工具都在。** 双向剪贴板（文字和图片）、文件传输、按设备保存的端口转发、Cmd↔Ctrl 映射、约 0.7 秒的 Windows 11 锁屏解锁、网络唤醒，以及 5 种 GPU 显示滤镜。
- **手机和平板。** iOS、iPadOS 和 Android 应用使用系统键盘，可以直接输入中文，键盘上方有两行电脑按键（Esc、Tab、Ctrl、Alt、Win、复制、粘贴和方向键）。控制栏在画面旁边，不会盖住画面。也支持外接键盘和鼠标，并且能打开被控端的终端。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/mobile-zh-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/mobile-zh-light.webp" />
    <img src="assets/github/mobile-zh-light.webp" alt="iPad 连接妙控键盘使用 FastDesk，iPhone 上使用系统键盘与电脑按键栏" width="100%" />
  </picture>
</p>

想让 Mac 上的 Codex、Claude Code 等 AI 应用使用你的其他电脑，请看 [AI 与 MCP 配置](docs/local-agent.md)（英文）。

## 下载

| 平台 | 下载 | 说明 |
| --- | --- | --- |
| macOS 13+（Apple Silicon） | [DMG](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg) | 应用暂未经过 Apple 公证。首次打开时，请在「系统设置 → 隐私与安全性」中允许，或执行 `xattr -cr /Applications/FastDesk.app`。 |
| Windows 10/11（x64） | [安装包](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe) · [免安装 ZIP](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Windows-x64.zip) | 安装包会配置被控端服务、SudoVDA 虚拟显示驱动和防火墙规则。免安装版可以直接作为主控端使用；要作为被控端，请运行包内的 `bootstrap_host.ps1`。 |
| iOS / iPadOS 16+ | [IPA](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa) | `.ipa` 未签名。可以用免费 Apple ID 通过 AltStore、SideStore 或 Sideloadly 安装，也可以用 Xcode 自行编译。 |
| Android 8.0+ | [APK](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk) | 支持 `arm64-v8a` 和 `x86_64`。签名证书变化时，请先按[安卓升级说明](apps/mobile/ANDROID_RELEASE.md)操作再重新安装。 |
| Linux（仅中继） | [服务端程序](https://github.com/PineappleEater/FastDesk/releases/latest/download/fastdesk-server-linux-x64) | 可选的中继与设备发现服务，部署在你自己的 VPS 上。暂无 Linux 桌面版。 |

所有安装包都由 GitHub Actions 构建，并附带 `SHA256SUMS.txt`。桌面端会自动检查更新，安装前先校验。

## 快速上手

1. 在要被远程的电脑（被控端）和用来操作它的设备上分别安装 FastDesk。
2. 在第一台电脑上，点击左侧栏的**添加设备**。用另一台设备扫描二维码，或复制邀请粘贴到另一台设备上。邀请 5 分钟内有效。
3. 第一台电脑会弹窗询问是否允许新设备加入。确认两边显示的 8 位代码相同，再点**允许**。
4. 被控端会出现在设备列表里，点击即可打开远程窗口。

如果是在 v0.3.19 之前配对的设备，请先在**添加设备 → 我的设备**里点**启用同步**。详见[设备同步说明](docs/DEVICE_SYNC.md)（英文）。

## 常见问题

**收费吗？** 不收费。FastDesk 以 GPL-3.0 协议开源，没有付费版本。

**需要注册账号吗？** 不需要。新设备通过二维码或链接申请加入，由你在已有设备上确认。密钥只保存在你的设备上。

**用的是哪里的中继？** 优先直连。直连不通时，流量经由本项目在深圳部署的公共中继转发。中继只转发加密后的数据包，无法读取内容。你也可以关闭中继，或[部署自己的中继](#自建中继)。

**macOS 提示无法打开应用？** 应用暂未经过公证，处理方法见[下载](#下载)中的说明。

**支持 Linux 吗？** 目前只有中继服务端可以在 Linux 上运行。

## 与同类工具对比

| | FastDesk | Moonlight + Apollo | RustDesk / Parsec |
| --- | :---: | :---: | :---: |
| 免费使用 120 Hz HEVC 10-bit 4:4:4 | 支持，设备不支持时自动降级 | 支持 | 需付费，或默认 4:2:0 |
| 自带 Windows 和 macOS 被控端 | 是 | 需另装被控端 | 是 |
| 虚拟显示器、防窥、多屏切换与第二窗口 | 内置 | 仅被控端侧，单窗口 | 部分支持或需付费 |
| 无账号配对、自建中继 | 内置 | 需自行配置 VPN 或端口转发 | 官方中继或自建 |
| 剪贴板、文件传输、Cmd↔Ctrl | 内置 | 被控端侧或手动配置 | 部分支持 |

## 10-bit 4:4:4 与 4:2:0

大多数远程桌面传输的是 4:2:0 视频：亮度保持原分辨率，色彩分辨率在横、纵两个方向上各减半。深色背景上的彩色代码和细笔画中文因此会发虚。下图是同一帧经真实 `libx265` 编码后的对比，局部放大 4 倍。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/chroma-dark.webp" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/chroma-light.webp" />
    <img src="assets/github/chroma-light.webp" alt="HEVC 10-bit 4:4:4 与 8-bit 4:2:0 在彩色代码和中文上的清晰度对比" width="100%" />
  </picture>
</p>

## 工作原理

FastDesk 把视频和界面分开处理。桌面端的画面由硬件解码器直接输出到原生窗口（macOS 为 `NSWindow`，Windows 为 `Win32` 窗口），Tauri 只负责设备控制台和顶栏。视频、音频、键鼠输入和控制信令共用一条经过认证的 QUIC 连接，带前向纠错和自适应码率。

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/architecture-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/github/architecture-light.svg" />
    <img src="assets/github/architecture-light.svg" alt="FastDesk 架构：被控端采集与编码、连接路径、端到端加密、主控端解码与显示" width="100%" />
  </picture>
</p>

传输协议、Sidecar 接口和密钥处理见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) 与 [apps/mobile/README.md](apps/mobile/README.md)。

<details>
<summary><strong>硬件支持</strong></summary>

每次建立会话时，FastDesk 都会检查双方设备的编解码能力。表中“已验证”表示在真机上测试通过。

| 角色 / 平台 | 状态 | 说明 |
| --- | :---: | --- |
| Windows 11 被控端，NVIDIA RTX（NVENC） | 已验证 | 同一显卡上 `DXGI → NVENC` 零拷贝；双显卡笔记本使用 RGB 紧凑打包传输（111+ fps）。最高 `2560×1600 @ 120 Hz`，支持 HEVC 10-bit 4:4:4 / 4:2:0 / H.264。支持虚拟屏、防窥（`WDA_EXCLUDEFROMCAPTURE`）、逐屏开关、多屏切换、第二窗口、Session 0 系统服务和锁屏解锁。 |
| Windows 10/11 被控端，Intel 或 AMD 显卡 | Intel 已验证，AMD 尚未测试 | 使用 Media Foundation 硬件 HEVC/H.264 编码，可实时调整码率，已在 Intel Core Ultra 核显上验证。欢迎反馈 AMD 显卡的使用情况。 |
| macOS 13+ 被控端，Apple Silicon | 已验证 | 进程内 `ScreenCaptureKit → VideoToolbox`，输出全范围 BT.709 HEVC 10-bit 4:4:4 / 4:2:0 / H.264，支持多显示器采集。需要授予录屏和辅助功能权限。 |
| macOS 主控端，Apple Silicon | 已验证 | `VideoToolbox → AVSampleBufferDisplayLayer`，120 Hz HEVC 10-bit 4:4:4，支持第二窗口。 |
| macOS 主控端，Intel | 自动降级 | 根据 `VTIsHardwareDecodeSupported` 改用 HEVC 4:2:0 或 H.264。 |
| Windows 主控端，x64 | NVIDIA 与 Intel 已验证 | `D3D11VA → DXGI SwapChain` 零拷贝。显卡支持时使用 10-bit 4:4:4（`DXGI_FORMAT_Y410`）：RTX 5090 每帧 1.0 ms，Intel Core Ultra 核显每帧 4.7 ms。不支持时改用 `P010` 4:2:0 或 H.264。 |
| iOS、iPadOS 与 Android 客户端 | 构建与核心已验证 | 共用 Rust 核心。iOS 使用 `AVSampleBufferDisplayLayer`，Android 使用 `MediaCodec`。也可以连接 Apollo/Moonlight 被控端。 |
| Linux | 仅中继 | 提供 `x86_64` 的 `fastdesk-server` 中继与设备发现程序。 |

</details>

<details>
<summary><strong>macOS 与 Windows 之间的键位映射</strong></summary>

| 方向 | 行为 |
| --- | --- |
| macOS → Windows | 18 个常用快捷键（`A B C F I K L N O P R S T V W X Y Z`）中的 `Cmd` 映射为 `Ctrl`。物理 `Ctrl + C / D / Z` 原样发给远端终端。`Cmd + Q / H / Tab` 默认留在本机。 |
| Windows → macOS | 同样 18 个快捷键中的 `Ctrl` 映射为 `Cmd`，`Alt` 映射为 `Option`。`Alt + Tab` 默认留在本机。 |
| 同系统之间 | 按键原样传递。可以在控制中心打开物理键位直通或应用切换键转发。 |

</details>

<details>
<summary><strong>编解码实测数据</strong></summary>

在 Apple Silicon 上实测，输入为 `ScreenCaptureKit` `32BGRA` IOSurface，不经过 CPU 色彩转换。相同码流在一台 Windows 11 NVIDIA RTX 电脑上经 FFmpeg `D3D11VA` / `NVDEC` 解码，无警告。探针代码和 `ffprobe` 日志见 [docs/PROBE_RESULTS.md](docs/PROBE_RESULTS.md)。

| 配置 | 码流格式（`ffprobe`） | 编码 | CPU | 解码（VideoToolbox）\*\* |
| --- | --- | ---: | ---: | --- |
| `Main44410 · 2560×1600 (LL)` | `yuv444p10le · Full · bt709` | 11.01 ms（110.4 fps） | 3.4% | 6.98 ms · D3D11VA&nbsp;✓ |
| `Main44410 · 2560×1600 (Std)` | `yuv444p10le · tv` | 157.5 fps | 5.5% | 4.50 ms · D3D11VA&nbsp;✓ |
| `Main44410 · 3024×1964 (LL)` | `yuv444p10le · Full · bt709` | 15.25 ms（76.9 fps） | — | 10.8 ms |
| `Main444 8-bit · 2560×1600 (LL)` | 在 Apple Silicon 上降为 `4:2:0 tv`\* | 12.24 ms（83.5 fps） | 2.7% | — |

<sub>\* 开启低延迟码控 `(LL)` 时，VideoToolbox 会把 8-bit 4:4:4 和 10-bit 4:2:2 悄悄改成 `Main 4:2:0 Limited Range`。FastDesk 指定 `HEVC_Main44410_AutoLevel`，以保证输出真正的 4:4:4 全范围画面。<br />\*\* 解码耗时为 macOS VideoToolbox 实测。`D3D11VA ✓` 表示 FFmpeg 在 Windows 11 NVIDIA RTX 显卡上解码通过且无警告。</sub>

</details>

## 自建中继

FastDesk 优先直连。默认通过 `http://39.108.69.118:3341` 发现设备，并通过 `http://39.108.69.118:3340` 转发加密的 QUIC 流量，两者都部署在深圳。

桌面端开启**仅点对点直连**后不再经中继转发，但设备发现和 STUN 探测仍可能访问公共服务器。如果只停用内置公共中继，在没有其他中继可用或自动探测全部失败时，仍会使用 `iroh` 的默认中继。

要在 Linux VPS 上部署自己的中继和设备发现服务，请在本机运行下面的脚本。它会通过 SSH 部署并配置 systemd。请先在 VPS 防火墙中放行 TCP `3340`（中继）和 `3341`（设备发现）。

```bash
bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10
```

也可以不克隆仓库，直接在 VPS 上运行发布页里的二进制文件，运行时约占 15–30 MB 内存。在内存较小的机器上用部署脚本、又下载不了 GitHub 文件时，可以加上 `--bin ./fastdesk-server-linux-x64`。

```bash
chmod +x fastdesk-server-linux-x64
./fastdesk-server-linux-x64 --print-example-config > /etc/fastdesk/server.toml
# 在 /etc/fastdesk/server.toml 中填好 public_relay_url 和 invite_codes 后启动：
./fastdesk-server-linux-x64 --config /etc/fastdesk/server.toml
```

服务启动时，或执行带 `--print-uri` 的命令时，会打印一条 `fastdesk://relay?data=...` 链接。在**工作区 → 自建中继服务器**中导入即可。导入后会开启中继转发，并保留已有节点。如果只想用自己的服务器，请在每台桌面设备上以手动模式选中它、停用公共节点，并检查**信令发现地址**。该地址留空时使用公共设备发现服务。

## 从源码构建

<details>
<summary><strong>macOS、Windows、iOS 与 Android</strong></summary>

### 依赖

- Rust `1.91+`（`rustup`）、Node.js `20+`、CMake `3.20+`、Git
- **macOS：** `brew install openssl@3 opus`
- **Windows：** Visual Studio Build Tools（MSVC x64）、OpenSSL Win64（`OPENSSL_ROOT_DIR`），以及用 `vcpkg install opus:x64-windows-static-md` 安装的 Opus（`OPUS_ROOT_DIR`）

### 桌面端

```bash
git clone https://github.com/PineappleEater/FastDesk.git
cd FastDesk
bash scripts/setup-deps.sh   # 拉取固定版本的 third_party/moonlight-common-c

# 前端
cd apps/desktop && npm ci && npm run build && cd ../..

# 桌面应用与后台 Sidecar
cargo build --release -p fastdesk-desktop -p fastdesk-sidecar
```

在 macOS 上打包独立的 `.app` 和 `.dmg`：

```bash
bash installers/macos/build_dmg.sh
```

### 测试

```bash
# macOS
cargo test --workspace --exclude fastdesk-render-win

# Windows
cargo test --workspace --exclude fastdesk-render-mac

# 移动端 Rust 核心（加密、设备发现、iroh 回环隧道、C ABI）
(cd apps/mobile/rust-core && cargo test --all-targets)
```

iOS（`xcodegen`）和 Android（`cargo-ndk`）的构建步骤见 [CONTRIBUTING.md](CONTRIBUTING.md) 与 [apps/mobile/README.md](apps/mobile/README.md)。

</details>

## 参与贡献

欢迎提交问题、硬件测试结果和 Pull Request。开始之前请先阅读 [CONTRIBUTING.md](CONTRIBUTING.md)；安全问题请按 [SECURITY.md](SECURITY.md) 中的方式报告。

## 致谢

- [moonlight-common-c](https://github.com/moonlight-stream/moonlight-common-c)：低延迟串流协议栈，用于 Apollo/Moonlight 兼容模式
- [Apollo](https://github.com/ClassicOldSong/Apollo)（`SudoVDA` 虚拟显示驱动）与 [Sunshine](https://github.com/LizardByte/Sunshine)：虚拟显示驱动与兼容被控端（GPL-3.0）
- [iroh](https://github.com/n0-computer/iroh)：直连优先的 QUIC 网络与 NAT 穿透
- [Tauri](https://tauri.app)：控制台和顶栏使用的跨平台框架

## 开源协议

FastDesk 以 [GNU General Public License v3.0](LICENSE) 协议开源。面向 iOS 和 iPadOS App Store 分发的附加例外条款见 [LICENSE-EXCEPTIONS.md](LICENSE-EXCEPTIONS.md)。
