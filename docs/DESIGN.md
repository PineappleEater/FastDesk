# Desktop UI design rules

These rules cover the desktop app in `apps/desktop`: the console window and the
overlay drawn on top of a remote session. The website and the mobile companion
follow the same spirit but are not covered here.

The tokens live at the top of `apps/desktop/src/styles.css`. Accent, surface
and corner presets are applied at runtime by `apps/desktop/src/theme.ts`.

## Principles

1. One action stands out per screen. On a device page the preview opens the remote desktop.
2. Hierarchy comes from size, weight and text color. Boxes, shadows and color
   are not used to rank content.
3. Color carries meaning. The accent marks selection and the primary action.
   Green, amber and red describe state. Everything else is neutral.
4. Use one continuous console background. Keep images and text legible
   when native material is available and when transparency is reduced.
5. Motion confirms that something changed. It does not decorate.
6. Labels are plain nouns. Settings do not carry slogans (see Copy).

## Color

| Role | Tokens |
|---|---|
| Surfaces | `--bg-main`, `--bg-sidebar`, `--bg-surface`, `--bg-subtle`, `--bg-hover`, `--bg-active` |
| Lines | `--border`, `--border-strong` |
| Text | `--text-1` (primary), `--text-2` (secondary), `--text-3` (meta, disabled) |
| Accent | `--accent`, `--accent-soft`, `--accent-border`, `--accent-fg` |
| State | `--green` (online, success), `--amber` (degraded, reconnecting), `--danger` (errors, destructive actions) |
| State tints | `--green-soft`, `--amber-soft`, `--danger-soft` and the matching `-border` tokens |
| Over video | `--glass-bg`, `--glass-sub-bg`, `--glass-border`, `--topbar-bg` |

- The link type (LAN, P2P, Tailscale, relay) is information, not a state. It
  is shown in neutral text.
- Literal colors are allowed only for text and controls drawn over a photo or
  video, the platform's window controls, the custom-color swatch and the logo.

## Type

| Token | Size | Use |
|---|---|---|
| `--fs-xs` | 11px | Badges, meta lines, captions |
| `--fs-sm` | 12px | Secondary lines and descriptions |
| `--fs-md` | 13px | Body text and controls (default) |
| `--fs-lg` | 15px | App name, page, drawer and dialog titles |
| `--fs-xl` | 20px | Preview status |

- `--fs-display` (32px) is reserved for the pairing PIN. Text inside SVG
  diagrams uses the diagram's own units.
- Two weights: `--fw-regular` (400) and `--fw-strong` (600). Microsoft YaHei on
  Windows has no medium weight, so 500 renders as 400 there anyway.
- Monospace (`--mono`, `.fd-mono`) is for IP addresses, ports, versions, codes
  and keys. It is never mixed with Chinese text.
- No letter-spacing, except the PIN.

## Spacing

Even pixel values up to 16, then multiples of 4:
`0 2 4 6 8 10 12 14 16 20 24 28 32 40 48 56 64`. 1px is allowed for hairline
offsets.

## Corners

- Use `--radius-sm`, `--radius-control`, `--radius-tile`, `--radius-card` and
  `--radius-modal`. They follow the corner setting (square, 6px, 12px).
- Use pills for switches, sliders, progress bars, scrollbars and route pickers.
- Give each console toolbar button its own circle. The delete icon remains
  red at rest. Use circles for status dots, help controls and color swatches.
- Other buttons, tags, chips and segmented controls are rounded rectangles.

## Components

- Put explanations in a help mark (`HelpTip`) right after the label, never in a
  line of their own. The text is `--fs-xs` and fades in and out on hover or
  focus. Inside a menu item use `inline`. Keep status, errors, empty lists and
  the consequences in a confirmation visible.
- Keep the attached sidebar, preview and tool strip. Grow the sidebar with
  the window, keeping names on one line with full text on hover. Pin Settings
  below the scroll area. Align the status dot, device name and route vertically.
- Reserve space for Quick Settings and filters first. Scale the remote
  screenshot proportionally to cover the preview, cropping around the center
  when aspect ratios differ. Allow scrolling
  when permission notices, extra controls or zoom need more room.
- Move optional explanations to a question mark that works with hover,
  keyboard focus and click. Keep warnings and actionable states visible.
- Make the preview a single accessible button named for the selected device.
  Click, Enter and Space start the connection. Refresh has its own hit target.
  Keep feedback for offline devices and unavailable hosts visible.
- Quick Settings cards put the label above its value. Use two columns for
  Windows hosts and the local device, three for other remote hosts, and one
  when zoom reduces the viewport to 760px or less. At 1160px and above,
  place the four Windows controls in one row.
