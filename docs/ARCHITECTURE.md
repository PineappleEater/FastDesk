# FastDesk 技术架构设计（v0.1）

> 路线拍板（2026-12-06）：**路线 A（Tauri v2 + Rust 核心 + 原生 Metal/D3D11 零拷贝串流窗 + 紧贴透明悬浮球子窗）**，超级屏范围定为 **自适应虚拟主屏**，覆盖 **Mac↔Win / Mac↔Mac / Win↔Win（2×2 全互控）**，网络穿透与中继基础设施解耦后置。

---

## 1. 总体架构：双通道解耦 + 可插拔传输层

每台主机安装同一套软件，同时包含「主控端 UI + 原生解码窗」与后台「被控端媒体引擎 + 办公 Sidecar 守护进程」：

```text
┌─────────────────────────────────────────────────────────────────────────┐
│                    FastDesk Desktop (Tauri v2 + React)                  │
│  [主控制台：设备卡片 / 画质预设 / 键鼠映射]   [48×48 透明跟随悬浮球子窗]  │
├────────────────────────────────────────┬────────────────────────────────┤
│  原生零拷贝串流窗 (独立 OS 窗口)         │  控制面与办公侧通道客户端       │
│  · macOS: VideoToolbox -> Metal        │  · WebSocket + TLS (JSON-RPC)  │
│  · Windows: D3D11VA -> DXGI SwapChain  │  · 双向文本+图片剪贴板         │
│  · 协议解包: moonlight-common-c (FFI)   │  · 多屏/虚拟主屏/隐私屏指令     │
│  · 输入: 绝对坐标自由鼠标 + 2×2 键位映射 │  · 主机 GPU/CPU/FPS 遥测        │
└───────────────────┬────────────────────┴────────────────┬───────────────┘
                    │ UDP (视频/音频/键鼠/FEC/RFI)         │ TCP/TLS
                    ▼                                     ▼
        ┌─────────────────────────────────────────────────────────┐
        │        Transport 抽象层 (PeerEndpoint 路由接口)          │
        │  v1: 局域网直连 / Tailscale IP (自动发现)                │
        │  v2: 预留可插拔 P2P 打洞 / QUIC / 自建 BGP 中继          │
        └───────────────────┬─────────────────────────────┬───────┘
                            ▼                             ▼
┌────────────────────────────────────────┐ ┌──────────────────────────────┐
│ 被控端媒体引擎 (平台原生零拷贝)          │ │ FastDesk Sidecar (Rust 同源) │
│ · Windows: 托管 Apollo (DXGI + NVENC / │ │ · 剪贴板监听与推送 (文+图)    │
│   QSV / AMF + HEVC 10-bit 4:4:4 +      │ │ · 显示器枚举、虚拟主屏管理    │
│   RFI + SudoVDA 虚拟屏)                │ │ · 隐私屏遮罩与物理输入拦截    │
│ · macOS: 自研/定制 Host (ScreenCapture │ │ · 配对自动化 & 服务健康恢复   │
│   Kit + VideoToolbox + CGVirtualDisplay│ │ · 预留：文件拖拽传输通道      │
└────────────────────────────────────────┘ └──────────────────────────────┘
```

### 架构核心不变量
1. **视频帧永不进 WebView**：解码输出必须留在显存（`CVPixelBuffer` → `MTLTexture` / `ID3D11Texture2D` → `IDXGISwapChain3`），确保 2560×1600 / 3024×1964 @ 120Hz 零额外拷贝与零 GC 抖动。
2. **悬浮球不盖满屏**：收起态仅为 `48×48 pt` 独立透明跟随子窗，展开态才动态扩大为工具条；平时串流窗 99% 区域鼠标与键盘直达原生窗口，零事件转发延迟。
3. **控制面与媒体面隔离**：剪贴板大图、显示器切换、服务恢复均走独立 TLS 侧通道，媒体流卡死或黑屏时仍可一键恢复物理屏或重启 Host。

---

## 2. 窗口模型（Route A 核心）

| 窗口 | 技术实现 | 生命周期与行为 |
|---|---|---|
| **主控制台窗** | Tauri v2 WebView (React + Tailwind) | 设备主页、Tailscale 节点自动发现、画质/快捷键预设、配对管理 |
| **原生串流窗** | macOS: `NSWindow` + `CAMetalLayer`<br>Windows: `HWND` + `IDXGISwapChain3` (`DXGI_SWAP_EFFECT_FLIP_DISCARD`) | 独立窗口（支持窗口化/无边框/全屏），直接接收硬件解码纹理与原始键鼠事件 |
| **悬浮球/工具条子窗** | Tauri 透明无边框子窗<br>macOS: `parent.addChildWindow(child, ordered: .above)`<br>Windows: `WS_POPUP` + `SetWindowLongPtr(GWLP_HWNDPARENT)` + 透明 WebView2 | 监听主串流窗 `move`/`resize`/`focus`/`minimize` 同步锚点；收起态 `48×48 pt` 支持贴四边拖拽吸附；展开态呈现毛玻璃工具条并暂挂远端快捷键拦截 |

