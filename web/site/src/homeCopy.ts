import type { Lang } from "./i18n";

export type StepId = "tap" | "copy" | "type" | "page" | "agent";

const zh = {
  hero: {
    title: ["离开座位，", "电脑还在手边"],
    lead: "FastDesk 是开源的远程桌面。用手机、iPad 或另一台电脑，接着用你的 Mac 和 Windows。",
    source: "在 GitHub 上查看",
    facts: "免费，不用注册账号",
    alt: "一台电脑和一部 iPhone 显示着同一个终端，手机上正准备确认提交",
  },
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
