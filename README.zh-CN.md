<p align="right"><a href="README.md">English</a> &nbsp;·&nbsp; <strong>简体中文</strong></p>

<p align="center">
  <a href="https://fastdesk.pages.dev/?lang=zh">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="assets/github/hero-zh-dark.webp" />
      <img src="assets/github/hero-zh-light.webp" alt="FastDesk，高画质开源远程桌面。桌面端和一部 iPhone 显示着同一台电脑。" width="100%" />
    </picture>
  </a>
</p>

<p align="center">
  FastDesk 是一款开源远程桌面，支持 Windows、macOS、iOS、iPadOS 和 Android。<br />
  针对高码率、高帧率画面深度优化，在弱网环境下保持流畅，<br />
  并专为手机和平板优化操作方式。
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

## 4:4:4 全彩画质，最高 200 Mbps

FastDesk 完整传输画面中的色彩信息，无论是风景照片、游戏画面还是设计图纸，都能保留丰富的细节与准确的颜色。

<img src="assets/github/game-zh.webp" alt="游戏画面的局部放大对比：FastDesk 200 Mbps 与常规 10 Mbps" width="100%" />

| 色彩格式 | 刷新率 | 码率 | 直连延迟 |
| :---: | :---: | :---: | :---: |
| **4:4:4 10-bit** | **最高 144 Hz** | **最高 200 Mbps** | **约 30 毫秒** |

采用 4:4:4 时，一个像素宽的彩色线条也能保持原有颜色，适合制图、设计与文字处理。

| FastDesk，4:4:4 | 常规 4:2:0 |
| :---: | :---: |
| <img src="assets/github/drawing-444.webp" alt="图纸中的红、紫、青色文字，边缘清晰" width="100%" /> | <img src="assets/github/drawing-420.webp" alt="同样的文字，颜色暗淡发糊" width="100%" /> |

- **硬件编解码**：由显卡完成编码与解码，降低延迟和处理器占用。
- **虚拟显示器**：按当前设备的屏幕比例创建显示器，画面完整填充，没有黑边。
- **游戏鼠标模式**：支持相对鼠标移动，适用于需要转动视角的 3D 游戏。

## 弱网环境下保持流畅

FastDesk 持续监测网络状况，结合前向纠错、丢包重传与自适应码率，在带宽不足时优先保证操作响应。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/weak-zh-dark.webp" />
  <img src="assets/github/weak-zh-light.webp" alt="1.5 Mbps 带宽下同一页面的滚动画面：远程电脑、FastDesk、优化前的版本" width="100%" />
</picture>

- **自动重连**：网络中断后自动恢复连接，期间保留最后一帧画面。
- **快速恢复**：网络恢复后，约半秒即可重新显示画面。
- **备用连接**：信号不佳时同时建立备用连接，自动选用可用线路。

<details>
<summary><strong>测试条件</strong></summary>

以下数据测于 2026 年 12 月。

- **延迟与帧率**：RTX 5090 笔记本连接 M4 Pro 的 Mac，校园网 Wi-Fi，点对点直连，2560 × 1600，4:4:4 10-bit。24 次点击中，从点击到新画面到达的中位数为 31 毫秒，不含本机解码与显示。帧率为每秒 119 帧。
- **144 Hz**：同一台笔记本将虚拟显示器设为 144 Hz，2560 × 1600，4:4:4 10-bit，由本机的接收端接收。播放满屏动画，在 26 秒测试的最后 12 秒里，平均每秒收到 143 帧。Mac 被控时最高 120 Hz。
- **码率**：手动设置最高 200 Mbps，4:4:4 自动模式最高 80 Mbps。
- **恢复连接**：从线路重新可用时开始计算，取 10 次的中位数。
- **弱网**：在本机模拟 1.5 Mbps 带宽、200 毫秒往返延迟与 0.5% 丢包，动图按测得的帧率与延迟还原。详见[弱网测试](docs/WEAK_NETWORK_TESTING.md)（英文）。
- **画面对比**：每组均由同一画面分别编码后放大，未作修饰。

</details>

## 专为触控优化的操作方式

三种触控模式适应不同的使用场景，可在操作过程中随时切换。

| 直接触控 | 下方触控板 | 全屏触控板 |
| :---: | :---: | :---: |
| <img src="assets/github/mode-direct-zh.webp" alt="直接触控：滑动滚动页面，点按后按住选中一句话，轻点任务栏打开游戏" width="100%" /> | <img src="assets/github/mode-pad-zh.webp" alt="下方触控板：手指滑过左键时只移动指针，停留后按下，再用右键打开菜单，用滚动条滚动页面" width="100%" /> | <img src="assets/github/mode-full-zh.webp" alt="全屏触控板：手指在屏幕下方滑动，指针点中上方的小图标，双指轻点打开右键菜单" width="100%" /> |
| 像使用手机应用一样浏览网页、点击按钮 | 左右键与触控板连为一体，停留 0.25 秒后按下，并伴随震动 | 手指不会遮挡目标，适合精细操作 |

### 三指手势

