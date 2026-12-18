# T1-4 Linux 主控端原型

本轮按[开发指南](../../../DEVELOPMENT_GUIDE_NEXT_GEN.md)交付共享库 CI、Linux 快捷键、剪贴板和可运行的原生串流原型。D5 已确认，原型和正式版都把工具栏画在串流窗口的同一 GPU 表面上。Windows、macOS 沿用现有实现。本轮沿用 Core v1、旧握手、扫码格式和工作区 KDF 版本策略，未增加协议字段、消息或数据报。

## 两个入口

- [Linux 控制台配置](../../../../apps/desktop/src-tauri/tauri.linux.conf.json) 只创建不透明主窗，覆盖默认窗口列表，不创建独立透明的 `orb`。Linux 打包目标为 deb、AppImage、rpm。控制台的设备列表和设置与原生播放原型分开，现有 Tauri 串流按钮尚未绑定这个原型。
- [原生控制器](../../../../crates/render-linux/examples/linux_controller.rs) 用 `winit` 建窗。连接模式直接连接已配对的 Core 主机。窗口显示之前不读取工作区或发起连接。通过解码和导入探测后才按本地工作区的版本派生密钥，固定已存主机的端点身份，使用已有的 Core 认证。只请求物理显示器，禁用隐私幕、虚拟显示器和中继。默认使用临时客户端身份。启用了主机白名单时，可从仅本人可读的 32 字节客户端身份文件载入已授权的身份。程序不创建新配对、不启动被控服务，不把密钥作为命令行参数。
- 运行时将远端音频包和剪贴板包从队列取出。这个示例没有启用音频播放和跨机剪贴板同步。主窗和辅助窗分别使用 T0-2 的 `NativeStreamHandle` 和 `NativeAuxStreamHandle`。当前命令行入口只连接主屏。扩展显示器的会话管理、控制中心、画面滤镜、主题与迷你窗仍待产品集成。

## 本地复跑

在 Ubuntu 24.04 仓库根目录使用稳定版 Rust。共享依赖只执行 `bash scripts/setup-deps.sh --check`，独立的新检出先运行 `bash scripts/setup-deps.sh`。具体 apt 清单和全部 14 个包见 [rust-linux-check](../../../../.github/workflows/ci.yml)。使用 Xvfb 覆盖 X11 剪贴板和 EGL 测试，避免写入用户桌面剪贴板。

```bash
bash crates/render-linux/native/test.sh
cargo check --all-targets -p fastdesk-render-linux
xvfb-run -a env -u WAYLAND_DISPLAY LIBGL_ALWAYS_SOFTWARE=1 FASTDESK_TEST_X11_CLIPBOARD=1 \
  cargo test -p fastdesk-render-linux -p fastdesk-input-map -p fastdesk-clipboard -- --test-threads=1
cargo build --profile test -p fastdesk-render-linux --example linux_controller
xvfb-run -a env -u WAYLAND_DISPLAY LIBGL_ALWAYS_SOFTWARE=1 \
  timeout 30s target/debug/examples/linux_controller --smoke
```

在真实桌面启动时去掉 Xvfb 和强制软件渲染的环境变量。`--smoke` 不需要凭据和网络，窗口必须能完成首次绘制，硬件不可用时会报告能力门控。以下变量分别指向本地配置文件、已配对主机的端点 ID 和该主机可直达的 Core IP 与端口。不要使用网页控制端口。

```bash
target/debug/examples/linux_controller "$WORKSPACE_FILE" "$PAIRED_ENDPOINT_ID" "$CORE_ADDRESS"
# 如需使用主机白名单中的客户端身份
target/debug/examples/linux_controller "$WORKSPACE_FILE" "$PAIRED_ENDPOINT_ID" "$CORE_ADDRESS" \
  --identity "$CLIENT_IDENTITY_FILE"
```

## 设计与已修复的问题

