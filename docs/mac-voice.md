# Voice control on Mac

Connect to a desktop in FastDesk Core mode with input enabled and select the microphone in the session toolbar. Speak Mandarin or English. Recognition follows the interface language. This page covers on-device voice. [Cloud voice](mac-cloud-voice.md) is a separate option.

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

Recognition runs locally on the decoded remote frame. This feature never saves the frame or sends it to an external provider. The standard Metal decoder supplies the frame. The fallback video renderer requires macOS 14.4 or later.

## Text and Return

Focus an ordinary text field before speaking. The **Type** prefix keeps the rest of the phrase literal, including “send”. FastDesk rejects control characters, multiple lines and text over 4096 UTF-8 bytes. Pauses can end dictation. Check the text on screen before saying **Send** as a separate instruction.

Send presses the Return key in the focused app. Depending on the app this may send a message, create a line, or submit a form. FastDesk cannot identify the recipient or undo the action. Avoid dictating secrets or using this in terminals. Each prompt expires after eight seconds. Full Access is off initially and never persists across connections. Send confirmation returns when listening stops. Neither switch changes system permissions or pairing.

Use the shield to toggle Full Access and the lightning button to toggle direct Return. Full Access never enables cloud actions.

A click or key on the controlled desktop ends listening. Disconnecting, locking the remote desktop or 90 seconds without recognized speech also ends listening.

## Verification

Run from `apps/desktop/src-tauri` on macOS. These tests make no network requests.

```sh
swiftc -parse-as-library src/voice/{VoiceCommands,VoiceTargets,VoiceRealtime}.swift tests/VoiceTests.swift -o "$TMPDIR/fastdesk-voice-tests"
"$TMPDIR/fastdesk-voice-tests"
```
