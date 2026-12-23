import type { Lang } from "./i18n";

export type DocsSectionId =
  | "quickstart"
  | "display-modes"
  | "input-mobile"
  | "architecture"
  | "compare"
  | "relay"
  | "faq";

export type PlatformId = "mac" | "windows" | "ios" | "android";
export type RelayTabId = "script" | "firewall" | "ops";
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
  versionLabel: string;
  searchPlaceholder: string;
  searchHint: string;
  searchNoResults: string;
  tocGroups: {
    groupTitle: string;
    items: { id: DocsSectionId; label: string }[];
  }[];
  copyLabel: string;
  copiedLabel: string;

  quickstart: {
    heading: string;
    lead: string;
    steps: { num: string; title: string; desc: string }[];
    platformHeading: string;
    platforms: DocsPlatformGuide[];
  };

  displayModes: {
    heading: string;
    lead: string;
    cards: { tag: string; title: string; desc: string; specs: string[] }[];
    presetTableTitle: string;
    presetHeaders: [string, string, string, string];
    presetRows: [string, string, string, string][];
    callout: DocsCalloutData;
  };

  inputMobile: {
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
    heading: string;
    lead: string;
    routesTitle: string;
    routes: { order: string; title: string; rtt: string; detail: string }[];
    compatTitle: string;
    compatLead: string;
    compatHeaders: [string, string, string];
    compatRows: {
      platform: string;
      status: string;
      tone: "verified" | "auto" | "relay";
      detail: string;
    }[];
  };

  relay: {
    heading: string;
    lead: string;
    privacyCards: { title: string; desc: string }[];
    disclosure: DocsCalloutData;
    labTitle: string;
    labDesc: string;
    relayGuideHeading: string;
    relayGuideLead: string;
    tabs: DocsRelayTab[];
  };

  faq: {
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
    versionLabel: "v0.3.21",
    searchPlaceholder: "搜索权限、虚拟屏、快捷键或中继...",
    searchHint: "/",
    searchNoResults: "没有找到相关说明，试试输入 macOS、虚拟屏、快捷键、4:4:4 或中继。",
    tocGroups: [
      {
        groupTitle: "开始使用",
        items: [
          { id: "quickstart", label: "安装与首次连接" },
          { id: "display-modes", label: "屏幕、画质与防窥" },
          { id: "input-mobile", label: "快捷键、工具与手机" },
        ],
      },
      {
        groupTitle: "了解 FastDesk",
        items: [
          { id: "architecture", label: "流畅原理与设备兼容" },
          { id: "compare", label: "与常见远控的差异" },
        ],
      },
      {
        groupTitle: "隐私与排障",
        items: [
          { id: "relay", label: "隐私安全与自建中继" },
          { id: "faq", label: "常见问题与排查" },
        ],
      },
    ],
    copyLabel: "复制",
    copiedLabel: "已复制",

    quickstart: {
      heading: "安装与首次连接",
      lead: "电脑端安装同一份程序即可互相控制，不区分「主控版」和「被控版」；手机与平板用作遥控端。",
      steps: [
        {
          num: "01",
          title: "下载并安装 FastDesk",
          desc: "Mac 和 Windows 安装包已自带 120Hz 画面传输与后台被控服务，不需要另外安装或配置其他串流软件。",
        },
        {
          num: "02",
          title: "扫码添加另一台设备",
          desc: "在第一台电脑点「添加设备」，用另一台设备扫码或粘贴邀请。第一台电脑会弹窗询问，确认两边的 8 位代码相同后点「允许」。邀请 5 分钟内有效，无需注册账号。",
        },
        {
          num: "03",
          title: "点击设备即刻直连",
          desc: "同一 Wi-Fi、校园网或跨运营商网络会自动选择最近路线直连，连上后直接开启 120Hz 与 4:4:4 真彩。",
        },
      ],
      platformHeading: "各平台安装与权限设置",
      platforms: [
        {
          id: "mac",
          label: "macOS",
          artifact: "FastDesk-macOS-arm64.dmg",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg",
          requirements: "支持 macOS 13 及以上版本，Apple Silicon（M 系列芯片）体验最佳",
          checklist: [
            "将 FastDesk 拖进「应用程序」打开；如系统提示来自未识别开发者，打开「系统设置 → 隐私与安全性」拉到底部点一次「仍要打开」，或在终端运行下方命令。",
            "如果你想远程控制这台 Mac，请按弹窗引导开启「屏幕录制」与「辅助功能」两项系统权限，否则只能看画面或无法移动鼠标。",
            "只用这台 Mac 去控制别的电脑时，不需要额外授权即可直接连接。",
          ],
          code: {
            title: "如遇系统拦截，可在终端运行一次放行命令（可选）",
            content: "xattr -cr /Applications/FastDesk.app",
          },
          callout: {
            tone: "info",
            title: "Apple Silicon 与 Intel 机型说明",
            body: "M 系列芯片 Mac 完整支持 120Hz 与 10-bit 4:4:4 原生编解码；较早的 Intel Mac 也能正常连接使用，系统会自动匹配它支持的流畅清晰度，不会黑屏或报错。",
          },
        },
        {
          id: "windows",
          label: "Windows",
          artifact: "FastDesk-Setup-x64.exe",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe",
          secondaryArtifact: "FastDesk-Windows-x64.zip（便携免安装版）",
          requirements: "支持 Windows 10 / 11（64 位），推荐带有独立显卡或较新核显的电脑",
          checklist: [
            "推荐直接运行安装向导 FastDesk-Setup-x64.exe，它会自动配置开机后台服务、虚拟屏驱动以及锁屏画面保持，装完就能随时被连。",
            "即便台式机没接显示器或笔记本合上了盖子，连入后也会按你手里电脑或 iPad 的屏幕比例自动点亮一块 120Hz 虚拟屏，断开后自动还原。",
            "若希望连到处于 Windows 11 锁屏状态的电脑时直接进入桌面，可在工作区安全设置中保存一次本机解锁密码（仅在本机加密保存，约 0.7 秒自动完成解锁）。",
          ],
          callout: {
            tone: "tip",
            title: "安装包和便携版（.zip）怎么选？",
            body: "如果这台电脑只用来控制别人，解压便携版即可运行；如果需要长期在后台被控制，并用到虚拟屏、防窥与锁屏解锁，请使用标准安装包。",
          },
        },
        {
          id: "ios",
          label: "iOS / iPadOS",
          artifact: "FastDesk-iOS.ipa",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa",
          requirements: "支持 iPhone 与 iPad（iOS 16 及以上版本）",
          checklist: [
            "目前提供未上架 App Store 的测试安装包（.ipa），可使用自己的免费 Apple ID 通过 Sideloadly、AltStore 或 SideStore 安装到手机或 iPad。",
            "在电脑上点「添加设备」显示二维码，用手机上的 FastDesk 扫码，再在电脑上核对代码并点「允许」。",
            "控制栏固定在画面旁边，不遮挡画面。竖屏在下方，横屏在左侧，也支持外接键盘和鼠标。",
          ],
          callout: {
            tone: "info",
            title: "证书续期小贴士",
            body: "通过免费 Apple ID 侧载安装后，使用 SideStore 可在连接 Wi-Fi 时顺手续签证书，不必每周插线连接电脑。",
          },
        },
        {
          id: "android",
          label: "Android",
          artifact: "FastDesk-Android-universal.apk",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk",
          requirements: "支持 Android 8.0 及以上手机与平板设备",
          checklist: [
            "下载并安装 APK（首次安装按系统提示允许来自当前来源的应用即可），在电脑上点「添加设备」，用手机扫码，再在电脑上核对代码并点「允许」。",
            "同一 Wi-Fi 下会毫秒级直连；出门使用 4G/5G 热点时会自动寻找直连通道，尽量绕开慢速公网中转。",
            "连接后点哪里就点击哪里。键盘、触控板和其他功能都在画面旁边的控制栏里。",
          ],
          callout: {
            tone: "info",
            title: "升级安装",
            body: "应用会提示新版本，下载后直接覆盖安装，配对关系会保留。如果从早期的测试签名版本升级时提示签名冲突，需要先卸载旧版再重新配对，卸载前请备份工作区口令。",
          },
        },
      ],
    },

    displayModes: {
      heading: "屏幕、画质与防窥",
      lead: "从合盖远程写代码、在办公室防同事偷窥，到双屏同看与高铁弱网救场，所有设置都在顶栏控制中心实时生效，不断开连接。",
      cards: [
        {
          tag: "默认推荐",
          title: "虚拟屏：自动适配你的屏幕比例与 120Hz",
          desc: "连接 Windows 电脑时，FastDesk 会默认开启一块与你手头设备分辨率、刷新率一致的虚拟屏，同时熄灭远端物理屏。就算远端台式机没插显示器或笔记本合了盖，也能满屏高刷办公。",
          specs: ["不留黑边", "合盖可用", "断开自动还原"],
        },
        {
          tag: "防窥保护",
          title: "物理屏与防窥",
          desc: "如果正在用远端的物理显示器，可以随时点击顶部工具栏的盾牌按钮打开防窥：远端主机实体屏幕瞬间变成全黑，而你的电脑和手机窗口里画面丝毫不受影响，工作结束点一下即可恢复。",
          specs: ["即时黑屏", "仅本端可见", "随时一键恢复"],
        },
        {
          tag: "多显示器",
          title: "顶栏快捷切屏、独立副屏窗与逐屏开关",
          desc: "如果远端电脑接了多块屏幕，顶栏会自动列出所有屏幕标签，点一下毫秒切换；右键还能把副屏拆成第二个独立窗口，拖到你手边自己的副屏上双屏对照看。不需要某块屏时也能在控制中心单独关掉。",
          specs: ["毫秒切换", "双窗并排", "支持逐屏开关"],
        },
        {
          tag: "画质与流畅度",
          title: "10-bit 4:4:4 真彩与弱网防卡顿调节",
          desc: "FastDesk 默认传输无损色彩分辨率的 4:4:4 画面，确保深色代码编辑器里的红字、蓝字和小号中文边缘同样清晰；如果出差时手机热点抖动，可以在控制中心随时切成省流模式或开启弱网保护。",
          specs: ["红字锐利", "最高 120Hz", "弱网不断连"],
        },
      ],
      presetTableTitle: "不同场景推荐怎么调？",
      presetHeaders: ["日常场景", "显示模式", "画质与色度建议", "顺手建议"],
      presetRows: [
        ["日常写代码 / 看文档 / 改设计图", "虚拟屏 · 自动适配比例", "120Hz + 10-bit 4:4:4 真彩（默认）", "代码与小号中文最清晰，不需要改设置"],
        ["办公室 / 实验室临时远程操控主机", "物理屏", "10-bit 4:4:4 真彩", "在顶栏开启防窥，旁人看不到画面"],
        ["边写代码边盯终端 / 双屏看论文", "主窗口 + 弹出独立副屏窗", "10-bit 4:4:4 真彩", "把第二块远端屏拖到本机外接显示器"],
        ["高铁 / 户外手机热点网络不稳", "虚拟屏 · 适当调低分辨率", "4:2:0 省流 + 开启弱网容错", "配合静止降帧功能更省流量且更跟手"],
      ],
      callout: {
        tone: "info",
        title: "双显卡游戏本也能跑满高刷",
        body: "针对核显连屏幕、独显做编码的双显卡笔记本电脑，新版在物理屏模式下专门优化了显存读取与传输节奏，画面流畅度从早先的不足 40 帧提升到 110 帧以上，不再一卡一顿。",
      },
    },

    inputMobile: {
      heading: "快捷键、工具与手机操作",
      lead: "既保留你用顺手的复制粘贴快捷键，又保护程序员在终端里习惯使用的 Ctrl 组合键；自带文件传输、剪贴板和端口转发。",
      matrixHeaders: ["你的操作方向", "常用快捷键怎么变", "为什么这么设计"],
      matrixRows: [
        [
          "Mac 控制 Windows",
          "用左手熟悉的 Cmd + C/V/F/S/Z/W 等 18 个办公快捷键直接等于 Windows 的 Ctrl；而单独按物理键盘上的 Ctrl 键会原样送给 Windows（例如终端里的 Ctrl+C）。",
          "顺手复制粘贴写文档的同时，在终端里按 Ctrl+C 中断程序不会被误当成复制，本地 Cmd+Q/Tab 也会优先留在 Mac 上防误关窗口。",
        ],
        [
          "Windows 控制 Mac",
          "按 Windows 上的 Ctrl + 常用字母会自动对应成 Mac 的 Cmd 快捷键，Alt 键对应 Option。",
          "本地 Alt+Tab 切窗默认留在你手边的电脑；如果全屏沉浸需要全部键位送给远端，可以在控制中心打开原始直通模式。",
        ],
        [
          "Mac↔Mac 或 Win↔Win",
          "两边系统一致时，所有按键和修饰键原样送出。",
          "同样贴心地拦截了防误退的快捷键，全屏需要完全交出键盘时一键切换直通即可。",
        ],
      ],
      sessionShortcutsTitle: "连上之后好用的内置小工具与手势",
      sessionShortcuts: [
        { keys: ["⌃⌘1..9", "Ctrl+Alt+1..9"], desc: "在多块远端显示器之间毫秒热切换，不中断视频和声音" },
        { keys: ["顶栏图钉按钮"], desc: "切换顶部悬浮条是「常驻显示」还是全屏时「鼠标移到顶部才滑出」" },
        { keys: ["迷你观测窗口"], desc: "把远控窗口拉小至随手挂机尺寸时自动隐藏繁杂控件，保留干净画面" },
        { keys: ["控制台四大工具"], desc: "没打开全屏桌面也能直接在控制台双向收发文件、同步剪贴板文字/截图，并为每台设备保存端口转发规则（使用 SSH，断线自动重连）" },
      ],
      mobileTitle: "用手机或 iPad 怎么操作最顺手",
      mobileModes: [
        {
          title: "点哪里点哪里（默认直触）",
          badge: "手指直接点击",
          desc: "画面铺满整个手机或平板，点哪里就点击哪里，单指滑动翻页，长按是右键。画面上没有多余的按键。",
        },
        {
          title: "带左右键的触控板",
          badge: "适合点细小按钮",
          desc: "如果网页按钮或表格很小，在「操作」里换成触控板。单指移动光标，双指轻点是右键。按住左键再用另一根手指滑动，就能选文字或拖动窗口。",
        },
        {
          title: "系统键盘与电脑按键",
          badge: "随用随收起",
          desc: "点「键盘」就能用系统输入法打中文。上方两行电脑按键包括 Esc、Tab、Ctrl、Alt、Win、复制、粘贴和方向键。",
        },
      ],
    },

    architecture: {
      heading: "为什么更快更流畅，以及设备兼容性",
      lead: "普通远控软件要经过多道内存搬运和厂家中转服务器，而 FastDesk 直接走系统显卡通道点对点直传。",
      routesTitle: "系统会自动按这四步寻找最快的连接方式",
      routes: [
        { order: "第 1 步", title: "同局域网直连", rtt: "约 1 ms", detail: "在同一 Wi-Fi 或同一路由器下自动发现对方，用满本地局域网带宽，几乎无感延迟。" },
        { order: "第 2 步", title: "校园网 / 跨子网直通", rtt: "2–5 ms", detail: "自动绕开电脑上可能开着的梯子或全局代理网卡，校内或办公室跨网段直接通连。" },
        { order: "第 3 步", title: "公网点对点直连", rtt: "10–30 ms", detail: "出门在外跨运营商连接时，直接打通两台设备间的加密直连通道，通话途中如发现更近线路还会无感升档。" },
        { order: "第 4 步", title: "加密中继兜底", rtt: "视节点而定", detail: "直连失败时可通过公共或自建中继转发加密流量。" },
      ],
      compatTitle: "各设备支持情况一览",
      compatLead: "大多数常见 Windows、Mac 与手机都能开机即连；连接时程序会自动识别对方显卡支持的最佳画质。",
      compatHeaders: ["设备类型", "支持情况", "功能说明"],
      compatRows: [
        {
          platform: "Windows 11（NVIDIA 显卡）",
          status: "完整支持",
          tone: "verified",
          detail: "支持 120Hz 与 10-bit 4:4:4 原生硬件收发、虚拟屏、防窥、多屏 Tab、双窗口以及锁屏自动解锁。",
        },
        {
          platform: "Windows 10 / 11（Intel 核显 / AMD）",
          status: "核显已验证 / AMD 自适应",
          tone: "verified",
          detail: "在较新的 Intel 核显笔记本与工作站已验证流畅运行 120Hz 真彩硬解与硬件编码，旧显卡自动切回兼容清晰度。",
        },
        {
          platform: "Mac（Apple Silicon M 系列）",
          status: "完整支持",
          tone: "verified",
          detail: "同时支持作为主控和被控端，支持 120Hz 10-bit 4:4:4 零拷贝流畅画面、多显示器切换与独立副屏窗口。",
        },
        {
          platform: "Mac（Intel 芯片旧款）",
          status: "自动兼容适配",
          tone: "auto",
          detail: "连接时自动按本机硬件解码能力调整到最稳妥的清晰度与帧率档位，不花屏不闪退。",
        },
        {
          platform: "iPhone / iPad / Android",
          status: "移动端支持",
          tone: "verified",
          detail: "作为主控随时连接家里的 Windows 或 Mac，支持触控直点、触控板与虚拟键盘。",
        },
        {
          platform: "Linux 服务器",
          status: "可做私有中继",
          tone: "relay",
          detail: "可运行轻量化的私人中继程序来辅助内网穿透；Linux 桌面画面远控暂未推出。",
        },
      ],
    },

    relay: {
      heading: "隐私保护与可选自建中继",
      lead: "不需要注册和登录任何官方账号，只有你授权过的设备能认出彼此并接入。",
      privacyCards: [
        {
          title: "不设账号系统，本地保存口令",
          desc: "不会把你的邮箱、电脑名字或连接历史传给任何云端账号库；所有配对关系只存在你自己的设备里。",
        },
        {
          title: "125 位长口令防扫描 + 公钥确认",
          desc: "相比极容易被他人瞎猜碰巧撞上的 9 位数字连接码，FastDesk 使用 25 位字母数字组合口令配合每台机器独立的数字指纹，陌生设备即使拿到中继地址也连不进来。",
        },
        {
          title: "中继节点只能看到加密数据包",
          desc: "无论使用默认中继还是你自己部署的小服务器，中转方都完全看不到你的设备名、剪贴板文字或任何屏幕画面内容。",
        },
      ],
      disclosure: {
        tone: "info",
        title: "设备发现与中继转发分别设置",
        body: "FastDesk 优先直连。默认通过 http://39.108.69.118:3341 进行盲化设备发现，并启用深圳公共盲中继 http://39.108.69.118:3340。仅停用默认公共节点后，若没有可选节点或自动探测全部失败，仍可能使用 iroh 默认公共中继。桌面端的「仅点对点直连」关闭中继转发，设备发现与 STUN 探测仍可访问公共服务。",
      },
      labTitle: "现场生成并体验本地配对口令",
      labDesc: "这组长口令只留在你自己的电脑和手机之间；向外发送连接请求前，会在本地被转换为一串无法反推出真实口令的匿名房间标识。",
      relayGuideHeading: "三步部署个人专属盲中继（可选）",
      relayGuideLead: "默认配置无需自建服务器。如需自行管理转发和设备发现，可在 Linux 服务器上部署这两项服务。",
      tabs: [
        {
          id: "script",
          label: "01 一键脚本部署（推荐）",
          summary: "在自己电脑上运行仓库自带的安装脚本，它会自动检查云服务器上的 3340 和 3341 端口是否被现有网站占用了（绝对不会破坏已有服务），装好后输出一段 fastdesk:// 配置链接。",
          codeTitle: "在你自己电脑的终端执行（把 IP 和密钥换成你自己的服务器）",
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
            "如果是几个人合用并想限制月流量额度，把末尾改为 --require-token true 即可自动生成带配额的邀请码。",
            "手头有域名想走 HTTPS 加密域名访问时，额外加上 --domain relay.example.com 即可自动配置。",
            "脚本在 1GB 小内存服务器上会自动下载编好的成品程序直接运行，不会卡死你原有的服务。",
          ],
          callout: {
            tone: "tip",
            title: "没有克隆源码仓库怎么办？",
            body: "也可以直接去 GitHub Releases 页面下载 fastdesk-server-linux-x64 放到服务器里运行，或搭配自带小脚本把服务器 IP 拼成 fastdesk://relay?data=... 导入链接。",
          },
        },
        {
          id: "firewall",
          label: "02 放行云主机端口",
          summary: "脚本跑通后如果从本机还连不上中继，多半是云厂商控制台的安全组还没有打开对应端口，按你买的云服务器品牌放行这两个 TCP 端口即可：",
          codeTitle: "Linux 系统本机若开启了 UFW 防火墙，记得一起放通",
          code: `# 开放中继与发现端口
sudo ufw allow 3340/tcp && sudo ufw allow 3341/tcp

# 如果配了 Caddy 自动 HTTPS 域名反代，只开放 80 和 443 即可
sudo ufw allow 80/tcp && sudo ufw allow 443/tcp`,
          bullets: [
            "阿里云 / 腾讯云轻量应用服务器：进控制台「防火墙 / 安全组」放行 TCP 3340 和 3341。",
            "AWS Lightsail：在 Networking 页面的 IPv4 Firewall 里增加两条规则（TCP 3340 与 3341）。",
            "Oracle Cloud (OCI)：除了控制台安全列表加规则外，记得清理 Ubuntu 系统默认的 REJECT 防火墙规则。",
          ],
        },
        {
          id: "ops",
          label: "03 导入客户端与日常管理",
          summary: "在工作区设置的「自建中继服务器」中导入 fastdesk://relay?data=... 链接。导入会开启中继并保留已有节点。要使用私有节点，请手动选中它，停用公共节点，并确认「信令发现地址」指向自己的服务器。",
          codeTitle: "常用检查、看流量、看日志与完整卸载命令",
          code: `# 确认中继服务是否在线
curl -s --max-time 5 http://203.0.113.10:3341/health

# 如果开启了邀请码，查询该邀请码本月用了多少流量
curl -s --max-time 5 -H "X-Invite-Code: <TOKEN>" "http://203.0.113.10:3341/v1/quota"

# 查看服务端最近运行日志
ssh -o ConnectTimeout=5 ubuntu@203.0.113.10 "journalctl -u fastdesk-server -n 50 --no-pager"

# 以后不用了，一条命令干净卸载清理
bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10 --uninstall`,
          bullets: [
            "直连时，画面不经中继转发。设备发现和节点探测仍可能产生少量流量。",
          ],
        },
      ],
    },

    faq: {
      heading: "常见问题与故障排查",
      lead: "平时遇到最多的问题按分类整理在这里，点开就能看处理步骤。",
      categories: [
        { id: "all", label: "全部" },
        { id: "network", label: "连接与网络" },
        { id: "display", label: "画面与多屏" },
        { id: "platform", label: "系统权限与键鼠" },
      ],
      items: [
        {
          id: "why-free-120",
          category: "network",
          q: "为什么不收会员费，也能免费开放 120Hz 和 4:4:4 高清画质？",
          a: "FastDesk 没有为 120Hz 或 4:4:4 设置付费门槛。设备优先直连，直连时视频不占用中继带宽。实际帧率和色度取决于设备能力及网络状况。",
        },
        {
          id: "vpn-bypass",
          category: "network",
          q: "电脑上开着全局代理软件或公司 VPN，会影响连接速度吗？",
          a: "FastDesk 会在连接时主动探测本机真实物理网卡，尽量绕过代理软件直通局域网或校园网，防止视频流进出代理绕远路。如果你公司的 VPN 强行拦掉了所有外发本地网络包，建议给 FastDesk 配一条自建服务器中继或在代理里放行直连分流。",
        },
        {
          id: "collision",
          category: "network",
          q: "本地配对口令会不会和别人撞码？陌生人能连上我的电脑吗？",
          a: "不会。9 位短数字号在公网上有被别人扫号碰到的风险；FastDesk 生成的是 25 位高随机口令，并且每一台连进来的电脑还要过一遍你本地记录过的设备指纹。没有扫码授权或放进工作区白名单的陌生人，连你设备在线都看不到。",
        },
        {
          id: "when-relay",
          category: "network",
          q: "我什么时候需要自建中继服务器，一定要买域名吗？",
          a: "默认配置已提供公共中继。若要自行管理转发路径，可以部署私有节点。服务可使用公网 IP，也可配置域名。",
        },
        {
          id: "headless-windows",
          category: "display",
          q: "Windows 台式机没插显示器或者笔记本合盖了，还能正常看和控吗？",
          a: "完全可以。安装包已经带了高清虚拟屏驱动，只要连上去，FastDesk 就会自动在远端新建一块和你手上屏幕比例一样的 120Hz 虚拟屏，断开后又会自动恢复原状，不需要去买显卡欺骗器。",
        },
        {
          id: "privacy-blackout",
          category: "display",
          q: "在物理屏下开启防窥后，中途断网会一直黑着吗？",
          a: "不会。主机端只要察觉到连接断开，就会立刻自动把物理屏亮度与画面恢复正常；在连着的时候，你也能随时点顶部工具条里亮起的盾牌按钮取消黑屏。",
        },
        {
          id: "mac-444-blur",
          category: "display",
          q: "为什么有的旧电脑连上去不是 4:4:4 真彩或者帧率没到 120？",
          a: "建立连接时双方会自动检测显卡硬解能力：新款 Apple Silicon Mac、NVIDIA 显卡和较新的 Intel 核显电脑都会自动开满 120Hz 真彩 4:4:4；若是老旧电脑或部分不支持 4:4:4 硬解的芯片，程序会自动切到兼容清晰的档位以防闪退或卡顿，你随时能在控制中心查看当前档位。",
        },
        {
          id: "mac-gatekeeper",
          category: "platform",
          q: "macOS 打开提示「无法验证开发者」，或者连上后能看画面却点不动鼠标？",
          a: "因为测试版本暂未送交苹果官方公证，首次请在「系统设置 → 隐私与安全性」拉到底点击一次「仍要打开」（或在终端运行下面的命令）。能看画面却点不动鼠标，请同一栏里进入「辅助功能」，把 FastDesk 开关打开即可；每次更新覆盖安装新版本后如遇到失效，可以关掉再重开一次勾选。",
          commandTitle: "macOS 终端放行命令",
          command: "xattr -cr /Applications/FastDesk.app",
        },
        {
          id: "win-lockscreen",
          category: "platform",
          q: "Windows 处在于锁屏界面，或者弹出系统管理员（UAC）确认窗时能控吗？",
          a: "只要安装时跑的是标准安装包（FastDesk-Setup-x64.exe），后台服务就能顺利接管锁屏界面和管理员权限弹窗；若事先在工作区保存了本机解锁凭据，连上锁屏桌面后还会自动帮你敲密码进桌面。",
        },
        {
          id: "mac-win-ctrlc",
          category: "platform",
          q: "用 Mac 远程控制 Windows 写代码时，想在终端按 Ctrl+C 会不会被当成复制？",
          a: "不会。Mac 上的左手 Cmd + C/V 会贴心地帮你自动变成 Windows 复制粘贴；而你专门去按左下角的 control + C 时，它会一模一样地变成终端里的中断快捷键，不会影响你在控制台或 WSL 里干活。",
        },
      ],
    },

    footerCard: {
      title: "想回到产品主页试玩，或者直接看代码？",
      desc: "FastDesk 所有桌面端、移动端与自建中继源码均已完全开源，安装包与校验文件同步发布在 GitHub Releases。",
      primaryCta: "回到首页试玩交互桌面",
      links: [
        { label: "GitHub 开源仓库", href: "https://github.com/PineappleEater/FastDesk" },
        { label: "下载安装包与 SHA256", href: "https://github.com/PineappleEater/FastDesk/releases/latest" },
        { label: "提交安全或使用反馈", href: "https://github.com/PineappleEater/FastDesk/issues" },
      ],
    },
  },

  en: {
    versionLabel: "v0.3.21",
    searchPlaceholder: "Search setup, virtual display, shortcuts...",
    searchHint: "/",
    searchNoResults: "No matching guide found. Try macOS, virtual display, shortcuts, 4:4:4, or relay.",
    tocGroups: [
      {
        groupTitle: "Getting Started",
        items: [
          { id: "quickstart", label: "Install & First Connect" },
          { id: "display-modes", label: "Displays, Quality & Privacy" },
          { id: "input-mobile", label: "Shortcuts, Tools & Mobile" },
        ],
      },
      {
        groupTitle: "How It Works",
        items: [
          { id: "architecture", label: "Speed & Device Support" },
          { id: "compare", label: "vs. Other Remote Tools" },
        ],
      },
      {
        groupTitle: "Privacy & Help",
        items: [
          { id: "relay", label: "Privacy & Private Relay" },
          { id: "faq", label: "FAQ & Troubleshooting" },
        ],
      },
    ],
    copyLabel: "Copy",
    copiedLabel: "Copied",

    quickstart: {
      heading: "Install & First Connection",
      lead: "Install the same FastDesk app on Mac and Windows to control either machine both ways; use iOS or Android to control your desktops from mobile.",
      steps: [
        {
          num: "01",
          title: "Install FastDesk",
          desc: "Desktop installers bundle both the controller and background host with built-in 120Hz streaming—no extra server setup needed.",
        },
        {
          num: "02",
          title: "Add Your Other Device",
          desc: "Choose Add Device on the first computer, then scan the QR code or paste the invitation on the other device. The first computer asks you to compare an eight-character code and choose Allow. Invitations last five minutes, and no account is needed.",
        },
        {
          num: "03",
          title: "Click to Connect Directly",
          desc: "FastDesk automatically picks the shortest direct path over Wi-Fi, campus network, or cross-ISP P2P with 120Hz and 4:4:4 enabled.",
        },
      ],
      platformHeading: "Platform Setup & Permissions",
      platforms: [
        {
          id: "mac",
          label: "macOS",
          artifact: "FastDesk-macOS-arm64.dmg",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-macOS-arm64.dmg",
          requirements: "macOS 13 or later · Apple Silicon recommended for full 120Hz 10-bit 4:4:4",
          checklist: [
            "Drag FastDesk into Applications. If macOS warns about an unverified preview build, click Open Anyway once under System Settings -> Privacy & Security, or run the command below.",
            "If you want to control this Mac remotely, enable both Screen Recording and Accessibility when prompted so display capture and mouse/keyboard control work properly.",
            "When using your Mac strictly as a controller to access other computers, no special hosting permissions are required.",
          ],
          code: {
            title: "Optional: allow opening unsigned macOS build via Terminal",
            content: "xattr -cr /Applications/FastDesk.app",
          },
          callout: {
            tone: "info",
            title: "Apple Silicon vs. older Intel Macs",
            body: "M-series Macs run full 120Hz 10-bit 4:4:4 natively. Older Intel Macs connect reliably as well and automatically switch to the highest smooth mode their hardware supports.",
          },
        },
        {
          id: "windows",
          label: "Windows",
          artifact: "FastDesk-Setup-x64.exe",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Setup-x64.exe",
          secondaryArtifact: "FastDesk-Windows-x64.zip (Portable)",
          requirements: "Windows 10 / 11 (64-bit) · Recommended on NVIDIA, Intel, or AMD GPUs",
          checklist: [
            "Run FastDesk-Setup-x64.exe so the background host service, virtual display driver, and lock-screen access are registered automatically.",
            "Even if your desktop PC has no monitor plugged in or a laptop lid is closed, FastDesk adds a matched 120Hz virtual display when you connect and restores displays on disconnect.",
            "Optional: save a locally encrypted unlock credential in Workspace Settings to unlock a Windows 11 lock screen in ~0.7s.",
          ],
          callout: {
            tone: "tip",
            title: "Installer vs. Portable .zip",
            body: "Use the Portable .zip if you only want to control another computer temporarily. Use the full .exe installer on any PC you plan to control remotely.",
          },
        },
        {
          id: "ios",
          label: "iOS / iPadOS",
          artifact: "FastDesk-iOS.ipa",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-iOS.ipa",
          requirements: "iPhone and iPad running iOS 16 or later",
          checklist: [
            "Download the unsigned .ipa release and sideload it with a free Apple ID via Sideloadly, AltStore, or SideStore.",
            "Choose Add Device on your computer to show the QR code, scan it in FastDesk on the phone, then compare the code and choose Allow on the computer.",
            "The controls stay beside the picture, below it in portrait and at the left in landscape. Hardware keyboards and mice work too.",
          ],
          callout: {
            tone: "info",
            title: "Easy Wi-Fi Refresh",
            body: "With SideStore, free Apple ID sideloads refresh effortlessly over Wi-Fi every 7 days without plugging into a computer.",
          },
        },
        {
          id: "android",
          label: "Android",
          artifact: "FastDesk-Android-universal.apk",
          artifactHref: "https://github.com/PineappleEater/FastDesk/releases/latest/download/FastDesk-Android-universal.apk",
          requirements: "Android 8.0 or later",
          checklist: [
            "Install the universal APK directly (allow installing from your browser/files app when prompted), scan the QR code from Add Device on your computer, then compare the code and choose Allow there.",
            "Connects directly on the same Wi-Fi and automatically negotiates fast peer-to-peer links over cellular or external networks.",
            "Tap anywhere on the remote desktop to click there. The keyboard, the trackpad and everything else are in the bar beside the picture.",
          ],
          callout: {
            tone: "info",
            title: "Updating the App",
            body: "FastDesk offers new versions in the app and installs them over the old one, keeping your pairings. If Android reports a signature conflict with a very early preview build, back up your workspace passphrase, uninstall it and pair again.",
          },
        },
      ],
    },

    displayModes: {
      heading: "Displays, Picture Quality & Privacy",
      lead: "Switch between the virtual display, physical monitors, privacy screen, multi-display tabs, and quality tiers anytime without disconnecting.",
      cards: [
        {
          tag: "Default",
          title: "Virtual Display: Matches Your Screen at 120Hz",
          desc: "When connecting to Windows, FastDesk defaults to a virtual display matching your controller's exact aspect ratio and refresh rate while blanking the host's physical screens—even on headless PCs or closed laptops.",
          specs: ["Zero black bars", "Works headless", "Auto-restores displays"],
        },
        {
          tag: "Privacy",
          title: "Physical Monitors and Privacy Screen",
          desc: "Need to view the real physical display? Turn on Privacy Screen in the top bar anytime to turn the host's physical screen completely black while your remote window remains clear.",
          specs: ["Instant blackout", "Visible only to you", "One-click restore"],
        },
        {
          tag: "Multi-Monitor",
          title: "Instant Topbar Tabs, Dual Windows & Display Toggles",
          desc: "Every monitor on the host shows up as a crisp topbar tab. Click to swap displays instantly, pop a secondary screen out into its own window for dual-monitor setups, or toggle unused displays off inside Control Center.",
          specs: ["Instant swap", "Dual native windows", "Per-display toggles"],
        },
        {
          tag: "Clarity",
          title: "10-bit 4:4:4 True Color & Poor-Network Protection",
          desc: "Defaults to full 4:4:4 chroma so colored syntax and tiny CJK text never smear on dark themes. On shaky hotspots, switch cleanly to 4:2:0 or enable extra packet-loss protection live.",
          specs: ["Crisp red code", "Up to 120Hz", "Resilient on Wi-Fi"],
        },
      ],
      presetTableTitle: "Recommended Settings by Scenario",
      presetHeaders: ["Scenario", "Display Mode", "Quality & Chroma", "Helpful Tips"],
      presetRows: [
        ["Coding / Reading docs / Design work", "Virtual Display · Matched DPI", "120Hz + 10-bit 4:4:4 (Default)", "Sharpest fine typography out of the box"],
        ["Quick takeover in a shared office", "Physical Monitor", "10-bit 4:4:4 True Color", "Turn on Privacy Screen in the top bar so passersby see black"],
        ["Dual-screen IDE + terminal side-by-side", "Main Window + Popout Window", "10-bit 4:4:4 True Color", "Drag the popped-out 2nd screen onto your external monitor"],
        ["Train hotspot / unstable cellular connection", "Virtual Display · Scaled res", "4:2:0 Lite + Loss Protection", "Pair with static frame throttling to save data"],
      ],
      callout: {
        tone: "info",
        title: "Smooth 110+ fps on Dual-GPU Gaming Laptops Too",
        body: "Even on laptops where the internal display is wired to integrated graphics and encoding runs on a dedicated GPU, FastDesk optimizes capture pacing for 110+ fps instead of stuttering around 40 fps.",
      },
    },

    inputMobile: {
      heading: "Shortcuts, Tools & Mobile Control",
      lead: "Keep natural Cmd/Ctrl editing habits without breaking terminal shortcuts, plus built-in file transfer, clipboard sync, and port forwarding.",
      matrixHeaders: ["Direction", "How Shortcuts Behave", "Why It Helps"],
      matrixRows: [
        [
          "Mac -> Windows",
          "Left Cmd + A/B/C/F/I/K/L/N/O/P/R/S/T/V/W/X/Y/Z automatically maps to Windows Ctrl, while pressing physical Ctrl goes straight through unchanged (so Ctrl+C stays Ctrl+C).",
          "Paste effortlessly with Cmd+V without ever breaking Ctrl+C inside remote terminals, PowerShell, or WSL. Cmd+Q/Tab stays local by default.",
        ],
        [
          "Windows -> Mac",
          "Ctrl + common office letters map automatically to Mac Cmd shortcuts, and Alt maps to Option.",
          "Alt+Tab stays on your local PC by default so switching windows never surprises you; toggle Passthrough in Control Center anytime.",
        ],
        [
          "Same OS (Mac<->Mac / Win<->Win)",
          "Every key and modifier passes straight through 1:1.",
          "Local anti-quit guards stay active in standard mode unless raw Passthrough is turned on.",
        ],
      ],
      sessionShortcutsTitle: "Handy Session Shortcuts & Console Tools",
      sessionShortcuts: [
        { keys: ["⌃⌘1..9", "Ctrl+Alt+1..9"], desc: "Jump across connected host displays instantly without reconnecting" },
        { keys: ["Topbar Pin Button"], desc: "Keep the glass topbar pinned or auto-hide it cleanly at the top edge in fullscreen" },
        { keys: ["Mini Window Mode"], desc: "Shrink the window for side-by-side monitoring with controls neatly tucked away" },
        { keys: ["Console Utilities"], desc: "Transfer folders/files, sync text or screenshots, and save port forwarding rules per device even before opening video. Forwarding uses SSH and reconnects after a drop" },
      ],
      mobileTitle: "Controlling Desktops from Phone & iPad",
      mobileModes: [
        {
          title: "Direct Touch (Default)",
          badge: "Tap Anywhere",
          desc: "Tap anywhere to click there, slide one finger to scroll and hold for a right-click. No buttons cover the picture.",
        },
        {
          title: "Trackpad with Mouse Keys",
          badge: "Tiny UI Targets",
          desc: "Switch to the trackpad under Input. Slide to move the pointer and tap with two fingers to right-click. Hold the left key and slide with another finger to select text or move a window.",
        },
        {
          title: "System Keyboard & PC Keys",
          badge: "Expandable Dock",
          desc: "Type with your system keyboard, including Chinese input. Two rows of PC keys above it have Esc, Tab, Ctrl, Alt, Win, Copy, Paste and arrows.",
        },
      ],
    },

    architecture: {
      heading: "Why It Feels Fast & Which Devices Work",
      lead: "Conventional tools copy frames through system RAM and route them through paid cloud servers. FastDesk sends hardware-encoded frames straight over direct encrypted links.",
      routesTitle: "Automatic 4-Step Route Selection",
      routes: [
        { order: "Step 1", title: "Same Wi-Fi / LAN", rtt: "~1 ms", detail: "Finds peers on your local network immediately for near-zero latency and full LAN speed." },
        { order: "Step 2", title: "Campus / Office Subnet", rtt: "2–5 ms", detail: "Picks physical network interfaces directly to avoid detours through system proxies or VPNs." },
        { order: "Step 3", title: "Direct Internet P2P", rtt: "10–30 ms", detail: "Builds a direct encrypted tunnel across ISPs and upgrades automatically if a shorter path appears." },
        { order: "Step 4", title: "Encrypted Relay Backup", rtt: "By node", detail: "A public or self-hosted relay can forward encrypted traffic when a direct connection fails." },
      ],
      compatTitle: "Device & GPU Compatibility",
      compatLead: "FastDesk negotiates the best hardware decode profile each machine supports on every connect.",
      compatHeaders: ["Device", "Support", "What Works"],
      compatRows: [
        {
          platform: "Windows 11 (NVIDIA RTX)",
          status: "Full Support",
          tone: "verified",
          detail: "Full 120Hz 10-bit 4:4:4 encode & decode, virtual display, privacy screen, dual windows, and ~0.7s lock-screen unlock.",
        },
        {
          platform: "Windows 10 / 11 (Intel iGPU / AMD)",
          status: "Intel Verified / AMD Auto",
          tone: "verified",
          detail: "Hardware HEVC/H.264 encode and true 4:4:4 hardware decode verified on recent Intel Core Ultra iGPUs, with automatic fallback on older GPUs.",
        },
        {
          platform: "Mac (Apple Silicon M-Series)",
          status: "Full Support",
          tone: "verified",
          detail: "Acts as both controller and host with full 120Hz 10-bit 4:4:4 clarity, multi-monitor tabs, and independent auxiliary windows.",
        },
        {
          platform: "Mac (Intel)",
          status: "Auto-Adapted",
          tone: "auto",
          detail: "Connects cleanly by automatically matching 4:2:0 or H.264 profiles supported by older Intel hardware decoders.",
        },
        {
          platform: "iPhone / iPad / Android",
          status: "Mobile Client",
          tone: "verified",
          detail: "Native mobile controllers with hardware decoding, direct touch, trackpad mouse, and virtual shortcut bar.",
        },
        {
          platform: "Linux Server",
          status: "Private Relay Only",
          tone: "relay",
          detail: "Runs the lightweight blind relay binary for strict networks; Linux desktop GUI is not supported yet.",
        },
      ],
    },

    relay: {
      heading: "Privacy & Optional Private Relay",
      lead: "Pair devices with a local workspace secret. The discovery service receives encrypted device announcements, and no account is required.",
      privacyCards: [
        {
          title: "No Accounts Required",
          desc: "Device lists and pairing secrets stay strictly on your own machines rather than living in a vendor cloud database.",
        },
        {
          title: "125-bit Secret + Device Allowlist",
          desc: "Unlike short 9-digit codes that bots can guess on shared servers, FastDesk uses a 25-character passphrase plus per-device cryptographic verification.",
        },
        {
          title: "Blind Relay Sees Ciphertext Only",
          desc: "Whether using default hole-punching signaling or your own VPS relay, relays cannot read machine names, clipboards, or screen contents.",
        },
      ],
      disclosure: {
        tone: "info",
        title: "Device discovery and relay forwarding have separate settings",
        body: "FastDesk prefers direct connections. It uses http://39.108.69.118:3341 for blinded discovery and enables the Shenzhen public relay http://39.108.69.118:3340 by default. If no candidates remain or all automatic probes fail, the desktop client can use iroh public relays. Direct P2P Only disables forwarding. Discovery and STUN probes may still contact public servers.",
      },
      labTitle: "Try Generating a Local Pairing Secret",
      labDesc: "This secret stays strictly on your own devices. Before announcing on the network, it is transformed locally into an anonymous room ID that reveals nothing about your passphrase.",
      relayGuideHeading: "Optional: Host Your Own Blind Relay in 3 Steps",
      relayGuideLead: "The defaults work without your own server. To manage forwarding and discovery yourself, deploy both services on a Linux VPS.",
      tabs: [
        {
          id: "script",
          label: "01 One-Command Setup",
          summary: "Run the bundled script from your own computer. It checks ports 3340 and 3341 first without disturbing existing web services, sets up the tiny relay daemon, and prints an import link.",
          codeTitle: "Run from your local terminal (replace host & key)",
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
            "Pass --require-token true to issue invite tokens with monthly bandwidth quotas when sharing with teammates.",
            "Pass --domain relay.example.com if you prefer HTTPS over a custom domain.",
            "On 1 GB VPS instances, the script downloads a prebuilt binary cleanly without heavy source builds.",
          ],
          callout: {
            tone: "tip",
            title: "Prefer not cloning the repo?",
            body: "Grab fastdesk-server-linux-x64 from GitHub Releases directly and paste your server's fastdesk://relay?data=... link inside Workspace Settings.",
          },
        },
        {
          id: "firewall",
          label: "02 Open Server Ports",
          summary: "If your VPS runs locally but remote devices cannot reach it yet, allow TCP ports 3340 and 3341 in both Linux UFW and your cloud provider's firewall.",
          codeTitle: "Linux UFW commands",
          code: `# Allow direct Relay & Rendezvous TCP ports
sudo ufw allow 3340/tcp && sudo ufw allow 3341/tcp

# Or 80/443 only when fronting with HTTPS domain proxy
sudo ufw allow 80/tcp && sudo ufw allow 443/tcp`,
          bullets: [
            "Aliyun / Tencent Cloud: Firewall / Security Group -> allow inbound TCP 3340 & 3341.",
            "AWS Lightsail: Networking -> IPv4 Firewall -> allow TCP 3340 & 3341.",
            "Oracle Cloud (OCI): Allow 3340 & 3341 in VCN Security List and clear Ubuntu's default iptables REJECT rule.",
          ],
        },
        {
          id: "ops",
          label: "03 Import & Everyday Checks",
          summary: "Import the fastdesk://relay?data=... link under Workspace Settings → Self-Hosted Relay. Import enables relaying and keeps existing nodes. Select your private node in manual mode, disable public nodes and check that the Rendezvous Discovery URL points to your server.",
          codeTitle: "Check health, invite quota, logs, or uninstall cleanly",
          code: `# Check if relay service is healthy
curl -s --max-time 5 http://203.0.113.10:3341/health

# Check monthly traffic for an invite token
curl -s --max-time 5 -H "X-Invite-Code: <TOKEN>" "http://203.0.113.10:3341/v1/quota"

# Read recent relay logs
ssh -o ConnectTimeout=5 ubuntu@203.0.113.10 "journalctl -u fastdesk-server -n 50 --no-pager"

# Cleanly remove relay from VPS anytime
bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10 --uninstall`,
          bullets: [
            "Direct connections keep video off the relay. Discovery and relay probes can still use a small amount of bandwidth.",
          ],
        },
      ],
    },

    faq: {
      heading: "FAQ & Troubleshooting",
      lead: "Practical answers to the questions people run into most often.",
      categories: [
        { id: "all", label: "All" },
        { id: "network", label: "Connections" },
        { id: "display", label: "Display & Audio" },
        { id: "platform", label: "OS & Permissions" },
      ],
      items: [
        {
          id: "why-free-120",
          category: "network",
          q: "Why are 120Hz and 4:4:4 completely free without subscriptions?",
          a: "FastDesk offers 120Hz and 4:4:4 without a paid tier. It prefers direct connections, which keep video off the relay. Actual frame rate and chroma depend on hardware and network conditions.",
        },
        {
          id: "vpn-bypass",
          category: "network",
          q: "Will a running proxy or VPN slow down FastDesk?",
          a: "FastDesk automatically probes your physical network interfaces first so local Wi-Fi and campus connections bypass system proxies cleanly. If a strict VPN blocks all non-tunnel traffic, point FastDesk to a private relay or exclude ports 3340/3341.",
        },
        {
          id: "collision",
          category: "network",
          q: "Can a stranger guess my connection code or see my computer?",
          a: "No. Unlike short numeric IDs, FastDesk uses a 25-character 125-bit local passphrase paired with per-device cryptographic allowlists—unapproved devices cannot see your host or start a session.",
        },
        {
          id: "when-relay",
          category: "network",
          q: "When do I actually need a private relay, and do I need a domain?",
          a: "The default configuration includes a public relay. You can host your own to control where relayed traffic goes. The service accepts a public IP address or a domain name.",
        },
        {
          id: "headless-windows",
          category: "display",
          q: "Can I control a monitorless Windows PC or closed-lid laptop at 120Hz?",
          a: "Yes. The installer includes a virtual display driver so FastDesk adds a matched 120Hz virtual display automatically, with no HDMI dummy plug required, restoring your real display setup when you leave.",
        },
        {
          id: "privacy-blackout",
          category: "display",
          q: "Will my host screen stay stuck black if I lose connection while Privacy Screen is on?",
          a: "No. The background service restores physical displays automatically if a session drops, and you can turn Privacy Screen off anytime from the top bar.",
        },
        {
          id: "mac-444-blur",
          category: "display",
          q: "Why did an older laptop connect in 4:2:0 instead of 4:4:4?",
          a: "FastDesk checks each client's hardware decoder automatically. Apple Silicon Macs and recent Windows GPUs unlock full 10-bit 4:4:4 out of the box, while older chips fall back safely to 4:2:0 or H.264 to stay smooth.",
        },
        {
          id: "mac-gatekeeper",
          category: "platform",
          q: "macOS blocks the app as unverified, or clicks don't respond on the Mac host—what do I check?",
          a: "Click Open Anyway once under System Settings -> Privacy & Security (or run the Terminal command below). If you can view the Mac screen but clicks do not register, enable both Screen Recording and Accessibility for FastDesk (re-toggle once after app updates if needed).",
          commandTitle: "Allow FastDesk in Terminal (optional)",
          command: "xattr -cr /Applications/FastDesk.app",
        },
        {
          id: "win-lockscreen",
          category: "platform",
          q: "Can FastDesk handle the Windows lock screen or admin prompts?",
          a: "Yes, when installed via FastDesk-Setup-x64.exe, the background service keeps capture alive through UAC prompts and lock screens—and optional locally saved credentials unlock Windows 11 in under a second.",
        },
        {
          id: "mac-win-ctrlc",
          category: "platform",
          q: "On Mac controlling Windows, will Cmd+C interfere with Ctrl+C in terminals?",
          a: "Never. Cmd+C sends Windows Copy while your physical control+C key passes straight through unchanged to Windows Terminal, PowerShell, and WSL.",
        },
      ],
    },

    footerCard: {
      title: "Ready to Try the Live Demo or Browse Source Code?",
      desc: "FastDesk's desktop clients, mobile core, and relay server are 100% open source with checksummed installers on GitHub Releases.",
      primaryCta: "Back to Interactive Desktop Demo",
      links: [
        { label: "GitHub Repository", href: "https://github.com/PineappleEater/FastDesk" },
        { label: "Downloads & SHA256", href: "https://github.com/PineappleEater/FastDesk/releases/latest" },
        { label: "Report an Issue", href: "https://github.com/PineappleEater/FastDesk/issues" },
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

  for (const row of c.architecture.compatRows) {
    entries.push({
      id: `compat-${row.platform}`,
      title: row.platform,
      excerpt: `${row.status} ${row.detail}`,
      sectionId: "architecture",
      sectionLabel: sectionLabelMap.get("architecture") || "",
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
