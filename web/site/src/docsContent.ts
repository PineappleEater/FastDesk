import type { Lang } from "./i18n";

export type DocsSectionId =
  | "quickstart"
  | "display-modes"
  | "input-mobile"
  | "architecture"
  | "compatibility"
  | "compare"
  | "security"
  | "relay"
  | "faq";

export type PlatformId = "mac" | "windows" | "ios" | "android";
export type RelayTabId = "script" | "binary" | "firewall" | "ops";
export type FaqCategory = "all" | "network" | "display" | "platform";

export interface DocsCalloutData {
  tone: "info" | "tip" | "warn";
  title: string;
  body: string;
}

export interface DocsPlatformGuide {
  id: PlatformId;
  label: string;
  artifact: string;
  artifactHref: string;
  secondaryArtifact?: string;
  requirements: string;
  checklist: string[];
  code?: {
    title: string;
    content: string;
  };
  callout: DocsCalloutData;
}

export interface DocsRelayTab {
  id: RelayTabId;
  label: string;
  summary: string;
  codeTitle?: string;
  code?: string;
  bullets: string[];
  callout?: DocsCalloutData;
}

export interface DocsFaqItem {
  id: string;
  category: Exclude<FaqCategory, "all">;
  q: string;
  a: string;
  commandTitle?: string;
  command?: string;
}

export interface DocsContent {
  metaBadges: string[];
  searchPlaceholder: string;
  searchHint: string;
  searchNoResults: string;
  tocGroups: {
    groupTitle: string;
    items: { id: DocsSectionId; label: string }[];
  }[];
  sidebarLinksTitle: string;
  externalLinks: { label: string; href: string }[];
  copyLabel: string;
  copiedLabel: string;

  quickstart: {
    eyebrow: string;
    heading: string;
    lead: string;
    steps: { num: string; title: string; desc: string }[];
    platformHeading: string;
    platforms: DocsPlatformGuide[];
  };

  displayModes: {
    eyebrow: string;
    heading: string;
    lead: string;
    cards: { tag: string; title: string; desc: string; specs: string[] }[];
    presetTableTitle: string;
    presetHeaders: [string, string, string, string];
    presetRows: [string, string, string, string][];
    callout: DocsCalloutData;
  };

  inputMobile: {
    eyebrow: string;
    heading: string;
    lead: string;
    matrixHeaders: [string, string, string];
    matrixRows: [string, string, string][];
    sessionShortcutsTitle: string;
    sessionShortcuts: { keys: string[]; desc: string }[];
    mobileTitle: string;
    mobileModes: { title: string; badge: string; desc: string }[];
  };

  architecture: {
    eyebrow: string;
    dualPlaneTitle: string;
    dualPlaneLead: string;
    dualPlaneHeaders: [string, string, string];
    dualPlaneRows: [string, string, string][];
    routesTitle: string;
    routes: { order: string; title: string; rtt: string; detail: string }[];
  };

  compatibility: {
    eyebrow: string;
    heading: string;
    lead: string;
    matrixHeaders: [string, string, string];
    matrixRows: {
      platform: string;
      status: string;
      tone: "verified" | "auto" | "relay";
      detail: string;
    }[];
    benchTitle: string;
    benchLead: string;
    benchHeaders: [string, string, string, string, string];
    benchRows: [string, string, string, string, string][];
    benchNote: DocsCalloutData;
  };

  compare: {
    eyebrow: string;
  };

  security: {
    eyebrow: string;
    heading: string;
    lead: string;
    kdfSteps: { step: string; detail: string }[];
    portsTitle: string;
    portsHeaders: [string, string, string, string];
    portsRows: [string, string, string, string][];
    labNote: string;
    masterLabel: string;
    namespaceLabel: string;
    authLabel: string;
    relayDisclosure: DocsCalloutData;
  };

  relay: {
    eyebrow: string;
    heading: string;
    lead: string;
    specs: { label: string; value: string }[];
    tabs: DocsRelayTab[];
  };

  faq: {
    eyebrow: string;
    heading: string;
    lead: string;
    categories: { id: FaqCategory; label: string }[];
    items: DocsFaqItem[];
  };

  footerCard: {
    title: string;
    desc: string;
    primaryCta: string;
    links: { label: string; href: string }[];
  };
}

