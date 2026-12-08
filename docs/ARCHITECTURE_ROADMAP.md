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

### ADR-04：单设备多链路模型 + 会话中热切换（2026-12-07 方案 1）
- **背景**：早期的 `PeerDevice` 将每台机器绑定单一 IP，发现同名设备时直接丢弃其他通道，导致用户无法在连接前/连接后自主选择或切换 `LAN` / `P2P` / `Tailscale` / `Relay`。
- **决策（方案 1）**：
  1. **1 设备 = N 条 `RouteCandidate`**：合并 mDNS / `iroh` / Tailscale 全部候选路径并实测 RTT，过滤虚拟代理段（如 `198.18.0.0/15`）与高延迟 VPN 慢口（如企业 VPN `152ms`）。
  2. **连接前 & 连接中全可控**：支持 `自动优选` 或手动指定 `局域网直连` / `FastDesk P2P` / `Tailscale` / `加密中继`（强制中继通过 `iroh` `clear_ip_transports()` 严格走 Relay）。
  3. **两级热切换**：
     - **`iroh` 内部（Relay ↔ P2P ↔ LAN）**：直接利用 `iroh 1.6` QUIC Connection Migration 底层热迁，**0 黑屏、0 重连**。
     - **跨传输引擎切换（例如 Relay ↔ Tailscale / 裸 LAN）**：后台先预热目标新链路并完成连通校验（期间老画面零中断）→ 校验通过后经串行重协商管线热切（窗口位置/全屏态不变，画面平滑切换约 `400–650 ms`），同步迁移 Sidecar 剪贴板/防窥句柄，并自动调整目标码率（中继 `20 Mbps` ↔ 直连 `80 Mbps`）；若新链路预热失败，老会话保持零受影响。
  4. **中继恢复直连策略**：处于中继或高延迟链路时后台每 `6s` 低频探活（连续 2 次稳定且 RTT 下降 ≥ 30% + 15s 冷却防乒乓），默认在串流窗顶部弹出轻量提示条（带「立即切换」与「开启自动切换」按钮），设置中可切换为全自动升级。
- **为什么先选方案 1 而非方案 2**：裸 LAN 与 Tailscale 保持零额外本地回环转发开销、改动面小且与现有无闪退重连管线完全一致；方案 2 作为清晰的下一阶段升级保留在下文。

### ADR-05：构建分发与就地热更新
- **决策**：macOS 静态链接 OpenSSL 3 与 `libopus.a`（0 Homebrew 外部动态库依赖）；开启 `codegen-units = 16`、Windows `rust-lld` 并行链接及 `scripts/fast-release.sh` 本地增量快编（Apple Silicon 实测 `~23s`）；应用内集成强制 SHA-256 校验（fail-closed）＋HTTPS/GitHub 域名白名单（含重定向策略）＋环境变量隔离脚本的原地替换更新器。

### ADR-06：真实链路语义与被控就绪前置校验（2026-12-07 审计加固）
- **决策**：
  - **链路状态单一事实源**：将 Tailscale 空闲态 `CurAddr=""`、高延迟 VPN 隧道（`>25ms`）及 `iroh` P2P 初始中继升级后的真实 `selected_path` 统一校准，会话运行期由 `spawn_route_monitor` 持续同步真实 `link_mode` 与 RTT，不再以本地回环 `127.0.0.1` 建连耗时充当远端延迟，也不允许强制 `RelayOnly` 桥被普通探活覆盖。
  - **被控媒体就绪预检**：`DeviceAnnouncement` 与 Sidecar `/v1/health` 均广播真实 `media_ready` 与 `media_engine`，主控端在打开原生串流窗前预检被控媒体服务是否就绪，避免落入无视频流的空渲染窗白屏；Windows 原生窗体销毁前强制完成统一会话清理（含 `/cancel`、主机音量恢复、锁屏策略及顶栏子窗异步隐藏），杜绝关闭残留。
  - **侧通道与传输安全边界**：Sidecar 强制非空高熵 `trust_token` 鉴权、文件传输限定用户主目录并拦截敏感配置目录与符号链接穿越；剪贴板解码前校验 PNG 尺寸上限防解压炸弹 OOM；Moonlight 配对验证服务端 RSA-SHA256 签名；`iroh` 隧道在热切换前显式异步释放本地监听端口杜绝 `EADDRINUSE` 端口漂移。

