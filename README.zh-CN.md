<p align="right"><a href="README.md">English</a> &nbsp;·&nbsp; <strong>简体中文</strong></p>

<p align="center">
  <a href="https://fastdesk.pages.dev/?lang=zh">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/github/hero-zh-dark.webp" />
      <img src="assets/github/hero-zh-light.webp" alt="FastDesk。离开座位，电脑还在手边。一台电脑和一部 iPhone 显示着同一个终端。" width="100%" />
    </picture>
  </a>
</p>

<p align="center">
  FastDesk 是开源的远程桌面。<br />
  用手机、iPad 或另一台电脑，接着用你的 Mac 和 Windows。
</p>

<p align="center">
  <a href="#下载"><strong>下载</strong></a> &nbsp;·&nbsp;
  <a href="https://fastdesk.pages.dev/?lang=zh">官网</a> &nbsp;·&nbsp;
  <a href="https://fastdesk.pages.dev/docs?lang=zh">使用说明</a> &nbsp;·&nbsp;
  <a href="CHANGELOG.md">更新日志（英文）</a>
</p>

<p align="center">
  <a href="https://github.com/PineappleEater/FastDesk/releases/latest"><img src="https://img.shields.io/github/v/release/PineappleEater/FastDesk?style=flat&labelColor=16141b&color=c2264b&label=release" alt="最新版本" /></a>
  <a href="https://github.com/PineappleEater/FastDesk/releases"><img src="https://img.shields.io/github/downloads/PineappleEater/FastDesk/total?style=flat&labelColor=16141b&color=57606a&label=downloads" alt="下载次数" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-57606a?style=flat&labelColor=16141b" alt="开源协议：GPL-3.0" /></a>
  <a href="https://linux.do"><img src="https://img.shields.io/badge/LINUX%20DO-community-57606a?style=flat&labelColor=16141b" alt="LINUX DO 社区" /></a>
</p>

## 点下去，画面就跟上来

两台设备直接通信，每秒最多 120 帧。网络差也尽量不卡，断了自己接回来。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/clicks-zh-dark.webp" />
  <img src="assets/github/clicks-zh-light.webp" alt="24 次点击的延迟分布，中位数 31 毫秒，21 次不到 50 毫秒" width="100%" />
</picture>

<sub>一次实测里的全部 24 次点击，慢放 50 倍。每个点是一次点击等到新画面的时间，单位毫秒。</sub>

| | 实测 |
| --- | --- |
| **点击到新画面到达** | 一半在 31 毫秒以内，24 次里有 21 次不到 50 毫秒 |
| **帧率** | 每秒 119 帧，99.9% 的画面都送到了 |
| **10 秒内重新连上** | 桌面还在原处，约 0.5 秒就有画面 |
| **很差的中继线路** | 每秒 57–59 帧，慢 0.2 秒以内。改进之前是每秒 3 帧，慢 5 秒多 |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/weak-zh-dark.webp" />
  <img src="assets/github/weak-zh-light.webp" alt="同一个页面在滚动：那台电脑上、现在的 FastDesk、改进之前" width="100%" />
</picture>

<sub>2026 年 12 月实测。延迟和帧率：RTX 5090 笔记本连到 M4 Pro 的 Mac，校园网 Wi-Fi，点对点直连，2560 × 1600，4:4:4 10-bit，延迟不含本机解码和显示。重连从线路接通算起，10 次的中位数。弱网是本机模拟的线路：1.5 Mbps，往返 200 毫秒，丢包 0.5%，动图按测到的帧率和延迟重放。详见[弱网测试](docs/WEAK_NETWORK_TESTING.md)（英文）。</sub>

## 三种操作方式，随时换

看网页、改表格、点很小的图标，顺手的方式不一样。在**操作**里点一下就能换，选过的会记住。

| 直接触控 | 下方触控板 | 全屏触控板 |
| :---: | :---: | :---: |
| <img src="assets/github/mode-direct-zh.webp" alt="直接触控：滑动翻页，拖动选中一句话，点任务栏打开终端" width="100%" /> | <img src="assets/github/mode-pad-zh.webp" alt="下方触控板：移动光标，按左键打开表格，按右键出菜单，用滚动条翻页" width="100%" /> | <img src="assets/github/mode-full-zh.webp" alt="全屏触控板：手指在下方滑动，光标点中上方的小图标，双指轻点出右键菜单" width="100%" /> |
| 看网页、点按钮，最快 | 要用左右键，或者一次用很久 | 目标很小，手指不想挡住它 |
| 滑动翻页，轻点就是点那里，点一下再按住是拖动 | 滑动移动光标，有左键、右键和滚动条 | 在任何位置滑都能移动光标，轻点单击，双指轻点右键 |

