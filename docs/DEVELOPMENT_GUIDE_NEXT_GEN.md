# FastDesk 下一代核心能力与移动端交互融合开发总指导

> **适用对象**：FastDesk 核心研发团队成员与自主编码 Agent（Codex / Claude Code / Antigravity 等）。  
> **文档定位**：本指导将**底层六大核心技术能力**与**经真机实测收敛的移动端方案 C 交互规范**整合为同一份可执行研发蓝图，明确公共架构红线、跨模块协同关系、PR 级任务拆解、验收标准与待拍板决策清单。

---

## 一、权威参考资产索引（动工前必读）

| 资产类型 | 仓库相对路径 | 核心作用 |
| :--- | :--- | :--- |
| **系统既有架构** | [`docs/ARCHITECTURE.md`](./ARCHITECTURE.md) · [`docs/ARCHITECTURE_ROADMAP.md`](./ARCHITECTURE_ROADMAP.md) | 核实双平面零拷贝（ADR-01）、`FastDesk Core`、`Sidecar :27995` 与既定 ADR 边界 |
| **六大核心技术调研** | [`docs/research/SIX_CORE_CAPABILITIES_TECH_RESEARCH.md`](./research/SIX_CORE_CAPABILITIES_TECH_RESEARCH.md) | 光标同步、多路径冗余、麦克风回传、手柄透传、KDF v2（Argon2id）、Linux 主控端的源码级审计与协议方案 |
| **移动端 UI/UX 深度调研** | [`docs/research/MOBILE_UX_RESEARCH.md`](./research/MOBILE_UX_RESEARCH.md) | 跨端竞品调研、HCI 机制、创始人 Xuange 与建筑师访谈结论、方案 C 定稿交互规范 |
| **移动端可执行活原型** | [`apps/mobile/ux-prototypes/`](../apps/mobile/ux-prototypes/README.md) | 方案 C（v9）可交互真机原型（Node 零依赖启动 + `adb reverse` 手机体验），作为 Track 2 的交互验收基准 |
| **移动端回归底线** | [`apps/mobile/README.md`](../apps/mobile/README.md) | 既有触控状态机、中文 IME、重连与音频回归检查矩阵 |

---

## 二、全局架构红线与 Agent 编码护栏（严禁违背）

所有开发者与编码 Agent 在提交任意 PR 前，必须严格满足以下 6 条硬约束：

1. **ADR-01 显存零拷贝铁律**：实时视频帧绝对禁止进入 Tauri WebView 或 JS 层；Linux 主控端放弃“独立透明 `orb` 子窗”方案，改用串流原生窗内 GPU 绘制顶栏 HUD，彻底规避 Wayland 坐标禁令与 WebKitGTK 透明 Bug。
2. **双 Rust Workspace 同步红线**：`apps/mobile/rust-core` 是独立 Cargo Workspace（手工维护了 `crypto.rs` 与 `core_client.rs` 的独立副本）。凡涉及 **KDF / 二维码协议 / `core-proto` 握手与消息格式** 的变更，**必须同步修改根 workspace 与 `apps/mobile/rust-core` 并通过跨端 Golden Test Vectors 校验**，严禁只改桌面端导致移动端断流或扫码报错。
3. **`core-proto` 严格向后兼容**：`crates/core-proto/src/control.rs` 的 `ControlMessage` 使用 `#[serde(tag = "type")]`；**严禁在未通过 `ClientHello` / `HostCapabilities`（`#[serde(default)]`）协商确认前向对端发送任何新消息变体或新 Datagram Kind**。
4. **KDF v2 两阶段发布红线**：旧版移动端 `apps/mobile/rust-core/src/crypto.rs` 硬编码拒绝 `QrPairingPayload.v != 1`。必须严格执行 **Phase A（双栈解析兼容版）→ Phase B（新工作区默认 v2）**，严禁直接一步强切导致老设备失联。
5. **输入状态机确定性契约**：任何弹窗打开、模式切换、单窗切换、键盘收放、App 退后台或系统取消手势（`TouchPhase::Cancelled`），必须强制释放所有活跃鼠标按键与修饰键，严禁遗留拖拽或修饰键粘连。
6. **移动端方案 C 交互禁令（已通过用户访谈与真机验证锁定）**：
   - ❌ 禁止使用物理音量键作交互离合器（与系统音量冲突）；
   - ❌ 禁止单点远端输入框时自动弹起软键盘或抢夺镜头焦点（破坏纯选字/复制体验）；
   - ❌ 禁止在面对普通用户的 UI 文案中暴露 `Sidecar / SudoVDA / QUIC / 语义磁吸` 等工程黑话；
   - ✅ AI 控机全流程必须支持**单指碰屏即时刹停接管**，高风险动作（发送外部消息、删除/覆盖文件、执行破坏性命令）必须弹出人工确认卡。

