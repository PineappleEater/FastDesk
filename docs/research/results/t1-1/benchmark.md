# T1-1 工作区 KDF v2 基准

测试使用独立 Release 程序直接调用产品共用的 `derive_master`。输入为固定的合成工作区口令。计时涵盖 Argon2id v0x13、64 字节 master、Argon2 工作内存和 master 的清零、三个 BLAKE3 v2 派生以及命名空间的十六进制编码。[基准源码](../../../../tools/kdf-bench/src/main.rs) · [共用 Argon2id 实现](../../../../crates/workspace-kdf/src/argon.rs)

## 实测记录

- Windows 11 x64（10.0.26100），Intel Core i5-1340P（12 核、16 线程），系统报告可用物理内存约 15.75 GiB，平衡电源方案，接电。2026-12-16 13:21 至 13:23（UTC+8）采集。采集前后 CPU 总负载快照分别为 83% 和 100%，编译器进程分别为 6 个和 4 个。480 次计时派生全部一致。Windows 延迟反映了这次存在后台编译的运行条件。[Windows CSV](windows-x64.csv)
- Windows 同一设备于 13:43:48 至 13:44:25（UTC+8）在编译结束后复测。采集前后 CPU 负载快照为 39% 和 16%，均无 rustc 进程。480 次计时派生全部一致。两次 Windows 结果分开列出，避免将不同负载下的样本混在一起。[Windows 复测 CSV](windows-repeat.csv)
- Android 17（API 37）ARM64 实体机，Xiaomi 24129PN74C，SM8750，内核报告可用物理内存约 10.86 GiB（`MemTotal`）。2026-12-16 13:18（UTC+8）完成采集。手机处于唤醒状态，系统报告 AC 供电，电量 42%，测试前后电池温度分别为 34.3 °C 和 34.0 °C。480 次计时派生全部一致，退出后确认临时二进制已清理。[Android CSV](android-arm64.csv)

`32 MiB/t3/p1` 的实测数据如下。双并发的单次百分位统计两条派生各自的耗时，批次 P95 统计两条都完成的时间。

| 平台 | 同时派生数 | 单次 P50（ms） | 单次 P95（ms） | 批次 P95（ms） | 进程峰值 RSS（KiB） |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows 编译中 | 1 | 157.679 | 186.583 | 186.583 | 36,432 |
| Windows 编译中 | 2 | 182.136 | 270.192 | 277.930 | 69,316 |
| Windows 复测 | 1 | 68.231 | 75.124 | 75.124 | 36,456 |
| Windows 复测 | 2 | 89.499 | 119.418 | 121.664 | 69,332 |
| Android | 1 | 58.174 | 62.293 | 62.293 | 34,820 |
| Android | 2 | 62.819 | 76.723 | 79.660 | 67,708 |

## 测量口径

- 四档为 `19 MiB/t2/p1`、`32 MiB/t3/p1`、`64 MiB/t2/p1`、`64 MiB/t3/p2`。每档的单派生和双并发各启动一个独立进程。每个进程先推导一次参考结果，预热 3 轮，再计时 40 轮。每轮矩阵共有 8 个进程及 480 次计时派生。
- 双并发时两个线程从同一个屏障出发，每个线程独立分配 Argon2 工作内存。`lanes` 是 Argon2 参数，`workers` 是同时派生的数量。`p50_ms` 和 `p95_ms` 取所有计时派生的单次用时。`batch_p50_ms` 和 `batch_p95_ms` 取每轮从最早派生开始到最晚派生完成的时间。百分位按最近秩法计算（先排序，再取第 `ceil(n × p)` 项）。
- 计时使用 `Instant`，范围从派生开始到三个派生值生成。进程启动、屏障等待、线程创建、结果比对和派生结果的销毁发生在计时范围外。每次派生都比对三项结果，`failures` 统计计时轮中的错误或不一致项。基准遇到预热错误或任一计时失败会返回非零状态，矩阵脚本会停止。
- `baseline_peak_rss_kib` 记录参考派生前的进程峰值，`peak_rss_kib` 记录跑完全程后的进程峰值。Windows 使用 `PeakWorkingSetSize`（从字节换算为 KiB），Android 使用 `/proc/self/status` 的 `VmHWM`（以 KiB 记录）。这是进程生命周期峰值，涵盖启动、预热和计时轮。双并发的两份 Argon2 工作内存计入同一个进程峰值。
- 采集针对 ADB shell 进程和独立 Windows 可执行文件。启动时间、应用已有的内存占用、UI 调度、缓存命中、iOS 和低端 Android 仍需在各自环境验证。

## 复跑

在仓库根目录打开 PowerShell。Windows 复测用 MSVC Rust 工具链。Android 额外需要 AArch64 Rust target、Android NDK r28b 和可连接真机的 ADB。本轮使用 Rust 1.100.1、Argon2 0.5.3 和 BLAKE3 1.8.9。Android 使用 NDK Clang 19.0.0（13324770），最低链接 API 为 24。独立 `Cargo.lock` 固定依赖。

```powershell
$bench = '.git/t1-qa/bench'
New-Item -ItemType Directory -Force $bench | Out-Null
# 如使用本 checkout 的隔离 Rust 工具链，先运行 . .git/p0-local/activate.ps1
$env:CARGO_TARGET_DIR = (Resolve-Path $bench).Path + '/target'
$env:CARGO_BUILD_JOBS = '2'
$manifest = 'tools/kdf-bench/Cargo.toml'
cargo build --release --locked --manifest-path $manifest --target x86_64-pc-windows-msvc
if ($LASTEXITCODE) { throw 'Windows build failed' }
./tools/kdf-bench/run-matrix.ps1 `
    -Binary "$env:CARGO_TARGET_DIR/x86_64-pc-windows-msvc/release/fastdesk-kdf-bench.exe" `
    -ReportPath "$bench/windows-x64.csv"
```

```powershell
rustup target add aarch64-linux-android
$ndk = (Resolve-Path '.git/p1-local/android-ndk-r28b').Path # 或实际 NDK 目录
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = `
    Join-Path $ndk 'toolchains/llvm/prebuilt/windows-x86_64/bin/clang.exe'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS = '-C link-arg=--target=aarch64-linux-android24'
cargo build --release --locked --manifest-path $manifest --target aarch64-linux-android
if ($LASTEXITCODE) { throw 'Android build failed' }
./tools/kdf-bench/run-matrix.ps1 `
    -Binary "$env:CARGO_TARGET_DIR/aarch64-linux-android/release/fastdesk-kdf-bench" `
    -Adb adb -ReportPath "$bench/android-arm64.csv"
```

多设备连接时可传 `-Serial`。脚本把临时可执行文件推送到 `/data/local/tmp/` 并在结束时删除。用 `-Rounds 1` 可快速检查流程，默认值 `40` 用于采集基准。可以直接调用二进制，例如 `fastdesk-kdf-bench 32-3-1 2 40`，以新进程重测指定组合。`--header` 输出该进程 CSV 的表头。
