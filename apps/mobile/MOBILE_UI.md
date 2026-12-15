# Native mobile UI guidelines

These guidelines cover the device cards and the floating shortcut bar on Android and iOS. The current values come from source inspection. The regression checks below require a native build.

## Current design

| Element | Android (Compose) | iOS (SwiftUI) |
| --- | --- | --- |
| Device card | 16 dp list gutters, 12 dp between cards, 14 dp card padding, 10 dp between sections. The hostname is 16 sp semibold, badges are 11 sp semibold, and utility actions are 12 sp in fixed rows. | 16 pt list gutters, 12 pt between online cards and 10 pt between offline cards. Online cards use 14 pt padding and 12 pt between sections. Offline cards use 12 pt padding and 10 pt between sections. Online hostnames use `.headline`, badges use `.caption2`, and utilities use `.caption`. Utilities stack at accessibility Dynamic Type sizes. |
| Card status | A text badge pairs a 7 dp presence dot with Online, Paired, or Offline. Route badges use green `#16A34A` for LAN and campus, amber `#D97706` for relay, blue `#2563EB` for P2P, and gray `#6B7280` for offline. | Online cards pair a 7 pt green dot with Online or Paired. The separate Offline section identifies offline devices. Route badges use green RGB `(0.09, 0.64, 0.29)` for LAN and campus, orange `(0.85, 0.47, 0.02)` for relay, and blue `(0.15, 0.39, 0.92)` for P2P. |
| Stream shortcuts | 46 dp floating button with 10 dp horizontal margins and 12 dp vertical margins. The scrolling bar has 6 dp horizontal padding and 2 dp gaps. Items have a 44 dp minimum width, an 18 dp icon, and a single-line 10 sp label. Disconnect is in More. | 44 pt floating button with a 10 pt horizontal inset. Its center stays 28 pt from the top and bottom where space allows. The scrolling bar is capped at 208 pt with 8 pt horizontal padding and 4 pt gaps. Items have a 42 × 40 pt frame, a 13.5 pt icon, and a fixed 9.5 pt single-line label. Disconnect is on the bar. |
| Motion | The button tracks the finger during a drag and springs to the nearest edge on release. It dims to 48% after 3 seconds of idle with a 320 ms fade. | The button springs to the nearest edge on release with a 0.32 second response. The bar opens with scale and opacity. The button dims to 48% after 3 seconds of idle with a 300 ms fade. |

Card measurements and routing come from [Android `PeerCard`](android/app/src/main/java/com/fastdesk/mobile/DeviceListScreen.kt), [Android peer labels](android/app/src/main/java/com/fastdesk/mobile/Models.kt), [iOS device cards](ios/FastDeskMobile/Sources/DeviceListView.swift), and [iOS peer colors](ios/FastDeskMobile/Sources/Models.swift).

Both apps offer system, light, and dark appearance. Device surfaces follow the theme. The stream uses a dark translucent shortcut surface above the video, with a live route dot derived from stream status. The Android shortcuts hide while the native keyboard is active. The iOS stream applies a bottom inset for the docked keyboard. [Android theme](android/app/src/main/java/com/fastdesk/mobile/MainActivity.kt) · [iOS theme](ios/FastDeskMobile/Sources/FastDeskMobileApp.swift) · [Android stream controls](android/app/src/main/java/com/fastdesk/mobile/StreamScreen.kt) · [iOS stream controls](ios/FastDeskMobile/Sources/StreamView.swift)

## Rules for UI changes

- Keep Connect or Wake full width when available. Preserve the card gutters and spacing above, and reflow secondary actions into rows or a vertical stack whenever text or touch targets outgrow the available width. Android's fixed utility rows need this fallback.
- Use `sp` on Android and semantic Dynamic Type styles on iOS. Let action labels grow or wrap. Give every action a non-overlapping hit region of at least 48 × 48 dp on Android or 44 × 44 pt on iOS. The custom shortcut items still need explicit sizing and hit testing. The iOS preview control has a 28 × 28 pt visual frame and also needs a hit-target check. [Compose accessibility](https://developer.android.com/develop/ui/compose/accessibility/api-defaults) · [Apple button guidance](https://developer.apple.com/design/human-interface-guidelines/buttons)
- Keep Keyboard, Pointer or Touch, and More visible when the bar opens in a narrow window. Make Disconnect directly visible or available through visible More. Move lower-priority actions into More when they cannot fit. Keep icon labels and state announcements available to TalkBack and VoiceOver.
- Expose route and presence by text and to accessibility services. Keep selected and destructive states identifiable without color alone. Check text and icon contrast over light and dark video and previews as well as in both app themes. [Apple accessibility guidance](https://developer.apple.com/design/human-interface-guidelines/accessibility)
- Keep direct manipulation responsive and preserve edge snapping within safe bounds when the window or keyboard changes. Under reduced motion, use a direct position change or a brief fade in place of spring and scale effects. Check this behavior on devices with system animation settings reduced. [Apple accessibility guidance](https://developer.apple.com/design/human-interface-guidelines/accessibility)
- Put user-facing labels and accessibility strings in native localization resources. The reviewed screens contain hard-coded Simplified Chinese labels, so a complete English locale remains open.

## Visual regression checks

Run both native apps in light and dark, in Simplified Chinese and English, with default and maximum system text sizes. Check the narrowest supported device or split-window size with the keyboard closed and open. Include a 320 dp Android window and a 320 pt iOS window where supported. On Android 14 or newer use the maximum 200% font setting. On iOS include the largest accessibility Dynamic Type size. [Android font scaling](https://developer.android.com/about/versions/14/features#non-linear-font-scaling) · [Apple accessibility guidance](https://developer.apple.com/design/human-interface-guidelines/accessibility)

1. Use a long hostname and exercise online, paired, offline, connecting, waking, and video-paused states. Verify primary and utility actions stay readable and operable, and route and presence labels remain distinct.
2. Open the shortcut bar on both edges and change the window size or orientation. Verify key actions remain visible, any overflow is reachable, and a tap outside dismisses the bar without sending input to the remote desktop. Open and dismiss the keyboard and confirm the controls recover.
3. Check LAN or campus, P2P, and relay sessions. Verify the card badge matches the discovered route and the live shortcut indicator follows the active route. Use TalkBack on Android and VoiceOver on iOS to check focus order and the spoken label and state of each control. Measure tap bounds separately and repeat the drag and dismissal checks with system motion reduced.

Record the app revision, OS, available width, theme, locale, and text size with any failed check.
