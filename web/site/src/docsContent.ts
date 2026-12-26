import type { Lang } from "./i18n";

export type Block =
  | { kind: "text"; text: string }
  | { kind: "heading"; text: string }
  | { kind: "steps"; items: string[] }
  | { kind: "list"; items: string[] }
  | { kind: "terms"; items: { term: string; text: string }[] }
  | { kind: "table"; head: string[]; rows: string[][] }
  | { kind: "code"; title: string; code: string }
  | { kind: "links"; items: { label: string; href: string }[] }
  | { kind: "faq"; items: { q: string; a: string; code?: string }[] };

export interface DocSection {
  id: string;
  title: string;
  lead?: string;
  blocks: Block[];
}

export interface Doc {
  title: string;
  lead: string;
  contents: string;
  copy: string;
  copied: string;
  sections: DocSection[];
}

const REPO = "https://github.com/PineappleEater/FastDesk";
const RELAY = "bash skills/fastdesk-relay-setup/scripts/setup-relay.sh --host ubuntu@203.0.113.10";
const FIREWALL = "sudo ufw allow 3340/tcp && sudo ufw allow 3341/tcp";
const HEALTH = "curl -s --max-time 5 http://203.0.113.10:3341/health";
const GATEKEEPER = "xattr -cr /Applications/FastDesk.app";

