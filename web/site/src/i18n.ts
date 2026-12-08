export type Lang = "zh" | "en";

export interface SiteCopy {
  pageTitle: string;
  nav: {
    demo: string;
    mobile: string;
    chroma: string;
    advantages: string;
    downloads: string;
    docs: string;
    toggleToEnTitle: string;
    toggleToZhTitle: string;
    themeToDark: string;
    themeToLight: string;
    githubTitle: string;
    downloadMac: string;
    downloadWin: string;
    downloadAndroid: string;
    downloadIos: string;
  };
  hero: {
    heroEyebrow: string;
    title: string;
    sub: string;
    ctaDemo: string;
    specs: [string, string, string, string];
    tabConsole: string;
    tabRemote: string;
    windowTitle: string;
    windowMeta: string;
    myDevices: string;
    allTools: string;
    toolFiles: string;
    toolClipboard: string;
    toolPorts: string;
    toolWorkspace: string;
    toolPrivacy: string;
    toolControlCenter: string;
    sidebarFooter: string;
    enterDesktop: string;
    hostWinOs: string;
    hostMacOs: string;
    hostWinLink: string;
    hostMacLink: string;
    drawerFilesTitle: string;
    drawerClipboardTitle: string;
    drawerPortsTitle: string;
    drawerWorkspaceTitle: string;
    folderBadge: string;
    downloadBtnPrefix: string;
    transferNote: (name: string, size: string) => string;
    clipboardSyncLabel: string;
    copied: string;
    copy: string;
    portForwarded: string;
    workspaceDesc: string;
    roomVerified: string;
    privacyBtn: string;
    controlCenterBtn: string;
    pinTopbar: string;
    unpinTopbar: string;
    exitRemote: string;
    ccTitle: string;
    ccResolution: string;
    ccScale: string;
    ccRateChroma: string;
    ccChroma444: string;
    ccChroma420: string;
    ccPrivacyOn: string;
    ccPrivacyOff: string;
    ccOpenTaskMgr: string;
    ccOpenActivityMon: string;
    livePreviewTag: string;
    connectingTitle: string;
    connectingCancel: string;
    connectStages: [string, string, string];
    connectedFlash: (linkLabel: string, rtt: string, codec: string) => string;
    reconfiguringFlash: string;
    displayVirtual: string;
    displayPhysical: string;
    displayTabPrefix: string;
    popoutMonitor: string;
    popoutFlash: string;
    ccDisplayMode: string;
    ccDisplaysTitle: string;
    ccPrimaryBadge: string;
    ccProCodec: string;
    ccFecLabel: string;
    ccVfrLabel: string;
    privacySuperBuiltIn: string;
    enterFs: string;
    exitFs: string;
    muteAudio: string;
    unmuteAudio: string;
    readOnlyLabel: string;
    readOnlyBadge: string;
    hudToggleLabel: string;
    fsAutoHideLabel: string;
    ccCatScreen: string;
    ccCatQuality: string;
    ccCatWindow: string;
    ccCatSecurity: string;
    ccCatTools: string;
    ccBitrateLabel: string;
    ccBitrateAuto: string;
    ccResetWindow: string;
    ccOpenLauncher: string;
    fsHintHover: string;
  };
  canvas: {
    openAppTitle: string;
    openTaskMgrTitle: string;
    openActivityMonTitle: string;
    searchWin: string;
    searchMac: string;
    startApps: [string, string, string, string];
    taskMgrTitle: string;
    activityMonTitle: string;
    privacyHeading: string;
    privacySub: string;
    privacyRestore: string;
    scaleLabel: string;
    startMenuTooltip: string;
    spotlightTooltip: string;
    editorTooltip: string;
    terminalTooltip: string;
    hudConnecting: string;
    hudRttSuffix: string;
    hudDecSuffix: string;
    hudFrmSuffix: string;
  };
  mobile: {
    heading: string;
    lead: string;
    formIphonePortrait: string;
    formIphoneLandscape: string;
    formIpad: string;
    targetHost: string;
    currentScreen: string;
    screenDevices: string;
    screenStream: string;
    pointerMode: string;
    modeTrackpad: string;
    modeDirect: string;
    keyboardBtn: string;
    keyboardHide: string;
    trackpadToggle: string;
    spaceKey: string;
    enterKey: string;
    clearKey: string;
    touchTip: string;
    trackpadTip: string;
    spec1Title: string;
    spec1Desc: string;
    spec2Title: string;
    spec2Desc: string;
    spec3Title: string;
    spec3Desc: string;
    myDesktops: string;
    roomReady: string;
    lanBadge: string;
    campusBadge: string;
    connectBtn: string;
    cursorLabel: string;
    readyMsg: string;
    draggingMsg: string;
    trackpadMoveMsg: string;
    trackpadHintTrackpad: string;
    trackpadHintDirect: string;
    leftClick: string;
    dragLock: string;
    dragLocked: string;
    rightClick: string;
    copyBtn: string;
    taskMgr: string;
    activityMon: string;
    sheetCc: string;
    sheetFiles: string;
    sheetClipboard: string;
    sheetChromaLabel: string;
    sheetOn: string;
    sheetPrivacyLabel: string;
    sheetPrivacyOn: string;
    sheetOff: string;
    sheetClipboardNote: string;
    landscapeSwitch420: string;
    landscapeSwitch444: string;
    landscapePrivacyOff: string;
    landscapePrivacyOn: string;
    restoreDisplay: string;
    connectingTitle: string;
    connectingSub: string;
    connectedToast: (rtt: string) => string;
    sheetHudLabel: string;
    hideBar: string;
    showBar: string;
  };
  chroma: {
    heading: string;
    lead: string;
    preset444: string;
    preset5050: string;
    preset420: string;
    sidebarNoteCtrl: string;
    sidebarNoteHost: string;
    privacyReady: string;
    badgeWarn: string;
    codeComment: string;
    denseRed: string;
    denseCyan: string;
    denseAmber: string;
    leftTag: string;
    rightTag: string;
    loupeCap444: string;
    loupeCap420: string;
    loupeSample444: string;
    loupeSample420: string;
    stat1Num: string;
    stat1Label: string;
    stat2Num: string;
    stat2Label: string;
    stat3Num: string;
    stat3Label: string;
  };
  adv: {
    sectionTitle: string;
    sectionLead: string;
    laneVideo: string;
    laneInput: string;
    relayCipher: string;
    streamingBadge: string;
    controllingBadge: string;
    highlights: {
      title: string;
      desc: string;
    }[];
    docsBarText: string;
    docsBarCta: string;
    pipelineHeading: string;
    pipelineLead: string;
    pipelineFastLabel: string;
    pipelineFastBadge: string;
    pipelineFastSteps: [string, string, string, string];
    pipelineLegacyLabel: string;
    pipelineLegacyBadge: string;
    pipelineLegacySteps: [string, string, string, string];
    pillars: {
      title: string;
      desc: string;
    }[];
    heading: string;
    lead: string;
    flipDirection: string;
    roleController: string;
    roleHost: string;
    wireDirectLabel: (rtt: string) => string;
    wireRelayLabel: string;
    blindRelayBox: string;
    hops: {
      id: "lan" | "campus" | "quic" | "selfhost";
      label: string;
      rtt: string;
      desc: string;
    }[];
    compareHeading: string;
    compareKicker: string;
    compareColMetric: string;
    compareColOurs: string;
    compareColOss: string;
    compareColTheirs: string;
    compareRows: {
      metric: string;
      fastdesk: string;
      oss: string;
      commercial: string;
    }[];
    secHeading: string;
    secCopy: string;
    regenKey: string;
    roomHashLabel: string;
    relayHeading: string;
    relayCopyBefore: string;
    relayCopyMid: string;
    relayCopyAfter: string;
    copyCmd: string;
    copiedCmd: string;
  };
  dl: {
    heading: string;
    lead: string;
    recommendedTag: string;
    bottomNote: string;
    docsLink: string;
    allReleases: string;
    downloadExtPrefix: string;
    items: Record<
      "mac" | "windows" | "android" | "ios",
      {
        name: string;
        role: string;
        spec: string;
        note: string;
      }
    >;
  };
  docs: {
    backHome: string;
    eyebrow: string;
    title: string;
    lead: string;
    toc: {
      id: "quickstart" | "architecture" | "compare" | "relay" | "faq";
      label: string;
    }[];
    quickstart: {
      heading: string;
      lead: string;
      steps: {
        num: string;
        title: string;
        desc: string;
      }[];
      tipsHeading: string;
      tips: {
        platform: string;
        note: string;
      }[];
    };
    faq: {
      heading: string;
      lead: string;
      items: {
        q: string;
        a: string;
      }[];
    };
  };
  footer: {
    left: string;
    docsLink: string;
    right: string;
  };
}