- In Settings, place a 12px secondary heading 6px above each group. Use
  13px labels and 12px values. Align values and actions on the right.
- A chevron opens a panel. A refresh icon runs a check in place. A checkmark
  identifies the selected preset. Keep the other preset values aligned with it.
- Use `LiquidTabs` for segmented controls. Buttons and segments are 28px high
  with 12px type. Compact segments reduce horizontal padding only.
- Metadata labels are 18px high with neutral text and fill. Use a colored
  dot next to a written status. Keep counts and connection types neutral.
- Share filter choices and strength values between the device page and
  Settings. Show strength only when a filter is active.

## Elevation

- Separate cards and buttons with spacing and a subtle fill. Keep outlines
  for keyboard focus, higher contrast and inputs.
- `--shadow-sm`: the selected segment and the switch knob.
- `--shadow-pop`: menus, popovers, toasts and tooltips.
- `--shadow-modal`: dialogs and drawers.
- No inset highlights, glows or text shadows. Text over a photo may use one
  small shadow to stay legible.

## Translucency

Build the macOS app with the macOS 26 SDK or later to include native glass.
On macOS 26+, place a single NSGlassEffectView behind the entire console.
Blend the two tint stops across the sidebar edge. With both transparency
values at the default 42%, the tint stays uniform. Adjust only the background
so labels, controls and the remote image stay legible. Give the route picker
and circular buttons their own glass. The title and unused toolbar space
drag the window. Interactive controls and open menus must remain clickable.
Follow WebView bounds on resize, zoom and device changes.
Only clear backgrounds once the corresponding native views are in place.
Keep the solid console on older systems and when the native call fails.

AppKit also draws the stream title bar, fullscreen toolbar, control
center and submenus, tooltip, route offer and telemetry backgrounds. The
WebView owns the controls. The stream window places click-through surfaces
over the video using the reported CSS bounds. Never capture or copy video
frames for this effect. Only clear a web background after AppKit confirms
it fits. Preserve the web background if a menu extends past the window.
Older systems keep standard window materials and the web overlay.
Use solid surfaces with Reduce Transparency or Increase Contrast.

On Windows 11 22H2 and later, use DWM Acrylic for the main window by
default and offer Mica in Appearance. The sidebar and content share a single
backdrop with the same independent tint controls as on Mac. Use Acrylic
on the overlay HWND only within the rounded outlines of visible controls.
Leave the video window untouched. An outside click and its matching release
dismiss Control Center locally. Keep solid surfaces when composition or
transparency is unavailable, in high contrast, or if DWM rejects the effect.

Size the overlay from the visible controls in priority order. A menu takes
precedence over a route offer, then a tooltip, then the idle toolbar.
Hover the display button before opening it and check that both panels fit.
Sweep across the rows and into the side panel. Keep the main material in
place and cancel pending switches when the pointer leaves the list.

Check both themes over dark and bright video. Resize a short window with a
submenu open. Toggle fullscreen and auto-hide, disconnect and reopen. Verify
that no old surfaces remain and the canvas still receives clicks.

`backdrop-filter` is used for route and terminal menus above web content on Mac,
and for the remote overlay (top bar, control center, menus and tooltips).
Use `blur(16px)` without saturation.

## Connection feedback

- Display actual observations from the dial and the per-device route monitor.
  An available relay can carry the handshake before direct connectivity wins.
  Mark a route selected only when the route step is complete.
- Keep the elapsed timer running between events. Never delay a connection to
  show an animation. Use the completed steps’ measured durations.
- Keep the remote toolbar on one surface. Use 13px for the host name and
  latency, 12px for the display, route, timer and controls. Reserve three
  digits for latency so changing measurements do not move the buttons.
  Show fills on hover and for open menus. Use accent icons for toggles.
- When fullscreen is at least 820px wide, give the network submenu 376px
  and use 15px type for route names and RTTs inside it.

## Motion

| Token | Duration | Use |
|---|---|---|
| `--dur-fast` | 120ms | Hover and color changes |
| `--dur` | 160ms | State changes, menus |
| `--dur-slow` | 240ms | Drawers, dialogs, sliding indicators |

- Animate opacity, color and position. The desktop image inside the preview
  can zoom to 105% with 2px of blur on hover, press or keyboard focus.
  Respect reduced motion by using only a brightness change.
- No hover lift, no press scale, no pulsing or glowing decoration.
- Spinners, progress bars and loading placeholders may loop.

## Copy

- Put a space between a number and its unit, for example 18 ms or 120 Hz.
- Give each feature one name and use it everywhere: sidebar, tool bar, drawer
  title, settings and messages.
- Names are plain nouns. No coined four-character names and no selling words
  such as 零, 极速, 一键, 无感, 智能 or 电竞.
