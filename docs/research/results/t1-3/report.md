# T1-3 Windows 光标采集和状态同步原型

本轮按[开发指南](../../../DEVELOPMENT_GUIDE_NEXT_GEN.md)第四节交付 Windows 主机采集、Core 二进制传输、独立移动端解码和本机回环测量。现有应用入口继续使用内嵌光标。全端原生光标绘制及与视频呈现帧对齐属于正式联调范围。

## 方案与兼容性

- [Windows 采集与合成](../../../../crates/host-win/csrc/win_capture_encode.cpp) 通过 [CursorState](../../../../crates/host-win/csrc/win_cursor.h) 保留 DXGI 热点。将系统句柄与 14 个预加载的标准光标比较。自定义光标保留非预乘 RGBA，内嵌合成使用预乘 BGRA。单色反色像素补 1 像素白边，黑芯与热点一起定位。GDI 回退使用 `GetCursorInfo`、`GetIconInfo` 和 `GetDIBits`。指针隐藏、驱动已合成、无法表示的位图与旧协议均保留原视频路径。
- 沿用 T0-1 的 `supports_cursor_sync`。调研稿中的 `supports_client_cursor` 与现有位重复，未新增。客户端只在提供有效的 `CursorTarget::free_absolute()` 接收端时声明支持。普通入口和相对锁鼠不声明。双方交集为真且主机写入成功的 ServerHello 后，才能开启 `0xFA` 流。没有新增 Core 控制变体、数据报类型或二维码字段。
- 主机只保留待发的最新形态，编码后按序可靠写入，防止丢弃位图定义导致后续引用失效。连接迁移、关闭和降级主动撤销旧读取任务并清除旧缓存。客户端成功解码并投递首次可见形态后，在反向单向流发送一次 5 字节回执。主机核对连接和序号后才允许关闭内嵌。接收端退出、超时、非法序号或损坏的压缩数据触发光标流回退。静止时不设更新频率要求，只有读到帧类型后才开始 2 秒的帧内超时。
- [桌面与移动共用帧格式](../../../../crates/core-proto/src/cursor.rs) 使用大端序号。隐藏和标准形态各 6 B，命中引用为 13 B，位图为 28 B 头加原始或 zlib 载荷。压缩类型 2 与调研预留的 Zstd 类型 1 区分。尺寸最大 256×256，解压必须精确匹配声明尺寸，拒绝尾随数据。两端各保留 64 项 LRU，接收端最坏像素存储为 16 MiB。哈希覆盖宽高、热点、DPI 和像素。跨端解码用 [Golden JSON](../../../../crates/core-proto/tests/fixtures/cursor_v1.json) 校验。
- [四组握手与异常流测试](../../../../crates/core-proto/tests/fixtures/cursor_session.rs) 分别在桌面和移动客户端运行。无能力位按旧版本处理，模拟未协商的扩展流和已协商的损坏记录，并校验输入和后续控制消息。真实 Core 主机回环另测首次确认、热迁移、缓存重建、接收端退出和降级。测试不代表四台设备上的显示结果。

## 回环测量方法

2026-12-16，Windows 11 x64，Intel Core i5-1340P。使用[测量程序](../../../../crates/host-win/examples/cursor_loopback.rs)，两个 iroh 端点只绑定 IPv4 回环，关闭公共中继、地址发现与端口映射。计时从调用 Windows 采集探针前开始，到客户端解码回调入口为止，包含编码与真实 QUIC 单向传输。连接建立、视频编解码、首次确认的反向行程及屏幕呈现均不在测量区间。应用帧字节数不含一次性流标记、首个可见形态的回执或网络包头。

每轮先读一次本机当前光标，再循环加载 14 种系统资源各 20 次，随后用 8 秒重放 16 次系统形态和 4 次合成自定义形态。该分布为固定样本，不用于估算实际用户的标准光标命中率。1 秒峰值按滑动窗口计算。P99 在 20 条办公样本中等于最大值。

下表的延迟单位均为毫秒。初测使用默认测试构建，复测一和复测二使用同一个优化测试程序，依次在编译和整套工作区测试结束后执行。初测与复测均使用独立的回环测量程序，未计入完整应用的调度及渲染开销。

| 原始记录 | 样本 | 次数 | 平均 | P50 | P95 | P99 | 最大 |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [初测](./initial.txt) | 当前光标 | 1 | 0.393 | 0.393 | 0.393 | 0.393 | 0.393 |
| [初测](./initial.txt) | 系统循环 | 280 | 0.388 | 0.377 | 0.591 | 0.697 | 0.848 |
| [初测](./initial.txt) | 办公重放 | 20 | 0.808 | 0.699 | 1.241 | 2.016 | 2.016 |
| [复测一](./repeat-1.txt) | 当前光标 | 1 | 1.083 | 1.083 | 1.083 | 1.083 | 1.083 |
| [复测一](./repeat-1.txt) | 系统循环 | 280 | 0.411 | 0.403 | 0.650 | 0.756 | 0.930 |
| [复测一](./repeat-1.txt) | 办公重放 | 20 | 0.800 | 0.727 | 1.227 | 1.254 | 1.254 |
| [复测二](./repeat-2.txt) | 当前光标 | 1 | 0.836 | 0.836 | 0.836 | 0.836 | 0.836 |
| [复测二](./repeat-2.txt) | 系统循环 | 280 | 0.291 | 0.265 | 0.470 | 0.541 | 0.576 |
| [复测二](./repeat-2.txt) | 办公重放 | 20 | 0.795 | 0.686 | 1.386 | 1.462 | 1.462 |