const zh: Doc = {
  title: "使用说明",
  lead: "从安装到自己架中继，需要知道的都在这里。",
  contents: "目录",
  copy: "复制",
  copied: "已复制",
  sections: [
    {
      id: "quickstart",
      title: "安装和配对",
      lead: "Mac 和 Windows 装同一个 FastDesk，就能互相控制。手机和平板用来控制电脑。",
      blocks: [
        {
          kind: "steps",
          items: [
            "在要控制的电脑上安装 FastDesk，再装到您手边的设备上。",
            "在电脑上点“添加设备”，用手机扫描二维码。如果另一台也是电脑，就复制邀请，粘贴过去。邀请 5 分钟内有效。",
            "电脑会询问是否允许新设备。确认两边显示的 8 位代码相同，再点“允许”。",
            "在设备列表里点开那台电脑，就连上了。",
          ],
        },
        { kind: "heading", text: "各系统的注意事项" },
        {
          kind: "terms",
          items: [
            { term: "macOS", text: "第一次打开被拦住时，在“系统设置 → 隐私与安全性”最下面点“仍要打开”。要控制这台 Mac，还要允许“屏幕录制”和“辅助功能”。只用它控制别的电脑，不需要这两项。" },
            { term: "Windows", text: "用安装程序装，它会装好后台服务、虚拟显示器和防火墙规则，锁屏时也能连接。压缩包版本不用安装，适合只用来控制别的电脑。" },
            { term: "iPhone / iPad", text: "尚未上架 App Store，请通过 AltStore、SideStore 或 Sideloadly 使用 Apple ID 安装。免费 Apple ID 的签名 7 天到期，SideStore 可以在 Wi-Fi 下续签。" },
            { term: "Android", text: "下载 APK 直接安装，系统询问时允许这个来源。以后应用里会提示更新，覆盖安装，配对不会丢。" },
          ],
        },
        { kind: "code", title: "macOS 仍然打不开时，在终端运行一次", code: GATEKEEPER },
      ],
    },
    {
      id: "phone",
      title: "用手机和平板操作",
      lead: "控制栏固定在画面旁边：竖屏在下方，横屏在左侧，可以收起。",
      blocks: [
        {
          kind: "table",
          head: ["想做的事", "在画面上", "在触控板上"],
          rows: [
            ["移动鼠标", "不需要，点哪里就是哪里", "单指滑动"],
            ["点击", "轻点", "轻点；竖屏左键轻点抬手或停住按住，横屏左键按下即点击"],
            ["右键", "长按后松开", "双指轻点，或轻点/停住右键"],
            ["双击", "快速点两下", "快速点两下"],
            ["翻页", "单指滑动", "双指滑动，或用滚动条"],
            ["选文字、拖动窗口", "长按后滑动，或点一下再按住滑动", "点一下再按住滑动，或停在左键上，震动后滑动"],
            ["放大画面", "双指张开", "在画面上双指张开"],
            ["显示所有窗口", "三指上滑，下滑返回", "三指上滑，下滑返回"],
            ["切换窗口", "Windows：三指左右滑", "Windows：三指左右滑"],
            ["切换桌面", "Mac：三指左右滑。Windows：四指左右滑", "Mac：三指左右滑。Windows：四指左右滑"],
          ],
        },
        {
          kind: "list",
          items: [
            "在“操作”里选择直接触控、下方触控板或全屏触控板，也可以调整滚动速度。",
            "使用全屏触控板时，单指沿屏幕右侧滑动即可滚动，双指用来放大和移动画面。",
            "三指和四指手势在屏幕任意位置都有效。iPad 默认由系统使用四指手势，可在“设置 → 多任务与手势”中关闭。",
            "键盘上方有两行电脑按键。点一下 Ctrl 只对下一个键有效，点两下锁定。",
            "“粘贴”会先把手机上复制的文字送到电脑，再粘贴。",
          ],
        },
      ],
    },
    {
      id: "display-modes",
      title: "屏幕和画质",
      blocks: [
        {
          kind: "terms",
          items: [
            { term: "虚拟显示器", text: "连接 Windows 或 Mac 时支持按当前设备的尺寸创建虚拟显示器。Windows 上会同时关掉物理屏幕，没接显示器或合着盖子也能用；Mac 上会镜像到虚拟显示器。断开后都会自动恢复原样。" },
            { term: "物理屏幕", text: "看那台电脑正在用的屏幕，随时可以切换。" },
            { term: "防窥", text: "让那台电脑的屏幕全黑，您这边照常显示。断开后自动恢复。" },
            { term: "多台显示器", text: "在工具栏里切换，也可以在第二个窗口里打开另一块屏幕。" },
            { term: "画质", text: "电脑之间默认最高 120 Hz、10-bit 4:4:4，控制 Windows 电脑时可以选择 144 Hz。硬件不支持时自动换成 4:2:0 或 H.264。网络慢时，手机会自动降低画质。" },
          ],
        },
      ],
    },
    {
      id: "input-mobile",
      title: "快捷键",
      lead: "两边系统不同时，FastDesk 会自动对应常用快捷键。",
      blocks: [
        {
          kind: "table",
          head: ["方向", "怎么对应"],
          rows: [
            ["Mac → Windows", "18 个常用快捷键里的 ⌘ 变成 Ctrl，比如 ⌘ C、⌘ V、⌘ S。按 Mac 上的 Control 会原样送出，所以终端里的 Ctrl C 照常中断程序。⌘ Q 和 ⌘ Tab 留在本机。"],
            ["Windows → Mac", "同样这些快捷键里的 Ctrl 变成 ⌘，Alt 变成 Option。Alt Tab 留在本机。"],
            ["系统相同", "原样送出。"],
            ["切换远端显示器", "Mac 上按 ⌃ ⌘ 1 到 9，Windows 上按 Ctrl Alt 1 到 9。"],
          ],
        },
        { kind: "text", text: "需要把所有按键都送到远端时，在控制中心里打开原样传递。" },
      ],
    },
    {
      id: "ai",
      title: "让 AI 使用电脑",
      lead: "需要一台装有 FastDesk 的 Mac，AI 应用运行在这台 Mac 上。",
      blocks: [
        {
          kind: "steps",
          items: [
            "打开“设置 → AI”，给允许 AI 使用的电脑打开开关。",
            "在同一页复制 Codex 或 Claude Code 的命令，在终端运行一次。",
            "直接告诉 AI 要在哪台电脑上做什么。",
          ],
        },
        { kind: "text", text: "打开后，这台 Mac 上的所有程序都能使用那台电脑，包括以登录用户的身份运行命令。画面和命令结果可能会发给 AI 服务商。只对可以接受这一点的电脑打开。" },
        { kind: "links", items: [{ label: "完整说明（英文）", href: `${REPO}/blob/main/docs/local-agent.md` }] },
      ],
    },
    {
      id: "relay",
      title: "连接和自建中继",
      lead: "设备先尝试直连，连不通时才经过中继。中继只转发加密后的数据。",
      blocks: [
        { kind: "text", text: "默认通过 http://39.108.69.118:3341 查找设备，通过 http://39.108.69.118:3340 中继，两者都在深圳。在桌面端的“设置 → 网络”里打开“仅直连”，就不再使用中继，查找设备和探测网络时仍可能访问公共服务器。如果只停用这个默认中继，又没有其他可用的中继，仍可能使用 iroh 的公共中继。" },
        { kind: "heading", text: "自己架一个" },
        { kind: "text", text: "需要一台 Linux 服务器，先在云服务商的防火墙里放行 TCP 3340 和 3341。然后下载 FastDesk 的源码，在自己的电脑上运行：" },
        { kind: "code", title: "把地址换成您的服务器", code: RELAY },
        { kind: "code", title: "服务器上开了 UFW 防火墙时", code: FIREWALL },
        { kind: "code", title: "检查服务是否在线", code: HEALTH },
        { kind: "text", text: "装好后会显示一个 fastdesk:// 链接。在桌面端的“设置 → 网络”里点“添加中继”，粘贴链接后导入。只想用自己的服务器时，手动选中它，停用公共节点，并确认“高级”里的“信令发现地址”也指向自己的服务器。" },
        { kind: "links", items: [{ label: "更多选项：配额、域名和卸载", href: `${REPO}/blob/main/README.zh-CN.md#自建中继` }] },
      ],
    },
    {
      id: "faq",
      title: "常见问题",
      blocks: [
        {
          kind: "faq",
          items: [
            { q: "能看到画面，但鼠标点不动", a: "在那台 Mac 的“系统设置 → 隐私与安全性 → 辅助功能”里打开 FastDesk。更新后失效时，把开关关掉再打开一次。" },
            { q: "Windows 锁屏了还能连吗？", a: "能，前提是用安装程序安装的。锁屏界面和管理员确认窗口都可以操作。保存解锁密码后，连接时会自动解锁，密码只加密保存在您的设备上。" },
            { q: "没接显示器，或者笔记本合着盖子？", a: "可以用。连接 Windows 时会新建一块虚拟显示器。电脑需要保持开机，不能睡眠。" },
            { q: "为什么没有 120 Hz 或 4:4:4？", a: "两台设备的显卡都要支持。Apple 芯片的 Mac、NVIDIA 显卡和较新的 Intel 核显可以。其他硬件会自动换成兼容的格式。" },
            { q: "开着代理或 VPN 会变慢吗？", a: "FastDesk 会尽量直接使用真实网卡，不经过代理。公司 VPN 如果拦截本地网络，可以在 VPN 里放行，或使用中继。" },
            { q: "陌生人能连上我的电脑吗？", a: "不能。每台设备都有自己的密钥，只有您点过“允许”的设备才能连接。" },
            { q: "为什么免费？", a: "FastDesk 是开源项目，设备之间直接通信，不需要大量服务器。" },
          ],
        },
        { kind: "links", items: [{ label: "没找到答案？在 GitHub 上提问", href: `${REPO}/issues` }] },
      ],
    },
  ],
};