与笔记本触控板的用法一致，支持 Windows 和 Mac。在屏幕任意位置滑动即可，不限于触控板区域，三种触控模式均可使用。

<img src="assets/github/swipes-zh.webp" alt="手机连接 Windows，平板连接 Mac：三指上滑显示所有窗口，左右滑动切换窗口和桌面，下滑显示桌面或当前应用的窗口" width="100%" />

| 手势 | Windows | Mac |
| --- | --- | --- |
| 三指上滑 | 任务视图，显示所有窗口 | 调度中心，显示所有窗口 |
| 三指左右滑动 | 切换窗口，不抬手可继续选择 | 切换桌面和全屏应用 |
| 三指下滑 | 显示桌面 | 显示当前应用的所有窗口 |
| 四指左右滑动 | 切换虚拟桌面 | 切换桌面和全屏应用 |

上滑或下滑后，反向滑动即可返回。iPad 默认由系统使用四指手势，可在“设置 → 多任务与手势”中关闭。

### 更多操作细节

- **按钮吸附**：点击位置略有偏差时，自动对准附近的按钮。适用于 iOS 17.4 及以上的 iPhone 和 iPad。
- **剪贴板互通**：在手机与电脑之间直接复制和粘贴。
- **原生输入法**：使用手机自带的输入法，确认候选词后发送至电脑。
- **完整按键**：键盘上方提供 Esc、Ctrl、Alt、Win、方向键与 F1–F12。
- **操作时放大**：移动指针或输入文字时，自动放大指针附近的画面。适用于 iPhone 和 iPad。
- **滚动速度**：每种触控模式均可单独调整滚动速度。

### iPad 专属布局

画面居中显示，按键与触控板分列两侧，双手握持即可操作。同时支持外接键盘与鼠标。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/ipad-zh-dark.webp" />
  <img src="assets/github/ipad-zh-light.webp" alt="FastDesk 在 iPad 上显示 Windows 桌面，左侧是控制栏与左键，右侧是触控板与滚动条" width="100%" />
</picture>

## 液态玻璃与个性化外观

在 macOS 26、iOS 26 及更高版本中，FastDesk 采用系统原生的液态玻璃材质。强调色、窗口背景、透明度与圆角均可自由调整。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/look-zh-dark.webp" />
  <img src="assets/github/look-zh-light.webp" alt="FastDesk 桌面端的外观设置，依次展示四组配色" width="100%" />
</picture>

- **颜色**：提供七种强调色与七种窗口背景，也可以选择任意自定义颜色。
- **透明度**：主窗口与侧边栏的透明度可分别调整。
- **窗口材质**：Windows 11 支持亚克力与云母两种系统材质。
- **画面滤镜**：提供锐化、暖色、深色、鲜艳与单色五种滤镜，强度可调，电脑、手机与平板均可使用。

手机端的控制中心、显示设置与操作设置同样采用液态玻璃材质，打开面板时仍可看到远程画面。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/glass-zh-dark.webp" />
  <img src="assets/github/glass-zh-light.webp" alt="手机端的控制中心、显示与操作面板悬浮在远程画面之上" width="100%" />
</picture>

## 完整的远程办公功能

<table>
  <tr>
    <td width="33%" valign="top"><strong>多显示器</strong><br />随时切换显示器，或使用两个窗口同时查看。</td>
    <td width="33%" valign="top"><strong>文件传输</strong><br />在设备之间直接收发文件。</td>
    <td width="33%" valign="top"><strong>剪贴板同步</strong><br />自动同步文字与图片。</td>
  </tr>
  <tr>
    <td width="33%" valign="top"><strong>防窥模式</strong><br />远程操作期间，被控电脑的屏幕保持全黑。</td>
    <td width="33%" valign="top"><strong>快捷键映射</strong><br />在 Mac 与 Windows 之间自动转换常用快捷键。</td>
    <td width="33%" valign="top"><strong>远程终端</strong><br />无需打开桌面，即可运行命令。</td>
  </tr>
  <tr>
    <td width="33%" valign="top"><strong>端口转发</strong><br />在本机访问远程电脑上的网络服务。</td>
    <td width="33%" valign="top"><strong>远程唤醒</strong><br />唤醒局域网中处于睡眠状态的电脑。</td>
    <td width="33%" valign="top"><strong>自动解锁</strong><br />连接时自动解锁已授权的 Windows 电脑。</td>
  </tr>
</table>

## 支持 AI 智能体接入

macOS 版内置 MCP 服务。获得授权后，Codex、Claude Code 等工具可以查看远程画面、操作键盘与鼠标、运行命令并传输文件。每台电脑单独授权；检测到本地键盘或鼠标操作时，AI 自动暂停。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/ai-zh-dark.webp" />
  <img src="assets/github/ai-zh-light.webp" alt="FastDesk 设置中的 AI 页面，每台电脑有独立的开关" width="100%" />
</picture>

```bash
codex mcp add fastdesk -- /Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp
```

启用后，这台 Mac 上的所有程序均可使用已授权的电脑，AI 看到的内容也可能发送给其服务商。详见 [AI 与 MCP 配置](docs/local-agent.md)（英文）。

