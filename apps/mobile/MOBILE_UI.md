# Native mobile UI guidelines

## Device selection

Use the available content size, including iPad split windows. The multi-device grid
uses 16 pt/dp side margins, a 12 pt/dp column gap and a minimum column width
of 332 pt/dp. Below that width one card takes the available space. The minimum
rises to 480 at accessibility text sizes (1.5× font scale on Android). A 390
point phone shows one column, an 834 point window shows two and a 1194 point
window shows three at the default size.

The home screen has one floating bar. On iOS its pages are Devices, Files, Tools
and Settings. On Android they are Devices and Settings. On iOS the system draws
the bar, as Liquid Glass from iOS 26, and may move it to the top on iPad. Files
and Tools share one choice of computer at the top of the page. Put connection
defaults first in Settings, never below the device list. Defaults apply to every device. Show the bare mark beside the page name.

Limit a single online device to a 720 pt/dp column. Group the hostname, OS, presence and route above the screenshot. Presence is a green dot
before the name, with a spoken label. The ⋯ button above the route opens the tools of that computer: the Tools page on iOS,
a panel with the same parts on Android. Offline devices have it too. A preview fades in, and its card keeps the last shape meanwhile.
Keep these labels and settings on the page background. Reserve glass for
navigation and controls over images or video.

Fetch online previews through the paired host's authenticated sidecar at
960 pixels wide. The device screen keeps images in memory while active.
A manual refresh bypasses the host cache. The expand control shows the
complete screenshot. Pinch, pan or double-tap in this viewer without sending
input to the desktop. Tap the preview or its placeholder in the device list to
connect. Place Files, Terminal, Clipboard and Windows Unlock below the preview
or next to it in a wide window. Large text wraps the actions into two columns
where space permits. Offline devices omit the preview and keep
Wake when available. A preview failure must leave the connection available.

Choose the input mode and scroll speed in Settings or while connected. The quality menu shows
the requested resolution and refresh rate for the selected preset. Settings also holds what
nobody changes in the middle of a session: the mapping of hardware keys and the steps of the
last connection.
Check for updates from either the pairing screen or the device list.
See [Android upgrades](ANDROID_RELEASE.md) for the installer flow.
The unsigned iOS archive needs signing before installation.

Use one key term for the workspace key. Pairing starts with scanning or
pasting a connection code. Pasting must never request camera access. Keep
custom network fields in Advanced Network Settings. Keep workspace edits and
imported devices pending until the user joins, and support cancelling edits.
Do not display the raw pairing link alongside its QR code.

Check the layout breakpoints and host-specific actions with the Android unit
tests. From the iOS directory, run the equivalent Swift checks on macOS.

```sh
swiftc -parse-as-library FastDeskMobile/Sources/{MobileLayout,DockLayout,PictureGlide}.swift Tests/LayoutTests.swift -o "$TMPDIR/fastdesk-layout-tests"
"$TMPDIR/fastdesk-layout-tests"
```

## Display size and typing

**Fit phone** is on by default, in Settings
and in the display panel. It always means one virtual display: choosing it leaves any other display mode,
and choosing one of the computer's own displays switches to that one instead of adding it. Both together
stay a deliberate choice under Display to use. The size follows the usable window and reserves space for the bar and a separate
pad. Folding the bar away does not change the resolution. The preset supplies a long-edge limit. Dimensions are aligned to eight
pixels, subject to host minimums. Portrait and landscape can use different
resolutions. The host can reject a size or choose the nearest supported mode.
A physical display, an active physical monitor in an extended desktop, and a
compatibility stream do not get live resize commands.

