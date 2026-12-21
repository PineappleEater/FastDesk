//! Optional clipboard input for Windows Core connections. Nothing from the
//! previous clipboard is passed to the webview, voice model or MCP client.
use super::*;
use fastdesk_clipboard::{ClipboardPayload, ClipboardRaw, CLIP_KIND_TEXT};
use fastdesk_core_proto::control::CoreInputEvent as Input;
use tokio::sync::oneshot;

const SETTING: &str = "windows-text-paste";
const MIN_CHARS: usize = 12;
const BACKUP_BYTES: usize = 256 * 1024;

pub(super) fn preference(change: Option<bool>) -> Result<bool, String> {
    let file = workspace_config_path().with_file_name(SETTING);
    if let Some(enable) = change {
        fs::write(&file, if enable { "on" } else { "off" })
            .map_err(|_| "Could not save text input preference")?;
    }
    Ok(fs::read_to_string(file).is_ok_and(|v| v.trim() == "on"))
}

fn plain(data: ClipboardPayload) -> Option<ClipboardRaw> {
    if data.kind != "text" || data.png_base64.is_some() {
        return None;
    }
    let text = data.text.as_deref()?;
    if text.is_empty() || text.contains('\0') || text.len() > BACKUP_BYTES {
        return None;
    }
    let raw = ClipboardRaw::from_payload(&data).ok()?;
    (raw.sha256_hex == data.sha256).then_some(raw)
}

struct Remote {
    sync: Arc<CoreClipboardSync>,
    ip: String,
    port: u16,
    _bridge: Arc<TunnelBridge>,
}

trait Clipboard {
    async fn read(&self) -> Option<ClipboardRaw>;
    async fn write(&self, data: &ClipboardRaw) -> bool;
}

impl Clipboard for Remote {
    async fn read(&self) -> Option<ClipboardRaw> {
        sidecar_client::remote_text(&self.ip, self.port)
            .await
            .and_then(plain)
    }

    async fn write(&self, data: &ClipboardRaw) -> bool {
        // The native channel suppresses clipboard echoes on the host. Using
        // this path also avoids creating entries in the Mac history.
        self.sync
            .client
            .send_clipboard_raw(
                data.kind,
                data.sha256,
                bytes::Bytes::copy_from_slice(&data.bytes),
                Some(Duration::from_millis(900)),
            )
            .await
            .unwrap_or(false)
    }
}

#[derive(PartialEq, Debug)]
enum Outcome {
    Unavailable,
    Restored,
    Unchanged,
    Replaced,
    Unverified,
}