---

## 三、底层六大能力 × 移动端方案 C 的架构协同关系

底层技术升级（Track 1）与移动端体验跃迁（Track 2）并非两条平行线，而是共用同一套底座：

```mermaid
flowchart TD
    subgraph T0["Track 0 · 公共契约前置层 (P0)"]
        P0["core-proto 能力协商框架 + 兼容护栏"]
        P1["Desktop NativeStreamHandle 统一 Trait"]
        P2["Sidecar :27995 语义扩展 (UI树/窗口/选区/MCP)"]
    end

    subgraph T1["Track 1 · 六大核心能力"]
        C1["T1-1 KDF v2 Argon2id (P0)"]
        C2["T1-2 多路径冗余 S0-S4 (P0)"]
        C3["T1-3 光标形态同步 (P1)"]
        C4["T1-4 Linux 主控端 CI 与 render-linux (P1)"]
        C5["T1-5 麦克风回传 Opus VoIP (P2)"]
        C6["T1-6 手柄透传与虚拟设备 (P3)"]
    end

    subgraph T2["Track 2 · 移动端方案 C 融合落地"]
        M1["T2-1 顶栏重构 + 动态无黑边手机超级屏"]
        M2["T2-2 黄金比例可调高微操垫 + 双指选窗/切窗/滚轮"]
        M3["T2-3 键盘态清屏温和聚焦 + 换行与哨兵远程删字"]
        M4["T2-4 双击选字水滴手柄 + 剪切/复制/全选/问AI"]
        M5["T2-5 独立 AI 控机窗口 + 指哪说哪 + Focus 镜头"]
    end

    P0 --> C2
    P0 --> C3
    P0 --> C5
    P0 --> C6
    P1 --> C3
    P1 --> C4
    C3 -. "消除悬停盲区 + 识别文本 I-Beam" .-> M2
    C3 -. "辅助双击选字触发判定" .-> M4
    C2 -. "S2/S4 关键流冗余保障弱网微操与镜头" .-> M2
    C5 -. "复用语音采集/AEC/DTX/Opus 链路" .-> M5
    P2 --> M1
    P2 --> M2
    P2 --> M4
    P2 --> M5
```

---

## 四、可执行 PR 级任务清单与验收标准（可直接派发给 Agent / 成员）

建议按 **Track 0 → Sprint A（P0）→ Sprint B（P1 + 移动端基础闭环）→ Sprint C（P2/P3 + AI 闭环）** 并行推进。每个 Ticket 均为独立可审、可测的 PR 粒度。

### Track 0：公共前置护栏（P0 · 动工第一周锁定）

#### `T0-1`：`core-proto` 能力协商与向前兼容框架
- **目标文件**：`crates/core-proto/src/control.rs`、`crates/core-proto/src/wire.rs`、`apps/mobile/rust-core/src/core_client.rs`
- **关键改动**：
  - 在 `ClientHello` 与 `HostCapabilities` 中预留 `#[serde(default)]` 能力位（`supports_cursor_sync`、`supports_multipath_attach`、`supports_mic_passthrough`、`supports_gamepad`、`supports_agent_focus`）。
  - 为 Datagram 分发与 ControlMessage 解析补齐“未知 Kind/变体安全忽略 + 统计计数”测试，禁止因未知扩展帧触发断流。