### ADR-07：三轮多子代理深度审阅加固（TOFU 证书固定、独占回环串流桥、Windows 同步 MFT 与零服务器移动端配对）
- **决策**：
  - **非回环直连 TOFU TLS 证书固定**：对 LAN/Tailscale 直连主机在首次握手与 Step 5 `pairchallenge` 时强制记录 SHA-256 证书指纹（`moonlight_pinned_certs.json`），后续证书变化直接报错阻断，禁止静默退回 Sidecar 自动重配对覆盖，同时保留用户手动 4 位 PIN 重配对时的显式证书轮换路径；LAN 自动探活额外核验对端 `/serverinfo` `<hostname>` 并排除本机接口 IP，消除跨网段 RFC1918 IP 撞车劫持。
  - **独占式本地回环串流桥与抗瞬断 UDP 转发**：串流连接通过 `install_lock` + `install_prewarmed_tunnel_for_stream` 独占本机媒体 TCP/UDP 端口并显式传递本地转发 `https_port`，杜绝多设备共享 `127.0.0.1` 时的跨主机串流/配对错路由，同时防止后台工具预热抢占在播串流桥；UDP 双向转发容忍热切期间瞬态 `ECONNREFUSED`/`WSAECONNRESET` 并在 PMTU 收缩时自动平滑退回 QUIC UniStream。
  - **Windows 原生解码器确定性管线**：`MfSessionGuard` 自动调用 `CoIncrementMTAUsage` 避免工作线程 COM 未初始化；`MFTEnumEx` 严格筛选 `SYNCMFT | LOCALMFT` 并过滤异步 OEM MFT（同时预检激活能力决定是否协商 HEVC）；CPU 回退路径改为 `USAGE_STAGING -> CopyResource -> USAGE_DEFAULT`（兼容 `NV12`/`P010`、`IMF2DBuffer::Lock2D` 与显示裁切区），彻底根除 `USAGE_DYNAMIC` 触发 D3D11 视频处理器黑屏问题；`WasapiOut` 改用跨线程安全 MTA 引用计数，`NativeWinHost::drop` 严格比对 `ML_GATE` 内部会话代数保证无泄漏异步清理。
  - **移动端全链路闭环**：iOS / Android 补齐无服务器二维码直连配对（持久化 `known_peers`、`fastdesk://relay` 深度链接与扫码）、`invite_code` + 工作区中继回退透传、`media_ready` 预检、异步 PBKDF2 派生、Android `TextureView` 防缩放溢出与触摸模式切换防左键粘连。

### ADR-08：物理网卡 VPN 旁路、HUD 真值遥测与 160 Mbps 超低延迟调优（2026-12-07 落地，原升级 2）
- **实测痛点**：在企业或校园内网实测中，全局代理/企业 VPN（如 macOS `utun*` 接管 `128.0.0.0/1`、Windows 虚拟 TUN 隧道）会把默认 `0.0.0.0:0` 的 UDP/TCP 流量劫持至远端出口（直连目标如 `203.0.113.100` 飙升至 `328.9 ms`，STUN `167 ms`），而直走物理网卡仅 `4–5 ms`；同时右下角 HUD 将 `1000/122 ≈ 8.1 ms` 帧间隔与硬编码 `"UDP P2P"` 展示在表面，未暴露真实 ENet UDP RTT 与目标码率上限，且自动码率停留在 `80 Mbps`、Apollo 默认启用了 `P4 + two-pass`。
- **决策与实现**：
  1. **跨平台物理网卡旁路（`crates/transport/src/net_bypass.rs` + `crates/p2p/src/tunnel.rs`）**：借助 `netdev` 自动识别活跃非 Tailscale VPN/TUN 网卡与带网关的主物理网卡（`en0` / `WLAN` / `eth0`），在检测到 VPN 劫持时：① 将 `iroh` IPv4 UDP 传输直接绑定至主物理网卡 IP（辅以其他物理网卡子网路由、失败回退 `0.0.0.0:0`，空闲切网自动重绑 `physical_bypass_stale()`），并将 QUIC Datagram 收发缓冲扩至 `4 MiB`；② 直连 TCP 探针通过 `IP_BOUND_IF`（macOS）/ `IP_UNICAST_IF`（Windows）/ `SO_BINDTODEVICE`（Linux）+ 源 IP 绑定绕开 VPN，物理口不通时回退系统默认路由以兼容纯 VPN 内网目标。
  2. **HUD 真值遥测与高码率档位**：macOS/Windows 均接入 `LiGetEstimatedRttInfo()` 实时端到端 UDP RTT，HUD 去除硬编码 `"UDP P2P"`，改为实时显示真实链路名、`RTT · FPS`、`实时 / 上限 Mbps` 与帧间隔；直连 4:4:4 自动码率上限提升至 `160 Mbps`（支持手动 `200 / 160 / 120 / 80 / 40 / 20 Mbps`）。
  3. **被控端低延迟编码参数**：Windows 被控端 Apollo NVENC 切换至 `nvenc_preset = 1` + `nvenc_twopass = disabled`，消除两遍编码额外缓冲延迟。

