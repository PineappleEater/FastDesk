# Changelog

All notable changes to FastDesk are documented in this file.

## [Unreleased]

## [0.3.35] - 2027-01-01

### Fixed

- **iOS & iPadOS**: Refined safe-area and notch/Dynamic Island clearance across compact phones (`iPhone SE`, `SE Zoom`, `12 mini`, `12 mini Zoom`), iPad multitasking windows (Slide Over, Split View, Stage Manager, upside-down orientation), and large Dynamic Type (`AX1–AX5`) in both English and Chinese. Kept interactive tutorial cards and banners clear of the dock, floating control tab, and camera cutouts across interior orb placements; capped header/footer scaling in the connection timeline; moved upload chrome and untruncated status messages into the scrollable file list on short windows; made the Files offline/retry view scrollable; and stacked device names above actions in **My devices** at accessibility text sizes.
- **Android**: Added full `configChanges` handling to keep active sessions intact across folding, resizing, rotation, font scale, locale, and RTL changes; aligned horizontal cutout consumption across API `<35` and API `35+` edge-to-edge windows; added 2D obstacle-aware placement for the landscape microphone indicator around tall camera cutouts and left-bezel buttons; improved compact tutorial card typography, filter scrolling, and gap-aware banner clearance; added single-column narrow panel layouts and full text wrapping so privacy modes, microphone controls, and frame rate labels stay legible; and ensured all confirmation dialogs scroll cleanly on short screens at large font sizes.
- **Desktop (macOS & Windows)**: Lowered minimum console window size to `600×500`, clamped main, Mini, and auxiliary windows to the active monitor work area across DPI and scale-factor changes, fixed fullscreen capsule layout collapse on narrower displays, and improved responsive breakpoints for sidebars, modals, port-forward panels, and menus.
- **Companion Web**: Enabled pinch-zoom and `viewport-fit=cover`, adopted `100dvh` with safe-area insets, raised touch input text to `16px` to prevent unwanted zoom, and added container-responsive HUD and shortcut grid layouts.

## [0.3.34] - 2026-12-31

### Changed

- Prepared iOS/iPadOS build `0.3.34 (64)` for Apple App Store distribution: receipt-backed store installs (including App Store Review sandbox runs) now suppress external update polling, TestFlight prompts, and GitHub release links, displaying a clean static version row in Settings and linking `appStoreURL` directly to `id6853079641`.

## [0.3.33] - 2026-12-30

### Changed

- Unified the separate trackpad card and scroll strip in both portrait and landscape on iOS, iPadOS, and Android: removed the standalone floating capsule scrollbar and gap in favor of a single `24 pt` rounded-glass card divided by a full-height vertical hairline into the pointer surface (with portrait left/right mouse keys) and a full-height `48 pt` scroll zone (`+47%` vertical travel in landscape) with ambient gradient wash, finger-tracking optical glow, and synchronized divider illumination.
- Enabled rightmost black/gray bezel scrolling across all three landscape touch modes (Full Trackpad, Trackpad, and Direct Touch) on iOS and Android without adding an unneeded left bezel in Direct Touch; in Trackpad mode, sliding along the rightmost bezel keeps the bezel dark and projects the scroll glow onto the trackpad card's scroll zone at the exact matching height.
- Relocated the landscape live microphone indicator pill to the left bezel (vertically draggable with Dynamic Island / cutout avoidance, migrated to `stream.mic.landscape.v2.y` / `remote.mic.landscape_v2_y`) so it never overlaps right-column controls.
- Updated the interactive first-time tutorial and Gesture Guide on iOS and Android to match the unified vertical-divider trackpad scroll zone, all-mode landscape right-bezel scrolling, and right-column Glacier control tab.

### Fixed

- Fixed landscape right-column controls overlapping the trackpad and right edge in Trackpad and Direct Touch modes by reserving symmetric right-bezel width (`56 pt`, `54 pt` compact) across all landscape touch modes.
- Fixed active microphone sessions pushing **All displays** down in landscape and cascading **Rotate** / **Keyboard** onto the trackpad (`avoidTopTrailing` now applies only in portrait).
- Fixed `rotate.right` / `RotateRight` optical centering offset (`-0.5, -0.5`) and added `@GestureState` plus background-transition drag reset on iOS so an interrupted edge gesture can no longer freeze the landscape Glacier Control tab.
- Hardened macOS host cursor visibility ordering (`mac_input.c`: shortened SkyLight `SLSForceShowCursor` throttle from `16 ms` to `4 ms` and invoked it both before and after `CGEventPost` on mouse motion and button-down events) to reduce cursor flicker when third-party overlay/remote apps hide the system cursor.

## [0.3.32] - 2026-12-30

### Changed

- Redesigned landscape mobile controls into a symmetric right-edge column on iOS, iPadOS, and Android, leaving the left bezel completely clear for invisible upper-left left-click and lower-left right-click keys:
  - Turned **All displays** and the folded **Control** handle into mirrored vertical capsule tabs (`44×68 pt` on Pro Max, `44×60 pt` on Pro, `44×54 pt` on compact phones), filling the gap above **Rotate** with a crisp `10 pt` separation.
  - Styled the landscape **Control** tab in Glacier light-blue Liquid Glass (`#5AB8FF` tint with `#ADE0FF` rim on iOS 26+, translucent gradient fallback on older iOS and Android Compose).
  - Placed **Keyboard** directly above the control tab / expanded 3-button bar (`Display`, `Controls`, `Input`), gliding smoothly in sync with expand/collapse animations.
  - Unified all right-column controls and the `48 pt` expanded bar onto a single `0.0 pt`-drift shared centerline, kept the original `rotate.right` icon with optical centering (`+1.0, -1.0 pt` iOS / `+0.5, -0.5 dp` Android), and bumped the saved orb position key (`remote.dock.orb.v2.x/y`) so existing devices adopt the new layout automatically.
- Updated tall-tab drag bounds, Dynamic Island/cutout avoidance, and fixed top-right button collision bounce to use the full `44×tabH` capsule height across iOS and Android, and kept tutorial spotlight cutouts capsule-shaped for tall tabs.

### Fixed

- Preserved landscape orientation across iOS background/foreground app switches even under Portrait Orientation Lock, while unconditionally restoring `.allButUpsideDown` when rotating back to portrait or leaving the stream.
- Improved end-to-end **Fit Phone** switching reliability across mobile clients and the macOS host:
  - Widened `core_set_display` and `resize_virtual_display` timeouts from `4s` to `10s`, rejected silent Physical fallback when a virtual display was requested, and accepted ±16 px alignment / ±8% aspect-ratio clamps via `virtual_resize_accepted()`.
  - Sent an authoritative `DisplayChanged` snapshot immediately when `ControlMessage::SetDisplay` errors so clients no longer stall waiting for timeout.
  - Returned an explicit error instead of silently falling back to Physical when macOS virtual display creation fails, relaxed macOS virtual display minimum width from `800` to `640` (supporting portrait large-text phone presets), and added `SCShareableContent` enumeration retries (6×150 ms) plus a transient `startCapture` retry.
  - Serialized `DisplayPanel.fit()` against `StreamView.syncDesktopSize()`, always re-applied `.superScreen` when tapping **Fit Phone**, and rolled back `fitWindow` if switching fails on iOS and Android.

## [0.3.31] - 2026-12-29

### Added