Opening the keyboard changes only the local crop. Keep the previous reading
size or enlarge it to 1.5×, subject to the 5× zoom limit. Restore zoom and
pan on dismissal. While the keyboard is open, the host reports its pointer and, where
the focused app tells, the text caret (`WatchPointer`, `PointerAt`, only for hosts with
`supports_pointer`). The picture follows the caret or the mouse, whichever moved last, only as far as needed to keep that point in the
middle 60%. People can turn this off. On a pad it also follows the mouse whenever the picture is enlarged.
Hold the tile to choose when the picture moves: always, or only when
the mouse gets close to the edge. Always means that the mouse is as far across the view as it is across the desktop.
At the edge of the desktop the picture goes past its border and leaves an empty strip, so that the mouse stays 72 points
away from the edge of the screen (`TypingViewport.margin`, `follow` in the phone core). Fingers only take that back: with the
full-screen trackpad they stop at the border. The mouse itself is part of the video. Its position comes from the same reports, or from
the motion sent when an older host has none. The caret and taps keep the wider room, so a line of text does not slide with
every letter. It never moves under a finger that touches it. Every move that no
finger makes glides there (`PictureGlide`): the keyboard, a zoom, following. A new resolution or a turned screen is placed at once.

## Unlocking

A saved Windows password goes out with the first connection. An automatic one repeats it only if the
desktop was open before and nobody locked it since, so that a wrong password cannot lock the account. Without a saved password, or when the computer is still locked
10 seconds later, ask once per visit with saving switched on. Never send the same password twice.

## Touch layouts

Choose a layout under Input in the bar. The choice persists on this controller. The pressed button never persists.

The picture answers like a tablet and a pad like a laptop's. Direct touch is all
picture, the full-screen trackpad all pad, and the separate trackpad has both.

| Gesture | On the picture | On a pad |
| --- | --- | --- |
| Tap | Click there | Click at the pointer |
| Tap twice | Double-click | Double-click |
| Slide one finger | Scroll, or first move an enlarged picture to its edge | Move the pointer |
| Tap, then touch and hold | Hold the left button, drag from the tap | Hold the left button and drag |
| Hold, then slide or lift | Drag, or right-click | Nothing |
| Tap with two fingers | Right-click there | Right-click at the pointer |
| Slide two fingers | Move an enlarged picture, or scroll | Scroll. On the full-screen trackpad, move an enlarged picture |
| Let go while sliding | Coasts to a stop | Coasts to a stop |

The full-screen trackpad covers the picture, so there two fingers belong to zooming and moving it and
never scroll. One finger scrolls instead along the right side, in a strip of 48 points that
lights up with a finger-following glow while scrolling. Only a stroke that starts there scrolls, wherever it goes. A tap there still clicks. The strip is
on the right like the scroll strip of the separate trackpad and the scroll bars of the desktop.

A tap presses the button at once and lets go 180 ms later. A finger that lands in
between keeps it down, so a drag sends one press and a title bar is not
double-clicked by accident. Empty space around the picture never clicks, but
pinches count there.

Every press of the left or right button by a finger is answered by one light vibration, also
when a drag begins and on the mouse keys. Releases, scrolling and a connected mouse are silent.

During a drag on an enlarged picture, a finger within 44 points of the edge moves
the picture, faster towards the edge, until the desktop ends there.

On iOS a tap on an empty spot goes to a small shape within 8 points of it. Lines,
panels and photos do not attract taps. Double taps, drags and the pads are never
corrected. The rules are in `rust-core/src/touch/magnet.rs`.

Both trackpads share Apple's macOS trackpad `IOHIDParametricAcceleration` velocity curve
(`touch/motion.rs`, scaled to display resolution and zoom) so slow aiming stays precise and
faster strokes travel smoothly across the screen. Each layout keeps its own scroll speed, and
the full-screen trackpad starts at half, because a finger travels much further there. Lifting a finger stops
pointer motion immediately. Both trackpads allow a finger change during a drag.
Put the second finger down before lifting the first or briefly lift at an edge.

The mouse keys are part of the pad, as on a laptop. A finger that slides more than 6 points on
one moves the pointer, and together with another finger it scrolls. One that rests for 0.25 s
presses the button. Only then the key lights up and the phone vibrates. The button stays down
until the finger lifts, and either the same finger or another one drags. A short touch does
nothing, so a thumb that lies there, a swipe up from the edge or a grip around the phone cannot
click. The scroll strip is part of the pad as well and only differs in what one finger does there.
The rules are in `rust-core/src/touch/keys.rs`. The apps only tell it where a finger lands.

## Swipes with three fingers

They work anywhere on the screen, on the picture and on every kind of pad, and send the key
combinations that do what the trackpad of that computer does.