export const DOCS_CONTENT: Record<Lang, DocsContent> = {
  zh: {
    metaBadges: ["v0.2.10", "FastDesk Core 120Hz", "GPL-3.0 开源"],
    searchPlaceholder: "搜索安装权限、超级屏、4:4:4、快捷键或端口 3340...",
    searchHint: "/",
    searchNoResults: "未找到匹配条目，可尝试输入 macOS、SudoVDA、4:4:4、3340 或快捷键。",
    tocGroups: [
      {
        groupTitle: "开始使用",
        items: [
          { id: "quickstart", label: "安装与权限配置" },
          { id: "display-modes", label: "超级屏与专业编码" },
          { id: "input-mobile", label: "快捷键与移动端" },
        ],
      },
      {
        groupTitle: "架构与实测",
        items: [
          { id: "architecture", label: "双平面与零拷贝" },
          { id: "compatibility", label: "硬件矩阵与基准" },
          { id: "compare", label: "与 RustDesk 等对比" },
        ],
      },
      {
        groupTitle: "安全与运维",
        items: [
          { id: "security", label: "零知识加密与协议" },
          { id: "relay", label: "自建私有盲中继" },
          { id: "faq", label: "故障排查与 FAQ" },
        ],
      },
    ],
    sidebarLinksTitle: "仓库一手资料",
    externalLinks: [
      { label: "GitHub Releases", href: "https://github.com/PineappleEater/FastDesk/releases/latest" },
      { label: "ARCHITECTURE.md", href: "https://github.com/PineappleEater/FastDesk/blob/main/docs/ARCHITECTURE.md" },
      { label: "PROBE_RESULTS.md", href: "https://github.com/PineappleEater/FastDesk/blob/main/docs/PROBE_RESULTS.md" },
      { label: "CHANGELOG.md", href: "https://github.com/PineappleEater/FastDesk/blob/main/CHANGELOG.md" },
    ],
    copyLabel: "复制",
    copiedLabel: "已复制",

    quickstart: {
      eyebrow: "QUICK START",
      heading: "安装、授权与三步配对",
      lead: "桌面安装包内置控制端、被控端与 Sidecar 后台服务，装好同一份客户端即可双向互控；移动端负责遥控桌面。",
      steps: [
        {
          num: "01",
          title: "安装桌面端或移动端",
          desc: "macOS 与 Windows 直接运行统一安装包，无需额外部署 Sunshine 或 Apollo；手机端直接作为主控发起连接。",
        },
        {
          num: "02",
          title: "125-bit 口令与公钥配对",
          desc: "首次启动在本地生成 XXXXX-XXXXX-XXXXX-XXXXX-XXXXX 口令，扫码或粘贴 fastdesk://join?data=... 即可同步房间与 Ed25519 指纹。",
        },
        {
          num: "03",
          title: "直连建立 120Hz 会话",
          desc: "自动按 LAN mDNS → 跨子网 → iroh QUIC 打洞探测最短路径，握手同时探测双端硬解能力并输出 120Hz 画面。",
        },
      ],
      platformHeading: "分平台安装与首次授权指南",
      platforms: [
        {
          id: "mac",
          label: "macOS",
          artifact: "FastDesk-macOS-arm64.dmg",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg",
          requirements: "macOS 13+ · Apple Silicon 推荐（内置静态 OpenSSL / Opus，零 Homebrew 依赖）",
          checklist: [
            "将 FastDesk.app 拖入「应用程序」后首次打开，若系统提示来自未识别开发者，前往「系统设置 → 隐私与安全性」底部点击「仍要打开」，或执行下方隔离属性清理命令。",
            "作为被控端使用时，必须在「系统设置 → 隐私与安全性」中同时勾选「屏幕录制」与「辅助功能」，以便 ScreenCaptureKit 采集与 CGEventPost 键鼠注入正常工作。",
            "macOS 端 FastDesk Core 直接运行在签名应用进程内，装完即可被控，无需再独立安装或配置后台串流服务。",
          ],
          code: {
            title: "macOS 终端清理隔离属性（可选）",
            content: "xattr -cr /Applications/FastDesk.app",
          },
          callout: {
            tone: "info",
            title: "关于 Apple Silicon 与 Intel Mac 差异",
            body: "Apple Silicon（M 系列）支持完整 HEVC 10-bit 4:4:4 Full Range 零拷贝硬件编解码；Intel Mac 会依据 VTIsHardwareDecodeSupported 自动安全协商为 HEVC 4:2:0 或 H.264，避免黑屏。",
          },
        },
        {
          id: "windows",
          label: "Windows",
          artifact: "FastDesk-Setup-x64.exe",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe",
          secondaryArtifact: "FastDesk-Windows-x64.zip（便携免安装版）",
          requirements: "Windows 10 / 11 x64 · 推荐支持 DXGI 与 D3D11VA 的 NVIDIA / Intel / AMD GPU",
          checklist: [
            "推荐运行 FastDesk-Setup-x64.exe：安装程序会自动注册窗口化主程序、无黑框 Session 0 后台服务（FastDeskService / Sidecar :27995）以及 SudoVDA 高刷虚拟显示驱动。",
            "支持无外接显示器或合盖笔记本工作站：连接时自动匹配控制端分辨率与 120Hz 刷新率（超级屏模式），断开后自动恢复原有物理显示器拓扑。",
            "如需在锁屏状态直接解锁桌面，可在工作区安全设置中开启本地加密的 Win11 免密解锁凭据，系统通过 Session 0 服务在 ~0.7 秒内完成安全输入。",
          ],
          callout: {
            tone: "tip",
            title: "便携版 (.zip) 使用注意",
            body: "FastDesk-Windows-x64.zip 适合仅作为控制端临时运行；若希望将该机器作为被控端使用完整虚拟屏、物理防窥与锁屏解锁，请使用 FastDesk-Setup-x64.exe 或先执行内置引导脚本。",
          },
        },
        {
          id: "ios",
          label: "iOS / iPadOS",
          artifact: "FastDesk-iOS.ipa",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa",
          requirements: "iOS / iPadOS 16+ · SwiftUI + AVSampleBufferDisplayLayer 原生硬解",
          checklist: [
            "目前发布的测试包为未签名 FastDesk-iOS.ipa，可使用免费 Apple ID 配合 Sideloadly、AltStore 或 SideStore 侧载安装，或直接用 Xcode 编译 apps/mobile/ios 工程安装。",
            "首次打开后点击右上角扫码加入桌面端工作区（fastdesk://join?data=...），授权相机权限即可识别配对二维码。",
            "已针对 iPhone 竖屏（上半区高刷画面 + 底部触控板/键盘区）、iPhone 横屏和 iPad Pro 比例专门适配顶部浮动胶囊条与安全区。",
          ],
          callout: {
            tone: "info",
            title: "许可与源码编译",
            body: "FastDesk 仓库根目录包含 LICENSE-EXCEPTIONS.md，为遵循 GPL-3.0 的 iOS App Store 分发提供合规例外；侧载后仅需每 7 天用 SideStore 无线续签一次证书。",
          },
        },
        {
          id: "android",
          label: "Android",
          artifact: "FastDesk-Android-universal.apk",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk",
          requirements: "Android 8.0+ (minSdk 26 · arm64-v8a & x86_64) · MediaCodec 硬解",
          checklist: [
            "安装包同时内置独立编译的 Rust P2P 内核（arm64-v8a / x86_64）与 Android MediaCodec 原生视频解码管线，支持扫码加入加密工作区。",
            "允许「安装未知来源应用」即可安装；在局域网或校园网下将自动触发直连，仅跨严格防火墙时走加密中继。",
            "远控会话中可通过底部交互栏随时呼出虚拟键盘、快捷组合键（Esc / Ctrl+Shift+Esc / Alt 等）或切换精准触控板鼠标。",
          ],
          callout: {
            tone: "warn",
            title: "调试签名提示",
            body: "当前 CI 自动发布的 APK 使用统一调试签名构建；未来切换到正式发布签名时，需先卸载旧版本再覆盖安装（工作区密钥导出备份后可一键恢复）。",
          },
        },
      ],
    },

    displayModes: {
      eyebrow: "DISPLAY & CODEC",
      heading: "超级屏、多屏与专业编码规则",
      lead: "从单人合盖写代码到多显示器混编剪辑，控制中心支持不重连实时热切换全部显示与编码参数。",
      cards: [
        {
          tag: "默认推荐",
          title: "超级屏（Super Screen）与自动恢复",
          desc: "Windows 被控端基于 SudoVDA 驱动按控制端窗口与笔记本物理分辨率自适应生成一块 120Hz 超级屏，并自动熄灭物理显示器。控制结束或断开后自动还原原有显示器布局。",
          specs: ["<3 s 模式切换", "自带防窥熄屏", "120Hz 任意比例"],
        },
        {
          tag: "物理屏模式",
          title: "物理屏直出与 <5 ms 隐私盾牌",
          desc: "切换到被控端真实物理显示器后，可随时点击顶栏隐私盾牌或快捷键一键拉起 WDA_EXCLUDEFROMCAPTURE 物理黑屏遮罩——主机屏幕即时变黑，远端画面保持清晰可见。",
          specs: ["<5 ms 遮罩响应", "互锁防死锁保护", "可独立恢复显示"],
        },
        {
          tag: "多显示器",
          title: "顶栏 <10 ms 切屏、双窗口与逐屏开关",
          desc: "自动枚举主机全部物理与虚拟显示器（含未启用屏幕）。顶栏 Tab 热切换零断连，也可弹出独立副屏原生窗口（检测到副屏时自动贴靠到本机第二块屏幕），还能在控制中心逐屏启用/禁用（含最后一块屏防误关保护）。",
          specs: ["<10 ms 切屏", "双窗口零重复音频", "支持混合 DPI 对齐"],
        },
        {
          tag: "零重启调节",
          title: "专业编码规则（Pro Encoding Rules）",
          desc: "可在设置或会话控制中心展开专业规则，随时切换编码器、色深/色度采样、Full/Limited 色彩范围、交错 XOR-FEC 保护强度与静止降帧（VFR），即时生效无需重连。",
          specs: ["HEVC / H.264 / AV1", "10-bit 4:4:4 Full", "动态码率与 VFR"],
        },
      ],
      presetTableTitle: "常用场景推荐参数",
      presetHeaders: ["使用场景", "显示模式", "推荐编码 / 色度", "建议开启选项"],
      presetRows: [
        ["写代码 / 深色 IDE / 读中文文档", "超级屏 · 本机缩放", "HEVC 10-bit 4:4:4 · Full Range", "120Hz + 高码率优先（红字无色边）"],
        ["公共办公区 / 实验室物理屏接管", "物理屏", "HEVC 10-bit 4:4:4", "顶栏「隐私盾牌」黑屏防窥"],
        ["双屏并排对比源码与调试终端", "主窗口 + 独立副屏窗口", "HEVC 10-bit 4:4:4", "开启双窗口；副屏音频自动静默防回声"],
        ["高铁热点 / 弱网抖动环境", "超级屏 · 适度降分辨率", "HEVC 4:2:0 + 强档 XOR-FEC", "开启静止降帧 VFR 与拥塞自适应 ABR"],
      ],
      callout: {
        tone: "info",
        title: "混合双显卡笔记本物理屏高刷优化",
        body: "针对核显接屏幕、独显做编码的 Optimus 双显卡笔记本（PCIe Gen1 x8 带宽受限场景），v0.2.10 引入了单 Pass 打包 24-bit RGB + 3 槽位 STAGING DMA 管线，在关闭不必要冗余帧上传后，2560×1600 10-bit 4:4:4 物理屏实测推流由 ~39 fps 提升至 111+ fps。",
      },
    },

    inputMobile: {
      eyebrow: "INPUT & MOBILE",
      heading: "2×2 跨系统快捷键与移动端操控",
      lead: "既保留办公快捷键的肌肉记忆，又绝不劫持终端程序员依赖的物理 Ctrl 组合键；手机与平板默认触摸直控。",
      matrixHeaders: ["控制方向", "核心映射规则", "本地保护与直通"],
      matrixRows: [
        [
          "macOS → Windows",
          "左侧 Cmd + A/B/C/F/I/K/L/N/O/P/R/S/T/V/W/X/Y/Z 共 18 个常用办公组合自动映射为 Windows Ctrl；同时物理 Ctrl 键原样透传，终端下 Ctrl+C / Ctrl+D / Ctrl+Z 不会被误截获。",
          "默认本地保留 Cmd+Q / Cmd+H（防误退桌面端）与 Cmd+Tab；可在控制中心切换直通模式。",
        ],
        [
          "Windows → macOS",
          "Windows Ctrl + 同组 18 个办公快捷键自动映射为 macOS Cmd；物理 Alt 映射为 macOS Option。",
          "默认本地保留 Alt+Tab 切窗；开启应用切换转发或直通模式后可将系统切换键送达远端。",
        ],
        [
          "同系统（Mac↔Mac / Win↔Win）",
          "保持原生键位一一透传，不改写修饰键，仅在默认办公模式下保留防误退本地保护。",
          "需要远端全键盘拦截（如嵌套远程或全屏游戏）时，一键开启 Passthrough 原始透传。",
        ],
      ],
      sessionShortcutsTitle: "会话高频快捷键与窗口手势",
      sessionShortcuts: [
        { keys: ["⌃⌘1..9", "Ctrl+Alt+1..9"], desc: "在多个物理或虚拟显示器 Tab 间 <10 ms 热切换，不断开音视频流" },
        { keys: ["顶栏固定按钮"], desc: "切换边框透明悬浮条「常驻固定」或「全屏触顶自动滑出」（零闪烁响应）" },
        { keys: ["520×340 迷你窗"], desc: "缩小至迷你观测模式时自动收起繁杂控件并隐藏 HUD，单点一键恢复" },
        { keys: ["右键副屏 Tab"], desc: "将第二块远端屏幕拆分为独立原生 OS 窗口，拖拽至本地副屏双屏办公" },
      ],
      mobileTitle: "移动端三大交互模式",
      mobileModes: [
        {
          title: "触摸直达（默认）",
          badge: "1:1 坐标映射",
          desc: "画面默认铺满视口，手指轻触任何窗口、关闭按钮或代码行直接触发对应绝对坐标点击，不占多余屏幕空间。",
        },
        {
          title: "精准触控板与拖拽锁",
          badge: "适合小按钮点选",
          desc: "展开底部触控板区后可单指相对滑动指针，下方配有独立左键、右键与「拖拽锁定」按钮，轻松框选文本或拖动窗口标题栏。",
        },
        {
          title: "虚拟键盘与组合键条",
          badge: "随时展开 / 收起",
          desc: "顶部快捷修饰键条常驻 Ctrl / Alt / Win / Esc / Shift 与一键呼出任务管理器，适配 iPhone 竖横屏与 iPad Pro 分辨率。",
        },
      ],
    },

    architecture: {
      eyebrow: "ARCHITECTURE",
      dualPlaneTitle: "双平面隔离与多路径直连架构",
      dualPlaneLead: "视频帧全程驻留在操作系统原生 GPU 解码与交换链中，永远不经过浏览器内核（WebView）或 JS 内存拷贝。",
      dualPlaneHeaders: ["架构平面", "核心职责", "技术实现与进程边界"],
      dualPlaneRows: [
        [
          "媒体数据平面（Media Plane）",
          "120Hz HEVC/H.264/AV1 视频、Opus 音频与高频率键鼠二进制输入流",
          "默认采用 FastDesk Core（fastdesk/core/1）单路认证 iroh QUIC：Windows (DXGI → NVENC / MF + 打包 RGB24 DMA) 与 macOS (ScreenCaptureKit → VideoToolbox) 编码，客户端零拷贝送入 AVSampleBufferDisplayLayer / D3D11VA Y410 → DXGI SwapChain，内置交错 XOR-FEC 与抖动自适应 ABR；保留 Apollo/Moonlight 作为一键兼容回落（供移动端与特定旧环境）。",
        ],
        [
          "控制与工作区平面（Control Plane）",
          "设备发现、P2P 握手、虚拟屏与防窥遮罩、混合 DPI 缩放、剪贴板、文件传输与自更新",
          "Tauri v2 + React 渲染设备控制台与 38pt 透明子窗口顶栏（仅随窗口移动，不干扰 GPU 帧率），通过加密 QUIC BiStream 访问被控端无窗口后台守护进程 Sidecar（:27995）。",
        ],
      ],
      routesTitle: "四级并发路径探测（连接时自动竞速）",
      routes: [
        { order: "01", title: "LAN mDNS 局域网", rtt: "~1 ms", detail: "同内网加密信标即时发现，音视频与文件直接跑满内网物理链路。" },
        { order: "02", title: "跨子网 + VPN 旁路", rtt: "2–5 ms", detail: "启用物理网卡直连旁路（net_bypass），校内/多网卡直通，避免流量被全局代理兜圈。" },
        { order: "03", title: "iroh QUIC P2P 打洞", rtt: "10–30 ms", detail: "跨运营商并发探测并建立端到端 QUIC 隧道，支持会话中检测到更优直连路由后热升级。" },
        { order: "04", title: "加密盲中继兜底", rtt: "按中继节点", detail: "仅双向对称 NAT 打洞失败时接管，可一键切换至你自建的个人 Linux VPS。" },
      ],
    },

    compatibility: {
      eyebrow: "COMPATIBILITY & BENCHMARKS",
      heading: "硬件兼容矩阵与实测编码基准",
      lead: "会话握手时通过 LocalDecoderCaps 自动探测双端硬件解码能力，明确区分实机实验室验证与标准 API 回落能力。",
      matrixHeaders: ["平台与角色", "验证状态", "编解码、显存管线与显示细节"],
      matrixRows: [
        {
          platform: "Windows 11 被控端（NVIDIA RTX）",
          status: "实验室实机验证",
          tone: "verified",
          detail: "原生 DXGI → NVENC 零拷贝（same_gpu 120Hz）与打包 RGB24 3-slot STAGING DMA（混合双显卡本 111+ fps）；SudoVDA 单超级屏、<5 ms WDA_EXCLUDEFROMCAPTURE 防窥、逐屏开关、多屏 Tab/双窗口、~0.7s Win11 锁屏解锁。",
        },
        {
          platform: "Windows 10/11 被控端（Intel 核显 / AMD）",
          status: "Intel 实机验证 / AMD 回落",
          tone: "verified",
          detail: "自动调用 MediaFoundation 硬件 HEVC/H.264 编码器与实时 ICodecAPI 码率控制（已在 Intel Core Ultra Xe-LPG 核显 VEN_8086 实机通过）。",
        },
        {
          platform: "macOS 被控端（Apple Silicon, macOS 13+）",
          status: "实验室实机验证",
          tone: "verified",
          detail: "内置进程内 ScreenCaptureKit → VideoToolbox，支持 BT.709 Full-Range HEVC 10-bit 4:4:4 / 4:2:0 / H.264 与多显示器采集；需屏幕录制与辅助功能授权。",
        },
        {
          platform: "macOS 控制端（Apple Silicon / Intel）",
          status: "M 系列验证 / Intel 自动协商",
          tone: "auto",
          detail: "Apple Silicon 通过 VideoToolbox → AVSampleBufferDisplayLayer 零拷贝解码 120Hz 10-bit 4:4:4 并支持独立副屏窗；Intel Mac 自动安全协商至 4:2:0 或 H.264。",
        },
        {
          platform: "Windows 控制端（x64）",
          status: "RTX + Intel 核显实机验证",
          tone: "verified",
          detail: "MediaFoundation D3D11VA → DXGI SwapChain，真 10-bit 4:4:4 Full-Range（DXGI_FORMAT_Y410）实测解码仅 1.0 ms/f（RTX 5090）与 4.7 ms/f（Intel Core Ultra），旧显卡自动回落 P010 / NV12。",
        },
        {
          platform: "iOS / iPadOS & Android 控制端",
          status: "编译与移动核心验证",
          tone: "verified",
          detail: "共享 Rust P2P 核心 + AVSampleBufferDisplayLayer / MediaCodec 原生硬解，经内置兼容路径高速拉流。",
        },
        {
          platform: "Linux VPS（x86_64）",
          status: "仅私有盲中继",
          tone: "relay",
          detail: "提供独立静态/轻量化 fastdesk-server 二进制（端口 :3340 Relay + :3341 Rendezvous）；Linux 桌面端/被控端暂未支持。",
        },
      ],
      benchTitle: "ffprobe 逐帧实测硬件微基准（2026-12-06）",
      benchLead: "输入源为 ScreenCaptureKit 32BGRA IOSurface（零 CPU 色彩转换，80 Mbps 目标码率），每条输出码流均经 ffprobe 校验像素格式与色彩范围。",
      benchHeaders: ["编码档位与分辨率", "ffprobe 实测码流", "编码耗时 / 吞吐", "单核 CPU", "本地与跨平台解码"],
      benchRows: [
        ["HEVC Main44410 · 2560×1600 (低延迟 LL)", "yuv444p10le · Full (pc) · bt709", "11.01 ms（110.4 fps）", "3.4%", "VT 6.98 ms · Win D3D11VA/NVDEC ✓"],
        ["HEVC Main44410 · 2560×1600 (标准 RC)", "yuv444p10le · tv", "157.5 fps", "5.5%", "VT 4.50 ms · Win D3D11VA ✓"],
        ["HEVC Main44410 · 3024×1964 (低延迟 LL)", "yuv444p10le · Full (pc) · bt709", "15.25 ms（76.9 fps）", "—", "VT 10.80 ms"],
        ["HEVC Main444 8-bit · 2560×1600 (LL)", "在 Apple Silicon 上被悄然降级为 4:2:0 tv*", "12.24 ms（83.5 fps）", "2.7%", "已验证（色度降至 4:2:0）"],
      ],
      benchNote: {
        tone: "info",
        title: "为什么 FastDesk 默认锁定 10-bit 4:4:4（Main44410）而不是 8-bit 4:4:4？",
        body: "*实测发现：当 Apple Silicon 开启低延迟码控（EnableLowLatencyRateControl = YES）时，8-bit 4:4:4 与 10-bit 4:2:2 虽返回成功但会悄悄退化为 4:2:0 Limited Range，导致红字发虚与灰阶发白。仅 HEVC_Main44410_AutoLevel 真正锁定 4:4:4 与 Full Range，且在 Windows RTX/Intel Core Ultra 上零警告硬解通过。",
      },
    },

    compare: {
      eyebrow: "COMPARISON",
    },

    security: {
      eyebrow: "SECURITY & PROTOCOL",
      heading: "零知识工作区密码学与协议规范",
      lead: "FastDesk 把身份鉴权从网络传输中彻底剥离：没有任何中心账号库，中继节点也无法看见明文设备名、房间口令或任何画面数据。",
      kdfSteps: [
        {
          step: "1. 本地 125-bit 随机口令",
          detail: "本机熵源生成 25 位 Base32 口令（XXXXX-XXXXX-XXXXX-XXXXX-XXXXX，总空间 32²⁵），避免短数字 ID 在公网节点被遍历撞库。",
        },
        {
          step: "2. PBKDF2-HMAC-SHA256 拉伸",
          detail: "以 100,000 次迭代与固定域盐 fastdesk-zk-workspace-v1 在本地拉伸出 64 字节主密钥（master secret），口令绝不离开本机。",
        },
        {
          step: "3. BLAKE3 域分离三大子密钥",
          detail: "分别派生 64 字符盲化房间号 namespace_id、ChaCha20Poly1305 元数据加密密钥 meta_key（加密主机名/IP/端口通告），以及用于 Stream #0 鉴权的 auth_key。",
        },
        {
          step: "4. Ed25519 指纹与时间窗鉴权",
          detail: "每台设备持有持久化 Ed25519 EndpointId。接入 iroh ALPN fastdesk/tunnel/1 的 Stream #0 时校验 ±1 分钟桶 HMAC-SHA256（≤ 119 s 时钟容差）与可选本地白名单，Sidecar REST 另受独立 256-bit trust_token 保护。",
        },
      ],
      portsTitle: "端口、ALPN 与核心路径一览",
      portsHeaders: ["端口 / 标识", "协议与方向", "用途说明", "可见范围"],
      portsRows: [
        ["fastdesk/core/1", "iroh QUIC（UDP 优先）", "FastDesk Core v1 默认媒体通道：FEC 视频帧、Opus 音频与二进制键鼠", "端到端 mTLS 加密"],
        ["fastdesk/tunnel/1", "iroh QUIC BiStream + UDP", "Stream #0 鉴权、TCP 回环代理（[0xFD, 0x01, port_hi, port_lo]）与兼容流转", "端到端 mTLS 加密"],
        [":27995 (Sidecar)", "HTTP/1.1 REST (X-FastDesk-Token)", "预览缩略图、剪贴板图文、文件收发、DPI、隐私遮罩与系统操作", "仅本机 / 可信内网 / QUIC 隧道"],
        [":3340 / :3341", "TCP / HTTP + iroh Relay", "可选自建私有盲中继（:3340）与盲化发现服务（:3341），可配 Caddy HTTPS 反代", "自建 VPS（仅见密文包）"],
      ],
      labNote: "提示：下面实时运行标准 WebCrypto PBKDF2-HMAC-SHA256（100,000 次迭代）推导当前口令；实际客户端与移动端最后一步使用 crates/p2p 内置 BLAKE3 对 64 字节主密钥做域分离。",
      masterLabel: "64B 主密钥摘要 (SHA-256)：",
      namespaceLabel: "派生 namespace_id 前缀：",
      authLabel: "派生 auth_key 指纹：",
      relayDisclosure: {
        tone: "info",
        title: "默认公网信令披露与零第三方选项",
        body: "在保持默认设置（未开启「仅直连」且未填写自建中继）时，跨网打洞阶段会使用 iroh 官方提供的 n0 公共 STUN/信令协助建立连接，所有业务流量本身依旧保持端到端 QUIC 加密。若对合规或内网隔离有严格要求，可随时在工作区设置打开「Direct-Only 仅直连」彻底禁用所有中继，或花费 1 分钟部署自建私有盲中继完全替换公网信令。",
      },
    },

    relay: {
      eyebrow: "SELF-HOSTED BLIND RELAY",
      heading: "一分钟在个人 Linux VPS 部署私有盲中继",
      lead: "支持 Ubuntu / Debian / Rocky / 阿里云 / 腾讯云 / AWS / Oracle / Vultr 等任意 x86_64 或 aarch64 主机，固定内存上限 128 MB。",
      specs: [
        { label: "默认端口", value: "TCP 3340 (Relay) / 3341 (Rendezvous)" },
        { label: "资源配额", value: "MemoryMax=128M · TasksMax=64" },
        { label: "编译安全红线", value: "<= 1 GB 内存 VPS 严禁远程 cargo build，默认下发预编译二进制" },
        { label: "服务单位", value: "systemd: fastdesk-server.service" },
      ],
      tabs: [
        {
          id: "script",
          label: "01 一键脚本（推荐）",
          summary: "在本地电脑运行仓库内置的 setup-relay.sh，脚本会自动探测端口占用（绝不覆盖 nginx/xray 等已有服务）、下载或上传二进制、配置 systemd 并打印 fastdesk://relay?data=... 一键导入链接。",
          codeTitle: "在本地终端执行（请替换为你的 VPS 地址与参数）",
          code: `bash skills/fastdesk-relay-setup/scripts/setup-relay.sh \\
  --host ubuntu@203.0.113.10 \\
  --key ~/.ssh/my-vps.pem \\
  --port-relay 3340 \\
  --port-rv 3341 \\
  --region "hk-vps" \\
  --quota-gb 50 \\
  --max-mbps 25 \\
  --require-token false`,
          bullets: [
            "添加 --require-token true 可自动生成访问令牌并在服务器端启用每月流量配额计数。",
            "添加 --domain relay.example.com 可配合 Caddy 反代输出 HTTPS 中继配置，仅需放行 80 / 443 端口。",
            "所有内部 SSH / SCP 探测强制携带 -o ConnectTimeout=5，端口冲突会立即报错避让。",
          ],
          callout: {
            tone: "tip",
            title: "小内存 VPS 防卡死原则",
            body: "当 VPS 空闲内存 <= 1 GB 时，脚本会优先拉取 Releases 预编译二进制 fastdesk-server-linux-x64（或 aarch64），严禁在低配 VPS 上直接执行耗内存的 Rust 源码编译。",
          },
        },
        {
          id: "binary",
          label: "02 预编译与手动 URI 生成",
          summary: "如果你不打算克隆源码仓库，可直接下载 GitHub Releases 发布的 standalone 二进制放到 VPS 运行，再用下方零依赖 Python 片段生成客户端导入链接。",
          codeTitle: "VPS 启动独立二进制 + 本地生成 fastdesk://relay 链接",
          code: `# 1. 在 VPS 上运行发布二进制（先准备好 /etc/fastdesk/server.toml）
chmod +x fastdesk-server-linux-x64
./fastdesk-server-linux-x64 --config /etc/fastdesk/server.toml

# 2. 在本地终端生成客户端一键导入 URI
python3 - << 'PY'
import base64, json
payload = {
    "v": 1,
    "relay_url": "http://203.0.113.10:3340",
    "rendezvous_url": "http://203.0.113.10:3341",
    "access_token": "",
    "region_label": "hk-vps"
}
raw = json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode()
b64 = base64.urlsafe_b64encode(raw).decode().rstrip("=")
print(f"fastdesk://relay?data={b64}")
PY`,
          bullets: [
            "开启访问控制后，将 /etc/fastdesk/server.toml 中的 require_invite 设为 true，并把对应 token 填入 access_token。",
            "若前方套了 Caddy 自动 HTTPS，把 relay_url 和 rendezvous_url 改为对应的 https:// 域名即可。",
          ],
        },
        {
          id: "firewall",
          label: "03 云安全组与防火墙放行",
          summary: "如果 VPS 本机检测 /health 返回正常，但本地电脑 curl http://<VPS_IP>:3341/health 超时，请检查本机防火墙与云控制台入站规则。",
          codeTitle: "Linux UFW 与验证命令",
          code: `# Ubuntu / Debian 本机启用了 UFW 时放行
sudo ufw allow 3340/tcp && sudo ufw allow 3341/tcp

# 若使用 Caddy HTTPS 反代，只需放行 Web 端口
sudo ufw allow 80/tcp && sudo ufw allow 443/tcp`,
          bullets: [
            "阿里云 / 腾讯云轻量：控制台 → 防火墙 / 安全组 → 添加入站规则 TCP 3340、3341。",
            "AWS Lightsail：Instance → Networking → IPv4 Firewall 添加 TCP 3340、3341。",
            "Oracle Cloud (OCI)：除了控制台 VCN Security List 放行 3340, 3341，还需清理系统默认 iptables REJECT 规则。",
          ],
        },
        {
          id: "ops",
          label: "04 客户端导入与日常运维",
          summary: "在 FastDesk 桌面端右上角「工作区图标 → 自建中继服务器（可选）」粘贴 fastdesk://relay?data=... 点击导入，原 125-bit 密钥保持不变。",
          codeTitle: "健康检查、流量配额查询、实时日志与彻底卸载",
          code: `# 检查服务存活与配置状态
curl -s --max-time 5 http://203.0.113.10:3341/health

# 查询指定访问令牌的本月已用中继流量
curl -s --max-time 5 -H "X-Invite-Code: <TOKEN>" "http://203.0.113.10:3341/v1/quota"

# 查看最近 50 条实时日志
ssh -o ConnectTimeout=5 ubuntu@203.0.113.10 "journalctl -u fastdesk-server -n 50 --no-pager"

# 彻底停止并卸载服务端与配置文件
bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10 --uninstall`,
          bullets: [
            "只有两端严格防火墙 P2P 打洞失败时流量才会走自建中继；同一局域网和正常可打洞网络不会消耗 VPS 流量。",
          ],
        },
      ],
    },

    faq: {
      eyebrow: "TROUBLESHOOTING & FAQ",
      heading: "高频故障排查与常见问答",
      lead: "按网络传输、显示画质与系统平台分类整理真实场景下最高频的问题与处理方法。",
      categories: [
        { id: "all", label: "全部" },
        { id: "network", label: "网络与 P2P" },
        { id: "display", label: "画面与多屏" },
        { id: "platform", label: "系统权限与账号" },
      ],
      items: [
        {
          id: "why-free-120",
          category: "network",
          q: "为什么 FastDesk 可以完全免费且不限制 120Hz 和 4:4:4？",
          a: "商业远控需要租用昂贵的中央机房带宽替所有用户转发画面，只能通过免费档限帧 30/60fps 或收费解锁真彩回本。FastDesk 默认在同局域网（mDNS）、校园网/跨子网以及公网 QUIC 打洞间走设备到设备的加密直连，不经官方中心中转视频流量，没有中心带宽成本压力，因此所有能力全部开源开放。",
        },
        {
          id: "vpn-bypass",
          category: "network",
          q: "电脑开着系统代理或公司 VPN 时，会拖慢 FastDesk 直连吗？",
          a: "FastDesk 传输层（crates/transport/src/net_bypass.rs）实现了物理网卡绕行探测与多接口路由竞速，可直接在物理网卡上完成局域网/跨子网 P2P 握手并避免视频 UDP 包进入 TUN 代理死循环。但如果 VPN 策略完全禁用了本地物理网卡直连 UDP，可选择开启自建私有中继（TCP :3340）或在 VPN 分流规则放行 3340/3341。",
        },
        {
          id: "collision",
          category: "network",
          q: "125-bit 本地口令会和其他陌生人冲突吗？别人能扫到我的电脑吗？",
          a: "不会。9 位短数字 ID 在公开节点容易被脚本遍历；FastDesk 本地生成的 125-bit Base32 口令配合 100,000 轮 PBKDF2 与 BLAKE3 盲化哈希，使中继与发现服务器只看到随机散列与密文载荷，同时支持在工作区开启 Ed25519 设备公钥白名单——只有你亲手批准过的设备指纹才允许建立会话。",
        },
        {
          id: "when-relay",
          category: "network",
          q: "什么情况下需要部署自建盲中继，一定要有域名吗？",
          a: "仅当控制端与被控端同时位于对称 NAT 或严格屏蔽 UDP 出站的企业/校园防火墙之后时才需要中继。不一定需要域名：最简方式直接用 http://<公网IP>:3340 与 :3341（底层 QUIC 本身已提供端到端加密），如有域名也可配合 Caddy 一键启用 HTTPS。",
        },
        {
          id: "headless-windows",
          category: "display",
          q: "Windows 台式机没接显示器或笔记本合盖了，还能 120Hz 远控吗？",
          a: "可以。FastDesk Windows 安装包自动集成 SudoVDA 虚拟显示驱动，默认「超级屏」模式无需插任何物理显卡欺骗器即可按你当前笔记本/iPad 屏幕比例输出原生 120Hz 画面；若曾连接物理显示器，也会在超级屏激活时自动熄灭实体屏幕并在断连后还原。",
        },
        {
          id: "privacy-blackout",
          category: "display",
          q: "在物理屏模式下开启「隐私盾牌」后突然卡死或断开怎么办？",
          a: "v0.2.10 已对物理隐私遮罩（WDA_EXCLUDEFROMCAPTURE）实施严格串行互斥锁并修复超级屏切换重入；在隐私黑屏状态下，本端顶栏会始终保留橙色盾牌图标和「恢复物理显示」快捷入口，即使断连也会由主机服务自动撤销遮罩并恢复桌面显示。",
        },
        {
          id: "mac-444-blur",
          category: "display",
          q: "为什么有的旧电脑连上去看到文字不是 4:4:4，或者掉到 60Hz？",
          a: "会话建连时会通过 LocalDecoderCaps 实测客户端硬解能力。Apple Silicon（M 系列）与 Windows RTX / Intel Core Ultra 核显会自动激活真正的 HEVC 10-bit 4:4:4 Full-Range 零拷贝解码；而部分 Intel Mac 或老旧显卡若不支持 4:4:4 硬解，会自动优雅降级为 HEVC 4:2:0 或 H.264。你随时可以在控制中心「专业编解码规则」查看当前实际协商档位并强制调整。",
        },
        {
          id: "mac-gatekeeper",
          category: "platform",
          q: "macOS 打开提示“无法验证开发者”或无法操控远端鼠标点击怎么办？",
          a: "测试版 DMG 尚未经过 Apple 公证，在「系统设置 → 隐私与安全性」底部点击一次「仍要打开」，或在终端运行下方命令清除隔离属性；若能看到画面但鼠标/键盘无响应，请确认同一栏里的「辅助功能」已开启 FastDesk 开关并重新勾选一次（版本更新后 TCC 签名变更常见需求）。",
          commandTitle: "macOS 清除下载隔离属性命令",
          command: "xattr -cr /Applications/FastDesk.app",
        },
        {
          id: "win-lockscreen",
          category: "platform",
          q: "Windows 锁屏界面或弹出 UAC 权限窗时能操控和解锁吗？",
          a: "可以。只要安装时使用标准 FastDesk-Setup-x64.exe 注册了后台服务（FastDeskService），它以高权限 Session 0 服务托管 Winlogon 桌面采集；此外如果工作区启用了本地加密保存的 Windows 11 自动解锁凭据，连接锁屏主机可在 ~0.7 秒内完成凭据输入并自动恢复桌面操作（全程屏蔽外部键鼠干扰）。",
        },
        {
          id: "mac-win-ctrlc",
          category: "platform",
          q: "用 Mac 远控 Windows 终端或 VS Code 时，Ctrl+C 中断进程会不会变成复制？",
          a: "不会。FastDesk 的 2×2 跨系统键位矩阵在 Mac → Win 方向专门做了区隔：左侧 Cmd + C/V/F/S 等 18 个办公组合键会转换成 Windows Ctrl，而你按下物理键盘左下角的 control + C 会一字不差地发送为标准 Ctrl+C 给终端、PowerShell 或 WSL，同时本地 Cmd+Q/H 受到防误退保护。",
        },
      ],
    },

    footerCard: {
      title: "继续深入源码或回到交互体验",
      desc: "桌面核心（FastDesk Core）、Sidecar 服务、P2P 隧道、移动端 FFI 与构建脚本全部以 GPL-3.0 开源。",
      primaryCta: "回到首页体验交互桌面",
      links: [
        { label: "GitHub 源码与构建指南", href: "https://github.com/PineappleEater/FastDesk" },
        { label: "下载安装包与 SHA256 校验", href: "https://github.com/PineappleEater/FastDesk/releases/latest" },
        { label: "私密安全漏洞反馈", href: "https://github.com/PineappleEater/FastDesk/security/advisories/new" },
      ],
    },
  },

  en: {
    metaBadges: ["v0.2.10", "FastDesk Core 120Hz", "GPL-3.0 Open Source"],
    searchPlaceholder: "Search macOS TCC, SudoVDA, 4:4:4, shortcuts, or port 3340...",
    searchHint: "/",
    searchNoResults: "No matching guide found. Try macOS, SudoVDA, 4:4:4, 3340, or shortcuts.",
    tocGroups: [
      {
        groupTitle: "Getting Started",
        items: [
          { id: "quickstart", label: "Install & Permissions" },
          { id: "display-modes", label: "Super Screen & Codecs" },
          { id: "input-mobile", label: "Shortcuts & Mobile" },
        ],
      },
      {
        groupTitle: "Architecture & Specs",
        items: [
          { id: "architecture", label: "Dual-Plane & Zero-Copy" },
          { id: "compatibility", label: "Hardware & Benchmarks" },
          { id: "compare", label: "vs. RustDesk & Others" },
        ],
      },
      {
        groupTitle: "Security & Operations",
        items: [
          { id: "security", label: "Crypto & Protocol" },
          { id: "relay", label: "Self-Hosted Blind Relay" },
          { id: "faq", label: "Troubleshooting & FAQ" },
        ],
      },
    ],
    sidebarLinksTitle: "Repository Docs",
    externalLinks: [
      { label: "GitHub Releases", href: "https://github.com/PineappleEater/FastDesk/releases/latest" },
      { label: "ARCHITECTURE.md", href: "https://github.com/PineappleEater/FastDesk/blob/main/docs/ARCHITECTURE.md" },
      { label: "PROBE_RESULTS.md", href: "https://github.com/PineappleEater/FastDesk/blob/main/docs/PROBE_RESULTS.md" },
      { label: "CHANGELOG.md", href: "https://github.com/PineappleEater/FastDesk/blob/main/CHANGELOG.md" },
    ],
    copyLabel: "Copy",
    copiedLabel: "Copied",

    quickstart: {
      eyebrow: "QUICK START",
      heading: "Install, Permissions, and 3-Step Pairing",
      lead: "Each desktop installer bundles both the controller UI and the background Sidecar host daemon; mobile apps connect directly as touch-first controllers.",
      steps: [
        {
          num: "01",
          title: "Install Desktop or Mobile",
          desc: "Run the unified macOS or Windows installer with built-in 120Hz FastDesk Core—no external Sunshine or Apollo installation required.",
        },
        {
          num: "02",
          title: "Pair with 125-bit Secret",
          desc: "First launch generates a local XXXXX-XXXXX-XXXXX-XXXXX-XXXXX key. Scan the QR code or paste fastdesk://join?data=... to share encrypted discovery & Ed25519 keys.",
        },
        {
          num: "03",
          title: "Connect over Direct P2P",
          desc: "Races LAN mDNS, campus L3, and iroh QUIC hole-punching automatically while probing decoder capabilities for 120Hz 10-bit 4:4:4 output.",
        },
      ],
      platformHeading: "Platform Setup & Permission Checklist",
      platforms: [
        {
          id: "mac",
          label: "macOS",
          artifact: "FastDesk-macOS-arm64.dmg",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg",
          requirements: "macOS 13+ · Apple Silicon recommended (static OpenSSL & Opus, zero Homebrew deps)",
          checklist: [
            "Drag FastDesk.app to Applications. If Gatekeeper flags the preview build, click Open Anyway under System Settings -> Privacy & Security or clear quarantine below.",
            "To host sessions on macOS, grant both Screen Recording and Accessibility permissions so ScreenCaptureKit capture and CGEventPost input injection operate cleanly.",
            "FastDesk Core runs directly inside the signed app bundle (MacCoreBackend), so macOS hosts require zero third-party daemon setup.",
          ],
          code: {
            title: "Optional: clear macOS Gatekeeper quarantine",
            content: "xattr -cr /Applications/FastDesk.app",
          },
          callout: {
            tone: "info",
            title: "Apple Silicon vs. Intel Macs",
            body: "Apple Silicon Macs run zero-copy HEVC 10-bit 4:4:4 Full Range encode & decode via VideoToolbox + Metal. Intel Macs automatically negotiate 4:2:0 or H.264 based on VTIsHardwareDecodeSupported.",
          },
        },
        {
          id: "windows",
          label: "Windows",
          artifact: "FastDesk-Setup-x64.exe",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe",
          secondaryArtifact: "FastDesk-Windows-x64.zip (Portable)",
          requirements: "Windows 10 / 11 x64 · NVIDIA NVENC / Intel Core Ultra / AMD GPU",
          checklist: [
            "FastDesk-Setup-x64.exe automatically registers the windowless Session 0 FastDeskService / Sidecar (:27995), DXGI capture helper, and SudoVDA virtual display driver.",
            "Works on headless desktops and closed-lid laptops: Super Screen creates a matched 120Hz virtual canvas and restores physical monitors cleanly on disconnect.",
            "Enable optional locally encrypted Windows 11 passwordless lock-screen unlock (~0.7s via Session 0 credential injection with remote input shielded).",
          ],
          callout: {
            tone: "tip",
            title: "Installer vs. Portable .zip",
            body: "Use Portable .zip for controller-only runs. For hosting with Super Screen virtual display, physical privacy blackout, and lock-screen unlock, install via FastDesk-Setup-x64.exe.",
          },
        },
        {
          id: "ios",
          label: "iOS / iPadOS",
          artifact: "FastDesk-iOS.ipa",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa",
          requirements: "iOS / iPadOS 16+ · SwiftUI + AVSampleBufferDisplayLayer hardware decode",
          checklist: [
            "Release builds ship an unsigned FastDesk-iOS.ipa for sideloading via Sideloadly, AltStore, or SideStore with a free Apple ID, or building via apps/mobile/ios in Xcode.",
            "Tap the top-right workspace QR scanner (fastdesk://join?data=...) and allow camera access to pair with desktop hosts.",
            "Tailored layouts adapt smoothly across iPhone Portrait (top video + expandable trackpad/keyboard), iPhone Landscape, and iPad Pro.",
          ],
          callout: {
            tone: "info",
            title: "GPL-3.0 Distribution Note",
            body: "LICENSE-EXCEPTIONS.md provides the App Store exception for iOS/iPadOS builds; free Apple ID sideloads refresh effortlessly over Wi-Fi every 7 days in SideStore.",
          },
        },
        {
          id: "android",
          label: "Android",
          artifact: "FastDesk-Android-universal.apk",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk",
          requirements: "Android 8.0+ (minSdk 26 · arm64-v8a & x86_64) · MediaCodec hardware decode",
          checklist: [
            "Bundles the Rust P2P core (arm64-v8a / x86_64 JNI) paired with Android MediaCodec decoding and QR workspace joining.",
            "Allow Unknown Sources to install the APK directly; automatically prioritizes direct LAN / campus P2P before falling back to encrypted relay.",
            "Toggle virtual keyboard, modifier bar (Ctrl / Alt / Win / Esc / Task Mgr), or precision trackpad anytime from the bottom dock.",
          ],
          callout: {
            tone: "warn",
            title: "Debug-Signed CI APK",
            body: "CI release APKs are currently debug-signed; migrating to release-signed builds later will require uninstalling the debug APK once before installing.",
          },
        },
      ],
    },

    displayModes: {
      eyebrow: "DISPLAY & CODEC",
      heading: "Super Screen, Multi-Monitor & Pro Encoding",
      lead: "Control Center applies display modes, auxiliary monitor windows, and encoding overrides live with zero session restart.",
      cards: [
        {
          tag: "Default",
          title: "120Hz Super Screen & Auto-Restore",
          desc: "Windows hosts drive SudoVDA to spawn a single 120Hz virtual display matching your client viewport and automatically blank physical screens, restoring original display topology upon disconnect.",
          specs: ["<3 s live switch", "Auto privacy blackout", "Exact client aspect ratio"],
        },
        {
          tag: "Physical",
          title: "Physical Monitors + <5 ms Privacy Shield",
          desc: "When viewing physical monitors directly, click the topbar shield to raise a WDA_EXCLUDEFROMCAPTURE blackout curtain in under 5 ms—host displays turn black while your stream stays crisp.",
          specs: ["<5 ms shield toggle", "Deadlock-safe serialized lock", "One-click restore"],
        },
        {
          tag: "Multi-Display",
          title: "<10 ms Topbar Tabs, Dual Windows & Per-Display Switches",
          desc: "Enumerates all active and inactive monitors on Windows & macOS. Switch tabs via ⌃⌘1..9 / Ctrl+Alt+1..9 in <10 ms, pop out auxiliary windows onto your second local screen, or toggle monitors ON/OFF individually (with last-display guard).",
          specs: ["<10 ms monitor swap", "No duplicate audio", "Mixed-DPI cursor align"],
        },
        {
          tag: "Live Override",
          title: "Pro Encoding Rules",
          desc: "Expand Pro Encoding Rules in Settings or Control Center to switch codec (HEVC / H.264 / AV1), 10-bit/8-bit 4:4:4 vs 4:2:0, Full vs Limited color range, XOR-FEC strength, and static VFR without reconnecting.",
          specs: ["HEVC / H.264 / AV1", "10-bit 4:4:4 Full", "Bitrate + XOR-FEC + VFR"],
        },
      ],
      presetTableTitle: "Recommended Profiles by Workload",
      presetHeaders: ["Workload", "Display Mode", "Codec & Chroma", "Recommended Toggles"],
      presetRows: [
        ["Coding / Dark IDE / Small CJK text", "Super Screen · Matched DPI", "HEVC 10-bit 4:4:4 · Full Range", "120Hz + Direct 80 Mbps"],
        ["Shared office physical monitor takeover", "Physical Mode", "HEVC 10-bit 4:4:4", "Topbar Privacy Shield blackout"],
        ["Dual-screen IDE + terminal side-by-side", "Main Window + Aux Window", "HEVC 10-bit 4:4:4", "Pop out 2nd monitor (audio suppressed on aux)"],
        ["Hotspot / High-jitter cellular link", "Super Screen · Scaled res", "HEVC 4:2:0 + High XOR-FEC", "Enable Static VFR & jitter-aware ABR"],
      ],
      callout: {
        tone: "info",
        title: "Hybrid Optimus Laptop Physical 120Hz Pipeline",
        body: "When an NVIDIA dGPU encodes a screen attached to an Intel iGPU across bandwidth-limited PCIe links, FastDesk v0.2.10 uses a single-pass packed 24-bit RGB packer + 3-slot STAGING DMA + deadline mailbox upload, raising 2560×1600 10-bit 4:4:4 Physical throughput from ~39 fps to 111+ fps.",
      },
    },

    inputMobile: {
      eyebrow: "INPUT & MOBILE",
      heading: "2×2 Cross-OS Shortcuts & Mobile Gestures",
      lead: "Preserves Cmd/Ctrl muscle memory for everyday editing while protecting raw terminal Ctrl combos and local window switching.",
      matrixHeaders: ["Direction", "Shortcut Translation", "Local Guards & Passthrough"],
      matrixRows: [
        [
          "macOS → Windows",
          "Maps Cmd + A/B/C/F/I/K/L/N/O/P/R/S/T/V/W/X/Y/Z (18 common office combos) to Windows Ctrl, while physical Ctrl passes straight through for Ctrl+C/D/Z in terminals & WSL.",
          "Keeps Cmd+Q, Cmd+H, and Cmd+Tab local by default so you never quit FastDesk accidentally; toggle Passthrough mode anytime.",
        ],
        [
          "Windows → macOS",
          "Maps Ctrl + the same 18 office shortcuts to macOS Cmd, and maps physical Alt to Option.",
          "Keeps Alt+Tab local by default unless app-switcher forwarding or raw Passthrough mode is toggled on.",
        ],
        [
          "Same OS (Mac↔Mac / Win↔Win)",
          "Forwards native keystrokes 1:1 without modifier rewriting.",
          "Maintains anti-quit guards in OfficeSmart mode; enable Passthrough for nested remoting or fullscreen apps.",
        ],
      ],
      sessionShortcutsTitle: "In-Session Controls & Shortcuts",
      sessionShortcuts: [
        { keys: ["⌃⌘1..9", "Ctrl+Alt+1..9"], desc: "Switch remote displays in <10 ms without dropping media or Sidecar tunnels" },
        { keys: ["Pin Topbar"], desc: "Choose between pinned 38pt floating strip or zero-flicker hover auto-hide in fullscreen" },
        { keys: ["520×340 Mini"], desc: "Shrinks session into an unobtrusive Mini Mode watch window with auto-hidden HUD" },
        { keys: ["Popout Tab"], desc: "Spawn an independent native window for any secondary display on the host" },
      ],
      mobileTitle: "Three Mobile Control Modes",
      mobileModes: [
        {
          title: "Direct Touch (Default)",
          badge: "1:1 Coordinate Tap",
          desc: "Remote canvas fills the screen edge-to-edge; tapping anywhere sends an immediate click at that exact desktop coordinate.",
        },
        {
          title: "Precision Trackpad + Drag Lock",
          badge: "Fine UI Targets",
          desc: "Slide the expandable glass trackpad to move the remote cursor smoothly, with dedicated Left Click, Right Click, and Drag Lock toggles.",
        },
        {
          title: "Virtual Keyboard & Modifier Bar",
          badge: "On-Demand Drawer",
          desc: "Expandable keybar gives instant Ctrl, Alt, Win, Esc, and one-tap Task Manager triggers across Portrait, Landscape, and iPad.",
        },
      ],
    },

    architecture: {
      eyebrow: "ARCHITECTURE",
      dualPlaneTitle: "Dual-Plane Isolation & Route Discovery",
      dualPlaneLead: "Video pixels remain exclusively inside native OS GPU decoders and swapchains—frames never pass through WebView or JavaScript.",
      dualPlaneHeaders: ["Plane", "Responsibilities", "Implementation Boundary"],
      dualPlaneRows: [
        [
          "Media Data Plane",
          "120Hz HEVC/H.264/AV1 video, Opus audio, and coalesced binary input datagrams",
          "Default FastDesk Core (fastdesk/core/1) over a single authenticated iroh QUIC connection: DXGI → NVENC/MF (Win) & ScreenCaptureKit → VideoToolbox (Mac) feeding zero-copy AVSampleBufferDisplayLayer / D3D11VA Y410 → DXGI SwapChain with XOR-FEC and ABR; Apollo/Moonlight remains available as a one-click compatibility fallback.",
        ],
        [
          "Control & Workspace Plane",
          "Discovery, pairing, virtual displays, privacy shield, DPI, clipboard, files & updater",
          "Tauri v2 console + 38pt transparent NSWindow/Win32 child overlay communicating over LAN or iroh BiStreams with the windowless Sidecar daemon (crates/sidecar, :27995).",
        ],
      ],
      routesTitle: "Concurrent 4-Tier Path Race",
      routes: [
        { order: "01", title: "LAN mDNS", rtt: "~1 ms", detail: "Encrypted multicast beacons establish full-bandwidth local direct links instantly." },
        { order: "02", title: "Campus L3 + VPN Bypass", rtt: "2–5 ms", detail: "Physical-NIC bypass probes multi-interface subnets directly around system proxies." },
        { order: "03", title: "iroh QUIC Hole-Punch", rtt: "10–30 ms", detail: "Cross-ISP NAT traversal with live in-session upgrade if a shorter route appears." },
        { order: "04", title: "Blind Relay Fallback", rtt: "By VPS", detail: "End-to-end encrypted relay used only behind strict symmetric NATs; swap in your own VPS anytime." },
      ],
    },

    compatibility: {
      eyebrow: "COMPATIBILITY & BENCHMARKS",
      heading: "Hardware Matrix & Verified Codec Benchmarks",
      lead: "Sessions probe LocalDecoderCaps at connect time, separating lab-verified hardware paths from automatic codec fallbacks.",
      matrixHeaders: ["Platform & Role", "Status", "Codec, GPU Pipeline & Display Support"],
      matrixRows: [
        {
          platform: "Windows 11 Host (NVIDIA RTX NVENC)",
          status: "Verified",
          tone: "verified",
          detail: "Zero-copy DXGI → NVENC (same_gpu 120Hz) & packed RGB24 3-slot STAGING DMA (111+ fps on Optimus laptops); SudoVDA Super Screen, <5 ms privacy curtain, per-display toggles, multi-monitor tabs & ~0.7s Win11 unlock.",
        },
        {
          platform: "Windows 10/11 Host (Intel iGPU / AMD)",
          status: "Intel Verified / AMD Fallback",
          tone: "verified",
          detail: "Automatic MediaFoundation HEVC/H.264 hardware encoder with live ICodecAPI bitrate pacing (verified on Intel Core Ultra Xe-LPG VEN_8086).",
        },
        {
          platform: "macOS Host (Apple Silicon, macOS 13+)",
          status: "Verified",
          tone: "verified",
          detail: "In-process ScreenCaptureKit → VideoToolbox supporting Full-Range BT.709 HEVC 10-bit 4:4:4 / 4:2:0 / H.264 & multi-display capture (requires Screen Recording & Accessibility).",
        },
        {
          platform: "macOS Client (Apple Silicon / Intel)",
          status: "M-Series Verified / Intel Auto",
          tone: "auto",
          detail: "Apple Silicon zero-copy VideoToolbox → AVSampleBufferDisplayLayer + independent aux windows; Intel Macs clamp cleanly to 4:2:0 or H.264.",
        },
        {
          platform: "Windows Client (x64)",
          status: "Verified (RTX + Intel iGPU)",
          tone: "verified",
          detail: "MediaFoundation D3D11VA → DXGI SwapChain true 10-bit 4:4:4 (DXGI_FORMAT_Y410) verified at 1.0 ms/f (RTX 5090) & 4.7 ms/f (Intel Core Ultra), with P010/NV12 fallback.",
        },
        {
          platform: "iOS / iPadOS & Android Clients",
          status: "Verified (Mobile Core)",
          tone: "verified",
          detail: "Shared Rust FFI P2P core + AVSampleBufferDisplayLayer / MediaCodec hardware decoding.",
        },
        {
          platform: "Linux (x86_64)",
          status: "Relay Only",
          tone: "relay",
          detail: "Provides standalone fastdesk-server blind relay (:3340) & rendezvous (:3341). Linux desktop GUI is not yet supported.",
        },
      ],
      benchTitle: "ffprobe-Verified Encode/Decode Microbenchmarks (2026-12-06)",
      benchLead: "Measured from 32BGRA IOSurface input on Apple Silicon (80 Mbps target, zero CPU colorspace conversion) and decoded cross-platform via Windows 11 D3D11VA / NVDEC.",
      benchHeaders: ["Profile & Resolution", "Verified Bitstream (ffprobe)", "Encode Latency / FPS", "CPU (1-core)", "Hardware Decode"],
      benchRows: [
        ["HEVC Main44410 · 2560×1600 (LL)", "yuv444p10le · Full (pc) · bt709", "11.01 ms (110.4 fps)", "3.4%", "VT 6.98 ms · D3D11VA/NVDEC ✓"],
        ["HEVC Main44410 · 2560×1600 (Std)", "yuv444p10le · tv", "157.5 fps", "5.5%", "VT 4.50 ms · D3D11VA ✓"],
        ["HEVC Main44410 · 3024×1964 (LL)", "yuv444p10le · Full (pc) · bt709", "15.25 ms (76.9 fps)", "—", "VT 10.80 ms"],
        ["HEVC Main444 8-bit · 2560×1600 (LL)", "Silently downgrades to 4:2:0 tv*", "12.24 ms (83.5 fps)", "2.7%", "Verified (drops chroma to 4:2:0)"],
      ],
      benchNote: {
        tone: "info",
        title: "Why FastDesk Locks 10-bit 4:4:4 (HEVC_Main44410_AutoLevel) by Default",
        body: "*Apple Silicon benchmarks confirmed that enabling Low-Latency Rate Control causes VideoToolbox 8-bit 4:4:4 and 10-bit 4:2:2 profiles to silently emit 4:2:0 Limited Range. Locking Main44410 preserves genuine 4:4:4 Full Range BT.709 while still decoding with 0 warnings via Windows D3D11VA Y410.",
      },
    },

    compare: {
      eyebrow: "COMPARISON",
    },

    security: {
      eyebrow: "SECURITY & PROTOCOL",
      heading: "Zero-Knowledge Workspace Crypto & Wire Protocol",
      lead: "Identity keys never touch a central database; relays see only opaque blinded room hashes and end-to-end encrypted QUIC datagrams.",
      kdfSteps: [
        {
          step: "1. 125-bit Base32 Local Passphrase",
          detail: "25 random Base32 characters (XXXXX-XXXXX-XXXXX-XXXXX-XXXXX) generated locally—resisting numeric-ID brute force on shared infrastructure.",
        },
        {
          step: "2. PBKDF2-HMAC-SHA256 Stretching",
          detail: "100,000 iterations with domain salt fastdesk-zk-workspace-v1 derive a 64-byte master secret locally.",
        },
        {
          step: "3. BLAKE3 Domain Separation",
          detail: "Derives a 64-hex blinded namespace_id, ChaCha20Poly1305 meta_key for encrypted peer announcements, and auth_key for tunnel authentication.",
        },
        {
          step: "4. Ed25519 Allowlist & Time-Bucket HMAC",
          detail: "Stream #0 on fastdesk/tunnel/1 verifies a ±1 minute HMAC-SHA256 proof (≤ 119 s clock skew) plus optional Ed25519 EndpointId allowlist; Sidecar HTTP (:27995) additionally checks a 256-bit trust_token.",
        },
      ],
      portsTitle: "Ports, ALPNs & Protocol Reference",
      portsHeaders: ["Port / ALPN", "Transport", "Role", "Trust Boundary"],
      portsRows: [
        ["fastdesk/core/1", "iroh QUIC (UDP-first)", "Default 120Hz media channel: XOR-FEC video, Opus audio & binary input", "Mutual mTLS E2E"],
        ["fastdesk/tunnel/1", "iroh QUIC BiStream + UDP", "Stream #0 auth, TCP loopback proxy ([0xFD, 0x01, port_hi, port_lo]) & compat streams", "Mutual mTLS E2E"],
        [":27995 (Sidecar)", "HTTP/1.1 REST (X-FastDesk-Token)", "Thumbnails, clipboard sync, file transfer, DPI, privacy blackout & power actions", "Loopback / Trusted LAN / QUIC"],
        [":3340 / :3341", "TCP / HTTP + iroh Relay", "Optional self-hosted blind relay (:3340) & blinded rendezvous (:3341) or Caddy HTTPS", "Own VPS (Ciphertext Only)"],
      ],
      labNote: "Note: The interactive lab runs real browser WebCrypto PBKDF2-HMAC-SHA256 (100k iterations); native Rust clients use BLAKE3 for domain separation on the 64-byte master secret.",
      masterLabel: "64B Master Digest (SHA-256):",
      namespaceLabel: "Derived namespace_id prefix:",
      authLabel: "Derived auth_key digest:",
      relayDisclosure: {
        tone: "info",
        title: "Default Public Signaling Disclosure & Direct-Only Mode",
        body: "By default (when Direct-Only is off and no custom relay is set), cross-network hole-punching uses iroh's public n0 STUN/relay signaling while keeping all payloads end-to-end QUIC encrypted. Enable Direct-Only in workspace settings to forbid all relays completely, or run your own blind VPS relay below.",
      },
    },

    relay: {
      eyebrow: "SELF-HOSTED BLIND RELAY",
      heading: "Deploy a Private Blind Relay on Any Linux VPS",
      lead: "Runs on Ubuntu, Debian, Rocky, Lightsail, Aliyun, Tencent, or OCI with a 128 MB systemd memory cap and zero access to room names or video.",
      specs: [
        { label: "Default Ports", value: "TCP 3340 (Relay) / 3341 (Rendezvous)" },
        { label: "Systemd Limits", value: "MemoryMax=128M · TasksMax=64" },
        { label: "Memory Safety Rule", value: "Never cargo build on <= 1 GB VPS; fetch prebuilt binary" },
        { label: "Service Unit", value: "fastdesk-server.service" },
      ],
      tabs: [
        {
          id: "script",
          label: "01 One-Command Script",
          summary: "Run setup-relay.sh from your laptop. It safely checks port collisions first (never disrupts nginx/xray/docker), installs systemd units, verifies /health, and prints a ready fastdesk://relay?data=... link.",
          codeTitle: "Run from your local machine",
          code: `bash skills/fastdesk-relay-setup/scripts/setup-relay.sh \\
  --host ubuntu@203.0.113.10 \\
  --key ~/.ssh/my-vps.pem \\
  --port-relay 3340 \\
  --port-rv 3341 \\
  --region "hk-vps" \\
  --quota-gb 50 \\
  --max-mbps 25 \\
  --require-token false`,
          bullets: [
            "Pass --require-token true to require an invite access token and enforce per-token monthly GB quotas.",
            "Pass --domain relay.example.com with Caddy TLS reverse proxy when you want clean HTTPS endpoints on ports 80/443.",
            "All SSH/SCP probes enforce -o ConnectTimeout=5 and refuse to overwrite occupied ports.",
          ],
          callout: {
            tone: "tip",
            title: "Small VPS Protection",
            body: "On hosts with <= 1 GB free RAM, setup-relay.sh downloads the release binary (x86_64/aarch64) instead of running cargo build so co-hosted services stay online.",
          },
        },
        {
          id: "binary",
          label: "02 Prebuilt Binary & URI",
          summary: "Prefer running without cloning the repo? Download fastdesk-server-linux-x64 from Releases and generate a one-click import URI locally.",
          codeTitle: "Standalone VPS execution + Python URI builder",
          code: `# 1. On your Linux VPS (with /etc/fastdesk/server.toml configured)
chmod +x fastdesk-server-linux-x64
./fastdesk-server-linux-x64 --config /etc/fastdesk/server.toml

# 2. Generate a client import link locally
python3 - << 'PY'
import base64, json
payload = {
    "v": 1,
    "relay_url": "http://203.0.113.10:3340",
    "rendezvous_url": "http://203.0.113.10:3341",
    "access_token": "",
    "region_label": "hk-vps"
}
raw = json.dumps(payload, separators=(",", ":"), ensure_ascii=False).encode()
b64 = base64.urlsafe_b64encode(raw).decode().rstrip("=")
print(f"fastdesk://relay?data={b64}")
PY`,
          bullets: [
            "Set require_invite = true in /etc/fastdesk/server.toml and include the generated token inside access_token for invite-only use.",
            "Switch http://<IP>:<port> to https:// your domain if fronting with Caddy.",
          ],
        },
        {
          id: "firewall",
          label: "03 Cloud Firewall Checklist",
          summary: "If local /health succeeds over SSH but curl http://<IP>:3341/health times out remotely, open inbound TCP ports on both the OS firewall and cloud security group.",
          codeTitle: "Host UFW commands",
          code: `# Open raw TCP Relay & Rendezvous ports
sudo ufw allow 3340/tcp && sudo ufw allow 3341/tcp

# Or only 80/443 when terminating TLS via Caddy
sudo ufw allow 80/tcp && sudo ufw allow 443/tcp`,
          bullets: [
            "AWS Lightsail: Instance -> Networking -> IPv4 Firewall -> allow TCP 3340 & 3341.",
            "Aliyun / Tencent Cloud: Security Group / Firewall -> allow inbound TCP 3340 & 3341.",
            "Oracle Cloud (OCI): Allow 3340, 3341 in VCN Security List AND remove Ubuntu's default iptables REJECT rule.",
          ],
        },
        {
          id: "ops",
          label: "04 Import, Quota & Uninstall",
          summary: "Paste the generated fastdesk://relay?data=... link under Workspace -> Self-Hosted Relay. Your existing 125-bit workspace secret stays untouched.",
          codeTitle: "Health check, quota query, logs & clean removal",
          code: `# Verify health & config
curl -s --max-time 5 http://203.0.113.10:3341/health

# Inspect monthly quota used by an invite token
curl -s --max-time 5 -H "X-Invite-Code: <TOKEN>" "http://203.0.113.10:3341/v1/quota"

# Stream recent systemd logs
ssh -o ConnectTimeout=5 ubuntu@203.0.113.10 "journalctl -u fastdesk-server -n 50 --no-pager"

# Cleanly stop and uninstall
bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10 --uninstall`,
          bullets: [
            "Traffic uses your blind relay only when both peers fail direct P2P hole-punching—LAN and open networks consume zero VPS bandwidth.",
          ],
        },
      ],
    },

    faq: {
      eyebrow: "TROUBLESHOOTING & FAQ",
      heading: "Troubleshooting & Frequently Asked Questions",
      lead: "Filter common questions across P2P networking, display/4:4:4 fidelity, and platform permissions.",
      categories: [
        { id: "all", label: "All" },
        { id: "network", label: "Network & P2P" },
        { id: "display", label: "Display & 4:4:4" },
        { id: "platform", label: "OS & Permissions" },
      ],
      items: [
        {
          id: "why-free-120",
          category: "network",
          q: "Why are 120Hz and 10-bit 4:4:4 unlocked for free without a paywall?",
          a: "Commercial remote tools route video through central vendor servers and cap free tiers at 30/60fps or 4:2:0 to recover bandwidth costs. FastDesk connects devices directly via LAN mDNS and QUIC hole-punching by default, so zero central video bandwidth bills means zero quality paywalls.",
        },
        {
          id: "vpn-bypass",
          category: "network",
          q: "Will a running system proxy or VPN slow down FastDesk P2P connections?",
          a: "FastDesk probes multi-interface routes with physical-NIC VPN bypass (crates/transport/src/net_bypass.rs) so LAN and campus links stay direct rather than looping through TUN tunnels. If a strict VPN blocks all non-tunnel UDP, pair it with a private TCP :3340 blind relay.",
        },
        {
          id: "collision",
          category: "network",
          q: "Can 125-bit workspace secrets collide or be scanned by strangers?",
          a: "No. Unlike short numeric IDs, a local 125-bit Base32 passphrase stretched with 100k PBKDF2 rounds and domain-separated BLAKE3 keeps discovery hashes blinded and metadata AEAD-encrypted, reinforced by optional per-device Ed25519 EndpointId allowlists.",
        },
        {
          id: "when-relay",
          category: "network",
          q: "When is a private relay required, and do I need a domain name?",
          a: "Only when both machines sit behind symmetric NATs or firewalls blocking UDP hole-punching. A domain is optional—http://<IP>:3340 and :3341 already carry end-to-end QUIC encryption, or you can attach Caddy HTTPS later.",
        },
        {
          id: "headless-windows",
          category: "display",
          q: "Can I stream a headless Windows PC or closed-lid laptop at 120Hz?",
          a: "Yes. FastDesk's installer bundles SudoVDA so Super Screen mode creates a 120Hz virtual display matching your controller's aspect ratio with no HDMI dummy plug, automatically blanking physical screens and restoring them on disconnect.",
        },
        {
          id: "privacy-blackout",
          category: "display",
          q: "How does Physical Privacy Shield work, and can it get stuck black?",
          a: "Physical Privacy toggles a serialized WDA_EXCLUDEFROMCAPTURE blackout curtain in <5 ms with mutex protection against mode-switch deadlocks. Both your session topbar shield and host disconnect handlers automatically restore physical screens.",
        },
        {
          id: "mac-444-blur",
          category: "display",
          q: "Why might an older Mac or laptop fall back to 4:2:0 instead of 4:4:4?",
          a: "FastDesk negotiates LocalDecoderCaps on connect. Apple Silicon and Windows RTX / Intel Core Ultra GPUs enable true HEVC 10-bit 4:4:4 zero-copy decode automatically, whereas older GPUs gracefully clamp to 4:2:0 or H.264. Check or override settings anytime under Control Center -> Pro Encoding Rules.",
        },
        {
          id: "mac-gatekeeper",
          category: "platform",
          q: "macOS says the developer is unverified or mouse clicks don't register—how do I fix it?",
          a: "Click Open Anyway once in System Settings -> Privacy & Security (or clear quarantine via Terminal below). To allow remote control on a Mac host, enable both Screen Recording and Accessibility for FastDesk (re-toggle once after app updates if macOS TCC resets).",
          commandTitle: "Clear macOS quarantine attribute",
          command: "xattr -cr /Applications/FastDesk.app",
        },
        {
          id: "win-lockscreen",
          category: "platform",
          q: "Can FastDesk control Windows UAC prompts or unlock the Win11 lock screen?",
          a: "Yes. Installing via FastDesk-Setup-x64.exe registers FastDeskService (Session 0), maintaining capture across Winlogon transitions and optionally unlocking Windows 11 in ~0.7s with locally encrypted credentials.",
        },
        {
          id: "mac-win-ctrlc",
          category: "platform",
          q: "On Mac controlling Windows, will Cmd+C break Ctrl+C inside remote terminals?",
          a: "No. FastDesk's 2×2 shortcut matrix translates Cmd+C/V/F/S into Windows Ctrl while passing physical control+C straight through to Windows Terminal, PowerShell, and WSL untouched.",
        },
      ],
    },

    footerCard: {
      title: "Inspect the Source or Return to Live Demo",
      desc: "FastDesk Core, Sidecar, P2P tunnel, mobile FFI, and installers are open source under GPL-3.0.",
      primaryCta: "Back to Interactive Desktop Demo",
      links: [
        { label: "GitHub Repository & Build Guide", href: "https://github.com/PineappleEater/FastDesk" },
        { label: "All Releases & SHA256SUMS", href: "https://github.com/PineappleEater/FastDesk/releases/latest" },
        { label: "Report Security Vulnerability", href: "https://github.com/PineappleEater/FastDesk/security/advisories/new" },
      ],
    },
  },
};

