# Track 1 起点与跨设备验收

本页记录 [Track 1](./DEVELOPMENT_GUIDE_NEXT_GEN.md) 的开发选择和待复测项，供后续联调与主线审核使用。T1-1 与 T1-2 的结果保留在下文。

## T1-6 手柄透传

[测试记录与复现命令](./research/results/t1-6/report.md) 覆盖 120 / 250 Hz、可靠按键边沿、模拟震动和拔出。Windows 内存后端没有创建设备。

## T1-5 麦克风回传

[原型边界、复测命令和测量记录](./research/results/t1-5/report.md) 覆盖 Windows WASAPI、Opus、Core 主会话、Android 前台探针和桌面与移动共享测试。正式连接默认不发送麦克风数据。

## T1-4 Linux 主控端

[D5 决策、原型运行方法与实测记录](./research/results/t1-4/report.md)。原型和正式版都用串流窗内 GPU 顶栏。Linux 控制台只创建不透明主窗口。当前播放入口是独立原生程序。没有更改 D1–D4 或 D6。

| 负责人 | 待复测项 |
| --- | --- |
| CHEN | NVIDIA 真机上的 Linux 驱动、NVDEC 直接导出与 EGL 导入、实际回退和性能。Windows NVIDIA 测试机可验证被控端 NVENC，不能代替 Linux 主控端显卡验证。 |
| xuange（main） | macOS 主机实测 Linux 快捷键、真实输入释放和画面协商。macOS、iOS 原生构建和设备回归继续由 xuange 跟进。 |
| Linux 联调 | Intel、AMD、NVIDIA × GNOME Wayland、KDE Wayland、X11，覆盖 4:4:4 及 4:2:0、DPI 125% 和 150%、相对锁鼠、快捷键抑制、中文 IME、纯 Wayland 剪贴板与 XWayland。验证主辅窗、音频、控制台接入、托盘、安装包与深度链接。 |

## T1-3 光标形态同步

[Windows 采集、跨端协议及实测报告](./research/results/t1-3/report.md) 记录四组握手、降级与迁移测试、光标回环数据及原型边界。当前普通客户端沿用主机内嵌光标。没有更改 D1–D6 的方案或开启全端本地绘制。

Windows 主窗口新增[双机联调入口](../scripts/windows-validation/README.md)。用 B 模式验证内嵌基线，C 模式仅在双方协商并为首个可见形态准备好原生句柄后回执。回执不代表已完成视频帧与指针呈现的精确对齐。只读、迷你窗或相对模式会撤回接收端，重新开窗才再次协商。

### Windows 显卡复测记录

2026-12-17 在已授权的 GTX 1650 Ti 和本地 Iris Xe 上完成以下复核。

| 项目 | 结果与边界 |
| --- | --- |
| 同卡 D3D11 合成源 | NVIDIA 驱动 621.47，NVENC mode 3 输出 8 帧、1 个真实 IDR。离屏 Y410 读回 8 次，覆盖四种旋转排列，最差 RGB 平均绝对误差 1.58，最差通道误差 3.00。主机仅有一个活动显示输出，NVIDIA 报告显示输出未启用，真实桌面走跨卡路径。 |
| 严格同机双卡 | 重新探测通过。另显式执行双卡测试，0 通过、1 失败，退出码 101，停在 Intel UHD 不支持 Y410 的前置断言，未进入双卡像素对比。保留原门槛。 |
| 两机真实串流 | 请求 1280×720、30 FPS。基线协商 HEVC 4:2:0、8 位、光标协商关闭，收到 5 帧并解码 5 帧 NV12。独立光标协商 HEVC 4:4:4、10 位，收到 4 帧并解码 4 帧 Y410。上述是短窗口帧计数，不能据此推算持续帧率。 |
| 光标轮换 | 远端临时窗口轮换形态，主控端收到 18 帧、1 个关键帧，解出 18 帧 Y410。原生窗口准备了标准形态 1、2、3、4、8 和自定义形态。收尾回到内嵌状态。日志没有验证逐帧热点和重影。 |
| 配对故障 | 旧端口超时，刷新端口后旧配对出现 QUIC 身份不匹配。通过主机本人提供的当前公开 ID、服务端口和既有工作区认证完成连接，未放宽证书验证。主控 WinLab 的旧配对已单独备份和替换。仅凭地址或主机名不得替换信任。 |
| 直连与中继 | 指定 `FASTDESK_TEST_WINLAB=1`，两个现网测试分别通过。Core 和隧道均走 LAN，初始 RTT 分别为 5 和 10 ms。强制中继握手成功，RTT 样本为 834 ms。未测中继串流质量。 |