| Swipe | Windows | Mac |
| --- | --- | --- |
| Up | Task View (Win+Tab) | Mission Control (Ctrl+Up) |
| Down | Desktop (Win+D) | Windows of the app (Ctrl+Down) |
| Sideways | Switch windows (Alt+Tab) | Next space or full-screen app (Ctrl+Left, Ctrl+Right) |
| Sideways, four fingers | Next desktop (Ctrl+Win+Left, Ctrl+Win+Right) | As with three |

- The opposite swipe closes what the last one opened, until something is clicked.
- Alt stays down while the fingers do. A quick swipe goes to the previous window, and fingers
  that stay down choose another one, 36 points apart.
- A swipe counts after 32 points and gives one light vibration. A tap still opens the keyboard.
- While the left button is held, two more fingers move the picture as before.
- iPadOS keeps four fingers for itself unless its own gestures are turned off.

The rules are in `rust-core/src/touch/swipe.rs`.

## The picture

Pinch on the video to zoom. Two fingers on a magnified image pan the
viewport. Any edge can reach the centre, so that a finger can touch what lies there. The
full-screen trackpad has no need for that: its picture stops at the border. Returning to fit recentres the image.
Two fingers on the separate pad and its scroll strip continue to
scroll the remote document. Touch again to stop scroll momentum. A quick
two-finger tap right-clicks. Fit the complete desktop without stretching it.
The portrait pad keeps a compact height, at most 34% of the area above the bar. The rest
belongs to the picture. Fill increases the video area and allows
panning across content outside the viewport.

In portrait, the left and right keys are the bottom of the pad. In landscape the
separate pad and its scroll strip are on the right, and a left mouse key stands under
the column of controls. Direct touch and full-screen trackpad keep their input surface.
Use the actual window orientation before applying keyboard insets. Check
both the on-screen button and physical rotation while connected, including
a return to portrait without toggling the remote mouse button.

For regression checks, try cancelling a drag, switching modes, backgrounding
the app and disconnecting with the left button down. Check that input cannot
leak from a menu into the desktop and that the next session starts released.

## The bar beside the picture

Five controls stay visible in one row under the picture. In landscape they are a column at
the left, in the same order, and a small arrow folds it away. They never cover the picture.

| Display | Rotate | Control center | Input | Keyboard |
| --- | --- | --- | --- | --- |
| Displays, picture shape, quality, zoom, filter | | Route, privacy, sound, lock, tools, power, disconnect | Touch layout, mouse speed on a pad, scroll speed, following the mouse, on iOS zoom while working | |

The two on the left change what you see, the two on the right change how you work.

- A panel fades in and out in its place. It never slides through the bar.
- A panel has one layer. No More button, no tabs, no second page. It opens from the bar, and a
  tap on the picture or on the same button closes it.
- Disconnect is in the middle of the bottom row, red, and acts at once. Only Sleep and Restart
  ask first, because they affect the computer.
- Everything is mirrored around the middle: five equal buttons, four equal tiles, equal keys.
- The bar works before the first picture arrives, so that leaving never needs a second way.
- While the keyboard is open the bar is gone. Its keys fill two rows, one row of
  sixteen in landscape, and never scroll. Fn shows F1 to F12, Home, End, Ins and Del, and stays in place.
- The key that hides the keyboard is the only one that is always blue. It fills the right end over
  both rows. A swipe down anywhere on the keys does the same.
- After a drag or a double tap, Copy appears beside the finger for four seconds. Paste brings
  over what was copied on the phone first.
- In landscape, the column moves inwards when the camera housing is on its side.
- A landscape keyboard can leave a small Android phone less than 190 dp. Its keys then stand
  beside the picture in two rows, and the pad is hidden until the keyboard closes.
- Back on Android closes the keyboard or the panel, and otherwise opens the control center. An
  accidental edge swipe never ends the session.

`DockLayout.swift` and `DockLayout.kt` hold all positions with the same numbers. The layout tests
on both platforms check that nothing overlaps.

## Routes and filters