---

## 3. 仓库结构（Rust Workspace + Tauri v2）

```text
FastDesk/
├── docs/
│   ├── ARCHITECTURE.md          # 本文档
│   └── PROBE_RESULTS.md         # Stage 0 实测数据（VideoToolbox / RTX 5090 / 叠层）
├── probes/                      # Stage 0 独立技术探针（不进入主构建）
│   ├── probe1-mac-vt444/        # M4 Pro CGVirtualDisplay + VideoToolbox 4:4:4 实测
│   └── probe2-overlay-metal/    # Tauri + Metal 原生窗 + 48×48 透明悬浮球实测
├── crates/
│   ├── proto/                   # 侧通道协议定义（JSON-RPC / MessagePack over WSS）
│   ├── transport/               # 可插拔 PeerEndpoint / Tailscale 发现 / 直连探测
│   ├── moonlight-sys/           # moonlight-common-c Rust FFI 封装
│   ├── input-map/               # 2×2 快捷键矩阵与自由鼠标状态机
│   ├── clipboard/               # 跨平台图文剪贴板监听、SHA-256 去重与压缩
│   ├── render-mac/              # VideoToolbox 硬解 -> Metal 渲染 + macOS 悬浮子窗
│   ├── render-win/              # D3D11VA 硬解 -> DXGI 渲染 + Windows 悬浮子窗
│   ├── host-win/                # Apollo 生命周期/配置托管 + Win 多屏/隐私屏
│   ├── host-mac/                # CGVirtualDisplay + ScreenCaptureKit + VideoToolbox + Mac 隐私屏
│   └── sidecar/                 # 跨平台被控端控制守护进程
└── apps/
    └── desktop/                 # Tauri v2 + React + TypeScript 主控前端
```

---

## 4. 6 大核心功能技术规范

### 4.1 悬浮球与工具条
* **画质情景一键切换**：
  * `真彩办公`：HEVC 10-bit 4:4:4（或 Mac Host 实测最优硬编档）· 120fps · 80Mbps · SDR Full Range
  * `流畅省流`：HEVC/AV1 4:2:0 · 60fps · 20Mbps
  * `低延迟游戏`：120fps · 锁定相对鼠标 · 最小抖动缓冲
* **显示与隐私**：自适应虚拟主屏 / 物理屏 1..N 切换、Windows/macOS 缩放比切换、隐私屏开关。
* **状态角标**：实时显示 `FPS · RTT · 丢包率 · 编码格式(4:4:4/10bit) · Host GPU 负载`。

### 4.2 自由鼠标
* 默认启用 **办公绝对坐标模式（Absolute Pointer）**：原生串流窗内按窗口内容区归一化 `(x, y)` 发送绝对坐标，鼠标移出窗口边界自动归还本机，零解锁快捷键负担。
* 光标同步：通过侧通道低频推送远端系统光标类型（箭头/工字/手型/调整大小），在原生窗内调用本机 `NSCursor`/`SetCursor` 渲染，避免双光标与光标拖影。
* 保留一键切换「相对鼠标锁定模式」供 3D 游戏使用。

### 4.3 2×2 智能快捷键矩阵（`crates/input-map`）
按 `(client_os, host_os)` 与 `mode ∈ {Office, Passthrough}` 查表转换：

| 组合 | Office 模式（默认） | Passthrough 模式（终端/游戏） |
|---|---|---|
| **Mac → Win** | `Cmd + {C,V,X,A,Z,Y,S,F,R,T,W,L,N,P}` → `Ctrl + ...`；**`Ctrl` 原样保留给远端终端**；`Opt` → `Alt`；拦截 `Cmd+Q/H` 归本机 | 物理键位直通，仅保留逃生组合键 |
| **Win → Mac** | `Ctrl + {C,V,X,A,Z,S,F,R,T,W,L,N,P}` → `Cmd + ...`；`Win` → `Cmd` / `Opt` 可选 | 物理键位直通 |
| **Mac → Mac** | `Cmd`/`Opt`/`Ctrl` 原样透传；`Cmd+Tab` / `Cmd+Space` 可配置归本机或远端 | 全部透传（含 `Cmd+Tab`） |
| **Win → Win** | `Ctrl`/`Alt`/`Win` 原样透传；`Alt+Tab` 可配置归本机或远端 | 全部透传 |

