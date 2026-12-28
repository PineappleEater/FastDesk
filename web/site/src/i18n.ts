export type Lang = "zh" | "en";

export interface SiteCopy {
  pageTitle: string;
  pageDescription: string;
  nav: {
    quality: string;
    weak: string;
    phone: string;
    look: string;
    more: string;
    downloads: string;
    docs: string;
    menu: string;
    language: string;
    themeToDark: string;
    themeToLight: string;
  };
  privacy: {
    pageTitle: string;
    versionNote: string;
    title: string;
    lead: string;
    tocLabel: string;
    summaryCards: {
      title: string;
      desc: string;
    }[];
    appStoreCallout: {
      title: string;
      body: string;
    };
    overview: {
      heading: string;
      lead: string;
      bullets: string[];
    };
    encryption: {
      heading: string;
      lead: string;
      cards: {
        title: string;
        desc: string;
      }[];
      relayCallout: {
        title: string;
        body: string;
      };
    };
    permissions: {
      heading: string;
      lead: string;
      headers: [string, string, string];
      rows: {
        permission: string;
        purpose: string;
        boundary: string;
      }[];
    };
    transfer: {
      heading: string;
      lead: string;
      bullets: string[];
    };
    retention: {
      heading: string;
      lead: string;
      bullets: string[];
    };
    contact: {
      heading: string;
      lead: string;
      repoLabel: string;
      repoDesc: string;
      issuesLabel: string;
      issuesDesc: string;
    };
    footerCard: {
      repoLink: string;
      issuesLink: string;
    };
  };
  footer: {
    left: string;
    tagline: string;
    /** Plain text, or text with a link. */
    credits: (string | [string, string])[];
    columns: { title: string; links: [name: string, to: string][] }[];
  };
}

const PHOTO = "https://commons.wikimedia.org/wiki/File:Rainbow_Mountain_in_Zhangye_National_Geopark_in_Gansu_Province_in_China.jpg";
const CC_BY = "https://creativecommons.org/licenses/by/3.0/";

