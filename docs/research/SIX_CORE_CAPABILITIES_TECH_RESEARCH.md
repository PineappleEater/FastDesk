# FastDesk 六大核心能力全面技术调研报告

> **证据边界说明**：本文严格区分三类信息来源——**【FastDesk 既有代码基线】**（已核实当前工作区 `仓库根目录` 中 16 个 Rust workspace crate、移动端独立 `apps/mobile/rust-core`、`docs/ARCHITECTURE.md`、`docs/ARCHITECTURE_ROADMAP.md` 与 `.github/workflows/ci.yml` 的实际实现与行号）、**【外部标准与生态调研】**（2025–2026 协议标准、OS 驱动签名要求、`iroh`/`noq` 多路径现状、Linux 图形与解码生态及竞品工程实践）、以及**【架构方案与待验证原型】**（面向下一阶段原型实验与正式落地的协议设计、量化估算与待确认决策点）。

---

## 总览：六大技术方向全景矩阵与跨模块耦合

### 1. 全景评估矩阵

| 技术方向 | 代码基线就绪度【已核实代码】 | 核心工程瓶颈 | 现在即可完成的原型与量化评估 | 正式落地的硬依赖 | 推荐启动顺位 |
| :--- | :--- | :--- | :--- | :--- | :---: |
| **1. 光标形态同步** | **中高**：Windows DXGI 光标位图采集与 GPU 合成已存在（`win_capture_encode.cpp`），缺热点/哈希/GDI 回退与客户端渲染 | 缺失 `HotSpot`、XOR 反色光标暗背景隐形、旧客户端反序列化崩溃与双光标风险 | Windows `HotSpot` + 标准光标 ID + 64-bit 哈希 + GDI 回退提取；本地回环状态同步原型与带宽实测 | 双向能力协商与旧版（含移动端）协议兼容；Win/Mac/Mobile/Linux 客户端本地光标渲染与 `host-mac` 去光标采集 | **P1** |
| **2. 多路径冗余传输** | **中高**：`iroh 1.6.0`（`noq`）+ `FastDeskPhysTransport` + `swap_connection` + `VideoReassembler` 去重均已就绪 | `iroh 1.6` 默认 `send_datagram()` 仅单发；全量双发会导致 `+100%` 流量并击穿中继配额；副路丢包误触发 ABR 降码率 | 双路径回环 + 可编程链路损伤仿真台（对比 4 档冗余策略的 P99 延迟、IDR 次数、丢帧率与额外流量倍率） | 与 **Xuange** 确认传输架构分层（应用层双连接 vs `noq` 多路径调度 vs Unified Muxer）及中继配额策略 | **P0**（先出实测数据供拍板） |
| **3. 麦克风回传** | **中**：下行 WASAPI Loopback + Opus + Core Datagram 与客户端 `WasapiOut` 已闭环；Host 侧已收客户端 Datagram | 双向语音**声学回声环路（AEC）**、两端晶振时钟漂移（±20–100 ppm）、Windows 虚拟麦内核驱动签名门槛 | 客户端采集 → Opus VoIP（48kHz 单声道 24–32kbps + DTX + In-band FEC）→ `DGRAM_KIND_MIC_OPUS` → 本地回环解码 + Jitter/PLC 验证 | Windows SYSVAD WaveRT 虚拟麦（EV 证书 + 微软 Attestation Signing）或第三方虚拟声卡路由；macOS HAL `AudioServerPlugIn`；各端系统权限与隐私指示灯 | **P2** |
| **4. 手柄透传** | **低**：FastDesk 原生代码库尚无任何手柄事件或虚拟设备代码（仅 `third_party/moonlight-common-c` 有回退支持） | Windows `ViGEmBus` 已 EOL；**macOS 被控端**受 Apple 受限特权 `com.apple.developer.hid.virtual.device` 硬锁；高回报率摇杆拥塞 | `CoreInputEvent::Gamepad*` + 下行震动紧凑协议；合成状态源验证映射/死区/120–250Hz 合并；Windows 本机 `ViGEmBus`/`WinUHid` 虚拟注入与断连自动拔出验证 | 多品牌实体手柄（Xbox/DualSense/Switch/蓝牙）实机映射与震动回归；Windows 驱动分发选型；macOS 被控端策略拍板 | **P3** |
| **5. 工作区 KDF v2** | **高**：桌面 `crates/p2p/src/crypto.rs` 与移动 `apps/mobile/rust-core/src/crypto.rs` 结构清晰，中继服务器已 100% 盲化 | 桌面/移动两处独立复制 KDF；移动端硬拒 `QrPairingPayload.v != 1`；静态盐 + PBKDF2-100k 存在离线字典预言机；升级后 `namespace_id` 变化导致新旧隔离 | 跨端 Argon2id Golden Test Vectors 一致性测试；多档 `(m, t, p)` 跨平台耗时/RSS 压测；消除 `p2p/src/lib.rs` 重复派生热点并补全桌面端 `ZeroizeOnDrop` | 先发“兼容解析 v1/v2”过渡版客户端，再切新工作区默认 v2；存量老工作区配置冻结 `kdf_version = 1` 与双栈平滑迁移路径 | **P0**（最快闭环且解除安全债） |
| **6. Linux 主控端** | **中低**：16 个 crate 中 8 个已可直编、3 个补系统库可编，但缺 `crates/render-linux` 与 `desktop` 入口门控 | **Wayland 禁止顶层窗绝对定位**，导致 ADR-01 独立透明 `orb` 子窗架构失效；WebKitGTK 2.54+ `DMABUF` 透明窗 Bug；AMD/NVIDIA `P410`/`XV30` vs Intel `Y410` 4:4:4 差异 | 梳理全发行版构建依赖；上线 `ubuntu-latest` CI 编译测试；抽象 `NativeStreamHandle` trait；补齐 `input-map` Linux 映射与 `clipboard` Wayland 开关 | Intel/AMD/NVIDIA 三家 GPU 在 GNOME/KDE Wayland 与 X11 上的真实图形零拷贝、锁鼠、快捷键抑制、小数缩放与中文 IME 验证 | **P1**（先立 CI 与抽象接口） |

### 2. 跨模块架构耦合图（动工前必须锁定的公共边界）

六个项目并非孤立功能，它们在 **协议层（`core-proto`）**、**跨端重复代码（`apps/mobile/rust-core`）** 与 **桌面渲染抽象层** 存在高度耦合：

```mermaid
flowchart TD
    subgraph SharedBoundary["必须优先冻结的两大公共契约"]
        P["core-proto 能力协商与向后兼容框架<br/>(ClientHello/HostCapabilities + 未知类型容错)"]
        R["Desktop NativeStreamHandle 统一 Trait<br/>(消除 main.rs 平台 cfg 重复)"]
    end

    C1["1. 光标形态同步<br/>(新增 Cursor 流 + 本地光标渲染)"]
    C2["2. 多路径冗余传输<br/>(Dual-Path / noq / Muxer)"]
    C3["3. 麦克风回传<br/>(新增 DGRAM_KIND_MIC_OPUS)"]
    C4["4. 手柄透传<br/>(新增 Gamepad Input/Rumble)"]
    C5["5. 工作区 KDF v2<br/>(Argon2id + 双栈迁移)"]
    C6["6. Linux 主控端<br/>(新建 crates/render-linux)"]

    M["apps/mobile/rust-core<br/>(独立 Cargo Workspace: 独立复制了 crypto.rs 与 core_client.rs!)"]

    P --> C1
    P --> C2
    P --> C3
    P --> C4
    R --> C1
    R --> C6
    C5 --> M
    P --> M
```