export interface DocsSearchEntry {
  id: string;
  title: string;
  excerpt: string;
  sectionId: DocsSectionId;
  sectionLabel: string;
  platformTab?: PlatformId;
  relayTab?: RelayTabId;
  faqId?: string;
}

export function buildSearchIndex(lang: Lang): DocsSearchEntry[] {
  const c = DOCS_CONTENT[lang];
  const sectionLabelMap = new Map<DocsSectionId, string>();
  for (const g of c.tocGroups) {
    for (const item of g.items) sectionLabelMap.set(item.id, item.label);
  }
  const entries: DocsSearchEntry[] = [];

  for (const p of c.quickstart.platforms) {
    entries.push({
      id: `platform-${p.id}`,
      title: `${p.label} · ${p.artifact}`,
      excerpt: `${p.requirements} ${p.checklist.join(" ")}`,
      sectionId: "quickstart",
      sectionLabel: sectionLabelMap.get("quickstart") || "",
      platformTab: p.id,
    });
  }

  for (const card of c.displayModes.cards) {
    entries.push({
      id: `display-${card.title}`,
      title: card.title,
      excerpt: `${card.desc} ${card.specs.join(" ")}`,
      sectionId: "display-modes",
      sectionLabel: sectionLabelMap.get("display-modes") || "",
    });
  }

  for (const row of c.inputMobile.matrixRows) {
    entries.push({
      id: `input-${row[0]}`,
      title: row[0],
      excerpt: `${row[1]} ${row[2]}`,
      sectionId: "input-mobile",
      sectionLabel: sectionLabelMap.get("input-mobile") || "",
    });
  }

  for (const row of c.compatibility.matrixRows) {
    entries.push({
      id: `compat-${row.platform}`,
      title: row.platform,
      excerpt: `${row.status} ${row.detail}`,
      sectionId: "compatibility",
      sectionLabel: sectionLabelMap.get("compatibility") || "",
    });
  }

  for (const r of c.relay.tabs) {
    entries.push({
      id: `relay-${r.id}`,
      title: r.label,
      excerpt: `${r.summary} ${r.code || ""} ${r.bullets.join(" ")}`,
      sectionId: "relay",
      sectionLabel: sectionLabelMap.get("relay") || "",
      relayTab: r.id,
    });
  }

  for (const p of c.security.portsRows) {
    entries.push({
      id: `port-${p[0]}`,
      title: `${p[0]} · ${p[1]}`,
      excerpt: `${p[2]} ${p[3]}`,
      sectionId: "security",
      sectionLabel: sectionLabelMap.get("security") || "",
    });
  }

  for (const item of c.faq.items) {
    entries.push({
      id: `faq-${item.id}`,
      title: item.q,
      excerpt: item.a,
      sectionId: "faq",
      sectionLabel: sectionLabelMap.get("faq") || "",
      faqId: item.id,
    });
  }

  return entries;
}
