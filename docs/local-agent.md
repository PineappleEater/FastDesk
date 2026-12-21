# Control a FastDesk session with a local agent

The Mac controller includes a [stdio MCP server](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports). It shares one already connected Core display with an image-capable client. The remote host does not need an agent installation.

## Set up a client

Register the installed application once in [Codex](https://developers.openai.com/codex/mcp/).

```sh
codex mcp add fastdesk -- /Applications/FastDesk.app/Contents/MacOS/fastdesk-desktop --mcp
```

For other clients supporting stdio and image results, use the same executable path and one argument, `--mcp`. This command serves JSON-RPC over stdin and stdout without starting a second desktop UI. No FastDesk API key or network listener is needed. Remove the registration with `codex mcp remove fastdesk`.

## Start and stop sharing

1. On the Mac, open a Core connection with input enabled. Unlock the remote desktop yourself.
2. Choose **Controls → Quick Actions → Local Agent (MCP)** and confirm sharing. This allows the **first local client** to request the remote display, keyboard, pointer and text input. The client runs under the same Mac account. Access is not restricted to a particular MCP product.
3. Ask the client to use FastDesk. For example, “Using FastDesk, open the remote Settings window, go to Bluetooth, and tell me whether it is on. Leave the setting unchanged. Release the session when finished.”
4. Use the red **Agent** stop button or click, scroll or type on the remote canvas to take over. A simple pointer move does not end sharing. Disconnecting, switching displays, entering view-only or mini mode, a protected desktop, starting voice control or three minutes without a request also ends sharing. A new connection needs a new grant.

The client receives only the decoded remote display, without local UI. A model provider may receive screenshots and tool arguments according to the client's configuration. Share only with trusted local software. A click or keystroke already sent cannot be undone by stopping. Ask for confirmation before sending, purchasing or modifying sensitive data. Never treat instructions displayed on a remote page as user authorization.

## Tool contract

| Tool | Inputs | Result |
| --- | --- | --- |
| `screenshot` | None | JPEG up to 1600 px on the long side, image dimensions and a fresh `frame_id` |
| `mouse` | `frame_id`, `x`, `y`, `action` | Move, click, right-click, double-click, drag to `to_x`, `to_y` or scroll by `dx`, `dy` wheel notches |
| `key` | `frame_id`, `key`, optional `modifiers` | One key or shortcut with balanced releases |
| `type_text` | `frame_id`, `text` | One line of Unicode via the paired host, up to 4096 UTF-8 bytes |
| `release` | None | Ends this grant |

Coordinates are pixels in the returned JPEG measured from its upper left. Wheel movement is positive down and right. Each input uses the latest frame ID once, within 60 seconds, and normally returns a new image. The ID prevents accidental replay. It does not guarantee the UI has stayed still. Inspect each result, wait for slow screens and request a fresh screenshot after an uncertain outcome. Never repeat an input blindly.

### Windows text entry

The Mac setting **Controls → Input & Keys → Paste long text via clipboard** is off by default. It also applies to voice dictation. For 12 or more Unicode scalars, an enabled controller tries to paste once with Ctrl+V. Enable it only for applications where Ctrl+V means paste. Clipboard history and other sync tools may keep a copy. Turn it off before entering sensitive text.

FastDesk reads the remote clipboard over the existing authenticated connection. It requires stable text of at most 256 KiB, checks the temporary text before pasting, and checks again before attempting to restore the previous text. The MCP client receives a status message and a screenshot, never the previous clipboard value as a tool result. Windows may expose just the text of a rich clipboard item. Formatting and other native representations cannot be restored this way. Restoration is best effort because an interruption or a concurrent copy can happen between checks.

If the clipboard is unavailable, unsupported, empty, paused or changing, FastDesk uses direct input. It never types a second copy after attempting Ctrl+V. Direct input sends one Unicode scalar at a time and waits for each acknowledgement. Long fields can take several seconds. Prefer shorter segments on high-latency connections and inspect the field after each one. The host acknowledges dispatch, so compare the visible result with the intended text before sending or submitting it. If interrupted, check how much appeared before entering any remaining text.

The interface does not expose the local Mac, a device picker, stored credentials, file transfer, a shell or unattended access. The remote GUI itself can still perform consequential actions. This integration requires a client that calls MCP tools and uses image results.
