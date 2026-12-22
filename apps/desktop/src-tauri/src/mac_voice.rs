use super::*;
use fastdesk_core_proto::control::CoreInputEvent as Input;
use std::ffi::{c_char, c_void, CStr};
use tokio::sync::mpsc;

type VoiceSink = extern "C" fn(u64, *const c_char);
extern "C" {
    fn fastdesk_prepare_cloud_voice();
    fn fastdesk_voice_control(
        token: u64,
        operation: i32,
        callback: VoiceSink,
        frame: extern "C" fn(u64) -> *mut c_void,
    );
}

pub(super) fn prepare() {
    unsafe { fastdesk_prepare_cloud_voice() };
}

static NEXT: AtomicU64 = AtomicU64::new(1);
struct Sink {
    token: u64,
    events: mpsc::Sender<(u64, Value)>,
    app: AppHandle,
    core: std::sync::Weak<ActiveCoreSession>,
}
static SINK: Mutex<Option<Sink>> = Mutex::new(None);

extern "C" fn copy_frame(token: u64) -> *mut c_void {
    let get = || {
        let (app, core) = {
            let slot = SINK.try_lock().ok()?;
            let sink = slot.as_ref().filter(|s| s.token == token)?;
            (sink.app.clone(), sink.core.upgrade()?)
        };
        let state = app.state::<AppState>();
        // Called on the main thread: never wait on a stream operation.
        let meta = state.meta.try_lock().ok()?;
        if !Arc::ptr_eq(meta.as_ref()?.core.as_ref()?, &core)
            || core.voice.token.load(Ordering::Acquire) != token
            || core.stop.load(Ordering::Acquire)
            || core.reconnecting.load(Ordering::Acquire)
        {
            return None;
        }
        drop(meta);
        let stream = state.stream.try_lock().ok()?;
        Some(stream.as_ref()?.copy_voice_frame())
    };
    get().unwrap_or(std::ptr::null_mut())
}

#[derive(Default)]
pub(super) struct VoiceGuard {
    token: AtomicU64,
    normal: AtomicBool,
    utterance: AtomicU64,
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
    let Some(sink) = slot.as_ref() else {
        return;
    };
    if sink.token != token {
        return;
    }
    let bytes = unsafe { CStr::from_ptr(raw) }.to_bytes();
    let Some(core) = sink.core.upgrade() else {
        return;
    };
    if let Ok(event) = serde_json::from_slice::<Value>(bytes) {
        if event["op"] == "interrupt" {
            // Invalidate queued actions even when a previous insertion is
            // waiting for endpoint resolution.
            core.voice.utterance.fetch_add(1, Ordering::AcqRel);
            return;
        }
        let turn = core.voice.utterance.load(Ordering::Acquire);
        let _ = sink.events.try_send((turn, event));
    }
}

pub(super) fn allowed(state: &AppState, core: &Arc<ActiveCoreSession>) -> bool {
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
        "target" => {
            let x = i16::try_from(event["x"].as_u64()?).ok()?;
            let y = i16::try_from(event["y"].as_u64()?).ok()?;
            if x > 10000 || y > 10000 {
                return None;
            }
            let mut batch = vec![Input::MouseMoveAbs {
                x,
                y,
                ref_w: 10000,
                ref_h: 10000,
            }];
            let count = event["count"].as_u64()?;
            if count > 2 {
                return None;
            }
            for _ in 0..count {
                batch.extend([true, false].map(|down| Input::MouseButton { button: 1, down }));
            }
            batch
        }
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
    turn: u64,
    text: &str,
) -> Result<(), String> {
    insert_checked(state, core, text, || {
        core.voice.token.load(Ordering::Acquire) == token
            && core.voice.utterance.load(Ordering::Acquire) == turn
    })
    .await
    .map(|_| ())
}

