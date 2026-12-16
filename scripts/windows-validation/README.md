# Windows 双机联调

这一包面向两台 Windows x64 电脑。使用本地编译的未签名调试程序，只测试普通用户桌面。不要用它替换常驻服务。遇到系统拦截时保留安全设置。两台电脑都需要 WebView2、Media Foundation 及 Visual C++ x64 运行库。

## 一、先在被控电脑检查显卡

完整解压到可写的本地目录，再从该目录运行以下命令。

| 命令 | 验收范围 |
| --- | --- |
| `Run-GPU.cmd --check` | 运行光标转换测试并探测硬件能力。 |
| `Run-GPU.cmd --synthetic` | 在同一个 NVIDIA D3D11 设备上生成色块并用 NVENC mode 3 编码，校验真实 HEVC IDR 和后续帧。全程使用合成画面。 |
| `Run-GPU.cmd --synthetic --y410` | 在上述编码验收后，额外尝试 NVIDIA Y410 解码及离屏颜色读回。需要 NVIDIA Y410 和 HEVC 解码组件，无需 Intel 显卡。 |
| `Run-GPU.cmd` | 先跑合成编码，再在确认提示后采集真实桌面。满足双卡条件时也跑双卡解码对比。可加 `--y410` 同时运行合成读回。 |

测真实桌面时，保持显示器开机、Windows 登录且解锁，暂停其他串流和音视频，关闭敏感窗口。确认提示后拖动一个空白记事本窗口。真实采集会短暂处理桌面和系统播放声音，检查程序不保存音视频。脚本会将已有 FastDesk 性能日志备份到本机 `Run-*` 目录。

在 `GPU-Report-Run-*.txt` 中分别看以下结果。

- `SYNTHETIC SAME-DEVICE NVENC MODE 3 VERIFIED` 对应合成色块的同卡编码。`SYNTHETIC NVIDIA Y410 READBACK VERIFIED` 对应离屏解码，报告会列出色块的 RGB 均值、误差和输出次数。两项均只覆盖合成源。
- `NVENC OUTPUT VERIFIED` 对应真实桌面采集，要求采集测试通过并实际交付 NVENC 帧。查看 `[WIN_CAPTURE]` 的 `backend`、`mode` 和关键帧数。`nvenc_cross_gpu mode=3` 验证了真实桌面的跨卡编码，`nvenc_same_gpu mode=3` 才对应真实桌面的同卡 mode 3。看到 `backend=mf` 时可继续用普通 HEVC 或 H.264 测串流。
- `[WIN_444_GATE]` 列出初始化探测状态。`mft` 表示 HEVC 解码组件，`nvidia_y410` 与 `intel_y410` 分别表示两块卡的 10 位 4:4:4 解码和视频处理支持，`nvenc_mode3` 表示编码器初始化成功。真实桌面双卡解码仍要求 `ready=1`。`SKIP` 表示该项未验收，仅支持 8 位 AYUV 也不满足 Y410 条件。

## 二、两台电脑开始串流

两台电脑连接同一可信局域网，并完整解压同一份包。退出其他 FastDesk 实例，避免复用旧版后台服务。若启动脚本提示 busy，请记录提示，勿结束陌生进程。无需管理员权限、安装虚拟屏驱动或修改端口映射。

- 被控端（NVIDIA）运行 `Start-Lab.cmd`，按 H。检查「应用设置 → 本机 → 允许连入本机」已开启，点击「复制本机连接码」。
- 主控端（另一台 Windows）运行 `Start-Lab.cmd`，按 B 做基线。仅在两台受信电脑间私下传递连接码。在主控端粘贴连接码并添加，选择被控端。若两台电脑的配置方向相反，请核对所选设备和本机名称。
- 进入桌面前先设置「物理屏」，关闭防窥、虚拟屏和 Apollo 兼容模式，选「自由绝对」及「隐藏本机指针」。先选 1920×1080、60 Hz、4:2:0、8 位、自动编码或 HEVC。首次试验可将两台屏幕缩放都调为 100%。点击「进入桌面」，确认连接提示包含 Core。黑屏时先改用 H.264 复测。
- 测完 B 后在主控端从托盘彻底退出 FastDesk，保留被控端运行。重新运行 `Start-Lab.cmd`，按 C 进入独立光标模式，选同一台设备重连。若有系统防火墙提示，仅在可信的专用网络按需允许。

