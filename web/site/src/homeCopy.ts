import type { Lang } from "./i18n";

export type StepId = "tap" | "copy" | "type" | "page" | "agent";
export type ModeId = "direct" | "pad" | "full";

const zh = {
  hero: {
    title: ["离开座位，", "电脑还在手边"],
    lead: "FastDesk 是开源的远程桌面。用手机、iPad 或另一台电脑，接着用你的 Mac 和 Windows。",
    source: "在 GitHub 上查看",
    facts: "免费，不用注册账号",
    alt: "一台电脑和一部 iPhone 显示着同一个终端，手机上正准备确认提交",
  },
  speed: {
    title: "点下去，画面就跟上来",
    lead: "两台设备直接通信，每秒最多 120 帧。网络差也尽量不卡，断了自己接回来。",
    clicks: { title: "约 30 毫秒，新画面就到", body: "这是一次实测里的全部 24 次点击，慢放 50 倍。每个点是一次点击等到新画面的时间，其中 21 次不到 50 毫秒。", label: "24 次点击的延迟分布，单位毫秒，中位数 31 毫秒", unit: "毫秒", middle: "一半在 31 毫秒以内" },
    rates: { title: "每秒 119 帧，几乎不丢", body: "拖一下窗口，每个位置都看得到。实测 99.9% 的画面都送到了。下面慢放 10 倍。", fast: "FastDesk，每秒 119 帧", slow: "每秒 30 帧" },
    drop: { title: "断了，自己接回来", body: "信号断开时，画面停在最后一帧，后台一直重试。10 秒内接上，桌面还在原处，约 0.5 秒就有画面。", label: "手机上显示正在重新连接，最后一帧画面保留着，随后恢复" },
    weak: {
      title: "网络很差，也能接着用",
      body: "一条很差的中继线路：带宽 1.5 Mbps，往返 200 毫秒，丢包 0.5%。三个画面滚动的是同一页，第一个就是那台电脑。",
      panes: [{ name: "那台电脑上", fact: "正在滚动" }, { name: "现在的 FastDesk", fact: "每秒 57–59 帧，慢 0.2 秒以内" }, { name: "改进之前", fact: "每秒 3 帧，慢 5 秒多" }],
    },
    note: "2026 年 12 月实测。延迟和帧率：RTX 5090 笔记本连到 M4 Pro 的 Mac，校园网 Wi-Fi，点对点直连，2560 × 1600，4:4:4 10-bit。延迟从发出点击算到新画面到达，不含本机解码和显示。重连从线路接通算起，10 次的中位数。弱网是本机模拟的线路，演示按测到的帧率和延迟重放。",
  },
  modes: {
    title: "三种操作方式，随时换",
    lead: "看网页、改表格、点很小的图标，顺手的方式不一样。在“操作”里点一下就能换，选过的会记住。",
    label: "操作方式",
    items: [
      { id: "direct" as ModeId, name: "直接触控", when: "看网页、点按钮，最快。", gestures: [["单指滑动", "翻页"], ["点一下再按住", "拖动、选文字"], ["轻点", "点那里"]] },
      { id: "pad" as ModeId, name: "下方触控板", when: "要用左右键，或者一次用很久。", gestures: [["在触控板上滑", "移动光标"], ["左键、右键", "单击，也能按住"], ["滚动条", "翻长页面"]] },
      { id: "full" as ModeId, name: "全屏触控板", when: "目标很小，手指不想挡住它。", gestures: [["在任何位置滑", "移动光标，快划走得远"], ["轻点", "在光标处单击"], ["双指轻点", "在光标处右键"]] },
    ],
  },
  details: [
    { title: "操作时放大", body: "移动光标或打字时，指针附近自动放大，最多 2 倍。停手两秒就恢复。iPhone 和 iPad 可用。" },
    { title: "拖到边缘，画面跟着走", body: "放大后选文字或拖东西，手指靠近边缘，外面的画面会自己移进来。" },
    { title: "电脑上的键都在", body: "Ctrl、Alt、Win、Esc 和方向键排成两行，贴着手机键盘。按 Fn 换成 F1–F12。" },
    { title: "手感自己调", body: "滚动速度、放大倍数、吸附小按钮，都在同一个面板里。" },
  ],
  steps: {
    title: "在手机上，把电脑上的事做完",
    lead: "电脑界面是给鼠标设计的。我们重做了手指的操作方式，先让这五件事顺手。",
    items: [
      { id: "tap" as StepId, title: "点中小按钮", body: "手指点偏一点没关系。落在按钮旁边空白处的点击，会自动点中那个按钮。", note: "适用于 iPhone 和 iPad，iOS 17.4 及以上，可以关闭。" },
      { id: "copy" as StepId, title: "选中，复制", body: "拖过一段文字，手指旁边就会出现“复制”。电脑上复制的内容，手机上直接就能粘贴。" },
      { id: "type" as StepId, title: "打中文", body: "用你手机上的输入法，拼音、手写、听写都行。没打完的拼音显示在键盘上方，选好词才送到电脑。" },
      { id: "page" as StepId, title: "翻长页面", body: "在画面上滑动就能翻页。想用鼠标，就换成触控板：有左右键，也有一条滚动条，速度自己调。" },
      { id: "agent" as StepId, title: "给 AI 回话", body: "让 Codex 或 Claude Code 在电脑上继续干活。它停下来问你时，看一眼结果，点一下确认。" },
    ],
  },
  ipad: {
    title: "iPad 横过来，就是一台电脑",
    body: "画面、触控板和左键各在一边，两只手都有事做。也可以接上键盘和鼠标。连接 Windows 时，FastDesk 会按 iPad 的尺寸新建一块屏幕，画面不变形，也没有黑边。",
    alt: "FastDesk 在 iPad 上显示 Windows 桌面，左侧是控制栏和左键，右侧是触控板和滚动条",
  },
  desk: {
    title: "从另一台电脑连过去，字还是清楚的",
    body: "最高 120 Hz，保留完整的色彩细节。小字、代码和中文笔画，看起来和坐在那台电脑前一样。",
    alt: "FastDesk 桌面端，左侧是设备列表，中间是工作室电脑的实时画面",
    list: [
      { title: "多台显示器", body: "点一下切换屏幕，也可以把两块屏幕放在两个窗口里。" },
      { title: "文件和剪贴板", body: "文字、图片和文件，两边直接互传。" },
      { title: "防窥", body: "打开后，你在远处操作，那台电脑的屏幕保持全黑。" },
      { title: "Mac 和 Windows 互通", body: "⌘ C 自动对应 Ctrl C，手上的习惯不用改。" },
    ],
    chromaTitle: "差别在彩色的字上",
    chromaBody: "很多远程桌面为了省流量，把颜色的分辨率减掉一半以上，深色背景上的红字和蓝字会发糊。FastDesk 默认不减。设备不支持时，会自动换成兼容的格式。",
    full: "FastDesk，4:4:4 10-bit",
    half: "常见做法，4:2:0 8-bit",
    compare: "拖动对比两种画面",
    chromaNote: "同一帧画面分别用 x265 编码，放大后对比，没有修饰。",
  },
  ai: {
    title: "也可以把电脑交给 AI",
    body: "在 Mac 上给一台电脑打开开关，Codex、Claude Code 等 AI 应用就能连上它：看画面、点鼠标、运行命令、传文件。",
    points: ["每台电脑只授权一次，随时可以关掉。", "你一动键盘或鼠标，AI 就停下来等你。", "所有操作都走你自己的加密连接。"],
    command: "添加到 Codex",
    copy: "复制",
    copied: "已复制",
    link: "查看设置方法",
    alt: "FastDesk 设置里的 AI 页面，每台电脑有一个开关",
  },
  trust: {
    title: "连接只属于你",
    paths: { you: "你手边的设备", host: "你的电脑", lan: "同一网络，直连", far: "跨网络，点对点直连", relay: "直连不通时，走加密中继" },
    rows: [
      { title: "没有账号", body: "用手机扫一下电脑上的二维码，两边核对代码，点“允许”就配好了。" },
      { title: "优先直连", body: "两台设备直接通信。实在连不通时才走中继，中继也只能看到加密后的数据。" },
      { title: "端到端加密", body: "密钥在你的设备上生成，也只留在你的设备上。" },
      { title: "中继可以自己架", body: "一台小服务器、一条命令就能运行。也可以完全关掉中继。" },
      { title: "代码全部公开", body: "GPL-3.0 许可，没有付费版。每个版本都由 GitHub 自动构建，并附校验值。" },
    ],
  },
  download: {
    title: "下载 FastDesk",
    lead: "先装在要控制的电脑上，再装在你手边的设备上。",
    yours: "你的设备",
    all: "所有版本和校验值",
    help: "安装和配对说明",
  },
};