## 端到端加密，源代码公开

- **优先直连**：两台设备优先直接通信，无法直连时才使用中继，中继仅转发加密数据。
- **自建中继**：可[部署自己的中继服务器](#自建中继)，也可以完全关闭中继。
- **扫码配对**：扫描二维码并核对配对码即可完成授权，无需账号。
- **GPL-3.0 许可**：客户端与中继服务器的代码全部公开。FastDesk 免费使用，没有付费版本。

## 下载

| | 下载 | 安装前 |
| --- | --- | --- |
| **macOS** 13+<br />Apple Silicon | [FastDesk.dmg](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg) | 尚未经过 Apple 公证。首次打开时请在“系统设置 → 隐私与安全性”中选择允许，或运行 `xattr -cr /Applications/FastDesk.app`。 |
| **Windows** 10/11<br />x64 | [安装包](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe) · [免安装 ZIP](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Windows-x64.zip) | 安装包已包含后台服务、虚拟显示驱动与防火墙规则。免安装版适合用于控制其他电脑；如需被控制，请运行 `bootstrap_host.ps1`。 |
| **iPhone、iPad**<br />iOS 16+ | [FastDesk.ipa](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa) | 尚未上架 App Store。请通过 AltStore、SideStore 或 Sideloadly 使用 Apple ID 安装，也可以使用 Xcode 编译。 |
| **Android** 8.0+ | [FastDesk.apk](https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk) | 支持 `arm64-v8a` 和 `x86_64`。从 v0.3.18 或更早的版本升级，请先看[安卓升级说明](apps/mobile/ANDROID_RELEASE.md)（英文）。 |
| **Linux**<br />仅中继 | [fastdesk-server](https://github.com/PineappleEater/FastDesk/releases/latest/download/fastdesk-server-linux-x64) | 可选的[中继和设备发现服务](#自建中继)。暂无 Linux 桌面版。 |

所有安装包都由 GitHub Actions 构建，并附带 `SHA256SUMS.txt`。桌面端会先校验更新再安装。

## 快速上手

1. 先在被控电脑上安装 FastDesk，再安装到用于控制的设备。
2. 在被控电脑上点击**添加设备**，用手机扫描二维码。如果另一台设备也是电脑，请复制邀请并在该设备上粘贴。邀请 5 分钟内有效。
3. 确认两端显示的 8 位代码相同，再点击**允许**。
4. 在设备列表中打开被控电脑。

如果设备在 v0.3.19 之前完成配对，请先在**添加设备 → 我的设备**中点击**启用同步**，详见[设备同步说明](docs/DEVICE_SYNC.md)（英文）。手势、屏幕模式和常见问题见[使用说明](https://fastdesk.pages.dev/docs?lang=zh)。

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
| Windows 11 被控端，NVIDIA RTX（NVENC） | 已验证 | 同一显卡上 `DXGI → NVENC` 零拷贝；双显卡笔记本使用 RGB 紧凑打包传输（111+ fps）。最高 `2560×1600 @ 144 Hz`，支持 HEVC 10-bit 4:4:4 / 4:2:0 / H.264。支持虚拟屏、防窥（`WDA_EXCLUDEFROMCAPTURE`）、逐屏开关、多屏切换、第二窗口、Session 0 系统服务和锁屏解锁。 |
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

在桌面端的**设置 → 网络**中开启**仅直连**后，不再经中继转发，但设备发现和 STUN 探测仍可能访问公共服务器。如果只停用内置公共中继，在没有其他中继可用或自动探测全部失败时，仍会使用 `iroh` 的默认中继。

要在 Linux VPS 上部署自己的中继和设备发现服务，请在本机运行下面的脚本。它会通过 SSH 部署并配置 systemd。请先在 VPS 防火墙中放行 TCP `3340`（中继）和 `3341`（设备发现），并放行 UDP `3340`，这样线路丢包时画面不会卡住。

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

服务启动时，或执行带 `--print-uri` 的命令时，会打印一条 `fastdesk://relay?data=...` 链接。在**设置 → 网络**中点击**添加中继**，粘贴链接并导入即可。导入后会开启中继转发，并保留已有节点。如果只想用自己的服务器，请在每台桌面设备上以手动模式选中它、停用公共节点，并检查**高级**中的**信令发现地址**。该地址留空时使用公共设备发现服务。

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
- 图片：[张掖国家地质公园彩虹山](https://commons.wikimedia.org/wiki/File:Rainbow_Mountain_in_Zhangye_National_Geopark_in_Gansu_Province_in_China.jpg)，作者 Raul-David Serban，[CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)，有裁切；[Veloren](https://veloren.net) 游戏画面，作者 Veloren 社区，GPL-3.0

## 开源协议

FastDesk 以 [GNU General Public License v3.0](LICENSE) 协议开源。面向 iOS 和 iPadOS App Store 分发的附加例外条款见 [LICENSE-EXCEPTIONS.md](LICENSE-EXCEPTIONS.md)。