The control center shows the route in use under the name of the computer and, below it, the choices: Auto, Direct,
Tailscale if the computer has an address there, and Relay. A choice moves the running session. The caption adds one
short remark while that runs, when it failed, and when Auto knows why a direct route is no good (`LineStatusModel.note`,
`LineStatus.note`). A failed choice jumps back to the route before it. The last one that worked is
remembered for each computer. A connection always starts over whatever answers first and then moves to the chosen route.

`rust-core/src/lines.rs` opens the routes and `core_client/keeper.rs` moves the session. The relay and a direct route
live on separate endpoints, because iroh leaves the relay for any direct path that opens and never goes back.
A direct path is tried out with a second of traffic. It has to lose at most 3% and be within
25 ms or 10 ms faster than the relay. A bad one is left alone for a minute, then longer, up to half an hour.

The relay is one route for the user, over UDP or TCP. A connection tries both and takes UDP if the relay and the
computer have it. A session over TCP looks for UDP again after a minute, then less and less often, and one over UDP goes
back to TCP when the picture gets bad there.

The filters use the names, the numbers and the default strength of the computer app (`displayFilter.ts`,
`metal_window.m`) and change nothing on the computer. On iOS the app decodes the video itself while a filter is on
(`PictureFilter.swift`), and leaves that to the system otherwise. On Android 13 and later the system applies a
shader while it draws the window (`PictureFilter.kt`). It has to go around the enlarged video, not into it, or an enlarged
picture gets blurry.

## One vocabulary, one style

- Say computer, display, Privacy and Disconnect (电脑、显示器、防窥、断开). Not host, remote,
  desktop, monitor or screen for the same thing.
- Keep names such as HEVC, 4:4:4, WOL, IDR and Core out of the interface. The connection log may
  show the exact video format.
- Three corner sizes: 8 for chips, 14 for tiles and cards, 24 for panels and the pad. Round
  controls are circles or capsules. The smallest text is Caption.
- Color means state: accent for on or chosen, green for online, orange for a warning, red for
  Disconnect and errors.
- Sheets close with Done, forms with Cancel, pictures in full screen with ×.
- English labels use sentence case. One symbol has one meaning.

## Controls over video

- Fade the device list into the connection timeline and fade the timeline
  out over the first picture. Keep the decoder mounted during the transition.
- The picture starts below the camera and the status bar, because the desktop keeps its topmost
  buttons there. The strip above takes the colors of the row at the top of the view, five times a
  second. It stays the color of the app where the picture does not reach the top, in All displays,
  before iOS 17.4 and in an Android split window, whose status bar stays.
- Keep the last picture while reconnecting, slightly dimmed, with the status in a
  small bar at the top. Never replace it with a black screen.
- All displays grows out of the picture on screen and shrinks back into it. The chosen display stays
  in full size until its first picture arrives. With Reduce Motion it fades.
- Switch only to enabled displays in the same Core session. Wait for the host
  to confirm the requested ID before resetting zoom. This leaves the host's
  privacy mode and monitor power settings unchanged.
- On iOS and iPadOS 26 or later, use native Liquid Glass for the bar, its panels,
  the lock and Copy buttons, and the preview refresh control. Use regular glass over the
  changing desktop for legibility. Toolbars and sheets handle their own
  materials. The keys above the keyboard look like the keys below them, not like glass. Keep preview images, QR codes, text and video sharp.
- On earlier versions, use regular material. Increased Contrast or Reduce
  Transparency uses a solid system background with a visible outline. Keep Reduce Motion independent of contrast.
- On Android, the bar and the pad use a quiet fill beside the picture. Panels, messages, Copy
  and Unlock use one opaque surface with a thin outline and a shadow (`remoteSurface`), because
  the picture below can have any color. Sheets use system window blur when available.
- Draw the Android app under the system bars on every version. Hide the status bar while a
  computer is open and keep its content out of the camera cutout and three-button navigation.
- The standard Android Core preset requests 1080p60 using 8-bit H.264.
  A negative decoder capability check selects H.264 at 720p, down to 30 fps
  if necessary. Missing information leaves the requested profile intact.
  On Apple devices without HEVC hardware decoding request H.264. Only enable
  input after the video texture updates. For a quiet desktop test a single
  keyframe followed by no more packets. A connected Core session that
  receives frames but fails to display them can retry once at 720p H.264.
  Preserve privacy and display choices and never resend an unlock password
  during this retry. Distinguish a missing video stream from a decode failure.