旧的隧道测试向没有 mTLS 启动会话的主机直接发 RTSP SETUP，实测收到 403 并错误地期望分配端口。WinLab 模式改为核验未启动会话必须收到精确的 403 响应，并检查五次健康请求成功。原有已认证启动后的端口改写断言仍保留在普通模式。未验证旧协议认证配对后的真实端口改写。

- 构建 `786c325` 的用户实机报告中，光标转换、能力探针、真实桌面编码和独立 Intel MF 测试各通过 1 项。GTX 1650 Ti 实际交付 `nvenc_cross_gpu mode=3`，共 3 帧、2 个 IDR，动态改码率成功。Intel UHD 的 MF 片段独立编码 10 帧、2 个 IDR，解码 10 帧 NV12。原驱动版本不匹配的问题在这台设备上已解除。
- 探针报告 `mft=1 nvidia_y410=1 intel_y410=0 nvenc_mode3=1`。Intel UHD 还报告 `ayuv=0`。同机双卡严格 Y410 对照未执行。另一台主控的 Iris Xe、单卡合成色块和实际桌面捕获分别验收，不互相代替。
- 两份旧 B/C 日志都只有表头。新版客户端直接写入固定事件，区分启动、拨号、握手、光标接收、窗口准备和撤回。缺少串流尝试时启动器明确提示记录不完整。新版二维码从本机已认证的 Windows 服务读取同实例的主机 ID 和套接字地址，旧服务不可用时不再把桌面控制器端口拼到服务 ID 上。原协议版本和密钥派生不变。