- 两轮优化构建的 602 次回调均低于 2 ms。初测办公重放中最大值为 2.016 ms，超过指南目标。三轮的平均值和 P95 均低于 2 ms，尚不能保证每次回调都低于 2 ms。构建配置与机器负载均有差别，不能据此单独归因于压缩优化。
- 系统循环每轮命中 280/280，均为 6 B。办公重放每轮 16/20 为标准形态，2/4 自定义形态命中引用，标准或缓存合计 18/20。每轮共 341 B，帧均 17.1 B，最大帧 110 B，平均 42.6 B/s，滑动 1 秒峰值 225 B，均低于 2 KB/s。频繁更换不可压缩大位图可能超过这一带宽。
- 用 `GetProcessTimes` 比较已连接但没有光标流、已连接且光标流等待事件、主动探测三种情况。每轮做 3 对约 2 秒的比较，以单个逻辑核为基准。静止光标流相对基线共 9 次测量，8 次差值显示为 0，初测第 3 次增加 0.778 个百分点，对应 15.625 ms 进程 CPU 时间。两轮复测都没有测到增量。计时分辨率和后台工作限制了精度，尚不能证明绝对 0%。主动探测另列在原始记录中，正式发送任务在无变化时等待事件。

## 复跑

在仓库根目录的 PowerShell 中使用已准备好依赖的 Rust 和 MSVC 环境。以下命令使用本地已解析的锁文件。测试构建采用仓库的 test 配置。复测额外优化 Windows 示例与压缩依赖，不修改仓库构建配置或测试阈值。

```powershell
cargo test --locked --offline -p fastdesk-core-proto --no-fail-fast -- --test-threads=1
cargo test --locked --offline --workspace --exclude fastdesk-render-mac --no-fail-fast -- --test-threads=1
cargo run --locked --offline --profile test -p fastdesk-host-win --example cursor_loopback
cargo run --locked --offline --profile test -p fastdesk-host-win --example cursor_loopback `
  --config 'profile.test.package.miniz_oxide.opt-level=2' `
  --config 'profile.test.package.fastdesk-host-win.opt-level=2'
$env:RUSTFLAGS = '-D warnings'
cargo test --locked --offline --manifest-path apps/mobile/rust-core/Cargo.toml --all-targets --no-fail-fast -- --test-threads=1
```

## 验证边界

| 平台与范围 | 通过 | 失败 | 标记忽略 |
| --- | ---: | ---: | ---: |
| Windows 根工作区，按 Windows CI 排除 `fastdesk-render-mac` | 211 | 0 | 8 |
| Windows 单独运行 `fastdesk-core-proto`，已包含在上一行 | 59 | 0 | 0 |
| Windows 独立 `apps/mobile/rust-core`，所有目标，警告视为错误 | 62 | 0 | 0 |
| Android 17 真机 24129PN74C，ARM64 独立工作区单元测试 | 62 | 0 | 0 |

Windows 工作区包含光标转换、GDI 提取、内嵌切换以及本机硬件编码实际出帧测试。8 项已有 `#[ignore]` 测试涉及在线自动配对、GitHub 发布源、公共中继、配对设备直连与中继、无 Tailscale 的跨机直连、隐私幕、Mac 主机和双显卡编码解码。未把这些测试计作通过。本轮未执行 NVIDIA、macOS 或 iOS 测试。

Android 使用 NDK r28b、API 26 交叉编译，通过 ADB 在临时目录执行测试程序，包含 12 项光标相关测试。已确认移除临时文件，无需安装或替换应用。没有测量手机画面的可见延迟。

首轮核心协议 58 通过、1 失败，首轮根工作区 210 通过、1 失败、8 忽略。独立工作区在 Windows 和 Android 上首轮均为 61 通过、1 失败。四处均卡在同一模拟主机，误将预留输入流当成首次形态回执。测试现先发送并检查相对鼠标事件，再校验回执和损坏帧之后的控制消息。保留原有 20 秒超时，未删减断言。另有一次 Windows 链接因旧测试程序占用文件而中止，等进程退出后复跑通过。

新增 Rust 文件通过 `rustfmt --check`，改动通过 `git diff --check`。已有 5 个 Rust 文件整文件格式检查仍有历史差异，与基线 `4aec2cd` 相比没有新增格式差异。Windows 链接仍报告部分依赖缺失调试符号的 LNK4099 警告。

接收回执说明客户端已解码并向消费通道投递形态，不能证明屏幕已经显示。原生渲染接入时还要根据实际呈现的视频帧协调内嵌与本地光标归属，验证慢链路首帧、回退、DPI 变化、相对锁鼠及辅助窗口切换。Windows UAC 与锁屏需在授权测试桌面上验证。NVIDIA、macOS、iOS 及其他联调任务见[验收待办](../../../TRACK1_VALIDATION.md)。
