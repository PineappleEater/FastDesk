# Voice on iPhone, iPad and Mac

Voice works on the computer you are looking at. Open its desktop, tap the microphone and say what you want in Mandarin or English. In portrait the microphone is in the button row at the bottom. In landscape it is beside the display button.

There is nothing to choose. FastDesk decides who does it:

| What you say | Who does it |
| --- | --- |
| 往下翻一点, 停, 点击设置, 输入我马上就到 | The phone, at once. |
| 打开微信, 把下载里最新的 PDF 打开, 训练跑完了没有 | Codex on your Mac. |

You can keep touching the desktop while it listens. Your hand always comes first. Tap the microphone again to stop listening.

## Larger requests

They need a Mac in your workspace that is awake and has FastDesk and [Codex](https://developers.openai.com/codex/) signed in, and the computer turned on once under **Settings → AI** on that Mac. See [what this permits](../../../docs/local-agent.md#what-this-permits). While you look at a Mac, only the phone's own commands work for now.

Codex looks at the picture on your phone and clicks through the phone's connection, so you see every step. Commands and files go directly from the Mac to the computer. Say **停** or **Stop**, or press the stop button, to end the request and any command it started. If the Mac does not confirm the stop, FastDesk says so. Leaving the desktop also stops it.

Speech is turned into text on the phone, and FastDesk does not send or save audio. For a larger request, the text and pictures of the desktop go to your Mac over the encrypted connection. Codex sends them to OpenAI under your own account. The conversation and its pictures are not saved on the Mac. FastDesk leaves your other Codex tools out of it and picks a quick model when your account has one.

## Recognition

From iOS 26 and macOS 26 FastDesk uses the system's current speech recognition. The system may download the language once. Older systems need Dictation turned on in Settings. FastDesk listens for Mandarin when Chinese is one of your preferred languages, whatever language the menus use. Change it under **Settings → Spoken language**.

A sentence ends when your voice does. Fixed commands also match words that sound the same, such as 平 for 停. A misheard name never presses a button like Delete or Send.

## Fixed commands

On iOS, open **More → Voice and focus** for the language, confirmation and focus settings. On Mac the microphone appears in an interactive FastDesk Core session and follows the interface language. Only fixed commands work there, plus [cloud voice](../../../docs/mac-cloud-voice.md) if you set it up.

The first use asks for the microphone. Remote audio pauses while listening.

| Say in Mandarin | Say in English | Action |
| --- | --- | --- |
| 鼠标左移、鼠标上移 | Move left, move up | Move the pointer one step. Right and down also work. |
| 点击、双击、右键 | Click, double click, right click | Use the current pointer position. |
| 往下滚动、慢一点、停、继续 | Scroll down, slower, stop, resume | Scroll for up to 12 seconds at a time. |
| 往下翻一点、往下翻一页 | | Scroll a little or a page. |
| 输入明天下午见 | Type see you tomorrow | Dictate a single line. On Mac, say 确认输入 or Confirm text to insert it. |
| 开启完全访问、关闭完全访问 | Enable Full Access, disable Full Access | On Mac, insert dictated text immediately while enabled. |
| 发送 | Send | Codex checks the recipient and the text you have seen, then sends once. It asks when another recipient is open or the text is new to you. Without Codex, this requests Return. |
| 按回车、确认发送、取消 | Press return, confirm send, cancel | Request Return, approve it, or dismiss the prompt. |
| 关闭发送确认、开启发送确认 | Disable send confirmation, enable send confirmation | Control whether every send is asked about first. Remembered on iOS. On Mac it needs Full Access. |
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

Send presses the Return key in the focused app. Depending on the app this may send a message, create a line, or submit a form. FastDesk cannot identify the recipient or undo the action. Avoid dictating secrets or using this in terminals. Each prompt expires after eight seconds.

On Mac use the shield to toggle Full Access and the lightning button to toggle direct Return. Full Access is off initially and never persists across connections. Send confirmation returns when listening stops. Neither switch changes system permissions or pairing or enables cloud actions.

## Automatic focus

Off by default. Choose 1.25×, 1.5× (default), 1.75× or 2×. Typing uses the last pointer location, initially the center. Relative trackpads provide deltas, so the location can drift if the host moves its own cursor. Two idle seconds restore the full view. Pinching or explicitly zooming takes priority.

On iOS, touching the desktop only ends the current action. Opening the keyboard ends listening. On Mac a click or key on the controlled desktop ends listening. Disconnecting, locking the remote desktop or 90 seconds without recognized speech also ends listening.

## Verification

Run from `apps/mobile/ios` on macOS. These tests make no network requests.

```sh
swiftc -parse-as-library FastDeskMobile/Sources/{VoiceCommands,VoiceTargets,VoiceRealtime}.swift Tests/VoiceTests.swift -o "$TMPDIR/fastdesk-voice-tests"
"$TMPDIR/fastdesk-voice-tests"
```

On hardware, verify both language packs, offline behavior, denied permissions, interruptions, Bluetooth route changes and restoration of remote sound. Test cancellation during recognition, on reconnect and during a delayed model reply. In both touch modes, check an off-center target on a zoomed screen, reject black bars and confirm the point selection never clicks the host. Test dictation with a blank editor and verify exactly one insertion after confirmation.