- Preserve 44 pt targets on iOS and 48 dp on Android. The column may use 44 dp in a landscape
  window under 400 dp, so that the left mouse key still fits. Keep the iOS docked keyboard inset
  and Android keyboard dismissal behavior.

See [Apple Materials](https://developer.apple.com/design/human-interface-guidelines/materials),
[SwiftUI custom controls](https://developer.apple.com/documentation/swiftui/applying-liquid-glass-to-custom-views)
and [Android adaptive layouts](https://developer.android.com/develop/ui/compose/layouts/adaptive).

Open every panel, tap outside and confirm the desktop receives no input. Rotate while a panel
is open. Compare the four corners of a 16:9 and a 16:10 desktop in Fit, Fill and after returning
to Fit.

On Android, open a connection on a device or emulator before a release, in both the debug and the
release build. Very long composables can compile and pass the unit tests and still be rejected
when the app starts them.

## Rules for UI changes

- Make the preview the connection target. Keep Refresh separate, with independent accessibility labels. Zoom and soften the image on a supported pointer hover or press. Use only dimming under reduced motion. A scroll must never launch a session.
- Keep Wake full width when available. Preserve the card gutters and spacing above, and reflow secondary actions into rows or a vertical stack whenever text or touch targets outgrow the available width.
- Use `sp` on Android and semantic Dynamic Type styles on iOS. Let action labels grow or wrap. Give every action a non-overlapping hit region of at least 48 × 48 dp on Android or 44 × 44 pt on iOS. Check the preview action and the edges between adjacent items during hit testing. [Compose accessibility](https://developer.android.com/develop/ui/compose/accessibility/api-defaults) · [Apple button guidance](https://developer.apple.com/design/human-interface-guidelines/buttons)
- Keep icon labels and state announcements available to TalkBack and VoiceOver.
- Expose route and presence by text and to accessibility services. Keep selected and destructive states identifiable without color alone. Check text and icon contrast over light and dark video and previews as well as in both app themes. [Apple accessibility guidance](https://developer.apple.com/design/human-interface-guidelines/accessibility)
- Keep direct manipulation responsive and preserve edge snapping within safe bounds when the window or keyboard changes. Under reduced motion, use a direct position change or a brief fade in place of spring and scale effects. Check this behavior on devices with system animation settings reduced. [Apple accessibility guidance](https://developer.apple.com/design/human-interface-guidelines/accessibility)
- Put user-facing labels and accessibility strings in native localization resources. Every screen has English and Simplified Chinese.

## Visual regression checks

Run both native apps in light and dark, in Simplified Chinese and English, with default and maximum system text sizes. Check the narrowest supported device or split-window size with the keyboard closed and open. Include a 320 dp Android window and a 320 pt iOS window where supported. On Android 14 or newer use the maximum 200% font setting. On iOS include the largest accessibility Dynamic Type size. [Android font scaling](https://developer.android.com/about/versions/14/features#non-linear-font-scaling) · [Apple accessibility guidance](https://developer.apple.com/design/human-interface-guidelines/accessibility)

1. Tap a preview, its refresh control, and a placeholder separately. Drag to scroll starting over the preview and check that only deliberate taps connect. Use a long hostname and exercise online, paired, offline, connecting, waking, and video-paused states. Verify primary and utility actions stay readable and operable, and route and presence labels remain distinct.
2. Open every panel and change the window size or orientation. Verify key actions remain visible, any overflow is reachable, and a tap outside dismisses the bar without sending input to the remote desktop. Open and dismiss the keyboard and confirm the controls recover.
3. Check LAN or campus, P2P, and relay sessions. Verify the card text matches the discovered route and the live shortcut indicator follows the active route. Use TalkBack on Android and VoiceOver on iOS to check focus order and the spoken label and state of each control. Measure tap bounds separately and repeat the drag and dismissal checks with system motion reduced.

4. On iPad, resize between one, two and three columns. Compare the system glass over dark and bright desktop windows, then enable Reduce Transparency and Increased Contrast separately. Check that the bar stays readable.

Record the app revision, OS, available width, theme, locale, and text size with any failed check.
