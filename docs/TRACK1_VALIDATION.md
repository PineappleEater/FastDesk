# Track 1 起点与跨设备验收

本页记录 [Track 1](./DEVELOPMENT_GUIDE_NEXT_GEN.md) 的开发选择和待复测项，供后续联调与主线审核使用。T1-1 与 T1-2 的结果保留在下文。

## T1-4 Linux 主控端

[D5 决策、原型运行方法与实测记录](./research/results/t1-4/report.md)。原型和正式版都用串流窗内 GPU 顶栏。Linux 控制台只创建不透明主窗口。当前播放入口是独立原生程序。没有更改 D1–D4 或 D6。

| 负责人 | 待复测项 |
| --- | --- |
| CHEN | NVIDIA 真机上的 Linux 驱动、NVDEC 直接导出与 EGL 导入、实际回退和性能。Windows NVIDIA 测试机可验证被控端 NVENC，不能代替 Linux 主控端显卡验证。 |
| xuange（main） | macOS 主机实测 Linux 快捷键、真实输入释放和画面协商。macOS、iOS 原生构建和设备回归继续由 xuange 跟进。 |
| Linux 联调 | Intel、AMD、NVIDIA × GNOME Wayland、KDE Wayland、X11，覆盖 4:4:4 及 4:2:0、DPI 125% 和 150%、相对锁鼠、快捷键抑制、中文 IME、纯 Wayland 剪贴板与 XWayland。验证主辅窗、音频、控制台接入、托盘、安装包与深度链接。 |

## T1-3 光标形态同步

[Windows 采集、跨端协议及实测报告](./research/results/t1-3/report.md) 记录四组握手、降级与迁移测试、光标回环数据及原型边界。当前普通客户端沿用主机内嵌光标。没有更改 D1–D6 的方案或开启全端本地绘制。

| 负责人 | 待复测项 |
| --- | --- |
| CHEN | NVIDIA 电脑开机后验证 NVENC 同步、异步路径及混合显卡。用真实应用切换箭头、工字、手型、自定义和隐藏状态，检查副屏、DPI 变化、相对锁鼠、切换桌面及回退时是否出现双光标或残影。另在授权 Windows 测试环境核验真实 UAC 和锁屏切换。 |
| xuange（main） | macOS 验证主机采集与 `showsCursor` 协商、主控端原生光标和 Retina 热点。iOS/iPadOS 验证静态库、Swift、指针与触控板显示及后台切换。 |
| 后续联调 | 接入各端本地渲染后，用实际新旧版本做四组合录像检查。在客户端呈现视频帧时核对光标归属，包含快速切换、重连和传输受阻的情形。 |

## 决策记录

| 项目 | 本轮已核验的方向 | 保留事项 |
| --- | --- | --- |
| D1 多路径 | 按路线 A 研究应用层双连接，优先考虑私有链路。本轮只验证回环和离线模型。 | 生产连接仍为单路，`supports_multipath_attach` 保持关闭。与 xuange 核验量化报告后再决定是否接入。公共中继是否允许副路、带宽上限和配额如何扣减均待确认。 |
| D2 工作区 | Phase A 的 v2 互通候选固定为 Argon2id 32 MiB、t=3、p=1。保留 v1 默认。 | 未设 Phase B 日期。核验低端手机性能、iOS 互通与更新覆盖率后，另行选择只改新工作区默认值或增加主动升级向导。未启用双端口令回退或双命名空间广播。 |

D3 至 D6 分别涉及驱动分发、macOS 手柄、Linux 窗口和主机 AI 接入。本轮没有采用或变更这些方案。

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
| 本轮开发者 CHEN | 另一台 Windows NVIDIA 电脑，开机后 | 核对是否同时启用 Intel 核显。双适配器都可见且支持目标格式时，在该机器本地运行 `verify_win_intel_igpu_encode_and_444_decode`，检查 Y410 解码与画面对比。仅有 NVIDIA 时仍需另找双显卡机器完成交叉验证。 |
| CHEN | 两台已授权联网的 Windows 设备 | 用专用测试工作区配对，验证新旧端 v1 保持互通和两端显式 v2 的发现、连接、重新启动与重新分享。再用有受管服务的测试主机执行 `verify_live_autopair_host`、`verify_live_paired_peer_p2p_and_relay` 和 `verify_live_zero_tailscale_direct_p2p`。前者会建立配对并授权，使用指定测试主机的 `FASTDESK_TEST_HOST_IP`。后两项使用当前用户的已配对配置，分别需要可用中继和可直连路径。 |
| xuange（main） | macOS ARM64 | 按 [CI](../.github/workflows/ci.yml) 的 macOS 作业执行桌面构建、显示器探针、原生窗口与主机回归、共享 KDF 向量和双路例程。与 CHEN 协同，在有 Intel 和 NVIDIA 的 Windows 主控端执行 `verify_win_client_to_mac_core_420_negotiation`，使用已配对且可采集的 Mac。 |
| xuange（main） | iOS / iPadOS | 验证 Rust 静态库、C 头文件和 Swift 编译链接。真机验证 v1 老码、显式 v2、新旧版本不匹配拒绝、扫码重启后发现与串流、四档耗时和峰值内存。 |
| 待安排 | 中低端 Android、Linux x64 | 低端安卓复测 v2 单次 P95 与并发内存，核对 500 ms 目标。Linux 复跑两端共享向量和回环。 |

验收时保留提交号、设备与平台版本、命令、结果及失败条件，去除个人设备标识、地址、口令和令牌。
