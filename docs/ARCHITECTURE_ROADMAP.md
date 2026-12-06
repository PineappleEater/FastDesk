# FastDesk 架构决策记录与未来升级路线图（ADR & Upgrade Roadmap）

> 本文档系统沉淀 FastDesk 从 v0.1 原型演进至 v0.2.5+ 过程中的关键工程取舍（ADR），并明确记录被有意延后或保留的**未来升级空间**，方便后续版本按需推进而不丢上下文。

---

## 一、已落地的关键架构决策（ADR）

### ADR-01：原生零拷贝渲染窗 + 透明独立顶栏子窗（拒绝视频帧进 WebView）
- **决策**：采用 Tauri v2 + Rust 主控，但串流播放窗口完全绕开 WebView：macOS 走 `VideoToolbox → AVSampleBufferDisplayLayer`（原生 HEVC 10-bit 4:4:4 `pf44` Full-Range），Windows 走 `MediaFoundation/D3D11VA → IDXGISwapChain3`。顶栏与「控制中心」做成紧贴父窗的独立透明子窗，收起时仅占顶边 `38px`（全屏态自动隐藏），保证 99% 画面区键鼠事件零中转直达。
- **关键教训与修复**：
  - `moonlight-common-c` 会将单个大视频帧按 RTP MTU 拆成多段 `BUFFER_TYPE_PICDATA` 链表分片，必须先完整拼接再统一 Annex-B → HVCC 转换，否则 VideoToolbox 全黑。
  - 全屏必须避开 macOS 原生 Space 全屏（会弹出系统灰栏覆盖自绘顶栏），改用避开刘海安全区的无边框全屏 + `150–160ms` `NSAnimationContext` 缓出形变。
  - 串流热重连必须经单串行队列 + 独占状态位 `g_li_active` + 异步 `session_op_lock` 严格序列化，防止双路 `VideoRecv` 并发操作全局 `RtpVideoQueue` 触发 `SIGABRT`。

### ADR-02：Stage 1 托管 Apollo/Sunshine，Stage 3 演进为一体化 `fastdesk-host`
- **决策**：当前阶段通过同源 Rust 后台守护进程 `fastdesk-sidecar` 托管 Windows `Apollo`（NVENC + SudoVDA 虚拟屏 + RFI 抗丢包）与 macOS `Sunshine`，实现 0 浏览器静默配对（`<1s`）、双向图文剪贴板、实时 DPI 缩放、隐私屏、文件快传与桌面实时封面。
- **权衡**：以最快速度拿到工业级 120Hz 10-bit 4:4:4 与抗丢包画质；代价是被控端仍需依赖外部媒体后端。

### ADR-03：零知识工作区 + 免中继默认直连（`iroh` 1.6 + 加密 mDNS）
- **决策**：脱离个人 Tailnet 绑定，采用 125-bit 随机工作区密钥在本地经 `PBKDF2-HMAC-SHA256 + BLAKE3` 派生 `namespace_id`、`meta_key`（ChaCha20Poly1305 加密设备元信息）与 `auth_key`（隧道 Stream #0 HMAC-SHA256 双向鉴权），可选开启严格 Ed25519 设备白名单。
- **默认零中继原则**：客户端默认不绑定任何商业或个人中继 IP，同局域网走加密 mDNS、跨网走 `iroh` QUIC 打洞直连；有自建需求的用户可通过 `fastdesk-relay-setup` Skill 在自有 VPS 一键部署带邀请码和月流量限额的私有盲化中继。

### ADR-04：单设备多链路模型 + 会话中热切换（2026-12-07 拍板：方案 1）
- **背景**：早期的 `PeerDevice` 将每台机器绑定单一 IP，发现同名设备时直接丢弃其他通道，导致用户无法在连接前/连接后自主选择或切换 `LAN` / `P2P` / `Tailscale` / `Relay`。
- **决策（方案 1）**：
  1. **1 设备 = N 条 `RouteCandidate`**：合并 mDNS / `iroh` / Tailscale 全部候选路径并实测 RTT，过滤虚拟代理段（如 `198.18.0.0/15`）与高延迟 VPN 慢口（如 CorpLink `152ms`）。
  2. **连接前 & 连接中全可控**：支持 `自动优选` 或手动指定 `局域网直连` / `FastDesk P2P` / `Tailscale` / `加密中继`（强制中继通过 `iroh` `clear_ip_transports()` 严格走 Relay）。
  3. **两级热切换**：
     - **`iroh` 内部（Relay ↔ P2P ↔ LAN）**：直接利用 `iroh 1.6` QUIC Connection Migration 底层热迁，**0 黑屏、0 重连**。
     - **跨传输引擎切换（例如 Relay ↔ Tailscale / 裸 LAN）**：后台先预热目标新链路并完成连通校验（期间老画面零中断）→ 校验通过后经串行重协商管线热切（窗口位置/全屏态不变，画面平滑切换约 `400–650 ms`），同步迁移 Sidecar 剪贴板/防窥句柄，并自动调整目标码率（中继 `20 Mbps` ↔ 直连 `80 Mbps`）；若新链路预热失败，老会话保持零受影响。
  4. **中继恢复直连策略**：处于中继或高延迟链路时后台每 `6s` 低频探活（连续 2 次稳定且 RTT 下降 ≥ 30% + 15s 冷却防乒乓），默认在串流窗顶部弹出轻量提示条（带「立即切换」与「开启自动切换」按钮），设置中可切换为全自动升级。