> [!IMPORTANT]
> **前置红线（已核实代码）**：`apps/mobile/rust-core` 是独立 Cargo Workspace（见 [Cargo.toml](../../apps/mobile/rust-core/Cargo.toml#L1-L13)），手工复制了 [crypto.rs](../../apps/mobile/rust-core/src/crypto.rs) 和 [core_client.rs](../../apps/mobile/rust-core/src/core_client.rs)（未依赖根 workspace 的 `fastdesk-p2p` / `fastdesk-core-proto`）。如果直接在 `core-proto` 的 `ControlMessage`（`#[serde(tag = "type")]`）中无条件向旧客户端发送新变体，旧桌面端与移动端会直接反序列化失败断流。**任何新协议字段/消息都必须以握手能力位（`#[serde(default)]`）为门控，且核心密码学与协议常量建议抽离共享或绑定 Golden Vector 测试。**

---

## 一、光标形态同步（Cursor Shape Synchronization）

### 1. FastDesk 代码基线核查【已核实代码】

当前 FastDesk 采用**被控端 GPU 合成光标入视频帧 + 主控端隐藏本地箭头**的模式：
- **Windows Host（已有半成品采集基础）**：
  - [win_capture_encode.cpp](../../crates/host-win/csrc/win_capture_encode.cpp#L1119-L1216) 已定义 `struct CursorState` 与 `update_shape_from_dxgi()`，完整解析 `DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR`（直通 Alpha 转预乘 BGRA）、`MASKED_COLOR` 与 `MONOCHROME`（AND + XOR 双平面）。
  - [win_capture_encode.cpp](../../crates/host-win/csrc/win_capture_encode.cpp#L4034-L4061) 在 `AcquireNextFrame` 每次 `finfo.LastMouseUpdateTime != 0` 时调用 `dupl->GetFramePointerShape()` 更新 `CursorState`，经 `AsyncNvencMailbox::cursor_snap`（[L3356-L3435](../../crates/host-win/csrc/win_capture_encode.cpp#L3356-L3435)）交由 `GpuCursorOverlay` 烧录进 NVENC/MF 编码画面。
- **macOS Host**：
  - [mac_capture_encode.m](../../crates/host-mac/objc/mac_capture_encode.m#L505) 硬编码 `cfg.showsCursor = YES`，由 `ScreenCaptureKit` 直接将光标画入视频帧。
- **Client 渲染端**：
  - Windows 主控端（[win32_native.rs](../../crates/render-win/src/win32_native.rs#L1457-L1492)）在 `WM_SETCURSOR` 中仅支持二值切换：`hide_local_cursor == true` 时 `SetCursor(None)`，否则恢复 `IDC_ARROW`。
  - macOS 主控端（[metal_window.m](../../crates/render-mac/objc/metal_window.m#L18-L29)）同样仅通过全透明 `fd_clear_cursor()` 隐藏本地光标。

**核查暴露的 4 个具体代码缺口**：
1. **`HotSpot` 丢失**：`update_shape_from_dxgi()` 完全忽略了 `DXGI_OUTDUPL_POINTER_SHAPE_INFO.HotSpot`（`x, y`）。客户端若用 `(0, 0)` 热点渲染工字文本光标（I-Beam）、十字准星或居中缩放双箭头，真实点击点会偏移 8–16 px。
2. **反色/XOR 光标可读性缺陷**：[win_capture_encode.cpp](../../crates/host-win/csrc/win_capture_encode.cpp#L1206-L1209) 将 `MONOCHROME` 的 `AND=1, XOR=1` 反色像素硬编码为深灰 `rgba(20, 20, 20, 235)`，在深色 IDE/终端上几乎不可见。
3. **无 GDI / UAC / 锁屏回退采集**：当切入 UAC 安全桌面、锁屏或 DXGI 暂不可用走 GDI 回退时，`GetFramePointerShape` 不可用，必须回退 `GetCursorInfo()` + `GetIconInfo()` + `GetDIBits()`。
4. **无标准光标识别与形态哈希缓存**：每次形态变动都重写整块 `bgra` vector，未做系统标准光标快速判定，也未计算内容哈希供跨帧/跨端 LRU 复用。

### 2. 行业方案与技术难点对比【外部调研】

| 方案维度 | Microsoft RDP | Parsec | RustDesk | FastDesk 推荐设计 |
| :--- | :--- | :--- | :--- | :--- |
| **传输载体** | Fast-Path Pointer PDU (`TS_FP_CACHEDPOINTERATTRIBUTE`) | 独立低延迟控制通道 | Protobuf `CursorData` / `CursorPosition` 侧通道 | `core-proto` 独立二进制消息（或专属 UniStream/Control 帧），**不走 Sidecar HTTP**（消除 50ms 轮询延迟） |
| **带宽优化** | 服务器分配 `cacheIndex` 的有状态 LRU 缓存 | 客户端本地哈希缓存 + 标准光标 ID | 哈希缓存 + 仅变更发送 | **两级编码**：① 14 个系统标准光标仅发 `1B std_id`（客户端用本地原生高清矢量光标）；② 自定义光标发 `u64 shape_hash` + 客户端 `LRU(64)`，未命中才发压缩 RGBA |
| **XOR 反色光标** | 原生保留 AND/XOR 掩码交由客户端绘制 | 统一规范化 RGBA（对 XOR 像素加反向描边） | 转 RGBA32 | **Windows→Windows** 可保留或转 RGBA+双色描边；跨 OS 统一为**非预乘 RGBA32 + 对 XOR 像素合成 1px 亮白外描边+黑芯**，确保深浅主题全可见 |
| **高 DPI 与缩放** | 客户端按会话缩放因子缩放光标与热点 | 随视口缩放动态调整光标尺寸 | 支持位图按比例缩放 | 携带 Host 端 `host_dpi_percent`（或 `cursor_logical_size`），客户端结合视口缩放比计算最终渲染尺寸与热点，杜绝 200% Host → 100% Client 出现“巨型光标” |

### 3. 协议扩展与新旧兼容设计【架构方案】

**核心原则：绝不出现“双光标”或“无光标”，也绝不触发旧版客户端反序列化断连。**

1. **握手能力协商（100% 向后兼容）**：
   - `ClientHello`（[control.rs](../../crates/core-proto/src/control.rs#L233-L248)）新增 `#[serde(default)] pub supports_client_cursor: bool`（旧客户端缺失时默认 `false`）。
   - `HostCapabilities`（[control.rs](../../crates/core-proto/src/control.rs#L193-L205)）新增 `#[serde(default)] pub supports_cursor_sync: bool`。
   - **决策真值表**：
     - 仅当 `client.supports_client_cursor && host.supports_cursor_sync && mouse_mode == FreeAbsolute` 时，进入 **Client-Rendered Cursor 模式**：Host 禁用 `GpuCursorOverlay`（macOS 设 `cfg.showsCursor = NO`），推送形态更新；Client 显示同步后的本地硬件光标。
     - 任一端不支持、或切入 `LockedRelative`（3D 游戏相对锁鼠）、或 Host 检测到光标被应用软件自绘隐藏（`visible == false` 且游戏内自绘）时：自动无缝回退至 Host 内嵌光标或隐藏本地光标。
2. **紧凑二进制光标帧（新增 `MAGIC_CURSOR_STREAM = 0xFA` 或独立信令）**：
   - 采用可靠有序 QUIC UniStream（单向流，无队头阻塞视频帧，单条帧仅 12–1,500 字节）：
     - `CursorVisible { seq: u32, visible: bool }`（6 B）
     - `CursorStdShape { seq: u32, std_id: u8 }`（6 B，映射 Win32 `IDC_ARROW` 等 14 种标准形态）
     - `CursorCustomRef { seq: u32, shape_hash: u64 }`（13 B，命中客户端 `LRU(64)` 缓存）
     - `CursorCustomBitmap { seq: u32, shape_hash: u64, w: u16, h: u16, hot_x: i16, hot_y: i16, host_dpi: u16, codec: u8 (0=RawRgba, 1=ZstdRgba), payload: Bytes }`
   - **带宽估算**：典型 32×32 RGBA 原始 4,096 B，Zstd/Deflate 压缩后约 `0.4–1.2 KB`；日常办公光标切换 `<3 次/秒` 且 90%+ 命中标准 ID 或 `LRU(64)` 缓存，平均带宽 **`<2 KB/s`**（在 80 Mbps 视频流中占比 `<0.02%`）。
3. **Windows 标准光标快速识别技巧**：
   - 在 DXGI 收到新形状时，顺带调用极低开销的 `GetCursorInfo(&ci)`（`<5 µs`），将 `ci.hCursor` 与预缓存的 `LoadCursorW(NULL, IDC_*)` 句柄数组比对：命中即直接下发 `std_id`（0 像素传输，且 macOS/Linux 客户端可直接映射为系统原生 `NSCursor.IBeamCursor` / `pointingHandCursor` / XCursor，丝般顺滑且自适应 Retina）。

### 4. 现在可完成 vs. 正式落地依赖

- **现在即可完成（Windows Host 原型 + 状态同步验证）**：
  1. 改造 [win_capture_encode.cpp](../../crates/host-win/csrc/win_capture_encode.cpp#L1119-L1216)：在 `CursorState` 补齐 `hot_x / hot_y / shape_type / std_cursor_id / shape_hash`；修正 `MONOCHROME` XOR 反色像素为白描边黑芯；新增开关 `embed_cursor_in_video: atomic<bool>` 控制 `GpuCursorOverlay`；补充 `GetCursorInfo` + `GetIconInfo` 的 GDI 回退提取函数。
  2. 在 `crates/core-proto` 中新增光标帧编解码、客户端 `CursorShapeCache`（LRU 64）与单元测试，并跑通本地 Windows 采集 → 编码 → 回环解码的状态同步原型，量化实测：**形态变更到回调延迟（目标 `<2 ms`）、标准光标命中率、缓存命中率、平均/峰值字节开销、以及零切换时 CPU 增量（目标 `0%`）**。
- **正式落地的依赖**：
  1. **协议与存量兼容**：落地握手能力协商，同步更新 `apps/mobile/rust-core/src/core_client.rs`，回归测试“新 Host + 旧 Client / 旧 Host + 新 Client / 新 Host + 手机端”四种组合无双光标与断流。
  2. **全端渲染实现**：
     - Windows (`render-win`)：`CreateIconIndirect` 构建 `HCURSOR` 缓存池（**严防 GDI 句柄泄漏，LRU 淘汰与退出时必须 `DestroyIcon`**），接管 `WM_SETCURSOR`。
     - macOS (`render-mac`)：`NSImage` + `NSCursor initWithImage:hotSpot:`（注意 Retina 2× 缩放）+ `resetCursorRects`；`host-mac` 补齐 `cfg.showsCursor = NO` 与 `NSCursor.currentSystemCursor` 采集。
     - 移动端：在指针/触控板模式下，利用同步过来的 `std_id` 渲染对应的高清矢量指针样式（直接呼应上一轮手机 UX 调研中的“消除悬停盲区”原则）。

---

## 二、多路径冗余传输（Multipath Redundant Transport）

### 1. FastDesk 代码基线核查【已核实代码】

FastDesk 传输层已经具备推进多路径冗余的极佳底座：
- **QUIC 底层栈**：[Cargo.toml](../../crates/p2p/Cargo.toml#L17-L23) 已锁定 **`iroh = "1.6.0"`**（底层为 `noq = "1.6.0"` / `noq-proto` / `noq-udp`）并启用 `unstable-custom-transports`。
- **物理网卡自定义传输**：[phys_transport.rs](../../crates/p2p/src/phys_transport.rs) 已实现 `FastDeskPhysTransport`（`CustomTransport`），具备 VPN 旁路（`IP_UNICAST_IF`/`IP_BOUND_IF`/`SO_BINDTODEVICE`）和打洞 Socket 提升能力。
- **应用层天然去重与热迁底座**：
  - [wire.rs](../../crates/core-proto/src/wire.rs#L115-L268)：视频分片携带 `(frame_id: u32, shard_idx: u16, kind)`，音频包携带 `seq: u16`。接收端 `VideoReassembler` 与 `AudioQueue` 已按序列号索引，重复到达的同分片/同音频包天然幂等（仅需确认对已 emit 帧的迟到副本不做重入与重复计数）。
  - [session.rs](../../crates/core-proto/src/session.rs#L408-L418,L835-L865)：已实现 `CoreFrameSink::swap_connection()` 与 `resume_session_id` 无重启热切换，以及交错 XOR-FEC（默认 `fec_group_size = 4`，即 `+25%` 校验开销）+ 单分片 UDP NACK（`DGRAM_KIND_VIDEO_NACK`）。
- **外部核实的关键约束（`iroh 1.6` / `noq`）**：虽然 `noq` 在 QUIC 协议层原生支持 IETF QUIC Multipath（多路径独立包号空间、RTT 与拥塞控制），但 `iroh 1.6` 面向应用暴露的 `Connection::send_datagram()` 仍交由内部路径调度器择优**单路径发送**，并未提供公开 API 让应用层指定“将特定 datagram 同时双发到多条已验证路径”。

### 2. 三大传输架构路线对比（供与 Xuange 拍板）【外部调研 + 架构分析】

| 维度 | 路线 A：应用层双 QUIC 连接冗余（`core-proto` Dual-Path Sink） | 路线 B：QUIC 层原生多路径调度（`iroh` / `noq` Multipath） | 路线 C：`FastDesk Unified Muxer`（ADR-04 升级 1，自研 UDP+AEAD 路由器） |
| :--- | :--- | :--- | :--- |
| **核心实现位置** | `crates/core-proto` + `crates/p2p` | 需升级/patch `noq` / `iroh` 路径调度器 | `crates/p2p` 新增独立多路径 UDP+AEAD 层 |
| **路径形态** | 同会话挂载 `Primary Conn`（如直连 P2P）+ `Secondary Conn`（如 Relay / 副网卡 / Tailscale），复用 `resume_session_id` 扩展为 `attach_path` | 单 `iroh::Connection` 内部并发调度多条 `Path` | 单会话抽象逻辑管道，下挂 `IrohQuic` 与 `DirectUdp` |
| **语义感知能力（极关键）** | **强**：精准区分 Input / Audio / NACK / IDR / P 帧 / FEC 校验包，按需只双发关键数据 | **弱**：传输层对上层帧语义透明，难以仅双发 IDR 或把 FEC 校验劈分到副路 | **中~强**：可在包头携带 1B 优先级标记，但需自建重排/流控/加密 |
| **对 `iroh` 升级兼容性** | **极高**：100% 走公有 API，零 fork 维护成本 | **低**：强耦合 `noq` 内部调度接口，需等上游合入或自维护 fork | **高**，但需同时维护两套加密/NAT 保活机制 |
| **Moonlight 回退兼容** | 仅服务 `FastDesk Core`（主力引擎） | 仅服务 `FastDesk Core` | 可同时覆盖 `Core` 与 `Moonlight` 回退路径 |
| **ABR 交互复杂度** | 需将 `AdaptiveBitrateController` 绑定至主路径健康度，防止副路丢包误杀主路码率 | 拥塞控制下沉至 `noq` 每条 Path 独立维护，但应用层仍需读取单路径 `PathStats` | 需完全自研跨路径拥塞估计 |
| **综合推荐度** | **强烈推荐作为首期与主线方案** | 中长期跟进上游 `noq` 自定义 Scheduler 能力 | 仅当确定需给 Moonlight 回退也做 `<150ms` 无黑屏热切时启动 |

### 3. 四档冗余策略与额外流量量化评估模型【机制分析与定量测算】

**核心结论：远程桌面绝不能采用“100% 全量双发”。** 在 80 Mbps 4:4:4 场景下，全量双发会让副路白白多吃 80 Mbps（直接击穿 `crates/relay-server` 默认 `25 Mbps` 限速和 `50 GB/月` 配额，见 [lib.rs](../../crates/relay-server/src/lib.rs#L58-L59)）。必须采用**语义分级或劈分式冗余**：

假设主路径码率为 $R_v$（典型办公/设计 4:4:4 取 `50 Mbps`，游戏/高动态取 `80 Mbps`），已有交错 XOR-FEC（`group=4` 占 `25%`），双向交互流约 `0.15 Mbps`（输入 + NACK + 控制 + 音频 96 kbps）：

| 冗余策略档位 | 主路径发送内容 | 副路径发送内容 | 额外流量倍率（相对基线总字节） | 副路带宽实耗（@50 Mbps 主码率） | 抗劣化能力与适用边界 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **S0 · 基线单路**（现状） | 视频数据 + 25% FEC + 音频 + 控制 | 空闲（仅保活） | **`0%`**（总流量 = 1.25×视频净荷） | `<0.02 Mbps` | 抗 Wi-Fi ≤15 包连续突发丢包；遇单路 >25ms 黑洞/漫游必卡顿等 IDR |
| **S1 · 全量镜像（Full Mirror）** | 全量数据包 | 100% 镜像副本 | **`+100%`** | `~62.5 Mbps` | 延迟取 $\min(\text{OWD}_1, \text{OWD}_2)$，抗任意单路断流；**严禁走中继或蜂窝**，仅限低码率（≤15 Mbps）双有线/专线 |
| **S2 · 关键流冗余（Critical-Only，推荐默认）** | 全量视频 + 25% FEC + 音频 + 控制 | **仅镜像：输入事件 + 控制 + NACK + 音频 + 视频 IDR/配置帧**（关键帧按 3–5s 或切景 1 次估算 ~1.5–3 Mbps） | **`+3% ~ +7%`** | **`~1.7 ~ 3.2 Mbps`** | 键鼠不卡、语音不断、丢包切流时 IDR 毫秒直达不黑屏；中继小时流量仅增 `~0.8–1.4 GB`，极易承受 |
| **S3 · FEC 异路劈分（Split-FEC）** | 视频原始数据分片 + 音频 + 控制 | **将原本走主路的 25% XOR-FEC 校验分片改走副路** + 镜像关键控制/音频 | **净新增 `<2%`**（总冗余率维持 ~25%，但把主副路丢包解耦为独立事件！） | `~12.5 Mbps` | 主路突发丢包与副路独立，相同 25% 冗余下可恢复率呈指数提升；**硬前提**：双路径单程延迟差 $\Delta\text{OWD} \le 18\text{ ms}$（否则校验包迟到超出 `max_reorder_wait = 24 ms` 失效） |
| **S4 · 丢包触发动态双发（Loss-Triggered Burst）** | 全量视频 | 常态执行 **S2**；一旦主路连续 2 帧出现 `NACK` 或 `loss_ppm ≥ 5000` 或 RTT 激增 `> 2×base + 20ms`，在 1–3s 保护窗内按副路容量上限（如 Relay 上限 12 Mbps）冗余发送最新帧/P帧与关键帧，稳定后退回 S2 | 稳态 **`+3% ~ +7%`**；劣化尖峰 **`+15% ~ +35%`**（受副路硬帽封顶） | 稳态 `~2 Mbps`；尖峰 `≤12 Mbps` | **体感与流量成本的帕累托最优解**：平时省流量，Wi-Fi 抖动/漫游瞬间兜底不卡顿 |

> [!TIP]
> **必须规避的三个多路径暗坑**：
> 1. **重排窗口（`max_reorder_wait`）与 $\Delta\text{OWD}$ 失配**：`VideoReassembler` 默认 `max_reorder_wait = 24 ms`（[wire.rs](../../crates/core-proto/src/wire.rs#L610)）。若主路直连 RTT=5 ms 而副路中继 RTT=45 ms（单程差 ~20 ms），S3 劈分 FEC 校验包大概率晚到失效！因此 **S3 仅在 $\Delta\text{RTT} < 20\text{ ms}$ 的双近似路径（如 Wi-Fi + 5G 或双宽带）自动启用**，高延迟差组合（直连 + 远端中继）应锁定 **S2 / S4**。
> 2. **防迟到副本污染统计**：副路迟到分片到达已完成/已发射的 `frame_id` 时，必须被静默丢弃且**绝不能**计入丢包率或触发无意义 NACK。
> 3. **ABR 独立采样**：`ClientTelemetry` 需上报分路径统计（`primary_loss_ppm` vs `effective_post_redundancy_loss_ppm`），既能用主路真实丢包触发 S4 保护，又能防止“冗余掩盖了真实拥塞导致继续推高码率”。

### 4. 现在可完成 vs. 正式落地依赖

- **现在即可完成（双路径性能实验台与流量评估报告）**：
  1. 在 `crates/core-proto` 旁构建离线/本机**双路径仿真基准测试**（无需改正式协议，复用双 `iroh` loopback 端点 + 自定义 `CustomTransport` 注入器）：模拟 Gilbert-Elliott 突发丢包（0.5% / 2% / 5%）、双路延迟差（0 / 10 / 25 / 50 ms）与单路 200ms 瞬断黑洞。
  2. 跑齐 **S0 / S1 / S2 / S3 / S4** 五组对照实验，输出量化 CSV 与图表：**帧完整交付率（Effective Coverage）、P50/P95/P99 帧到达延迟、卡顿/IDR 恢复次数、总发送字节倍率（Extra Byte Ratio）与副路峰值带宽**。
- **正式落地的依赖**：
  1. **与 Xuange 拍板传输架构**：确认采用 **路线 A（`core-proto` Dual-Path）** 还是 **路线 B（`noq` 底层多路径）** 或 **路线 C（Unified Muxer）**。
  2. **明确中继带宽成本边界**：确认公共中继（`relay.alex-liang.com`）与私有中继（`crates/relay-server`）是否允许副路常驻 S2/S4，及对应的速率上限与月配额扣减策略。

---

## 三、麦克风回传（Microphone Passthrough）

### 1. FastDesk 代码基线核查【已核实代码】

- **下行音频（Host → Client）已完整落地**：
  - Windows Host（[win_capture_encode.cpp](../../crates/host-win/csrc/win_capture_encode.cpp#L4450-L4535)）：WASAPI Loopback（`eRender`, `eConsole`, 48kHz stereo float32）→ `libopus`（`OPUS_APPLICATION_RESTRICTED_LOWDELAY`, 96kbps CBR, 5ms = 240 samples/ch）→ `DGRAM_KIND_AUDIO_OPUS = 0x03`。
  - Windows Client（[wasapi_audio.rs](../../crates/render-win/src/wasapi_audio.rs)）：共享模式 `WasapiOut` + `AUTOCONVERTPCM`，25ms 缓冲。
  - Mobile Core（[audio_stream.rs](../../apps/mobile/rust-core/src/audio_stream.rs)）：有界 `AudioQueue`（`MAX_QUEUED_PACKETS = 12`, `MAX_PACKET_AGE = 80ms`）与 RFC 6716 Opus 帧校验。
- **上行传输现成挂载点**：
  - Host 侧 [session.rs](../../crates/core-proto/src/session.rs#L1162) 已持续运行 `conn_nack.read_datagram().await` 处理客户端发来的 QUIC Datagram。新增 `DGRAM_KIND_MIC_OPUS = 0x05` 即可零额外连接开销复用。
- **编译链注意点**：桌面端三平台均已接入 `libopus`（Windows vcpkg 静态库 / macOS Homebrew `libopus.a` / Linux `libopus-dev`），但 `apps/mobile/rust-core/Cargo.toml` 尚未链接 `libopus`（移动端上行编码需确认走 Rust 静态编 `libopus` 还是原生层编/解码）。

### 2. 音频采集、编码与语音前处理（DSP）设计【外部调研 + 架构方案】

```mermaid
flowchart LR
    subgraph Client["主控端 (Client)"]
        M1["麦克风采集<br/>(WASAPI eCapture / VoiceProcessingIO / PipeWire / AAudio)"]
        M2["语音前处理 DSP<br/>(AEC 回声消除 ← 下行参考PCM + NS 降噪 + AGC + VAD)"]
        M3["Opus VoIP 编码<br/>(48kHz Mono · 20ms · 24-32kbps VBR · DTX · In-band FEC)"]
        M1 --> M2 --> M3
    end

    subgraph Net["QUIC Datagram (Core)"]
        D["DGRAM_KIND_MIC_OPUS (0x05)<br/>seq(u16) · flags(u8: DTX/FEC) · ts_us(u32) · payload"]
    end

    subgraph Host["被控端 (Host)"]
        H1["自适应 Jitter Buffer (20-60ms)<br/>+ 丢包隐藏 (Opus PLC / FEC)"]
        H2["Opus 解码 + 漂移微调重采样<br/>(消除 ±50ppm 晶振漂移)"]
        H3["主机虚拟麦克风注入<br/>(Win: SYSVAD WaveRT / Mac: HAL PlugIn / Linux: PipeWire)"]
        H1 --> H2 --> H3
    end

    M3 --> D --> H1
```

**四个关键工程规格**：
1. **编码参数（与下行系统音解耦）**：
   - 必须使用 **`OPUS_APPLICATION_VOIP`**、**48 kHz 单声道（Mono）**、**20 ms 帧长（960 samples，兼顾低延迟与抗抖动；极低延迟档可选 10 ms）**、**24–32 kbps VBR**。
   - 强制开启 **`OPUS_SET_DTX(1)`**（静音不连续传输，静默期每 400ms 发 1 字节保活，码率 `<1 kbps`）与 **`OPUS_SET_INBAND_FEC(1)`** + **`OPUS_SET_PACKET_LOSS_PERC(5)`**（单包丢失可由下一包内置 LBRR 恢复，无需等待重传！）。
2. **声学回声消除（AEC，最高优先级体验红线）**：
   - 远程桌面下，Host 播放的语音会议/游戏队友声音经下行链路从 Client 扬声器放出，若不做 AEC，会立刻被 Client 麦克风回录传回 Host，引发啸叫与严重回声。
   - **分层解法**：
     - iOS / Android / macOS：优先调用系统硬件级语音通道（macOS/iOS `kAudioUnitSubType_VoiceProcessingIO` / `AVAudioSessionModeVoiceChat`；Android `AudioSource.VOICE_COMMUNICATION` + `AcousticEchoCanceler`）。
     - Windows / Linux：采集端接入 **`webrtc-audio-processing`（AEC3 + NS + AGC）**，将即将写入本地 `WasapiOut` 的下行 PCM 拷贝一份作为 AEC Far-End Reference（参考信号），同时支持用户戴耳机时一键关闭 AEC 以保高保真音色。
3. **异步时钟漂移补偿（30 分钟长通话必踩坑）**：
   - 客户端录音时钟与被控端虚拟麦消费时钟必然存在 `20–100 ppm` 偏差（每分钟漂移 1–6 ms），超过 15 分钟就会导致缓冲区欠载爆音或堆积延迟。
   - 主机端 Jitter Buffer 需监控水位移动平均：在 VAD 判定静音/低能量区间，采用无感微幅增删采样（或 `speexdsp` / 线性微步 `±0.1%` 动态重采样）维持水位在 `20–40 ms` 区间。
4. **控制信令与防窃听隐私机制**：
   - `ControlMessage` 新增 `SetMicPassthrough { enabled: bool, sample_rate: u32, channels: u8, frame_ms: u8 }` 与 `MicStateChanged { active: bool, virtual_device_name: String, error: Option<String> }`。
   - **默认关闭**：每次建立会话均默认静音/未启用；仅当用户主动点击开启（或 Push-to-Talk 按住说话）才打开麦克风采集；双方 UI（主控顶栏 + 被控端托盘/OSD）常驻高可见度红色麦克风图标。

### 3. 主机音频接入方案对比（正式落地核心依赖）【外部调研】

| 被控端 OS | 技术方案 | 权限 / 签名 / 合规门槛 | 用户安装体验 | 结论 |
| :--- | :--- | :--- | :--- | :--- |
| **Windows（路线 W1 · 正式自研）** | 基于微软官方 **SYSVAD + WaveRT** 改造轻量级虚拟麦克风驱动（WDM Audio，共享环形内存或私有 IOCTL 供 `fastdesk-sidecar` 喂入解码后 PCM） | **高**：必须持有企业 **EV 代码签名证书** + 注册 **Microsoft Partner Center 硬件开发者账号** → 提交 **Attestation Signing（证明签名）**（虚拟音频无需跑完整物理硬件 HLK，但需经微软签名才能在 Win10/11 64-bit 安全启动下加载） | 安装器一键静默装好，出现原生 `FastDesk Virtual Microphone`，Zoom/Teams/微信/游戏零配置即用 | **正式落地终极方案** |
| **Windows（路线 W2 · 过渡兼容）** | 不捆绑驱动，自动探测主机已安装的虚拟声卡（如 VB-Cable / Virtual Audio Cable），Sidecar 将解码 PCM 写入其 `Input` 渲染端点 | **零签名成本**；⚠️ 注意 VB-Cable 许可证禁止第三方软件擅自重新打包分发，仅能做“检测已安装设备 + 指引用户官网自装” | 需用户手工装第三方驱动并选对录音端点，门槛偏高 | **早期内测与过渡期可用** |
| **macOS** | 用户态 **CoreAudio HAL `AudioServerPlugIn`**（参考开源 `BlackHole` 裁剪为仅暴露 1 个输入设备 + 共享内存环形缓冲），安装至 `/Library/Audio/Plug-Ins/HAL/` | **中**：**无需 KEXT，无需 Apple 受限 Entitlement**；常规 Apple Developer ID 签名 + Notarization 公证即可；安装时需一次管理员提权并重启 `coreaudiod` | 一次授权即可长期生效，Apple Silicon 完全原生 | **明确可行，开发成本远低于 Win 驱动** |
| **Linux** | **PipeWire** 原生创建虚拟 `Audio/Source` 节点（`libpipewire` / `pw-cli`），老发行版回退 PulseAudio `module-null-sink` + remapped source | **极低**：纯用户态、零驱动、零 root 权限 | 会话开始动态创建、断开自动销毁，零系统残留 | **最优雅，零阻塞** |

### 4. 现在可完成 vs. 正式落地依赖

- **现在即可完成（采集、编码与本地回环验证）**：
  1. 在 Windows / macOS 实现麦克风采集原型（`WASAPI eCapture` 或 Rust `cpal` 48kHz float32 → 重采样/混单声道）→ `libopus` VoIP 编码（20ms, 24/32kbps, DTX=1, FEC=1）。
  2. 在 `crates/core-proto` 中定义 `DGRAM_KIND_MIC_OPUS = 0x05` 封装与轻量 `MicJitterBuffer`（含 In-band FEC 恢复 + Opus PLC 丢包隐藏），跑通**本地 QUIC 回环采集 → 编码 → 模拟 0%/2%/5% 丢包 → 解码 → 写入本地扬声器/WAV 文件**验证，实测：端到端延迟（目标 `<40 ms`）、DTX 静音流量（目标 `<1 kbps`）、5% 随机丢包听感、30 分钟连续跑测无爆音与内存泄漏。
- **正式落地的依赖**：
  1. **权限管理闭环**：macOS `NSMicrophoneUsageDescription` + TCC 弹窗引导；Windows 麦克风隐私设置被拒时的明确诊断提示；iOS `AVAudioSession` 与 Android 14+ `RECORD_AUDIO` + `FOREGROUND_SERVICE_TYPE_MICROPHONE` 适配。
  2. **主机虚拟音频接入**：立项 Windows SYSVAD WaveRT 虚拟麦驱动与 EV 证书/Attestation Signing 流程（或先上线 W2 外部虚拟声卡检测模式），以及 macOS `AudioServerPlugIn` 签名打包。
  3. **真实设备回声消除（AEC）联调**：在笔记本自带扬声器+内建麦环境下实测无回声、无误吞人声。

---

## 四、手柄透传（Gamepad Passthrough）

### 1. FastDesk 代码基线核查【已核实代码】

- 全仓库搜索 `gamepad` / `MultiController` / `xinput` / `vigem` / `gilrs` 均无命中：**FastDesk 原生 Core 与 `host-proto` 尚未包含任何手柄输入通道**。
- [control.rs](../../crates/core-proto/src/control.rs#L475-L483) 的二进制输入流（Stream 1）仅使用 Tag `1..=8`，可直接平滑扩展手柄 Tag。
- [control.rs](../../crates/host-proto/src/control.rs#L10-L18) 的 Moonlight ENet 解析器也尚未实现 `MULTI_CONTROLLER_MAGIC`（`0x0000_000C` / `0x0000_000D`），但客户端回退到 Apollo/Sunshine 时 `third_party/moonlight-common-c` 原生已带 `LiSendMultiControllerEvent`。

### 2. 跨平台手柄输入事件模型与协议设计【外部调研 + 架构方案】

1. **统一规范化手柄协议（Canonical Gamepad Schema）**：
   - 对齐 XInput + DualSense 标准，扩展 `CoreInputEvent`（Stream 1 可靠事件走 `Arrival/Disconnect`，高频状态建议可选走 **QUIC Datagram `DGRAM_KIND_GAMEPAD_STATE = 0x06`** 或 Stream 1 节流合并，防止弱网下可靠流队头阻塞导致“操作延迟 500ms 才松摇杆”！）：
     - **连接/拔出事件（可靠控制流）**：`GamepadArrival { slot: u8 (0..3), kind: GamepadKind (Xbox360 | DualShock4 | DualSense), capabilities: u16 (rumble | trigger_rumble | gyro | touchpad | led) }` / `GamepadDisconnect { slot: u8 }`。
     - **状态快照帧（极紧凑 22 字节）**：
       ```text
       [0..1]  slot (u8) + flags (u8)
       [2..4]  seq (u16, 用于 Datagram 乱序丢弃旧状态)
       [4..8]  buttons (u32 bitmask: 覆盖 ABXY/LB/RB/Start/Back/Guide/L3/R3/DPad/Touchpad/Share/Paddles)
       [8..10] left_trigger (u8), right_trigger (u8)
       [10..18] lx (i16), ly (i16), rx (i16), ry (i16)
       [18..22] client_ts_ms (u32, 延迟诊断)
       ```
     - **震动反馈下行（Host → Client，10 字节）**：`GamepadRumble { slot: u8, low_freq_motor: u16, high_freq_motor: u16, left_trigger_motor: u16, right_trigger_motor: u16 }`（走 Datagram 即可）。
   - **回报率节流与死区策略**：
     - 实体游戏手柄（尤其是有线 PS5 / 第三方超频手柄）原生回报率可达 `500–1000 Hz`。客户端采集线程需做：**按键边沿变更立即发送 + 模拟摇杆/扳机按 `120–250 Hz`（4–8 ms）合并发送 + 静止死区滤波**（静止时零发包，运动时单手柄带宽仅 `~20–45 kbps`）。
2. **客户端采集库对比**：
   - **`gilrs`（纯 Rust）**：编译轻量，覆盖 Windows XInput/WGI 与 Linux `evdev`，但 macOS 后端与杂牌手柄映射库维护滞后，且缺乏 DualSense 陀螺仪/自适应扳机支持。
   - **原生 API + 嵌入 `SDL_GameControllerDB` 映射表（推荐）**：直接内嵌开源 `gamecontrollerdb.txt` 映射（按 USB VID/PID/GUID 映射到统一规范按键），Windows 用 `Windows.Gaming.Input` / `RawInput`（支持蓝牙与非 XInput 手柄），macOS/iOS 用原生 `GameController.framework`（`GCController` + `CHHapticEngine` 震动），Android 用 `InputDevice`（`SOURCE_GAMEPAD`/`SOURCE_JOYSTICK`），Linux 用 `evdev` —— **避免把臃肿的 SDL 动态库打进安装包，同时获得与 Steam/Moonlight 同级的全手柄兼容性**。

### 3. 被控主机虚拟手柄驱动现状（2025–2026 关键拐点）【外部调研】

| 被控端 OS | 虚拟手柄技术路线 | 2025–2026 现状与核心约束 | 兼容游戏范围 | 工程建议 |
| :--- | :--- | :--- | :--- | :--- |
| **Windows（方案 A）** | **`WinUHid`**（基于微软 **VHF — Virtual HID Framework**） | Moonlight/Sunshine 社区 2025–2026 主推的现代替代方案，原生模拟 **DualSense (PS5)**（含陀螺仪、触控板、LED、自适应扳机），架构现代 | 支持原生 DualSense/HID 游戏及 Steam Input 托管游戏；部分仅认传统 **XInput** 的老游戏需转换 | **中长期主推方向**，与自研签名生态最契合 |
| **Windows（方案 B）** | **`ViGEmBus`**（KMDF 内核总线驱动） | **已正式 EOL / 停止维护**；最终签名版 `v1.22.0` / `v1.21.442.0` 仍广泛可用，但在 Win11 24H2+ 社区偶有兼容性/BSOD 报告 | **最佳**：原生模拟 Xbox 360（XInput 100% 兼容）+ DualShock 4，零配置通吃所有 Windows 老/新游戏 | **短期兼容检测**（主机已装即自动对接，不强行捆绑未维护内核驱动） |
| **Windows（方案 C）** | **`VIIPER`**（GPL-3.0 用户态 + `usbip-win`）或商业 **`VirtualPad`**（ViGEm 作者商业继任者） | `VIIPER` 免自签内核驱动但依赖 USB/IP 链路；`VirtualPad` 具备正式商业签名与维护但需采购商业授权 | Xbox 360 / DS4 / DualSense | 商业发行若需“开箱零弹窗 XInput”，可评估 `VirtualPad` 授权成本 |
| **macOS Host** | `IOHIDUserDevice` / `DriverKit` (`IOUserHIDDevice`) | **🔴 强阻塞红灯**：Apple 强制要求受限特权 **`com.apple.developer.hid.virtual.device`**，必须由付费开发者账号向 Apple 提交人工审核申请，无法免费/开箱自带（这也是 Parsec 放弃 macOS Host 手柄、Sunshine 长期受阻的根本原因） | 获批后原生进入 macOS `GameController` | **明确战略取舍**：首期将 macOS 定位为**手柄主控端（Client）**，不在 macOS 被控端承诺原生虚拟手柄，待确认商业化后再申请 Apple 特权 |
| **Linux Host** | 内核 **`/dev/uinput`**（Rust `evdev` crate） | **零驱动开发、零签名**：几十行 Rust 代码即可创建虚拟 Xbox 360 / DualSense 节点，并支持 `UI_BEGIN_FF_UPLOAD` / `EV_FF` 震动回读；仅需 1 条 `udev` 规则授权用户读写 `/dev/uinput` | 100% 兼容 Steam / Proton / 原生游戏 | 成本最低、体验最稳 |

> [!WARNING]
> **断连/崩溃安全底线（Watchdog Auto-Unplug）**：无论采用何种驱动，被控端必须为每个虚拟手柄槽位绑定会话生命周期看门狗——当 QUIC 连接中断、客户端失联超过 `1.5 s` 或 `fastdesk-sidecar` 退出时，**先下发全零中性状态帧，再销毁虚拟手柄对象**，彻底避免游戏内角色持续朝单一方向跑动或视角狂转。

### 4. 现在可完成 vs. 正式落地依赖

- **现在即可完成（事件映射与虚拟设备验证原型）**：
  1. 在 `crates/core-proto` 中定义手柄事件（Arrival / Disconnect / 22B State / Rumble）的编解码、乱序丢弃与单元测试。
  2. 编写 **SDL `gamecontrollerdb` 映射解析器 + 合成手柄测试源（Synthetic Gamepad Feeder）**，无需实体手柄即可完成按键/摇杆/扳机归一化、死区过滤、120/250Hz 节流合并与端到端延迟测试。
  3. 在 Windows 开发机上实现 `VirtualGamepadBackend` trait，针对本机已安装的 `ViGEmBus` 或 `WinUHid` 跑通“程序注入虚拟手柄 → 系统 `joy.cpl` / XInput 读取验证 → 触发模拟震动回传 → 强杀进程自动拔出”完整闭环。
- **正式落地的依赖**：
  1. **实体多品牌手柄实机矩阵**：覆盖 Xbox Series（USB/蓝牙）、PS5 DualSense（USB/蓝牙）、Nintendo Switch Pro、国产霍尔摇杆/手机拉伸蓝牙手柄的真实 GUID 映射、摇杆死区与震动调校。
  2. **平台驱动分发决策**：确定 Windows 正式版的虚拟驱动策略（`WinUHid` 自签 vs `ViGEmBus` 用户自装引导 vs `VirtualPad` 商业授权）及 macOS Host 端是否投入 Apple Entitlement 申请。

---

## 五、工作区 KDF v2（Argon2id 升级与跨端迁移）

### 1. FastDesk 代码基线核查【已核实代码】

逐行核查揭示了当前工作区密码学的 **5 个关键事实**：
1. **双份独立实现（零代码共享）**：
   - 桌面端/Host：[crates/p2p/src/crypto.rs](../../crates/p2p/src/crypto.rs#L15-L54)
   - 移动端：[apps/mobile/rust-core/src/crypto.rs](../../apps/mobile/rust-core/src/crypto.rs#L14-L70)
   - 两者虽参数一致（`PBKDF2-HMAC-SHA256`, `100,000` 次, 静态盐 `b"fastdesk-zk-workspace-v1"`, BLAKE3 上下文 `"fastdesk/v1/{namespace,meta,tunnel-auth}"`），但结构已经开始漂移：桌面端 `WorkspaceKeys` **缺少 `ZeroizeOnDrop`**，且 `QrPairingPayload.v` 类型在桌面端为 `u8`、在移动端为 `u32`！
2. **移动端硬编码拒绝 `v != 1`（重大迁移雷区）**：
   - [apps/mobile/rust-core/src/crypto.rs](../../apps/mobile/rust-core/src/crypto.rs#L294-L296) 存在硬拦截：`if payload.v != 1 { return Err(format!("unsupported QR schema version: {}", payload.v)); }`（`parse_relay_uri` 第 339 行同理）。若桌面端直接生成 `v: 2` 二维码，所有旧版手机 App 扫码会立即报错失败。
3. **重复派生热点**：
   - [crates/p2p/src/lib.rs](../../crates/p2p/src/lib.rs#L300,L430,L461,L488) 多处按需重新调用 `derive_workspace_keys(&cfg.passphrase)`。切到耗时 `100–300 ms`、占用 `32–64 MiB` 的 Argon2id 后，若不缓存派生结果，每次配置刷新/改名都会卡顿并引发瞬时内存尖峰。
4. **安全升级的真实动因**：
   - 虽然随机生成的 125-bit Base32 口令（`XXXXX-XXXXX-XXXXX-XXXXX-XXXXX`）本身抗穷举，但 `assess_passphrase_strength`（[crypto.rs](../../crates/p2p/src/crypto.rs#L188-L197)）允许用户手输较短口令（`64–96 bit` 甚至更低）。由于 `namespace_id` 是静态盐派生并明文用于 Rendezvous HTTP 路径与 LAN mDNS 广播，攻击者截获任意一条 `namespace_id` 即可在单张 RTX 4090/5090 上以 **$10^7+$ 次/秒** 的速度对 PBKDF2-100k 做离线字典爆破。升级至内存硬化的 Argon2id 可将 GPU 并发爆破速度压低 **3–4 个数量级**。
5. **中继服务端零改造成本**：
   - 已核实 [crates/relay-server/src/lib.rs](../../crates/relay-server/src/lib.rs#L93) 仅将 `namespace_id` 视为不透明 hex 字符串索引 `DashMap`，**中继服务器无需任何代码变更或停机升级**。

### 2. Argon2id 参数选型与跨端性能评估【外部调研 + 工程设计】

**铁律**：同一工作区的 Windows、macOS、Linux、iOS、Android **必须从同一口令派生出完全一致的 `namespace_id / meta_key / auth_key`**，因此 KDF v2 参数 `(m, t, p)` **必须是协议冻结常量**，不能按终端硬件动态浮动。

| 候选参数档位 | `m` (内存) | `t` (迭代) | `p` (并行度) | 桌面端耗时估算 (Release) | 旗舰手机估算 (iPhone 15+/骁龙8Gen3) | 入门安卓估算 (4GB RAM 机) | 适用性评估 |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| **OWASP 最低基线** | `19 MiB` (`19456 KiB`) | `2` | `1` | `~15–30 ms` | `~40–80 ms` | `~150–280 ms` | 内存压力极低，但桌面安全裕量略保守 |
| **FastDesk 推荐平衡档** | **`32 MiB` (`32768 KiB`)** | **`3`** | **`1`** | **`~35–75 ms`** | **`~90–160 ms`** | **`~280–450 ms`** | **综合最优**：严格 `<500 ms` 无感阈值，峰值仅 32 MiB（低端安卓/iOS Extension/双栈并发均安全），且 `p=1` 避免 ARM big.LITTLE 调度抖动 |
| **高安全备选档** | `64 MiB` (`65536 KiB`) | `2` | `1` | `~45–90 ms` | `~110–200 ms` | `~350–600 ms` | 抗 ASIC/GPU 内存带宽门槛翻倍；若经目标低端机实测 `<500 ms` 且无 OOM 也可采用 |
| **RFC 9106 Option 2** | `64 MiB` (`65536 KiB`) | `3` | `4` | `~35–60 ms` | `~80–150 ms` | 易受 E-Core 拖慢且高并发耗电 | CI 小内存容器与低端安卓并发测试易触发内存抖动（见 [ci.yml](../../.github/workflows/ci.yml#L48-L50) 已有教训） |

**KDF v2 精确派生规范（RFC 9106 Argon2id v0x13 + BLAKE3 域分离）**：
1. 标准化输入：`trimmed = passphrase.trim().as_bytes()`（与 v1 保持一致，避免复制粘贴首尾空格导致跨端不匹配）。
2. 算法：`Algorithm::Argon2id`, `Version::V0x13`，输出长度 `64` 字节 `master_v2`，固定协议盐 `ZK_KDF_V2_SALT = b"fastdesk-zk-workspace-v2"`（注：保持纯口令免中心盐库手输 UX；未来若引入团队随机工作区盐则通过 `kdf_version = 3` + URI 携带）。
3. 域分离上下文严格升级为 v2（杜绝任何跨版本密钥碰撞或降级重放）：
   - `namespace_id = hex(blake3::derive_key("fastdesk/v2/namespace", &master_v2))`
   - `meta_key = blake3::derive_key("fastdesk/v2/meta", &master_v2)`
   - `auth_key = blake3::derive_key("fastdesk/v2/tunnel-auth", &master_v2)`
4. **Rust 工程必配项**：
   - 使用纯 Rust `argon2 = "0.5"`（无 C 编译依赖，iOS/Android/Win/Mac/Linux 全端行为 100% 确定一致）。
   - 在根 [Cargo.toml](../../Cargo.toml) 和 [apps/mobile/rust-core/Cargo.toml](../../apps/mobile/rust-core/Cargo.toml) 均加入 `[profile.dev.package.argon2] opt-level = 2` 与 `[profile.test.package.argon2] opt-level = 2`（否则 Debug/测试慢 10–15 倍！）。
   - 所有调用点强制走 `tokio::task::spawn_blocking`（绝不阻塞主线程/UI 线程）+ `WorkspaceKeys` 内存缓存（按 `(kdf_version, passphrase_sha256)` 缓存，仅变更时重算）+ `ZeroizeOnDrop`。

### 3. 旧工作区迁移与版本兼容方案（正式落地核心依赖）【架构方案】

因为 `namespace_id` 随 KDF 版本彻底改变，**强切会导致老设备与新设备“互相看不见、连不上”**。必须采用三步平滑演进：

1. **配置字段冻结存量（零破坏）**：
   - 在 `WorkspaceConfig`（[proto/src/lib.rs](../../crates/proto/src/lib.rs#L262)）新增：
     ```rust
     #[serde(default = "default_kdf_version_v1")]
     pub kdf_version: u8, // 缺省为 1，保护所有存量 config.json
     #[serde(default)]
     pub kdf_v1_compat_bridge: bool, // 仅在用户主动升级过渡期开启双栈监听
     ```
   - 存量用户升级软件后，既有工作区保持 `kdf_version = 1`，**100% 零断连**；用户在「新建/重置工作区」时默认采用 `kdf_version = 2`。
2. **两阶段发布化解移动端 `v != 1` 拦截**：
   - **Phase A（兼容铺路版）**：Desktop 与 Mobile 同时发布支持 `kdf_version ∈ {1, 2}` 与解析 `QrPairingPayload { v: 1 | 2, kdf_v: 1 | 2 }` 的客户端，但暂保持新建工作区默认 v1（或提供“实验室开关启用 v2”）。
   - **Phase B（默认切换版）**：待移动端主流装机覆盖 Phase A 后，新建工作区默认启用 `kdf_version = 2`，扫码 URI 携带 `v: 2, kdf_v: 2`（若遇极旧未升级 App 扫码报错，文案明确引导升级）。
3. **存量多设备“双栈无痛升级”流程**：
   - 当老工作区用户点击「升级到安全增强版（KDF v2）」时：
     - 发起端开启 `kdf_v1_compat_bridge = true`，后台并发派生并缓存 `keys_v1` + `keys_v2`，同时在 v1/v2 两个 Rendezvous 房间与 mDNS 广播，Stream #0 鉴权同时验证 v2 与 v1 HMAC。
     - 设备卡片对仍走 v1 连接的旧端显示徽章“待升级至 v2”；当全部常用设备都已通过 v2 握手后，用户一键关闭 `kdf_v1_compat_bridge`，彻底下线 v1 命名空间。

### 4. 现在可完成 vs. 正式落地依赖

- **现在即可完成（跨端一致性测试与 Argon2id 性能评估）**：
  1. 在 `crates/p2p/src/crypto.rs` 与 `apps/mobile/rust-core/src/crypto.rs` 引入 `derive_workspace_keys_v2()`（纯 Rust `argon2 = "0.5"`）并补全桌面端 `ZeroizeOnDrop`。
  2. 生成一份跨仓共享的 **Golden Test Vectors（JSON 断言集）**（覆盖空/ASCII/中文/emoji/首尾空格/125-bit Base32 口令），验证 Windows x64、macOS ARM64、Linux x64、iOS ARM64、Android ARM64 派生出的 `namespace_id / meta_key / auth_key` **逐字节 100% 一致**。
  3. 跑通多参数 Benchmark（`19MiB/t2/p1`、`32MiB/t3/p1`、`64MiB/t2/p1`、`64MiB/t3/p2`），实测本机与真机（iPhone + 中低端 Android）的 P50/P95 耗时、RSS 内存峰值与并发双派生稳定性，用实测数据最终锁死 v2 常量参数。
  4. 重构 `crates/p2p/src/lib.rs` 消除重复派生，建立 `WorkspaceKeys` 缓存。
- **正式落地的依赖**：
  1. 确定两阶段发布窗口（Phase A 兼容版 → Phase B 默认启用 v2）以绕开存量旧版移动端 `v != 1` 拦截。
  2. 确认存量用户的升级交互策略（仅对新工作区生效 vs 提供一键双栈平滑升级向导）。

---

## 六、Linux 主控端（Linux Controller / Client）

### 1. 16-Crate 依赖梳理与跨平台编译审计【已核实代码】

对根 [Cargo.toml](../../Cargo.toml#L3-L20) 全部 16 个成员逐一核查结果如下：

| 分层 | Crate 清单 | Linux 编译现状【已核实代码】 | 具体缺口与改造点 |
| :--- | :--- | :--- | :--- |
| **Tier 1 · 零改/近零改直编** | `proto`, `core-proto`, `p2p`, `relay-server`, `transport`, `moonlight-client`, `input-map`, `host-proto` | 均可直接在 Linux 编译通过（`transport/net_bypass.rs` 已内置 `SO_BINDTODEVICE`） | `input-map`（[lib.rs](../../crates/input-map/src/lib.rs#L89-L145)）缺少 `(Linux, MacOS)` 办公键位映射（`Ctrl ↔ Cmd`）与 Linux `Alt+Tab` 本地保护；`host-proto` 需 `libssl-dev` |
| **Tier 2 · 补系统依赖或特性开关** | `moonlight-sys`, `clipboard`, `sidecar` | `moonlight-sys/build.rs:127-130` 已有 Linux 分支；`sidecar/src/main.rs` 已有 `not(any(macos, windows))` 占位 | `moonlight-sys` 需 `cmake`, `libssl-dev`, `libopus-dev`；`clipboard`（[Cargo.toml](../../crates/clipboard/Cargo.toml)）的 `arboard` **未启用 `wayland-data-control` 特性**，且 `clipboard_change_seq()` 在 Linux 返回 `None`（需补 XFixes / Wayland `zwlr_data_control_manager_v1` 变化计数，否则退化为低效全量轮询） |
| **Tier 3 · Win/Mac 专属（排除）** | `host-mac`, `host-win`, `render-mac`, `render-win` | 仅限对应 OS（Linux 主控端不需要编译） | CI 与本地构建使用 `--exclude fastdesk-render-mac --exclude fastdesk-render-win --exclude fastdesk-host-mac --exclude fastdesk-host-win` |
| **Tier 4 · 核心新建与入口重构** | **`crates/render-linux`（新建）** + **`apps/desktop/src-tauri`** | `apps/desktop/src-tauri/src/main.rs` 大量核心逻辑被 `#[cfg(any(target_os = "macos", target_os = "windows"))]` 锁死（行 6, 50–90, 155–563 等） | 需抽离统一渲染句柄 Trait 并实现 `LinuxStreamHandle`（对齐 `WinStreamHandle` 约 25 个公有方法，见 [render-win/src/lib.rs](../../crates/render-win/src/lib.rs#L22-L620)）；`tauri.conf.json` 需条件移除/隔离 `macOSPrivateApi` 并补齐 `deb / appimage / rpm` 打包目标 |

**Linux 宿主系统基础构建依赖清单（Debian/Ubuntu 24.04 基准）**：
- Tauri v2 + WebKitGTK：`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`（对应 `tauri` 的 `tray-icon` 特性）, `librsvg2-dev`, `libxdo-dev`
- 媒体与网络底层：`cmake`, `pkg-config`, `libssl-dev`, `libopus-dev`, `libasound2-dev` / `libpipewire-0.3-dev`
- 视频硬解与窗口（`render-linux`）：`libavcodec-dev`, `libavutil-dev`, `libva-dev`, `libdrm-dev`, `libvulkan-dev`, `libx11-dev`, `libxi-dev`, `libxfixes-dev`, `libwayland-dev`, `libxkbcommon-dev`

### 2. Linux 核心架构难点与选型决策【外部调研 + 架构方案】

#### 难点 A：独立透明 `orb` 顶栏子窗在 Wayland 下不可行（最大架构陷阱！）
- FastDesk 在 macOS（`addChildWindow`）和 Windows（owned `WS_POPUP`）把 Tauri `orb` 透明 WebView 贴在原生串流窗顶边 38px（ADR-01）。
- **已核实外部约束（2025–2026）**：
  1. **Wayland 严禁客户端自设全局窗口坐标**（`xdg_toplevel` 无绝对定位接口），独立 Tauri 窗口无法跟随原生串流窗移动/吸附；`wlr-layer-shell` 虽能贴边但**不被 Ubuntu 默认的 GNOME Mutter 桌面支持**。
  2. **WebKitGTK 2.54+ 透明渲染陷阱**：NVIDIA + Wayland 下 Tauri 常需设 `WEBKIT_DISABLE_DMABUF_RENDERER=1` 避免白屏/Wayland Error 71 崩溃，但在 WebKitGTK 2.54+ 上该变量会导致 `"transparent": true` 窗口仅局部重绘甚至隐形！
- **推荐架构解法（单窗零拷贝 + 窗内原生 HUD）**：
  - Linux 控制台主界面（设备列表/设置）仍复用现有 Tauri v2 + React（不透明普通窗，彻底绕开 WebKitGTK 透明 Bug，仅在检测到 NVIDIA+Wayland 且非透明窗时按需开启 fallback）。
  - **Linux 串流播放窗（`crates/render-linux`）采用独立原生渲染窗（`winit` + Vulkan/OpenGL/wgpu）**，将 38px 顶部工具栏与控制中心**直接用轻量 GPU UI（如 `egui`）渲染在同一个原生 Swapchain 上层**（或全屏单窗内合成），彻底消灭 X11/Wayland 多窗定位割裂、跨合成器兼容与 WebKitGTK 透明渲染雷区，且与 FastDesk“视频帧永不进 WebView”铁律（ADR-01）高度一致！

#### 难点 B：视频硬解 + DMA-BUF 零拷贝 + 4:4:4 10-bit FourCC 分歧
```mermaid
flowchart LR
    Stream["FastDesk Core Annex-B<br/>(HEVC 10-bit 4:4:4 / 4:2:0 / H.264)"]
    Dec["libavcodec 硬件解码调度"]
    VA["Intel / AMD<br/>VA-API (VASurface)"]
    NV["NVIDIA<br/>NVDEC / CUDA (优先原生, 避开 nvidia-vaapi 翻译层)"]
    SW["CPU 软件回退<br/>(防止老旧驱动黑屏)"]
    DMA["DMA-BUF 零拷贝导出<br/>(Intel: Y410 · AMD/NV: P410 / XV30 · 4:2:0: NV12 / P010)"]
    GPU["Vulkan / OpenGL Shader<br/>(BT.709 Full/Limited Range 色域转换 + 窗内 HUD 合成)"]
    Disp["Wayland (wp_linux_dmabuf_v1) / X11 Swapchain"]

    Stream --> Dec
    Dec --> VA --> DMA
    Dec --> NV --> DMA
    Dec --> SW --> GPU
    DMA --> GPU --> Disp
```

- **核心选型对比**：
  - **首选：FFmpeg `libavcodec` + 厂商原生硬解（VA-API / NVDEC）+ DMA-BUF → OpenGL/Vulkan**：生态最稳、对低延迟单帧送解掌控力最强、自带软件回退兜底。
  - **备选 Phase 2：Vulkan Video（`VK_KHR_video_decode_h265/h264`）**：零拷贝链路最短，但 2025–2026 对 HEVC 10-bit 4:4:4 与老旧发行版 Mesa 驱动覆盖尚不齐备，建议留作后续后端。
  - **不推荐 GStreamer 作为核心**：动态插件依赖极重（AppImage/Flatpak 体积大、发行版插件版本碎片化严重）。
- **必须提前规避的 4:4:4 像素格式坑（已核实生态现状）**：
  - Intel `intel-media-driver` 对 HEVC 10-bit 4:4:4 导出 packed **`Y410`** DMA-BUF；而 AMD Mesa (`radeonsi`) 与 NVIDIA 常导出双平面 **`P410` 或 `XV30`**（且部分 AMD VCN 型号硬件不支持 4:4:4 解码）。
  - 因此 `probe_local_decoder_caps()` 必须真实查询 `vaQueryConfigAttributes` / `cuvidGetDecoderCaps`：查不到 4:4:4 硬解支持即如实上报 `hevc_444: false`，让 `StreamSpec::clamp_to_decoder_caps()`（[control.rs](../../crates/core-proto/src/control.rs#L120-L158)）自动协商 4:2:0 10-bit 或 H.264，**绝不黑屏**；同时渲染着色器同时支持 `NV12 / P010 / Y410 / P410`。

#### 难点 C：X11 vs. Wayland 输入、锁鼠、缩放与音频矩阵

| 能力 | X11 实现路径 | Wayland 实现路径 | 备注 |
| :--- | :--- | :--- | :--- |
| **相对鼠标锁定（3D 游戏）** | `XInput2` (`XI_RawMotion`) + `XGrabPointer` | `zwp_pointer_constraints_v1` (`locked_pointer`) + `zwp_relative_pointer_v1` | `winit 0.30+` 已内置统一封装 |
| **快捷键透传（`Alt+Tab`/`Super`）** | `XGrabKeyboard` | `zwp_keyboard_shortcuts_inhibit_v1` | GNOME/KDE 首次会弹用户授权确认 |
| **高分屏小数缩放（125%/150%）** | XRandR + DPI 估算 | `wp_fractional_scale_v1` + `wp_viewporter` | 必须以物理像素提交视频帧，避免 compositor 二次模糊缩放毁掉 4:4:4 文字锐度！ |
| **键码与跨 OS 映射** | `xkbcommon` keycode → Win VK / evdev scancode | `xkbcommon` keycode → Win VK / evdev scancode | 补齐 `crates/input-map` `(Linux, MacOS)` 与 `(Linux, Windows)` 规则 |
| **音频播放** | PipeWire-Pulse / PulseAudio / ALSA（`cpal` 或 `libpulse-simple`） | PipeWire（首选） / PulseAudio | 复用现有 `libopus` 48kHz stereo 解码 |

### 3. 现在可完成 vs. 正式落地依赖

- **现在即可完成（依赖梳理与跨平台编译评估）**：
  1. **上线 Linux CI 编译防退化护栏**：在 [.github/workflows/ci.yml](../../.github/workflows/ci.yml) 新增 `rust-linux-check` job（`ubuntu-latest`），安装上述基础 apt 包，对全部 11 个非 Win/Mac 专属 crate（含 `sidecar`、`moonlight-sys`、`p2p`、`core-proto`、`clipboard`）持续运行 `cargo check` 与 `cargo test`。
  2. **抽象桌面渲染统一契约**：将 [apps/desktop/src-tauri/src/main.rs](../../apps/desktop/src-tauri/src/main.rs) 中重复的 `#[cfg(target_os = "macos")]` / `#[cfg(target_os = "windows")]` 渲染调用提炼为统一的 `NativeStreamHandle` / `NativeAuxStreamHandle` 接口契约，先为 Linux 提供可编译的 Stub 后端，验证 `apps/desktop`（Tauri v2）在 `ubuntu-latest` / Docker 下完整编译打包通过。
  3. **低成本顺手补齐**：补全 `crates/input-map` 的 Linux 跨系统快捷键矩阵与单元测试；为 `crates/clipboard` 开启 Linux 下的 `wayland-data-control` 特性评估。
- **正式落地的依赖**：
  1. **Linux 实体图形环境验证矩阵**：必须具备真机/直通 GPU 环境覆盖 **Ubuntu 24.04 (GNOME Wayland) + KDE Plasma 6 (Wayland) + X11** 与 **Intel / AMD / NVIDIA** 三大 GPU 驱动，实测 DMA-BUF 零拷贝、HEVC 4:4:4/4:2:0 降级、125%/150% 小数缩放文字锐度与 WebKitGTK 主控制台稳定性。
  2. **输入与系统集成实测**：真机验证 Wayland 锁鼠、`Alt+Tab`/`Super` 快捷键抑制、IBus/Fcitx5 中文输入法协同、以及 `.deb` / `AppImage` / `Flatpak` 的 `fastdesk://` 深度链接注册与托盘图标兼容性。

---

## 七、分阶段执行建议与前置决策清单

### 1. 立即可并行推进的“零阻塞原型包”（无需等外部审批或硬件）

```mermaid
flowchart LR
    W1["Sprint A · 安全与数据先行<br/>1. KDF v2 Golden Vector + 全端耗时/RSS 压测<br/>2. 多路径双链路仿真台 (产出 S0-S4 量化报告)"]
    W2["Sprint B · Windows 原型与 Linux 铺路<br/>3. Windows 光标采集(HotSpot/StdID/Hash) + 回环原型<br/>4. Linux 11-Crate CI + NativeStreamHandle 抽象 + input-map"]
    W3["Sprint C · 外设回环验证<br/>5. 麦克风 Opus VoIP + DTX + Jitter/PLC 本地回环<br/>6. 手柄协议编解码 + 合成源 + Win 虚拟手柄注入闭环"]

    W1 --> W2 --> W3
```

### 2. 推进正式落地前需集中拍板的 4 个关键决策

1. **【与 Xuange 确认 · 多路径架构】**：先用 Sprint A 跑出 S0–S4 延迟/流量实测数据，再共同确认——多路径冗余落地在 **`core-proto` 应用层双连接（路线 A）** 还是下沉至 **`noq` / Unified Muxer**，以及公共中继是否放行 S2/S4 副路流量。
2. **【KDF v2 发布节奏与参数】**：确认参数锁定为 **`32 MiB, t=3, p=1`** 还是 **`64 MiB, t=2, p=1`**（以中低端 Android 实测 `<500 ms` 为红线），并排定“Phase A 兼容版 → Phase B 默认启用 v2”的桌面/移动协同发版节奏。
3. **【Windows 驱动签名与 macOS 边界】**：
   - 麦克风回传（SYSVAD WaveRT）与手柄透传（`WinUHid` vs `ViGEmBus` 引导 vs `VirtualPad` 授权）均涉及 Windows 驱动签名与分发策略，需确认是否采购 EV 证书 + 注册 Microsoft Partner Center Attestation Signing。
   - 明确 **macOS 被控端暂不支持原生虚拟手柄**（避开 Apple `com.apple.developer.hid.virtual.device` 审核阻塞，专注 macOS 主控端手柄体验）。
4. **【Linux 主控端 UI 形态】**：确认 Linux 串流窗放弃“独立透明 Tauri `orb` 子窗”方案，改用**串流窗内原生 GPU 顶栏 HUD**，一次性彻底解决 Wayland 坐标禁令与 WebKitGTK 透明渲染缺陷。