export const COPY: Record<Lang, SiteCopy> = {
  zh: {
    pageTitle: "FastDesk · 120Hz 真彩点对点直连远程桌面",
    nav: {
      demo: "桌面演示",
      mobile: "手机与平板",
      chroma: "画质对比",
      advantages: "核心优势",
      downloads: "下载",
      docs: "文档",
      toggleToEnTitle: "Switch to English",
      toggleToZhTitle: "切换为中文",
      themeToDark: "切换到深色模式",
      themeToLight: "切换到浅色模式",
      githubTitle: "GitHub 仓库",
      downloadMac: "下载 macOS 版",
      downloadWin: "下载 Windows 版",
      downloadAndroid: "下载 Android",
      downloadIos: "下载 iOS",
    },
    hero: {
      heroEyebrow: "FastDesk 0.2.10 · FastDesk Core 120Hz · macOS · Windows · iOS · Android",
      title: "120Hz 真彩，点对点直连",
      sub: "自研单路 QUIC 原生内核，免费开源，不限 120Hz 与 10-bit 4:4:4。",
      ctaDemo: "试玩交互桌面",
      specs: ["v0.2.10", "FastDesk Core 120Hz", "Win Y410 + Mac 10-bit 4:4:4", "开源直连 P2P"],
      tabConsole: "控制台",
      tabRemote: "16:10 实景远控",
      windowTitle: "FastDesk · 本机同时作为控制端与被控端",
      windowMeta: "Core · 125-bit P2P",
      myDevices: "我的设备",
      allTools: "全部工具",
      toolFiles: "文件快传",
      toolClipboard: "剪贴板",
      toolPorts: "端口映射",
      toolWorkspace: "私密工作区",
      toolPrivacy: "隐私盾牌",
      toolControlCenter: "控制中心",
      sidebarFooter: "直连优先 · 本机可被控",
      enterDesktop: "进入桌面",
      hostWinOs: "Windows 11 · FastDesk Core NVENC 10-bit",
      hostMacOs: "macOS · FastDesk Core VideoToolbox",
      hostWinLink: "局域网直连",
      hostMacLink: "校园网直连",
      drawerFilesTitle: "文件快传",
      drawerClipboardTitle: "跨设备剪贴板同步",
      drawerPortsTitle: "本地开发端口隧道",
      drawerWorkspaceTitle: "端到端私密工作区",
      folderBadge: "文件夹",
      downloadBtnPrefix: "下载",
      transferNote: (name, size) => `已通过 P2P Stream 拉取 ${name} (${size})`,
      clipboardSyncLabel: "自动双向同步文本与截图",
      copied: "已复制",
      copy: "复制",
      portForwarded: "本地端口转发已活跃",
      workspaceDesc:
        "125-bit 随机口令在本地派生 256-bit 加密通道密钥，扫码就能加入；只有本地 Ed25519 公钥白名单里的设备才能互相连接。",
      roomVerified: "Ed25519 指纹已校验 · 无需注册第三方账号",
      privacyBtn: "隐私屏",
      controlCenterBtn: "控制中心",
      pinTopbar: "固定顶栏",
      unpinTopbar: "取消固定顶栏",
      exitRemote: "退出远控",
      ccTitle: "显示与画质控制中心",
      ccResolution: "分辨率",
      ccScale: "远端缩放",
      ccRateChroma: "帧率与色度",
      ccChroma444: "4:4:4 真彩",
      ccChroma420: "4:2:0 省流",
      ccPrivacyOn: "物理防窥屏已开启",
      ccPrivacyOff: "开启防窥黑屏",
      ccOpenTaskMgr: "打开任务管理器",
      ccOpenActivityMon: "打开活动监视器",
      livePreviewTag: "实时桌面",
      connectingTitle: "正在连接...",
      connectingCancel: "取消",
      connectStages: [
        "正在探测 P2P 直连路径...",
        "校验 Ed25519 公钥并建立 QUIC 通道...",
        "协商 HEVC 10-bit 4:4:4 · 120Hz 首帧...",
      ],
      connectedFlash: (linkLabel, rtt, codec) => `${linkLabel} · ${rtt}ms · ${codec}`,
      reconfiguringFlash: "正在重协商画面...",
      displayVirtual: "超级屏",
      displayPhysical: "物理屏",
      displayTabPrefix: "屏",
      popoutMonitor: "独立窗口打开副屏",
      popoutFlash: "已弹出独立副屏窗口（双屏同看）",
      ccDisplayMode: "显示模式",
      ccDisplaysTitle: "远端显示器",
      ccPrimaryBadge: "主",
      ccProCodec: "专业编解码规则",
      ccFecLabel: "交错 XOR-FEC",
      ccVfrLabel: "静止降帧 (VFR)",
      privacySuperBuiltIn: "超级屏自带防窥 · 物理屏已熄灭",
      enterFs: "进入全屏",
      exitFs: "退出全屏",
      muteAudio: "本地播放静音",
      unmuteAudio: "取消本地静音",
      readOnlyLabel: "只读观看模式",
      readOnlyBadge: "只读",
      hudToggleLabel: "右下角实时性能浮窗 (HUD)",
      fsAutoHideLabel: "全屏时顶栏触顶自动滑出",
      ccCatScreen: "分辨率与缩放",
      ccCatQuality: "画质 · 帧率 · 码率",
      ccCatWindow: "窗口与显示",
      ccCatSecurity: "声音与防窥",
      ccCatTools: "快捷工具",
      ccBitrateLabel: "目标码率上限",
      ccBitrateAuto: "自动（直连 80M）",
      ccResetWindow: "重置窗口位置",
      ccOpenLauncher: "打开开始菜单 / 聚焦",
      fsHintHover: "悬停顶部边缘唤出顶栏",
    },
    canvas: {
      openAppTitle: "打开应用",
      openTaskMgrTitle: "打开任务管理器",
      openActivityMonTitle: "打开活动监视器",
      searchWin: "搜索应用、设置或终端...",
      searchMac: "聚焦搜索 · FastDesk Host",
      startApps: ["VS Code", "终端", "文件传输", "任务管理器"],
      taskMgrTitle: "任务管理器 · 性能",
      activityMonTitle: "活动监视器 · 能耗",
      privacyHeading: "被控端物理屏幕已遮蔽",
      privacySub: "主机显示器已熄灭防窥，当前仅在你的远控窗口可见",
      privacyRestore: "恢复物理显示",
      scaleLabel: "缩放",
      startMenuTooltip: "开始菜单",
      spotlightTooltip: "聚焦搜索",
      editorTooltip: "编辑器",
      terminalTooltip: "终端",
      hudConnecting: "连接中...",
      hudRttSuffix: "ms RTT",
      hudDecSuffix: "ms dec.",
      hudFrmSuffix: "ms frm.",
    },
    mobile: {
      heading: "手机和平板，一样好用",
      lead: "默认触摸直控，键盘与触控板按需展开。",
      formIphonePortrait: "iPhone 竖屏",
      formIphoneLandscape: "iPhone 横屏",
      formIpad: "iPad Pro",
      targetHost: "连接目标",
      currentScreen: "当前页面",
      screenDevices: "设备列表",
      screenStream: "实景远控",
      pointerMode: "操作方式",
      modeTrackpad: "触控板鼠标",
      modeDirect: "触摸控制",
      keyboardBtn: "键盘",
      keyboardHide: "收起",
      trackpadToggle: "触控板",
      spaceKey: "空格",
      enterKey: "换行",
      clearKey: "退格",
      touchTip: "直接轻触屏幕任意位置完成点击，不占画面",
      trackpadTip: "单指滑动光标，双键点击与拖拽锁定",
      spec1Title: "触摸直达，不遮挡画面",
      spec1Desc: "画面铺满视口，点按即可触发远端点击。",
      spec2Title: "随时调出键盘与组合键",
      spec2Desc: "支持常用修饰键，可一键触发任务管理器。",
      spec3Title: "触控板模式按需切换",
      spec3Desc: "适合小按钮点选，自适应手机竖横屏与 iPad。",
      myDesktops: "我的桌面",
      roomReady: "P2P 房间就绪",
      lanBadge: "局域网 1ms",
      campusBadge: "校园网 4ms",
      connectBtn: "连接",
      cursorLabel: "光标",
      readyMsg: "就绪 · 滑动下方移动光标",
      draggingMsg: "拖拽锁定中",
      trackpadMoveMsg: "触控板移动中",
      trackpadHintTrackpad: "按住此处滑动以移动远端光标",
      trackpadHintDirect: "已切为画面直触 · 点击上方画面直达坐标",
      leftClick: "左键点击",
      dragLock: "拖拽锁",
      dragLocked: "拖拽已锁定",
      rightClick: "右键",
      copyBtn: "复制",
      taskMgr: "任务管理器",
      activityMon: "活动监视器",
      sheetCc: "控制中心",
      sheetFiles: "远端文件",
      sheetClipboard: "共享剪贴板",
      sheetChromaLabel: "HEVC 10-bit 4:4:4 真彩",
      sheetOn: "开启",
      sheetPrivacyLabel: "被控端物理防窥屏",
      sheetPrivacyOn: "已遮蔽",
      sheetOff: "关闭",
      sheetClipboardNote: "已与工作区双向实时同步",
      landscapeSwitch420: "切 4:2:0",
      landscapeSwitch444: "切 4:4:4",
      landscapePrivacyOff: "防窥屏",
      landscapePrivacyOn: "关防窥屏",
      restoreDisplay: "恢复显示",
      connectingTitle: "正在建立直连...",
      connectingSub: "校验公钥 · 请求 HEVC 4:4:4 首帧",
      connectedToast: (rtt) => `已直连 · ${rtt} ms · 120Hz`,
      sheetHudLabel: "右下角实时性能浮窗 (HUD)",
      hideBar: "收起顶栏",
      showBar: "展开顶栏",
    },
    chroma: {
      heading: "红字、小字和代码，不再发虚",
      lead: "默认开启 HEVC 10-bit 4:4:4，保留完整色彩分辨率。",
      preset444: "看 4:4:4 清晰度",
      preset5050: "50 / 50 对比",
      preset420: "看 4:2:0 模糊",
      sidebarNoteCtrl: "主控端",
      sidebarNoteHost: "被控端",
      privacyReady: "防窥已就绪",
      badgeWarn: "警告: 0 丢帧",
      codeComment: "色度平面不降采样：暗底红字、青蓝关键字与小号中文维持本来边缘",
      denseRed: "高饱和红字检测：文字边缘干脆无彩色重影",
      denseCyan: "11px 蓝字与中文：横竖笔画粗细均匀",
      denseAmber: "终端日志：[quic] direct_p2p established (1.4ms)",
      leftTag: "FastDesk · HEVC 10-bit 4:4:4",
      rightTag: "常规远控 · 8-bit 4:2:0",
      loupeCap444: "4:4:4 原生像素采样（无色边）",
      loupeCap420: "4:2:0 抽样损失（横竖发虚）",
      loupeSample444: "红字 · fn encode_hevc_444()",
      loupeSample420: "红字 · fn encode_hevc_420()",
      stat1Num: "120 Hz",
      stat1Label: "高刷直出，滚动跟手",
      stat2Num: "10-bit 4:4:4",
      stat2Label: "完整色度，红字锐利",
      stat3Num: "免费开源",
      stat3Label: "无会员墙，不限画质",
    },
    adv: {
      sectionTitle: "快、清、直接连",
      sectionLead: "免费开源，显存零拷贝渲染，默认点对点直连。",
      laneVideo: "120Hz 4:4:4 视频流",
      laneInput: "键鼠与 Sidecar",
      relayCipher: "仅转发密文",
      streamingBadge: "推流中",
      controllingBadge: "实时操控",
      highlights: [
        {
          title: "自研 FastDesk Core 单 QUIC 内核",
          desc: "Win/Mac 装完即内置 120Hz 原生采集与硬编，无需另装 Sunshine/Apollo。",
        },
        {
          title: "双端真 10-bit 4:4:4 零拷贝",
          desc: "macOS Metal 与 Windows Y410 原生硬解，视频帧永不进 WebView。",
        },
        {
          title: "超级屏 + 多屏 Tab 与双窗口",
          desc: "自动匹配分辨率与 120Hz、顶栏 <10 ms 切屏、逐屏开关与防窥盾牌。",
        },
        {
          title: "无账号、125-bit 本地密钥",
          desc: "直连优先 P2P 配 Ed25519 公钥白名单，支持 0.7s 本地加密免密解锁。",
        },
      ],
      docsBarText: "想了解零拷贝管线原理、与 RustDesk / 商业远控对比、或自建中继脚本？",
      docsBarCta: "查看文档与帮助",
      pipelineHeading: "为什么更快、更流畅，而且完全免费",
      pipelineLead:
        "把游戏串流级的 120Hz 零拷贝硬件管线装进现代远程桌面，默认两台设备点对点直连——不烧官方中继带宽，自然没有会员墙与限速。",
      pipelineFastLabel: "FastDesk",
      pipelineFastBadge: "120Hz · 显存零拷贝",
      pipelineFastSteps: [
        "DXGI / ScreenCaptureKit 原生直采",
        "NVENC / VT / MF 10-bit 4:4:4 硬编",
        "FastDesk Core 单 QUIC + XOR-FEC",
        "Metal / D3D11 Y410 显存零拷贝直出",
      ],
      pipelineLegacyLabel: "常规远控 / RustDesk 等",
      pipelineLegacyBadge: "30–60Hz · 通用办公路径",
      pipelineLegacySteps: [
        "常规抓屏与色彩转换",
        "4:2:0 压缩或保守档硬编",
        "官方中继限流或流式等待重传",
        "回拷内存交 UI 框架二次合成",
      ],
      pillars: [
        {
          title: "不烧官方带宽，无需会员墙",
          desc: "局域网 mDNS 与跨网 QUIC 打洞默认两台设备直连，不依赖高价厂商中继机房，因此不必靠锁 60Hz、砍 4:4:4 或限速回本。",
        },
        {
          title: "UDP + FEC / RFI，丢包不冻屏",
          desc: "底层采用游戏串流级前向纠错（FEC）与参考帧失效（RFI），网络轻抖直接补包不卡帧；剪贴板与文件走独立 Sidecar 通道，不抢画面带宽。",
        },
        {
          title: "显存零拷贝，双端真 10-bit 4:4:4",
          desc: "主界面用轻量 Tauri，视频渲染独占原生 Metal / DXGI Y410 交换链；Apple Silicon 硬编仅占 3.4% 单核 CPU，Windows 端 RTX / Intel 核显均已验证真 10-bit 4:4:4 零拷贝硬解，双显卡本打包 RGB24 DMA 稳跑 110–120 fps。",
        },
      ],
      heading: "直连优先，双向互控",
      lead: "优先按最近路径建立端到端加密直连，装好即可互为主被控端。",
      flipDirection: "调换主控与被控方向",
      roleController: "主控发起",
      roleHost: "Sidecar 被控",
      wireDirectLabel: (rtt) => `QUIC 点对点直连 · ${rtt} · 端到端加密`,
      wireRelayLabel: "端到端 QUIC -> 个人盲中继 -> 对端",
      blindRelayBox: "私有盲中继",
      hops: [
        {
          id: "lan",
          label: "同局域网直连",
          rtt: "1.2 ms",
          desc: "同一内网下自动发现对端，视频流和文件传满局域网带宽。",
        },
        {
          id: "campus",
          label: "校园网跨子网",
          rtt: "3.4 ms",
          desc: "直探测多网卡路由，校内直通不绕公网。",
        },
        {
          id: "quic",
          label: "跨网 QUIC 打洞",
          rtt: "16 ms",
          desc: "跨运营商优先 QUIC 双向打洞，不经过商业中继。",
        },
        {
          id: "selfhost",
          label: "可选个人盲中继",
          rtt: "按个人 VPS",
          desc: "严格防火墙无法直连时走自建 VPS 转发密文。",
        },
      ],
      compareHeading: "和 RustDesk 及商业远控的架构差异",
      compareKicker: "架构事实对比",
      compareColMetric: "对比维度",
      compareColOurs: "FastDesk（开源 · 零拷贝 P2P）",
      compareColOss: "RustDesk 等传统开源远控",
      compareColTheirs: "ToDesk / 向日葵 / UU 等商业远控",
      compareRows: [
        {
          metric: "费用与功能限制",
          fastdesk: "完全免费开源；120Hz、10-bit 4:4:4、虚拟屏与隐私屏全部内置无付费墙",
          oss: "开源免费，但部分高阶管理能力需付费版或自行二次部署",
          commercial: "免费版常限 30/60fps 与码率；高刷、真彩与虚拟屏多为会员收费项",
        },
        {
          metric: "视频管线与流畅度",
          fastdesk: "显存内零拷贝直出（原生 Metal / D3D11 窗，永不进 WebView），原生 120Hz",
          oss: "通用办公抓屏与跨端 UI 框架渲染，2.5K/4K 高刷场景下延迟与 CPU 拷贝开销更高",
          commercial: "多数免费档偏办公级 30–60fps，高刷模式通常需额外付费解锁",
        },
        {
          metric: "文字与代码画质",
          fastdesk: "默认 HEVC 10-bit 4:4:4 Full Range，深色编辑器红字与细笔画中文边缘锐利",
          oss: "默认多走 4:2:0 抽样，深色主题红字与小号高亮容易出现色度发虚",
          commercial: "免费版普遍固定 4:2:0，真彩 4:4:4 常作为高阶会员权益",
        },
        {
          metric: "跨网传输与抗抖动",
          fastdesk: "UDP + FEC 前向纠错 + RFI 参考帧失效；局域网 / 跨网 QUIC 默认直连，轻抖不冻屏",
          oss: "支持打洞与自建 hbbs/hbbr，但缺少游戏串流级 FEC/RFI，高码率弱网下易掉帧",
          commercial: "强绑定官方云中继与账号，高峰期节点带宽与线路易受限",
        },
        {
          metric: "超级屏、多屏与办公体验",
          fastdesk: "默认单 120Hz 超级屏、<5 ms 物理隐私盾牌、多屏 Tab 热切与双窗口分屏、逐屏开关、0.7s 免密解锁",
          oss: "偏传统远程协助，无内置高刷虚拟超级屏、双窗口并发与跨系统终端快捷键保护",
          commercial: "高刷虚拟屏、隐私屏、多屏切换与免费设备数常被拆分为分级会员权益",
        },
        {
          metric: "隐私隔离与自建中继",
          fastdesk: "125-bit 高熵本地口令 + Ed25519 公钥白名单，无云端账号；一行命令自建零知识盲中继",
          oss: "支持自建 hbbs/hbbr，但短数字 ID 在公开节点下需自行额外配置访问控制",
          commercial: "设备目录与登录态托管在厂商云端，私有化部署通常面向高价企业方案",
        },
      ],
      secHeading: "125-bit 随机密钥与设备公钥校验",
      secCopy:
        "短数字 ID 在公开节点上容易被枚举扫描。FastDesk 在首次启动时生成 125-bit 随机密钥，并在本地派生房间标识后校验对方设备的 Ed25519 公钥，仅已授权设备可建立连接。",
      regenKey: "重新生成",
      roomHashLabel: "房间标识哈希：",
      relayHeading: "支持自建私有加密中继",
      relayCopyBefore: "日常点对点直连无需部署服务器。若双方均处于严格对称 NAT 或企业防火墙后无法直连，可在自有 Linux 服务器上运行内置的 ",
      relayCopyMid: " 脚本生成 ",
      relayCopyAfter: " 配置链接；中继节点仅转发加密流量，无法读取设备信息与画面内容。",
      copyCmd: "复制命令",
      copiedCmd: "已复制",
    },
    dl: {
      heading: "下载 FastDesk",
      lead: "免费开源，安装后扫码或输口令直接相连。",
      recommendedTag: "当前设备推荐",
      bottomNote: "桌面端同时包含控制端与 Sidecar 被控端",
      docsLink: "安装与使用帮助",
      allReleases: "全部版本与 SHA256",
      downloadExtPrefix: "下载",
      items: {
        mac: {
          name: "macOS (Apple Silicon)",
          role: "控制 + 被控一体",
          spec: "macOS 13+ · .dmg",
          note: "内置 FastDesk Core 120Hz 10-bit 4:4:4 收发、Metal 渲染与 Sidecar 服务。",
        },
        windows: {
          name: "Windows (x64)",
          role: "控制 + 被控一体",
          spec: "Windows 10/11 · .exe",
          note: "内置 FastDesk Core、D3D11VA Y410 4:4:4 硬解、SudoVDA 超级屏与免密解锁。",
        },
        android: {
          name: "Android",
          role: "移动端控制端",
          spec: "Android 8.0+ · .apk",
          note: "内置 P2P 内核、MediaCodec 硬解与触摸直控。",
        },
        ios: {
          name: "iOS / iPadOS",
          role: "移动端控制端",
          spec: "iOS 16+ · .ipa",
          note: "SwiftUI + VideoToolbox 硬解，适配竖横屏与 iPad。",
        },
      },
    },
    docs: {
      backHome: "返回首页",
      eyebrow: "文档与帮助",
      title: "FastDesk 使用手册",
      lead: "安装与权限设置、屏幕与防窥、跨系统快捷键、自建中继与常见问题都在这里。",
      toc: [
        { id: "quickstart", label: "安装与上手" },
        { id: "architecture", label: "零拷贝与 P2P 原理" },
        { id: "compare", label: "与 RustDesk 等对比" },
        { id: "relay", label: "125-bit 密钥与自建中继" },
        { id: "faq", label: "常见问题" },
      ],
      quickstart: {
        heading: "三步安装与连接",
        lead: "macOS 和 Windows 安装同一个客户端即可互相控制；手机端用于控制桌面设备。",
        steps: [
          {
            num: "01",
            title: "在两台设备安装 FastDesk",
            desc: "桌面端安装后同时启动界面与 Sidecar 后台服务，不需要再单独找“被控端”。",
          },
          {
            num: "02",
            title: "扫码或复制 125-bit 口令配对",
            desc: "首次打开会在本地生成 125-bit 随机口令与 Ed25519 公钥指纹，无需注册账号。",
          },
          {
            num: "03",
            title: "按最近路径直接连接",
            desc: "同局域网或跨网环境优先自动打洞点对点直连，进入桌面即可开启 120Hz 与 4:4:4。",
          },
        ],
        tipsHeading: "各平台首次使用提示",
        tips: [
          {
            platform: "macOS",
            note: "当前测试包如提示来自未识别开发者，请在「系统设置 → 隐私与安全性」底部点击一次「仍要打开」，并在提示时授予屏幕录制与辅助功能权限。",
          },
          {
            platform: "Windows",
            note: "安装向导集成 Apollo 虚拟屏驱动（SudoVDA），无外接显示器或合盖主机也可按本机比例输出 120Hz 画面并支持物理防窥黑屏。",
          },
          {
            platform: "iOS / Android",
            note: "默认点按屏幕直达点击；点击底部工具条可随时展开虚拟键盘、快捷组合键或切换为触控板鼠标。",
          },
        ],
      },
      faq: {
        heading: "常见问题",
        lead: "平时用得最多的几个设置与排障说明。",
        items: [
          {
            q: "为什么不收费也能不限 120Hz 和 4:4:4 真彩？",
            a: "FastDesk 默认通过局域网 mDNS 和跨网 QUIC 打洞让两台设备直接通信，不经官方中心机房转发视频流。没有商业中继带宽账单，就不需要用低帧率或会员墙来回本。",
          },
          {
            q: "125-bit 密钥是否会与其他设备冲突？",
            a: "不会。短数字 ID 在公共节点上容易被枚举碰撞；FastDesk 在本机生成 125-bit 随机密钥并派生房间标识哈希，同时校验双方 Ed25519 设备公钥。即使共用同一台自建中继，不同工作区之间也完全隔离。",
          },
          {
            q: "什么情况下需要配置自建中继？",
            a: "绝大多数家庭宽带、手机热点与同校子网均可直接建立点对点连接。仅当双方均处于严格企业防火墙或对称 NAT 环境无法直连时，才需在自有 Linux 服务器运行 setup-relay.sh 部署加密中继。",
          },
          {
            q: "在 Mac 上控制 Windows，终端 Ctrl+C 会不会被拦截？",
            a: "不会。内置 2×2 智能快捷键矩阵在 Mac→Win 下将 Cmd+C/V 映射为 Ctrl+C/V，同时把物理 Ctrl 键原样透传给远端终端；也可以在控制中心一键切换物理透传模式。",
          },
          {
            q: "完全开源吗，哪里看源码和构建脚本？",
            a: "核心桌面端、Sidecar、P2P 隧道与各平台构建脚本全部开源在 GitHub（PineappleEater/FastDesk），下载页所有安装包也直接对应 GitHub Releases 构建产物。",
          },
        ],
      },
    },
    footer: {
      left: "FastDesk v0.2.10 · FastDesk Core 120Hz · 端到端 QUIC P2P",
      docsLink: "文档与帮助",
      right: "macOS · Windows · iOS · Android",
    },
  },
  en: {
    pageTitle: "FastDesk · 120Hz True-Color Direct P2P Remote Desktop",
    nav: {
      demo: "Desktop Demo",
      mobile: "Mobile & iPad",
      chroma: "4:4:4 Clarity",
      advantages: "Why FastDesk",
      downloads: "Download",
      docs: "Docs",
      toggleToEnTitle: "Switch to English",
      toggleToZhTitle: "切换为中文",
      themeToDark: "Switch to Dark Theme",
      themeToLight: "Switch to Light Theme",
      githubTitle: "GitHub Repository",
      downloadMac: "Download for macOS",
      downloadWin: "Download for Windows",
      downloadAndroid: "Download APK",
      downloadIos: "Download IPA",
    },
    hero: {
      heroEyebrow: "FastDesk 0.2.10 · FastDesk Core 120Hz · macOS · Windows · iOS · Android",
      title: "120Hz True Color, Direct P2P",
      sub: "Built-in single-QUIC native engine. Free, open source, zero paywalls on 120Hz or 10-bit 4:4:4.",
      ctaDemo: "Try Interactive Desktop",
      specs: ["v0.2.10", "FastDesk Core 120Hz", "Win Y410 + Mac 10-bit 4:4:4", "Direct Encrypted P2P"],
      tabConsole: "Console",
      tabRemote: "16:10 Remote Session",
      windowTitle: "FastDesk · Symmetric Controller & Host",
      windowMeta: "Core · 125-bit P2P",
      myDevices: "Devices",
      allTools: "Utilities",
      toolFiles: "File Transfer",
      toolClipboard: "Clipboard",
      toolPorts: "Port Forward",
      toolWorkspace: "Private Workspace",
      toolPrivacy: "Privacy Shield",
      toolControlCenter: "Control Center",
      sidebarFooter: "Direct-First · Host Ready",
      enterDesktop: "Open Desktop",
      hostWinOs: "Windows 11 · FastDesk Core NVENC 10-bit",
      hostMacOs: "macOS · FastDesk Core VideoToolbox",
      hostWinLink: "LAN Direct",
      hostMacLink: "Campus Direct",
      drawerFilesTitle: "File Transfer",
      drawerClipboardTitle: "Shared Clipboard History",
      drawerPortsTitle: "Encrypted Port Tunnels",
      drawerWorkspaceTitle: "End-to-End Workspace",
      folderBadge: "Folder",
      downloadBtnPrefix: "Download",
      transferNote: (name, size) => `Pulled ${name} (${size}) over direct QUIC stream`,
      clipboardSyncLabel: "Sync text and screenshots both ways",
      copied: "Copied",
      copy: "Copy",
      portForwarded: "Port Forward Active",
      workspaceDesc:
        "A 125-bit local passphrase derives your 256-bit tunnel keys and QR pairing payload. Only machines approved in your local Ed25519 allowlist can connect.",
      roomVerified: "Ed25519 verified · No central account required",
      privacyBtn: "Privacy",
      controlCenterBtn: "Control Center",
      pinTopbar: "Pin top bar",
      unpinTopbar: "Unpin top bar",
      exitRemote: "Disconnect",
      ccTitle: "Display & Stream Quality",
      ccResolution: "Resolution",
      ccScale: "Remote Scale",
      ccRateChroma: "Rate & Chroma",
      ccChroma444: "4:4:4 10-bit",
      ccChroma420: "4:2:0 Lite",
      ccPrivacyOn: "Privacy Screen Active",
      ccPrivacyOff: "Enable Privacy Screen",
      ccOpenTaskMgr: "Open Task Manager",
      ccOpenActivityMon: "Open Activity Monitor",
      livePreviewTag: "Live Preview",
      connectingTitle: "Connecting...",
      connectingCancel: "Cancel",
      connectStages: [
        "Probing direct P2P path...",
        "Verifying Ed25519 allowlist & QUIC tunnel...",
        "Negotiating HEVC 10-bit 4:4:4 · 120Hz first frame...",
      ],
      connectedFlash: (linkLabel, rtt, codec) => `${linkLabel} · ${rtt}ms · ${codec}`,
      reconfiguringFlash: "Reconfiguring stream...",
      displayVirtual: "Super Screen",
      displayPhysical: "Physical",
      displayTabPrefix: "Disp",
      popoutMonitor: "Pop out secondary display",
      popoutFlash: "Opened secondary display in native window",
      ccDisplayMode: "Display Mode",
      ccDisplaysTitle: "Remote Displays",
      ccPrimaryBadge: "Main",
      ccProCodec: "Pro Encoding Rules",
      ccFecLabel: "Interleaved XOR-FEC",
      ccVfrLabel: "Static VFR",
      privacySuperBuiltIn: "Super Screen active · Physical screens off",
      enterFs: "Enter Fullscreen",
      exitFs: "Exit Fullscreen",
      muteAudio: "Mute Local Audio",
      unmuteAudio: "Unmute Local Audio",
      readOnlyLabel: "Read-Only View",
      readOnlyBadge: "Read-Only",
      hudToggleLabel: "Bottom-Right Performance HUD",
      fsAutoHideLabel: "Auto-hide Topbar in Fullscreen",
      ccCatScreen: "Resolution & Scale",
      ccCatQuality: "Quality · FPS · Bitrate",
      ccCatWindow: "Window & HUD",
      ccCatSecurity: "Audio & Privacy",
      ccCatTools: "Quick Actions",
      ccBitrateLabel: "Target Bitrate",
      ccBitrateAuto: "Auto (80 Mbps Direct)",
      ccResetWindow: "Reset Window Position",
      ccOpenLauncher: "Open Start / Spotlight",
      fsHintHover: "Hover top edge for toolbar",
    },
    canvas: {
      openAppTitle: "Open Launcher",
      openTaskMgrTitle: "Open Task Manager",
      openActivityMonTitle: "Open Activity Monitor",
      searchWin: "Search apps, settings, terminal...",
      searchMac: "Spotlight · FastDesk Host",
      startApps: ["VS Code", "Terminal", "Files", "Task Manager"],
      taskMgrTitle: "Task Manager · Performance",
      activityMonTitle: "Activity Monitor · GPU",
      privacyHeading: "Host Display Blacked Out",
      privacySub: "Physical monitor output is hidden on site and visible only inside this encrypted session",
      privacyRestore: "Restore Display",
      scaleLabel: "Scale",
      startMenuTooltip: "Start Menu",
      spotlightTooltip: "Spotlight",
      editorTooltip: "Editor",
      terminalTooltip: "Terminal",
      hudConnecting: "Connecting...",
      hudRttSuffix: "ms RTT",
      hudDecSuffix: "ms dec.",
      hudFrmSuffix: "ms frm.",
    },
    mobile: {
      heading: "Built for Phone and iPad Too",
      lead: "Direct tap-to-click by default. Keyboard and trackpad on demand.",
      formIphonePortrait: "iPhone Portrait",
      formIphoneLandscape: "iPhone Landscape",
      formIpad: "iPad Pro",
      targetHost: "Target Host",
      currentScreen: "Active View",
      screenDevices: "Device List",
      screenStream: "Remote Screen",
      pointerMode: "Control Mode",
      modeTrackpad: "Trackpad Mouse",
      modeDirect: "Direct Touch",
      keyboardBtn: "Keyboard",
      keyboardHide: "Hide",
      trackpadToggle: "Trackpad",
      spaceKey: "space",
      enterKey: "return",
      clearKey: "⌫",
      touchTip: "Tap anywhere on the remote desktop directly",
      trackpadTip: "Drag to aim cursor, click or lock drag below",
      spec1Title: "Direct touch first",
      spec1Desc: "Tap any window, button, or code line right on screen.",
      spec2Title: "Keyboard and shortcut strip",
      spec2Desc: "Type live or trigger Win, Ctrl, and Task Manager anytime.",
      spec3Title: "Trackpad mode when needed",
      spec3Desc: "Switch to a precision pointer across phone or iPad layouts.",
      myDesktops: "My Desktops",
      roomReady: "P2P Room Ready",
      lanBadge: "LAN 1ms",
      campusBadge: "Campus 4ms",
      connectBtn: "Connect",
      cursorLabel: "Cursor",
      readyMsg: "Ready · Slide pad below to aim",
      draggingMsg: "Drag lock active",
      trackpadMoveMsg: "Relative trackpad",
      trackpadHintTrackpad: "Drag here to glide remote cursor",
      trackpadHintDirect: "Direct touch active · Tap screen above",
      leftClick: "Left Click",
      dragLock: "Drag Lock",
      dragLocked: "Locked",
      rightClick: "Right Click",
      copyBtn: "Copy",
      taskMgr: "Task Mgr",
      activityMon: "Activity Mon",
      sheetCc: "Control Center",
      sheetFiles: "Remote Files",
      sheetClipboard: "Shared Clipboard",
      sheetChromaLabel: "HEVC 10-bit 4:4:4",
      sheetOn: "On",
      sheetPrivacyLabel: "Host Privacy Blackout",
      sheetPrivacyOn: "Masked",
      sheetOff: "Off",
      sheetClipboardNote: "Synced live with desktop host",
      landscapeSwitch420: "4:2:0",
      landscapeSwitch444: "4:4:4",
      landscapePrivacyOff: "Privacy",
      landscapePrivacyOn: "Unmask",
      restoreDisplay: "Restore Display",
      connectingTitle: "Connecting P2P...",
      connectingSub: "Ed25519 verify · HEVC 4:4:4 IDR",
      connectedToast: (rtt) => `Direct P2P · ${rtt} ms · 120Hz`,
      sheetHudLabel: "Performance HUD Overlay",
      hideBar: "Hide Bar",
      showBar: "Show Bar",
    },
    chroma: {
      heading: "Sharp Code and Fine Text",
      lead: "Full HEVC 10-bit 4:4:4 by default with zero chroma subsampling.",
      preset444: "Inspect 4:4:4",
      preset5050: "50 / 50 Split",
      preset420: "Inspect 4:2:0",
      sidebarNoteCtrl: "Controller",
      sidebarNoteHost: "Host",
      privacyReady: "Privacy Ready",
      badgeWarn: "0 dropped frames",
      codeComment: "Full chroma resolution preserves crisp red/cyan tokens and fine strokes",
      denseRed: "Saturated crimson text renders without horizontal color bleed",
      denseCyan: "11px cyan & CJK text maintains uniform stroke weight",
      denseAmber: "Terminal log: [quic] direct_p2p established (1.4ms)",
      leftTag: "FastDesk · HEVC 10-bit 4:4:4",
      rightTag: "Standard · 8-bit 4:2:0",
      loupeCap444: "4:4:4 Native Chroma Pixels",
      loupeCap420: "4:2:0 Subsampled Bleed",
      loupeSample444: "red · fn encode_hevc_444()",
      loupeSample420: "red · fn encode_hevc_420()",
      stat1Num: "120 Hz",
      stat1Label: "High-refresh output from GPU memory",
      stat2Num: "10-bit 4:4:4",
      stat2Label: "Zero chroma blur on dark themes",
      stat3Num: "Free & Open",
      stat3Label: "No subscription gates on quality",
    },
    adv: {
      sectionTitle: "Fast, Crisp, Direct",
      sectionLead: "Free and open source, with zero-copy GPU presentation over direct P2P.",
      laneVideo: "120Hz 4:4:4 Video",
      laneInput: "Input & Sidecar",
      relayCipher: "Encrypted Only",
      streamingBadge: "Streaming",
      controllingBadge: "Controlling",
      highlights: [
        {
          title: "Built-In FastDesk Core Engine",
          desc: "Single-QUIC 120Hz native host on Windows & macOS—no external Sunshine or Apollo setup needed.",
        },
        {
          title: "True 10-bit 4:4:4 on Mac & Win",
          desc: "Zero-copy Metal & Windows D3D11VA Y410 decode keeps every frame out of WebView.",
        },
        {
          title: "Super Screen & Multi-Monitor Tabs",
          desc: "120Hz adaptive Super Screen, <5 ms privacy shield, <10 ms display tabs, dual windows, and per-display toggles.",
        },
        {
          title: "Local Keys & 0.7s Lock Unlock",
          desc: "125-bit local passphrases, Ed25519 allowlists, and locally encrypted Windows 11 lock-screen unlock.",
        },
      ],
      docsBarText: "Want details on the zero-copy pipeline, RustDesk comparison, or self-hosted relay setup?",
      docsBarCta: "Read Docs & Help",
      pipelineHeading: "Why It Is Faster, Smoother, and Completely Free",
      pipelineLead:
        "FastDesk puts a game-streaming 120Hz zero-copy GPU pipeline inside a cross-platform remote desktop with peer-to-peer QUIC by default—zero vendor relay bills means zero paywalls or FPS caps.",
      pipelineFastLabel: "FastDesk",
      pipelineFastBadge: "120Hz · Zero-Copy GPU",
      pipelineFastSteps: [
        "DXGI / ScreenCaptureKit Capture",
        "NVENC / VT / MF 10-bit 4:4:4",
        "FastDesk Core QUIC + XOR-FEC",
        "Metal / D3D11 Y410 Zero-Copy",
      ],
      pipelineLegacyLabel: "Conventional / RustDesk-Class Tools",
      pipelineLegacyBadge: "30–60Hz · Office Pipeline",
      pipelineLegacySteps: [
        "Generic screen capture & CPU conversion",
        "4:2:0 subsampling or capped bitrate",
        "Shared relay throttling or head-of-line stalls",
        "CPU copy into UI toolkit compositing",
      ],
      pillars: [
        {
          title: "No Vendor Relay Bills, No Paywalls",
          desc: "LAN mDNS and cross-carrier QUIC hole-punching connect machines directly without commercial relay fleets—so we never need 60Hz caps or chroma tiers to cover bandwidth.",
        },
        {
          title: "UDP + FEC & RFI Prevents Stalls",
          desc: "Game-streaming forward error correction (FEC) and reference-frame invalidation (RFI) recover minor packet loss without freezing; files and clipboard stay isolated on the Sidecar channel.",
        },
        {
          title: "Zero-Copy 10-bit 4:4:4 on macOS & Windows",
          desc: "Tauri handles controls while native Metal & Windows DXGI Y410 swapchains present directly from VRAM. Apple Silicon encodes at 3.4% CPU, Windows RTX/Intel decode 10-bit 4:4:4 natively, and packed RGB24 STAGING DMA drives 110–120 fps on hybrid laptops.",
        },
      ],
      heading: "Direct Between Devices, Both Ways",
      lead: "Connects over the shortest direct path; every install acts as both controller and host.",
      flipDirection: "Reverse Control Direction",
      roleController: "Controller",
      roleHost: "Sidecar Host",
      wireDirectLabel: (rtt) => `Direct QUIC Tunnel · ${rtt} · End-to-End Encrypted`,
      wireRelayLabel: "End-to-End QUIC -> Private Blind Relay -> Peer",
      blindRelayBox: "Blind Relay",
      hops: [
        {
          id: "lan",
          label: "LAN mDNS",
          rtt: "1.2 ms",
          desc: "Instant UDP discovery on the same Wi-Fi or wired network.",
        },
        {
          id: "campus",
          label: "Campus Subnet",
          rtt: "3.4 ms",
          desc: "Direct multi-interface routing across campus subnets.",
        },
        {
          id: "quic",
          label: "QUIC Hole-Punch",
          rtt: "16 ms",
          desc: "Punches a direct encrypted QUIC tunnel across ISPs.",
        },
        {
          id: "selfhost",
          label: "Optional Private Relay",
          rtt: "Own VPS",
          desc: "Falls back to your own Linux VPS blind relay only behind strict firewalls.",
        },
      ],
      compareHeading: "Architecture vs. RustDesk & Commercial Tools",
      compareKicker: "Architecture",
      compareColMetric: "Dimension",
      compareColOurs: "FastDesk (Open · Zero-Copy P2P)",
      compareColOss: "Traditional OSS (e.g. RustDesk)",
      compareColTheirs: "Commercial Relay Tools (Paid Tiers)",
      compareRows: [
        {
          metric: "Cost & Feature Caps",
          fastdesk: "100% free & open source; 120Hz, 10-bit 4:4:4, virtual display, and privacy mode unlocked",
          oss: "Open source core, though several fleet/management features require paid server editions",
          commercial: "Free tiers throttle bitrate and cap 30/60fps; high refresh & true color stay paywalled",
        },
        {
          metric: "Video Pipeline & Smoothness",
          fastdesk: "Zero-copy VRAM presentation via native Metal / D3D11 windows (frames never touch WebView)",
          oss: "General-purpose capture & cross-platform UI compositing with higher copy overhead at 2.5K/120Hz",
          commercial: "Free modes favor office 30–60fps; smooth high-refresh streaming typically needs subscriptions",
        },
        {
          metric: "Code & Fine Typography",
          fastdesk: "Native HEVC 10-bit 4:4:4 Full Range preserves sharp red keywords and fine CJK strokes",
          oss: "Defaults to 4:2:0 chroma subsampling, leaving dark-theme red text and thin glyphs soft",
          commercial: "Locked to 4:2:0 on free tiers; 4:4:4 true color sits behind Pro/Gaming plans",
        },
        {
          metric: "Loss Recovery & P2P Path",
          fastdesk: "UDP + FEC + RFI resilience over direct LAN mDNS or QUIC hole-punched tunnels by default",
          oss: "Supports hole-punching and self-hosted hbbs/hbbr without game-streaming FEC/RFI recovery",
          commercial: "Tied to central vendor relays and accounts with peak-hour bandwidth & region throttling",
        },
        {
          metric: "Super Screen, Multi-Monitor & Unlock",
          fastdesk: "Single 120Hz Super Screen, <5 ms privacy shield, <10 ms display tabs, dual windows, per-display toggles & 0.7s Win11 unlock",
          oss: "Focused on support sessions without adaptive 120Hz Super Screen, dual windows, or smart terminal keymaps",
          commercial: "Virtual screens, privacy blackout, multi-monitor views, and device counts are gated per subscription tier",
        },
        {
          metric: "Isolation & Private Relay",
          fastdesk: "125-bit passphrase + Ed25519 allowlist with zero accounts; one-command blind VPS relay",
          oss: "Supports self-hosted hbbs/hbbr, while short numeric IDs require manual ACL hardening",
          commercial: "Device directory tied to vendor cloud login; private relays restricted to enterprise licenses",
        },
      ],
      secHeading: "125-bit Keys & Device Allowlists",
      secCopy:
        "Short numeric room codes invite brute-force collisions. FastDesk generates a 125-bit random secret locally, derives a blinded room hash, and verifies every peer against your Ed25519 allowlist—isolating your machines even if a friend shares a relay.",
      regenKey: "Regenerate",
      roomHashLabel: "Blinded Room ID:",
      relayHeading: "Optional Private Relay in One Command",
      relayCopyBefore: "No server is required by default. When strict corporate or campus firewalls block P2P hole-punching, run the bundled ",
      relayCopyMid: " script on any Linux VPS to generate a ",
      relayCopyAfter: " import URI without exposing host access.",
      copyCmd: "Copy Command",
      copiedCmd: "Copied",
    },
    dl: {
      heading: "Download FastDesk",
      lead: "Free and open source. Install and pair peer-to-peer.",
      recommendedTag: "Recommended",
      bottomNote: "Desktop installers bundle both Controller and Sidecar Host",
      docsLink: "Install & Setup Guide",
      allReleases: "All Releases & SHA256",
      downloadExtPrefix: "Download",
      items: {
        mac: {
          name: "macOS (Apple Silicon)",
          role: "Controller + Host",
          spec: "macOS 13+ · .dmg",
          note: "Built-in FastDesk Core 120Hz 10-bit 4:4:4 host/client, Metal presentation & Sidecar.",
        },
        windows: {
          name: "Windows (x64)",
          role: "Controller + Host",
          spec: "Windows 10/11 · .exe",
          note: "Built-in FastDesk Core, D3D11VA Y410 4:4:4 decode, SudoVDA Super Screen & 0.7s unlock.",
        },
        android: {
          name: "Android",
          role: "Mobile Controller",
          spec: "Android 8.0+ · .apk",
          note: "Rust P2P engine, MediaCodec decoding, and direct touch control.",
        },
        ios: {
          name: "iOS / iPadOS",
          role: "Mobile Controller",
          spec: "iOS 16+ · .ipa",
          note: "SwiftUI + VideoToolbox across portrait, landscape, and iPad.",
        },
      },
    },
    docs: {
      backHome: "Back to Home",
      eyebrow: "Docs & Help",
      title: "FastDesk User Guide",
      lead: "Installation, permissions, displays and privacy shield, shortcuts, optional private relay, and troubleshooting.",
      toc: [
        { id: "quickstart", label: "Install & Setup" },
        { id: "architecture", label: "Zero-Copy & P2P" },
        { id: "compare", label: "vs. RustDesk & Others" },
        { id: "relay", label: "Keys & Private Relay" },
        { id: "faq", label: "FAQ" },
      ],
      quickstart: {
        heading: "Get Started in Three Steps",
        lead: "Install the same desktop package on both Mac and Windows to control either direction; use iOS/Android apps to control from mobile.",
        steps: [
          {
            num: "01",
            title: "Install FastDesk",
            desc: "Desktop installers register both the controller UI and Sidecar background host service together.",
          },
          {
            num: "02",
            title: "Pair with 125-bit Secret",
            desc: "Scan the QR code or paste the locally generated passphrase—no cloud account signup needed.",
          },
          {
            num: "03",
            title: "Connect Direct P2P",
            desc: "Sessions pick LAN mDNS or QUIC hole-punching automatically with full 120Hz and 4:4:4 enabled.",
          },
        ],
        tipsHeading: "Platform Setup Notes",
        tips: [
          {
            platform: "macOS",
            note: "If macOS prompts about an unsigned preview build, click Open Anyway once under System Settings -> Privacy & Security and grant Screen Recording + Accessibility.",
          },
          {
            platform: "Windows",
            note: "Includes Apollo virtual display (SudoVDA) setup for headless hosts, adaptive resolution matching, and physical privacy blackout.",
          },
          {
            platform: "iOS / Android",
            note: "Direct touch clicks immediately at any coordinate; expand the bottom glass bar anytime for the keyboard or trackpad mouse.",
          },
        ],
      },
      faq: {
        heading: "Frequently Asked Questions",
        lead: "Practical answers for daily setup and troubleshooting.",
        items: [
          {
            q: "Why are 120Hz and 4:4:4 free with no tier limits?",
            a: "FastDesk connects peers directly via LAN mDNS and QUIC hole-punching rather than paying for central video relay clusters, so we do not need FPS caps or chroma paywalls.",
          },
          {
            q: "Can 125-bit pairing secrets collide with someone else?",
            a: "No. Unlike short numeric IDs on shared servers, FastDesk generates a 125-bit random secret locally, derives a blinded room hash, and verifies Ed25519 peer keys—even if sharing a private relay.",
          },
          {
            q: "When do I need a private relay server?",
            a: "Only when both machines sit behind strict corporate firewalls or symmetric NATs that block UDP hole-punching. Otherwise P2P connects directly with zero servers.",
          },
          {
            q: "How do Mac shortcuts work when controlling Windows?",
            a: "The built-in 2×2 keymap maps Cmd+C/V to Ctrl+C/V while leaving physical Ctrl untouched for remote terminals, with a one-click passthrough toggle.",
          },
          {
            q: "Where are the source code and release binaries?",
            a: "Everything—desktop clients, Sidecar host, P2P tunnel, and build scripts—lives open source under PineappleEater/FastDesk on GitHub.",
          },
        ],
      },
    },
    footer: {
      left: "FastDesk v0.2.10 · FastDesk Core 120Hz · End-to-End QUIC P2P",
      docsLink: "Docs & Help",
      right: "macOS · Windows · iOS · Android",
    },
  },
};
