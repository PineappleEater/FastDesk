# Cloud voice on Mac

Connect to a remote desktop in FastDesk Core mode with input enabled. Select the microphone in the session toolbar, then **Start cloud voice**. Wait for **Listening**. **On-device voice** remains available without cloud configuration.

Try “Click Settings”, “The one on the right”, “Move to Bluetooth”, “Scroll down”, “Stop”, or “Type hello”. For a field with a visible label, try “Enter Bluetooth in Search”. Say “Press Return” separately. Confirm with the checkmark, or cancel with the cross. The shield enables Full Access for this voice session and skips the Return prompt. Named sensitive buttons still require manual interaction. The microphone button stops listening.

For Windows, see the optional [clipboard setting for longer text](local-agent.md#windows-text-entry). Clipboard history may retain pasted text.

## Local setup

The controller needs access to OpenAI Realtime and a project with available API usage. API charges may apply. A Mac launched from a terminal can use its own `OPENAI_API_KEY`. For Finder launches, create a private `~/.config/fastdesk/voice-source.json` that refers to an existing private env file. The following example uses a placeholder path.

```json
{
  "file": "/absolute/path/to/an/existing/private.env",
  "variable": "OPENAI_API_KEY"
}
```

Both files must be regular files owned by the current user with no group or other permissions. Use mode 0600. The env file must contain a literal assignment for the specified name. FastDesk reads that entry without executing the file. The JSON reference takes priority. Keep both files out of the repository.

## What is shared

Selecting cloud voice opens a separate OpenAI Realtime connection. The Mac exchanges the local project key for a short-lived session credential. While listening, the Mac sends microphone audio to OpenAI, including ambient sounds. When speech is detected, it prepares one reduced image of the remote display. The image is sent when the utterance ends. It can include sensitive information visible on that display. The local desktop and toolbar are excluded. Avoid sharing sensitive windows. The Mac requests removal of the previous image from the conversation before sending another. Provider data policies still apply.

The model describes a visible target. The Mac checks the label on a fresh frame using Apple Vision before moving or clicking. Missing, ambiguous or protected targets can require manual input. Icons without labels can be difficult to locate. Unfinished actions are cancelled on new speech. Manual clicks, keyboard input, loss of focus, disconnection, protected desktops and prolonged inactivity end the session. Remote audio pauses while voice is active.