- **验收命令**：`cargo test -p fastdesk-core-proto` 及 `cargo test --manifest-path apps/mobile/rust-core/Cargo.toml --lib`。

#### `T0-2`：桌面端渲染句柄统一抽象（`NativeStreamHandle`）
- **目标文件**：`apps/desktop/src-tauri/src/main.rs`、`crates/render-win/src/lib.rs`、`crates/render-mac/src/lib.rs`
- **关键改动**：将 `main.rs` 中重复的 `#[cfg(target_os = "macos")]` / `#[cfg(target_os = "windows")]` 串流控制调用提炼为统一的 `NativeStreamHandle` / `NativeAuxStreamHandle` trait，为 `T1-3`（跨端光标渲染）与 `T1-4`（Linux 主控端）铺平单点接入面。
- **验收标准**：macOS 与 Windows 桌面端编译与现有单测零退化，`main.rs` 中平台条件编译分支大幅收敛。

---

### Track 1：六大核心能力研发排期（详见 `SIX_CORE_CAPABILITIES_TECH_RESEARCH.md`）

| Ticket | 优先级 | 现状即可独立交付的原型 / PR 范围（零外部阻塞） | 核心文件位置 | 正式落地的硬依赖 |
| :--- | :---: | :--- | :--- | :--- |
| **`T1-1` 工作区 KDF v2（Argon2id）** | **P0** | ① 引入纯 Rust `argon2 = "0.5"`（配 `[profile.dev/test.package.argon2] opt-level = 2`）；② 同步在桌面端与 `apps/mobile/rust-core` 实现 `derive_workspace_keys_v2()`（推荐 `32 MiB, t=3, p=1`）+ `ZeroizeOnDrop` + 派生结果内存缓存；③ 解除移动端 `v != 1` 硬拦截支持 `v: 1 \| 2`；④ 产出跨端 Golden Test Vectors JSON 与多档耗时/RSS 基准表。 | `crates/p2p/src/crypto.rs`, `crates/p2p/src/lib.rs`, `crates/proto/src/lib.rs`, `apps/mobile/rust-core/src/crypto.rs` | 确认两阶段发版窗口（Phase A 兼容版 → Phase B 默认 v2）及存量双栈引导 UI |
| **`T1-2` 多路径冗余仿真与策略评估** | **P0** | 构建基于双 `iroh` loopback + 可编程损伤注入器的离线基准台（模拟 0.5%/2%/5% Gilbert-Elliott 突发丢包、0/10/25/50ms 双路延迟差、200ms 单路黑洞），跑齐 **S0（单路）/ S1（全量双发）/ S2（关键流冗余，推荐默认 `+3–7%`）/ S3（FEC 异路劈分）/ S4（丢包触发动态保护）** 量化报告（含 P99 延迟、IDR 次数、有效帧覆盖率与额外流量倍率）。 | `crates/core-proto/src/session.rs`, `crates/core-proto/src/wire.rs`, `crates/p2p/src/phys_transport.rs` | **需与 Xuange 拍板**：应用层双连接（路线 A）vs `noq` 调度（路线 B）vs Unified Muxer（路线 C）及中继配额策略 |
| **`T1-3` 光标形态同步** | **P1** | ① 改造 Windows `win_capture_encode.cpp`：补齐 `HotSpot`、`GetCursorInfo` 14 种标准光标 ID、`u64 shape_hash`、GDI/UAC 回退提取、修复 `MONOCHROME` XOR 深色隐形问题（白描边黑芯）、增加 `embed_cursor_in_video` 开关；② 在 `core-proto` 实现二进制光标流与客户端 `LRU(64)` 缓存，跑通本地回环延迟（`<2ms`）与带宽（`<2 KB/s`）验证。 | `crates/host-win/csrc/win_capture_encode.cpp`, `crates/core-proto/src/`, `crates/render-win/`, `crates/render-mac/`, `apps/mobile/` | 全端（Win/Mac/Mobile/Linux）本地光标渲染接入与 `host-mac` `showsCursor = NO` 联调；四组合新旧兼容回归无双光标 |
| **`T1-4` Linux 主控端基建与 `render-linux`** | **P1** | ① 在 `.github/workflows/ci.yml` 新增 `rust-linux-check`（`ubuntu-latest`）守住 11 个共享 crate 编译与单测；② 补齐 `crates/input-map` 的 `(Linux, MacOS)` / `(Linux, Windows)` 快捷键矩阵；③ 评估 `crates/clipboard` 开启 `wayland-data-control`；④ 基于 `T0-2` 搭建 `crates/render-linux`（`winit` + `libavcodec` VA-API/NVDEC + DMA-BUF + 窗内原生 GPU HUD）。 | `.github/workflows/ci.yml`, `crates/input-map/src/lib.rs`, `crates/clipboard/`, `crates/render-linux/`（新建） | Intel / AMD / NVIDIA 三卡在 GNOME/KDE Wayland 与 X11 上的真机 4:4:4（`Y410`/`P410`）零拷贝、小数缩放与中文 IME 实测 |
| **`T1-5` 麦克风回传** | **P2** | 实现客户端 48kHz Mono 采集 → Opus VoIP（20ms, 24–32kbps, `DTX=1`, `In-band FEC=1`）→ `DGRAM_KIND_MIC_OPUS (0x05)` → Host `MicJitterBuffer`（含 PLC 与时钟漂移微调）本地回环测试（验证 `<40ms` 延迟、静音 `<1kbps`、5% 丢包可懂度与 30min 零漂移）。 | `crates/core-proto/`, `crates/host-win/`, `crates/host-mac/`, `apps/mobile/rust-core/` | Windows SYSVAD WaveRT 虚拟麦（EV 证书 + 微软 Attestation Signing）或第三方虚拟声卡检测；macOS `AudioServerPlugIn` 公证；AEC 真机回声消除联调 |
| **`T1-6` 手柄透传** | **P3** | ① `core-proto` 定义紧凑 22B `GamepadState` Datagram + `Arrival/Disconnect` + 10B `Rumble`；② 内嵌 `gamecontrollerdb.txt` 映射解析器 + 合成源验证 120–250Hz 合并与死区；③ Windows `VirtualGamepadBackend` 本地跑通注入、震动与 `1.5s` 断连看门狗自动回零拔出。 | `crates/core-proto/`, `crates/host-win/`, `apps/mobile/` | 多品牌实体手柄实机矩阵；Windows 驱动路线（`WinUHid` vs `ViGEmBus` 引导 vs `VirtualPad`）；明确 macOS Host 暂不支持虚拟手柄 |