export const COPY: Record<Lang, SiteCopy> = {
  zh: {
    pageTitle: "FastDesk - 高画质开源远程桌面",
    pageDescription: "FastDesk 是一款开源远程桌面软件，针对高码率、高帧率画面、弱网连接与手机控制深度优化。支持 Windows、macOS、iOS、iPadOS 和 Android，免费使用。",
    nav: {
      quality: "画质",
      weak: "弱网",
      phone: "触控",
      look: "外观",
      more: "功能",
      downloads: "下载",
      docs: "文档",
      menu: "主导航",
      language: "Switch to English",
      themeToDark: "切换到深色",
      themeToLight: "切换到浅色",
    },
    privacy: {
      pageTitle: "隐私政策 · FastDesk",
      versionNote: "更新日期：2026-12-28 · FastDesk 全平台",
      title: "FastDesk 隐私政策",
      lead: "FastDesk 是一款以本地控制与端到端加密为核心的开源远程桌面软件。我们不设云端账号体系，不收集任何遥测或分析数据，所有连接密钥均仅保存在您自己的设备上。",
      tocLabel: "隐私政策目录",
      summaryCards: [
        {
          title: "无需注册云端账号",
          desc: "不要求手机号、邮箱或第三方登录；没有官方用户数据库，也不维护您的设备列表。",
        },
        {
          title: "无埋点、无分析、无广告",
          desc: "客户端不包含任何统计 SDK、崩溃上报追踪器、广告标识符或跨应用追踪代码。",
        },
        {
          title: "纯本地密钥与端到端直连",
          desc: "125-bit 配对口令与 Ed25519 设备公钥白名单全部在本地生成与校验，默认点对点加密通信。",
        },
      ],
      appStoreCallout: {
        title: "iOS 隐私清单",
        body: "应用内的 PrivacyInfo.xcprivacy 声明不进行追踪（NSPrivacyTracking = false）。设备发现服务会处理下文列出的连接信息。",
      },
      overview: {
        heading: "一、适用范围与零收集承诺",
        lead: "本政策适用于 FastDesk 的 macOS、Windows、iOS / iPadOS、Android 客户端，以及可选由用户自行部署的 fastdesk-server 中继程序。",
        bullets: [
          "不收集身份信息：FastDesk 不收集姓名、邮箱、电话号码、通讯录、地理位置或账户凭据。",
          "不收集使用遥测：我们不记录您的连接次数、会话时长、远端主机名、IP 历史或屏幕分辨率。",
          "不接入第三方分析与广告：应用内不集成 Google Analytics、Firebase、Sentry、广告联盟或任何第三方追踪 SDK。",
          "设备发现时，桌面主机会向信令服务发送派生的房间标识、端点 ID、加密的设备公告及其有效期。",
        ],
      },
      encryption: {
        heading: "二、本地密钥、P2P/QUIC 加密与可选盲中继",
        lead: "所有身份认证与会话加密材料均在用户本地设备生成，传输层默认采用点对点端到端加密。",
        cards: [
          {
            title: "125-bit 本地加密密钥与公钥白名单",
            desc: "首次启动时，FastDesk 在本机使用加密安全随机数生成 125-bit 工作区口令与 Ed25519 密钥对，并在本地派生 256-bit 加密通道密钥。口令与私钥永不上传至任何 FastDesk 官方服务器，只有本地白名单允许的设备才能建立会话。",
          },
          {
            title: "端到端加密 P2P / QUIC 直连",
            desc: "设备优先通过局域网 mDNS、校园网子网直连或跨网 QUIC 打洞直接通信。视频画面、音频、键鼠输入、剪贴板与文件均经端到端加密传输，仅通信双方设备能够解密。",
          },
        ],
        relayCallout: {
          title: "设备发现与加密中继",
          body: "默认通过 http://39.108.69.118:3341 发现设备，并启用深圳公共盲中继 http://39.108.69.118:3340。中继仅转发端到端加密的 QUIC 会话流量。桌面端无可选节点或自动探测全部失败时，可能使用 iroh 默认公共中继。「仅直连」关闭中继转发，设备发现和 STUN 探测仍可访问公共服务。",
        },
      },
      permissions: {
        heading: "三、设备权限与纯端侧处理",
        lead: "FastDesk 仅在对应功能明确需要时向系统申请必要权限，且所有传感器与系统数据均严格在设备本地处理。",
        headers: ["系统权限", "唯一用途", "隐私边界"],
        rows: [
          {
            permission: "相机（iOS / Android）",
            purpose: "仅用于扫描 FastDesk 工作区配对二维码以导入 125-bit 本地密钥与连接参数。",
            boundary: "二维码识别完全在设备端实时内存完成，绝不录制、保存相册或向任何服务器上传相机画面。",
          },
          {
            permission: "麦克风（iOS / Android / macOS）",
            purpose: "仅在您主动开启「接管电脑麦克风」（或 macOS 语音控制）时采集语音，并经端到端加密会话传送至已配对电脑的虚拟麦克风。",
            boundary: "默认关闭；切出应用自动暂停采集并归还电脑原麦克风，绝不在本地录音留存或向开发者服务器上传音频。",
          },
          {
            permission: "相册（iOS / Android）",
            purpose: "仅在您主动选择图片或截图发送至远端电脑时访问您选中的媒体文件。",
            boundary: "不会在后台扫描、索引或上传您的相册，所选图片仅通过端到端加密会话直接传输给您的已配对电脑。",
          },
          {
            permission: "本地网络（iOS / macOS）",
            purpose: "用于通过 mDNS / Bonjour 在同一局域网或校园网内发现您的受控主机并建立局域网直连。",
            boundary: "仅在本地子网内收发设备发现与点对点连接报文，不向外网汇报局域网拓扑或周边设备列表。",
          },
          {
            permission: "系统剪贴板",
            purpose: "在会话中按您的主动操作或开关设置，在当前已配对的本机与远端主机间同步文本或截图。",
            boundary: "仅在您主动触发或启用同步的加密会话内传输，不在后台静默读取。即使经过中继，剪贴板内容也保持加密。",
          },
          {
            permission: "文件与本地存储",
            purpose: "保存已配对设备配置、本地偏好设置，以及您在远控中主动发起的文件上传与下载。",
            boundary: "配置与密钥仅存于本机应用沙盒或系统钥匙串；文件仅按您的明确选择在配对设备间直接传输。",
          },
          {
            permission: "屏幕录制与辅助功能（桌面被控端）",
            purpose: "在 macOS / Windows 桌面端开启被控服务后，捕获画面并向您已授权的设备响应键鼠操作。",
            boundary: "画面在会话内加密后发给已授权的控制端，不在本地录屏留存。中继只能转发密文。",
          },
        ],
      },
      transfer: {
        heading: "四、剪贴板、文件传输与本地配置",
        lead: "所有跨设备传输内容只存在于您的受控端与控制端之间，由您完全掌控何时开启或停止。",
        bullets: [
          "用户主动发起的剪贴板与文件传输：文件传输、拖拽传输与剪贴板同步仅在已认证的端到端加密通道（P2P/QUIC Sidecar）中直接流转于通信双方之间，不在任何中转云端落盘缓存。",
          "本地诊断与偏好存储：应用设置、窗口布局、显示偏好与本地运行日志仅保存在您设备的私有应用目录内，不会自动上传给开发者。",
          "iOS 必要系统 API 声明：为实现本地偏好读写、连接耗时统计、沙盒文件时间戳与文件下载前磁盘空间检查，iOS 版仅调用系统标准 API，并已在 PrivacyInfo.xcprivacy 中如实申报，不用于设备指纹识别。",
        ],
      },
      retention: {
        heading: "五、数据留存、删除与政策更新",
        lead: "因为 FastDesk 服务端不保存任何个人数据，您对本地数据拥有 100% 的控制权。",
        bullets: [
          "即时删除：在应用内移除设备、重置工作区密钥、清除应用数据或卸载 FastDesk，即可立即且彻底删除设备上的所有配置、配对公钥与本地缓存。",
          "儿童隐私：FastDesk 不收集任何年龄段用户的个人信息，不建立用户画像，亦不向未成年人投放内容或广告。",
          "政策变更：如未来功能演进涉及隐私说明调整，我们将同步更新本页面顶部的更新日期，并在开源仓库提交记录中公开所有改动。",
        ],
      },
      contact: {
        heading: "六、开源代码验证与联系方式",
        lead: "隐私承诺不应只靠文字声明。FastDesk 全部客户端、加密协议与盲中继源码均公开托管在 GitHub，欢迎随时查阅、审计与自行编译。",
        repoLabel: "GitHub 开源仓库",
        repoDesc: "审查客户端源码、PrivacyInfo.xcprivacy 隐私清单与全平台 CI 构建脚本。",
        issuesLabel: "隐私与安全问题反馈（GitHub Issues）",
        issuesDesc: "如对本隐私政策有任何疑问、合规需求或安全漏洞反馈，请通过 GitHub Issues 与维护者联系。",
      },
      footerCard: {
        repoLink: "GitHub 仓库",
        issuesLink: "提交隐私或安全问题",
      },
    },
    footer: {
      left: "FastDesk 0.3.26",
      tagline: "高画质开源远程桌面",
      credits: ["风景照片：", ["Raul-David Serban", PHOTO], "，", ["CC BY 3.0", CC_BY], "，有裁切。游戏画面：", ["Veloren 社区", "https://veloren.net"], "，GPL-3.0。"],
      columns: [
        { title: "产品", links: [["画质", "/#quality"], ["触控操作", "/#phone"], ["外观", "/#look"], ["下载", "/#downloads"]] },
        { title: "支持", links: [["使用文档", "/docs"], ["常见问题", "/#faq"], ["更新记录", "https://github.com/PineappleEater/FastDesk/releases"], ["反馈问题", "https://github.com/PineappleEater/FastDesk/issues"]] },
        { title: "开源", links: [["源代码", "https://github.com/PineappleEater/FastDesk"], ["GPL-3.0 许可证", "https://github.com/PineappleEater/FastDesk/blob/main/LICENSE"], ["安全政策", "https://github.com/PineappleEater/FastDesk/blob/main/SECURITY.md"], ["隐私政策", "/privacy"]] },
      ],
    },
  },
  en: {
    pageTitle: "FastDesk - High-quality remote desktop, open source",
    pageDescription: "FastDesk is a free, open-source remote desktop optimized for high bitrates, high frame rates, weak networks and control from a phone. Available for Windows, macOS, iOS, iPadOS and Android.",
    nav: {
      quality: "Quality",
      weak: "Networks",
      phone: "Touch",
      look: "Appearance",
      more: "Features",
      downloads: "Download",
      docs: "Docs",
      menu: "Main",
      language: "切换到中文",
      themeToDark: "Use dark mode",
      themeToLight: "Use light mode",
    },
    privacy: {
      pageTitle: "Privacy Policy · FastDesk",
      versionNote: "Last Updated: 2026-12-28 · All FastDesk Platforms",
      title: "FastDesk Privacy Policy",
      lead: "FastDesk is an open-source, peer-to-peer remote desktop built for local control and end-to-end encryption. We operate zero cloud accounts, collect zero telemetry or analytics, and keep all encryption keys exclusively on your own devices.",
      tocLabel: "Privacy Policy Sections",
      summaryCards: [
        {
          title: "No Cloud Accounts",
          desc: "No email, phone number, or third-party login required. FastDesk maintains no user directory and stores no list of your machines.",
        },
        {
          title: "No Analytics or Tracking",
          desc: "Zero usage telemetry, zero crash-reporting trackers, zero advertising SDKs, and zero cross-app tracking across every platform.",
        },
        {
          title: "Local-Only Keys & Direct P2P",
          desc: "125-bit pairing secrets and Ed25519 peer allowlists stay strictly on-device, securing direct peer-to-peer QUIC connections.",
        },
      ],
      appStoreCallout: {
        title: "iOS Privacy Manifest",
        body: "The bundled PrivacyInfo.xcprivacy declares no tracking (NSPrivacyTracking = false). Device discovery uses the connection metadata described below.",
      },
      overview: {
        heading: "1. Scope & Zero-Collection Commitment",
        lead: "This Privacy Policy covers FastDesk on macOS, Windows, iOS / iPadOS, and Android, as well as the optional self-hosted fastdesk-server relay binary.",
        bullets: [
          "No personal identifiers: FastDesk never collects names, email addresses, phone numbers, contacts, precise location, or account credentials.",
          "No telemetry or analytics: We do not log session frequency, duration, hostnames, IP histories, display resolutions, or feature usage.",
          "No third-party SDKs or ads: FastDesk embeds no Google Analytics, Firebase, Sentry, ad networks, or third-party tracking libraries.",
          "For discovery, desktop hosts send a derived room identifier, the endpoint ID, an encrypted device announcement and its lifetime to the rendezvous service.",
        ],
      },
      encryption: {
        heading: "2. Local Encryption Keys, P2P/QUIC & Optional Blind Relay",
        lead: "All pairing secrets and device identities are generated locally on your hardware and verified peer-to-peer.",
        cards: [
          {
            title: "Local-Only 125-bit Keys & Ed25519 Allowlist",
            desc: "On first launch, FastDesk generates a 125-bit cryptographically random workspace secret and an Ed25519 keypair locally, deriving 256-bit tunnel encryption keys on device. Keys never leave your devices for any FastDesk cloud service, and only peers explicitly approved in your local allowlist can connect.",
          },
          {
            title: "End-to-End Encrypted P2P / QUIC Transport",
            desc: "Peers connect directly over LAN mDNS, campus subnets, or cross-ISP QUIC hole-punching by default. Video frames, audio, keyboard/mouse input, clipboard items, and file transfers are end-to-end encrypted so only your paired endpoints can decrypt them.",
          },
        ],
        relayCallout: {
          title: "Device Discovery and Encrypted Relay Traffic",
          body: "FastDesk uses http://39.108.69.118:3341 for blinded discovery and enables the Shenzhen public relay http://39.108.69.118:3340 by default. Relays forward end-to-end encrypted QUIC session traffic. The desktop client can fall back to iroh public relays if no candidates remain or all automatic probes fail. Direct Only disables forwarding. Discovery and STUN probes may still contact public services.",
        },
      },
      permissions: {
        heading: "3. Device Permissions & On-Device Processing",
        lead: "FastDesk requests system permissions strictly for core user-initiated features, and processes all sensitive hardware inputs locally.",
        headers: ["Permission", "Sole Purpose", "Privacy Boundary"],
        rows: [
          {
            permission: "Camera (iOS / Android)",
            purpose: "Used exclusively to scan FastDesk workspace pairing QR codes so you can join your own encrypted workspace.",
            boundary: "QR decoding runs strictly on-device in transient memory. Camera video is never recorded, saved to Photos, or uploaded anywhere.",
          },
          {
            permission: "Microphone (iOS / Android / macOS)",
            purpose: "Captures voice audio only when you explicitly turn on Remote Microphone (or macOS voice control), streaming it over the encrypted session to your paired computer's virtual microphone.",
            boundary: "Off by default; pauses automatically and restores the host microphone when you leave the app. Audio is never recorded to disk or uploaded to developer servers.",
          },
          {
            permission: "Photos (iOS / Android)",
            purpose: "Reads only the photos or screenshots you explicitly pick to transfer to your remote computer.",
            boundary: "FastDesk never scans or uploads your photo library in the background; chosen items travel directly to your paired host over the encrypted session.",
          },
          {
            permission: "Local Network (iOS / macOS)",
            purpose: "Used exclusively to discover your FastDesk hosts via mDNS / Bonjour and establish direct LAN / campus P2P connections.",
            boundary: "Traffic stays on your local network; FastDesk never collects or transmits your local network topology or nearby device list.",
          },
          {
            permission: "Clipboard",
            purpose: "Transfers text or screenshots between your paired devices only when you initiate a copy/paste action or enable session clipboard sync.",
            boundary: "Clipboard transfers use an encrypted session when you request a transfer or enable sync. FastDesk never reads the clipboard silently in the background. Relays cannot read the contents.",
          },
          {
            permission: "Files & Local Storage",
            purpose: "Stores local pairing configs, display preferences, and files you explicitly send or receive during a remote session.",
            boundary: "Settings and keys stay in the local app sandbox / system keychain; transferred files move directly between your paired endpoints.",
          },
          {
            permission: "Screen Recording & Accessibility (Desktop Host)",
            purpose: "Allows macOS / Windows hosts to capture the screen and receive input when you connect from your own authorized devices.",
            boundary: "Screen frames are encrypted for the authorized peer during an active session and are never recorded to disk. Relays forward ciphertext.",
          },
        ],
      },
      transfer: {
        heading: "4. Clipboard, File Transfer & Local Diagnostics",
        lead: "Your content moves directly between your own endpoints and remains under your full control at all times.",
        bullets: [
          "Direct user-initiated peer-to-peer transfer: File transfers and clipboard sync travel directly between your paired devices over the encrypted Sidecar / QUIC channel without being cached or stored on any third-party cloud.",
          "Local-only preferences & logs: App settings, saved host profiles, and local diagnostic logs remain strictly inside your device's application container and are never uploaded automatically.",
          "iOS Required Reason APIs: On iOS, standard Apple system APIs (UserDefaults, file timestamps, system boot time for monotonic latency timing, and available disk space checks prior to file transfer) are used strictly for on-device functionality and declared transparently in PrivacyInfo.xcprivacy—never for fingerprinting.",
        ],
      },
      retention: {
        heading: "5. Data Retention, Deletion & Updates",
        lead: "Because FastDesk stores no personal data on remote servers, you maintain complete control over everything stored locally.",
        bullets: [
          "Immediate deletion: Removing a paired device, rotating your 125-bit secret, clearing app data, or uninstalling FastDesk permanently removes all local keys, settings, and caches immediately.",
          "Children's privacy: FastDesk does not knowingly collect personal information from anyone, including children under 13 (or the applicable age of digital consent in your jurisdiction).",
          "Policy updates: If future releases introduce changes affecting privacy disclosures, we will update the date at the top of this page and publish the diff publicly in our Git repository.",
        ],
      },
      contact: {
        heading: "6. Open-Source Verification & Contact",
        lead: "Privacy guarantees should be verifiable, not just promised. All FastDesk clients, cryptographic transport code, and the blind relay server are open source and auditable on GitHub.",
        repoLabel: "Open-Source Repository (GitHub)",
        repoDesc: "Inspect the complete source code, PrivacyInfo.xcprivacy manifest, and CI release workflows directly.",
        issuesLabel: "Privacy & Security Contact (GitHub Issues)",
        issuesDesc: "Have a privacy question, compliance inquiry, or security report? Reach the maintainers publicly via GitHub Issues.",
      },
      footerCard: {
        repoLink: "GitHub Repository",
        issuesLink: "GitHub Issues & Contact",
      },
    },
    footer: {
      left: "FastDesk 0.3.26",
      tagline: "High-quality remote desktop, open source",
      credits: ["Landscape photo: ", ["Raul-David Serban", PHOTO], ", ", ["CC BY 3.0", CC_BY], ", cropped. Game picture: ", ["the Veloren community", "https://veloren.net"], ", GPL-3.0."],
      columns: [
        { title: "Product", links: [["Picture quality", "/#quality"], ["Touch control", "/#phone"], ["Appearance", "/#look"], ["Download", "/#downloads"]] },
        { title: "Support", links: [["User guide", "/docs"], ["FAQ", "/#faq"], ["Release notes", "https://github.com/PineappleEater/FastDesk/releases"], ["Report an issue", "https://github.com/PineappleEater/FastDesk/issues"]] },
        { title: "Open source", links: [["Source code", "https://github.com/PineappleEater/FastDesk"], ["GPL-3.0 license", "https://github.com/PineappleEater/FastDesk/blob/main/LICENSE"], ["Security policy", "https://github.com/PineappleEater/FastDesk/blob/main/SECURITY.md"], ["Privacy policy", "/privacy"]] },
      ],
    },
  },
};