### ADR-09：移动端零 OpenSSL 嵌入式串流内核与原生硬解闭环（2026-12-07）
- **背景**：`moonlight-common-c` 默认依赖 OpenSSL（`PlatformCrypto.c`），在 iOS (`aarch64-apple-ios`) 与 Android (`arm64-v8a`/`x86_64`) 上交叉编译 OpenSSL 链路重且极易破坏 CI 稳定性。
- **决策**：
  - **纯 Rust 替换 `PlatformCrypto.h`**：在 `apps/mobile/rust-core/src/ml_crypto.rs` 用 `aes` + `aes-gcm`（同时支持 12B 与 16B IV、512-bit 防重放滑窗与流式 AES-CBC PKCS7）实现全部 5 个 C 符号，经 `build.rs` 直接编译 `moonlight-common-c` + `enet` + `nanors`（跳过 `PlatformCrypto.c`），实现跨平台 **0 OpenSSL / 0 CMake 依赖** 静态链接。
  - **纯 Rust Gen7 配对与 `rustls` mTLS 推流握手**：在 `ml_client.rs` 用 `rsa` + `rcgen` + `x509-parser` + `tokio-rustls`（含 SHA-256 证书指纹校验）完成 RSA-2048 身份持久化、Sidecar `/v1/auto-pair` + `/v1/grant-full-perm` 零浏览器配对及 `/launch` 会话启动，并在回环隧道模式下将 `sessionUrl0` 自动重写为 `127.0.0.1:<local_rtsp_port>`，同时在 `tunnel.rs` 优先绑定与远端同号的本地回环 TCP/UDP 端口。
  - **双线格式硬解输出与实时控制回传**：`csrc/ml_bridge.c` 先完整拼接所有 `LENTRY` `BUFFER_TYPE_PICDATA` 分片再送入 `stream_engine.rs` 分割 Annex-B NAL；iOS 走零拷贝 C 回调 + `HVCC/AVCC` 直入 `AVSampleBufferDisplayLayer`，Android 走有界二进制帧队列 + `Annex-B` 直入 `MediaCodec`（支持 HEVC/H.264 动态重配与低延迟丢帧保活），全部触摸/触控板/键盘/快捷键经 Moonlight ENet 控制信道实时下发。

### ADR-10：Stage 3 双端原生一体化被控引擎（`host-proto` + `host-mac` + `host-win`，零 Apollo/Sunshine 依赖，2026-12-07）
- **背景**：此前 Windows 被控需要额外安装第三方 Apollo，Mac 被控需要额外安装 Sunshine，且默认端口 `47984–48010` 与 Windows Hyper-V/WSL2 保留段冲突、普通用户难以理解各类专业术语与第三方依赖。
- **决策**：
  - **共享协议内核 `crates/host-proto`**：抽离跨平台 Moonlight Gen7 服务端核心（RSA-2048 身份与 5 步配对、HTTP `:37989` + OpenSSL mTLS HTTPS `:37984`、TCP RTSP `:38010`、Gen7 视频 RTP `:37998`、48kHz 立体声 CBR Opus 音频 RTP `:38000`、跨平台 ENet AES-128-GCM 控制服务端 `:37999` 与 `HostMediaBackend` 抽象），双端共享同一套经端到端测试验证的协议栈。
  - **macOS 原生引擎 `crates/host-mac`**：`ScreenCaptureKit`（`'420v'` / `'x420'` / `'l10r'` 视频 + `SCStreamOutputTypeAudio` 48kHz 系统音频 → 静态 `libopus` CBR 96kbps 编码）+ `VideoToolbox` 硬件实时编码（H.264 / HEVC 8-bit / Main10 / Main44410）+ `CGEventPost` 键鼠注入 + `CGPreflightScreenCaptureAccess()` / `AXIsProcessTrusted()` 双权限检测与一键重启生效引导。
  - **Windows 原生引擎 `crates/host-win`**：`DXGI Desktop Duplication`（自动掉线恢复 + UAC/无头场景 GDI 回退）+ `MediaFoundation` 硬件异步/同步编码器 MFT（HEVC / H.264，支持 NVENC / AMD AMF / Intel QSV 与软件回退、`ICodecAPI` 低延迟与即时 IDR）+ `WASAPI Loopback` 系统音频 Opus 编码 + Win32 `SendInput` 键鼠注入。
  - **平滑兼容与小白零门槛体验**：双端 `fastdesk-sidecar` 默认自动拉起内置原生被控引擎（端口 `37989`，Windows 若已安装并运行 Apollo `:27989` 则无缝优先沿用）；桌面端彻底移除 Apollo/Sunshine/Sidecar/Rendezvous 等技术黑话，主界面内联「复制本机连接码 / 粘贴连接码一键添加（自动提取微信/QQ 聊天文本里的 `fastdesk://` 链接）」并将 Tailscale/自建中继等高阶配置收纳入折叠区；Windows 安装脚本自动配置防火墙规则并取消对外部 `winget` Apollo 的依赖。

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