---

### Track 2：移动端方案 C 正式落地（对照 `apps/mobile/ux-prototypes/` 实现原生客户端）

> **实现基准**：所有交互手感、尺寸比例、状态机与防误触边界均以 [`apps/mobile/ux-prototypes/`](../apps/mobile/ux-prototypes/README.md) 中已验证的 v9 行为为准，严禁私自退回旧的悬浮球深层菜单或“点击输入框自动弹键盘”。

#### `T2-1`：顶栏重构 + 动态无黑边「手机大字超级屏」与横屏双拇指框架
- **目标文件**：
  - Host / Sidecar：`crates/sidecar/`（扩展 `/v1/display-profile`：支持 `native` / `mobile_super` / `single_window` 与动态剩余视口 `(viewport_w, viewport_h)` 协商）、`crates/host-win/`（`SudoVDA` 动态安全分辨率 + `set_display_scale` 200%–225% DPI，锁定最小逻辑宽度 `≥640px` 防桌面软件崩版，断连自动恢复主机原屏）。
  - Mobile：`apps/mobile/ios/FastDeskMobile/Sources/StreamView.swift`、`apps/mobile/android/app/src/main/java/com/fastdesk/mobile/StreamScreen.kt`。
- **核心规格**：
  - 顶栏左：`‹` 智能层级返回 + 主机状态胶囊；顶栏右：**`✨ AI`** 入口 + **纯图标 `⌖` 镜头复位**（无文字，放大态亮蓝边）+ `?` + 沉浸全屏。
  - **动态比例同步**：展开、收起或拖拽调节微操垫高度时（防抖 `180–250ms`），请求主机虚拟屏按剩余舞台宽高比平滑适配，消除竖屏左右黑边；横屏旋转自动切换为「左 65% 高 DPI 宽画布 + 右 `268dp` 微操栏 + 左下角悬浮快键列」。
