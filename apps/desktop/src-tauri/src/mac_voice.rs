use super::*;
use fastdesk_core_proto::control::CoreInputEvent as Input;
use std::ffi::{c_char, CStr};
use tokio::sync::mpsc;

type VoiceSink = extern "C" fn(u64, *const c_char);
extern "C" {
    fn fastdesk_voice_control(token: u64, operation: i32, callback: VoiceSink);
}

static NEXT: AtomicU64 = AtomicU64::new(1);
static SINK: Mutex<Option<(u64, mpsc::Sender<Value>)>> = Mutex::new(None);

#[derive(Default)]
pub(super) struct VoiceGuard {
    token: AtomicU64,
    normal: AtomicBool,
}

impl VoiceGuard {
    pub fn active(&self) -> bool {
        self.token.load(Ordering::Acquire) != 0
    }

    pub fn cancel(&self) {
        self.token.store(0, Ordering::Release);
    }

    pub fn set_normal(&self, normal: bool) {
        self.normal.store(normal, Ordering::Release);
        if !normal {
            self.cancel();
        }
    }

    pub fn manual(&self, ev: &Input) {
        if self.active() && !matches!(ev, Input::MouseMoveAbs { .. } | Input::MouseMoveRel { .. }) {
            self.cancel();
        }
    }
}

// The Swift caller owns the C string for exactly this callback. No transcript is logged.
extern "C" fn receive(token: u64, raw: *const c_char) {
    if raw.is_null() {
        return;
    }
    let Ok(slot) = SINK.lock() else { return };
    let Some((current, tx)) = slot.as_ref() else {
        return;
    };
    if *current != token {
        return;
    }
    let bytes = unsafe { CStr::from_ptr(raw) }.to_bytes();
    if let Ok(event) = serde_json::from_slice(bytes) {
        let _ = tx.try_send(event);
    }
}

fn allowed(state: &AppState, core: &Arc<ActiveCoreSession>) -> bool {
    if core.stop.load(Ordering::Acquire)
        || core.reconnecting.load(Ordering::Acquire)
        || !core.voice.normal.load(Ordering::Acquire)
    {
        return false;
    }
    let same = state.meta.lock().ok().is_some_and(|slot| {
        slot.as_ref()
            .and_then(|m| m.core.as_ref())
            .is_some_and(|c| Arc::ptr_eq(c, core))
    });
    same && state.stream.lock().ok().is_some_and(|slot| {
        slot.as_ref().is_some_and(|h| {
            let tel = h.telemetry();
            tel.active && !tel.read_only && !tel.mini_mode
        })
    })
}

fn input(event: &Value) -> Option<Vec<Input>> {
    let events = match event["op"].as_str()? {
        "scroll" => vec![Input::MouseScroll {
            vertical: i16::try_from(event["delta"].as_i64()?).ok()?,
            horizontal: 0,
        }],
        "move" => vec![Input::MouseMoveRel {
            dx: i16::try_from(event["dx"].as_i64()?).ok()?,
            dy: i16::try_from(event["dy"].as_i64()?).ok()?,
        }],
        "click" => {
            let button = match event["button"].as_u64()? {
                1 => 1,
                3 => 3,
                _ => return None,
            };
            let count = event["count"].as_u64()?.clamp(1, 2);
            (0..count)
                .flat_map(|_| [true, false].map(|down| Input::MouseButton { button, down }))
                .collect()
        }
        "enter" => [true, false]
            .map(|down| Input::Key {
                vk: 0x0d,
                scancode: 0x1c,
                down,
                mods: 0,
            })
            .to_vec(),
        _ => return None,
    };
    Some(events)
}

async fn insert(
    state: &AppState,
    core: &Arc<ActiveCoreSession>,
    token: u64,
    text: &str,
) -> Result<(), String> {
    if text.is_empty()
        || text.len() > 4096
        || text
            .chars()
            .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
    {
        return Err("Invalid dictation".into());
    }
    let (media, sidecar) = state
        .meta
        .lock()
        .ok()
        .and_then(|s| {
            s.as_ref()
                .map(|m| (m.remote_media_port, m.remote_sidecar_port))
        })
        .ok_or("Disconnected")?;
    // Bind Unicode insertion to the same authenticated endpoint as pointer input.
    let (ip, port, _, _, bridge) =
        resolve_peer_endpoint(state, &core.host_ep_id, media, sidecar).await?;
    if bridge.is_none()
        || core.voice.token.load(Ordering::Acquire) != token
        || !allowed(state, core)
    {
        return Err("Voice session ended".into());
    }
    sidecar_client::insert_text(&ip, port, text).await
}