### 升级 2（已完成，见 ADR-08）：物理网卡显式绑定旁路（Bypass VPN Hijack）
- **状态**：已于 2026-12-07 落地至 `crates/transport/src/net_bypass.rs` 与 `crates/p2p/src/tunnel.rs`；后续可按需补充动态路由表监听（无需等空闲即可热迁 `iroh` 绑定口）。

### 升级 3（已完成双端首版，见 ADR-10）：原生一体化 `fastdesk-host` 引擎深化
- **进展**：macOS（`crates/host-mac`）与 Windows（`crates/host-win`）均已落地零外部依赖原生硬件编码、键鼠注入与系统音频采集；后续进阶能力包括：
  - `CGVirtualDisplay`（macOS）与轻量虚拟屏驱动（Windows）原生分辨率自适应与物理隐私屏。
  - Windows 端 `D3D11 VideoProcessor` 全 GPU 零拷贝 BGRA→NV12 直喂 `IMFDXGIDeviceManager`（进一步压低 4K120Hz CPU 占用）。
  - 统一原生媒体传输层（直接基于 QUIC Datagram / 自适应 FEC + 拥塞控制，无需套 Moonlight RTSP/ENet）。

### 升级 4（画质与外设精修）
- **远端系统光标形态侧通道同步**：通过 Sidecar 推送远端鼠标样式（箭头/工字/手型/拖拽）到本地 `NSCursor` / `SetCursor`，消除高速移动时的光标延迟感。
- **HDR10 / EDR 色彩输出**：macOS `AVSampleBufferDisplayLayer` 启用 EDR 元数据，支持远程 HDR 剪辑与设计场景。
- **双向语音 / 麦克风回传** & **原生 USB / 手柄透传** & **多物理屏独立标签页切换**。
- **Wake-on-LAN（局域网远程唤醒）**：记录同局域网主机 MAC 地址，离线时一键发 Magic Packet 唤醒。

### 升级 5（跨端与工程分发）
- **移动端音频与商店签名分发**：移动端已完成零 OpenSSL `moonlight-common-c` 硬件视频解码与实时输入闭环（ADR-09），下一步补充移动端 Opus 音频解码回放（AVAudioEngine / AudioTrack），并接入 Apple Developer TestFlight 公测与正式签名 Android Release APK。
- **应用签名、Ed25519 发布清单与增量差量更新**：接入 Apple Developer 公证与 Windows 代码签名消除首次拦截；为 release manifest 引入离线 Ed25519 签名验证（在当前强制 SHA-256 + HTTPS 白名单之上增加供应链抗劫持能力）；升级二进制差量补丁（bsdiff/zstd）将每次热更新下载体积从 ~16MB 降至 ~1–2MB。
- **零知识 KDF v2 与中继计费防滥用**：工作区密钥派生平滑演进至 `Argon2id`（按 `v=2` 协议版本兼容旧密钥）；私有盲化中继增加 `DeviceAnnouncement` Ed25519 签名验证与实测转发字节计量（将 `quota_bytes` 接入实际中继流量统计）。
- **自研多路径拥塞控制与码率自适应（ABR）**：根据实测 RTT 抖动与丢包率在会话内动态平滑调整编码码率，而不只在固定档位间跳变。