- **验收标准**：在小米 15 / iPhone 竖屏展开微操垫时画面无左右黑边、VS Code 与浏览器文字不经缩放可直接阅读且界面不横向截断；断开会话 3 秒内主机物理屏 100% 复原。

#### `T2-2`：黄金比例可调高精密微操垫 + 类 Win11 双指选窗 / 单窗切窗与滚轮
- **目标文件**：`apps/mobile/rust-core/src/touch.rs`（升级手势状态机）、iOS `StreamView.swift` / Android `StreamScreen.kt`。
- **核心规格**：
  - **替换线性触控板增益**：将 `touch.rs` 固定 `trackpad_sensitivity: 1.45` 升级为**分段非线性速度-增益曲线**（低速 `0.55×` 亚像素精调，高速 `2.8×` 一挥跨屏），并接入 `T1-3` 光标形态/Sidecar 靶标磁吸减速。
  - **严格空间几何**：顶部可上下拖拉调高把手（拉至底端收起）→ 主精密触控区 → 下贴**黄金比例 `61.8% 左键`（支持轻点/双击选字/长按 `320ms` 锁拖）与 `38.2% 右键`** → 最底沿**左右滑动轨** + 右下角 `拖` 锁；**右沿上下滑动轨**贯穿主触控区与左右键高度。
  - **双指手势（必须放在共享 `rust-core/src/touch.rs` 保证双端一致）**：
    - 多窗态（`原屏`/`大字屏`）微操区双指拖动 → 主机 Sidecar 返回窗口列表及边界矩形 → 画布暗化非选区并高亮发光选中窗口边框 → 松手切入该窗口`单窗`态（左上角 `‹ 返回多窗` 可一键退回）；
    - 单窗态微操区双指拖动（`10dp` 方向轴锁）：左右拖 = 1:1 跟手滑切相邻窗口单窗；上下拖 = 高精度鼠标滚轮滚动。
- **验收标准**：补齐 `touch.rs` 单元测试覆盖双指轴锁、单指/双指取消防粘连、非线性增益单调性；真机 120Hz 跟手无掉帧、线性马达棘轮震动清晰。

#### `T2-3`：键盘态自动清屏、温和聚焦与手机回车/删字原生体验重构
- **目标文件**：iOS `StreamView.swift`（`RemoteNativeKeyboardBridge`）、Android `StreamScreen.kt`（Compose IME Bridge）。
- **核心规格**：
  - **严格解耦点击与弹键盘**：单点远端输入框仅发送鼠标左键定位光标，**绝不自动呼出软键盘、绝不强制拉近镜头**。
  - **主动呼出键盘的清屏联动**：用户主动点击 `⌨️` 调出键盘时，自动收起/隐藏微操垫、顶部副栏与底部胶囊，将最大垂直视野让给远端画面；镜头仅做**温和聚焦**（原屏 `~1.55×`、大字屏/单窗 `~1.14×`，保留上方上下文视野）；收起键盘自动还原微操垫与视口。
  - **多行输入与零宽哨兵退格**：输入区采用多行文本框（`enterkeyhint="enter"` / `ImeAction.Default`），手机键盘回车键负责**换行**，独立发送按钮负责批量注入；保持不可见哨兵字符机制，空框按手机 **`⌫` 删除键**实时向远端发 `VK_BACK`，且在中文拼音组词态（`composing`）绝不误吞或重复发键。