pub(super) fn control(app: AppHandle, state: &AppState, operation: &str) -> Result<(), String> {
    let core = state
        .meta
        .lock()
        .ok()
        .and_then(|s| s.as_ref()?.core.clone())
        .ok_or("No Core stream")?;
    if operation == "stop" {
        core.voice.cancel();
        return Ok(());
    }
    if !allowed(state, &core) {
        return Err("Voice unavailable".into());
    }
    let op = match operation {
        "zh-CN" => 1,
        "en-US" => 2,
        "confirm" => 3,
        "cancel" => 4,
        "access" => 5,
        "returnPolicy" => 6,
        _ => return Err("Unknown voice control".into()),
    };
    if op > 2 {
        let token = core.voice.token.load(Ordering::Acquire);
        if token != 0 {
            unsafe { fastdesk_voice_control(token, op, receive) };
        }
        return Ok(());
    }
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::channel(32);
    {
        let mut slot = SINK.lock().map_err(|e| e.to_string())?;
        if slot.is_some() {
            return Err("Voice busy".into());
        }
        *slot = Some((token, tx));
    }
    core.voice.token.store(token, Ordering::Release);
    unsafe { fastdesk_voice_control(token, op, receive) };
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let mut failed = false;
        while core.voice.token.load(Ordering::Acquire) == token && allowed(&state, &core) {
            let Ok(event) = tokio::time::timeout(Duration::from_millis(100), rx.recv()).await
            else {
                continue;
            };
            let Some(event) = event else { break };
            if core.voice.token.load(Ordering::Acquire) != token || !allowed(&state, &core) {
                break;
            }
            let result = match event["op"].as_str() {
                Some("status") => {
                    if event["visible"] != true {
                        break;
                    }
                    let _ = app.emit_to("orb", "fastdesk-voice", &event);
                    if event["failed"] == true {
                        failed = true;
                        break;
                    }
                    continue;
                }
                Some("insert") => {
                    let text = event["text"].as_str().unwrap_or_default();
                    tokio::time::timeout(Duration::from_secs(5), insert(&state, &core, token, text))
                        .await
                        .unwrap_or_else(|_| Err("Voice input timed out".into()))
                }
                _ => {
                    let Some(batch) = input(&event) else { continue };
                    core.client.send_input_batch(&batch).await
                }
            };
            if result.is_err() {
                let _ = app.emit_to("orb", "fastdesk-voice", json!({"failed":true}));
                failed = true;
                break;
            }
        }
        core.voice.cancel();
        unsafe { fastdesk_voice_control(token, 0, receive) };
        if !failed {
            let _ = app.emit_to("orb", "fastdesk-voice", json!({"visible":false}));
        }
        if let Ok(mut slot) = SINK.lock() {
            *slot = None;
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_return_builds_a_key_pair() {
        for op in ["insert", "status", "send", "confirm"] {
            assert!(input(&json!({"op":op, "text":"send"})).is_none());
        }
        let events = input(&json!({"op":"enter"})).unwrap();
        assert!(matches!(
            events[..],
            [
                Input::Key {
                    vk: 13,
                    down: true,
                    ..
                },
                Input::Key {
                    vk: 13,
                    down: false,
                    ..
                }
            ]
        ));
        assert_eq!(
            input(&json!({"op":"click","count":2,"button":1}))
                .unwrap()
                .len(),
            4
        );
    }
    #[test]
    fn manual_input_and_lock_revoke_voice() {
        let voice = VoiceGuard::default();
        voice.token.store(1, Ordering::Release);
        voice.manual(&Input::MouseButton {
            button: 1,
            down: true,
        });
        assert!(!voice.active());
        voice.token.store(2, Ordering::Release);
        voice.set_normal(false);
        assert!(!voice.active());
    }
}