## 在手机上，把电脑上的事做完

电脑界面是给鼠标设计的。我们重做了手指的操作方式，先让这五件事顺手。

<p align="center">
  <img src="assets/github/phone-tap-zh.webp" alt="点在小按钮旁边，也会点中那个按钮" width="32.6%" />
  <img src="assets/github/phone-copy-zh.webp" alt="选中文字后，手指旁边出现复制按钮" width="32.6%" />
  <img src="assets/github/phone-type-zh.webp" alt="用拼音打字，选好词才送到电脑" width="32.6%" />
  <img src="assets/github/phone-page-zh.webp" alt="用滚动条翻长页面" width="49.2%" />
  <img src="assets/github/phone-agent-zh.webp" alt="AI 询问是否提交，点一下回答" width="49.2%" />
</p>

- **点中小按钮。** 落在按钮旁边空白处的点击，会自动点中那个按钮。需要 iOS 17.4 及以上，可以关闭。
- **选中，复制。** 拖过一段文字，手指旁边就会出现“复制”。电脑上复制的内容，手机上直接就能粘贴。
- **打中文。** 用你手机上的输入法，拼音、手写、听写都行。手机上没有的 Esc、Ctrl 和方向键，排成两行放在键盘上方。
- **翻长页面。** 在画面上滑动就能翻页，也可以换成触控板，有左右键和滚动条。
- **给 AI 回话。** 让 Codex 或 Claude Code 在电脑上继续干活。它停下来问你时，看一眼结果，点一下确认。

手机上还有这些：放大后拖到边缘，画面跟着走；滚动速度自己调；在 iPhone 和 iPad 上，移动光标或打字时，指针附近可以自动放大。

## iPad 横过来，就是一台电脑

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/ipad-zh-dark.webp" />
  <img src="assets/github/ipad-zh-light.webp" alt="FastDesk 在 iPad 上显示 Windows 桌面，左侧是控制栏，右侧是触控板和滚动条" width="100%" />
</picture>

画面、触控板和左键各在一边，也可以接上键盘和鼠标。连接 Windows 时，FastDesk 会按 iPad 的尺寸新建一块屏幕，画面不变形，也没有黑边。

## 从另一台电脑连过去，字还是清楚的

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/desk-zh-dark.webp" />
  <img src="assets/github/desk-zh-light.webp" alt="FastDesk 桌面端，左侧是设备列表，中间是工作室电脑的实时画面" width="100%" />
</picture>

- **最高 120 Hz，保留完整的色彩细节。** 小字、代码和中文笔画，看起来和坐在那台电脑前一样。
- **多台显示器。** 点一下切换屏幕，也可以把两块屏幕放在两个窗口里。
- **文件和剪贴板。** 文字、图片和文件，两边直接互传。
- **防窥。** 你在远处操作时，那台电脑的屏幕保持全黑。
- **Mac 和 Windows 互通。** `⌘ C` 自动对应 `Ctrl C`。
- **其他常用功能。** 终端、端口转发、网络唤醒，以及解锁锁屏的 Windows 电脑。

差别在彩色的字上。很多远程桌面为了省流量，把颜色的分辨率减掉一半以上。FastDesk 默认不减，设备不支持时会自动换成兼容的格式。

| FastDesk，4:4:4 10-bit | 常见做法，4:2:0 8-bit |
| :---: | :---: |
| <img src="assets/github/chroma-444-zh.png" alt="红、绿、蓝色终端文字，边缘清晰" width="100%" /> | <img src="assets/github/chroma-420-zh.png" alt="同样的文字，颜色发糊" width="100%" /> |

<sub>同一帧画面分别用 x265 编码，放大后对比，没有修饰。</sub>

## 也可以把电脑交给 AI

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/ai-zh-dark.webp" />
  <img src="assets/github/ai-zh-light.webp" alt="FastDesk 设置里的 AI 页面，每台电脑有一个开关" width="100%" />
</picture>

在 Mac 上给一台电脑打开开关，Codex、Claude Code 等 AI 应用就能连上它：看画面、点鼠标、运行命令、传文件。每台电脑只授权一次，随时可以关掉。你一动键盘或鼠标，AI 就停下来等你。