- 构建 `9420d25` 在 GTX 1650 Ti / Intel UHD 上完成了光标转换和 HEVC 采集。NVIDIA 驱动 517.00 的会话打开返回 `NV_ENC_ERR_INVALID_VERSION`，实际由 Intel MF 交付 5 帧、1 个关键帧。强制 Intel 的独立片段编码 6 帧、2 个关键帧，解出 6 帧 NV12。旧双卡测试随后在本机能力断言处失败，没有运行 Y410 对比。
- [NVIDIA SDK 12.2 的 Windows 驱动要求](https://docs.nvidia.com/video-technologies/video-codec-sdk/12.2/pdf/Read_Me.pdf#page=4)为 551.76 或更高。新版在打开编码会话前检查运行库上限。采集报告按实际交付帧区分 MF、同卡 NVENC 与异步 NVENC。不要由编码器初始化成功、设备枚举或关键帧数推断实际后端。
- 本地 Intel Iris Xe 复测中，独立 Intel 测试通过，15 帧 HEVC、2 个关键帧、15 帧 NV12。硬件探测显示 Intel 支持 Y410 和 AYUV，本机没有 NVIDIA。该探测不能代替双卡实解。

| 负责人 | 待复测项 |
| --- | --- |
| CHEN | 同卡合成和跨卡真实编码已通过。真实同卡桌面采集需输出由 NVIDIA 驱动。仍需目视核对隐藏、热点、副屏、DPI、相对锁鼠、切换桌面及回退时的双光标或残影。另在适当的 Windows 测试环境核验 UAC 和锁屏切换。 |
| xuange（main） | macOS 验证主机采集与 `showsCursor` 协商、主控端原生光标和 Retina 热点。iOS/iPadOS 验证静态库、Swift、指针与触控板显示及后台切换。 |
| 后续联调 | 接入各端本地渲染后，用实际新旧版本做四组合录像检查。在客户端呈现视频帧时核对光标归属，包含快速切换、重连和传输受阻的情形。 |

## 决策记录

| 项目 | 本轮已核验的方向 | 保留事项 |
| --- | --- | --- |
| D1 多路径 | 按路线 A 研究应用层双连接，优先考虑私有链路。本轮只验证回环和离线模型。 | 生产连接仍为单路，`supports_multipath_attach` 保持关闭。与 xuange 核验量化报告后再决定是否接入。公共中继是否允许副路、带宽上限和配额如何扣减均待确认。 |
| D2 工作区 | Phase A 的 v2 互通候选固定为 Argon2id 32 MiB、t=3、p=1。保留 v1 默认。 | 未设 Phase B 日期。核验低端手机性能、iOS 互通与更新覆盖率后，另行选择只改新工作区默认值或增加主动升级向导。未启用双端口令回退或双命名空间广播。 |
| D3 Windows 虚拟麦克风 | 正式版采用 SYSVAD WaveRT 和微软签名。本轮完成用户态原型。 | 未采购证书或安装驱动。 |
| D3 手柄与 D4 macOS | Windows 正式版采用 WinUHid 和微软签名。过渡期仅检测已安装的 ViGEmBus。macOS 首期仅作主控端。 | Windows 真实驱动、物理震动和 macOS 主控实机待验。 |

D4、D5、D6 沿用各自任务的决策记录。macOS 与 iOS 测试交由 main 负责人 xuange。

## T1-1 兼容规则

- 同一份 [派生实现](../crates/workspace-kdf/src/lib.rs) 同时被桌面端和移动端引用。移动端保留独立的 Cargo workspace，构建时保留仓库内的相对目录关系。v1 仍沿用 PBKDF2 和原有三个域。v2 将口令按 Rust `trim()` 去除首尾空白，使用 UTF-8、Argon2id v0x13、盐 `fastdesk-zk-workspace-v2` 和 64 字节主密钥，再由 `fastdesk/v2/{namespace,meta,tunnel-auth}` 分域。参数不随设备自适应。
- 工作区版本在设备发现和握手前由本地配置或配对邀请指定。存量配置缺字段按 1 处理。普通建区、生成新口令和 v1 二维码继续使用 1。v2 工作区分享时输出 `v=2,kdf_v=2`，旧版移动应用需先升级。导入时只有版本 1 和 2 有效，省略 `kdf_v` 时由 `v` 确定，显式冲突即拒绝。中继邀请保持原来的版本和含义。没有新增 Core 握手消息、数据报或静默降级尝试。
- 每个进程最多保留一组派生结果，按版本与去除首尾空白后的口令 SHA-256 匹配。冷启动并发请求在阻塞工作线程上串行派生，避免突发分配多个 Argon2 矩阵。基准刻意绕过缓存，双并发测的是压力上限。切换缓存项时清除旧值，主密钥和工作矩阵用完即清零。此设计不改变既有口令存储方式。
- [共享测试向量](../crates/workspace-kdf/tests/fixtures/workspace.json) 使用合成口令，预期结果由 Python `hashlib.pbkdf2_hmac`、`argon2-cffi` 和 `blake3` 独立计算。对照空串、全空白、ASCII、中文、emoji、Unicode 首尾空白、分组 Base32 与两代邀请。不要将实际口令、配对链接或本地工作区配置提交到仓库。

[四档单次与双并发基准](./research/results/t1-1/benchmark.md) · [多路径量化报告](./research/results/t1-2/report.md)

## 2026-12-16 本地验证

| 范围 | 命令或办法 | 结果 |
| --- | --- | --- |
| Windows 根工作区 | `cargo test --locked --offline --workspace --exclude fastdesk-render-mac --no-fail-fast -- --test-threads=1` | 197 通过，0 失败，8 项带 `#[ignore]` 的在线或硬件用例未运行。包含两个工作区版本的测试向量、解锁密码重加密和后台服务保存失败回归。 |
| 移动端独立工作区 | 在 `apps/mobile/rust-core` 以 `RUSTFLAGS="-D warnings"` 运行 `cargo test --locked --offline --all-targets --no-fail-fast -- --test-threads=1` | Windows 上 50 通过，0 失败，0 忽略。 |
| Android 17 ARM64 真机 | 通过 ADB 运行交叉编译的同一组 Rust 单元测试，另用 `app_process` 加载 JNI 动态库 | 50 项 Rust 测试、33 项密钥检查、22 项二维码检查全部通过。66 个 JNI 接口声明和导出匹配。使用 NDK Clang 检查头文件的 C、C++ 语法，75 个 C 声明在 ARM64 库中都有对应导出。未安装应用，临时文件已清理。 |
| Android 构建 | `testDebugUnitTest`、`compileReleaseKotlin`、`assembleDebug` | 4 项 JVM 测试通过，编译、打包成功。调试包内 ARM64 库与真机检查副本一致。未构建其他 ABI 或执行相机扫码与本机应用升级。 |
| 桌面前端 | 在 `apps/desktop` 运行 `npm run build` | TypeScript 与 Vite 构建通过。Vite 提示主包超过 500 kB。 |
| 多路径 | `cargo test --locked --offline -p fastdesk-core-proto --example multipath_lab -- --test-threads=1` | 9 通过，0 失败。另有 5 个种子的双连接回环与 600 组虚拟时钟仿真。合并后的实验程序复跑 432,000 帧，逐行对比 600 组结果，全部字段一致。详见量化报告。 |

合并后重复执行 Windows 工作区测试，首次解析新增的实验依赖时去掉了 `--locked`，保留 `--offline`。移动端以相同命令复测，实验例程用 `cargo test --locked --offline --workspace --exclude fastdesk-render-mac --example multipath_lab -- --test-threads=1` 单独复测。三组通过、失败、忽略数量均与表内一致。

首次单独运行核心协议测试时，`direct_datagram_sink_sustains_high_fps_without_timer_sleep` 用时 538.4471 ms，超过 500 ms 要求，60 帧无丢失或回退。随后在独立分支复跑核心协议 46 项测试全部通过，Windows 工作区回归也通过了该项，未调整测试及其阈值。开发中曾出现移动端格式串和后台服务测试编译错误，已修复后重跑。新增 Rust 文件通过格式检查，存量文件仍有既有的 `rustfmt` 差异。

8 项外部用例中，除下表涉及的 5 项，还有 GitHub 发布源、公共中继单路连通和 Intel 隐私遮罩实测。本轮未重跑这些外部用例。离线回环无法证明真实公网、异机配对或硬件编解码效果。

## 跨设备待办

| 负责人 | 环境 | 复测范围 |
| --- | --- | --- |
| 本轮开发者 CHEN | 两块显卡均支持 Y410 的 Windows 主机 | `verify_win_intel_igpu_encode_and_444_decode` 保持原有门槛。当前 Intel UHD 未满足该条件。用 `Run-GPU.cmd --synthetic --y410` 可单独复核 NVIDIA 同卡合成模式，不能替代双卡验证。 |
| CHEN | 两台已授权联网的 Windows 设备 | 用专用测试工作区配对，验证新旧端 v1 保持互通和两端显式 v2 的发现、连接、重新启动与重新分享。再用有受管服务的测试主机执行 `verify_live_autopair_host`、`verify_live_paired_peer_p2p_and_relay` 和 `verify_live_zero_tailscale_direct_p2p`。前者会建立配对并授权，使用指定测试主机的 `FASTDESK_TEST_HOST_IP`。后两项使用当前用户的已配对配置，分别需要可用中继和可直连路径。 |
| xuange（main） | macOS ARM64 | 按 [CI](../.github/workflows/ci.yml) 的 macOS 作业执行桌面构建、显示器探针、原生窗口与主机回归、共享 KDF 向量和双路例程。与 CHEN 协同，在有 Intel 和 NVIDIA 的 Windows 主控端执行 `verify_win_client_to_mac_core_420_negotiation`，使用已配对且可采集的 Mac。 |
| xuange（main） | iOS / iPadOS | 验证 Rust 静态库、C 头文件和 Swift 编译链接。真机验证 v1 老码、显式 v2、新旧版本不匹配拒绝、扫码重启后发现与串流、四档耗时和峰值内存。 |
| 待安排 | 中低端 Android、Linux x64 | 低端安卓复测 v2 单次 P95 与并发内存，核对 500 ms 目标。Linux 复跑两端共享向量和回环。 |

验收时保留提交号、设备与平台版本、命令、结果及失败条件，去除个人设备标识、地址、口令和令牌。
