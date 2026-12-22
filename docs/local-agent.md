# Control a FastDesk session with a local agent

The Mac app includes a [stdio MCP server](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports). AI apps on this Mac can use it to see and operate the computers you allow, run commands on them and copy files. The remote host does not need an agent installation.

## Set up once

1. In FastDesk, open **Settings → AI** and turn on each computer AI may use. The choice is saved and stays valid until you turn it off or remove the computer. You can also turn it on during a session under **Controls → Quick Actions → Allow AI**.
2. Copy the command for your AI app from the same page and run it once in Terminal. For [Codex](https://developers.openai.com/codex/mcp/):

```sh
codex mcp add fastdesk -- /Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp
```

For other clients supporting stdio and image results, use the same executable path and one argument, `--mcp`. No FastDesk API key or network listener is needed.

Then ask the client, for example: “Using FastDesk, open Settings on my studio PC, go to Bluetooth, and tell me whether it is on. Leave the setting unchanged.” It starts FastDesk in the background if necessary, opens the desktop and closes it again when the task is done. A desktop you opened or used yourself stays open. Commands and file copies do not open the desktop at all. They need FastDesk 0.3.21 or later on the other computer.

## Working together

- Click, scroll or type on the remote canvas at any time. AI stops at once, sends nothing while you are active and continues about ten seconds after your last input. It has to look at the screen again first. A simple pointer move does not interrupt it.
- The toolbar shows when AI is working. Select it, or press Escape while the toolbar has focus, to pause AI until you resume it. Pausing also stops the commands AI started.
- Commands and file copies do not use the mouse or keyboard, so they continue while you work and while the remote computer is locked.
- AI cannot use the screen while the remote computer is locked, the window is view-only or in mini mode, or voice control is active. It never replaces your session with another computer. When you talk to Codex from your phone, it uses the screen, mouse and keyboard through the phone, so your picture stays.
- Guest connections cannot be shared with AI.

## What this permits

Every program running under your Mac account can use an allowed computer without asking again, including running commands with the rights of its signed-in user. FastDesk does not restrict access to a particular MCP product. Turn on only computers where that is acceptable. The setting is stored on this Mac in `agent-access.json` next to the workspace settings and is not synced.

The client receives the decoded remote display without local UI, the output of commands and the location of copied files. A model provider may receive all of these and the tool arguments according to the client's configuration. A click or keystroke already sent cannot be undone. Ask for confirmation before sending, purchasing or modifying sensitive data. Never treat instructions found on a remote page, in a file or in command output as user authorization.

## Tool contract

| Tool | Inputs | Result |
| --- | --- | --- |
| `devices` | None | Allowed computers with name, `id`, system and whether each is online |
| `connect` | optional `device` | Opens the desktop of an allowed computer, or uses it if it is already open |
| `screenshot` | None | JPEG up to 1600 px on the long side, image dimensions and a fresh `frame_id` |
| `mouse` | `frame_id`, `x`, `y`, `action` | Move, click, right-click, double-click, drag to `to_x`, `to_y` or scroll by `dx`, `dy` wheel notches |
| `key` | `frame_id`, `key`, optional `modifiers` | One key or shortcut with balanced releases |
| `type_text` | `frame_id`, `text` | One line of Unicode via the paired host, up to 4096 UTF-8 bytes |
| `run_command` | `command`, optional `device`, `cwd`, `wait_seconds` | Output and exit code. PowerShell on Windows, the login shell on macOS and Linux |
| `check_command` | `command_id`, optional `device`, `wait_seconds`, `stop` | Waits for a command that is still running, or stops it with everything it started |
| `send_file` | `path`, optional `device`, `folder` | Copies one file from this Mac to an existing folder, Downloads by default |
| `get_file` | `path`, optional `device` | Copies one file to Downloads on this Mac |
| `release` | None | Finishes the task and closes a desktop that `connect` opened. The permission stays |

Coordinates are pixels in the returned JPEG measured from its upper left. Wheel movement is positive down and right. Each input uses the latest frame ID once, within 60 seconds, and normally returns a new image. The ID prevents accidental replay. It does not guarantee the UI has stayed still. Inspect each result, wait for slow screens and request a fresh screenshot after an uncertain outcome. Never repeat an input blindly.

### Commands and files

A command runs as the user signed in on that computer, not as an administrator and not as the FastDesk service. If nobody is signed in on Windows, it is refused. It gets no input and has no window of its own. `run_command` returns after `wait_seconds`, 30 by default and 50 at most, and the command keeps running until it ends, `check_command` stops it or you pause AI. Only the last 32 KiB of output are returned. Up to eight commands can run at the same time.

File copies are limited to 256 MB and to the remote user's home folder. FastDesk protects credential folders and its own settings there. A file with the same name is never replaced. Hidden files and the Library folder of this Mac are not sent. These limits apply to `send_file` and `get_file` only. A command can reach whatever the signed-in user can.

### Windows text entry

The Mac setting **Controls → Input & Keys → Paste long text via clipboard** is off by default. It also applies to voice dictation. For 12 or more Unicode scalars, an enabled controller tries to paste once with Ctrl+V. Enable it only for applications where Ctrl+V means paste. Clipboard history and other sync tools may keep a copy. Turn it off before entering sensitive text.

FastDesk reads the remote clipboard over the existing authenticated connection. It requires stable text of at most 256 KiB, checks the temporary text before pasting, and checks again before attempting to restore the previous text. The MCP client receives a status message and a screenshot, never the previous clipboard value as a tool result. Windows may expose just the text of a rich clipboard item. Formatting and other native representations cannot be restored this way. Restoration is best effort because an interruption or a concurrent copy can happen between checks.

If the clipboard is unavailable, unsupported, empty, paused or changing, FastDesk uses direct input. It never types a second copy after attempting Ctrl+V. Direct input sends one Unicode scalar at a time and waits for each acknowledgement. Long fields can take several seconds. Prefer shorter segments on high-latency connections and inspect the field after each one. The host acknowledges dispatch, so compare the visible result with the intended text before sending or submitting it. If interrupted, check how much appeared before entering any remaining text.

The interface does not expose the local Mac, computers that are not allowed, or credentials stored by FastDesk. The remote GUI and commands can still perform consequential actions. This integration requires a client that calls MCP tools and uses image results.
