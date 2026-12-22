# Voice control on iPhone, iPad and Mac

There are two ways to use your voice. **Say a task** gives a whole job to Codex on your Mac. **Voice control** works the open desktop step by step and is described further down.

## Say a task

Tap the microphone beside the home screen bar, or ask Siri to “Talk to FastDesk”, and say what you need: “Find the latest report on my PC and tell me what it says.” FastDesk sends the sentence when you pause for a moment, reads the answer aloud and listens again. You can add to a task while it runs.

Say **停** or **Stop**, or press the stop button, to stop the task, including a command it started. If the Mac does not confirm the stop, FastDesk says so.

It needs a Mac in your workspace that is online and has FastDesk and [Codex](https://developers.openai.com/codex/) signed in. Codex can only use the computers turned on under **Settings → AI** on that Mac. See [what this permits](../../../docs/local-agent.md#what-this-permits).

Speech is turned into text on the phone, and FastDesk does not send or save audio. The text goes to your Mac over the encrypted workspace connection. Codex sends it, along with what it sees on the computer, to OpenAI under your own account.

The page has to stay open for now. When it closes, the phone stops listening and the task on the Mac goes on.

# Voice control

Connect to a desktop and tap the microphone in the remote toolbar. Speak Mandarin or English. On iOS, open **More → Voice and focus** or the gear in the listening bar to change language and focus settings. On Mac the microphone appears in an interactive FastDesk Core session and follows the interface language.

The first use requests system access to the microphone and speech recognition. Local mode requires the on-device language pack. Remote audio pauses while listening. A missing language pack stops local recognition without enabling any cloud service.

| Say in Mandarin | Say in English | Action |
| --- | --- | --- |
| 鼠标左移、鼠标上移 | Move left, move up | Move the pointer one step. Right and down also work. |
| 点击、双击、右键 | Click, double click, right click | Use the current pointer position. |
| 往下滚动、慢一点、停、继续 | Scroll down, slower, stop, resume | Scroll for up to 12 seconds at a time. |
| 输入明天下午见 | Type see you tomorrow | Dictate a single line. Say 确认输入 or Confirm text to insert it. |
| 开启完全访问、关闭完全访问 | Enable Full Access, disable Full Access | Insert dictated text immediately while enabled. |
| 发送、确认发送、取消 | Send, confirm send, cancel | Request Return, approve it, or dismiss the prompt. |
| 关闭发送确认、开启发送确认 | Disable send confirmation, enable send confirmation | With Full Access, control whether a standalone Send presses Return immediately. |
| 开启聚焦、聚焦一点五倍、关闭聚焦 | Focus on, focus 1.5, focus off | Follow the operation on iPhone or iPad, including manual input. |
| 放大这里、恢复大小 | Zoom here, reset zoom | On iPhone or iPad, tap a point within eight seconds to zoom without clicking. Manual zoom stays until reset. |
| 退出语音 | Stop listening | Release the microphone and resume remote audio. |

## Use visible controls

Say **打开控制中心** or **Open control center** to open FastDesk's controls. In a full-screen desktop session, use the pin beside the full-screen button to keep the toolbar visible. Mac remembers the pin between connections.

Local mode can use the text visible on the current remote display. Try these commands when the named controls are visible.

| Say | What happens |
| --- | --- |
| 请帮我点击右上角的设置按钮 | Click the matching label in the upper right. |
| 先点设置，再点通用 | Click Settings, then read a fresh frame to locate General. |
| 在搜索框里输入 FastDesk | Focus the visible Search label and dictate a single line using the current review setting. |
| Move to Edit | Move the pointer to Edit without clicking. |
| Click Settings | If multiple matches are present, say “second” or “第二个”. The app checks the positions again. |

You can chain up to three named clicks. Say **停** or **Stop** to interrupt. When no label matches, no click is sent. The text must be legible. Icons without labels, input focus, and the effect of a click cannot be reliably inferred from text alone. Check the field before dictating. Some sensitive labels require manual action.

Recognition runs locally on the decoded remote frame. This feature never saves the frame or sends it to an external provider. On iOS and iPadOS it requires 17.4 or later. On Mac the standard Metal decoder supplies the frame. The fallback video renderer requires macOS 14.4 or later. This feature is independent of the optional live audio classifier.

## Text and Return

Focus an ordinary text field before speaking. The **Type** prefix keeps the rest of the phrase literal, including “send”. FastDesk rejects control characters, multiple lines and text over 4096 UTF-8 bytes. Pauses can end dictation. Check the text on screen before saying **Send** as a separate instruction.

Send presses the Return key in the focused app. Depending on the app this may send a message, create a line, or submit a form. FastDesk cannot identify the recipient or undo the action. Avoid dictating secrets or using this in terminals. Each prompt expires after eight seconds. Full Access is off initially and never persists across connections. Send confirmation returns when listening stops. Neither switch changes system permissions or pairing.

On Mac use the shield to toggle Full Access and the lightning button to toggle direct Return. On iOS use the voice settings sheet. Full Access never enables cloud actions.

## Automatic focus

Off by default. Choose 1.25×, 1.5× (default), 1.75× or 2×. Typing uses the last pointer location, initially the center. Relative trackpads provide deltas, so the location can drift if the host moves its own cursor. Two idle seconds restore the full view. Pinching or explicitly zooming takes priority.

On iOS, touching the desktop outside point selection or using the keyboard ends listening. On Mac a click or key on the controlled desktop ends listening. Disconnecting, locking the remote desktop or 90 seconds without recognized speech also ends listening.

## Live audio (experimental)

On iPhone and iPad, this optional mode sends live microphone audio to OpenAI, which may incur provider charges. It does not transmit the remote screen, file names, host credentials or workspace information to the provider. It is for hands-free navigation only. The model returns a limited set of scroll and viewport controls. It has no access to the keyboard for dictation, the filesystem, a terminal, payments or approval actions.

For a development session, use your own trusted server to issue a short-lived [Realtime client secret](https://developers.openai.com/api/reference/resources/realtime/subresources/client_secrets/methods/create) for a realtime session with model `gpt-realtime-2.1`. Keep the project API key on that server. Enter only the temporary `ek_` credential into **Live audio** and explicitly opt in for that session. FastDesk does not save it. No hosted token issuer is bundled.

## Verification

Run from `apps/mobile/ios` on macOS. These tests make no network requests.

```sh
swiftc -parse-as-library FastDeskMobile/Sources/{VoiceCommands,VoiceTargets,VoiceRealtime}.swift Tests/VoiceTests.swift -o "$TMPDIR/fastdesk-voice-tests"
"$TMPDIR/fastdesk-voice-tests"
```

On hardware, verify both language packs, offline behavior, denied permissions, interruptions, Bluetooth route changes and restoration of remote sound. Test cancellation during recognition, on reconnect and during a delayed model reply. In both touch modes, check an off-center target on a zoomed screen, reject black bars and confirm the point selection never clicks the host. Test dictation with a blank editor and verify exactly one insertion after confirmation. Test cloud mode only with explicit consent and a valid short-lived credential.