// A separate task owns the backup and the clipboard synchronizer lock.
// Dropping the input future closes done, which also triggers cleanup.
// Only the live session can send Ctrl+V.
async fn transaction(
    remote: &impl Clipboard,
    text: ClipboardRaw,
    ready: oneshot::Sender<()>,
    done: oneshot::Receiver<()>,
) -> Outcome {
    let Some(before) = remote.read().await else {
        return Outcome::Unavailable;
    };
    if ready.is_closed() {
        return Outcome::Unavailable;
    }
    if before.sha256 == text.sha256 {
        if ready.send(()).is_ok() {
            let _ = done.await;
        }
        return Outcome::Unchanged;
    }
    // Confirm the value is stable before overwriting it. The existing
    // Windows host exposes a text representation, not a native change ID.
    if !remote
        .read()
        .await
        .is_some_and(|v| v.sha256 == before.sha256)
        || ready.is_closed()
    {
        return Outcome::Unavailable;
    }
    let ack = remote.write(&text).await;
    let staged = remote.read().await.is_some_and(|v| v.sha256 == text.sha256);
    if ack && staged && ready.send(()).is_ok() {
        let _ = done.await;
        // Sending a keystroke is faster than a Windows app reading the clipboard.
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    // No retry on a mismatch: the user may have copied something new.
    match remote.read().await {
        Some(now) if now.sha256 == text.sha256 => {
            if remote.write(&before).await
                && remote
                    .read()
                    .await
                    .is_some_and(|v| v.sha256 == before.sha256)
            {
                Outcome::Restored
            } else {
                Outcome::Unverified
            }
        }
        Some(now) if now.sha256 == before.sha256 => Outcome::Unchanged,
        Some(_) => Outcome::Replaced,
        None => Outcome::Unverified,
    }
}

fn chord() -> [Input; 4] {
    let key = |vk, scancode, down, mods| Input::Key {
        vk,
        scancode,
        down,
        mods,
    };
    [
        key(0xA2, 0x1D, true, 2),
        key(0x56, 0x2F, true, 2),
        key(0x56, 0x2F, false, 2),
        key(0xA2, 0x1D, false, 0),
    ]
}

pub(super) async fn try_paste(
    core: &Arc<ActiveCoreSession>,
    ip: &str,
    port: u16,
    bridge: Arc<TunnelBridge>,
    text: &str,
    current: impl Fn() -> bool,
) -> Result<Option<&'static str>, String> {
    let Some(sync) = core.clipboard.clone() else {
        return Ok(None);
    };
    if text.chars().take(MIN_CHARS).count() < MIN_CHARS
        || !core.client.supports_clipboard
        || sync.paused.load(Ordering::Acquire)
        || !preference(None).unwrap_or(false)
        || !current()
    {
        return Ok(None);
    }
    let data = ClipboardRaw::from_parts(CLIP_KIND_TEXT, text.as_bytes().to_vec(), None)?;
    let remote = Remote {
        sync: sync.clone(),
        ip: ip.into(),
        port,
        _bridge: bridge,
    };
    let (ready, staged) = oneshot::channel();
    let (finish, done) = oneshot::channel();
    let job = tokio::spawn(async move {
        let _guard = remote.sync.sync_lock.lock().await;
        if remote.sync.paused.load(Ordering::Acquire) || ready.is_closed() {
            return Outcome::Unavailable;
        }
        transaction(&remote, data, ready, done).await
    });
    let sent = if staged.await.is_ok() && current() && !sync.paused.load(Ordering::Acquire) {
        let dispatch = core.client.send_input_batch(&chord()).await;
        let deadline = Instant::now() + Duration::from_millis(650);
        while core.client.unacked_input_count() > 0 && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        Some(dispatch)
    } else {
        None
    };
    drop(finish);
    let outcome = job
        .await
        .map_err(|_| "Remote clipboard cleanup interrupted")?;
    if let Some(result) = sent {
        result.map_err(|_| "Paste status unknown")?;
        return Ok(Some(match outcome {
            Outcome::Restored => "Paste sent. Previous clipboard text restored.",
            Outcome::Unchanged => "Paste sent. Clipboard text unchanged.",
            Outcome::Replaced => "Paste sent. Newer clipboard content left untouched.",
            _ => "Paste sent. Could not verify clipboard restoration.",
        }));
    }
    // Fallback is permitted only before an input attempt.
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(s: &str) -> ClipboardRaw {
        ClipboardRaw::from_parts(CLIP_KIND_TEXT, s.as_bytes().to_vec(), None).unwrap()
    }

    struct Fake(Mutex<Option<ClipboardRaw>>, bool);
    impl Clipboard for Fake {
        async fn read(&self) -> Option<ClipboardRaw> {
            self.0.lock().unwrap().clone()
        }
        async fn write(&self, raw: &ClipboardRaw) -> bool {
            *self.0.lock().unwrap() = Some(raw.clone());
            self.1
        }
    }

    #[test]
    fn only_intact_text_is_eligible() {
        let mut payload = raw("original").to_payload().unwrap();
        assert!(plain(payload.clone()).is_some());
        payload.text = Some("changed".into());
        assert!(plain(payload.clone()).is_none());
        payload.kind = "image".into();
        assert!(plain(payload).is_none());
        assert!(matches!(
            chord(),
            [
                Input::Key {
                    vk: 162,
                    down: true,
                    ..
                },
                Input::Key {
                    vk: 86,
                    down: true,
                    ..
                },
                Input::Key {
                    vk: 86,
                    down: false,
                    ..
                },
                Input::Key {
                    vk: 162,
                    down: false,
                    mods: 0,
                    ..
                }
            ]
        ));
    }

    #[tokio::test]
    async fn cancelled_or_completed_paste_restores_only_our_value() {
        for replace in [false, true] {
            let clip = Arc::new(Fake(Mutex::new(Some(raw("old"))), true));
            let (ready, staged) = oneshot::channel();
            let (finish, done) = oneshot::channel();
            let worker = clip.clone();
            let job =
                tokio::spawn(
                    async move { transaction(&*worker, raw("temporary"), ready, done).await },
                );
            staged.await.unwrap();
            assert_eq!(clip.read().await.unwrap().bytes, b"temporary");
            if replace {
                clip.write(&raw("new")).await;
            }
            drop(finish);
            let outcome = job.await.unwrap();
            assert_eq!(
                outcome,
                if replace {
                    Outcome::Replaced
                } else {
                    Outcome::Restored
                }
            );
            assert_eq!(
                clip.read().await.unwrap().bytes,
                if replace { b"new" } else { b"old" }
            );
        }
    }

    #[tokio::test]
    async fn no_paste_after_failed_ack_or_unavailable_backup() {
        for before in [None, Some(raw("original"))] {
            let clip = Fake(Mutex::new(before.clone()), false);
            let (ready, staged) = oneshot::channel();
            let (_finish, done) = oneshot::channel();
            transaction(&clip, raw("temporary"), ready, done).await;
            assert!(staged.await.is_err());
            assert_eq!(clip.read().await.map(|v| v.bytes), before.map(|v| v.bytes));
        }
    }
}