- **为什么先选方案 1 而非方案 2**：裸 LAN 与 Tailscale 保持零额外本地回环转发开销、改动面小且与现有无闪退重连管线完全一致；方案 2 作为清晰的下一阶段升级保留在下文。

### ADR-05：构建分发与就地热更新
- **决策**：macOS 静态链接 OpenSSL 3 与 `libopus.a`（0 Homebrew 外部动态库依赖）；开启 `codegen-units = 16`、Windows `rust-lld` 并行链接及 `scripts/fast-release.sh` 本地增量快编（M4 Pro 实测 `~23s`）；应用内集成 SHA-256 校验原地替换更新器。

---

## 二、未来升级空间（Prioritized Upgrade Backlog）

以下能力均已在架构设计中预留扩展点，按投入产出比与演进阶段排列：

### 升级 1（网络传输 · 对应 ADR-04 方案 2）：统一本机流量路由器 `FastDesk Unified Muxer`
- **目标**：实现**任意跨引擎切换（`iroh Relay` ↔ `裸 LAN` ↔ `Tailscale`）也达到 `<150 ms` 0 黑屏、不重启 Apollo 编码器与虚拟屏**，并支持弱网双发冗余。
- **实现蓝图**：
  - 客户端 Moonlight 恒定连接本机 `127.0.0.1` 的 `FastDesk Muxer`；
  - 被控端 `Sidecar` 为同一 `session_id` 维护指向本机 Apollo `127.0.0.1:27998/27999/28000` 的固定本地 UDP Socket；
  - 外层载体可在 `IrohQuicBackend` 与 `DirectUdpBackend`（携带轻量会话头 + AEAD 认证）之间原子切换，Apollo 端完全无感；若切后 1 秒内丢包率超阈值可毫秒级回滚原链路。
- **前置评估**：需实测本机回环多一次拷贝在 `120Hz 120Mbps` 下的 CPU 增量与尾延迟（预计 `<0.5 ms`）。

### 升级 2（网络穿透 · 对应实测 CorpLink 路由坑）：物理网卡显式绑定旁路（Bypass VPN Hijack）
- **实测痛点**：在 HKUST 校园网实测中，企业 VPN（如 CorpLink `utun5`）接管默认路由会导致普通直连校园 IP（`143.89.147.100`）绕路高达 `323 ms`，而绑定物理 Wi-Fi 口 `en0` 直连仅 **`3.6 ms`**。
- **升级方案**：
  - 在 `crates/transport` 与 `crates/p2p` 的直连探针及 `iroh` 绑定中，枚举活跃物理网卡（排除 `utun*` / `Tailscale` / `MihomoTun` / `CorpLink`），通过操作系统底层 socket 选项显式绑定出口接口：
    - macOS: `setsockopt(IP_BOUND_IF)`
    - Windows: `setsockopt(IP_UNICAST_IF)`
    - Linux: `setsockopt(SO_BINDTODEVICE)`
  - 这样即使开着公司/校园全局 VPN，FastDesk 的裸 LAN 与 `iroh` P2P 也能像 Tailscale 一样自动绕开慢 VPN 隧道直走物理网卡。

### 升级 3（被控端去依赖 · Stage 3）：原生一体化 `fastdesk-host` 引擎
- **目标**：彻底移除对外部 Apollo / Sunshine 的依赖，双端单程序开箱即用。
- **模块拆分**：
  - `crates/host-mac`：`CGVirtualDisplay` 虚拟屏 + `ScreenCaptureKit` 零拷贝采集 + `VideoToolbox` HEVC 10-bit 4:4:4 硬件编码 + `CGEventTap` 隐私屏输入过滤。
  - `crates/host-win`：DXGI Desktop Duplication + NVENC/QSV/AMF 硬件编码 + 轻量虚拟屏驱动管理 + CoreAudio 采集。
  - 统一原生媒体传输层（直接基于 QUIC Datagram / 自适应 FEC + 拥塞控制，无需套 Moonlight RTSP/ENet）。

### 升级 4（画质与外设精修）
- **远端系统光标形态侧通道同步**：通过 Sidecar 推送远端鼠标样式（箭头/工字/手型/拖拽）到本地 `NSCursor` / `SetCursor`，消除高速移动时的光标延迟感。
- **HDR10 / EDR 色彩输出**：macOS `AVSampleBufferDisplayLayer` 启用 EDR 元数据，支持远程 HDR 剪辑与设计场景。
- **双向语音 / 麦克风回传** & **原生 USB / 手柄透传** & **多物理屏独立标签页切换**。
- **Wake-on-LAN（局域网远程唤醒）**：记录同局域网主机 MAC 地址，离线时一键发 Magic Packet 唤醒。

### 升级 5（跨端与工程分发）
- **移动真机发版闭环**：完善 `apps/mobile/ios`（TestFlight / AltStore 签名）与 `apps/mobile/android`（Release APK 签名）的端到端硬件解码与手势映射。
- **应用签名与增量差量更新**：接入 Apple Developer 公证与 Windows 代码签名消除首次拦截；应用内更新器升级支持二进制差量补丁（bsdiff/zstd）将每次热更新下载体积从 ~16MB 降至 ~1–2MB。
- **自研多路径拥塞控制与码率自适应（ABR）**：根据实测 RTT 抖动与丢包率在会话内动态平滑调整编码码率，而不只在固定档位间跳变。