- Added a convenient corner **All displays** button across phones, foldables, and tablets on iOS, iPadOS, and Android (using each platform's existing All Displays icon, automatically avoiding notches/Dynamic Island, the floating orb, expanded controls, and the live microphone badge).
- Added a leading **Custom** quality preset (`Custom / Smooth / Balanced / Sharp`) with separate **Frame rate (`30 / 60 / 120 / 144 fps`)** and **Bitrate (`Auto / 8–200 Mbps`)** controls on iOS and Android; changing any individual quality setting automatically switches the preset to **Custom** without dropping a live Core session.
- Added a unified **Edge backdrop** personalization setting (**Gray** default / **Black**) in home settings and the live Display panel on iOS and Android so landscape side bezels and portrait safe-area bars match seamlessly instead of showing mismatched black bars.
- Added landscape split left-bezel mouse keys across Rust touch core, iOS, and Android: **upper-left bezel = left click**, **lower-left bezel = right click** (both press immediately without sliding the pointer).
- Added a first-time visual tutorial across phones and tablets (iOS, iPadOS, and Android) with animated curved Bezier arrows, target spotlights, gesture demo cards, a **Skip** button on every step, and a replay entry under **Home Settings → General → Tutorial**.
- Added a landscape same-position All Displays close hotspot and enlarged the overview `X` close hit area (without moving the icon) on iOS and Android.

### Fixed

- Eliminated the brief "Connecting…" stutter during All Displays switching by caching downscaled display snapshots, capping overview preview streams (`1600×1000`, 8 Mbps LAN), pinning overview dials to the active LAN address, skipping unnecessary virtual-display teardown on physical-to-physical Mac switches, hiding placeholder status during switch transitions, removing redundant client sleep after blocking reads, and tightening keyframe polling.
- Improved 120 / 144 fps smoothness via an iOS ProMotion 120 Hz `CADisplayLink` pacemaker, Android `Surface.setFrameRate` hints, macOS `SCStream` vsync-jitter headroom and deeper `queueDepth`, lifted 120 fps clamps on physical displays (and fixed macOS virtual displays falling back to 60 Hz instead of capping at 120 Hz when >120 fps is requested).

- Fixed **All displays** arrangement and relative proportions by adding backward-compatible `bounds_width` / `bounds_height` fields to `RemoteDisplayInfo` across protocol and macOS/Windows hosts (eliminating the macOS 2× Retina pixel vs logical origin overlap), with an automatic 2× overlap-resolving fallback for legacy macOS hosts.
- Restored smooth, laptop-like two-finger scroll inertia on the landscape right scroll bezel and right-edge scroll strip across iOS and Android:
  - Added a raw 120 Hz coalesced-touch `ScrollVelocityTracker` on iOS so sibling scroll bezels report accurate release velocity (with 65 ms pause damping, mid-stroke direction reversal handling, and consecutive flick velocity carry-over).
  - Wired Android's `onScrollStrip` into `ScrollMomentum`, adopted native Android scroll friction, and added same-direction consecutive flick velocity carry-over.
  - Tuned iOS deceleration to native `0.998` and aligned default `fullTrackpad` scroll speed to `1.0×` on both iOS and Android (preserving saved slider values).
  - Added a sub-pixel scroll remainder accumulator on the macOS host (`mac_input.c`) to eliminate 1-pixel staircase stepping at the tail of inertia scrolls.

## [0.3.30] - 2026-12-29

### Added

- Added a 5-preset **Resolution & text size** menu underneath **Fit phone** on iOS and Android for live virtual-display sizing without reconnecting.
- Added symmetric OLED black bezels in landscape full-trackpad mode with invisible lower-left click and full right scroll zones featuring soft full-zone feathered gradients and finger-centered light blooms.
- Added velocity-aware magnetic edge snapping and spring settling to the landscape floating orb, dodging camera cutouts automatically.
- Added tactile feedback at the exact moment double-tap-and-hold engages left-button dragging in trackpad modes (via `state_code()` bit 3).
- Expanded multi-device layout test coverage across 15+ phone, foldable, tablet, and split-view geometries.

### Changed

- Unified the landscape orb and collapse button into a single persistent `44×44` control with local single-axis unfolding, eliminating ghost cross-screen transitions and keeping the expanded toolbar anchored directly to the orb.
- Improved LAN direct path stickiness across brief Wi-Fi jitter, gave LAN dials a 250 ms head-start over relays, cleared stale rate limits on route/display switches, and raised keyframe bitrate headroom and multi-monitor overview quality on LAN.
- Widened macOS double-click matching tolerance to `550 ms / 10 px` and iOS double-tap tolerance across rapid second taps even after slight fingertip drift or gaps past `180 ms`.

### Fixed

- Fixed macOS **Fit phone** selecting a tiny full-pixel logical mode instead of true 2× Retina HiDPI scaling.
- Fixed returning to **Original** leaving macOS mirrored at a virtual resolution by synchronizing `core_set_display` with host `DisplayChanged`, preventing fallback virtual resizes when `fitWindow == false`, stopping `SCStream` before virtual-display teardown, and restoring every physical display's native mode and refresh rate.
- Fixed macOS remote mouse cursor disappearing in content areas (`SetsCursorInBackground` + `SLSForceShowCursor`), synced mouse event deltas/timestamps, and persisted microphone takeover state for automatic recovery after exits or crashes.

## [0.3.29] - 2026-12-29

### Added

- Automatic update notifications across macOS, Windows, iOS, and Android: all platforms now check for new releases in the background and show a blue indicator dot on the top-right update button (and in Settings) whenever a newer version is available.
- iOS now detects TestFlight installs and supports automatic / one-tap updates via TestFlight; Android opens localized release notes directly and downloads, verifies (SHA-256 and signing certificate), and launches the system installer in-app without leaving to a browser.
- Unified native FastDesk Core across desktop and mobile with Apple Developer signed macOS and TestFlight iOS release pipelines.

### Changed

- Redesigned the macOS Screen Recording and Accessibility setup prompt as a minimal centered dialog with live status, direct relaunch, and post-restart confirmation.
- Desktop background update checks now retry automatically after startup failures, check every 2 hours while running, and fall back to the configured system HTTP proxy on macOS and Windows when direct access to GitHub fails.

### Fixed

- Fixed a bug where QUIC MTU discovery (DPLPMTUD) probe packets dropped on 1280-MTU paths (such as Tailscale, WireGuard, VPNs, cellular networks, and UDP relays) were counted as 16–18% packet loss, causing healthy 5 ms direct connections to drop onto a relay within ~1 second on both desktop and mobile.
- Fixed `PathChoice` sliding loss window resets when idle probe connections drain and close, shortened Backup path recovery to 10 clean keep-alives, suspended idle probes and prewarm caches during active Core sessions, and guarded pinned LAN/Tailscale routes against silent relay landings.
- Fixed plain-HTTP relay probing bias on physical NICs behind VPNs/proxies, pipelined direct path settling with handshake setup, and fixed Windows cold-wake lock-screen unlock detection so cold connections unlock on the first attempt.

## [0.3.28] - 2026-12-27

### Changed

- Centered all mobile stream and device-list notices on iOS and Android: connection failure cards, reconnecting status, display-switch indicators, in-stream warnings/toasts, and device-list error and confirmation cards now appear in the center of the screen instead of pinned at the top or corner.
- Localized raw mobile transport and handshake errors (such as `read control len: connection lost`, handshake timeouts, and Mac Screen Recording permission rejections) into clear Chinese and English messages.

### Fixed

- Fixed an iOS layout bug where the stream failure overlay could stick to the top-left corner of the screen instead of centering.
- Fixed a QUIC handshake race on the host where closing the connection immediately after writing a rejected `ServerHello` could drop the actual rejection reason (for example missing macOS Screen Recording permission) and surface a generic connection-lost error on clients.
- Fixed desktop P2P hot route cutover stalls where the host closing the old path (`migrated_to_new_path`) raced ahead of the client's connection swap and triggered a concurrent auto-reconnect storm; prevented `auto_switch_better_route` from overriding a manually selected route 36 seconds later and reset the desktop ABR controller after reconnect so video bitrate recovers instead of staying stuck at a degraded rate.

## [0.3.27] - 2026-12-27

### Added

- Phones and tablets can now take over the computer's microphone from the control center. Turning the microphone on enables hardware echo cancellation on the phone, streams low-latency voice audio over QUIC to a virtual microphone on the computer (`FastDesk Microphone`, BlackHole, VB-Cable or Steam Streaming Microphone), and automatically restores the computer's previous default input when turned off or disconnected. macOS builds also bundle a user-space `FastDeskMicrophone.driver` CoreAudio plugin.

### Changed

- Right-edge scrolling in full-trackpad mode and the separate scroll strip on phones and tablets now show only a finger-following dynamic light glow while scrolling, with no scrollbar indicator pill.
- Warning toasts on phones and tablets (including outdated-host microphone prompts) now appear pinned above all open panels and backdrops in a pale-yellow warning banner with bilingual text.

### Fixed

- Connecting with `Original` selected, or switching from `Fit phone` / `Fit iPad` back to `Original`, on phones and tablets now starts/stays in physical display mode instead of creating a virtual display and changing the computer's resolution. macOS also explicitly restores each physical display's saved logical and pixel mode after unmirroring.
- Switching between apps while the remote microphone is active now pauses microphone capture and automatically resumes taking over the computer microphone when returning to FastDesk.
- On phones and tablets, sliding with one finger on an enlarged picture now only scrolls the remote page instead of also panning the viewport; moving and zooming an enlarged picture is strictly two fingers, eliminating scroll/pan gesture conflicts.
- Fixed a crash (`SIGABRT`) when backgrounding the iOS/Android app during a Core stream where video decoder refresh requested an IDR keyframe from a non-Tokio thread (`fire_idr_throttled` now spawns on `shared_runtime()`), and synchronized `MicCapture` buffer teardown on iOS.
- Fixed rare cases where touch input could stop responding by pruning dropped UIKit ghost touches on iOS, auto-reopening or recovering the Core binary input stream if it resets, and moving the live microphone pill into a bounded overlay.

## [0.3.26] - 2026-12-26

### Added

- Swipe with three fingers anywhere on the screen of the phone or tablet, and the computer does what its own trackpad would. Up shows all windows and down goes back. On Windows, down shows the desktop and sideways switches windows, and four fingers sideways switch desktops. On a Mac, down shows the windows of the app and sideways goes to the next space or full-screen app.
- Macs now create a virtual display shaped to match your phone or tablet (`Fit phone` / `Fit iPad`) and restore the Mac's displays when you disconnect.

### Changed

- The left and right keys on the portrait trackpad remain part of the pad so a finger can slide across them to move the pointer. A quick tap clicks on lift with visual and haptic feedback, resting about 0.19 s presses and holds for dragging, and the standalone left button in landscape clicks immediately on press.
- The landscape control bar now shows icons without labels so text never overflows the capsule, the scroll strip shows a finger-following glow, and the entire right edge activates scrolling in landscape.
- Phones, tablets and computers now allow up to 200 Mbps by default on Wi-Fi and wired networks (Smooth on mobile stays at 8 Mbps) and start at the full rate right away on a local network. A still screen still sends next to nothing, so the higher limit only makes new windows sharp faster. On Windows, larger single frames are allowed at high bitrates so a full-screen switch is sharp on the first frame.
- On mobile data, phones and tablets keep the limits they had, 20 Mbps for Balanced, 60 Mbps for Sharp and 45 Mbps for 120 fps. The limit changes with the network, also in the middle of a session.
- Both mobile trackpads now share a unified Mac-style velocity acceleration curve with sub-pixel low-speed precision, full 120/240 Hz coalesced touch velocity sampling on iOS and Android, and 1:1 relative cursor precision on Windows (bypassing USB mouse double-acceleration) and Retina macOS displays.

### Fixed

- A Mac now takes Ctrl with the arrow keys, F11 and the other function keys from a distance. Mission Control, the windows of the app, switching spaces and showing the desktop did not react to them. The swipes need this version on the Mac.
- On a local network, a phone or tablet could leave for the relay a few seconds after it connected, and the picture stayed blurry for about a minute. Opening windows quickly lost a few pictures, and that was taken for a bad connection. It now stays on the local network and only lowers the bitrate, in one step where most of it gets lost.
- When something big appeared after a still picture, the computer took the quiet time before it for a slow network and cut the bitrate to a fraction. It now measures only while something is waiting to be sent.
- Large window switches now travel over the same datagram channel with error correction as smaller frames (up to 1 MB) instead of taking a separate stream that later frames could overtake, a lost single-packet picture is asked for again right away instead of waiting for a full refresh, and occasional packet loss on Wi-Fi no longer drags the bitrate below what the path has just carried.

## [0.3.25] - 2026-12-25

### Added

- The relay works over UDP as well. Over TCP, one lost packet held up everything behind it, so between distant networks the picture came late and in heaps. Now the relay and each device repair losses with a few extra packets, and what is lost for good no longer holds anything up. It is used by itself where the relay, the computer and the other device all have it, and a session moves there or back without ending. Everything else uses the relay over TCP as before. Self-hosted relays need UDP port 3340 open.

### Changed

- A connection over a long distance reaches its full bitrate within about three seconds instead of up to ten, and no longer drops it again a few seconds later.

### Fixed

- After the picture stood still for a while, the first movement could take seconds to appear, and the picture stayed blurry after that. The computer took the few small packets of a still picture for all the network could carry. It now remembers the speed from before. This concerned every kind of connection.
- A letter typed on a still screen, or the last picture of a movement, is sent again shortly after when no other picture follows. A lost packet delayed it by up to a second.
- When a picture got lost on a direct connection, phones and tablets kept asking for parts of it that were of no use any more, which held up the new picture they needed. Pictures that follow a new full picture on its way are now kept instead of being dropped.
- After an interruption, phones and tablets kept lowering the bitrate for many seconds, and the picture stayed blurry.

## [0.3.24] - 2026-12-25

### Added

- Phones and tablets have the display filters of the computer app: Sharpen, Warm, Dark, Vivid and Mono, each with adjustable strength, under Display. They only change what this device shows. On Android they need version 13 or later.
- The control center on phones and tablets lets you choose the route: Auto, Direct, Tailscale where the computer has it, or Relay. The session goes on while the route changes, and a route that does not connect leaves everything as it was. The choice is remembered for each computer. The line above it tells why Auto stays on the relay, for example because a direct route loses packets.

### Changed

- On phones and tablets, Auto tries a direct route beside the running session and only moves there when it is faster than the relay and loses almost nothing. When a direct route gets worse, the session goes back to the relay. Before, the first direct route that opened carried the picture, even when it lost half of all packets.
- A computer no longer leaves the relay for a direct route that is much slower.
- While a VPN is on, a computer measures whether direct connections are faster with or without it. Before, they followed whatever suited the relay, so a VPN could slow them down.
- On phones and tablets, an enlarged picture that follows the mouse now moves past its border when the mouse gets close to the edge of the desktop. An empty strip appears there, and the mouse stays 72 points away from the edge of the screen instead of ending up where it is hard to see. Two fingers still stop at the border with the full trackpad.
- Always follow no longer keeps the mouse near the middle. The picture moves evenly with the mouse across the whole desktop.
- With the trackpad layouts, the mouse speed is adjustable from 0.5× to 2×, under Input and in Settings.
- An enlarged picture that two fingers let go of coasts to a stop instead of freezing.

### Fixed

- On Windows, a tap or a click from a phone, tablet or another computer lands on its exact pixel. It could end up one pixel to the left and above.

## [0.3.23] - 2026-12-25

### Fixed

- Chinese, swiped and dictated text typed on a phone or tablet no longer fails for the rest of a session after the connection was lost once. Typing, the clipboard, files, the terminal and unlocking went over a connection of their own, which was never opened again when the picture reconnected. It now comes back by itself with the next request.
- A text that gets lost with its connection is sent again for up to 20 seconds, and the computer types it only once. This needs the new version on the computer too; with an older one, a text whose arrival is uncertain is reported instead of sent twice. When a text cannot be typed, the message says which one and why.

### Changed

- On phones and tablets the picture no longer ends in a gray bar under the camera. The strip above it takes the colors of the picture's top edge and follows them as they change. On iPhone and iPad this needs iOS 17.4 or later.
- Clicking with a finger, left or right, is answered by a light vibration in every touch layout. A connected mouse stays silent. The system setting for touch feedback turns it off.
- With the full trackpad, one finger scrolls along the right side, marked by a thin line, also while the picture is enlarged. Two fingers there only zoom and move the picture, so the two no longer get in each other's way. A tap along the side still clicks.
- Following the mouse on an enlarged picture has two styles: always, which keeps the mouse near the middle with a little room to move, and only when the mouse gets close to the edge. Hold the tile under Input to choose, or pick one in Settings. Always is the default. With the trackpad layouts, the picture now also follows after you enlarge it with two fingers, and it keeps up with fast strokes.
- The website and README are rewritten in plain product language around what FastDesk is built for: high bitrates and frame rates, weak networks, and control from phones and tablets. They now show landscape photography and a game, with enlarged comparisons of bitrate and color. The website runs the desktop app's own interface, so visitors can try its colors, transparency, corners and dark mode, and it shows the Liquid Glass panels on the phone and the display filters.

## [0.3.22] - 2026-12-24

### Changed

- Phones and tablets now fit the computer's picture to their own shape by default, on one virtual display. Choosing one of the computer's own displays switches to it instead of adding it, and Fit phone switches back. Both together remain a choice under Display to use.
- Each touch layout remembers its own scroll speed, from 0.25× to 3×. The full trackpad starts at 0.5×, and the page settles sooner after you let go.
- The key that hides the keyboard on phones and tablets is blue, twice as tall and always at the right end. A swipe down on the keys hides the keyboard too. Del moved to the Fn page in portrait.
- While you type, the enlarged picture follows the text cursor, or the mouse pointer where the computer cannot tell where the text cursor is. Both sides need this version for the exact position.
- When a computer is still locked after you connect, phones and tablets ask for its password right away and offer to save it. They also unlock it after a reconnect, unless someone locked it while you were connected. A wrong password is tried only once.
- All displays opens and closes with a transition: the picture shrinks into its place among the displays, and the one you choose grows to full size.
- With the full trackpad, an enlarged picture stops at the edge of the screen instead of leaving an empty strip beside it.
- When a connection goes silent for about two seconds, phones and tablets open a second one beside it and move over if that gets through first. The computer notes in its log how the previous connection was lost.
- On phones and tablets, the picture glides to its new place when the keyboard opens, the zoom changes or it follows the mouse, instead of jumping. While it follows, it moves only as far as needed.
- Following the mouse while enlarged can be turned off, under Input or in Settings. With zooming while you work on, the picture returns to full view about 0.7 seconds after you let go, instead of two.
- The Tools page on iPhone and iPad shows the computer's current picture, larger tiles for Terminal, Files, Clipboard and Task Manager, and a row to unlock, lock, sleep or restart. It keeps its layout while the connection opens.
- Every device has a ⋯ button above its connection that opens its tools. On Android they open as a panel with the same parts. A green dot before the name replaces the word Online.
- Desktop previews fade in, and the cards keep their size while a preview loads. The panels of a running desktop fade in and out instead of sliding through the bar.
- New website and README, with live demonstrations inside the real app interfaces: the phone answers an AI and the computer follows, an iPad turns on its side, each phone gesture plays out, and direct touch, the trackpad and the full trackpad each have their own demonstration. Measured delay, frame rate and poor-network results are shown with the conditions they were measured under. The website follows the system's light or dark appearance, honors reduced motion and loads smaller fonts.

## [0.3.21] - 2026-12-24

### Changed

- While connected, phones and tablets have one fixed bar with five buttons: Display, Rotate, the control center, Input and Keyboard. It sits under the picture in portrait and at the left in landscape, where it folds away. It replaces the floating shortcut, its More menu, the display button at the top right and the optional top bar, and never covers the picture.
- The control center is a single panel with every action in view. Disconnect is in the middle of its bottom row and works at once. Only Sleep and Restart ask first.
- Display opens a row of the computer's displays with quality, picture shape and zoom right below. Input has the touch layout, the scroll speed and zooming while you work.
- The keys above the keyboard on phones and tablets fill two rows of eight and no longer scroll, with Paste, ^C, Home and End added. Paste sends what you copied on the phone and pastes it on the computer.
- After you drag over text or double-tap a word on a phone or tablet, a Copy button appears beside your finger.
- The phone and tablet apps use the same words, corner sizes and way to close a page everywhere, without technical names. The mapping of hardware keys is now remembered, and moved to Settings together with the steps of the last connection.
- The home screen on iPhone and iPad has a floating bar with Devices, Files, Tools and Settings. Browse files, open a terminal, sync the clipboard, or lock, sleep and restart a computer without opening its desktop. On Android the bar has Devices and Settings. Input mode, quality and other defaults no longer slide down as the device list grows.
- Choose the language of the interface in Settings on every client: System, 简体中文 or English. The phone apps are now fully available in both.
- On phones and tablets, the picture works like a tablet: tap to click there, slide one finger to scroll. The pad works like a laptop's: slide to move the pointer, tap to click, tap with two fingers to right-click. On both, tap and then hold to drag. All three touch layouts follow the same rules.
- Left and right mouse keys below the pad in portrait, and a left key at the left edge in landscape, replace Hold left. Hold one with your thumb while another finger moves.
- The scroll strip moves the page twice as far and no longer loses slow movement. Set the scroll speed from 0.5× to 3× in Settings or under Input. It applies to the strip, two fingers and slides on the picture.
- The portrait pad is more compact and leaves more room around the picture to pinch with both hands.
- On Android, Back opens the control center instead of leaving the computer. The status bar is hidden while connected. On a small phone in landscape, the extra keys stand beside the picture while you type. Your macros are now under Clipboard as saved text.
- A warmer multicolor FastDesk mark replaces the blue version across desktop, mobile and the website.
- Allow AI once per computer. Turn it on under Settings → AI on Mac, and Codex, Claude Code or another AI app can use that computer until you turn it off. Access no longer ends after a disconnect, a display switch or three idle minutes.
- AI apps can list the allowed computers and open one by themselves. They start FastDesk in the background if it is closed, and close the desktop they opened when the task is done.
- AI apps can run commands on an allowed computer and copy single files in both directions, without opening its desktop. The host needs this version too. Pausing AI or turning it off also stops the commands it started.
- Using the remote desktop no longer ends AI access. AI stops while you click or type, then looks at the screen again and continues. The toolbar button pauses and resumes it.
- Explanations moved into small question marks next to the label. They fade in when you hover over them, in smaller text.
- On iPhone and iPad, zooming in while you work is under Input → Zoom while working.
- Phones and tablets notice a dead connection in 4 to 6 seconds instead of up to 30, and keep trying to reconnect for several minutes instead of three times. They try again right away when the network returns or you come back to the app, and stop when the computer turns the device away.
- When another device takes over a computer, the first one says which device it was instead of showing a frozen picture. It stays disconnected until you choose Take back. Automatic reconnects no longer take a computer from the device that is using it. The computer and both devices need this version.
- A computer that just started, woke up or was updated lets your devices in as soon as it has checked the list in My devices, instead of turning them away. Mac and Windows look it up again and retry for 20 seconds, and phones try three times. FastDesk no longer switches to the old compatible engine unless the computer needs it.
- Text you copy on the computer is ready to paste on your phone or tablet right away, and so are images on iPhone and iPad. You no longer fetch it from the Clipboard page. A Copy key above the keyboard copies the selection. On Windows and Linux hosts it does not stop a running program the way Ctrl+C can in a terminal.
- The letters of an unfinished Chinese or Japanese word show above the phone keyboard, and FastDesk tells you when typed text did not reach the computer.
- On iPhone and iPad, a tap that lands on an empty spot right beside a small button or link goes to it. In a simulation on six web pages at phone size, taps with a typical finger error reached small icons 54% of the time instead of 43%, and landed on a wrong one 14% of the time instead of 10%. Turn it off under Input or in Settings, for drawing for example. It needs iOS 17.4.
- While you drag or select on an enlarged picture, moving to the edge of the screen brings in the rest.
- Phones and tablets lower the picture quality on a slow or unstable network by themselves, up to the quality you chose. Before, they kept asking for the full rate, which filled the network with old pictures.
- On a network that loses packets, the picture no longer stays black or frozen while the connection is still open. The computer skips old pictures instead of sending a piece of each, and sends again what got lost even over long distances. Both sides need this version for the full effect.
- While a phone or tablet reconnects, the last picture stays on screen under a small bar at the top.
- On phones, choosing the sharpest quality no longer makes Windows buttons and text a quarter smaller.
- Connecting right after a computer restarts, updates or changes networks no longer follows its old address for up to 18 seconds.
- Unlocking a Windows computer while connecting no longer waits for the lock screen process to exit, which took most of a second.
- A small `connection.log` on each computer records when connections start, fail and end. It stays on the computer and contains no addresses, keys or passwords.
- In full screen on Mac and Windows, the top bar stays visible while the connection is lost.

### Removed

- The connection details at the top of the remote desktop on Android. The control center shows the route and delay.
- Voice control on iPhone and iPad, along with its microphone and speech permissions. To dictate text, use the microphone on the system keyboard. Voice control on Mac stays.

## [0.3.20] - 2026-12-22

### Added

- When a new device asks to join My devices, the other devices ask you right away. Desktops show the device name and code in the middle of the window, and send a system notification when FastDesk is in the background. Phones and tablets show the same question over the open screen. Closing it with Later leaves the request in My devices.
- Port forwarding keeps a list of named rules for each device. Rules reconnect after a drop and can turn on when FastDesk starts. Pick a common service or find the ones running on the other device, and reach other machines on its network. Set the SSH address, user and port per device. When a rule fails, FastDesk says why.
- Open the FastDesk website from the sidebar, the tray menu or the mobile menu. Add device links to the client downloads.

### Changed

- On phones and tablets, the keyboard zooms in around the last pointer position and restores the previous view on dismissal. Use Fit virtual display to window to match the available desktop area as you rotate.
- Mobile input takes priority over bulk transfers. The mobile player avoids replaying obsolete frames after a decoder backlog.
- Mobile clients fade from the device list to the connection timeline and into the desktop. In landscape, the toolbar splits around the camera and video reaches the bottom edge.
- Tap Displays at the edge of a Core session to switch screens. All displays puts enabled screens in the host's arrangement. Pinch or pan with two fingers, then tap a screen to control it.
- Keep one finger down while dragging a selection and use two more fingers to zoom or move the view without releasing the remote mouse.
- Drag on the second tap to select text in full-screen trackpad mode. When zoomed in, pan any edge of the desktop to the middle of the screen.
- Rotate the remote view with an on-screen button. In landscape, actions sit on the left and the separate trackpad and scroll strip sit on the right. In portrait, the trackpad stays below the desktop.
- Switch input modes on the device list and see the resolution and refresh rate of the selected preset.
- The mobile shortcut follows the finger directly. The trackpad uses spare height below the desktop and makes room for the picture during a pinch.
- Drag the mobile control panel by its header or place the shortcut anywhere on screen. Settings tabs fade between pages and no longer refresh with frame counts. On iOS 17 or later video submission runs off the main thread.
- The bottom trackpad moves the pointer at a constant ratio and slows it down when zoomed. Fit or fill the video area with one tap, pinch the picture to zoom and move two fingers to pan. Two fingers on the pad still scroll the remote document.
- On phones and tablets, swipe to move the pointer in Direct Touch and pause before sliding to drag. In full-screen trackpad mode, switch fingers during a drag or briefly lift at the edge and continue. Two-finger scrolling and the scroll strip coast on release using system motion settings. Touch again to stop.
- Desktop, Android, iPhone and iPad now show a fading connection timeline with measured route, handshake and video events. Review the last attempt from the desktop preview or the Session tab on mobile. Fast connections open immediately.
- After you disconnect, a Windows host keeps its virtual display for 10 seconds. Reconnecting within that time skips the display switch, and the picture returns in under a second instead of about four. The monitors come back after 10 seconds, or at once when you disconnect and lock, when a guest session ends or when you turn hosting off.
- On the first connection to a Windows virtual display, the connection steps stay visible until the remote desktop shows something. The stream window no longer opens on a black screen. After about three seconds it opens anyway.
- The QR code for adding a device appears right away. It no longer waits for the server.
- Add device lists all your devices in a scrolling list. Edit names and groups, mark favorites or remove devices there. Manage opens All devices, which now includes phones, tablets and the recovery key. It shows this computer first and lets you mark favorites.
- The update window shows release notes in the language of the interface, with headings and lists.
- Device cards take one row, sidebar rows share one height, and menus in Settings match the rest of the window.

### Fixed

- "Lock on disconnect" could be lost because the connection closed before the host had received the request.

## [0.3.19] - 2026-12-22

### Upgrade notes

Existing pairings stay in place until you choose to enable device sync. Enabling sync clears old device records and saved unlock passwords. Pair each device again. The Android release now uses a persistent signing certificate. See [Android upgrades](apps/mobile/ANDROID_RELEASE.md) before replacing an older installation.

### Added

- My devices syncs names, groups, favorites and offline computers without an account. Any member can confirm an invitation or remove another device. Existing installations can opt in and pair again.
- Temporary sharing grants control of one physical desktop for a single session. Recovery keys can replace a lost set of devices. See [device sync](docs/DEVICE_SYNC.md).

- Android can download and verify an update in the app, show progress and open the system installer. Both mobile apps can check for releases from the pairing screen or device list.
- Online devices show a desktop screenshot on mobile. Tap to connect, expand the image or refresh it. Choose input and video settings before starting a session.

### Changed

- Mobile pairing offers separate scan and paste actions. Workspace edits can be cancelled. The desktop preview fits split windows, supports local zoom and pan, and keeps the controls alongside it in landscape. Choose Session to disconnect from the control center.

- Android uses the FastDesk launcher icon. Android, iPhone and iPad share a simpler device list, pairing screen and control center. Glass is reserved for navigation and floating controls.

### Fixed

- Mobile connection failures release busy controls. Windows-only operations stay hidden on macOS hosts, including hosts identified as Darwin. Android waits for a positive unlock response before saving an entered password.

- Mobile clients check decoder capabilities before connecting. Android defaults to H.264 at 1080p60, drains the decoder even when the desktop is static and waits for a displayed picture before enabling input. If video arrives but the first picture cannot be displayed, FastDesk can retry once at 720p.

## [0.3.18] - 2026-12-21

### Added

- Mac Core sessions can share a remote display and input with a [local MCP client](docs/local-agent.md). Sharing requires approval for each session and ends on manual takeover.

- [Mobile trackpads](apps/mobile/MOBILE_UI.md#touch-layouts) now offer bottom and full-screen layouts alongside direct touch. Hold the left button across multiple strokes to select longer passages. iOS and iPadOS 26 use system glass on more controls.

- Mac controllers can choose [cloud voice](docs/mac-cloud-voice.md) or on-device recognition from the session microphone. Cloud voice uses microphone audio and a remote image per utterance. It supports spoken corrections, text targets, scrolling and dictation. Return requires confirmation by default.

### Fixed

- Mobile trackpads adapt pointer travel to finger speed and remote resolution. Slow movements stay precise, fast swipes cover more of the desktop, and dragging uses less acceleration.
- Direct connections in automatic bitrate mode wait for sustained video traffic before increasing the rate. A latency spike pauses the increase, and persistent congestion reduces the rate.
- Mac controllers can opt into temporary Windows clipboard paste for longer voice and agent input under Controls → Input & Keys.
- On Mac, voice and local agents pace text entry to Windows hosts to avoid repeated characters in applications such as Notepad. MCP drags now move in stages with the button held, and a missed frame only retries the screenshot.

## [0.3.17] - 2026-12-21

### Fixed

- Opening Display from a toolbar tooltip could leave empty glass panels over the session. Control Center now keeps the main panel steady while moving between submenus and responds sooner to hovering.
- On Mac, switching a remote desktop into or out of full screen could freeze the picture and leave filter changes invisible. Filters now also redraw on a static desktop after a temporary display interruption.
- Full-screen desktop controls appear on entry, respond across the top edge and stay visible while the pointer returns. A toolbar pin keeps them in place. Mac remembers the setting.

### Added

- On Windows 11 22H2 and later, choose Acrylic or Mica in Appearance and adjust the main window and sidebar transparency separately. The session toolbar and menus use native Acrylic where supported.
- Voice control preview for iPhone, iPad and Mac. Name a visible control, specify a position or ask to open FastDesk controls. Local recognition can follow up to three named steps and ask which matching label you meant. Tap the microphone to move, click, scroll or dictate. Full Access can insert text immediately. Return is a separate command with its own confirmation setting. Optional Auto Focus on iPhone and iPad follows pointer input and typing, then zooms out after two idle seconds.

## [0.3.16] - 2026-12-21

### Changed
- **Remote toolbar**: give device names more space, align the session details on one surface and keep controls in place as latency changes. Compact secondary labels in narrow windows.
- **Connection feedback and startup latency**:
  - Show live route measurements and distinguish provisional paths from the route selected for the session. Enlarge the fullscreen route controls.
  - Start automatic streaming at a lower rate based on the pre-stream RTT, then raise it gradually when the network is clear. Skip obsolete video groups and stale audio that arrived before the decoder opened.
- **Mac appearance**: adjust the window and sidebar transparency independently. Both settings start at 42%, persist locally, and respect system accessibility preferences.
- **Device page and route picker**:
  - Keep device names on one line, add Settings at the bottom of the sidebar, and give each toolbar action a separate circular button. Show optional explanations on hover, focus or click.
  - Fill the preview without bars or stretching. Fit tools and filters below it. Show filter strength only when used.
  - Reuse measured routes when opening the menu. Changing a preference no longer waits for a full device scan. Late probes and scans respect the latest selection.
- **Desktop navigation and controls**:
  - On macOS 26+, one native glass background spans the console. Drag the title or unused toolbar space to move the window. Cards and buttons use softer fills in light and dark appearances.
  - Local macOS builds can display a Git revision in About and Software Update without changing the release version.
- **Preview connections and Mac remote controls**:
  - Click or tap a preview to connect on desktop, iPhone, iPad and Android. Hovering or pressing softly zooms and blurs the image. Refresh and offline wake remain separate.
  - macOS 26 and later use AppKit Liquid Glass on remote toolbars, floating menus, hints and performance overlays. Earlier versions retain standard materials. The console layout stays unchanged.
- **Mobile remote controls and device selection**:
  - iPhone and iPad use native Liquid Glass for controls over the remote desktop on iOS and iPadOS 26 or later. Older systems retain standard material, with solid controls for increased contrast or reduced transparency.
  - iOS and Android adapt device cards to the window, group utility actions on narrow top bars and keep advanced network settings out of the initial pairing steps.
- **Desktop settings and device page (`apps/desktop`)**:
  - Keep the v0.3.15 device page layout, including the attached sidebar, desktop preview, tool strip and Quick Settings cards. Long device names are available on hover.
  - Display presets and appearance options use grouped rows in Settings. Filters share the same choices on both pages.
- **Plain, consistent names everywhere (`apps/desktop`, `apps/mobile`, `crates/host-win`, `web`, READMEs)**:
  - Each feature has one name in the desktop app, mobile apps, website and READMEs: File Transfer, Clipboard, Port Forwarding, Terminal, Virtual Display, Privacy Screen, Auto Unlock and Connection Route, with one matching name each in Chinese. Presets, filters, accent colors, background tints and corner options use plain names, and slogans are gone. The full table is in `docs/DESIGN.md`.
  - Everyday text no longer uses engineering words such as link, node, probe, authentication or hole punching. Connection steps read as finding a route, verifying the device, setting up the picture and starting the decoder.
  - Route rows show one short line; the full reason is in the tooltip. The device address line no longer shows codec names (they are in the tooltip).
  - Windows hosts use the new name for their virtual display. Clients also show it for older hosts that still send the previous name.
- **A clearer header on narrow windows (`apps/desktop`)**:
  - The device name, status and route picker share a center line, including on Windows. Hover over the name or route for its full text.

### Fixed
- Connection step names and states were shown in Chinese in the English UI.

## [0.3.15] - 2026-12-20

### Changed
- **Live per-second latency for every route (`crates/p2p`, `apps/desktop`)**:
  - Added a background route monitor (`crates/p2p/src/path_monitor.rs`) that keeps one idle, authenticated probe connection per online peer and reads each iroh path's own RTT once per second (per-path keep-alive lowered from 4 s to 1 s). The desktop pushes LAN, P2P direct, Tailscale and relay latencies to the route list every second, including during sessions (`fastdesk-route-latency`).
  - Route names now follow one scheme: LAN direct, P2P direct (marked LAN or Tailscale when the punched path runs over those addresses), Tailscale direct, Tailscale DERP relay, and relay with the server name. Internal region tokens are no longer shown.
  - Relay routes show the end-to-end relayed RTT of the monitor's relay path instead of only the ping to the relay server.
  - Auto now compares a Tailscale DERP relay and a FastDesk relay by measured RTT in the same tier instead of always preferring DERP.
- **Quieter desktop UI with written design rules (`apps/desktop`, `docs/DESIGN.md`)**:
  - Added `docs/DESIGN.md` and `npm run audit:style`, which counts literal colors, font sizes and weights, off-scale spacing, pill radii, shadows, blur and motion so later changes can be checked against the rules.
  - Text uses five sizes and two weights, and spacing follows one even-pixel scale.
  - Console panels, popovers, dialogs, drawers and toasts are opaque; blur is kept only for the overlay drawn on top of a remote session. The light-mode route list no longer shows the preview through it.
  - Buttons, tags and segmented controls are rounded rectangles; full pills remain only for switches, sliders and progress bars. The header icons are plain buttons.
  - Color marks state only: the online label, OS tiles, "This device" tags and relay routes are neutral instead of green, blue or amber.
  - Removed hover lift, press scale, glows, inner highlights, the blueprint grid and the pulsing dots. The Connect action no longer grows or moves on hover.
  - Monospace is kept for addresses, keys, versions and codes; numbers that change in place use tabular figures instead.

### Fixed
- **Pinned P2P sessions silently ending on the relay (`apps/desktop`)**:
  - P2P direct is offered only after a direct path has carried packets; until then the row shows that hole punching is in progress or has not succeeded, with the reason, and Auto no longer picks an unmeasured P2P route over measured routes.
  - Tunnel sessions reuse the monitor's already-punched connection. A session or switch pinned to P2P direct waits up to 3 s for the direct path and otherwise reports that it was not punched instead of falling back to the relay; pinned routes are checked before Core sessions dial.
  - Probe connections that land on the relay are kept so hole punching continues, instead of being closed immediately.
  - Idle incoming probe connections no longer block a host's network rebind after a VPN or Wi-Fi change; only connections carrying traffic do.

## [0.3.14] - 2026-12-16

### Added
- **Mainland China Default Public Relay & Adaptive Multi-Path Relay Dialing (`crates/proto`, `crates/p2p`, `crates/sidecar`, `apps/desktop`, `apps/mobile`)**:
  - Switched the built-in public blind relay and rendezvous defaults from the retired Hong Kong host to the Mainland China Aliyun Shenzhen 200 Mbps server (`http://39.108.69.118:3340` / `:3341`, pure IP to avoid SNI blocking while keeping end-to-end QUIC TLS 1.3 + AEAD encryption), with automatic migration off retired HK defaults on iOS and Android (#36).
  - Added adaptive relay transport racing across the physical NIC, default route, and system HTTP `CONNECT` proxy (`crates/p2p/src/relay_proxy.rs`), preventing corporate/campus proxy or VPN TUN paths from stalling relay sessions (#34).
- **Direct-Path Weak-Network ABR, NACK Burst FEC & Reproducible Benchmark (`crates/core-proto`, `apps/desktop`)**:
  - Added deterministic, fixed-seed weak-network benchmark profiles covering clean direct, burst-loss direct, congested direct, and congested relay links (`crates/core-proto/src/wire/weak_network.rs`, `docs/WEAK_NETWORK_TESTING.md`) (#26, #31, #37).
  - Added shallow-queue direct RTT bloat backoff, bounded post-backoff recovery probes, NACK-driven temporary burst FEC (`group=3` for 8 ticks, automatically suppressed on congestion/relay), missing-RTT baseline protection, and decoupled `SetBitrate` / `SetFec` control dispatch (#31, #37).
- **Mobile Core Clipboard, Route-Change Watch, Video Stall Recovery & Telemetry (`apps/mobile`)**:
  - Added acknowledged Core text clipboard sync on mobile with ACK TTL, close wakeup, and legacy Sidecar fallback (#18).
  - Added Android `ConnectivityManager.DefaultRouteCallback` → JNI → `iroh::Endpoint::network_change()` propagation to active Core and tunnel sessions (#28), serialized Android stream lifecycle with focus-change key release (#17), and opt-in Android release signing verification with DER certificate pinning (#22).
  - Added Core quiet-video health probing (`QUIET=5s / GRACE=3s / RETRY=30s`) with in-session IDR recovery and NAL picture-unit filtering (#30), separated QUIC path RTT from monotonic Ping-Pong RTT with 6s expiry (#27), handled hostless `fastdesk://` links (#21), and hardened narrow-layout / large-text mobile controls (#29).
- **Release Verification, Loopback Repeatability & KDF Compatibility Tooling (`scripts/`, `docs/`, `crates/p2p`, `apps/mobile`)**:
  - Added offline Git binary delta reconstruction/fallback verification (`scripts/release_delta.py`) (#24), offline Ed25519 manifest signing & asset verification (`scripts/release_manifest.py`) (#25), 10-round macOS/Windows high-FPS loopback repeatability checks (`.github/workflows/core-loopback.yml`) (#32), and pinned cross-platform workspace KDF v1 vectors (`workspace_kdf_v1`) with upgrade/rollback assessment (#33).

### Fixed
- **Cross-Border Relay Bufferbloat & Latency (`crates/p2p`, `crates/core-proto`, `crates/relay-server`, `apps/desktop`)**:
  - Bounded QUIC relay receive/send windows (`1/2/1 MiB`, `512 KiB` relay-only) with `initial_rtt(60ms)`, enforced QUIC stream priority (`input 10 > ctrl 8 > video 4 > clipboard 2`), added `150ms` P-frame write timeout + stale GOP drop, drove relay ABR with real monotonic Ping-Pong RTT, overdue in-flight Ping age, `6 Mbps` conservative Auto Relay startup, `1.5 Mbps` relay floor, and `observed_rx_kbps` idle hold, and scaled relay per-client burst headroom (`max_burst_bytes`), reducing simulated relay congestion P95 from `884.9 ms` to `39.3 ms` (#35, #37).
- **Windows Intel MF D3D11 Encoding, macOS Display Probing & Desktop Capsule UX (`crates/host-win`, `crates/host-mac`, `apps/desktop`)**:
  - Enabled same-adapter D3D11 surface submission for Intel Media Foundation encoders with same-codec system-memory fallback, preserved warmup keyframes, and hardened bitrate reconfiguration (#20).
  - Decoupled macOS virtual display lifecycle probing from physical privacy and hardened teardown/capability reporting (#19).
  - Kept the fullscreen monitor picker visible, applied confirmed selections immediately, and fixed stuck fullscreen capsule hover and select focus traps (#16).

## [0.3.13] - 2026-12-14

### Added
- **Zero-Latency GPU Display Filters & Appearance Polish (`crates/render-mac`, `crates/render-win`, `apps/desktop`)**:
  - Added 5 client-side zero-latency GPU display filters (Metal + D3D11) exposed in Home, Settings, and the in-session Control Center via Apple-style `LiquidTabs`, alongside crisp `6px` default corner radius and a 3-stop discrete corner-radius selector.
- **Desktop Multi-Monitor Topbar & Native Keyboard Monitor Switching (`crates/input-map`, `crates/render-mac`, `crates/render-win`, `apps/desktop`)**:
  - Exposed all enabled monitors (including 5+ displays) with host-confirmed switches and focus-aware native Windows/macOS monitor shortcuts, hardened with read-only mode protection, clean remote modifier release, unlocked callback dispatch, topbar busy/switching state sync, and numpad exclusion.
- **Mobile Core Opus Audio, Auto-Reconnect, Pairing & Input Polish (`apps/mobile`)**:
  - Added mobile Core Opus audio playback on iOS and Android (dynamic RFC 6716 TOC frame sizing up to 5760 samples / 1400 B, mono-coded TOC support in stereo streams, `.playback` iOS audio session, and Android mute/background pause), automatic reconnect with `session_gen` frame-polling isolation, quick-bar dismiss gesture isolation, Compose-synced Android QR scanner pause state, case-insensitive `fastdesk://` URI parsing, workspace-scoped WOL status timers, and dedicated serial Unicode text queues.
- **Self-Hosted Relay Diagnostics & Opt-In Monthly Quota Metering (`crates/relay-server`, `skills/fastdesk-relay-setup`)**:
  - Fixed default `fastdesk-server` startup logs (`fastdesk_server=info`), added `--print-example-config`, `--print-uri` (`--token`), and automatic startup `fastdesk://relay?data=...` URI printing (Fixes #2), and clarified low-RAM (~15–30 MB runtime) deployment in `setup-relay.sh`.
  - Added opt-in per-invite authenticated relay ingress metering with atomic UTC monthly ledger persistence, `O(1)` per-frame admission, configurable `max_conns_per_invite` limits, `/{prefix}/generate_204` support, and bounded graceful HTTP shutdown.

### Fixed
- **Core QUIC Transport, Decoder Queue Telemetry & ABR (`crates/core-proto`, `crates/render-mac`, `crates/render-win`, `apps/desktop`)**:
  - Prevented premature NACK storms and stalled shard bursts, exposed Core video decoder queue depth in desktop telemetry, and backed off ABR smoothly on sustained decoder backlog without inflating FEC.
- **Windows 11 Passwordless Unlock & Low-Latency Pipeline (`crates/sidecar`, `crates/host-win`, `crates/render-mac`)**:
  - Added self-healing Win11 LogonUI PIN/OK prompt handling, extended cold-wake XAML focus settle, and zero-queue NVENC/Metal latency cuts.
- **Build, CI & Docs Hygiene**:
  - Aligned Moonlight Release CRT linkage on MSVC, isolated build outputs across git worktrees, added PR CI checks for `web/site` and `apps/mobile/companion-web`, and refreshed bilingual build and self-hosted relay documentation.

## [0.3.12] - 2026-12-10

### Fixed
- **Direct P2P 60 FPS Drop & macOS Dual-Display VSync (`crates/core-proto`, `crates/sidecar`, `crates/host-win`, `crates/render-mac`)**:
  - Replaced per-frame `tokio::time::sleep` datagram micro-pacing in `CoreFrameSink` with cooperative non-blocking yields, eliminating 15.6ms Windows Session 0 timer-wheel quantization that throttled Direct QUIC P2P down to ~60–64 FPS.
  - Enabled `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION` in `fastdesk-sidecar` and `win_capture_encode.cpp` so Windows Session 0 processes honor 1ms timer resolution.
  - Upgraded `crates/render-mac` (`metal_window.m`) from global `CVDisplayLinkCreateWithActiveCGDisplays` to per-screen `CADisplayLink` (`CAFrameRateRange` up to 120Hz+ with `windowDidChangeScreen:` re-sync and geometry caching), preventing multi-monitor / ProMotion 60Hz throttling.
- **Stream Freeze After Remote Client Self-Update (`crates/core-proto`, `crates/render-mac`, `crates/render-win`, `apps/desktop`)**:
  - Added `VideoReassembler::reset_for_new_stream`, reader-exit connection health tracking (`conn_broken`, `ms_since_last_control`, `ms_since_last_video`), and `CoreClientSession::reconnect_connection`.
  - Added automatic Core session recovery (`reconnect_active_core_session`) on dropped or stalled QUIC sessions (re-discovering peer endpoints after remote restart and resetting sequence watermarks so frames starting at `1` decode immediately), stale FPS decay to `0` after `1.2s` of silence, and topbar `Reconnecting` / `Disconnected · Reconnect` controls (`OrbView.tsx`, `reconnect_active_stream`).

## [0.3.11] - 2026-12-10

### Added
- **Transparent Multi-Relay Support (`auto` Lowest-Latency & `manual` Pinning + Host Standby)**:
  - Extended `crates/proto`, `crates/transport`, `crates/p2p`, `crates/sidecar`, and `apps/desktop` with multi-relay configuration (`relay_servers`, `disabled_builtin_relays`, `relay_selection_mode`, `selected_relay_url`, per-peer `preferred_relay_url`), keeping the built-in Hong Kong relay (`https://relay.alex-liang.com`) enabled by default while migrating legacy `relay_url` cleanly.
  - Updated `P2pNode::bind_multi` and `fastdesk-sidecar` to spawn standby QUIC relay endpoints on up to 4 additional enabled relays sharing the same `EndpointId` and advertise `DeviceAnnouncement.relay_urls` so controllers can select or hot-switch between relays without restarting the host.
  - Added **Settings → Network → Multi-Relay Servers**, non-destructive `import_relay_uri` / per-relay `export_relay_uri`, per-relay rows in the Console route dropdown, and live Core Relay A <-> Relay B hot-switching in the Stream Control Center **Network Route** submenu.

### Fixed
- **Keep `FastDesk P2P` Available While on Relay**:
  - Prevented active relay sessions from marking `FastDesk P2P` (`p2p_direct`) unavailable; instead runs a non-disruptive `DirectPreferred` punch probe and preserves clickable `available: true` retry status with transparent NAT detail and without polluting `FastDesk P2P` with relay RTT.
- **Show Live Relay Latency Even During Direct P2P Sessions**:
  - Added concurrent HTTP RTT probing (`probe_relay_http_rtt`, `probe_enabled_relays_cached`) across all enabled relay servers so both the Console route dropdown, Settings multi-relay manager, and Stream Control Center **Network Route** display real-time `rtt_ms` while connected via Direct P2P or Relay.

## [0.3.10] - 2026-12-10

### Fixed
- **Windows `FastDeskService` HK Defaults & Live Config Hot-Reload (`crates/sidecar`)**:
  - Updated `crates/sidecar/src/main.rs` with `direct_only` support and `SidecarP2pConfig` so blank `relay_url`/`rendezvous_url` default to `https://relay.alex-liang.com` and `https://rv.alex-liang.com`.
  - Unconditionally synced `workspace.json` P2P fields into `sidecar.json` on Windows service startup and added loopback-only authenticated `POST /v1/p2p-config` live rebinding so `save_workspace_config` updates `FastDeskService` immediately without UAC or restart.
- **Stale `known_peers` Relay Hint Isolation & Fallback Retry (`crates/p2p`)**:
  - Added `effective_known_peer_relay_url` to ignore stale custom `known_peers[].relay_url` entries in default-HK workspaces, updated live mDNS merge to refresh `relay_url`, restricted `cached_peers` caching to live discoveries only, and added automatic fallback dial retry onto the workspace's default relay in `prewarm_tunnel_for_peer` and `connect_core_for_peer`.
- **Desktop Sync, 30s Rendezvous Heartbeat & Unified HK Route Labels (`apps/desktop`)**:
  - Synced Windows `FastDeskService` on launch and settings save (`sync_local_p2p_config`), cleared stale `known_peers[].relay_url` on relay change, added a 30s background `announce_controller_presence` heartbeat loop, and updated `probe_peer_routes_inner` & `i18n.ts` (`Default Relay (HK)` / `hk-aliyun`).

## [0.3.9] - 2026-12-10

### Added
- **Built-in Hong Kong Default Relay & Blinded Rendezvous (`https://relay.alex-liang.com`, `https://rv.alex-liang.com`)**:
  - Added `DEFAULT_PUBLIC_RELAY_URL` (`https://relay.alex-liang.com`) and `DEFAULT_PUBLIC_RENDEZVOUS_URL` (`https://rv.alex-liang.com`) in `crates/proto`, `crates/p2p`, `apps/desktop/src-tauri`, and `apps/mobile/rust-core` (`lib.rs`, `ffi.rs`, `jni_bridge.rs`, `core_client.rs`).
  - Both Desktop and Mobile (iOS Swift & Android Kotlin) automatically use the built-in HK node when `relay_url`/`rendezvous_url` are blank—requiring zero manual URL setup—while preserving `direct_only`, self-hosted overrides (`fastdesk://relay?...`), and offline loopback test isolation.

### Improved
- **Desktop Network Settings Indicator**:
  - Updated **Settings → Network** (`ConsoleView.tsx`, `i18n.ts`) to surface the `Default · HK` chip and default HK relay/rendezvous URLs cleanly in both Chinese and English.

## [0.3.8] - 2026-12-10

### Added
- **Overall Desktop Console Zoom (`ui_zoom` + `set_app_zoom`)**:
  - Added persisted `WorkspaceConfig.ui_zoom` (`0.8..=1.5`, rounded to `0.05`, default `1.0`), `set_app_zoom` command using `WebviewWindow::set_zoom` strictly on `"main"`, startup application in `setup()`, `Ctrl/Cmd + +/-/0` and throttled `Ctrl/Cmd + Wheel` shortcuts in `ConsoleView.tsx`, and **Interface Scale** stepper under **Settings → Appearance**.

### Improved
- **Widescreen Responsive Console Layout**:
  - Expanded `.fd-stage` max-width to `1440px`, matched `.fd-content` padding to `.fd-header` left/right insets, increased `.fd-hero-banner` max-height on tall windows, and added `1280px` and `1680px` breakpoints (`styles.css`) to eliminate large blank side margins on maximized Windows/Mac screens.

## [0.3.7] - 2026-12-10

### Added
- **Default Remote Host Speaker Mute (`mute_host_on_connect`) & Instant Topbar Tooltips**:
  - Added `mute_host_on_connect` (`WorkspaceConfig`, default `true`) with Settings → Input toggle (**Mute remote speakers on connect**), lazy sidecar resolution for FastDesk Core & Moonlight sessions, non-blocking speaker mute on connect, and automatic speaker restore on disconnect.
  - Added dedicated Stream Topbar remote physical speaker mute button (`MonitorSpeaker`), instant non-focus-stealing custom hover tooltips across topbar controls, clearer Audio Control Center distinction between local playback mute and remote speaker mute, and live smoothness diagnostics (`1% Low`, `P99 Frame`, `NACK Fixed`, `IDR`) in Network Route.
- **End-to-End Smoothness & Frame-Pacing Overhaul**:
  - **Transport (`core-proto`)**: Per-shard UDP NACK fast retransmission (`DGRAM_KIND_VIDEO_NACK = 0x04`) with 24-frame retransmit ring, uniform sub-ms UDP pacing, and smoothed ABR hysteresis (`6` ticks / `15%`).
  - **macOS (`render-mac` / `host-mac`)**: Hardware `VTDecompressionSession` zero-copy `CVMetalTextureCache` -> `CAMetalLayer` pipeline driven by `CVDisplayLink` with adaptive 1-frame jitter pacer and `1.35x / 0.25s` `DataRateLimits`.
  - **Windows (`host-win` / `render-win`)**: NVENC CBR with tight single-frame VBV, phase-locked capture cadence, and waitable `DXGI_SWAP_EFFECT_FLIP_DISCARD` (`SetMaximumFrameLatency(1)`) D3D11 presentation with 120-sample `1% Low` / `P99` telemetry.

## [0.3.6] - 2026-12-10

### Added
- **Customizable Window Background Colors (`surface_color` + `set_app_surface`)**:
  - Extended Appearance settings with **Window Background**, providing 7 Light/Dark surface presets (`Default`, `Warm Paper`, `Glacier Mist`, `Sage Leaf`, `Soft Lavender`, `Rose Quartz`, `Deep Slate`) plus a custom `#RRGGBB` color picker (`applySurfaceTokens`).
  - Derived harmonious sidebar, main canvas, card surface, glass pill, drawer, and border tokens with automatic luminance-based text contrast (`relativeLuminance < 0.34`), persisted in `workspace.json` (`surface_color`) and synced across Console & Stream Control Center windows via `fastdesk-surface-changed`.
- **Live Bilingual Chinese / English Switching (`language` + `set_app_language` + `i18n.ts`)**:
  - Added instant Chinese and English language toggle in **Settings → Appearance**, persisted in `workspace.json` (`language`) and synchronized across all open windows (`fastdesk-language-changed`).
  - Localized the entire desktop Console (`ConsoleView.tsx`), Stream Control Center (`OrbView.tsx`), theme swatches (`theme.ts`), and backend diagnostic/route/display strings (`localizeBackendText`).

## [0.3.5] - 2026-12-10

### Added
- **Personalized Accent Colors (`set_app_accent` + `theme.ts`)**:
  - Added dedicated **Appearance** Settings tab with theme selector, 7 curated accent swatches, custom `#RRGGBB` picker, live contrast-aware `--accent` / `--accent-soft` / `--accent-border` / `--accent-fg` token computation, and real-time preview synced across Console & Stream Control Center windows.
- **Decoupled Frame Rate, Chroma, Bit-Depth & Scenario Presets**:
  - Separated FPS (`30 / 60 / 90 / 120 / 144 Hz`), chroma subsampling (`4:4:4 / 4:2:0`), bit depth (`Auto / 10-bit / 8-bit`), and bitrate caps (`15–200 Mbps`) across both Console Settings and the in-session Control Center **Quality** submenu, alongside 4 quick scenario presets (`Office True Color`, `Low Bandwidth`, `Esports High-Hz`, `Cinema 10-bit`).
- **Redesigned Clipboard Sync Drawer**:
  - Extended `ClipHistoryEntry` with `size_bytes`, `char_count`, `thumbnail_data_url` (up to 24 entries), added `copy_clipboard_history_item`, `clear_clipboard_history`, and `sync_local_clipboard_now` commands, and rebuilt the UI drawer with filter tabs, inline screenshot thumbnails, direction/size badges, labeled Copy/Send actions, and fixed tooltip overlap over the header.

### Fixed
- **macOS Stream Orb HTML Root Transparency**:
  - Added `html:has(body.orb-mode)` transparency rule in `styles.css` reinforcing the native `FastDeskTopBarBgView` rounded topbar corners.

## [0.3.4] - 2026-12-10

### Fixed
- **macOS Stream Window Top-Right Rounded Corner**:
  - Added a full-width native `NSVisualEffectView` header backdrop (`FastDeskTopBarBgView`) inside `FastDeskStreamWindow` (`crates/render-mac/objc/metal_window.m`) and made the child macOS windowed `.stream-topbar.mac-windowed` transparent so AppKit / WindowServer natively clips both top corners with the exact OS squircle curve.
- **Accurate Offline Status & Responsive Auto-Refresh**:
  - Added `PrewarmedTunnel::probe_sidecar_health` and `P2pRuntime::probe_peer_liveness` so peer discovery actively probes cached QUIC tunnels with a 1-RTT `/v1/health` check instead of returning zombie cached connections, and ensured `drop_tunnel_for_peer` evicts `prewarm_cache` entries as well.
  - Cleared peer tunnel/probe caches and emitted `fastdesk-session-ended` on session teardown (`teardown_active_session_locked`), triggering an immediate forced device refresh in `ConsoleView` upon exiting remote control, alongside tighter idle (8s), focus/visibility (3s), and network-online auto-refreshes with single-flight coalescing.

## [0.3.3] - 2026-12-10

### Added
- **Zero-UAC Windows Background Service Self-Updater**:
  - `FastDeskService` (`fastdesk-sidecar.exe --session-host`) now handles in-app Windows updates directly under `LocalSystem` without UAC prompts: resolves only pinned official `PineappleEater/FastDesk` GitHub Release URLs, validates `SHA256SUMS.txt` + `latest.json` digests, extracts `FastDesk-Windows-x64.zip` in pure Rust inside a `SYSTEM`-and-`Administrators`-only ACL staging folder, spawns an isolated detached helper (`CREATE_BREAKAWAY_FROM_JOB` with `schtasks` fallback), stops & replaces `fastdesk-sidecar.exe` / `fastdesk-desktop.exe` / `engine/`, restarts `FastDeskService`, and relaunches `fastdesk-desktop.exe` under the active console user's session token.
  - Hardened `/v1/system/self-update` and `/v1/system/self-update/status` strictly to authenticated loopback direct callers (`ConnectInfo` loopback check + `X-FastDesk-Tunneled: 1` rejection in both P2P tunnel forwarding and Sidecar).

## [0.3.2] - 2026-12-09

### Fixed
- **Clipboard Sync Stale-Content & Echo Loop Fixes**:
  - Push pre-connect initial clipboard immediately on connect and on the first `Cmd/Ctrl+V` instead of short-circuiting when `last_synced_sha` is `None`.
  - Clear `last_written_sha` / `last_written_os_seq` across both client (`CoreClipboardSync` + legacy fallback) and host (`CoreHostServer::spawn_clipboard_watcher`) whenever the clipboard diverges, preventing permanent `flush_before_paste` poisoning and re-copy (`A -> B -> A`) suppression.
  - Return real `ClipboardAck` confirmation from `CoreClientSession::send_clipboard_raw`, log host `write_host_clipboard` failures, and emit live clipboard drawer updates via `fastdesk-clipboard-updated`.
  - Route Windows `clipboard_change_seq()` through the `WinSta0\Default`-synced `fastdesk-win-clip` worker thread (`0 -> None`), add `ClipboardOccupied` operation retry backoff + canonical PNG digest receipts, never cache `None` in Sidecar `GET /v1/clipboard`, and write macOS text/PNG atomically via native `NSPasteboard` `clearContents`.
- **Windows & macOS UI Chrome Consistency**:
  - Remove the native white Windows titlebar (`set_decorations(false)`), hide the macOS traffic-light spacer on Windows, align the sidebar brand bar with the 56px header, add native-feel minimize / maximize-restore / close controls + header double-click toggle, unify cross-platform UI font stacks & overlay scrollbars, and remove stale `FastDesk.exe` during Windows installer upgrades.

## [0.3.1] - 2026-12-09

### Added
- **Top-Tier P2P Route Discovery & NAT Traversal**: Automated UPnP IGD / NAT-PMP / PCP port mapping, RFC 5780 STUN cone-vs-symmetric NAT classification and Birthday-Paradox hole punching, physical-NIC custom QUIC UDP transport (`FastDeskPhysTransport`) bypassing Clash/VPN TUN interfaces, and QUIC+TLS relay fallback (`quic_port`).
- **Native Bidirectional QUIC Clipboard Sync & Pre-Paste Flush**: Dedicated QUIC stream (`MAGIC_CLIPBOARD_STREAM`) supporting 8 MiB UTF-8 text and 24 MiB lossless PNG, macOS `NSPasteboard` image-first fast-path and Windows `fastdesk-win-clip` desktop-synced worker thread with retry backoff, OS sequence-number zero-copy change detection (`clipboard_change_seq`), and `Cmd/Ctrl+V` pre-paste flush with remote ACK before injecting the paste keystroke.
- **Stutter-Proof Input Journal & Adaptive Host Pacing**: Client 512-event discrete input replay journal (`ClientInputJournal`) with sequence envelopes and host deduplication (`HostInputDeduper`), lock-free macOS plain-key forwarding (`AtomicU8` + `_Atomic` callback pointer), dedicated host input threads (`fastdesk-win-input` / `fastdesk-mac-input`) with burst pacing (`HostInputPacer`), and 40 ms cached desktop re-sync on Windows.
- **Mobile Native Keyboard, Peripherals & Website Showcase Updates** (integrated from `main` commits `829d07f`, `8dd3dd5`, `79d1a50`): iOS/iPadOS & Android native system keyboard IME + hardware keyboard/mouse passthrough, edge-snapping floating orb, refreshed website mobile showcase, borderless enter-desktop button, and mobile stream frame-stat race fix.

### Fixed
- **Windows 120Hz Super Screen Conflict & 4K Fallback Frame Rate**: Automatically detects and evicts orphaned third-party root virtual displays (such as GameViewer `ROOT#DISPLAY#`), prevents SudoVDA `TargetId` collision during enumeration, wakes discrete NVIDIA GPUs before virtual display attachment, proportionally downscales 4K fallback captures to client bounds via hardware GPU scaler (`fit_aspect_even`) to hold 120 FPS, and prioritizes QUIC video streams (`6`) and control (`8`) above clipboard (`2`).

## [0.3.0] - 2026-12-09

### Added
- **Mobile Native `FastDesk Core` (`fastdesk-core/1`) Support**: iOS and Android Rust core now connects natively over single-QUIC `FastDesk Core` (with interleaved XOR-FEC, binary input, live display mode switching, multi-monitor + per-display toggles, privacy shield, and Win11 unlock), transparently falling back to Apollo/Moonlight on legacy hosts.
- **Zero-SSH Persistent PTY Terminal for Mobile (`WebSocket` Real-Time Streaming)**: Added `portable-pty` + Windows active-user ConPTY (`WTSQueryUserToken` + `CreateProcessAsUserW` + automatic `\x1b[6n` DSR response) session pool on Sidecar (`256 KiB` ring buffer, multi-session detach/reattach, native WebSocket upgrade passthrough over `iroh` P2P tunnels) and minimal native WebSocket terminal views on iOS (`URLSessionWebSocketTask`) and Android (RFC 6455 binary WebSocket).
- **Native Unicode / Chinese IME Input for Mobile**: Added Sidecar `/v1/input/text` (`CGEventKeyboardSetUnicodeString` on macOS, `SendInput KEYEVENTF_UNICODE` on Windows) and wired iOS/Android soft keyboards so CJK/Unicode text types directly into remote windows.
- **Mobile Encrypted LAN mDNS Discovery & Media Upload**: Added `_fastdesk._udp.local.` LAN peer discovery to mobile Rust core plus iOS `PhotosPicker` / Android `PickVisualMedia` + file upload progress.
- **Wake-on-LAN (WOL) & Host Power Controls**: Automatic physical NIC MAC collection/caching, local + peer-relayed (`/v1/wol`) Magic Packet wake from desktop and mobile offline cards, and `"sleep"` / `"reboot"` Sidecar system actions.
- **STUN NAT Classification & App Store / TestFlight Readiness**: Added physical-NIC UDP STUN probing, iOS opaque 1024×1024 `AppIcon`, `PrivacyInfo.xcprivacy`, `ITSAppUsesNonExemptEncryption = false`, bilingual `/privacy` website page, and optional secrets-guarded TestFlight + macOS notarization steps in `release.yml`.

## [0.2.10] - 2026-12-08

### Added
- **Per-Display On/Off Toggle in Control Center**: Added full-stack `SetDisplayEnabled` protocol, Windows `QueryDisplayConfig` enable/disable (including safe last-display guard and inactive monitor enumeration), and Control Center per-monitor switches.
- **Single-Pass Packed 24-bit RGB Cross-GPU Pipeline**: Added `GpuRgb24Packer` (capture GPU HDR/SDR + scaling + 24-bit RGB packing) and `GpuRgb24Unpacker` (3-slot `D3D11_USAGE_STAGING` DMA + GPU unpack), reducing cross-adapter RAM & PCIe transfer by 25% with zero color loss.

### Changed
- **5× Faster Windows 11 Passwordless Unlock (`~0.7s`)**: Tuned lock-screen wake/credential injection pacing and shielded remote user input during automatic unlock.
- **Zero-Waste Paced Uploads on Hybrid Laptops**: `async_nvenc` now claims and uploads only the freshest mailbox frame right at the encode pacing deadline, lifting 2560×1600 10-bit 4:4:4 Physical-screen throughput from ~39 FPS to 111+ FPS even on PCIe Gen1 x8 links.

### Fixed
- **Privacy Curtain Deadlock on `SuperScreen ↔ PhysicalPrivacy` Switching**: Serialized `fd_host_win_set_privacy_curtain` and removed redundant re-entrant calls that could deadlock the QUIC control loop and orphan capture sessions.
- **Single 120Hz Super Screen Invariant & `same_gpu` Busy-Spin**: Added `rc=1610` settle/retry + `active_paths=1` verification, filtered third-party virtual displays from topology backups, fixed `Winlogon → Default` capture freezes, and eliminated `AcquireNextFrame(0)` busy-spinning in `same_gpu` mode.

## [0.2.9] - 2026-12-08

### Added
- **FastDesk Core as Default Single-QUIC 120Hz Engine**: Native Windows (`DXGI → NVENC / MediaFoundation`, including NVIDIA & Intel Core Ultra iGPU hardware encoders) and macOS (`ScreenCaptureKit → VideoToolbox`) host capture & encoding over a single authenticated `iroh` QUIC connection (`fastdesk/core/1`), with Apollo/Moonlight retained as an optional one-click fallback.
- **Cross-Platform True 10-bit 4:4:4 Full-Range (`Y410` & Metal)**: Added zero-copy `DXGI_FORMAT_Y410` (`D3D11` HEVC 10-bit 4:4:4) hardware decode & HLSL BT.709 full-range presentation on Windows (verified on both NVIDIA RTX and Intel iGPU) alongside macOS `VideoToolbox` + Metal 10-bit 4:4:4, with automatic `LocalDecoderCaps` capability probing and graceful fallback.
- **Super Screen + Physical Mode & Topbar Privacy Shield**: Simplified primary display modes to **Super Screen** (auto-matches client resolution/120Hz + blanks physical monitors) and **Physical** (with `<5 ms` toggleable `WDA_EXCLUDEFROMCAPTURE` blackout curtain via the topbar shield button), plus collapsible **Virtual Extended** and **Mixed** modes.
- **Multi-Monitor Topbar Tabs & Simultaneous Dual-Window Viewing**: Active display enumeration on Windows (`QueryDisplayConfig`) and macOS (`CGGetActiveDisplayList`), `<10 ms` zero-disconnect topbar `LiquidTabs` switching (`⌃⌘1..9` / `Ctrl+Alt+1..9`), and independent native auxiliary stream windows (`MacAuxStreamHandle` / `WinAuxStreamHandle`) with per-monitor mixed-DPI cursor alignment and zero audio duplication.
- **Pro Encoding Rules**: Added collapsible optional encoding overrides (`HEVC / H.264 / AV1`, `10-bit / 8-bit 4:4:4 / 4:2:0`, `Full / Limited` color range, `FEC` protection levels, and `VFR` static frame-rate throttling) with live zero-restart reconfiguration in both Settings and Control Center.
- **Apple Liquid Glass Redesign & Zero-Flicker Fullscreen Capsule**: Branded sidebar, natural-aspect hero preview with hover optical blur, native `NSVisualEffectView` Liquid Glass HUD, animated `LiquidTabs`, zero-flicker full-width fullscreen overlay, smart right-first Control Center submenus with hover-intent delay, hidden local cursor inside active video canvas, and first-click topbar activation.
- **Interleaved XOR-FEC, Jitter-Aware ABR & Encrypted Lock-Screen Unlock**: Recovers consecutive Wi-Fi burst packet drops without IDR stalls, adapts bitrate smoothly across direct/relay jitter, and supports locally encrypted Windows lock-screen unlock over Session 0 service.
- **Windows CI Matrix**: Added `rust-windows` workspace build & test job to `.github/workflows/ci.yml`.

## [0.2.6] - 2026-12-07

### Added
- Native mobile live video streaming & real-time ENet input pipeline in `apps/mobile/rust-core` (zero-OpenSSL `moonlight-common-c` C bridge + pure-Rust `PlatformCrypto` shim + pure-Rust `rustls` mTLS Apollo/Sunshine pairing & launcher), wired end-to-end into iOS (`AVSampleBufferDisplayLayer`) and Android (`MediaCodec`) with live HUD telemetry and automated iOS/Android CI compilation checks.
- Physical NIC VPN bypass (`crates/transport/src/net_bypass.rs`), 4 MiB QUIC datagram buffers & non-blocking P2P datagram path, 160/200 Mbps direct presets, and compact monospace telemetry HUD with adjustable opacity.
- Redesigned studio workstation desktop demo on `fastdesk.pages.dev`, refreshed light/dark GitHub visual assets, and full open-source privacy hardening across docs, benchmarks, and UI.

### Fixed
- Eliminated WKWebView `backdrop-filter`/scale button stutter, stuck focus states, and clipped quick cards in desktop UI.

## [0.2.5] - 2026-12-07

### Added
- Multi-route discovery per device (`LAN`, `FastDesk P2P`, `Tailscale`, `Encrypted Relay`) with pre-connect route selection, live in-session hot-switching, and automatic better-route upgrade prompts.
- TOFU TLS certificate pinning (`moonlight_pinned_certs.json`) for direct LAN/Tailscale hosts, exclusive loopback stream-bridge locking, and serverless QR peer pairing on iOS & Android.
- Architecture decision record & upgrade roadmap ([docs/ARCHITECTURE_ROADMAP.md](docs/ARCHITECTURE_ROADMAP.md)).

### Fixed
- Prevented client `TunnelBridge` from shadowing local `127.0.0.1` sidecar/media ports during bidirectional sessions.
- Resolved Windows→macOS white screen (`media_ready` pre-flight check), native window close residue, accurate relay/idle Tailscale link classification, and deterministic Windows synchronous MFT + staging-texture fallback decoding.

## [0.2.4] - 2026-12-07

### Changed
- Replaced the header-level device scan strip with zero-shift in-card latency probing (`probe_device_rtt`), eliminating layout movement when refreshing link metrics.
- Refined desktop, Control Center, and mobile UI copy to concise, platform-native wording.
- Hardened mobile workspace key generation to match desktop's 125-bit Base32 format (`XXXXX-XXXXX-XXXXX-XXXXX-XXXXX`).
- Scrubbed personal fixtures, standardized GPL-3.0 metadata across all Cargo workspace crates, and updated architecture and benchmark documentation.

## [0.2.3] - 2026-12-06

### Added
- Apple-styled full-canvas frosted topology overlay and morphing bottom progress dock during session connection.
- Native 120–160 ms window open, close, borderless fullscreen, and Mini Mode (`520×340`) transitions on macOS and Windows.

## [0.2.2] - 2026-12-06

### Added
- Multi-stage connection telemetry events (`fastdesk-connect-stage`) with real per-step millisecond timings.

## [0.2.1] - 2026-12-06

### Added
- In-app self-updater (`SHA-256` verification, CDN manifest + GitHub Releases fallback, atomic in-place replace and relaunch).
- Windowless Windows `Sidecar` background service (`windows_subsystem = "windows"` + `CREATE_NO_WINDOW`) eliminating console popups.
- Responsive Mini Mode (`520×340`) topbar layout with automatic HUD hide and one-click restore.
- Optimized incremental desktop release build pipeline (`scripts/fast-release.sh`, parallel codegen units, `rust-lld`).

## [0.2.0] - 2026-12-05

### Added
- Cross-platform `iroh` QUIC direct-first P2P transport, encrypted LAN `mDNS` discovery, and optional self-hosted blind relay (`fastdesk-server`).
- Native iOS / iPadOS (SwiftUI + `AVSampleBufferDisplayLayer`) and Android (Jetpack Compose + `MediaCodec`) clients backed by a shared Rust FFI core.
- Windows `Win32` + Media Foundation `D3D11VA` + WASAPI desktop client and Inno Setup installer (`FastDesk-Setup-x64.exe`).
- Bidirectional text/image clipboard sync, file browser transfer, remote Windows DPI control, and SSH port forwarding.