脚本将测试工作区与主机配置放在当前用户的 `%APPDATA%\FastDesk-WinLab`，应用界面偏好可能沿用旧设置。串流会传输桌面、声音和输入，设备发现和中继沿用 FastDesk 配置。B 和 C 每次运行都会在解压目录生成各自的 `Cursor-client-*.txt`，H 模式无需客户端报告。请用同一个调试包中的脚本和程序。直接双击 exe 不会生成 B/C 报告。联调时勿执行应用更新，测试结束从两端托盘退出。

## 三、自动验证串流

仅在获准接收远端物理桌面时运行。H 端保持启动，Intel Iris Xe 主控端先完成 WinLab 配对，再从托盘退出本机应用。测试会在主控端读取已有配置和身份，不修改配对、不保存桌面帧、不发远程输入。为避免连错设备，脚本只接受一个已配对且受信任的 Windows 对端。

```powershell
.\Run-Stream.cmd baseline
.\Run-Stream.cmd cursor444
```

基线要求真实 HEVC 8 位 4:2:0 解码到 NV12，关闭独立光标。第二项要求协商 10 位 4:4:4 和独立形态、收到关键帧、Intel 解码到 Y410，并有原生窗口准备好可见形态。请看 `WINLAB_HELLO`、`WINLAB_RESULT` 和最终的单测通过数。主机若在窗口启动后刚更换过服务身份，请在 H 端刷新再复制连接码，使用新版 B 客户端私下重新核对和配对。身份不匹配时禁止关闭证书校验。只看测试通过清单不能代替下面的目视检查。

开发者可在仓库中单独指定测试配置，默认模式仍读取正式工作区。仅在已确认测试工作区只有一台授权主机时执行。第二个测试包含强制中继连接。

```powershell
$env:FASTDESK_TEST_WINLAB = "1"
cargo test -p fastdesk-p2p --test integration verify_live_zero_tailscale_direct_p2p -- --ignored --exact
cargo test -p fastdesk-p2p --test integration verify_live_paired_peer_p2p_and_relay -- --ignored --exact
Remove-Item Env:FASTDESK_TEST_WINLAB
```

## 四、对照观察

- 主控端移动鼠标，观察远端桌面箭头、记事本文本工字、网页链接手型和窗口边缘的缩放箭头。点击插入点并拖选文字，检查热点位置。移动到顶栏和画面外应恢复本机指针。注意双光标、残影、突然消失和拖拽粘连。
- C 模式下切到只读、迷你窗或相对模式应撤回独立光标。切回自由绝对后需关闭串流窗口再连接，重新进行能力协商。此项不验证游戏相对输入。可另测 125% 和 150% 缩放。
- 在报告开头用 `client_start report_version=1 mode=B` 或 `mode=C` 确认本轮模式。`client_ready` 表示客户端已完成启动初始化，`stream_attempt` 表示开始点击「进入桌面」后的连接流程。只有旧版 `Windows lab role=` 表头或找不到文件时，用完整新版调试包的 `Start-Lab.cmd` 重跑。若有 `client_ready` 但没有 `stream_attempt`，本轮尚未进入应用的串流连接流程。
- B 模式进入 Core 后应看到 `cursor_opt_in=disabled`、`negotiated=false` 和 `core=ready`，远端光标由视频显示。B 不应出现独立光标接收事件。
- C 模式进入 Core 后应看到 `cursor_opt_in=offered`、`negotiated=true`、`receiver=first_shape`，以及控制窗口准备的 `window=standard=1`（箭头）、`window=standard=2`（工字）、`window=standard=12`（手型）或 `window=custom`。`window=embedded` 表示等待形态或回到嵌入路径。`receiver=withdrawn` 或 `receiver=stream_cleared` 表示接收端撤回或清空。界面实际显示以目视结果为准。
- C 若出现 `cursor_opt_in=not_free_absolute`，选「自由绝对」后重新打开串流。若出现 `stream_path=compatibility`，查看前面的 `core=` 状态，检查是否开启 Apollo 兼容模式、设备配对是否有效以及两端是否使用同一调试包。`cursor_opt_in=offered` 后出现 `negotiated=false` 表示对端未协商成功。
- 反馈时请检查后提供 GPU 报告、B 和 C 两份 Cursor 报告，以及是否出现双光标、消失、热点偏移或拖拽粘连。不要发送工作区文件、连接码、密钥、Run 目录或桌面画面。