```bash
codex mcp add fastdesk -- /Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp
```

打开后，这台 Mac 上的所有程序都能使用那台电脑，AI 看到的内容也可能发给它的服务商。打开前请先看 [AI 与 MCP 配置](docs/local-agent.md)（英文）。

## 连接只属于你

- **没有账号。** 扫一下二维码，两边核对 8 位代码，点**允许**就配好了。
- **优先直连。** 两台设备直接通信，实在连不通时才走中继。
- **端到端加密。** 密钥在你的设备上生成，也只留在你的设备上。中继只能看到加密后的数据。
- **中继可以自己架，也可以不用。** 一台小服务器就能[运行](#自建中继)，也可以完全关掉中继。
- **免费，代码全部公开。** GPL-3.0 许可，没有付费版。

## 下载

| | 下载 | 安装前 |
| --- | --- | --- |
| **macOS** 13+<br />Apple Silicon | [FastDesk.dmg](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg) | 暂未经过 Apple 公证。首次打开时，在“系统设置 → 隐私与安全性”里允许一次，或运行 `xattr -cr /Applications/FastDesk.app`。 |
| **Windows** 10/11<br />x64 | [安装包](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe) · [免安装 ZIP](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Windows-x64.zip) | 安装包会装好后台服务、虚拟显示驱动和防火墙规则。免安装版适合用来控制别的电脑；要让它被控制，请运行 `bootstrap_host.ps1`。 |
| **iPhone、iPad**<br />iOS 16+ | [FastDesk.ipa](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa) | 还没有上架 App Store。用 AltStore、SideStore 或 Sideloadly 和你的 Apple ID 安装，也可以用 Xcode 编译。 |
| **Android** 8.0+ | [FastDesk.apk](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk) | 支持 `arm64-v8a` 和 `x86_64`。从 v0.3.18 或更早的版本升级，请先看[安卓升级说明](apps/mobile/ANDROID_RELEASE.md)（英文）。 |
| **Linux**<br />仅中继 | [fastdesk-server](https://github.com/PineappleEater/FastDesk/releases/latest/download/fastdesk-server-linux-x64) | 可选的[中继和设备发现服务](#自建中继)。暂无 Linux 桌面版。 |

所有安装包都由 GitHub Actions 构建，并附带 `SHA256SUMS.txt`。桌面端会先校验更新再安装。

## 快速上手

1. 先在要控制的电脑上安装 FastDesk，再装到你手边的设备上。
2. 在电脑上点**添加设备**，用手机扫描二维码。如果另一台也是电脑，就复制邀请粘贴过去。邀请 5 分钟内有效。
3. 确认两边显示的 8 位代码相同，再点**允许**。
4. 在设备列表里打开那台电脑。

如果是在 v0.3.19 之前配对的，请先在**添加设备 → 我的设备**里点**启用同步**，详见[设备同步说明](docs/DEVICE_SYNC.md)（英文）。手势、屏幕模式和常见问题见[使用说明](https://fastdesk.pages.dev/docs?lang=zh)。

## 工作原理

被控端用硬件采集和编码屏幕。画面、声音、键鼠输入和控制信令共用一条经过认证的 QUIC 连接，带前向纠错，码率随网络调整。主控端用硬件解码，直接画到原生窗口里。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/architecture-zh-dark.svg" />
  <img src="assets/github/architecture-zh-light.svg" alt="FastDesk 架构：被控端采集与编码、连接路径、端到端加密、主控端解码与显示" width="100%" />
</picture>

更多细节见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) 和 [apps/mobile/README.md](apps/mobile/README.md)（英文）。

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
| iOS 与 iPadOS 客户端 | 已在 iPhone 上验证 | 共用 Rust 核心，使用 `AVSampleBufferDisplayLayer`。也可以连接 Apollo/Moonlight 被控端。 |
| Android 客户端 | 已在模拟器上测试，尚未在真机上测试 | 共用 Rust 核心，使用 `MediaCodec`。也可以连接 Apollo/Moonlight 被控端。 |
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

常用选项：

| 选项 | 作用 |
| --- | --- |
| `--quota-gb 50` | 每个令牌每月的中继流量，默认 50 GB |
| `--max-mbps 25` | 每个客户端的带宽上限，默认 25 Mbps |
| `--domain relay.example.com` | 生成的地址改用 HTTPS 域名 |
| `--require-token true` | 只为持有令牌的客户端转发 |
| `--uninstall` | 删除服务、程序和配置 |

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
