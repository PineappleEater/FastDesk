# Voice control preview for iPhone and iPad

Open a connected desktop, expand the floating shortcuts and tap **Voice**. The optional top bar also has a microphone button. No Mac or Windows host update is required. Voice starts only after you choose a mode. Remote sound pauses during recording to keep the remote desktop from giving commands through the speaker.

## On device

Choose Mandarin or English, then **Start voice control**. The app requests microphone and speech recognition permission. The chosen locale needs on-device recognition on this device. If unavailable, the session stops without switching to a cloud service.

| Try saying | Result |
| --- | --- |
| 往下翻 · 慢一点 · 停 · 继续 | Scroll down, slower, stop, continue. Motion stops after 12 seconds without a fresh instruction. |
| 上一页 · 下一页 | Send Page Up or Page Down. |
| 放大这里 | Say “Zoom here”, then tap a spot within 8 seconds. No remote click. Alternatively tap the target icon, point, then say “Zoom in”. |
| 缩小 · 恢复大小 | Zoom out or reset zoom on the phone or tablet. |
| 查找 · 打开键盘 | Open Find with the host shortcut, or show the software keyboard. |
| 找昨天的周报 | Filter the host's Downloads listing by name and yesterday in the phone's calendar. Try “Search downloads for report” in English. Tap a file to download it. The listing includes up to 300 entries and does not recurse. |
| 退出语音 | Stop listening. |

Touch the desktop outside point selection, use a hardware keyboard, or tap **×** to take over. Changing displays, going to the background, connection loss and the 90-second inactivity timeout also end the session. Once ended, it never restarts automatically. Actions already received by the remote app cannot be undone.

Choose **Dictate text** separately with an ordinary text field focused on the host. Review the draft before inserting it. FastDesk rejects multiline text, control characters and text over 4096 UTF-8 bytes. It never adds Return. Verify the destination on screen before confirming. Do not dictate secrets or commands for a terminal.

## Live audio (experimental)

This optional mode sends live microphone audio to OpenAI, which may incur provider charges. It does not transmit the remote screen, file names, host credentials or workspace information to the provider. It is for hands-free navigation only. The model returns a limited set of scroll, page and viewport controls. It has no access to the keyboard for dictation, the filesystem, a terminal, payments or approval actions.

For a development session, use your own trusted server to issue a short-lived [Realtime client secret](https://developers.openai.com/api/reference/resources/realtime/subresources/client_secrets/methods/create) for a realtime session with model `gpt-realtime-2.1`. Keep the project API key on that server. Enter only the temporary `ek_` credential into **Live audio** and explicitly opt in for that session. FastDesk does not save it. No hosted token issuer is bundled.

## Verification

Run from `apps/mobile/ios` on macOS. These tests make no network requests.

```sh
swiftc -parse-as-library FastDeskMobile/Sources/{VoiceCommands,VoiceRealtime}.swift Tests/VoiceTests.swift -o "$TMPDIR/fastdesk-voice-tests"
"$TMPDIR/fastdesk-voice-tests"
```

On hardware, verify both language packs, offline behavior, denied permissions, interruptions, Bluetooth route changes and restoration of remote sound. Test cancellation during recognition, on reconnect and during a delayed model reply. In both touch modes, check an off-center target on a zoomed screen, reject black bars and confirm the point selection never clicks the host. Test dictation with a blank editor and verify exactly one insertion after confirmation. Test cloud mode only with explicit consent and a valid short-lived credential.
