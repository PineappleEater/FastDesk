# Track 2 移动端交接与验收

给 xuange、移动端和 Windows 设备验证者。先核对 [Track 1 的交接与兼容边界](TRACK1_HANDOFF.md) 及 [移动端回归清单](../apps/mobile/README.md)。该改动依赖 Track 1 的双端扩展协商。请先处理 [#43](https://github.com/PineappleEater/FastDesk/pull/43) 与 [#44](https://github.com/PineappleEater/FastDesk/pull/44)，或直接审阅包含完整收尾改动的超集分支 `agy/win-android-complete`。合并与发布时间由 xuange 决定。

## 12 月 18 日双态系统服务、全场景语义选字、10 ms 无线麦克风与虚拟手柄收尾

本轮在 `1ddb877`（已含 Track 1 `bc6086c`）基础上完成 Windows 双态无人值守宿主、零辅助配置语义选字与离线 OCR 兜底、10 ms 无线低延迟麦克风（含硬件 AEC 与虚拟声卡路由）、签名 `ViGEmBus` 动态虚拟手柄以及重启免重配直连的收尾工作，保持 Core v1 线协议、v1 配对码及旧端缺省回退兼容。

### Windows 完整双态部署与无损迁移

1. 在管理员 PowerShell 中运行 `scripts/windows-complete/Install-FastDeskComplete.ps1`（或解压验收包 `FastDesk-Complete-Win64-<sha>.zip` 后运行同目录 `Install-FastDeskComplete.ps1`）：

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\windows-complete\Install-FastDeskComplete.ps1
```

2. 脚本自动执行以下幂等步骤，不覆盖已有信任列表与配对身份：
   - 若本机存在先前普通用户版 `%LOCALAPPDATA%\FastDesk-User`，先完整备份再将主机身份、工作区配置迁移至 `C:\ProgramData\FastDesk`，客户端身份与 AI 助手授权迁移至当前交互用户的 `%LOCALAPPDATA%\FastDesk`。
   - 部署并校验签名虚拟显示驱动 `SudoVDA`（`SudoMaker Virtual Display Adapter`）、签名虚拟手柄总线 `ViGEmBus v1.22.0` 与虚拟音频线缆 `VB-CABLE`（同时强制恢复系统原有的物理默认扬声器与默认麦克风）。
   - 配置 4 条 Windows Defender 防火墙入站放行规则（含固定 QUIC `UDP 27995` 与本地控制回环），注册开机自启系统服务 `FastDeskService`，并以普通非提权用户令牌拉起托盘端 `fastdesk-desktop.exe --background`。
3. **系统服务与用户态 AI 权限隔离**：当 `--session-host` 以 `LocalSystem` 运行在已解锁的交互桌面会话时，`crates/sidecar/src/agent/process.rs` 通过 `WTSQueryUserToken` 获取当前控制台用户主令牌，强制校验 `TokenElevation == 0`、非服务 SID 且完整性级别低于 `High (0x3000)`，构建用户环境块并通过 `CreateProcessAsUserW` 在 Kill-On-Close Job Object 内启动 `codex.exe`（自动探测环境变量、`codex-path.txt` 及 Microsoft Store `OpenAI.Codex` 包路径）。锁屏、会话 0 或提权令牌均拒绝启动助手。
4. **整机重启后跨子网直连稳定性**：Windows 主机优先固定绑定 QUIC `UDP 27995`，桌面与移动端隧道拨号器为缓存的局域网 IP 自动补充 `:27995` 直连候选，解决校园/企业 Wi-Fi 禁用 mDNS 组播且开启 `direct_only` 时主机重启导致随机端口失效的问题。

### 12 月 18 日实机闭环验收数据

| 验收项 | 实测环境与计分口径 | 实测结果 |
| --- | --- | --- |
| 双态服务重启直连与 `SudoVDA` 手机大字屏 | 整机重启后不重配，Android 真机在 mDNS 组播隔离的校园网 `eduroam`（跨 `/16` 子网，`direct_only=true`）直连本机 `:27995`；切换 `MobileSuper`（`3200×2000 @ 200% DPI`）并测量断开至物理屏 `2880×1800` 恢复耗时 | `FastDeskService=Running (Automatic)`；手机直连成功（HUD `LAN · 10–11 ms`）；断开后物理显示拓扑 **`444 ms`** 恢复（目标 `< 3000 ms`） |
| 用户态 `Codex` AI 控机桥 | 在 `FastDeskService` 系统服务模式下由已授权手机发起 `AI 控机` 指令，通过 WMI 审计主机 `codex.exe` 进程属主令牌 | 真机闭环响应通过；`codex.exe` 运行属主为当前非提权交互用户（非 `NT AUTHORITY\SYSTEM`） |
| 语义选字（Chrome / 默认配置 VS Code / 非 UIA 自绘画布） | `2880×1800` Per-Monitor-V2 DPI 下经在线 `FastDeskService` `/v1/text-selection` 执行 `10 词 × 2 轮 = 20` 次选词 + `5` 次词间/边缘空白点击；**VS Code 不传任何辅助功能启动参数或无障碍设置**；非 UIA 自绘画布走 Tier-2 离线 `Windows.Media.Ocr` + 事务型 `Ctrl+C`（通过 `WTSQueryUserToken + ImpersonateLoggedOnUser` 解决 Windows 11 会话 LUID 剪贴板隔离，配合 `SendMessageTimeoutW` 同步栅栏逐轮检验独立剪贴板哨兵恢复率） | **Chrome**：选词 **`20/20`**，空白拒绝 **`5/5`**<br>**默认配置 VS Code**：选词 **`20/20`**，空白拒绝 **`5/5`**<br>**非 UIA 自绘画布**：选词 **`20/20`**，编辑器原生框选 **`20/20`**，空白拒绝 **`5/5`**，用户剪贴板无损恢复 **`20/20`** |
| 无线 `10 ms` Opus 麦克风 + 硬件 AEC + `VB-Cable` 路由 | Android 真机 `48 kHz` 单声道 `10 ms`（`480` samples，`LOW_LATENCY_10MS`）Opus 编码，高通 DSP `AcousticEchoCanceler` + `350 ms` 静音源自动切 `MIC` 回退；Windows 端 `IAudioClient3`（`MMCSS Pro Audio`）懒加载路由至 `CABLE Input (VB-Audio Virtual Cable)` | 校园无线 Wi-Fi 下主机接收 `301` 包、连续解码 **`294` 帧**（7 包在途环形窗口，**有效解码覆盖率 `100.0%`，`0` 丢包**）；稳态主机缓冲延迟 **`21.88 – 35.85 ms`**（中位数 **`30.44 ms < 40 ms`**）；顶部红色 `● 麦克风` 隐私指示同步显示，点击静音 `< 0.9 s` 释放采集与 DSP |
| `ViGEmBus` 动态虚拟手柄闭环 | 签名 `ViGEmBus v1.22.0` 内核驱动 + 系统 `xinput1_4.dll`（`XInputGetState` / `XInputSetState`）闭环回读 | `xinput_slot=0` 挂载 **`252.95 ms`**，摇杆/扳机/按键向量 **`4/4`** 一致，双向震动回传 **`0xA0A0 / 0x5050`** 一致，归零拔出耗时 **`32.37 ms`**（`< 100 ms`） |
| 跨机 NVIDIA GPU → Intel Iris Xe 串流 | 本机 `FastDeskService` 保持在线的同时，以独立客户端身份直连已配对 NVIDIA GPU 主机，实测 `baseline`（`NV12`）与 `cursor444`（`10-bit 4:4:4 Y410` + 独立光标） | `baseline` 解码 **`4/4`** 帧 `NV12`；`cursor444` 解码 **`17/17`** 帧 `Y410` 且 `cursor_window_prepared=true` |

### 留给 xuange 的合入与补测清单

1. **Apple 平台真机签收**：在真实 macOS、iPhone、iPad 上复核扫码、辅助功能/录屏权限、Retina 坐标、前后台切换、麦克风回声与 Mac 主控手柄，并用正式 Apple 证书签名打包。
2. **硬件与隐私边界说明**：本轮重启后 `Weixin.exe` 驻留托盘且无独立收藏笔记窗口，按隐私红线未触碰任何个人聊天会话，其同类无 UIA 文本控件由已实测 `20/20`（含 `20/20` 剪贴板恢复）的 Tier-2 `Windows.Media.Ocr + 事务型 Ctrl+C` 通道覆盖；同机双显卡（`Intel + NVIDIA` 同机箱跨适配器拷贝）需在具备双显卡的 Windows 机器上单独补跑 `verify_win_intel_igpu_encode_and_444_decode`。

## 12 月 17 日用户主机与手机联调

当前组合包含 Track 1 的 `bc6086c`。以下为后续实测，后文保留了早期的失败、模拟环境与原始口径。请先合入 [#43](https://github.com/PineappleEater/FastDesk/pull/43)，再看 [#44](https://github.com/PineappleEater/FastDesk/pull/44) 的[增量](https://github.com/PineappleEater/FastDesk/compare/codex/next-gen...codex/track2-mobile)。合并和发布由 xuange 决定。

### Windows 安装与恢复

1. 在普通 Windows 用户会话准备依赖和原生构建环境。在 `apps/desktop` 执行 `npm ci`、`npm run build`，回到仓库根目录构建两个 Windows 程序。以下示例使用默认 Cargo 输出路径，若自定义过 `CARGO_TARGET_DIR`，请将安装命令的路径改为同一构建的 `release` 目录。

```powershell
cargo build --release -p fastdesk-desktop -p fastdesk-sidecar
powershell.exe -NoProfile -File .\scripts\windows-user\Install-FastDeskUser.ps1 -BuildDirectory .\target\release -BuildId (git rev-parse --short HEAD) -StartMenu -Desktop
```

2. 从「FastDesk User」快捷方式启动。启动器核对两个文件的哈希，查找本机安装的 Codex。可以在安装时用 `-CodexPath` 指定另一个可信的 `codex.exe` 绝对路径。CLI 需要可用的登录状态。若未检测到程序，仍可用串流和本地 MCP。请使用普通用户权限。本次没有注册系统服务、安装驱动、改变防火墙或授予开机自启。
3. 全新配置默认不开启远程访问。启用「允许连入本机」，等待本机就绪。若其他服务占用 27995，先确认其归属，程序会拒绝接管。点「扫码配对新设备」，手机通过 FastDesk 扫描本机二维码。二维码含工作区凭据，不能上传到工单。手机选择「原屏连接」，核对旁人可见提示。普通用户主机仅通过 Core 提供串流，控制桥留在 127.0.0.1，远程通过经工作区认证的原有隧道访问。此模式不提供锁屏解锁、系统更新或旧媒体服务。
4. 在手机串流菜单打开「AI 助手授权」，只复制手机公开 ID。在电脑设置的「手机 AI 助手」中选择 Codex 或 MCP，填入公开 ID，选「按任务」或「逐步」，保存后手机断开重连。按任务模式通过手机原生卡一次授权当前计划，任务内不逐工具询问。触屏可接管。Codex 会将指令和引用文本交给该 CLI 使用的服务，避免引用个人信息、密钥和未授权内容。任务规划禁用 shell、多代理与网页搜索。实际工具仍经过主机本地校验。终端检查需要本机显式设置可信项目和 Cargo 路径，详见下方 D6 说明。
5. 标准 MCP 客户端使用安装脚本打印的 stdio 配置，启动同一目录内的 `fastdesk-sidecar.exe --mcp`，设置进程变量 `FASTDESK_USER_HOST=1`。没有新增公网管理口。工作区认证、手机身份、能力协商和当前主连接同时成立才会开启助手。关闭助手或重新保存授权都会使旧会话在下次校验时失效。修改输入前重新核对窗口与焦点。同一编辑框内的文字变化仍需要人工检查。
6. 点 X 是收起到托盘。彻底退出请用托盘「退出 FastDesk」。升级前先退出再安装新版本。回滚可用原版本的启动脚本。程序位于 `%LOCALAPPDATA%\Programs\FastDesk-User`，配置和两个独立身份位于 `%LOCALAPPDATA%\FastDesk-User`。不要把该目录提交到仓库。用户模式与系统服务、WinLab 分离。保留配置可继续使用原配对。

### 现场证据

- 手机沿用哈希匹配的 Android ARM64 调试包 `88FE967D`。操作者用相机扫描桌面应用生成的 v1 码。Windows 为独立的当前用户主机，启用局域网发现、仅直连。首次连接助手关闭，绑定当前手机并重连后可用。使用真实桌面和真实 Core 会话，ADB 只负责测试操作与观测，串流时无 ADB 反向转发。
- 在专用编辑器中运行 `cargo test --offline --locked` 先复现 1 项失败。手机双击并拖动末端手柄，Windows 回读选区 18 个字符，引用为 `assert_eq!(1+1, 3)`。输入 `fix`，主机 Sidecar 直接调用 Codex CLI。手机收到把预期值改为 2 的计划，经一次原生任务授权，主机实际输入 `assert_eq!(1 + 1, 2)`。专用编辑器仅允许预期修复并通过内容变化回调保存。随后由验证脚本分别执行离线锁定依赖的 Cargo 检查与测试，均通过。此次模型计划只含一次输入，未让模型运行测试。
- 原连接撤销授权后再次发送 `fix`，手机收到「连接已结束」。关闭桌面进程两次均确认对应 Sidecar 随之退出。带转发标记和有效令牌的暂停、恢复请求实测均返回 403。此测试使用嵌入桌面前端的本地调试构建，授权使用与设置界面相同的本地存储接口，未覆盖设置页全部按钮。
- 最后安装的当前用户 Windows Release 已核对两个可执行文件的 SHA-256、快捷方式指向、本地监听进程与主机就绪状态。手机保留原配对重连。局域网串流中，手机双击隔离 VS Code 窗口的 `juniper`，手机显示双端点和操作条，Windows UI Automation 回读恰为该词。后续窗口切换，前台检查停止测试。此处手机只有 1 个完整样本，勿与原生探针合计。
- 组合提交在 Windows 完整工作区三轮各 293 通过、0 失败、13 忽略，独立移动 Rust 开启 `-D warnings` 后三轮各 99 通过、0 失败、0 忽略。桌面 `npm ci` 与 `npm run build` 通过，Vite 有大分块警告。ARM64 主程序重新验证了签名、16 KB 对齐、JNI 和设备上包的哈希。
- 独立复跑 4 个默认忽略的用例，NVIDIA 测试主机的直连和强制中继、公共中继与发现服务、GitHub 发布源均通过。应用往返 5 次为 8.24–17.47 ms。结果不计入工作区汇总。未重测中继视频。
- WinLab 自动建连的基线串流两次在本地端点初始化超时。同一已配对主机使用局域网地址后，基线 NV12 4/4、独立光标 Y410 17/17 解码，独立光标窗口已准备好。自动路径另有一轮 Y410 17/17。Intel 本机 MF 编解码复跑成功，解码 22 帧。就绪探针正常退出并明确报告缺少本地 NVIDIA Y410 与 NVENC 模式 3。需要同机双显卡的 `verify_win_intel_igpu_encode_and_444_decode` 实际运行后在前置检查失败。两机串流无法代替这项测试。
- Android JVM 强制重跑 21/21。API 35 模拟器合跑两次启动失败，首次系统记录启动超时。分开复跑原生桥和控件各 3/3，均正常退出。独立 Android 麦克风探针及 Windows 接收器的结果见 [T1-5](research/results/t1-5/report.md)。语音源回退和播放调度已在探针验证，仍缺无线端到端延迟、真实声学回声消除及签名驱动，普通 APK 不能充当 Windows 系统麦克风。

### 原生选字新结果

VS Code 专用纯文本配置启用 `editor.accessibilitySupport = "on"`、`editor.editContext = true` 和 `editor.renderRichScreenReaderContent = true`，启动时使用 `--force-renderer-accessibility --enable-features=UiaProvider`。在前台窗口及其有焦点的编辑控件内，按可见范围几何定位字符，再由 UI Automation 扩展到单词。实际选区、返回词及触点矩形同时吻合才计入。两行各 10/10，清除选区后回读为空。专用窗口中核对了真实高亮，见[第一行](../scripts/windows-validation/selection-evidence/vscode-row1-selection.png)与[第二行](../scripts/windows-validation/selection-evidence/vscode-row2-selection.png)。结果限定于该配置和固定文本，尚不能推断所有默认设置、文件和扩展都达到 95%。

复测使用 [隔离启动脚本](../scripts/windows-validation/Start-SelectionFixture.ps1)。例如在 Windows 仓库根目录运行以下命令，分别在两次启动中聚焦指定行。请关闭专用实例后再切换行号，避免两个窗口覆盖同一个触点。

```powershell
.\scripts\windows-validation\Start-SelectionFixture.ps1 -Application VSCode -EditorLine 1
.\scripts\windows-validation\Start-SelectionFixture.ps1 -Application VSCode -EditorLine 2
.\scripts\windows-validation\Start-SelectionFixture.ps1 -Application Chrome
```

微信独立收藏笔记中，焦点是 1×2 像素的输入控件。首次空白笔记写入接口返回成功，回读未见测试词。后来由操作者输入 `cobalt`，该控件仍未回读正文。对独立笔记画面的核对证明合成文字确实显示，两个可见触点都没有回读到预期词。测试后核对高亮范围、清理合成内容，并复核只剩空笔记提示。未向联系人发消息。无法验证实际选区时不返回成功，不自动复制正文，不把剪贴板内容当成选区。旧实现误把 `U+FFFC` 对象占位符当成单词。最新代码排除纯对象和零宽占位符，空笔记 4 个触点均返回 `NoTarget` 和 0 字节，见[空白复核](../scripts/windows-validation/selection-evidence/weixin-note-cleared.png)。这只是误报回归，微信正文选字仍未达标。Chrome 独立窗口重跑 20/20，词间空白 5/5 均没有误选，中文、法语、清空与尾柄扩展各通过一例。

### 交给 xuange 的检查项

- 请复核 macOS 主机、主控和 iOS/iPadOS 真机的扫码、权限、断线重连、Retina 坐标、键盘和选区，特别关注窗口切换以及触碰后停止执行。macOS 首期仅作为手柄主控端。云端构建通过不代表真机验收。
- 保留 v1 默认、旧扫码和协商回退。保留 D3 的 SYSVAD WaveRT、WinUHid 和微软签名路线。审核时请区分普通用户安装与系统服务安装。本 PR 没有签发驱动或生产签名证书。
- 后续现场任务包括微信不同版本编辑器的可访问性、VS Code 默认配置、移动端手柄拖拽与触觉、真实输入法和显示拓扑、语音入口与触屏接管时延。NVIDIA 独立显示输出与多显卡组合、实体手柄与音频设备见 [Track 1 交接](TRACK1_HANDOFF.md)。

## 早期原屏与输入复测

本轮已合入 Track 1 `671ed18`，Windows 工作区 289 通过、0 失败、13 忽略，独立移动 Rust 开启 `-D warnings` 后 99 通过、0 失败、0 忽略。Android JVM 21/21、API 35 模拟器仪器测试 6/6。实体 Android 17 已覆盖安装调试包 `88FE967D`（本地 SHA-256 前缀），签名、16 KB 对齐、ARM64 JNI 和设备上 APK 哈希均已核对。同一手机上独立运行移动 Rust 库测试 98/98、v1 兼容向量 1/1。

### 真机结果与复测步骤

1. 使用隔离工作区，在设备卡点「原屏连接」并确认当前物理屏对旁人可见。该选项只对本次 Core 连接有效，要求 H.264 8 位 4:2:0、720p/30、最高 8 Mbps，不请求虚拟屏、隐私黑幕或 DPI 调整。若此前留下虚拟屏或配置备份，Windows 可能先恢复物理拓扑。退出后常规连接仍按原设置启动。
2. 在无其他业务窗口的普通用户桌面打开专用测试编辑器。示例 Rust 项目先运行 `cargo test --offline --locked`，确认 `assert_eq!(1+1, 3)` 报错。编辑器把预期值放在一个可编辑的 RichTextBox 中，仅当收到正确的单字符替换时保存该测试。确认触点在编辑器内，手机双击数字、点「问 AI」并发起修复。检查 MCP 收到的引用与实际选区相同。
3. 两轮都从失败开始。手机授权本次任务后，主机上的真实 Codex CLI 仅分析由引用数字和固定测试上下文组成的题目。测试客户端只接受返回值 `2`，通过标准 MCP `type_text` 和 Windows SendInput 写入，编辑器的文本变化回调保存。回读源文件确认只改了这一位，再通过 MCP 执行 `cargo check` 和 `cargo test`。两轮均成功，手机显示缩放、雷达和回执。第二轮在先前失败的字形右半边重试成功，输入后旧手柄和操作条消失。任务完成后无法再读取。
4. 下一次任务不继承引用。再次授权后跟焦成功，单指碰屏显示「已交回控制」，主机取任务和旧任务跟焦均遭拒绝。尚未测量触碰到主机停止的毫秒数。关闭测试主机并撤销其临时凭据后，手机上的临时桌面不可再连接，换回真实工作区请使用其有效配对码。

另测完整断言。手机双击 `assert`，编辑器初始选区为 6 字符。右侧手柄扩展到 `assert_eq!(1+1, 3)` 共 18 字符，引用卡及 MCP 读回完全一致。主机将整条合成断言交给真实 Codex CLI 分析，校验其数字答复后用 `type_text` 分两批输入正确断言。专用编辑器只接受预期修复并保存。第一次测试先失败，输入后回读源文件仅数字变动，检查和单测均通过，手机收到回执，任务结束后不能再取。模型输出、目标进程和测试项目均有限制。以上 AI 联调用 `67F4D063`，最终包另修了触控板回调。

**覆盖边界**　上述手机使用 USB 转发的加密 QUIC，Windows 使用普通用户隔离测试进程装配真实 Core 主机、实时桌面编码、原生选区与助手模块，MCP 使用 Sidecar 可执行文件。引导配对时曾用示例画面。用例限制编辑对象和返回值，未覆盖系统服务部署或任意应用自动修改。独立的 Wi-Fi 麦克风、NVIDIA 直连和强制中继见 [Track 1](TRACK1_HANDOFF.md) 和 [#43](https://github.com/PineappleEater/FastDesk/pull/43)。

### 早期 Windows 真实应用选字基线

原生 UI Automation 探针在专用窗口中按十个英文词各测两次。样本为 `cobalt juniper orbit maple falcon linen amber larch river prism`。点位归属、返回词和实际选区都正确才计成功。每个应用独立计数。下表的原生探针和后面的手机样本分开统计。

| 环境 | 结果 | 下一步 |
| --- | --- | --- |
| Chrome 159 独立配置、本地页面 | 20/20 精确，5/5 词间空白未误选。清除、中文、法语重音词和尾柄扩选各过一例。 | 手机复测见下节。继续测复杂网页及两端拖拽。 |
| VS Code 1.148 独立配置、纯文本 | 0/20。即使启用屏幕阅读器优化，真实可见点仍无可用 TextPattern。焦点控件可读正文，无法按点准确映射。 | 保留鼠标手动选取，禁止根据隐藏控件或其他窗口猜词。需编辑器提供可靠坐标映射后重测。 |
| 微信 | 未取得隔离的测试会话，未读取私人消息。 | 在专用测试账号的合成文本上独立统计。 |

T2-4 的三应用各 ≥95% 尚未达标。新逻辑会去除词边空白，遇到落在字形后的插入点只在同一控件向前试一个字符，仍要求一段可见文字矩形实际覆盖触点。

### 在 Chrome 复测三个入口

1. 先在 Windows 独立浏览器配置中打开[本地测试页](../scripts/windows-validation/selection.html)，全屏显示并确认没有弹窗挡住文字。不要使用个人聊天或真实代码作为样本。测试页只把精确命中的词序号追加到本页标题，刷新即重置，不上传信息。
2. 按从左到右、从上到下顺序给十个词编号 0 到 9。先按行测试，再按列测试。每次点空白清选区，直接双击下个词。测试微操垫时先在屏幕单击定位，再双击垫面或左键。每个入口使用同一序列 `01234567890246813579`。记录失败次数，确认手机手柄、选区位置与浏览器高亮。标题只记录精确命中，分母按实际尝试次数计算，不能仅凭标题判断无漏选。
3. 初次装包 `67F4D063` 时屏幕和左键均为 20/20，垫面为 0/20。触控板在建立连接前就已创建，局部函数引用可能在重组后保留旧连接状态。改为由当前回调转发手势，另加“先显示后连接”的仪器测试。
4. 最终包 `88FE967D` 使用仓库中的页面和同一组触点。Android 实机经 HID 自动化，依次通过垫面 20/20、屏幕 20/20、左键 20/20。Chrome 实际选区事件记录的 60 个序号与预定顺序逐一吻合。这是固定页面的精确选词率，未量化拖动抖动、触觉和端到端时延。

### 本轮保护措施

- MCP 排队时绑定当时的窗口与焦点，展示动作时不再重新绑定。分段输入前、鼠标移动前后重新核验，Windows 发送不完整时返回错误。系统核验与输入之间仍有极短的竞争窗口，同一控件内的内容变化也无法仅靠窗口句柄识别。
- 手机进入助手时只撤掉本地选区操作条、丢弃排队中的旧操作并忽略迟到响应，保留主机真实选区。引用成功送达后清空，串流代次切换时重置引用、聊天与待确认状态。正在主机执行的操作仍依赖接管与会话终止机制。

## 早期测试记录

早期测试基于 Track 1 `4ecc123` 和移动端 `b1f8d02`，组合提交 `b6e6b2b`。合并前后 Windows 工作区各 287 通过、0 失败、13 忽略，独立移动 Rust 在 `-D warnings` 下各 99 通过、0 失败、0 忽略。Android JVM 17/17，API 35 模拟器仪器测试 5/5。Android 调试包经签名、16 KB 对齐和 ARM64 原生库校验，已在实体手机覆盖安装并核对安装包 SHA-256 前缀 `DA7BA0B0`。该值指本次本地构建，不要求 CI 重建产物字节一致。

| 范围 | 本轮实测 | 边界 |
| --- | --- | --- |
| 原生串流和输入 | 手机运行完整 APK，经 USB 转发加密 QUIC 连接 Windows 测试主机。重连后画面恢复，两轮从会话菜单退出，进程未重启。调节微操垫、选窗与单窗缩放在前一修复包上验证。 | 视频为原生解码的 H.264 示例画面。配对用隔离工作区，未启用真实云发现。独立 NVIDIA 双机视频测试见 [Track 1](TRACK1_HANDOFF.md)。 |
| 选区和键盘 | 双击显示双端点及“问 AI”，点空白取消且不弹键盘。手动打开键盘后微操垫收起，英文草稿换行，点击发送产生一次文本请求。发送前后各两次空框退格，主机分别收到四个按键事件。 | 只记录输入事件种类。未在办公应用中核实最终文字和退格效果。主机窗口与选区来自固定测试响应。Windows 真实文本框复测命中了非测试窗口，归属检查阻止了读取。后续真实应用测量见上表。 |
| AI 执行 | 在手机选中 `assert_eq!(1+1, 3)` 后点“问 AI”，原生授权卡允许本次任务，标准 MCP 进程收到一致的引用。真实 Codex CLI 仅接收合成题目并返回数字 2。测试程序在隔离 Rust 项目复现失败，校验并替换这一个数字。MCP 发起的 `cargo check` 和 `cargo test` 均成功，手机显示跟焦、雷达和完成回执。 | 在普通用户环境调用主机处理逻辑，窗口和视频为测试替身。未授权模型直接修改工作区，未运行通用远程命令。隔离项目已还原。产品没有内置通用写文件工具，此轮不能证明任意应用自动编辑。 |
| 失效与接管 | 完成后再次取任务失败。另起任务触屏，手机显示已交回控制。恢复需要新的授权，获准后跟焦成功。再次触屏后，MCP 无法再取任务，旧任务号跟焦也失败。 | 不以截图或排队成功作为执行成功证据。未测物理触屏至主机停止的毫秒数。 |

### 兼容性和回退

- 视频表面重建时，请求关键帧由移动共享运行时调度。原版本在实体手机上两次中止，回归测试在无 Tokio 上下文的线程复现，修复后通过。
- 扫码和深链按工作区隔离设备、解锁凭据与信任令牌。重配同一端点替换旧地址。旧版没有逐设备工作区归属，迁移时将旧记录留在升级前保存的工作区。切换后请检查设备列表，再核对解锁凭据是否匹配。
- 扫码端不持有主机 HTTP 凭据。窗口、选区、命中查询与显示协商绑定当前已认证隧道，断开后旧句柄失效。普通 HTTP 仍要求令牌。显示回包还需匹配当前串流代次。单测覆盖重拨后旧请求拒绝和新请求成功，未新增握手字段或修改 v1 码。
- Android 失去前台时停止助手续租，暂停未确认时保持阻断。停止测试先触屏接管、断开连接，再撤销主机进程授权。若出现兼容问题，先停用助手并退回原屏，保留原工作区和 v1 扫码。请勿卸载或清空应用数据来处理切换问题。

**分工**　CHEN 继续核验真实虚拟显示的 3 秒恢复、120 Hz 跟手与马达、两种中文输入法、三应用各 ≥95% 选字、语音定位和真实业务窗口的跟焦与接管。xuange 负责 macOS 及 iOS/iPadOS 真机、AX 权限、前后台切换和旧版扫码。签名驱动、显卡与外设矩阵见 Track 1。

## 使用与复测

| 任务 | 操作与预期 | 还需设备验收 |
| --- | --- | --- |
| T2-1 大字屏 | 连上新版电脑后切换原屏、大字屏、单窗。拖动微操垫改变剩余高度，旋转横屏。新主机先按视口计算偶数尺寸和 200% 或 225% 缩放，再由当前主串流申请虚拟目标。物理屏回退使用已有显示控制。 | 小米 15 与 iPhone 竖屏对照浏览器和 VS Code，不截断、不出现左右黑边。断开前后保存显示拓扑，计时确认在 3 秒内恢复。重建虚拟屏可能导致窗口重排，锁屏或驱动异常可能延迟恢复。 |
| T2-2 精密垫 | 顶部调高，左右键分区，长按左键锁拖。双指多窗选择，松手切入单窗，返回键退回。单窗内双指先经过 10 个逻辑单位再锁定切窗或滚轮。 | 高刷新率下实测跟手、抖动和触觉反馈。覆盖触控取消、锁拖时开弹窗、旋转、系统中断和主辅屏切换。 |
| T2-3 键盘 | 远端单击只定位。手动打开键盘，检查微操垫和次要控件收起。回车换行，独立发送。空输入框连续退格，拼音选词期间不重复删除。 | 用两种真实中文键盘检查中英文混输、组合中取消、外接键盘、刘海和底部安全区及关闭后镜头还原。 |
| T2-4 选字 | 依次从屏幕、左键和垫面双击选词。拖动两端，核对放大镜、剪切、复制、全选及引用。窗口提升仅在明确选窗时请求。 | VS Code、浏览器、微信分别统计成功次数和总次数，要求每种至少 95%。控件未开放可访问性时保留手动操作。Mac 需系统辅助功能与屏幕录制授权。 |
| T2-5 助手 | 顶栏聊天、选中文字引用、定位后语音。先分析，用户开始后才执行。核对缩略画面、跟焦、雷达和触屏接管。 | 用隔离项目从引用错误到修复并运行测试。覆盖未授权设备、屏幕或窗口改变、暂停与允许同时到达、过期确认、切换连接和前后台。未验收前保持默认关闭。 |

## 在其他隔离测试主机上用环境变量启用助手

上面的 Windows 用户安装使用设置页和本地授权记录。以下环境变量方式适用于原有独立 Sidecar。

1. 手机在会话菜单中主动创建助手身份并复制**公开授权 ID**。默认不生成。密钥由 Android Keystore 加密保管或由 iOS 本机钥匙串保管。不要发送私钥、工作区、配对链接或令牌。
2. 在电脑普通用户的交互会话中，将当前进程环境变量 `FASTDESK_AGENT_PEER` 设为该公开 ID，重启新版 Sidecar 并让手机重新连接。只在双方握手声明支持、身份匹配的主连接上启用，附属屏和恢复的旧连接没有继承权限。请使用主显示器。Windows SYSTEM、服务账户、提权进程和无法确认权限的环境会拒绝开启。默认后台服务如果使用 SYSTEM，需要另行部署普通用户进程，不要提升助手权限。
3. 从下列接入模式选一种。按本轮 D6 选择，用普通用户在启动前给主机进程设置 `FASTDESK_AGENT_REVIEW=task`，一次授权覆盖当前任务内的全部工具，无需逐次批准。仅对信任的测试项目和助手启用。未设置或值无效时保留逐项确认。手机只发任务、引用和位置，操作及模型调用在电脑上发起。第三方助手可以按用户配置使用外部模型，勿向其提供秘密、个人文件或未经授权的内容。
4. 如需执行项目检查，给当前进程另外设置 `FASTDESK_AGENT_PROJECT` 指向专用 Rust 项目根目录，`FASTDESK_AGENT_CARGO` 指向可信 Cargo 的绝对路径。仅接受 `cargo test` 和 `cargo check`，固定附加 `--offline --locked`。运行测试和构建脚本会执行项目代码。没有通用远程命令行入口。
5. 停止时触屏接管或取消会话，清除上述进程变量并重启。不要关闭系统安装、录音或桌面授权保护。手机仅主动使用语音时请求权限。

### D6 按任务授权

手机点击开始后，先显示原生授权卡。已知计划按点击、输入和两种项目检查分别显示次数，纯查询计划不需要授权卡。MCP 客户端会在开始后动态决定后续步骤，因此卡片预先列出可多次使用的范围。点击可能发出消息或触发删除，输入可能覆盖当前选区，项目检查会执行项目代码。只在接受这些风险时选择允许。操作类型和命令白名单由主机验证，模型、引用的文本或手机都无法扩大范围。

授权卡 30 秒过期。允许后，同一任务内无需逐工具回到手机。保持手机前台联机，触屏暂停、取消、换任务或换连接均撤销授权。恢复须重新开始，外部助手要重新取任务号，暂停前已排队的外部操作不再执行。新的敏感操作仍要核对目标窗口和输入焦点。任务授权不修改系统权限，已完成的操作不会自动撤销。

### 标准 MCP stdio

在本机受信任的 MCP 客户端中将命令设为本次构建的 `fastdesk-sidecar`，参数数组为 `["--mcp"]`。使用和桌面进程相同的配置。标准输入输出使用换行分隔的 JSON-RPC。握手后先调用 `phone_task`，从手机已开始的任务获取 `task`。此后工具的 `arguments` 必须包含该值。任务改变后重新获取。可用工具如下。

| 工具 | 输入与行为 |
| --- | --- |
| `get_screen`、`list_windows` | 单次预览或可见窗口列表。预览只返回给本地工具，实时视频仍由原生管线呈现。 |
| `ui_tree`、`click` | 流中归一化的 `x, y`。控件查询返回局部角色和边界。单击纳入授权范围。 |
| `type_text` | `text`。向当前输入目标注入，可能覆盖选区，纳入授权范围。 |
| `run_terminal` | 仅上述两条项目检查，纳入授权范围。 |
| `emit_focus_roi` | `x, y, w, h, step_label`。跟焦与控件读取自动执行。 |
| `finish_task` | `message` 回传最终答复。 |

返回 `queued` 表示已获任务授权并排队，`queued_for_phone_review` 表示需等待逐项确认。先用 `phone_task` 检查上一动作状态。不要把排队算作成功。外部连接复用已认证的 Core QUIC 会话，主机本地 MCP 桥仅允许直接回环并验证凭据。没有公开监听的无认证工具服务。

### 本机 Coding Agent CLI

将 `FASTDESK_AGENT_CLI` 设为本机 Codex 或 Claude Code 原生程序绝对路径，或设为名为 `fastdesk-planner` 的可信本地适配器。适配器从 stdin 读取任务，stdout 只返回一份 JSON，内容为自然语言 `message` 和可选的 `steps` 数组，每项有 `name` 与 `arguments`。最多 12 步。只接入返回计划的程序，避免让外部模型自行执行。没有设置此变量时使用 MCP 模式，不会默认调用收费模型。

所有正常查询和镜头工具自动通过。依据[开发指导第二节](DEVELOPMENT_GUIDE_NEXT_GEN.md)，高风险动作必须经过原生确认卡。在按任务授权模式下，该卡片在任务启动时集中显示。手机停止轮询超过 3 秒后会暂停执行，主动触屏走独立优先通道。Windows 使用 Job 回收子进程，macOS 使用进程组。独立脱离进程组的程序仍需单独核验。

## 构建与兼容性

- 准备依赖与桌面前端后，Windows 运行 `cargo test --workspace --exclude fastdesk-render-mac --no-fail-fast`。移动端切至 `apps/mobile/rust-core`，设置 `RUSTFLAGS=-D warnings` 并运行 `cargo test --all-targets`。
- Android 按 [构建指引](../apps/mobile/README.md) 先构建 Rust JNI，再运行 `gradle :app:testDebugUnitTest :app:assembleDebug :app:assembleDebugAndroidTest`。逐 ABI 检查 APK 中的核心库。CI 覆盖 arm64-v8a 和 x86_64。用专用设备执行 `connectedDebugAndroidTest`，避免在个人配置上操作。
- iOS 先生成静态库再运行 XcodeGen 和无签名构建。请 xuange 用真机检查上表，并核对输入切换、后台断流和权限拒绝。不要用云端编译替代实机结论。
- 旧客户端继续使用原有握手与配对格式。两端都支持 `supports_agent_focus` 才启用助手。普通 HTTP 接口仅提供已认证的窗口、选区和显示协商。旧服务缺少接口时保留原屏与手动操作。