- **验收标准**：完整通过 `apps/mobile/README.md` 中文输入与安全区回归矩阵，补充“点输入框不弹键盘”“空框连续按手机 `⌫` 删除远端文字”“多行换行后一键注入”三项必过用例。

#### `T2-4`：Sidecar 语义 UI 树 + 双击选字水滴手柄与上下文操作条
- **目标文件**：`crates/sidecar/`（Windows UI Automation `IUIAutomation` / macOS `AXUIElement` 轻量查询接口：`/v1/windows`、`/v1/ui-hit`、`/v1/text-selection`）、iOS/Android 原生选区浮层。
- **核心规格**：
  - 在微操区双击、双击 `61.8%` 左键或双击屏幕文字（拇指双击容差 `14dp / 420ms`，前 5dp 防抖死区防光标偏移，严禁首击重建微操垫组件重置双击计时器）→ 选中远端光标处词组。
  - 选区左上/右下渲染可拖动水滴圆柄（热区 `≥38×44dp`），拖动时逐字符扩缩远端选区并附带 2.6× 不挡手指放大镜 + 轻微触觉反馈；
  - 选区上方悬浮 **`剪切` / `复制` / `全选` / `✨ 问AI`**，剪切/复制双向打通 Sidecar 跨端剪贴板。
- **验收标准**：在 VS Code、浏览器与微信三种应用内双击选字成功率 `≥95%`，拖拽圆柄无抖动错位，点选区外轻触即取消选区。

#### `T2-5`：主机侧 FastDesk MCP Server + 手机独立 AI 控机窗口 & Focus 导播镜头
- **目标文件**：`crates/sidecar/`（新增本地 MCP Server 模块，暴露 `get_screen` / `list_windows` / `ui_tree` / `click` / `type_text` / `run_terminal` / `emit_focus_roi`）、`crates/core-proto/`（新增轻量 `AgentFocusRoi { x, y, w, h, step_label, requires_confirm }` 下行信令）、iOS/Android 独立 AI 对话窗视图。
- **核心规格**：
  - **BYO-Agent 架构**：Agent 推理与工具调用完全在**被控主机侧**执行（接入用户本机 Codex / Claude Code / Gemini CLI / OpenAI Skydive 等），手机仅发送语音/文本指令与接收视频流 + `AgentFocusRoi` 焦点元数据。
  - **三入口闭环**：① 顶栏 **`✨ AI`** 独立对话窗（顶置实时画面缩略条，聊完点动作按钮切回画面跟焦执行）；② 选字浮条 **`✨ 问AI`**（自动带入引用卡片）；③ 底部胶囊 **`按住说话`** 与 **`📍 指哪说哪`**（先点画面落坐标锚点再口头下令）。
  - **安全底线**：AI 操作期间手机画面平滑跟焦（Spring Camera + 右上角迷你雷达），**任意单指碰屏立即暂停 AI 交回手动控制权**；高风险操作（发消息、删/覆写文件、关键终端命令）强制阻塞并向手机推送原生确认卡（`允许执行` / `我自己改` / `取消`）。
- **验收标准**：端到端跑通“手机引用一段报错代码 → 独立 AI 窗分析 → 一键切回桌面跟焦修复并跑单测”及“敏感操作拦截 + 碰屏即时接管”闭环。

---

## 五、推进正式落地前需集中拍板的 6 项核心决策