- A setting gets a one-line description only when its name is not enough. The
  description says what the setting does, not why it is good.
- Use "·" only to separate two or three short facts in a metadata line.
  Sentences use normal punctuation.
- Keep engineering terms (Core, QUIC, Sidecar, RTT) out of everyday text. They
  may appear in diagnostics and advanced settings.
- Messages state what happened, for example 已切换到 中继 · 深圳.
- Visible text must fit at the smallest window (820 × 580) in Chinese and
  English. When a reason needs more room, the visible line gives the result in a
  few words and the full reason goes in the tooltip.
- Test the header with Windows window buttons, a long device name and an
  active stream. Allow the route picker to wrap, keep the full name in the
  sidebar and tooltip, and keep the route menu inside the viewport at 150% zoom.
- Everyday words: 线路 not 链路, 中继 not 中继节点, 检测 or 查找 not 探测,
  验证 not 鉴权, 切换 not 热切, 直接连接 not 打洞.

| Feature | Chinese | English | Replaces |
|---|---|---|---|
| File transfer | 文件传输 | File Transfer | 文件快传 |
| Clipboard | 剪贴板 | Clipboard | 剪贴板同步, 剪贴板历史 |
| Port forwarding | 端口转发 | Port Forwarding | 端口映射 |
| Terminal | 终端 | Terminal | 远程终端, 系统终端 |
| Auto-unlock | 自动解锁 | Auto-Unlock | 免密解锁, 一键解锁 |
| Display modes | 虚拟屏, 虚拟扩展屏, 物理屏 | Virtual Display, Extended Virtual, Physical Display (short: Virtual, Extended, Physical) | 超级屏 |
| Privacy screen | 防窥 | Privacy Screen | 隐私屏, 防窥黑屏, 防窥黑幕, 隐私盾牌 |
| Route | 连接线路 | Route | 链路, 网络链路, 链路延迟 |
| Automatic route | 自动 | Auto | 自动优选 |
| Faster-route switching | 自动切换到更快线路 | Switch to Faster Routes | 更优链路自动切换, 热切 |
| Relay | 中继 | Relay | 中继节点, 中继加速节点 |
| Connection steps | 查找线路, 验证设备, 设置画面, 启动解码 | Route, Verify, Display, Decode | 网络探测, 设备鉴权, 显示配置, 硬件解码 |
| Device list | 全部设备 | All Devices | 设备管理 |
| Presets | 办公, 省流量, 高帧率, 影视 | Office, Low Bandwidth, High Frame Rate, Video | 办公原色, 省流流畅, 高刷电竞, 影院 10-bit |
| Filters | 原画, 锐化, 暖色, 深色, 鲜艳, 单色 | Original, Sharpen, Warm, Dark, Vivid, Mono | 文字锐化, 夜间护眼, 保色相暗黑, 暗部鲜艳, 水墨阅读 |
| Accent colors | 蓝色, 紫色, 粉色, 橙色, 绿色, 青色, 石墨 | Blue, Violet, Pink, Orange, Green, Cyan, Graphite | 星河蓝, 极光紫, 玫瑰粉, 琥珀橙, 翡翠绿, 海盐青, 石墨灰 |
| Background tints | 默认, 暖白, 浅蓝, 浅绿, 浅紫, 浅粉, 深灰 | Default, Warm, Blue, Green, Violet, Pink, Slate | 默认纯净, 暖纸米, 冰川蓝, 薄荷青, 丁香紫, 樱花粉, 极夜黑 |
| Corners | 直角, 小圆角, 大圆角 | Square, Small, Large | 直角, 利落, 圆润 |

## Checking a change

Run `npm run audit:style` in `apps/desktop`. It prints counts of literal colors,
font sizes and weights, off-scale spacing, pill radii, shadows, blur and
motion. A change should not raise any of them. Counts at the time these rules
were adopted:

| Measure | Before (v0.3.14) | After |
|---|---|---|
| Literal colors in rules | 95 | 30 |
| Font sizes (stylesheet / inline) | 15 / 8 | 6 / 4 |
| Font weights (stylesheet / inline) | 11 / 3 | 2 / 2 |
| Spacing values off the scale | 14 | 0 |
| Pill or circle radii | 54 | 27 |
| `backdrop-filter` | 11 | 4 |
| Box shadows | 43 | 24 |
| Inset highlights | 25 | 0 |
| Hover lift or press scale | 28 | 0 |
| Letter-spacing | 10 | 1 |
| Monospace uses | 61 | 20 |

The remaining literal colors are the exceptions listed under Color. The
remaining pills and circles are switches, sliders, progress bars, scrollbars,
status dots and swatches.