pub(super) async fn insert_checked(
    state: &AppState,
    core: &Arc<ActiveCoreSession>,
    text: &str,
    current: impl Fn() -> bool,
) -> Result<&'static str, String> {
    if text.is_empty()
        || text.len() > 4096
        || text
            .chars()
            .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
    {
        return Err("Invalid dictation".into());
    }
    let (media, sidecar, host_os) = state
        .meta
        .lock()
        .ok()
        .and_then(|s| {
            s.as_ref()
                .filter(|m| m.core.as_ref().is_some_and(|c| Arc::ptr_eq(c, core)))
                .map(|m| {
                    (
                        m.remote_media_port,
                        m.remote_sidecar_port,
                        m.current_config.host_os,
                    )
                })
        })
        .ok_or("Disconnected")?;
    // Bind Unicode insertion to the same authenticated endpoint as pointer input.
    let (ip, port, _, _, bridge) =
        resolve_peer_endpoint(state, &core.host_ep_id, media, sidecar).await?;
    let bridge = bridge.ok_or("Remote session ended")?;
    if !allowed(state, core) {
        return Err("Remote session ended".into());
    }
    if host_os == OsKind::Windows {
        if let Some(receipt) = mac_paste::try_paste(core, &ip, port, bridge.clone(), text, || {
            current() && allowed(state, core)
        })
        .await?
        {
            return Ok(receipt);
        }
    }
    // An utterance can be interrupted while the sidecar is acknowledging
    // an earlier character. Never dispatch the remainder to a new focus.
    sidecar_client::insert_text(&ip, port, text, host_os == OsKind::Windows, || {
        current() && allowed(state, core)
    })
    .await?;
    Ok("Direct text input sent.")
}

pub(super) fn control(app: AppHandle, state: &AppState, operation: &str) -> Result<(), String> {
    let core = state
        .meta
        .lock()
        .ok()
        .and_then(|s| s.as_ref()?.core.clone())
        .ok_or("No Core stream")?;
    if operation == "stop" {
        let token = core.voice.token.swap(0, Ordering::AcqRel);
        if token != 0 {
            unsafe { fastdesk_voice_control(token, 0, receive, copy_frame) };
        }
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
        "cloud-zh-CN" => 7,
        "cloud-en-US" => 8,
        _ => return Err("Unknown voice control".into()),
    };
    if (3..=6).contains(&op) {
        let token = core.voice.token.load(Ordering::Acquire);
        if token != 0 {
            unsafe { fastdesk_voice_control(token, op, receive, copy_frame) };
        }
        return Ok(());
    }
    core.agent.interrupt();
    let token = NEXT.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::channel(32);
    {
        let mut slot = SINK.lock().map_err(|e| e.to_string())?;
        if slot.is_some() {
            return Err("Voice busy".into());
        }
        *slot = Some(Sink {
            token,
            events: tx,
            app: app.clone(),
            core: Arc::downgrade(&core),
        });
    }
    core.voice.token.store(token, Ordering::Release);
    unsafe { fastdesk_voice_control(token, op, receive, copy_frame) };
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let mut failed = false;
        while core.voice.token.load(Ordering::Acquire) == token && allowed(&state, &core) {
            let Ok(event) = tokio::time::timeout(Duration::from_millis(100), rx.recv()).await
            else {
                continue;
            };
            let Some((turn, event)) = event else { break };
            if turn != core.voice.utterance.load(Ordering::Acquire) {
                continue;
            }
            if core.voice.token.load(Ordering::Acquire) != token || !allowed(&state, &core) {
                break;
            }
            let result = match event["op"].as_str() {
                Some("controls") => {
                    let _ = app.emit_to("orb", "fastdesk-voice", json!({"controls":true}));
                    break;
                }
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
                    tokio::time::timeout(
                        mac_agent::TEXT_TIMEOUT,
                        insert(&state, &core, token, turn, text),
                    )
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
        unsafe { fastdesk_voice_control(token, 0, receive, copy_frame) };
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
    fn visual_targets_use_normalized_remote_coordinates() {
        let batch = input(&json!({"op":"target","x":7500,"y":1000,"count":1})).unwrap();
        assert!(matches!(
            batch[..],
            [
                Input::MouseMoveAbs {
                    x: 7500,
                    y: 1000,
                    ref_w: 10000,
                    ref_h: 10000
                },
                Input::MouseButton { down: true, .. },
                Input::MouseButton { down: false, .. }
            ]
        ));
        for x in [-1, 10001] {
            assert!(input(&json!({"op":"target","x":x,"y":1000,"count":1})).is_none());
        }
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
