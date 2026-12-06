# FastDesk

开源高性能跨端远程桌面（macOS ↔ Windows / macOS ↔ macOS / Windows ↔ Windows 2×2 全互控），追求 **UU 远程级的现代办公交互 + 游戏串流级的高刷真彩画质**，无会员墙、私有可控。

## 核心设计目标

* **2×2 全互控**：Windows 与 macOS 均同时支持作为主控端与被控端。
* **高刷真彩零拷贝管线**：120Hz、HEVC 10-bit / YUV 4:4:4、GPU 显存零拷贝采集/编解码/渲染。
* **6 大办公体验**：
  1. 仿 UU 悬浮球与可折叠毛玻璃工具条（不遮挡、不抢焦点、不掉帧）
  2. 窗口模式自由鼠标（绝对坐标无缝进出）+ 游戏锁定模式一键切换
  3. 2×2 智能快捷键矩阵（Mac↔Win `Cmd↔Ctrl` 且保留终端 `Ctrl`；同系统原生透传）
  4. 双向文本 + 图片剪贴板实时同步（走独立侧通道）
  5. 多屏切换 + 隐私屏
  6. 超级屏（自适应虚拟主屏：Windows `SudoVDA` / macOS `CGVirtualDisplay`）
* **网络基础设施解耦**：传输层抽象可插拔，一期直连 IP / Tailscale，后续无缝接入 P2P 打洞或自建中继。

## 文档与进度

* 详细架构设计：[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
* Stage 0 技术探针：[probes/probe1-mac-vt444/](probes/probe1-mac-vt444/)

## 阶段规划

* [ ] **Stage 0**：关键底层探针（M4 Pro VideoToolbox 4:4:4 硬编实测 + RTX 5090 互通解码 + Tauri/Metal 悬浮球叠层验证）
* [ ] **Stage 1**：Mac → Windows 完整闭环（Tauri v2 + Metal 渲染 + Apollo + Sidecar）
* [ ] **Stage 2**：Windows 控制端（D3D11VA + DXGI + Windows 悬浮子窗），打通 Win ↔ Win
* [ ] **Stage 3**：macOS 被控端（`CGVirtualDisplay` + `ScreenCaptureKit` + `VideoToolbox`），完成 2×2 闭环