const en: typeof zh = {
  hero: {
    title: ["Leave your desk.", "Keep your computer."],
    lead: "FastDesk is an open-source remote desktop. Carry on with your Mac or Windows PC from a phone, an iPad or another computer.",
    source: "View on GitHub",
    facts: "Free, no account needed",
    alt: "A computer and an iPhone showing the same terminal, with the phone about to confirm a commit",
  },
  speed: {
    title: "Click, and the picture is there",
    lead: "Your devices talk to each other directly, at up to 120 frames a second. On a poor network it keeps moving, and after a drop it comes back on its own.",
    clicks: { title: "A new picture in about 30 ms", body: "All 24 clicks of one recorded session, 50 times slower. Each dot is how long one click waited for its new picture. 21 of them took less than 50 ms.", label: "Delay of 24 clicks in milliseconds, with a median of 31 ms", unit: "ms", middle: "Half arrive within 31 ms" },
    rates: { title: "119 frames a second, almost none lost", body: "Drag a window and you see every place it passes. In our test 99.9% of the pictures arrived. Shown 10 times slower.", fast: "FastDesk, 119 frames a second", slow: "30 frames a second" },
    drop: { title: "Drops, then comes back on its own", body: "When the signal goes, the last picture stays and FastDesk keeps trying. Back within 10 seconds, your desktop is where you left it and shows up in about 0.5 s.", label: "A phone showing Reconnecting above the last picture, then the live picture again" },
    weak: {
      title: "Still usable on a bad network",
      body: "A poor relay link: 1.5 Mbps, 200 ms round trip and 0.5% packet loss. The same page is scrolling in all three. The first is the computer itself.",
      panes: [{ name: "On the computer", fact: "Scrolling" }, { name: "FastDesk now", fact: "57–59 fps, under 0.2 s behind" }, { name: "Before our changes", fact: "3 fps, over 5 s behind" }],
    },
    note: "Measured in December 2026. Delay and frame rate: a laptop with an RTX 5090 to a Mac with M4 Pro, campus Wi-Fi, peer to peer, 2560 × 1600, 4:4:4 10-bit. Delay runs from sending the click to receiving the new picture, without decoding and display on the Mac. Reconnecting is counted from the moment the route is up, median of 10. The poor network was simulated on one computer, and the demonstration replays the frame rates and delays we measured.",
  },
  modes: {
    title: "Three ways to control it",
    lead: "Reading a page, editing a sheet and hitting a tiny icon each ask for something different. Switch under Input with one tap. FastDesk remembers your choice.",
    label: "Input mode",
    items: [
      { id: "direct", name: "Direct touch", when: "Fastest for reading and pressing buttons.", gestures: [["Slide", "Scroll"], ["Tap, then hold", "Drag or select text"], ["Tap", "Click there"]] },
      { id: "pad", name: "Trackpad", when: "For real mouse keys and longer work.", gestures: [["Slide on the pad", "Move the pointer"], ["Left and right keys", "Click or hold"], ["Scroll strip", "Scroll long pages"]] },
      { id: "full", name: "Full trackpad", when: "For tiny targets your finger would cover.", gestures: [["Slide anywhere", "Move the pointer"], ["Tap", "Click at the pointer"], ["Two-finger tap", "Right-click"]] },
    ],
  },
  details: [
    { title: "Zoom while working", body: "The picture grows around the pointer while you move or type, up to 2×, and returns two seconds after you stop. On iPhone and iPad." },
    { title: "The edge brings in more", body: "Select or drag on an enlarged picture, and it moves along when your finger gets close to the edge." },
    { title: "The keys a phone lacks", body: "Ctrl, Alt, Win, Esc and the arrows sit in two rows above your keyboard. Fn turns them into F1 to F12." },
    { title: "Set it to your hand", body: "Scroll speed, zoom and help with small buttons are all in one panel." },
  ],
  steps: {
    title: "Finish it from your phone",
    lead: "Computer screens are made for a mouse. We rebuilt how fingers work on them, starting with five things you do every day.",
    items: [
      { id: "tap", title: "Hit small buttons", body: "Your finger can be a little off. A tap on the empty space beside a button goes to that button.", note: "On iPhone and iPad with iOS 17.4 or later. You can turn it off." },
      { id: "copy", title: "Select and copy", body: "Drag over some text and Copy appears beside your finger. What you copy on the computer is ready to paste on your phone." },
      { id: "type", title: "Type in any language", body: "Use the keyboard you already have on your phone, with dictation and Chinese input. The keys a phone lacks sit in two rows above it." },
      { id: "page", title: "Scroll long pages", body: "Slide on the picture to scroll. When you want a mouse, switch to the trackpad. It has left and right keys and a scroll strip, at the speed you like." },
      { id: "agent", title: "Answer your AI", body: "Let Codex or Claude Code keep working on the computer. When it stops to ask, look at the result and tap to confirm." },
    ],
  },
  ipad: {
    title: "Turn your iPad sideways and it is a computer",
    body: "The picture, the trackpad and the left key each have their own side, so both hands have something to do. A keyboard and mouse work too. On Windows, FastDesk adds a display in the size of your iPad, so nothing is stretched and there are no black bars.",
    alt: "FastDesk on an iPad showing a Windows desktop, with the controls and the left key on the left and the trackpad and scroll strip on the right",
  },
  desk: {
    title: "From another computer, text stays sharp",
    body: "Up to 120 Hz with full color. Small text, code and thin strokes look the way they do when you sit in front of that computer.",
    alt: "FastDesk on the desktop with the device list on the left and a live picture of the studio PC",
    list: [
      { title: "Several displays", body: "Switch with a click, or open two displays in two windows." },
      { title: "Files and clipboard", body: "Text, images and files move directly between both computers." },
      { title: "Privacy", body: "Turn it on and the other computer's screen stays black while you work." },
      { title: "Mac and Windows together", body: "⌘ C becomes Ctrl C on its own, so your hands do not have to switch." },
    ],
    chromaTitle: "You see it in colored text",
    chromaBody: "Many remote desktops save data by dropping most of the color resolution. Red and blue text on a dark background turns soft. FastDesk keeps it by default, and falls back to a compatible format when a device needs it.",
    full: "FastDesk, 4:4:4 10-bit",
    half: "Common, 4:2:0 8-bit",
    compare: "Drag to compare both pictures",
    chromaNote: "One frame encoded both ways with x265, then enlarged. Not retouched.",
  },
  ai: {
    title: "Or hand the computer to your AI",
    body: "Turn on one switch on your Mac, and Codex, Claude Code or another AI app can use that computer: see its screen, click, run commands and copy files.",
    points: ["Allow each computer once and turn it off at any time.", "AI stops and waits as soon as you touch the mouse or keyboard.", "Everything travels over your own encrypted connection."],
    command: "Add to Codex",
    copy: "Copy",
    copied: "Copied",
    link: "How to set it up",
    alt: "The AI page in FastDesk's settings, with one switch for each computer",
  },
  trust: {
    title: "The connection is yours",
    paths: { you: "Your device", host: "Your computer", lan: "Same network, direct", far: "Across networks, peer to peer", relay: "Encrypted relay when direct fails" },
    rows: [
      { title: "No account", body: "Scan the code on your computer, compare the characters on both screens and choose Allow. That is all." },
      { title: "Direct first", body: "Your devices talk to each other directly. A relay is used only when that fails, and it sees nothing but encrypted data." },
      { title: "End-to-end encrypted", body: "Keys are created on your devices and stay there." },
      { title: "Run your own relay", body: "A small server and one command are enough. You can also turn relaying off." },
      { title: "All code is public", body: "GPL-3.0, with no paid version. GitHub builds every release and publishes its checksums." },
    ],
  },
  download: {
    title: "Download FastDesk",
    lead: "Install it on the computer you want to reach first, then on the device you carry.",
    yours: "Your device",
    all: "All versions and checksums",
    help: "Installation and pairing",
  },
};

export const HOME: Record<Lang, typeof zh> = { zh, en };