### 4.4 双向图文剪贴板（`crates/clipboard`）
* **通道**：独立走 Sidecar WebSocket 二进制帧（头信息 JSON + 可选 PNG/WebP 载荷），不干扰视频 UDP 流。
* **防回环**：维护最近一次远端写入的 `(sha256, timestamp)`；本地监听器触发时若哈希命中则静默丢弃。
* **体积保护**：纯文本上限默认 2 MiB，图片上限默认 15 MiB（超大图自动 WebP 无损/近无损压缩或按需拉取）。

### 4.5 多屏与隐私屏
* **Windows Host**：
  * 虚拟主屏模式：Apollo `dd_configuration_option = ensure_only_display`，连入自动关闭物理屏、断开自动还原。
  * 物理屏模式隐私屏：全屏顶层黑窗 + `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`（本机可见全黑、DXGI 捕获自动排除该窗）+ `WH_KEYBOARD_LL` / `WH_MOUSE_LL` 过滤非注入输入（保留 `Ctrl+Alt+Del` 应急）。
* **macOS Host**：
  * 虚拟主屏模式：`CGVirtualDisplay` 创建独立虚拟屏专供 `ScreenCaptureKit` 采集，内置屏亮度压零 + 物理屏全屏黑遮罩窗（`SCContentFilter` 按 `windowID` 排除黑窗）+ `CGEventTap` 按事件源过滤本地物理键鼠。

### 4.6 超级屏（自适应虚拟主屏）
* **Windows Host**：托管 Apollo **SudoVDA**，按控制端握手提交的 `(width, height, fps)` 动态生成主虚拟屏，支持无头与合盖运行。
* **macOS Host**：私有 **`CGVirtualDisplay`** 动态创建匹配分辨率 + 2× HiDPI + 120Hz 虚拟屏并设为串流目标，断开自动释放对象销毁虚拟屏。
* **分辨率切换平滑过渡**：修改分辨率或拖拽窗口自适应时，原生串流窗冻结当前最后一帧纹理，后台 ~1s 静默重连重建虚拟屏流，首帧到位后无缝替换，消除黑屏闪烁。

---

## 5. 侧通道控制协议草案（`crates/proto`）

统一使用双向 WebSocket + TLS（默认端口 `27995`，与 Apollo `27989` 段隔离），采用强类型 JSON 文本帧 + 二进制附件帧：

* `hello` / `auth`：交换设备 ID、OS 类型、能力位图（`hevc_444`, `av1_10bit`, `virtual_display`, `privacy_screen`）、客户端证书校验。
* `display.list` → 返回所有物理屏与虚拟屏列表（ID、名称、分辨率、缩放、刷新率、是否主屏）。
* `display.switch { target: "virtual" | "<id>", width?, height?, fps?, scale? }`
* `privacy.set { enabled: bool, block_local_input: bool }`
* `clipboard.sync { kind: "text" | "image", mime, sha256, size }` (+ 二进制载荷)
* `cursor.shape { shape_id }`（仅形状变化时推送）
* `telemetry.host`（1 Hz）：Host GPU 占用、显存、编码器状态、物理屏状态。
* `host.recover { action: "restart_media" | "restore_displays" }`：应急自愈接口。

---

## 6. 里程碑与验收标准

| 阶段 | 核心交付 | 硬性验收指标 |
|---|---|---|
| **Stage 0** | 探针 1（M4 Pro VT 4:4:4 + CGVirtualDisplay + RTX 5090 互通解码）<br>探针 2（Tauri + Metal + 48×48 透明悬浮球） | 实测数据落盘 `docs/PROBE_RESULTS.md`，确认 Mac Host 最优编码档与叠层 120fps 零掉帧 |
| **Stage 1** | **Mac → Win 全功能闭环**（取代原版 Moonlight） | `2560×1600 @ 120Hz` HEVC 4:4:4 硬解稳帧、自由鼠标、悬浮球、Cmd↔Ctrl、双向图文剪贴板、隐私屏/自适应虚拟主屏全通 |
| **Stage 2** | **Windows 控制端**（`render-win` + 复用全部前端） | Win → Win 同等 120Hz 4:4:4 零拷贝与全套办公功能通过 |
| **Stage 3** | **macOS 被控端**（`host-mac`） | Win → Mac、Mac → Mac 四向全通，含 120Hz HiDPI 虚拟主屏与等效隐私屏 |
