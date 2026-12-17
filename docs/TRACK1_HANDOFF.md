# Track 1 合入指南

给 xuange 和后续设备验证者。建议按下表分别核验默认行为和显式开启的原型。请在主线 PR 通过后由 xuange 决定合并与发布时间。该分支没有启动 Phase B，未安装驱动，也没有启用公共双路中继。

## 本次合入的内容

| 变更 | 核验入口和回退方式 |
| --- | --- |
| T0 兼容层与渲染 | 对照 [架构](ARCHITECTURE.md) 和 `crates/core-proto/tests/fixtures`。旧端缺省扩展全关。主辅窗口仍走平台原生渲染，视频帧留在原生管线。 |
| T1-1 工作区 | 默认生成 v1。v2 必须双方显式选择，使用 32 MiB、t=3、p=1。回退老端前保留 v1 分享，不把老端引向仅支持 v2 的工作区。同步 main 时修正了 v1 向量从自动清零密钥中移出字段的编译问题。 |
| T1-2 多路径 | 仅离线评测 S0–S4，参阅[验收账本](TRACK1_VALIDATION.md)。优先评估应用层双连接与私有链路。公共中继配额待定。 |
| T1-3 光标及 Windows 修复 [#39](https://github.com/PineappleEater/FastDesk/pull/39) | 按 [WinLab 步骤](../scripts/windows-validation/README.md) 对照 B 内嵌和 C 独立光标。客户端未回执则保留内嵌。已验证跨卡直播和同卡合成，双卡 Y410 的失败仍保留。 |
| T1-4 Linux [#38](https://github.com/PineappleEater/FastDesk/pull/38) | 见 [Linux 原型](research/results/t1-4/report.md)。原型与正式版采用窗内 GPU 顶栏。现有独立入口尚未覆盖完整控制台。 |
| T1-5 [#40](https://github.com/PineappleEater/FastDesk/pull/40) | 见[麦克风报告](research/results/t1-5/report.md)。默认不采集。双方按会话开启后使用 Opus、时钟修正和过期包丢弃。正式虚拟设备走 SYSVAD WaveRT 与微软签名。 |
| T1-6 [#41](https://github.com/PineappleEater/FastDesk/pull/41) | 见[手柄报告](research/results/t1-6/report.md)。默认关闭，按键边沿与轴状态分流。当前验证内存后端。Windows 正式采用 WinUHid 与微软签名，仅探测已有 ViGEmBus。macOS 首期只作主控。 |

下一批移动端交互单独评审。D6 的一般工具无需逐次点击，必须限定已配对主连接，手指触碰即暂停。涉及发送、覆盖、删除或执行有副作用的命令时保留开发指导要求的人工确认。

## 12 月 17 日复测

- 本轮 Windows 工作区 272 通过、0 失败、13 忽略。独立 mobile Rust 严格警告模式 90 通过、0 失败。额外运行接收器示例测试 3/3。旧版在真机重建视频表面时两次中止。用无 Tokio 上下文的系统线程复现，改为发往移动共享运行时后，回环主机收到了关键帧请求。含此修复的 Track 2 APK 完成两轮退出和一次重连，进程未重启。
- 已配对 NVIDIA 主机到 Iris Xe 主控实测 1280×720、30 FPS。B 模式解码 4/4 帧 NV12，独立光标关闭。C 模式解码 17/17 帧 Y410，原生窗口就绪并准备好独立光标。尚需目视核对热点、双光标和拖拽。新版启动器要求恰好一个用例通过，且协商与解码结果匹配。20 组日志回放覆盖零命中等误报。
- Android 到 Windows 的 Wi‑Fi 直连由 Windows 接收器发起 QUIC，ADB 仅交换配置信息。60 ms 接收预填充下，合成信号 169/169、标准 `MIC` 248/248 直接解码。20 和 40 ms 档均有迟到。语音通信源输入全零。USB 对照与无线计数见[麦克风报告](research/results/t1-5/report.md#同期-wi-fi-直连与-usb-对照)。30 分钟合成回环全时隙 P95 为 32.261 ms，仍有 27 个时隙达到或超过 40 ms。
- 麦克风 QA 接收器按播放阶段请求 Windows 高分辨率计时。本机 20 ms 周期唤醒超期 P95 从约 15.5 ms 降至约 2.6 ms。Android `mic_auto` 经显式授权后，检测到语音通信源全零且系统确认录音未静音才切至标准 `MIC`。真机回退在 Wi-Fi 60 ms 和 USB 40 ms 档各直接解码 222/222 包。无线仍有迟到长尾，低于 40 ms 的端到端目标待验证。详见[播放调度与输入源诊断](research/results/t1-5/report.md#播放调度与输入源诊断)。

## 早期组合复测与限制

组合提交 `cb2912f` 已包含 main `a05d199` 和手柄 `d59a43e`。Windows 工作用例 272 通过、0 失败、13 忽略，独立 mobile Rust 89 通过、0 失败。忽略项涵盖实际服务配对、发布源、中继、异机、显卡、隐私遮罩与 Mac 协商。此前单独完成的外部实测见[台账](TRACK1_VALIDATION.md)，不计入上述计数。

在依赖和桌面前端已就绪的全新工作树运行以下命令。硬件项目按报告单独运行，在专用工作区复测。不要在普通办公桌面执行自动配对、锁屏或遮罩用例。

```powershell
cargo test --workspace --exclude fastdesk-render-mac --no-fail-fast
Push-Location apps/mobile/rust-core
$env:RUSTFLAGS = '-D warnings'
cargo test --all-targets
Remove-Item Env:RUSTFLAGS
Pop-Location
bash scripts/check-core-loopback.sh
```

- 30 分钟合成信号在真实 QUIC 回环的 P95 为 32.200 ms，时钟残差为零。最长 215.776 ms，仍有 32 次达到或超过 40 ms。16 线程负载与 5% 损伤的独立复测 P95 为 32.142 ms。不要把百分位当作所有帧的保证。
- 早期 Android 前台 MIC 经 USB 转发的加密回传有一轮 248/248 解码，另一轮 241/248。该阶段还记录了语音通信源全零、普通优先级合成压力转发丢帧，以及手机发起 QUIC 时的无线连接超时。提高 USB 转发进程优先级仅用于测试。录音只在内存中处理，留档采用统计。
- 手柄 120 / 250 Hz 本机 P95 为 1.515 / 1.132 ms。模拟震动回传 13.858 ms，看门狗约 1,501 ms 归零拔出。无真实电机和虚拟设备可见性结论。

## 下一步由谁执行

1. **xuange** 在 Mac 上构建桌面与 iOS 静态库，复核架构和设备证书。在真实 macOS、iPhone、iPad 上验旧码、v2、Retina 与光标热点、前后台释放、主机录屏、麦克风回声与 Mac 主控手柄。云端构建通过不能代替真机。
2. **CHEN** 用支持 Y410 双解的机器重跑严格显卡用例。当前 Intel UHD 前置断言失败。补 NVIDIA 直接驱动显示输出实拍、UAC 和热点残影核验、移动网络直连回传、实体手柄 USB 和蓝牙、多设备强杀回收。
3. **设备与发布负责人** 补 Linux 三卡及合成器矩阵、低端 Android 内存与性能、签名驱动和上架授权。公共双路配额和 v2 默认日期另行确认。

若出现回归，先关闭相关原型并回到内嵌光标、单路径和 v1 分享。不要覆盖用户信任记录。若需回退代码，在单独分支提交 revert PR，保留本次基线、CI 与设备证据。