const en: Doc = {
  title: "User guide",
  lead: "What you need to know, from installing FastDesk to running your own relay.",
  contents: "Contents",
  copy: "Copy",
  copied: "Copied",
  sections: [
    {
      id: "quickstart",
      title: "Install and pair",
      lead: "Mac and Windows use the same app and can control each other. Phones and tablets control computers.",
      blocks: [
        {
          kind: "steps",
          items: [
            "Install FastDesk on the computer you want to reach, then on the device you carry.",
            "On the computer, choose Add device and scan the QR code with your phone. For another computer, copy the invitation and paste it there. An invitation lasts five minutes.",
            "The computer asks about the new device. Check that both show the same eight characters, then choose Allow.",
            "Open the computer from the device list, and you are connected.",
          ],
        },
        { kind: "heading", text: "Notes for each system" },
        {
          kind: "terms",
          items: [
            { term: "macOS", text: "If the first launch is blocked, choose Open Anyway at the bottom of System Settings → Privacy & Security. To control this Mac, also allow Screen Recording and Accessibility. You do not need them to control other computers." },
            { term: "Windows", text: "Use the installer. It sets up the background service, the virtual display and firewall rules, and lets you connect while the computer is locked. The ZIP needs no installation and suits a computer that only controls others." },
            { term: "iPhone / iPad", text: "Not on the App Store yet. Install it with AltStore, SideStore or Sideloadly and your Apple ID. With a free Apple ID the signature lasts 7 days. SideStore can renew it over Wi-Fi." },
            { term: "Android", text: "Install the APK and allow the source when Android asks. The app offers later versions itself and keeps your pairings." },
          ],
        },
        { kind: "code", title: "If macOS still refuses to open it, run this once in Terminal", code: GATEKEEPER },
      ],
    },
    {
      id: "phone",
      title: "On phones and tablets",
      lead: "The controls stay beside the picture: below it in portrait, at the left in landscape, where they fold away.",
      blocks: [
        {
          kind: "table",
          head: ["To", "On the picture", "On the trackpad"],
          rows: [
            ["Move the pointer", "Not needed, tap where you want to click", "Slide one finger"],
            ["Click", "Tap", "Tap; quick tap or rest on portrait Left, press directly on landscape Left"],
            ["Right-click", "Hold, then lift", "Tap with two fingers, or tap or rest on Right"],
            ["Double-click", "Tap twice", "Tap twice"],
            ["Scroll", "Slide one finger", "Slide two fingers, or use the scroll strip"],
            ["Select text or move a window", "Hold, then slide. Or tap, then hold and slide", "Tap, then hold and slide. Or rest on the left key until it vibrates, then slide"],
            ["Zoom in", "Spread two fingers", "Spread two fingers on the picture"],
            ["See all windows", "Swipe up with three fingers, down to go back", "Swipe up with three fingers, down to go back"],
            ["Switch windows", "Windows: swipe sideways with three fingers", "Windows: swipe sideways with three fingers"],
            ["Switch desktops", "Mac: swipe sideways with three fingers. Windows: with four", "Mac: swipe sideways with three fingers. Windows: with four"],
          ],
        },
        {
          kind: "list",
          items: [
            "Under Input, choose direct touch, a trackpad below the picture or a full-screen trackpad, and set the scroll speed.",
            "On the full-screen trackpad, slide one finger along the right side to scroll. Two fingers zoom and move the picture.",
            "Swipes with three or four fingers work anywhere on the screen. An iPad keeps four fingers for itself unless you turn that off under Settings → Multitasking & Gestures.",
            "Two rows of PC keys sit above the keyboard. Tap Ctrl once for the next key only, twice to lock it.",
            "Paste first sends the text you copied on the phone to the computer, then pastes it there.",
          ],
        },
      ],
    },
    {
      id: "display-modes",
      title: "Displays and picture quality",
      blocks: [
        {
          kind: "terms",
          items: [
            { term: "Virtual display", text: "Creates a display shaped to your device on Windows and Mac. On Windows it turns the physical screen off and works with no monitor or with the lid closed; on Mac it mirrors onto the virtual display. Everything returns to normal when you disconnect." },
            { term: "Physical display", text: "Shows the screen the computer is using. You can switch at any time." },
            { term: "Privacy", text: "Turns that computer's screen black while yours stays on. It comes back when you disconnect." },
            { term: "Several displays", text: "Switch between them in the toolbar, or open another one in a second window." },
            { term: "Quality", text: "Between computers, up to 120 Hz and 10-bit 4:4:4 by default. When you control a Windows computer, you can choose 144 Hz. FastDesk falls back to 4:2:0 or H.264 when the hardware needs it. Phones lower the quality by themselves on a slow network." },
          ],
        },
      ],
    },
    {
      id: "input-mobile",
      title: "Keyboard shortcuts",
      lead: "FastDesk matches common shortcuts when the two systems differ.",
      blocks: [
        {
          kind: "table",
          head: ["Direction", "What happens"],
          rows: [
            ["Mac → Windows", "⌘ becomes Ctrl in 18 common shortcuts such as ⌘ C, ⌘ V and ⌘ S. The Control key is sent as it is, so Ctrl C still stops a program in a terminal. ⌘ Q and ⌘ Tab stay on your Mac."],
            ["Windows → Mac", "Ctrl becomes ⌘ in the same shortcuts, and Alt becomes Option. Alt Tab stays on your PC."],
            ["Same system", "Keys are sent as they are."],
            ["Switch remote displays", "⌃ ⌘ 1 to 9 on a Mac, Ctrl Alt 1 to 9 on Windows."],
          ],
        },
        { kind: "text", text: "To send every key to the other computer, turn on passthrough in the control center." },
      ],
    },
    {
      id: "ai",
      title: "Let AI use a computer",
      lead: "You need a Mac with FastDesk. The AI app runs on that Mac.",
      blocks: [
        {
          kind: "steps",
          items: [
            "Open Settings → AI and turn on the computers AI may use.",
            "Copy the command for Codex or Claude Code from the same page and run it once in Terminal.",
            "Tell the AI what to do and on which computer.",
          ],
        },
        { kind: "text", text: "Every program on that Mac can then use the computer, including running commands as its signed-in user. The AI provider may receive what is on the screen and what commands return. Turn on only computers where that is acceptable." },
        { kind: "links", items: [{ label: "Full guide", href: `${REPO}/blob/main/docs/local-agent.md` }] },
      ],
    },
    {
      id: "relay",
      title: "Connections and your own relay",
      lead: "Devices try to connect directly and use a relay only when that fails. A relay forwards encrypted data.",
      blocks: [
        { kind: "text", text: "By default FastDesk finds devices through http://39.108.69.118:3341 and relays through http://39.108.69.118:3340, both in Shenzhen. Direct Only under Settings → Network on the desktop turns relaying off. Finding devices and checking the network may still reach public servers. If you disable only this default relay and no other one is available, iroh's public relays may still be used." },
        { kind: "heading", text: "Run your own" },
        { kind: "text", text: "You need a Linux server with TCP 3340 and 3341 open in your provider's firewall. Get the FastDesk source code and run this on your own computer:" },
        { kind: "code", title: "Use the address of your server", code: RELAY },
        { kind: "code", title: "If the server uses the UFW firewall", code: FIREWALL },
        { kind: "code", title: "Check that the service is running", code: HEALTH },
        { kind: "text", text: "It ends with a fastdesk:// link. Import it with Add Relay under Settings → Network on the desktop. To use only your own server, select it by hand, disable the public nodes and check that the Rendezvous Discovery URL under Advanced points to your server too." },
        { kind: "links", items: [{ label: "More options: quotas, domains and removal", href: `${REPO}#self-hosted-relay` }] },
      ],
    },
    {
      id: "faq",
      title: "Questions",
      blocks: [
        {
          kind: "faq",
          items: [
            { q: "I see the picture but cannot click", a: "On that Mac, turn on FastDesk under System Settings → Privacy & Security → Accessibility. If it stops working after an update, turn it off and on again." },
            { q: "Can I connect while Windows is locked?", a: "Yes, if you used the installer. The lock screen and administrator prompts work too. With a saved password FastDesk unlocks the computer when you connect. The password is stored encrypted on your device only." },
            { q: "No monitor, or the lid is closed?", a: "That works. On Windows, FastDesk adds a virtual display when you connect. The computer has to stay awake." },
            { q: "Why do I not get 120 Hz or 4:4:4?", a: "Both devices need a graphics chip that supports it. Macs with Apple silicon, NVIDIA cards and recent Intel graphics do. Other hardware falls back to a compatible format." },
            { q: "Does a proxy or VPN slow it down?", a: "FastDesk uses the real network card where it can and goes around proxies. If a company VPN blocks the local network, allow it there or use a relay." },
            { q: "Can a stranger connect to my computer?", a: "No. Every device has its own key, and only devices you allowed can connect." },
            { q: "Why is it free?", a: "FastDesk is an open-source project. Devices talk to each other directly, so it does not need many servers." },
          ],
        },
        { kind: "links", items: [{ label: "No answer here? Ask on GitHub", href: `${REPO}/issues` }] },
      ],
    },
  ],
};

export const DOCS: Record<Lang, Doc> = { zh, en };