1. 调研表的 11 个共享包之后增加了 `workspace-kdf` 和 `render-api`。Linux CI 显式列出这 13 个包和 `render-linux`。单独的 `linux-console` 任务检查前端构建和 Debian 控制台包。
2. [快捷键](../../../../crates/input-map/src/lib.rs)在 Linux 到 macOS 的办公模式下将常用 Ctrl 组合转换成 Cmd，保留显式 Ctrl+Super 和非办公键。直通模式可保留终端 Ctrl+C。Linux 到 Windows 保持修饰键原样。默认保护本机 Alt+Tab 与 Alt+Shift+Tab。窗口按物理键记录转发决定，重复和抬起沿用按下时的决定。使用 `HeldInput` 在失焦、遮挡、切换、进入工具栏、只读和关闭时释放输入。回调允许重入，释放和关闭通知按队列顺序投递。
3. [剪贴板](../../../../crates/clipboard/src/lib.rs)仅在 Linux 启用 arboard 的 `wayland-data-control`。原生后端依赖桌面支持的 ext/wlr 数据控制协议，初始化失败时可能回退 XWayland。没有任一后端时向调用方返回错误。为防止写入函数返回时失去 X11 选区，在进程内保留最后一次成功写入的句柄。Linux 尚未提供低开销变化序号，仍依赖内容轮询。纯 Wayland 剪贴板和进程退出后的持久性尚待实测。
4. [解码与导出](../../../../crates/render-linux/native/decoder.c)仅接受 FFmpeg 硬件帧。默认 VA-API 路径检查解码配置、可用表面和 PRIME 导出，再用当前 EGL 上下文试导入。只有 H.264 可用时才允许建立会话，HEVC、10 位和 4:4:4 逐级开放。缺少 4:4:4 时沿用 `StreamSpec::clamp_to_decoder_caps` 降级。禁止把无法呈现的格式声明给主机。
5. 可用 `FASTDESK_LINUX_DECODER=nvdec` 显式选择实验性 NVIDIA 路径。需要构建时的 `ffnvcodec` 头文件，运行时的 `cuvidGetDecoderCaps`、匹配的硬件表面、直接映射到 DRM PRIME 和 EGL 导入都要成功。当前不声明 NVDEC 的平面 4:4:4。若驱动或 FFmpeg 不能直接映射则拒绝连接，不进行软件解码或 CPU 搬运。不同后端的能力不能合并。
6. [窗口与 GPU 绘制](../../../../crates/render-linux/native/present.c)支持 X11、Wayland 下 EGL/GLES 3。识别 NV12、P010、Y410、XV30 和 P410。显式线性布局可用分平面采样与 BT.709 全幅或限幅转换，其他布局依赖 EGL 驱动导入。采样结束前保留解码表面与文件描述符，原型用 `glFinish` 保证生命周期，实际吞吐和显示输出位深仍取决于硬件。视频不进入 WebView。38 个逻辑像素高的工具栏随缩放调整，右侧依次提供只读、全屏和关闭。
7. 压缩视频队列同时限制为 6 帧和 24 MiB，积压时放弃受影响的预测链并请求新关键帧。接收端按物理像素把指针映射到等比缩放的画面。相对锁定通过 winit 请求，由合成器决定是否允许。

## 实测与边界

| 2026-12-16 实测范围 | 结果 |
| --- | --- |
| Ubuntu 24.04 WSL2，全部 14 个包 | `cargo check --all-targets` 通过。两轮测试每轮 185 通过、0 失败、3 忽略，含 Xvfb 下剪贴板写后读取。3 项在线用例依赖公共中继或已配对设备。 |
| Ubuntu 原生 C 与 EGL | 编译开启 `-Wall -Wextra -Werror`。解码器描述符、生命周期和模拟能力测试通过，含 ASan 与 UBSan 检查。Xvfb 上两个 X11 窗口依次绘制、拒绝无效描述符并逐一关闭通过。 |
| 完整控制器启动 | Xvfb/X11 和 WSLg Wayland 使用 Mesa 软件渲染，均完成原生窗口和 GPU 顶栏的首帧绘制，`--smoke` 正常退出。无可用 VA 媒体驱动，两个环境都报告 H.264 解码条件不满足。没有向任何真实主机发起连接。 |
| Windows 工作区 | 最后一轮 225 通过、0 失败、8 忽略。按 Windows CI 排除 `fastdesk-render-mac`。 |
| 独立移动端工作区 | Windows `RUSTFLAGS="-D warnings" cargo test --all-targets` 62 通过、0 失败、0 忽略。 |
| Android 17 真机 | ARM64 NDK r28b、API 26。ADB 在首轮输出 48 项通过后中断。重连后按文件校验值清理旧程序，完整复测 62 通过、0 失败、0 忽略，用时 154.92 秒。手机临时程序及日志已移除。 |
| 桌面前端与静态检查 | `npm ci` 和 `npm run build` 通过，Vite 仍有大于 500 kB 的主包提示。新增 Rust 文件与快捷键映射的格式检查通过。剪贴板库文件的 13 处历史格式差异与基线一致。CI YAML、Shell 语法及 `git diff --check` 通过。 |

Linux 首次全目标检查发现关闭通知和串流分支重复借用同一个接收器。第二次检查发现另一处异步发送持有读取锁，不能跨线程。两处均改为等待一次关闭通知，重查通过。现有 Linux Sidecar 包仍有未使用代码和不可达语句警告，Windows OpenSSL 链接时仍会提示缺少部分调试符号。未改动这些无关代码。

Windows 前两轮工作区各为 224 通过、1 失败、8 忽略。两轮原生桌面采集测试均在检查时报告 `Reattaching`，未收到编码帧。相同二进制单独运行时 Intel HEVC 输出 1 帧且为 IDR。没有修改超时、断言或忽略列表。第三轮在大部分编译任务结束后完整执行，采集测试和全套测试均通过。前两轮失败的具体原因未确定。

以上为开发机结果。GitHub Actions 的控制台打包和各平台自动检查按 PR 对应提交分别核对。工作区已有的在线或硬件忽略项均不计作通过。

跨设备与正式发布依赖见[验收待办](../../../TRACK1_VALIDATION.md)。