以下 6 项在进入正式发布前需由 **Xuange 与核心团队** 明确结论，其余标有“现可启动”的原型与基础 PR 可立即并行推进：

| 编号 | 决策主题 | 候选方案与团队推荐 | 影响下游 Ticket |
| :---: | :--- | :--- | :--- |
| **D1** | **多路径冗余架构分层** | **推荐路线 A（`core-proto` 应用层双 QUIC 连接 + S2/S4 策略）**；备选路线 B（patch `noq`）或路线 C（Unified Muxer）。建议先用 `T1-2` 跑出 S0–S4 量化数据再定稿，同时明确公共中继是否放行 S2/S4 副路与配额扣减规则。 | `T1-2` 正式合入 |
| **D2** | **KDF v2 常量参数与双阶段发版窗口** | **推荐 `Argon2id (m=32 MiB, t=3, p=1)`**（兼顾中低端安卓 `<500 ms` 与抗 GPU 爆破）；排定 Phase A（兼容 v1/v2）与 Phase B（默认 v2）发版间隔。 | `T1-1` 正式切默认 |
| **D3** | **Windows 虚拟外设驱动签名与分发** | 确认是否采购企业 EV 证书 + 注册 Microsoft Partner Center Attestation Signing，用于 **SYSVAD WaveRT 虚拟麦** 与 **`WinUHid` 虚拟手柄**；过渡期是否提供“外部虚拟声卡/ViGEmBus 检测引导模式”。 | `T1-5`、`T1-6` 正式版 |
| **D4** | **macOS 被控端手柄策略** | **强烈推荐首期明确边界**：macOS 仅作手柄主控端（Client），不在 macOS Host 承诺原生虚拟手柄（规避 Apple 受限特权 `com.apple.developer.hid.virtual.device` 人工审核长周期）。 | `T1-6` 平台矩阵 |
| **D5** | **Linux 串流窗 UI 架构** | **推荐放弃独立透明 Tauri `orb` 子窗**，采用 `render-linux` 原生渲染窗内 GPU HUD（如 `egui`），一次性规避 Wayland 坐标禁令与 WebKitGTK 透明 Bug。 | `T1-4` 正式 UI |
| **D6** | **主机侧 AI MCP 接入边界与安全白名单** | 确认首期默认支持的本地 Agent 类型（如标准 MCP stdio/SSE + 本机 Coding Agent CLI）及必须弹出手机二次确认的敏感工具白名单（文件写入/删除、剪贴板外发、外部应用发送按钮）。 | `T2-5` 正式联调 |

---

## 六、附：给 Codex / 编码 Agent 的标准派单提示词模板

将具体 Ticket 交给 Codex 或其他编码 Agent 时，可直接复制以下模板并填入对应 Ticket 编号：

```text
请作为 FastDesk 核心工程师实现开发指导中的任务 [填入 Ticket 编号，例如 T1-1 或 T2-2]。

开始编码前必须先阅读：
1. docs/DEVELOPMENT_GUIDE_NEXT_GEN.md（严格遵守第二节全部 6 条架构红线与该 Ticket 的验收标准）
2. docs/ARCHITECTURE.md
3. 若为 Track 1 任务，阅读 docs/research/SIX_CORE_CAPABILITIES_TECH_RESEARCH.md 对应章节
4. 若为 Track 2 任务，阅读 docs/research/MOBILE_UX_RESEARCH.md 第六节，并对照 apps/mobile/ux-prototypes/ 中的已验证交互逻辑

执行硬约束：
- 严禁破坏旧版客户端（含 apps/mobile/rust-core 独立 workspace）的协议反序列化与扫码兼容；
- 新增协议字段必须使用 #[serde(default)] 并受握手能力位门控；
- 提交前必须运行对应 crate 与 apps/mobile/rust-core 的单元测试，并输出实测结果（禁止跳过测试或美化口径）；
- 区分“已验证通过的代码/实测结果”与“尚待真机/外部依赖确认的项”。
```
