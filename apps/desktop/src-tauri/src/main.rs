#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(any(target_os = "macos", target_os = "windows"))]
mod display_request;
#[cfg(target_os = "macos")]
mod mac_agent;
#[cfg(target_os = "macos")]
mod mac_paste;
#[cfg(target_os = "macos")]
mod mac_voice;
mod routing;
mod device_group_ui;
mod notice;
mod port_forward;
mod sidecar_client;
mod updater;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod video_queue;

use base64::Engine;
use fastdesk_moonlight_client::{
    cancel_session, clear_pinned_cert, fetch_server_info_with_https, generate_pin,
    is_cert_pin_mismatch, launch_desktop_session_with_https, pair_with_host_with_https,
    resume_or_launch_desktop_session_with_https, HostServerInfo,
};
use fastdesk_p2p::crypto::{
    assess_passphrase_strength, decrypt_meta, derive_workspace_keys, encrypt_meta,
    generate_hex_secret, generate_random_passphrase, PassphraseStrength, QrPairingPayload,
    RelayConfigPayload,
};
use fastdesk_p2p::rendezvous::verify_invite_and_quota_via;
use fastdesk_p2p::tunnel::{TunnelBridge, TunnelDialMode, TunnelPathStatus};
use fastdesk_p2p::{detect_local_media_status, P2pRuntime};
use fastdesk_proto::{
    builtin_relay_servers, normalize_relay_url, relay_display_name_from_url, DisplayMode,
    HiddenPeer, KeymapMode, KnownPeer, MouseMode, OsKind, PeerDevice, QualityPreset,
    RelayServerEntry, RelayServerStatus, RemoteDisplayInfo, RouteCandidate, RouteKind,
    StreamConfig, StreamTelemetry, WorkspaceConfig, DEFAULT_PUBLIC_RELAY_URL,
};
use fastdesk_transport::{
    discover_tailscale_peers, get_tailscale_relay_summary, inspect_live_tailscale_peer,
    merge_discovered_peers_with_relay_prefs, probe_fast_lan_candidate_verified, probe_host_media,
    probe_single_tailscale_peer, select_best_route_with_relay,
};
use serde::Serialize;
use serde_json::{json, Value};
use sidecar_client::ClipHistoryEntry;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Write as IoWrite};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};

#[cfg(target_os = "macos")]
use fastdesk_render_mac::{
    get_main_screen_pixels, probe_local_decoder_caps,
    send_special_combo as native_send_special_combo,
    set_nswindow_appearance as set_native_window_appearance, stop_moonlight_sync,
    MacAuxStreamHandle as NativeAuxStreamHandle, MacStreamHandle as NativeStreamHandle,
};

#[cfg(target_os = "windows")]
use fastdesk_render_win::{
    get_main_screen_pixels, probe_local_decoder_caps,
    send_special_combo as native_send_special_combo, set_native_window_appearance,
    stop_moonlight_sync, WinAuxStreamHandle as NativeAuxStreamHandle,
    WinStreamHandle as NativeStreamHandle,
};

#[cfg(any(target_os = "macos", target_os = "windows"))]
type PendingDisplayReply = (
    u32,
    u32,
    u32,
    DisplayMode,
    Option<u32>,
    String,
    Vec<RemoteDisplayInfo>,
);

#[cfg(any(target_os = "macos", target_os = "windows"))]
#[derive(Default, Debug, Clone)]
struct CoreClipTrack {
    initial_synced: bool,
    last_local_seq: Option<u64>,
    last_synced_sha: Option<[u8; 32]>,
    last_written_sha: Option<[u8; 32]>,
    last_acked_sha: Option<[u8; 32]>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl CoreClipTrack {
    fn can_skip_poll(&self, cur_seq: Option<u64>) -> bool {
        self.initial_synced && cur_seq.is_some() && cur_seq == self.last_local_seq
    }

    fn should_skip_locked(&self, cur_seq: Option<u64>, force_if_unacked: bool) -> bool {
        if !self.initial_synced || cur_seq.is_none() || cur_seq != self.last_local_seq {
            return false;
        }
        let need_resend = force_if_unacked
            && self.last_synced_sha.is_some()
            && self.last_acked_sha != self.last_synced_sha;
        !need_resend
    }

    fn can_skip_flush(&self, cur_seq: Option<u64>) -> bool {
        self.initial_synced
            && cur_seq.is_some()
            && self.last_local_seq == cur_seq
            && self.last_synced_sha.is_some()
            && self.last_acked_sha == self.last_synced_sha
    }

    fn should_skip_local_payload(&mut self, sha: [u8; 32], force_if_unacked: bool) -> bool {
        if self.last_written_sha.is_some() && self.last_written_sha != Some(sha) {
            self.last_written_sha = None;
        }
        let is_echo = self.last_written_sha == Some(sha);
        let already_synced = is_echo || self.last_synced_sha == Some(sha);
        let already_acked = is_echo || self.last_acked_sha == Some(sha);
        already_synced && (!force_if_unacked || already_acked)
    }

    fn on_read_none(&mut self, cur_seq: Option<u64>) {
        if !self.initial_synced || cur_seq.is_none() || cur_seq != self.last_local_seq {
            self.last_written_sha = None;
            self.last_synced_sha = None;
            self.last_acked_sha = None;
        }
        self.initial_synced = true;
        self.last_local_seq = cur_seq;
    }

    fn on_local_sent(&mut self, sha: [u8; 32], post_seq: Option<u64>, acked: bool) {
        self.initial_synced = true;
        self.last_local_seq = post_seq;
        self.last_synced_sha = Some(sha);
        self.last_written_sha = None;
        self.last_acked_sha = acked.then_some(sha);
    }

    fn should_skip_remote_packet(&self, pkt_sha: [u8; 32], cur_seq: Option<u64>) -> bool {
        self.initial_synced
            && cur_seq.is_some()
            && self.last_local_seq == cur_seq
            && (self.last_synced_sha == Some(pkt_sha) || self.last_written_sha == Some(pkt_sha))
    }

    fn on_remote_written(&mut self, pkt_sha: [u8; 32], written_sha: [u8; 32], post_seq: Option<u64>) {
        self.initial_synced = true;
        self.last_local_seq = post_seq;
        self.last_synced_sha = Some(pkt_sha);
        self.last_written_sha = Some(written_sha);
        self.last_acked_sha = Some(pkt_sha);
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
struct CoreClipboardSync {
    app: AppHandle,
    client: Arc<fastdesk_core_proto::session::CoreClientSession>,
    paused: Arc<AtomicBool>,
    history: Arc<Mutex<Vec<ClipHistoryEntry>>>,
    sync_lock: tokio::sync::Mutex<()>,
    state: Mutex<CoreClipTrack>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl CoreClipboardSync {
    fn new(
        app: AppHandle,
        client: Arc<fastdesk_core_proto::session::CoreClientSession>,
        paused: Arc<AtomicBool>,
        history: Arc<Mutex<Vec<ClipHistoryEntry>>>,
    ) -> Self {
        let seq = fastdesk_clipboard::clipboard_change_seq();
        Self {
            app,
            client,
            paused,
            history,
            sync_lock: tokio::sync::Mutex::new(()),
            state: Mutex::new(CoreClipTrack {
                initial_synced: false,
                last_local_seq: seq,
                ..Default::default()
            }),
        }
    }

    async fn sync_local_if_changed(
        &self,
        wait_ack: Option<Duration>,
        force_if_unacked: bool,
    ) {
        if self.paused.load(Ordering::Relaxed) || !self.client.supports_clipboard {
            return;
        }
        let cur_seq = fastdesk_clipboard::clipboard_change_seq();
        if !force_if_unacked {
            if let Ok(st) = self.state.lock() {
                if st.can_skip_poll(cur_seq) {
                    return;
                }
            }
        }
        let _guard = if force_if_unacked {
            match tokio::time::timeout(Duration::from_millis(360), self.sync_lock.lock()).await {
                Ok(g) => g,
                Err(_) => return,
            }
        } else {
            self.sync_lock.lock().await
        };

        let cur_seq_locked = fastdesk_clipboard::clipboard_change_seq();
        if let Ok(st) = self.state.lock() {
            if st.should_skip_locked(cur_seq_locked, force_if_unacked) {
                return;
            }
        }

        let raw_opt = tauri::async_runtime::spawn_blocking(fastdesk_clipboard::read_clipboard_raw)
            .await
            .ok()
            .flatten();
        let Some(raw) = raw_opt else {
            if let Ok(mut st) = self.state.lock() {
                let post_seq = cur_seq_locked.or_else(fastdesk_clipboard::clipboard_change_seq);
                st.on_read_none(post_seq);
            }
            return;
        };

        let skip_send = self
            .state
            .lock()
            .map(|mut st| {
                let skip = st.should_skip_local_payload(raw.sha256, force_if_unacked);
                if skip {
                    st.initial_synced = true;
                    st.last_local_seq = raw.change_seq.or(cur_seq_locked);
                }
                skip
            })
            .unwrap_or(false);
        if skip_send {
            return;
        }

        let payload_hist = raw.to_payload();
        match self
            .client
            .send_clipboard_raw(
                raw.kind,
                raw.sha256,
                bytes::Bytes::from(raw.bytes),
                wait_ack,
            )
            .await
        {
            Ok(acked) => {
                if let Ok(mut st) = self.state.lock() {
                    let post_seq = fastdesk_clipboard::clipboard_change_seq()
                        .or(raw.change_seq)
                        .or(cur_seq_locked);
                    st.on_local_sent(raw.sha256, post_seq, acked);
                }
                if let Some(ref p) = payload_hist {
                    if sidecar_client::record_clip_history(&self.history, "local->remote", p) {
                        let _ = self.app.emit("fastdesk-clipboard-updated", ());
                    }
                }
            }
            Err(e) => {
                eprintln!("[FastDesk Core] send_clipboard_raw failed: {e}");
            }
        }
    }

    async fn flush_before_paste(&self) {
        if self.paused.load(Ordering::Relaxed) || !self.client.supports_clipboard {
            return;
        }
        let cur_seq = fastdesk_clipboard::clipboard_change_seq();
        if let Ok(st) = self.state.lock() {
            if st.can_skip_flush(cur_seq) {
                return;
            }
        }
        self.sync_local_if_changed(Some(Duration::from_millis(350)), true)
            .await;
    }

    async fn apply_remote_packet(&self, pkt: fastdesk_core_proto::wire::CoreClipboardPacket) {
        if self.paused.load(Ordering::Relaxed) || !self.client.supports_clipboard {
            return;
        }
        let _guard = self.sync_lock.lock().await;
        let cur_seq = fastdesk_clipboard::clipboard_change_seq();
        if let Ok(st) = self.state.lock() {
            if st.should_skip_remote_packet(pkt.sha256, cur_seq) {
                return;
            }
        }
        let kind = pkt.kind;
        let data_vec = pkt.data.to_vec();
        let data_for_hist = data_vec.clone();
        let receipt_res = tauri::async_runtime::spawn_blocking(move || {
            fastdesk_clipboard::write_clipboard_raw(kind, &data_vec)
        })
        .await
        .unwrap_or_else(|e| Err(format!("clipboard write join: {e}")));
        match receipt_res {
            Ok(receipt) => {
                if let Ok(mut st) = self.state.lock() {
                    let post_seq = receipt
                        .change_seq
                        .or_else(fastdesk_clipboard::clipboard_change_seq);
                    st.on_remote_written(pkt.sha256, receipt.sha256_bytes, post_seq);
                }
                if let Ok(raw_hist) =
                    fastdesk_clipboard::ClipboardRaw::from_parts(kind, data_for_hist, None)
                {
                    if let Some(p) = raw_hist.to_payload() {
                        if sidecar_client::record_clip_history(&self.history, "remote->local", &p) {
                            let _ = self.app.emit("fastdesk-clipboard-updated", ());
                        }
                    }
                }
                let _ = self
                    .client
                    .send_control(fastdesk_core_proto::control::ControlMessage::ClipboardAck {
                        sha256: hex::encode(pkt.sha256),
                    })
                    .await;
            }
            Err(e) => {
                eprintln!("[FastDesk Core] apply_remote_packet write failed: {e}");
            }
        }
    }

    async fn push_explicit(
        &self,
        payload: &fastdesk_clipboard::ClipboardPayload,
    ) -> Result<(), String> {
        if !self.client.supports_clipboard {
            return Err("对端主机暂不支持原生剪贴板通道".into());
        }
        let raw = fastdesk_clipboard::ClipboardRaw::from_payload(payload)?;
        let _guard = self.sync_lock.lock().await;
        let acked = self
            .client
            .send_clipboard_raw(
                raw.kind,
                raw.sha256,
                bytes::Bytes::from(raw.bytes),
                Some(Duration::from_millis(400)),
            )
            .await?;
        if let Ok(mut st) = self.state.lock() {
            let post_seq = fastdesk_clipboard::clipboard_change_seq();
            st.on_local_sent(raw.sha256, post_seq, acked);
        }
        Ok(())
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn is_paste_key_down(ev: &fastdesk_core_proto::control::CoreInputEvent) -> bool {
    match *ev {
        fastdesk_core_proto::control::CoreInputEvent::Key { vk, down, mods, .. } => {
            down && ((vk == 0x56 && (mods & 0x0A) != 0) || (vk == 0x2D && (mods & 0x01) != 0))
        }
        _ => false,
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn is_copy_key_down(ev: &fastdesk_core_proto::control::CoreInputEvent) -> bool {
    match *ev {
        fastdesk_core_proto::control::CoreInputEvent::Key { vk, down, mods, .. } => {
            down
                && (((vk == 0x43 || vk == 0x58) && (mods & 0x0A) != 0)
                    || (vk == 0x2D && (mods & 0x02) != 0))
        }
        _ => false,
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn spawn_post_copy_hints(
    client: Arc<fastdesk_core_proto::session::CoreClientSession>,
    stop: Arc<AtomicBool>,
) {
    if !client.supports_clipboard {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(45)).await;
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let _ = client
            .send_control(
                fastdesk_core_proto::control::ControlMessage::ClipboardSyncHint {
                    reason: "post_copy_45ms".into(),
                },
            )
            .await;
        tokio::time::sleep(Duration::from_millis(115)).await;
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let _ = client
            .send_control(
                fastdesk_core_proto::control::ControlMessage::ClipboardSyncHint {
                    reason: "post_copy_160ms".into(),
                },
            )
            .await;
    });
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn spawn_core_input_pump(
    mut input_rx: tokio::sync::mpsc::UnboundedReceiver<fastdesk_core_proto::control::CoreInputEvent>,
    stop: Arc<AtomicBool>,
    client: Arc<fastdesk_core_proto::session::CoreClientSession>,
    clip_sync: Option<Arc<CoreClipboardSync>>,
    hint_client: Option<Arc<fastdesk_core_proto::session::CoreClientSession>>,
) {
    use fastdesk_core_proto::control::CoreInputEvent;
    use fastdesk_core_proto::input_queue::coalesce_input_slice;
    tauri::async_runtime::spawn(async move {
        let mut raw_batch: Vec<CoreInputEvent> = Vec::with_capacity(128);
        while let Some(first) = input_rx.recv().await {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            raw_batch.clear();
            raw_batch.push(first);
            while raw_batch.len() < 128 {
                let Ok(next) = input_rx.try_recv() else {
                    break;
                };
                raw_batch.push(next);
            }
            let batch = coalesce_input_slice(&raw_batch);
            let saw_copy = batch.iter().any(is_copy_key_down);
            if let (Some(ref clip), Some(paste_idx)) =
                (&clip_sync, batch.iter().position(is_paste_key_down))
            {
                if paste_idx > 0 {
                    let _ = client.send_input_batch(&batch[..paste_idx]).await;
                }
                clip.flush_before_paste().await;
                let _ = client.send_input_batch(&batch[paste_idx..]).await;
            } else {
                let _ = client.send_input_batch(&batch).await;
            }
            if saw_copy {
                if let Some(ref hc) = hint_client {
                    spawn_post_copy_hints(Arc::clone(hc), Arc::clone(&stop));
                }
            }
        }
    });
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
struct ActiveCoreSession {
    #[cfg(target_os = "macos")]
    voice: Arc<mac_voice::VoiceGuard>,
    #[cfg(target_os = "macos")]
    agent: Arc<mac_agent::Turn>,
    client: Arc<fastdesk_core_proto::session::CoreClientSession>,
    host_ep_id: String,
    owned_relay_ep: Mutex<Option<fastdesk_p2p::iroh::Endpoint>>,
    spec: Mutex<fastdesk_core_proto::control::StreamSpec>,
    fec_pinned: AtomicBool,
    displays: Mutex<Vec<RemoteDisplayInfo>>,
    active_display_id: Mutex<String>,
    stop: Arc<AtomicBool>,
    reconnecting: AtomicBool,
    video_queue_depth: video_queue::VideoQueueDepth<fastdesk_core_proto::wire::VideoFrame>,
    unlock_password: Mutex<Option<String>>,
    pending_unlock: Mutex<Option<tokio::sync::oneshot::Sender<(bool, String)>>>,
    pending_display: Mutex<Option<tokio::sync::oneshot::Sender<PendingDisplayReply>>>,
    clipboard: Option<Arc<CoreClipboardSync>>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl ActiveCoreSession {
    fn decode_queue_frames(&self) -> Option<usize> {
        if self.stop.load(Ordering::Relaxed) || self.reconnecting.load(Ordering::Acquire) {
            return None;
        }
        self.video_queue_depth.sample()
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
struct ActiveAuxDisplay {
    display_id: String,
    handle: NativeAuxStreamHandle,
    client: Arc<fastdesk_core_proto::session::CoreClientSession>,
    owned_relay_ep: Mutex<Option<fastdesk_p2p::iroh::Endpoint>>,
    stop: Arc<AtomicBool>,
}

struct ActiveSessionMeta {
    session_id: u64,
    peer_name: String,
    raw_target: String,
    host_ip: String,
    https_port: u16,
    sidecar_ip: String,
    sidecar_port: u16,
    remote_media_port: u16,
    remote_sidecar_port: u16,
    clip_stop: Arc<AtomicBool>,
    monitor_stop: Arc<AtomicBool>,
    last_privacy: bool,
    current_config: StreamConfig,
    link_mode: String,
    _relay_region: String,
    active_route_kind: RouteKind,
    active_route_label: String,
    active_rtt_ms: Option<u32>,
    active_relay_url: Option<String>,
    last_switch_at: Instant,
    manual_route_pinned: bool,
    _bridge: Option<Arc<TunnelBridge>>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    core: Option<Arc<ActiveCoreSession>>,
}

#[derive(Clone, Serialize)]
struct BetterRouteEvent {
    route_kind: RouteKind,
    route_label: String,
    link_mode: String,
    rtt_ms: Option<u32>,
    current_label: String,
    current_rtt_ms: Option<u32>,
    detail: String,
}

#[derive(Clone, Serialize)]
struct RouteSwitchedEvent {
    route_kind: RouteKind,
    route_label: String,
    link_mode: String,
    rtt_ms: Option<u32>,
    relay_url: Option<String>,
    bitrate_kbps: u32,
    auto_triggered: bool,
    seamless: bool,
}

#[derive(Debug, Clone, Serialize)]
struct StreamHealthEvent {
    status: String,
    attempt: u32,
    max_attempts: u32,
    message: String,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn emit_stream_health(
    app: &AppHandle,
    status: &str,
    attempt: u32,
    max_attempts: u32,
    message: impl Into<String>,
) {
    fastdesk_p2p::diag::note(&format!("client health {status} {attempt}/{max_attempts}"));
    let ev = StreamHealthEvent {
        status: status.to_string(),
        attempt,
        max_attempts,
        message: message.into(),
    };
    let _ = app.emit_to("orb", "fastdesk-stream-health", &ev);
    let _ = app.emit_to("main", "fastdesk-stream-health", &ev);
}

#[derive(Clone, Serialize)]
struct ConnectStepItem {
    idx: u8,
    label: String,
    state: String, // "pending" | "active" | "done" | "error"
    ms: Option<u64>,
    meta: String,
}

#[derive(Clone, Serialize)]
struct ConnectStageEvent {
    milestone: &'static str,
    session_seq: u64,
    stage: u8,
    status: String, // "running" | "done" | "error"
    percent: u8,
    elapsed_ms: u64,
    host_name: String,
    local_name: String,
    link_mode: String,
    rtt_ms: Option<u32>,
    protocol_line: String,
    steps: Vec<ConnectStepItem>,
}

static CONNECT_SEQ: AtomicU64 = AtomicU64::new(1);
static TMP_FILE_SEQ: AtomicU64 = AtomicU64::new(1);
static PEER_PROBE_TIMES: std::sync::OnceLock<Mutex<HashMap<String, Instant>>> =
    std::sync::OnceLock::new();

fn record_peer_probe_time(norm_name: &str) {
    if let Ok(mut map) = PEER_PROBE_TIMES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
    {
        map.insert(norm_name.to_string(), Instant::now());
    }
}

fn is_peer_probe_fresh(norm_name: &str, max_age: Duration) -> bool {
    PEER_PROBE_TIMES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .ok()
        .and_then(|m| m.get(norm_name).copied())
        .map(|t| t.elapsed() <= max_age)
        .unwrap_or(false)
}

fn invalidate_peer_probe_time(norm_name: &str) {
    if let Ok(mut map) = PEER_PROBE_TIMES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
    {
        map.remove(norm_name);
    }
}

fn is_loopback_target(raw: &str) -> bool {
    let clean = raw.trim().trim_matches(&['[', ']'][..]);
    if clean.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match clean.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => v4.is_loopback() || v4.is_unspecified(),
        Ok(IpAddr::V6(v6)) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6
                    .to_ipv4_mapped()
                    .map(|v4| v4.is_loopback() || v4.is_unspecified())
                    .unwrap_or(false)
        }
        Err(_) => false,
    }
}

fn apply_selected_route(dev: &mut PeerDevice, best: RouteCandidate) {
    if !best.target.is_empty() {
        dev.ip = best.target;
    }
    dev.link_mode = best.link_mode;
    dev.rtt_ms = best.rtt_ms;
    dev.transport_kind = match best.kind {
        RouteKind::Tailscale => "Tailscale".into(),
        RouteKind::LanDirect => "LAN".into(),
        RouteKind::P2pDirect => "P2P".into(),
        RouteKind::P2pRelay => "Relay".into(),
        RouteKind::Auto => dev.transport_kind.clone(),
    };
    if !best.relay_region.is_empty() {
        dev.relay_region = best.relay_region;
    }
    if best.relay_url.is_some() {
        dev.relay_url = best.relay_url;
    }
    if best.media_port > 0 {
        dev.media_port = best.media_port;
    }
    if best.sidecar_port > 0 {
        dev.sidecar_port = best.sidecar_port;
    }
}

fn relay_route_label_for_cfg(
    cfg: &WorkspaceConfig,
    kind: RouteKind,
    link_mode: &str,
    relay_url: Option<&str>,
    relay_region: &str,
) -> String {
    if kind == RouteKind::P2pRelay {
        if let Some(norm) = relay_url.map(normalize_relay_url).filter(|s| !s.is_empty()) {
            if let Some(entry) = cfg.find_relay_server(&norm) {
                return format!("中继 · {}", entry.label);
            }
            return format!("中继 · {}", relay_display_name_from_url(&norm));
        }
    }
    routing::route_label_for_kind(kind, link_mode, relay_region)
}

fn resolve_target_relay_for_peer(
    cfg: &WorkspaceConfig,
    peer_name: &str,
    peer_dev: Option<&PeerDevice>,
) -> Option<String> {
    if cfg.direct_only {
        return None;
    }
    let key = peer_name.trim().to_lowercase();
    if let Some(pref) = cfg
        .peer_relay_prefs
        .get(&key)
        .map(|u| normalize_relay_url(u))
        .filter(|u| !u.is_empty())
    {
        if cfg
            .enabled_relay_servers()
            .iter()
            .any(|e| normalize_relay_url(&e.url) == pref)
        {
            return Some(pref);
        }
    }
    if cfg.relay_selection_mode.eq_ignore_ascii_case("manual") {
        if let Some(sel) = cfg.primary_relay_url() {
            return Some(sel);
        }
    }
    if let Some(dev) = peer_dev {
        if let Some(best_relay) = dev
            .routes
            .iter()
            .filter(|r| r.kind == RouteKind::P2pRelay && r.available)
            .min_by_key(|r| fastdesk_transport::route_auto_score(r))
            .and_then(|r| r.relay_url.as_deref())
            .map(normalize_relay_url)
            .filter(|u| !u.is_empty())
        {
            return Some(best_relay);
        }
    }
    cfg.primary_relay_url()
}

struct AppState {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    stream: Mutex<Option<NativeStreamHandle>>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    aux_windows: Mutex<HashMap<String, ActiveAuxDisplay>>,
    session_op_lock: tauri::async_runtime::Mutex<()>,
    meta: Mutex<Option<ActiveSessionMeta>>,
    peer_links: Mutex<HashMap<String, (String, String)>>,
    peer_catalog: Mutex<HashMap<String, PeerDevice>>,
    workspace_cfg: Mutex<WorkspaceConfig>,
    p2p: tokio::sync::Mutex<Option<Arc<P2pRuntime>>>,
    theme_mode: Mutex<i32>,
    clip_paused: Arc<AtomicBool>,
    clip_history: Arc<Mutex<Vec<ClipHistoryEntry>>>,
    host_muted: Mutex<bool>,
    auto_lock_on_disconnect: Mutex<bool>,
    hide_local_cursor: Mutex<Option<bool>>,
    display_filter: Mutex<(i32, f32)>,
    port_forwards: port_forward::Forwards,
    local_sidecar: Mutex<Option<Child>>,
    #[cfg(target_os = "macos")]
    local_mac_host: Mutex<Option<Arc<fastdesk_host_mac::MacHostHandle>>>,
    #[cfg(target_os = "macos")]
    local_mac_core: Mutex<
        Option<Arc<fastdesk_core_proto::session::CoreHostServer<fastdesk_host_mac::MacCoreBackend>>>,
    >,
    local_sidecar_token: Mutex<Option<String>>,
    update_in_progress: AtomicBool,
    exiting: AtomicBool,
    tray_status: Mutex<Option<MenuItem<tauri::Wry>>>,
    tray_autostart: Mutex<Option<CheckMenuItem<tauri::Wry>>>,
}

impl AppState {
    fn take_stop_meta_full(&self) -> Option<ActiveSessionMeta> {
        if let Ok(mut g) = self.meta.lock() {
            if let Some(m) = g.take() {
                m.clip_stop.store(true, Ordering::Relaxed);
                m.monitor_stop.store(true, Ordering::Relaxed);
                return Some(m);
            }
        }
        None
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        self.port_forwards.stop_all();
        if let Ok(mut sc) = self.local_sidecar.lock() {
            if let Some(mut child) = sc.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        #[cfg(target_os = "macos")]
        if let Ok(mut mh) = self.local_mac_host.lock() {
            let _ = mh.take();
        }
    }
}

fn workspace_config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("FastDesk")
        .join("workspace.json")
}

fn load_workspace_config() -> WorkspaceConfig {
    let p = workspace_config_path();
    if let Ok(raw) = fs::read_to_string(&p) {
        if let Ok(mut cfg) = serde_json::from_str::<WorkspaceConfig>(&raw) {
            cfg.preferred_codec = fastdesk_core_proto::control::StreamSpec::normalize_preferred_codec(
                &cfg.preferred_codec,
            )
            .to_string();
            cfg.chroma_profile = fastdesk_core_proto::control::StreamSpec::normalize_chroma_profile(
                &cfg.chroma_profile,
            )
            .to_string();
            cfg.fec_group_size =
                fastdesk_core_proto::control::StreamSpec::sanitize_fec_group_size(
                    cfg.fec_group_size,
                );
            if cfg.passphrase.trim().is_empty() {
                cfg.passphrase = generate_random_passphrase();
                let _ = persist_workspace_config(&cfg);
            }
            return cfg;
        }
    }
    let mut cfg = WorkspaceConfig::default();
    cfg.passphrase = generate_random_passphrase();
    cfg.host_mode_enabled = true;
    let _ = persist_workspace_config(&cfg);
    cfg
}

fn default_sidecar_config_path() -> PathBuf {
    if let Ok(p) = std::env::var("FASTDESK_SIDECAR_CONFIG") {
        return PathBuf::from(p);
    }
    #[cfg(target_os = "windows")]
    {
        let pd = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
        let prog_path = PathBuf::from(&pd).join("FastDesk").join("sidecar.json");
        if prog_path.exists() {
            return prog_path;
        }
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("FastDesk")
            .join("sidecar.json")
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        PathBuf::from(home).join("Library/Application Support/FastDesk/sidecar.json")
    }
}

fn find_sidecar_binary() -> Option<PathBuf> {
    let bin_name = if cfg!(target_os = "windows") {
        "fastdesk-sidecar.exe"
    } else {
        "fastdesk-sidecar"
    };
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(bin_name);
            if sibling.is_file() {
                return Some(sibling);
            }
            // Also check dev workspace `target/{release,debug}/fastdesk-sidecar`
            for anc in exe.ancestors().skip(1).take(5) {
                for prof in ["release", "debug"] {
                    let cand = anc.join(prof).join(bin_name);
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        }
    }
    None
}

fn read_or_init_sidecar_token(cfg_path: &PathBuf, media_port: u16) -> Option<String> {
    if let Ok(raw) = fs::read_to_string(cfg_path) {
        if let Ok(val) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) {
            if let Some(tok) = val.get("trust_token").and_then(|v| v.as_str()) {
                let trimmed = tok.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    if let Some(parent) = cfg_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tok = generate_hex_secret(32);
    let body = json!({
        "listen": "127.0.0.1:27995",
        "trust_token": tok,
        "workspace_passphrase": "",
        "rendezvous_url": "",
        "relay_url": "",
        "invite_code": "",
        "media_port": media_port,
        "enable_lan_mdns": false,
    });
    if fs::write(cfg_path, serde_json::to_string_pretty(&body).unwrap_or_default()).is_ok() {
        Some(tok)
    } else {
        None
    }
}

fn ensure_local_sidecar(state: &AppState) -> Option<String> {
    let host_enabled = state
        .workspace_cfg
        .lock()
        .map(|c| c.host_mode_enabled)
        .unwrap_or(true);
    if !host_enabled {
        #[cfg(target_os = "macos")]
        if let Ok(mut mh) = state.local_mac_host.lock() {
            let _ = mh.take();
        }
        if let Ok(mut sc) = state.local_sidecar.lock() {
            if let Some(mut child) = sc.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        return None;
    }

    let cfg_path = default_sidecar_config_path();
    let (_, _, media_port) = fastdesk_p2p::detect_local_media_status();
    let tok = read_or_init_sidecar_token(&cfg_path, media_port)?;
    if let Ok(mut g) = state.local_sidecar_token.lock() {
        *g = Some(tok.clone());
    }

    // On macOS, host ScreenCaptureKit + CGEventPost + TCC permission checks MUST run in-process
    // inside FastDesk.app (CFBundleExecutable = fastdesk-desktop) so macOS TCC permissions granted
    // to FastDesk.app apply directly without child-binary identity mismatch!
    #[cfg(target_os = "macos")]
    {
        let need_start = state
            .local_mac_host
            .lock()
            .map(|g| g.is_none())
            .unwrap_or(false);
        if need_start && tokio::runtime::Handle::try_current().is_ok() {
            let (already_ready, _, _) = fastdesk_p2p::detect_local_media_status();
            if !already_ready {
                let dev_name = state
                    .workspace_cfg
                    .lock()
                    .map(|c| c.device_name.clone())
                    .unwrap_or_else(|_| "FastDesk-Mac".into());
                let host_name = if dev_name.trim().is_empty() {
                    "FastDesk-Mac".into()
                } else {
                    dev_name
                };
                match fastdesk_host_mac::MacHostHandle::start_with_pin_token(
                    host_name,
                    fastdesk_host_mac::DEFAULT_MAC_HOST_PORT,
                    Some(tok.clone()),
                ) {
                    Ok(h) => {
                        if let Ok(mut g) = state.local_mac_host.lock() {
                            *g = Some(Arc::new(h));
                        }
                    }
                    Err(e) => {
                        eprintln!("Failed to start in-process macOS native host: {e}");
                    }
                }
            }
        }
    }

    let addr: SocketAddr = ([127, 0, 0, 1], 27995).into();

    if TcpStream::connect_timeout(&addr, Duration::from_millis(90)).is_ok() {
        return Some(tok);
    }

    let mut need_spawn = true;
    if let Ok(mut sc) = state.local_sidecar.lock() {
        if let Some(child) = sc.as_mut() {
            if matches!(child.try_wait(), Ok(None)) {
                need_spawn = false;
            }
        }
    }

    if need_spawn {
        if let Some(bin) = find_sidecar_binary() {
            let mut cmd = Command::new(bin);
            cmd.env("FASTDESK_SIDECAR_CONFIG", &cfg_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            if let Ok(child) = cmd.spawn()
            {
                if let Ok(mut sc) = state.local_sidecar.lock() {
                    *sc = Some(child);
                }
                for _ in 0..35 {
                    if TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_ok() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }

    Some(tok)
}

fn persist_workspace_config(cfg: &WorkspaceConfig) -> Result<(), String> {
    let p = workspace_config_path();
    if let Some(parent) = p.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    let seq = TMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = p.with_extension(format!("tmp.{}.{seq}", std::process::id()));
    {
        use std::io::Write;
        let mut f = fs::File::create(&tmp).map_err(|e| format!("create workspace.json tmp: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
        }
        f.write_all(json.as_bytes())
            .map_err(|e| format!("write workspace.json tmp: {e}"))?;
        let _ = f.sync_all();
    }
    fs::rename(&tmp, &p).map_err(|e| format!("save workspace.json: {e}"))
}

fn sanitize_ssh_user(raw: &str) -> Option<String> {
    let u = raw.trim();
    if u.is_empty()
        || u.len() > 64
        || u.starts_with('-')
        || !u
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        None
    } else {
        Some(u.to_string())
    }
}

fn parse_theme_int(theme: &str) -> i32 {
    match theme.trim().to_lowercase().as_str() {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    }
}

async fn resolve_ssh_target_async(state: &AppState, ip_or_ep: &str) -> Result<String, String> {
    let fallback_user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
        .and_then(|s| sanitize_ssh_user(&s))
        .unwrap_or_else(|| "user".into());

    let (target_ip, catalog_user, sidecar_port, media_port, peer_name_hint) =
        if let Ok(parsed_ip) = ip_or_ep.trim().parse::<IpAddr>() {
            if parsed_ip.is_loopback() || parsed_ip.is_unspecified() {
                return Err("拒绝连接本机回环地址".into());
            }
            let dev_opt = state
                .peer_catalog
                .lock()
                .ok()
                .and_then(|m| routing::find_peer_in_catalog(&m, ip_or_ep));
            let user = dev_opt
                .as_ref()
                .and_then(|d| d.ssh_user.as_deref())
                .and_then(sanitize_ssh_user);
            let sport = dev_opt.as_ref().map(|d| d.sidecar_port).unwrap_or(27995);
            let mport = dev_opt.as_ref().map(|d| d.media_port).unwrap_or(37989);
            let hint = dev_opt
                .as_ref()
                .map(|d| d.name.clone())
                .unwrap_or_else(|| ip_or_ep.trim().to_string());
            (parsed_ip.to_string(), user, sport, mport, hint)
        } else {
            let dev = state
                .peer_catalog
                .lock()
                .ok()
                .and_then(|m| routing::find_peer_in_catalog(&m, ip_or_ep))
                .ok_or_else(|| {
                    "该主机当前通过加密 P2P 隧道连接且无直连局域网 IP；直连 SSH 请在同一局域网下使用，或直接进入桌面使用内置终端".to_string()
                })?;
            let mut chosen_ip: Option<String> = None;
            for pref_kind in [RouteKind::LanDirect, RouteKind::Tailscale] {
                if let Some(r) = dev
                    .routes
                    .iter()
                    .find(|r| r.kind == pref_kind && r.available && r.target.parse::<IpAddr>().is_ok())
                {
                    if let Ok(ip_addr) = r.target.parse::<IpAddr>() {
                        if !ip_addr.is_loopback() && !ip_addr.is_unspecified() {
                            chosen_ip = Some(ip_addr.to_string());
                            break;
                        }
                    }
                }
            }
            if chosen_ip.is_none() {
                for addr in &dev.direct_addrs {
                    let host_ip = addr.split(':').next().unwrap_or("").trim();
                    if let Ok(IpAddr::V4(v4)) = host_ip.parse::<IpAddr>() {
                        if v4.is_private() && !v4.is_loopback() {
                            chosen_ip = Some(v4.to_string());
                            break;
                        }
                    }
                }
            }
            let ip_str = chosen_ip.ok_or_else(|| {
                "该主机当前通过加密 P2P 隧道连接且无直连局域网 IP；直连 SSH 请在同一局域网下使用，或直接进入桌面使用内置终端".to_string()
            })?;
            let user = dev.ssh_user.as_deref().and_then(sanitize_ssh_user);
            (ip_str, user, dev.sidecar_port, dev.media_port, dev.name)
        };

    // If peer_catalog didn't know the remote OS username yet (e.g. Tailscale-only peer or
    // freshly imported pairing link), query the remote FastDesk Sidecar /v1/health so we NEVER
    // wrongly send the local Mac username (e.g. `admin`) to a Windows host with a different user!
    let resolved_user = if let Some(u) = catalog_user {
        u
    } else {
        let mut probed_user: Option<String> = None;
        if let Ok((sc_ip, sc_port)) =
            resolve_sidecar_endpoint(state, &peer_name_hint, ip_or_ep, sidecar_port, media_port)
                .await
        {
            if let Some(h) = sidecar_client::fetch_sidecar_health(&sc_ip, sc_port).await {
                probed_user = h
                    .get("username")
                    .and_then(|v| v.as_str())
                    .and_then(sanitize_ssh_user);
            }
        }
        if let Some(ref u) = probed_user {
            if let Ok(mut cat) = state.peer_catalog.lock() {
                for d in cat.values_mut() {
                    if d.name.eq_ignore_ascii_case(&peer_name_hint)
                        || d.ip == target_ip
                        || d.endpoint_id.as_deref() == Some(ip_or_ep)
                    {
                        d.ssh_user = Some(u.clone());
                    }
                }
            }
        }
        probed_user.unwrap_or(fallback_user)
    };

    Ok(format!("{resolved_user}@{target_ip}"))
}

async fn ensure_p2p_runtime(state: &AppState) -> Result<Arc<P2pRuntime>, String> {
    let sidecar_tok = ensure_local_sidecar(state);
    let mut guard = state.p2p.lock().await;
    if let Some(rt) = guard.as_ref() {
        let has_active_stream = state
            .meta
            .lock()
            .ok()
            .map(|g| g.is_some())
            .unwrap_or(false);
        // Idle incoming connections (e.g. other controllers' route-latency probes) must not block
        // the rebind; only connections that carry traffic right now do.
        if !has_active_stream && rt.physical_bypass_stale() && !rt.has_busy_host_conns().await {
            // Wi-Fi or VPN state changed while idle: rebind iroh onto the fresh physical NIC
            *guard = None;
        } else {
            if sidecar_tok.is_some() {
                rt.set_local_sidecar_token(sidecar_tok).await;
                let _ = rt.refresh_local_media_status().await;
            }
            return Ok(Arc::clone(rt));
        }
    }
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let rt = P2pRuntime::start_with_sidecar(cfg.clone(), sidecar_tok).await?;
    sync_local_core_host(state, &rt, &cfg).await;
    *guard = Some(Arc::clone(&rt));
    Ok(rt)
}

#[cfg(target_os = "macos")]
async fn sync_local_core_host(state: &AppState, rt: &P2pRuntime, cfg: &WorkspaceConfig) {
    use fastdesk_core_proto::session::{CoreHostConfig, CoreHostServer};
    use fastdesk_p2p::crypto::derive_workspace_keys;
    use fastdesk_p2p::tunnel::CoreConnDispatcher;

    if !cfg.host_mode_enabled || cfg.passphrase.trim().is_empty() {
        rt.set_core_dispatcher(None);
        let existing = state.local_mac_core.lock().ok().and_then(|g| g.clone());
        if let Some(srv) = existing {
            srv.set_enabled(false);
            srv.stop_active_session().await;
        }
        return;
    }

    let Ok(keys) = derive_workspace_keys(&cfg.passphrase) else {
        rt.set_core_dispatcher(None);
        return;
    };
    let allowed = if cfg.strict_peer_allowlist {
        Some(cfg.trusted_endpoint_ids.iter().cloned().collect())
    } else {
        None
    };
    let core_cfg = CoreHostConfig {
        membership: rt.membership_policy(),
        auth_key: keys.auth_key,
        allowed_clients: allowed,
    };

    let srv = {
        let mut slot = state.local_mac_core.lock().unwrap();
        if let Some(existing) = slot.as_ref() {
            existing.update_config(core_cfg);
            existing.set_enabled(true);
            Arc::clone(existing)
        } else {
            let hn = if cfg.device_name.trim().is_empty() {
                std::env::var("HOSTNAME")
                    .or_else(|_| std::env::var("USER"))
                    .unwrap_or_else(|_| "FastDesk-Mac".into())
            } else {
                cfg.device_name.clone()
            };
            let backend = Arc::new(fastdesk_host_mac::MacCoreBackend::new(hn));
            let created = CoreHostServer::new(backend, core_cfg);
            *slot = Some(Arc::clone(&created));
            created
        }
    };

    let srv_disp = Arc::clone(&srv);
    let dispatcher: CoreConnDispatcher = Arc::new(move |conn, local_ep| {
        let s = Arc::clone(&srv_disp);
        tokio::spawn(async move {
            s.handle_connection(conn, local_ep).await;
        });
    });
    rt.set_core_dispatcher(Some(dispatcher));
}

#[cfg(not(target_os = "macos"))]
async fn sync_local_core_host(_state: &AppState, _rt: &P2pRuntime, _cfg: &WorkspaceConfig) {}

/// Resolve a reachable Sidecar `(ip, port)` for any Sidecar HTTP operation (preview, files,
/// clipboard, display scale, privacy, system actions). If `target` resolves to a direct LAN/VPN IP
/// whose host Sidecar binds `127.0.0.1:27995` only (standard on macOS and fresh Windows installs),
/// transparently falls back to the peer's authenticated Zero-Knowledge P2P tunnel.
async fn resolve_sidecar_endpoint(
    state: &AppState,
    peer_hint: &str,
    target: &str,
    sidecar_port: u16,
    media_port: u16,
) -> Result<(String, u16), String> {
    let (eff_ip, eff_sport, _, _, bridge_opt) =
        resolve_peer_endpoint(state, target, media_port, sidecar_port).await?;
    if bridge_opt.is_some() || sidecar_client::is_sidecar_online(&eff_ip, eff_sport).await {
        return Ok((eff_ip, eff_sport));
    }
    let ep_id_opt = state.peer_catalog.lock().ok().and_then(|cat| {
        routing::find_peer_in_catalog(&cat, peer_hint)
            .or_else(|| routing::find_peer_in_catalog(&cat, target))
            .or_else(|| routing::find_peer_in_catalog(&cat, &eff_ip))
            .and_then(|d| d.endpoint_id.clone())
            .filter(|s| !s.trim().is_empty())
    });
    if let Some(ep_id) = ep_id_opt {
        if let Ok((p2p_ip, p2p_sport, _, _, _)) =
            resolve_peer_endpoint(state, &ep_id, media_port, sidecar_port).await
        {
            return Ok((p2p_ip, p2p_sport));
        }
    }
    Ok((eff_ip, eff_sport))
}

async fn resolve_active_session_sidecar(state: &AppState) -> Result<(String, u16), String> {
    let active = state.meta.lock().ok().and_then(|g| {
        g.as_ref().map(|m| {
            (
                m.session_id,
                m.sidecar_ip.clone(),
                m.sidecar_port,
                m.peer_name.clone(),
                m.raw_target.clone(),
                m.remote_sidecar_port,
                m.remote_media_port,
            )
        })
    });
    let Some((session_id, sc_ip, sc_port, peer_name, raw_target, rem_sp, rem_mp)) = active else {
        return Err("当前没有活跃远控会话".into());
    };
    if !sc_ip.trim().is_empty() && sc_port > 0 {
        return Ok((sc_ip, sc_port));
    }
    let (eff_ip, eff_sport) =
        resolve_sidecar_endpoint(state, &peer_name, &raw_target, rem_sp, rem_mp).await?;
    if !eff_ip.trim().is_empty() && eff_sport > 0 {
        if let Ok(mut g) = state.meta.lock() {
            if let Some(m) = g.as_mut().filter(|m| m.session_id == session_id) {
                m.sidecar_ip = eff_ip.clone();
                m.sidecar_port = eff_sport;
            }
        }
    }
    Ok((eff_ip, eff_sport))
}

fn spawn_mute_host_on_connect(app: AppHandle, session_id: u64) {
    let enabled = {
        let st = app.state::<AppState>();
        st.workspace_cfg
            .lock()
            .map(|c| c.mute_host_on_connect)
            .unwrap_or(true)
    };
    if !enabled {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        let Ok(Ok((ip, sport))) =
            tokio::time::timeout(Duration::from_millis(1200), resolve_active_session_sidecar(&st))
                .await
        else {
            return;
        };
        if ip.trim().is_empty() || sport == 0 {
            return;
        }
        let still_same = st
            .meta
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|m| m.session_id == session_id))
            .unwrap_or(false);
        if !still_same {
            return;
        }
        let res = tokio::time::timeout(
            Duration::from_millis(600),
            sidecar_client::send_system_action(&ip, sport, "mute_host", Some(true)),
        )
        .await;
        if let Ok(Ok(())) = res {
            let still_active = st
                .meta
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|m| m.session_id == session_id))
                .unwrap_or(false);
            if still_active {
                if let Ok(mut g) = st.host_muted.lock() {
                    *g = true;
                }
            }
        }
    });
}

/// Resolve a managed Sidecar endpoint for zero-browser auto-pairing.
/// Checks the current route's `(eff_ip, eff_sport)` first; if unreachable (e.g. direct LAN/Tailscale
/// against a macOS or Windows host whose Sidecar binds `127.0.0.1:27995` only), transparently falls
/// back to the peer's authenticated Zero-Knowledge P2P tunnel (which auto-injects `X-FastDesk-Token`).
async fn resolve_managed_sidecar_for_pairing(
    state: &AppState,
    peer_hint: &str,
    eff_ip: &str,
    eff_sport: u16,
    media_port: u16,
) -> Option<(String, u16)> {
    if sidecar_client::is_sidecar_managed(eff_ip, eff_sport).await {
        return Some((eff_ip.to_string(), eff_sport));
    }
    let ep_id = state.peer_catalog.lock().ok().and_then(|cat| {
        routing::find_peer_in_catalog(&cat, peer_hint)
            .or_else(|| routing::find_peer_in_catalog(&cat, eff_ip))
            .and_then(|d| d.endpoint_id.clone())
            .filter(|s| !s.trim().is_empty())
    })?;
    let (p2p_ip, p2p_sport, _, _, _) =
        resolve_peer_endpoint(state, &ep_id, media_port, 27995).await.ok()?;
    if sidecar_client::is_sidecar_managed(&p2p_ip, p2p_sport).await {
        Some((p2p_ip, p2p_sport))
    } else {
        None
    }
}

/// Resolve either a direct IP/Tailscale peer or an iroh `EndpointId` to `(effective_ip, sidecar_port, media_port, link_mode, bridge)`.
async fn resolve_peer_endpoint(
    state: &AppState,
    target: &str,
    media_port: u16,
    sidecar_port: u16,
) -> Result<(String, u16, u16, String, Option<Arc<TunnelBridge>>), String> {
    let trimmed = target.trim();
    if is_loopback_target(trimmed) {
        return Err("拒绝访问本机回环地址".into());
    }
    if let Ok(parsed) = trimmed.trim_matches(&['[', ']'][..]).parse::<IpAddr>() {
        // Keep IP unbracketed so moonlight-common-c getaddrinfo() works; HTTP clients bracket IPv6 themselves.
        let host_fmt = parsed.to_string();
        let link = state
            .peer_links
            .lock()
            .ok()
            .and_then(|m| m.get(&host_fmt).or_else(|| m.get(trimmed)).map(|(lm, _)| lm.clone()))
            .unwrap_or_else(|| "direct".into());
        return Ok((host_fmt, sidecar_port, media_port, link, None));
    }

    // Reuse the active session's live bridge ONLY when targeting the active session's iroh EndpointId
    // (prevents evicting an active RelayOnly/DirectPreferred streaming bridge on utility calls).
    if let Ok(g) = state.meta.lock() {
        if let Some(m) = g.as_ref() {
            if let Some(ref br) = m._bridge {
                if br.host_endpoint_id == trimmed && !br.is_closed() {
                    return Ok((
                        m.host_ip.clone(),
                        m.sidecar_port,
                        m.current_config.media_port,
                        m.link_mode.clone(),
                        Some(Arc::clone(br)),
                    ));
                }
            }
        }
    }

    let rt = ensure_p2p_runtime(state).await?;
    let (local_ip, link_mode, rtt_ms, bridge) = rt
        .ensure_tunnel_for_peer(trimmed, media_port, sidecar_port)
        .await?;
    let eff_sport = bridge.local_tcp_port(sidecar_port);
    let eff_mport = bridge.local_tcp_port(media_port);
    let has_custom_relay = !state.workspace_cfg.lock().unwrap().relay_url.trim().is_empty();
    let region_label = if link_mode == "relay" {
        if has_custom_relay {
            "custom-relay"
        } else {
            "cn-shenzhen"
        }
    } else {
        "p2p-direct"
    };
    if let Ok(mut map) = state.peer_links.lock() {
        map.insert(trimmed.to_string(), (link_mode.clone(), region_label.into()));
    }
    if let Ok(mut cat) = state.peer_catalog.lock() {
        for dev in cat.values_mut() {
            if dev.endpoint_id.as_deref() == Some(trimmed) {
                let target_kind = if link_mode == "relay" {
                    RouteKind::P2pRelay
                } else {
                    RouteKind::P2pDirect
                };
                if let Some(r) = dev.routes.iter_mut().find(|r| r.kind == target_kind) {
                    r.rtt_ms = rtt_ms;
                    r.link_mode = link_mode.clone();
                }
                if let Some(best) = select_best_route_with_relay(
                    &dev.routes,
                    dev.preferred_route,
                    dev.preferred_relay_url.as_deref(),
                )
                .cloned()
                {
                    apply_selected_route(dev, best);
                }
            }
        }
    }
    Ok((local_ip, eff_sport, eff_mport, link_mode, Some(bridge)))
}

fn derive_unlock_vault_key(cfg: &WorkspaceConfig) -> Result<[u8; 32], String> {
    let seed = if !cfg.passphrase.trim().is_empty() {
        cfg.passphrase.trim().to_string()
    } else {
        format!("fastdesk-local-unlock:{}", cfg.device_name)
    };
    derive_workspace_keys(&seed).map(|k| k.meta_key)
}

fn redact_workspace_config(mut cfg: WorkspaceConfig) -> WorkspaceConfig {
    let redacted: HashMap<String, String> = cfg
        .peer_unlock_secrets
        .keys()
        .map(|k| (k.clone(), "saved".to_string()))
        .collect();
    cfg.peer_unlock_secrets = redacted;
    cfg
}

fn resolve_peer_unlock_password(
    cfg: &WorkspaceConfig,
    candidates: &[&str],
) -> Option<String> {
    let key = derive_unlock_vault_key(cfg).ok()?;
    for raw in candidates {
        let norm = raw.trim().to_ascii_lowercase();
        if norm.is_empty() {
            continue;
        }
        if let Some(ct) = cfg.peer_unlock_secrets.get(&norm) {
            if let Ok(pw) = decrypt_meta::<String>(&key, ct) {
                if !pw.is_empty() {
                    return Some(pw);
                }
            }
        }
    }
    None
}

#[tauri::command]
fn get_workspace_config(state: State<'_, AppState>) -> WorkspaceConfig {
    redact_workspace_config(state.workspace_cfg.lock().unwrap().clone())
}

#[tauri::command]
async fn save_workspace_config(
    state: State<'_, AppState>,
    config: WorkspaceConfig,
) -> Result<WorkspaceConfig, String> {
    save_workspace_config_inner(state,config,false).await
}

async fn save_workspace_config_inner(
    state:State<'_,AppState>,mut config:WorkspaceConfig,changing_membership:bool
)->Result<WorkspaceConfig,String>{
    // Validate custom relay_url & relay_servers syntax BEFORE persisting or tearing down the live P2P runtime!
    let relay_trim = config.relay_url.trim();
    if !relay_trim.is_empty() {
        let lower = relay_trim.to_ascii_lowercase();
        if (!lower.starts_with("https://") && !lower.starts_with("http://"))
            || reqwest::Url::parse(relay_trim).is_err()
        {
            return Err(format!("无效的中继地址（需为合法 http(s):// URL）: {relay_trim}"));
        }
    }
    let mut normalized_servers: Vec<RelayServerEntry> = Vec::new();
    let mut seen_urls = std::collections::HashSet::new();
    let builtin_urls: std::collections::HashSet<String> = builtin_relay_servers()
        .into_iter()
        .map(|b| normalize_relay_url(&b.url))
        .collect();
    for (idx, mut entry) in config.relay_servers.into_iter().enumerate() {
        let url_trim = entry.url.trim().to_string();
        if url_trim.is_empty() {
            continue;
        }
        let lower = url_trim.to_ascii_lowercase();
        if (!lower.starts_with("https://") && !lower.starts_with("http://"))
            || reqwest::Url::parse(&url_trim).is_err()
        {
            return Err(format!("无效的中继地址（需为合法 http(s):// URL）: {url_trim}"));
        }
        let norm = normalize_relay_url(&url_trim);
        if builtin_urls.contains(&norm) || !seen_urls.insert(norm.clone()) {
            continue;
        }
        entry.url = norm.clone();
        entry.builtin = false;
        entry.label = if entry.label.trim().is_empty() {
            relay_display_name_from_url(&norm)
        } else {
            entry.label.trim().to_string()
        };
        entry.region = entry.region.trim().to_string();
        entry.invite_code = entry.invite_code.trim().to_string();
        if entry.id.trim().is_empty() {
            entry.id = format!("custom-{idx}");
        }
        normalized_servers.push(entry);
    }
    config.relay_servers = normalized_servers;
    config.disabled_builtin_relays = config
        .disabled_builtin_relays
        .into_iter()
        .map(|u| normalize_relay_url(&u))
        .filter(|u| !u.is_empty())
        .collect();
    config.relay_selection_mode = if config.relay_selection_mode.trim().eq_ignore_ascii_case("manual") {
        "manual".into()
    } else {
        "auto".into()
    };
    let sel_trim = config.selected_relay_url.trim().to_string();
    if !sel_trim.is_empty() {
        let lower = sel_trim.to_ascii_lowercase();
        if (!lower.starts_with("https://") && !lower.starts_with("http://"))
            || reqwest::Url::parse(&sel_trim).is_err()
        {
            return Err(format!("无效的首选中继地址: {sel_trim}"));
        }
        config.selected_relay_url = normalize_relay_url(&sel_trim);
    } else {
        config.selected_relay_url.clear();
    }
    config.peer_relay_prefs = config
        .peer_relay_prefs
        .into_iter()
        .filter_map(|(k, v)| {
            let nk = k.trim().to_lowercase();
            let nv = normalize_relay_url(&v);
            if nk.is_empty() || nv.is_empty() {
                None
            } else {
                Some((nk, nv))
            }
        })
        .collect();
    config.preferred_codec =
        fastdesk_core_proto::control::StreamSpec::normalize_preferred_codec(&config.preferred_codec)
            .to_string();
    config.chroma_profile =
        fastdesk_core_proto::control::StreamSpec::normalize_chroma_profile(&config.chroma_profile)
            .to_string();
    config.fec_group_size =
        fastdesk_core_proto::control::StreamSpec::sanitize_fec_group_size(config.fec_group_size);
    config.accent_color = normalize_accent_color(&config.accent_color);
    config.surface_color = normalize_surface_color(&config.surface_color);
    config.language = normalize_language(&config.language);
    config.ui_zoom = normalize_ui_zoom(config.ui_zoom);
    {
        let mut cfg_guard = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
        if !changing_membership && cfg_guard.device_group_id != config.device_group_id {
            return Err("设备组已更新，请刷新后重试".into());
        }
        if !changing_membership && !cfg_guard.device_group_id.is_empty() && config.passphrase!=cfg_guard.passphrase{
            return Err("设备同步期间请保留当前密钥".into());
        }
        let prev_relay = cfg_guard.relay_url.trim().to_string();
        let next_relay = config.relay_url.trim().to_string();
        if prev_relay != next_relay {
            for kp in &mut config.known_peers {
                let kp_match = kp
                    .relay_url
                    .as_deref()
                    .map(|u| u.trim() == prev_relay)
                    .unwrap_or(false);
                if next_relay.is_empty() || kp_match {
                    kp.relay_url = None;
                }
            }
        }
        // Preserve encrypted unlock secrets so frontend saves never overwrite ciphertexts with redacted markers.
        if changing_membership && cfg_guard.passphrase != config.passphrase {
            config.peer_unlock_secrets.clear();
        } else {
            config.peer_unlock_secrets = cfg_guard.peer_unlock_secrets.clone();
        }
        persist_workspace_config(&config)?;
        *cfg_guard = config.clone();
    }
    let sidecar_tok = ensure_local_sidecar(&state);
    let ctrl_tok_opt = sidecar_tok
        .clone()
        .or_else(|| local_sidecar_token_for_control(&state));
    if let Some(ref ctrl_tok) = ctrl_tok_opt {
        let _ = sidecar_client::set_local_host_active(
            ctrl_tok,
            config.host_mode_enabled,
            !config.host_mode_enabled,
        )
        .await;
    }
    sync_tray_host_status(&state, config.host_mode_enabled);

    let active_rt = {
        let mut p2p_guard = state.p2p.lock().await;
        if let Some(rt) = p2p_guard.as_ref() {
            let prev = rt.cfg.lock().await.clone();
            if prev.relay_url != config.relay_url
                || prev.primary_relay_url() != config.primary_relay_url()
                || prev.relay_selection_mode != config.relay_selection_mode
                || prev.rendezvous_url != config.rendezvous_url
                || prev.direct_only != config.direct_only
                || prev.invite_code != config.invite_code
            {
                rt.close_all_tunnels().await;
                rt.close_incoming_host_conns();
                if let Some(old_rt) = p2p_guard.take() {
                    old_rt.node.endpoint.close().await;
                    drop(old_rt);
                }
                let new_rt = P2pRuntime::start_with_sidecar(config.clone(), sidecar_tok).await?;
                sync_local_core_host(&state, &new_rt, &config).await;
                *p2p_guard = Some(new_rt);
            } else {
                rt.set_local_sidecar_token(sidecar_tok).await;
                rt.apply_config(config.clone()).await?;
                sync_local_core_host(&state, rt, &config).await;
            }
        } else if !config.passphrase.trim().is_empty() {
            let new_rt = P2pRuntime::start_with_sidecar(config.clone(), sidecar_tok).await?;
            sync_local_core_host(&state, &new_rt, &config).await;
            *p2p_guard = Some(new_rt);
        }
        p2p_guard.clone()
    };
    if let Some(rt) = active_rt {
        if config.host_mode_enabled && !config.passphrase.trim().is_empty() {
            let _ = rt.announce_controller_presence(&config.device_name).await;
        }
    }
    #[cfg(target_os = "windows")]
    if !config.device_group_id.is_empty() && ctrl_tok_opt.is_none() {
        return Err("后台服务未连接，暂时无法确认同步，请重启 FastDesk。".into());
    }
    #[cfg(target_os = "windows")]
    if let Some(ref ctrl_tok) = ctrl_tok_opt {
        if !sidecar_client::sync_local_p2p_config(ctrl_tok, &config).await && !config.device_group_id.is_empty() {
            let _ = sidecar_client::set_local_host_active(ctrl_tok, false, true).await;
            return Err("设备已保存，后台服务未确认同步。请更新服务后再开启连入。".into());
        }
    }

    Ok(redact_workspace_config(config))
}

#[tauri::command]
async fn save_peer_unlock_secret(
    state: State<'_, AppState>,
    peer_key: String,
    password: String,
) -> Result<WorkspaceConfig, String> {
    let norm = peer_key.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return Err("无效的设备标识".into());
    }
    // Offload PBKDF2-HMAC-SHA256 (100k iters) + encryption to blocking pool so the main UI
    // thread NEVER stalls and workspace_cfg mutex is never held across KDF work.
    let encrypted_opt = if password.is_empty() {
        None
    } else {
        let cfg_snap = state.workspace_cfg.lock().map_err(|e| e.to_string())?.clone();
        let ct = tokio::task::spawn_blocking(move || -> Result<String, String> {
            let vault_key = derive_unlock_vault_key(&cfg_snap)?;
            encrypt_meta(&vault_key, &password)
        })
        .await
        .map_err(|e| format!("加密任务失败: {e}"))??;
        Some(ct)
    };
    let mut cfg_guard = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
    match encrypted_opt {
        None => {
            cfg_guard.peer_unlock_secrets.remove(&norm);
        }
        Some(ct) => {
            cfg_guard.peer_unlock_secrets.insert(norm, ct);
        }
    }
    persist_workspace_config(&cfg_guard)?;
    Ok(redact_workspace_config(cfg_guard.clone()))
}

#[tauri::command]
async fn unlock_remote_desktop(
    state: State<'_, AppState>,
    password: Option<String>,
) -> Result<String, String> {
    let session_info = {
        let g = state.meta.lock().map_err(|e| e.to_string())?;
        g.as_ref().map(|m| {
            (
                m.peer_name.clone(),
                m.raw_target.clone(),
                m.sidecar_ip.clone(),
                m.sidecar_port,
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                m.core.clone(),
            )
        })
    }
    .ok_or_else(|| "当前没有活跃远控会话".to_string())?;

    let (peer_name, raw_target, sidecar_ip, sidecar_port, core_opt) = session_info;
    let pw = match password.filter(|p| !p.is_empty()) {
        Some(p) => p,
        None => {
            let cfg_snap = state.workspace_cfg.lock().map_err(|e| e.to_string())?.clone();
            let mut candidates: Vec<&str> = Vec::with_capacity(3);
            if let Some(ref c) = core_opt {
                candidates.push(c.host_ep_id.as_str());
            }
            candidates.push(raw_target.as_str());
            candidates.push(peer_name.as_str());
            resolve_peer_unlock_password(&cfg_snap, &candidates)
                .ok_or_else(|| "尚未保存这台 Windows 设备的锁屏密码，请在设备页或此处输入".to_string())?
        }
    };

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if let Some(core) = core_opt {
        let (tx, rx) = tokio::sync::oneshot::channel();
        if let Ok(mut slot) = core.pending_unlock.lock() {
            *slot = Some(tx);
        }
        core.client
            .send_control(fastdesk_core_proto::control::ControlMessage::UnlockDesktop {
                password: pw,
            })
            .await
            .map_err(|e| format!("发送 Core 解锁请求失败: {e}"))?;
        match tokio::time::timeout(Duration::from_secs(12), rx).await {
            Ok(Ok((true, msg))) => return Ok(msg),
            Ok(Ok((false, msg))) => return Err(msg),
            Ok(Err(_)) => return Err("解锁通道已关闭".into()),
            Err(_) => return Err("等待远端锁屏解锁超时".into()),
        }
    }

    if !sidecar_ip.is_empty() && sidecar_port > 0 {
        return sidecar_client::unlock_remote_desktop(&sidecar_ip, sidecar_port, &pw).await;
    }
    Err("当前会话不支持自动解锁（未建立 Sidecar 或 Core 通道）".into())
}

#[tauri::command]
fn generate_workspace_passphrase() -> String {
    generate_random_passphrase()
}

#[tauri::command]
fn assess_passphrase(passphrase: String) -> PassphraseStrength {
    assess_passphrase_strength(&passphrase)
}

#[tauri::command]
async fn get_workspace_qr(state: State<'_, AppState>) -> Result<String, String> {
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    if cfg.passphrase.trim().is_empty() {
        return Err("请先设置或生成工作区密钥".into());
    }
    if !cfg.device_group_id.is_empty(){
        let running = state.p2p.lock().await.clone();
        let rt = match running {
            Some(rt) => rt,
            None => ensure_p2p_runtime(&state).await?,
        };
        return device_group_ui::invitation(&rt,&cfg).await;
    }
    let (peer_ep, peer_name, peer_os, peer_addrs, peer_mport, peer_sport) =
        if let Ok(rt) = ensure_p2p_runtime(&state).await {
            let ann = rt.local_announcement().await;
            let os_s = match ann.os {
                OsKind::MacOS => "macos",
                OsKind::Windows => "windows",
                OsKind::Linux => "linux",
                OsKind::Unknown => "unknown",
            };
            (
                ann.endpoint_id,
                ann.hostname,
                os_s.to_string(),
                ann.direct_addrs,
                ann.media_port,
                ann.sidecar_port,
            )
        } else {
            (String::new(), cfg.device_name.clone(), String::new(), Vec::new(), 37989, 27995)
        };

    let payload = QrPairingPayload {
        v: 1,
        passphrase: cfg.passphrase,
        device_group_id: cfg.device_group_id,
        rendezvous_url: cfg.rendezvous_url,
        relay_url: cfg.relay_url,
        invite_code: cfg.invite_code,
        peer_endpoint_id: peer_ep,
        peer_name,
        peer_os,
        peer_direct_addrs: peer_addrs,
        peer_media_port: peer_mport,
        peer_sidecar_port: peer_sport,
    };
    payload.encode_uri()
}

#[tauri::command]
async fn import_workspace_qr(
    state: State<'_, AppState>,
    uri: String,
) -> Result<WorkspaceConfig, String> {
    // Allow users to paste an entire chat message (e.g. from WeChat/QQ/Slack) containing fastdesk://...
    let extracted = if let Some(idx) = uri.find("fastdesk://") {
        uri[idx..]
            .split(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '>' | '》' | '」' | '）' | ')')
            })
            .next()
            .unwrap_or(uri.trim())
            .to_string()
    } else {
        uri.trim().to_string()
    };
    let parsed = QrPairingPayload::decode_uri_or_json(&extracted)?;
    if parsed.v!=1 || !parsed.device_group_id.is_empty() { return Err("请使用新版个人设备邀请".into()) }
    let mut cfg = state.workspace_cfg.lock().unwrap().clone();
    if !cfg.device_group_id.is_empty(){return Err("请使用对方的新版设备邀请".into())}
    cfg.passphrase = parsed.passphrase;
    if !parsed.rendezvous_url.trim().is_empty() {
        cfg.rendezvous_url = parsed.rendezvous_url;
    }
    if !parsed.relay_url.trim().is_empty() {
        cfg.relay_url = parsed.relay_url;
    }
    if !parsed.invite_code.trim().is_empty() {
        cfg.invite_code = parsed.invite_code;
    }
    let ep = parsed.peer_endpoint_id.trim().to_string();
    if !ep.is_empty() {
        let os_kind = match parsed.peer_os.trim().to_lowercase().as_str() {
            "macos" => OsKind::MacOS,
            "windows" => OsKind::Windows,
            "linux" => OsKind::Linux,
            _ => OsKind::Unknown,
        };
        let peer_name_clean = if parsed.peer_name.trim().is_empty() {
            "Paired-Device".to_string()
        } else {
            parsed.peer_name.trim().to_string()
        };
        let existing_macs = cfg
            .known_peers
            .iter()
            .find(|p| p.endpoint_id.eq_ignore_ascii_case(&ep))
            .map(|p| p.mac_addrs.clone())
            .unwrap_or_default();
        cfg.known_peers.retain(|p| p.endpoint_id != ep);
        cfg.hidden_peers.retain(|h| {
            let ep_match = h
                .endpoint_id
                .as_deref()
                .map(|he| he.eq_ignore_ascii_case(&ep))
                .unwrap_or(false);
            let name_match = h.name.eq_ignore_ascii_case(&peer_name_clean);
            !(ep_match || name_match)
        });
        cfg.known_peers.push(KnownPeer {
            endpoint_id: ep.clone(),
            name: peer_name_clean,
            os: os_kind,
            direct_addrs: parsed.peer_direct_addrs,
            relay_url: if cfg.relay_url.trim().is_empty() {
                None
            } else {
                Some(cfg.relay_url.clone())
            },
            media_port: if parsed.peer_media_port > 0 {
                parsed.peer_media_port
            } else {
                37989
            },
            sidecar_port: if parsed.peer_sidecar_port > 0 {
                parsed.peer_sidecar_port
            } else {
                27995
            },
            ssh_user: None,
            mac_addrs: existing_macs,
        });
        if !cfg.trusted_endpoint_ids.iter().any(|x| x == &ep) {
            cfg.trusted_endpoint_ids.push(ep);
        }
    }
    save_workspace_config(state, cfg).await
}

fn validate_relay_http_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("中继地址不能为空".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if (!lower.starts_with("https://") && !lower.starts_with("http://"))
        || reqwest::Url::parse(trimmed).is_err()
    {
        return Err(format!("无效的中继地址（需为合法 http(s):// URL）: {trimmed}"));
    }
    Ok(normalize_relay_url(trimmed))
}

#[tauri::command]
async fn list_relay_servers(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<Value, String> {
    let cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?.clone();
    let entries = cfg.all_relay_servers();
    let enabled_urls: Vec<String> = entries
        .iter()
        .filter(|e| e.enabled)
        .map(|e| normalize_relay_url(&e.url))
        .filter(|u| !u.is_empty())
        .collect();
    let force_refresh = refresh.unwrap_or(false);
    let rtts = if cfg.direct_only || enabled_urls.is_empty() {
        HashMap::new()
    } else if let Some(rt) = state.p2p.lock().await.clone() {
        rt.probe_enabled_relays_cached(force_refresh).await
    } else {
        fastdesk_p2p::tunnel::probe_relay_urls_rtt(&enabled_urls, None).await
    };

    let active_session_relay = state.meta.lock().ok().and_then(|g| {
        g.as_ref()
            .filter(|m| m.active_route_kind == RouteKind::P2pRelay || m.link_mode == "relay")
            .and_then(|m| m.active_relay_url.clone())
    });
    let active_node_relay = if let Some(rt) = state.p2p.lock().await.clone() {
        rt.node
            .relay_url
            .as_ref()
            .map(|u| normalize_relay_url(u.as_str()))
    } else {
        None
    };
    let active_norm = active_session_relay
        .map(|u| normalize_relay_url(&u))
        .or(active_node_relay);

    let manual_mode = cfg.relay_selection_mode.eq_ignore_ascii_case("manual");
    let selected_norm = if manual_mode {
        Some(normalize_relay_url(&cfg.selected_relay_url))
            .filter(|s| !s.is_empty())
            .or_else(|| cfg.primary_relay_url())
    } else {
        entries
            .iter()
            .filter(|e| e.enabled)
            .filter_map(|e| {
                let n = normalize_relay_url(&e.url);
                rtts.get(&n).copied().flatten().map(|rtt| (n, rtt))
            })
            .min_by_key(|(_, rtt)| *rtt)
            .map(|(n, _)| n)
            .or_else(|| cfg.primary_relay_url())
    };

    let mut statuses: Vec<RelayServerStatus> = entries
        .into_iter()
        .map(|e| {
            let norm = normalize_relay_url(&e.url);
            let rtt = if e.enabled && !cfg.direct_only {
                rtts.get(&norm).copied().flatten()
            } else {
                None
            };
            let available = !cfg.direct_only && e.enabled && rtt.is_some();
            let active = !cfg.direct_only && active_norm.as_deref() == Some(norm.as_str());
            let selected = !cfg.direct_only && e.enabled && selected_norm.as_deref() == Some(norm.as_str());
            let detail = if cfg.direct_only {
                "已开启「仅使用点对点直连」".into()
            } else if !e.enabled {
                "已停用".into()
            } else if let Some(ms) = rtt {
                if active {
                    format!("当前活跃 · {ms} ms")
                } else {
                    format!("在线 · {ms} ms")
                }
            } else {
                "测速超时或不可达".into()
            };
            RelayServerStatus {
                id: e.id,
                label: e.label,
                url: norm,
                region: e.region,
                enabled: e.enabled,
                builtin: e.builtin,
                available,
                rtt_ms: rtt,
                detail,
                active,
                selected,
                has_invite: !e.invite_code.trim().is_empty(),
            }
        })
        .collect();
    statuses.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| b.enabled.cmp(&a.enabled))
            .then_with(|| b.available.cmp(&a.available))
            .then_with(|| {
                a.rtt_ms
                    .unwrap_or(u32::MAX)
                    .cmp(&b.rtt_ms.unwrap_or(u32::MAX))
            })
            .then_with(|| b.builtin.cmp(&a.builtin))
            .then_with(|| a.label.cmp(&b.label))
    });
    Ok(json!({
        "mode": cfg.relay_selection_mode,
        "selected_relay_url": cfg.selected_relay_url,
        "direct_only": cfg.direct_only,
        "servers": statuses,
    }))
}

#[tauri::command]
async fn add_relay_server(
    state: State<'_, AppState>,
    label: String,
    url: String,
    region: Option<String>,
    invite_code: Option<String>,
) -> Result<WorkspaceConfig, String> {
    let norm = validate_relay_http_url(&url)?;
    let clean_label = if label.trim().is_empty() {
        relay_display_name_from_url(&norm)
    } else {
        label.trim().to_string()
    };
    let clean_region = region.unwrap_or_default().trim().to_string();
    let clean_invite = invite_code.unwrap_or_default().trim().to_string();
    let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?.clone();
    let is_builtin = builtin_relay_servers()
        .into_iter()
        .any(|b| normalize_relay_url(&b.url) == norm);
    if is_builtin {
        cfg.disabled_builtin_relays
            .retain(|u| normalize_relay_url(u) != norm);
    } else {
        if let Some(existing) = cfg
            .relay_servers
            .iter_mut()
            .find(|e| normalize_relay_url(&e.url) == norm)
        {
            existing.label = clean_label;
            existing.region = clean_region;
            existing.enabled = true;
            if !clean_invite.is_empty() {
                existing.invite_code = clean_invite;
            }
        } else {
            let id = format!(
                "custom-{}",
                std::time::SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0)
            );
            cfg.relay_servers.push(RelayServerEntry {
                id,
                label: clean_label,
                url: norm,
                region: clean_region,
                enabled: true,
                builtin: false,
                invite_code: clean_invite,
            });
        }
    }
    cfg.direct_only = false;
    save_workspace_config(state, cfg).await
}

#[tauri::command]
async fn remove_relay_server(
    state: State<'_, AppState>,
    url: String,
) -> Result<WorkspaceConfig, String> {
    let norm = normalize_relay_url(&url);
    if norm.is_empty() {
        return Err("无效的中继地址".into());
    }
    if builtin_relay_servers()
        .into_iter()
        .any(|b| normalize_relay_url(&b.url) == norm)
    {
        return Err("内置公共中继不支持删除，可点击停用开关暂时关闭".into());
    }
    let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?.clone();
    cfg.relay_servers
        .retain(|e| normalize_relay_url(&e.url) != norm);
    if normalize_relay_url(&cfg.relay_url) == norm {
        cfg.relay_url.clear();
    }
    if normalize_relay_url(&cfg.selected_relay_url) == norm {
        cfg.selected_relay_url.clear();
        if cfg.relay_selection_mode == "manual" {
            cfg.relay_selection_mode = "auto".into();
        }
    }
    cfg.peer_relay_prefs
        .retain(|_, v| normalize_relay_url(v) != norm);
    save_workspace_config(state, cfg).await
}

#[tauri::command]
async fn set_relay_server_enabled(
    state: State<'_, AppState>,
    url: String,
    enabled: bool,
) -> Result<WorkspaceConfig, String> {
    let norm = normalize_relay_url(&url);
    if norm.is_empty() {
        return Err("无效的中继地址".into());
    }
    let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?.clone();
    let is_builtin = builtin_relay_servers()
        .into_iter()
        .any(|b| normalize_relay_url(&b.url) == norm);
    if is_builtin {
        cfg.disabled_builtin_relays
            .retain(|u| normalize_relay_url(u) != norm);
        if !enabled {
            cfg.disabled_builtin_relays.push(norm.clone());
        }
    } else if let Some(entry) = cfg
        .relay_servers
        .iter_mut()
        .find(|e| normalize_relay_url(&e.url) == norm)
    {
        entry.enabled = enabled;
    } else if normalize_relay_url(&cfg.relay_url) == norm && !enabled {
        cfg.relay_url.clear();
    } else {
        return Err(format!("未找到中继节点: {norm}"));
    }
    if !enabled && normalize_relay_url(&cfg.selected_relay_url) == norm {
        cfg.selected_relay_url.clear();
    }
    save_workspace_config(state, cfg).await
}

#[tauri::command]
async fn set_relay_selection(
    state: State<'_, AppState>,
    mode: String,
    selected_relay_url: Option<String>,
) -> Result<WorkspaceConfig, String> {
    let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?.clone();
    let norm_mode = if mode.trim().eq_ignore_ascii_case("manual") {
        "manual".to_string()
    } else {
        "auto".to_string()
    };
    cfg.relay_selection_mode = norm_mode.clone();
    if let Some(raw_sel) = selected_relay_url {
        let norm_sel = validate_relay_http_url(&raw_sel)?;
        cfg.selected_relay_url = norm_sel;
    } else if norm_mode == "auto" {
        cfg.selected_relay_url.clear();
    }
    cfg.direct_only = false;
    save_workspace_config(state, cfg).await
}

#[tauri::command]
async fn import_relay_uri(
    state: State<'_, AppState>,
    uri: String,
) -> Result<WorkspaceConfig, String> {
    // Allow users to paste an entire chat message containing fastdesk://relay?data=...
    let extracted = if let Some(idx) = uri.find("fastdesk://relay") {
        uri[idx..]
            .split(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '>' | '》' | '」' | '）' | ')')
            })
            .next()
            .unwrap_or(uri.trim())
            .to_string()
    } else {
        uri.trim().to_string()
    };
    let parsed = RelayConfigPayload::decode_uri_or_json(&extracted)?;
    let norm_url = validate_relay_http_url(&parsed.relay_url)?;
    let mut cfg = state.workspace_cfg.lock().unwrap().clone();
    let is_builtin = builtin_relay_servers()
        .into_iter()
        .any(|b| normalize_relay_url(&b.url) == norm_url);
    if is_builtin {
        cfg.disabled_builtin_relays
            .retain(|u| normalize_relay_url(u) != norm_url);
    } else {
        let label = if !parsed.region_label.trim().is_empty() {
            parsed.region_label.trim().to_string()
        } else {
            relay_display_name_from_url(&norm_url)
        };
        if let Some(existing) = cfg
            .relay_servers
            .iter_mut()
            .find(|e| normalize_relay_url(&e.url) == norm_url)
        {
            existing.label = label;
            existing.region = parsed.region_label.trim().to_string();
            existing.enabled = true;
            if !parsed.access_token.trim().is_empty() {
                existing.invite_code = parsed.access_token.trim().to_string();
            }
        } else {
            cfg.relay_servers.push(RelayServerEntry {
                id: format!(
                    "import-{}",
                    std::time::SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_millis())
                        .unwrap_or(0)
                ),
                label,
                url: norm_url.clone(),
                region: parsed.region_label.trim().to_string(),
                enabled: true,
                builtin: false,
                invite_code: parsed.access_token.trim().to_string(),
            });
        }
    }
    if !parsed.rendezvous_url.trim().is_empty() {
        cfg.rendezvous_url = parsed.rendezvous_url.trim().to_string();
    }
    if !parsed.access_token.trim().is_empty() && cfg.invite_code.trim().is_empty() {
        cfg.invite_code = parsed.access_token.trim().to_string();
    }
    cfg.direct_only = false;
    save_workspace_config(state, cfg).await
}

#[tauri::command]
fn export_relay_uri(
    state: State<'_, AppState>,
    relay_url: Option<String>,
) -> Result<String, String> {
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let target_url = relay_url
        .as_deref()
        .map(normalize_relay_url)
        .filter(|u| !u.is_empty())
        .or_else(|| cfg.primary_relay_url())
        .ok_or_else(|| "当前未配置可分享的中继服务器".to_string())?;
    let entry = cfg.find_relay_server(&target_url);
    let access_token = entry
        .as_ref()
        .map(|e| e.invite_code.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| cfg.invite_code.trim().to_string());
    let region_label = entry
        .as_ref()
        .map(|e| e.label.clone())
        .unwrap_or_default();
    let payload = RelayConfigPayload {
        v: 1,
        relay_url: target_url,
        rendezvous_url: cfg.rendezvous_url.trim().to_string(),
        access_token,
        region_label,
    };
    payload.encode_uri()
}

#[tauri::command]
async fn get_local_host_status(state: State<'_, AppState>) -> Result<Value, String> {
    let _ = ensure_local_sidecar(&state);
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let rt_opt = state.p2p.lock().await.clone();
    let endpoint_id = rt_opt.as_ref().map(|rt| rt.canonical_host_endpoint_id());
    let direct_addrs = rt_opt
        .as_ref()
        .map(|rt| rt.node.direct_addrs())
        .unwrap_or_default();

    let health = sidecar_client::fetch_sidecar_health("127.0.0.1", 27995).await;
    let sidecar_ready = health.is_some();
    #[cfg(target_os = "macos")]
    let (screen_recording_granted, accessibility_granted) = (
        fastdesk_host_mac::has_screen_recording_permission(),
        fastdesk_host_mac::has_accessibility_permission(),
    );
    #[cfg(not(target_os = "macos"))]
    let (screen_recording_granted, accessibility_granted) = (
        health
            .as_ref()
            .and_then(|h| h.get("screen_recording_granted").and_then(|v| v.as_bool()))
            .unwrap_or(true),
        health
            .as_ref()
            .and_then(|h| h.get("accessibility_granted").and_then(|v| v.as_bool()))
            .unwrap_or(true),
    );
    let (media_ready, media_engine, media_port) = if let Some(ref rt) = rt_opt {
        rt.refresh_local_media_status().await
    } else {
        tauri::async_runtime::spawn_blocking(detect_local_media_status)
            .await
            .unwrap_or((false, "none", 37989))
    };
    let tailscale_detected = tauri::async_runtime::spawn_blocking(|| {
        fastdesk_transport::get_tailscale_relay_summary().1
    })
    .await
    .unwrap_or(false);
    let bypass_report = tauri::async_runtime::spawn_blocking(
        fastdesk_transport::net_bypass::inspect_network_bypass,
    )
    .await
    .unwrap_or_default();
    let autostart_enabled = tauri::async_runtime::spawn_blocking(is_autostart_enabled)
        .await
        .unwrap_or(false);
    let bound_physical_nic = rt_opt
        .as_ref()
        .and_then(|rt| rt.node.bound_physical_nic.clone())
        .or_else(|| bypass_report.primary_nic.as_ref().map(|n| n.friendly_name.clone()));
    let bound_physical_ip = rt_opt
        .as_ref()
        .and_then(|rt| rt.node.bound_physical_ip.map(|ip| ip.to_string()))
        .or_else(|| bypass_report.primary_nic.as_ref().map(|n| n.ip.to_string()));
    Ok(json!({
        "host_mode_enabled": cfg.host_mode_enabled,
        "os": std::env::consts::OS,
        "endpoint_id": endpoint_id,
        "direct_addrs": direct_addrs,
        "sidecar_ready": sidecar_ready,
        "media_ready": media_ready,
        "media_engine": media_engine,
        "media_port": media_port,
        "screen_recording_granted": screen_recording_granted,
        "accessibility_granted": accessibility_granted,
        "tailscale_detected": tailscale_detected,
        "autostart_enabled": autostart_enabled,
        "vpn_active": bypass_report.vpn_active,
        "vpn_ifaces": bypass_report.vpn_ifaces,
        "bound_physical_nic": bound_physical_nic,
        "bound_physical_ip": bound_physical_ip,
    }))
}

#[cfg(target_os = "macos")]
fn macos_launch_agent_path() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Library")
        .join("LaunchAgents")
        .join("com.fastdesk.desktop.plist")
}

fn is_autostart_enabled() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos_launch_agent_path().is_file()
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("reg.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "FastDesk",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

fn apply_autostart_enabled(enabled: bool) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        let plist = macos_launch_agent_path();
        if enabled {
            if let Some(parent) = plist.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("创建 LaunchAgents 目录失败: {e}"))?;
            }
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let target_app = exe
                .ancestors()
                .find(|p| p.extension().and_then(|s| s.to_str()) == Some("app"))
                .map(|p| p.to_path_buf())
                .filter(|p| {
                    let s = p.to_string_lossy();
                    p.exists() && !s.starts_with("/Volumes/") && !s.contains("/AppTranslocation/")
                })
                .unwrap_or_else(|| PathBuf::from("/Applications/FastDesk.app"));
            let app_str = target_app
                .to_string_lossy()
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
                .replace('\'', "&apos;");
            let xml = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\">\n\
                 <dict>\n\
                   <key>Label</key><string>com.fastdesk.desktop</string>\n\
                   <key>ProgramArguments</key>\n\
                   <array>\n\
                     <string>/usr/bin/open</string>\n\
                     <string>-g</string>\n\
                     <string>-a</string>\n\
                     <string>{app_str}</string>\n\
                     <string>--args</string>\n\
                     <string>--background</string>\n\
                   </array>\n\
                   <key>RunAtLoad</key><true/>\n\
                   <key>LimitLoadToSessionType</key><string>Aqua</string>\n\
                 </dict>\n\
                 </plist>\n"
            );
            fs::write(&plist, xml).map_err(|e| format!("写入开机启动项失败: {e}"))?;
        } else if plist.exists() {
            fs::remove_file(&plist).map_err(|e| format!("移除开机启动项失败: {e}"))?;
        }
        Ok(is_autostart_enabled())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let val = format!("\"{}\" --background", exe.display());
            let st = Command::new("reg.exe")
                .creation_flags(CREATE_NO_WINDOW)
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "FastDesk",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &val,
                    "/f",
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|e| format!("设置开机启动失败: {e}"))?;
            if !st.success() {
                return Err("写入开机启动注册表失败".into());
            }
        } else {
            let _ = Command::new("reg.exe")
                .creation_flags(CREATE_NO_WINDOW)
                .args([
                    "delete",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "FastDesk",
                    "/f",
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        Ok(is_autostart_enabled())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = enabled;
        Err("当前系统暂不支持开机启动设置".into())
    }
}

#[tauri::command]
async fn set_autostart_enabled(state: State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    let actual = tauri::async_runtime::spawn_blocking(move || apply_autostart_enabled(enabled))
        .await
        .map_err(|e| e.to_string())??;
    sync_tray_autostart(&state, actual);
    Ok(actual)
}

#[tauri::command]
async fn restart_local_host_service(state: State<'_, AppState>) -> Result<Value, String> {
    #[cfg(target_os = "macos")]
    if let Ok(mut mh) = state.local_mac_host.lock() {
        let _ = mh.take();
    }
    if let Ok(mut sc) = state.local_sidecar.lock() {
        if let Some(mut child) = sc.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("pkill").args(["-x", "fastdesk-sidecar"]).status();
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = Command::new("taskkill.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/F", "/IM", "fastdesk-sidecar.exe"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    tokio::time::sleep(Duration::from_millis(320)).await;
    let tok = ensure_local_sidecar(&state);
    if let Some(rt) = state.p2p.lock().await.clone() {
        rt.set_local_sidecar_token(tok).await;
        let _ = rt.refresh_local_media_status().await;
    }
    get_local_host_status(state).await
}

fn matches_hidden_peer(dev: &PeerDevice, hidden: &HiddenPeer) -> bool {
    if dev.is_self {
        return false;
    }
    if let (Some(dev_ep), Some(hid_ep)) = (dev.endpoint_id.as_deref(), hidden.endpoint_id.as_deref()) {
        if !dev_ep.trim().is_empty()
            && !hid_ep.trim().is_empty()
            && dev_ep.trim().eq_ignore_ascii_case(hid_ep.trim())
        {
            return true;
        }
    }
    if !hidden.id.trim().is_empty() && dev.id.trim().eq_ignore_ascii_case(hidden.id.trim()) {
        return true;
    }
    if !hidden.name.trim().is_empty() && dev.name.trim().eq_ignore_ascii_case(hidden.name.trim()) {
        return true;
    }
    false
}

#[tauri::command]
async fn remove_known_peer(
    state: State<'_, AppState>,
    endpoint_id: String,
) -> Result<WorkspaceConfig, String> {
    let ep = endpoint_id.trim().to_string();
    let mut cfg = state.workspace_cfg.lock().unwrap().clone();
    cfg.known_peers.retain(|p| p.endpoint_id != ep);
    cfg.trusted_endpoint_ids.retain(|id| id != &ep);
    if !ep.is_empty() {
        if let Some(rt) = state.p2p.lock().await.clone() {
            rt.drop_tunnel_for_peer(&ep).await;
        }
    }
    save_workspace_config(state, cfg).await
}

#[tauri::command]
async fn remove_device(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: String,
    name: String,
    endpoint_id: Option<String>,
    ip: Option<String>,
    media_port: Option<u16>,
    extra_ips: Option<Vec<String>>,
    hide_auto_discovery: Option<bool>,
) -> Result<WorkspaceConfig, String> {
    let clean_id = device_id.trim().to_string();
    let clean_name = name.trim().to_string();
    let clean_ep = endpoint_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    // Refuse to delete the local self device
    if let Ok(cat) = state.peer_catalog.lock() {
        let is_self_match = cat.values().any(|d| {
            d.is_self
                && (d.id.eq_ignore_ascii_case(&clean_id)
                    || (!clean_name.is_empty() && d.name.eq_ignore_ascii_case(&clean_name))
                    || clean_ep
                        .as_deref()
                        .zip(d.endpoint_id.as_deref())
                        .map(|(a, b)| a.eq_ignore_ascii_case(b))
                        .unwrap_or(false))
        });
        if is_self_match {
            return Err("不能删除当前本机设备".into());
        }
    }

    let mut cfg = state.workspace_cfg.lock().unwrap().clone();
    cfg.known_peers.retain(|p| {
        let ep_match = clean_ep
            .as_deref()
            .map(|e| p.endpoint_id.eq_ignore_ascii_case(e))
            .unwrap_or(false);
        let name_match = !clean_name.is_empty() && p.name.eq_ignore_ascii_case(&clean_name);
        !(ep_match || name_match)
    });
    if let Some(ref ep) = clean_ep {
        cfg.trusted_endpoint_ids
            .retain(|id| !id.eq_ignore_ascii_case(ep));
        cfg.peer_aliases.remove(&ep.to_ascii_lowercase());
        #[cfg(target_os = "macos")]
        {
            mac_agent::access::set(ep, false)?;
            mac_agent::remote::halt(&app, ep);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = &app;
    }
    if !clean_id.is_empty() {
        cfg.peer_aliases.remove(&clean_id.to_ascii_lowercase());
    }
    if !clean_name.is_empty() {
        cfg.peer_route_prefs.remove(&clean_name.to_lowercase());
        cfg.peer_aliases.remove(&clean_name.to_ascii_lowercase());
    }

    if hide_auto_discovery.unwrap_or(true) && (!clean_name.is_empty() || !clean_id.is_empty() || clean_ep.is_some()) {
        let display_name = if clean_name.is_empty() {
            clean_ep.clone().unwrap_or_else(|| clean_id.clone())
        } else {
            clean_name.clone()
        };
        cfg.hidden_peers.retain(|h| {
            let ep_match = clean_ep
                .as_deref()
                .zip(h.endpoint_id.as_deref())
                .map(|(a, b)| a.eq_ignore_ascii_case(b))
                .unwrap_or(false);
            let id_match = !clean_id.is_empty() && h.id.eq_ignore_ascii_case(&clean_id);
            let name_match = h.name.eq_ignore_ascii_case(&display_name);
            !(ep_match || id_match || name_match)
        });
        cfg.hidden_peers.push(HiddenPeer {
            id: clean_id.clone(),
            name: display_name,
            endpoint_id: clean_ep.clone(),
        });
    }

    // Clear pinned TLS certificates for all known addresses of this device
    let https_port = media_port.unwrap_or(37989).saturating_sub(5);
    let mut cert_targets: Vec<String> = Vec::new();
    let push_cert_target = |list: &mut Vec<String>, raw: &str| {
        let t = raw.trim();
        if !t.is_empty() && !t.starts_with("p2p://") && !list.iter().any(|x| x == t) {
            list.push(t.to_string());
        }
    };
    if let Some(ref raw_ip) = ip {
        push_cert_target(&mut cert_targets, raw_ip);
    }
    if let Some(extras) = extra_ips {
        for e in extras {
            push_cert_target(&mut cert_targets, &e);
        }
    }
    if let Ok(mut cat) = state.peer_catalog.lock() {
        if let Some(existing) = cat.values().find(|d| {
            !d.is_self
                && (d.id.eq_ignore_ascii_case(&clean_id)
                    || (!clean_name.is_empty() && d.name.eq_ignore_ascii_case(&clean_name))
                    || clean_ep
                        .as_deref()
                        .zip(d.endpoint_id.as_deref())
                        .map(|(a, b)| a.eq_ignore_ascii_case(b))
                        .unwrap_or(false))
        }) {
            push_cert_target(&mut cert_targets, &existing.ip);
            for r in &existing.routes {
                push_cert_target(&mut cert_targets, &r.target);
            }
        }
        cat.retain(|_, d| {
            d.is_self
                || !(d.id.eq_ignore_ascii_case(&clean_id)
                    || (!clean_name.is_empty() && d.name.eq_ignore_ascii_case(&clean_name))
                    || clean_ep
                        .as_deref()
                        .zip(d.endpoint_id.as_deref())
                        .map(|(a, b)| a.eq_ignore_ascii_case(b))
                        .unwrap_or(false))
        });
    }
    for target in cert_targets {
        let _ = clear_pinned_cert(&target, https_port);
    }

    if let Some(ref ep) = clean_ep {
        if let Some(rt) = state.p2p.lock().await.clone() {
            rt.drop_tunnel_for_peer(ep).await;
        }
    }

    save_workspace_config(state, cfg).await
}

#[tauri::command]
async fn restore_hidden_devices(
    state: State<'_, AppState>,
    target: Option<String>,
) -> Result<WorkspaceConfig, String> {
    let mut cfg = state.workspace_cfg.lock().unwrap().clone();
    match target.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(needle) => {
            cfg.hidden_peers.retain(|h| {
                !(h.name.eq_ignore_ascii_case(needle)
                    || h.id.eq_ignore_ascii_case(needle)
                    || h.endpoint_id
                        .as_deref()
                        .map(|e| e.eq_ignore_ascii_case(needle))
                        .unwrap_or(false))
            });
        }
        None => {
            cfg.hidden_peers.clear();
        }
    }
    save_workspace_config(state, cfg).await
}

#[tauri::command]
fn relaunch_app(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.exiting.store(true, Ordering::SeqCst);
    remove_ui_wake_file();
    #[cfg(target_os = "macos")]
    if let Ok(mut mh) = state.local_mac_host.lock() {
        let _ = mh.take();
    }
    if let Ok(mut sc) = state.local_sidecar.lock() {
        if let Some(mut child) = sc.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("pkill").args(["-x", "fastdesk-sidecar"]).status();
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let app_bundle = exe
            .ancestors()
            .find(|p| p.extension().and_then(|s| s.to_str()) == Some("app"))
            .map(|p| p.to_string_lossy().into_owned());
        if let Some(bundle) = app_bundle {
            let _ = Command::new("/bin/sh")
                .args(["-c", "sleep 0.45 && open -a \"$1\"", "sh", &bundle])
                .spawn();
        } else {
            let exe_s = exe.to_string_lossy().into_owned();
            let _ = Command::new("/bin/sh")
                .args(["-c", "sleep 0.45 && \"$1\" &", "sh", &exe_s])
                .spawn();
        }
    }
    #[cfg(target_os = "windows")]
    {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let _ = Command::new(exe).spawn();
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn open_system_permission(kind: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let url = match kind.as_str() {
            "screen" => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            }
            "accessibility" => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
            }
            _ => "x-apple.systempreferences:com.apple.preference.security",
        };
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("打开系统设置失败: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = kind;
        Command::new("cmd")
            .creation_flags(CREATE_NO_WINDOW)
            .args(["/C", "start", "", "ms-settings:privacy"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("打开系统设置失败: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = kind;
        Ok(())
    }
}

#[tauri::command]
async fn verify_server_invite(
    state: State<'_, AppState>,
    rendezvous_url: String,
    invite_code: String,
) -> Result<Value, String> {
    let rt_opt = state.p2p.lock().await.clone();
    let proxy = rt_opt.as_ref().and_then(|rt| rt.node.bypass_proxy_url().cloned());
    let eff_rv = if rendezvous_url.trim().is_empty() {
        fastdesk_proto::DEFAULT_PUBLIC_RENDEZVOUS_URL
    } else {
        rendezvous_url.trim()
    };
    let st = verify_invite_and_quota_via(proxy.as_ref(), eff_rv, &invite_code).await?;
    Ok(serde_json::to_value(st).map_err(|e| e.to_string())?)
}

#[tauri::command]
async fn get_p2p_status(state: State<'_, AppState>) -> Result<Value, String> {
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let has_passphrase = !cfg.passphrase.trim().is_empty();
    let rt_opt = state.p2p.lock().await.clone();
    let (endpoint_id, direct_addrs, relay_url) = if let Some(rt) = rt_opt {
        (
            Some(rt.canonical_host_endpoint_id()),
            rt.node.direct_addrs(),
            rt.node.relay_url.as_ref().map(|u| u.to_string()),
        )
    } else {
        (None, Vec::new(), None)
    };
    Ok(json!({
        "configured": has_passphrase,
        "endpoint_id": endpoint_id,
        "direct_addrs": direct_addrs,
        "relay_url": relay_url.unwrap_or(cfg.relay_url),
        "rendezvous_url": cfg.rendezvous_url,
        "enable_lan_mdns": cfg.enable_lan_mdns,
        "enable_tailscale_fallback": cfg.enable_tailscale_fallback,
    }))
}

fn resolve_peer_display_name(
    cfg: &WorkspaceConfig,
    endpoint_id: Option<&str>,
    id: Option<&str>,
    canonical_name: &str,
) -> String {
    for raw in [endpoint_id, id, Some(canonical_name)].into_iter().flatten() {
        let key = raw.trim().to_ascii_lowercase();
        if !key.is_empty() {
            if let Some(alias) = cfg.peer_aliases.get(&key) {
                let trimmed = alias.trim();
                if !trimmed.is_empty() {
                    return trimmed.to_string();
                }
            }
        }
    }
    canonical_name.to_string()
}

#[tauri::command]
async fn set_peer_alias(
    app: AppHandle,
    state: State<'_, AppState>,
    peer_key: String,
    alias: String,
    is_self: Option<bool>,
    fallback_keys: Option<Vec<String>>,
) -> Result<WorkspaceConfig, String> {
    let clean: String = alias.trim().chars().take(48).collect();
    if is_self.unwrap_or(false) {
        if clean.is_empty() {
            return Err("本机设备名称不能为空".into());
        }
        let next_cfg = {
            let mut cfg_guard = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
            cfg_guard.device_name = clean.clone();
            persist_workspace_config(&cfg_guard)?;
            cfg_guard.clone()
        };
        if let Ok(mut cat) = state.peer_catalog.lock() {
            let mut self_entry: Option<(String, PeerDevice)> = None;
            for (k, dev) in cat.iter() {
                if dev.is_self {
                    let mut updated_dev = dev.clone();
                    updated_dev.name = clean.clone();
                    self_entry = Some((k.clone(), updated_dev));
                    break;
                }
            }
            if let Some((old_k, updated_dev)) = self_entry {
                cat.remove(&old_k);
                cat.insert(clean.to_lowercase(), updated_dev);
            }
        }
        if let Some(rt) = state.p2p.lock().await.clone() {
            rt.update_device_name_config(next_cfg.clone()).await;
            let _ = rt.announce_controller_presence(&clean).await;
        }
        let _ = app.emit("fastdesk-aliases-changed", &next_cfg.peer_aliases);
        return Ok(redact_workspace_config(next_cfg));
    }

    let key = peer_key.trim().to_ascii_lowercase();
    if key.is_empty() {
        return Err("无效的设备标识".into());
    }
    let next_cfg = {
        let mut cfg_guard = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
        if let Some(extras) = fallback_keys {
            for raw in extras {
                let k = raw.trim().to_ascii_lowercase();
                if !k.is_empty() {
                    cfg_guard.peer_aliases.remove(&k);
                }
            }
        }
        if clean.is_empty() {
            cfg_guard.peer_aliases.remove(&key);
        } else {
            cfg_guard.peer_aliases.insert(key, clean);
        }
        persist_workspace_config(&cfg_guard)?;
        cfg_guard.clone()
    };
    let _ = app.emit("fastdesk-aliases-changed", &next_cfg.peer_aliases);
    Ok(redact_workspace_config(next_cfg))
}

async fn refresh_catalog_inner(state: &AppState) -> Vec<PeerDevice> {
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let prev_cat_snapshot: HashMap<String, PeerDevice> = state
        .peer_catalog
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let active_stream_target: Option<(String, Option<String>)> = state
        .meta
        .lock()
        .ok()
        .and_then(|g| {
            let m = g.as_ref()?;
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            let core_ep = m.core.as_ref().map(|c| c.host_ep_id.clone());
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            let core_ep: Option<String> = None;
            Some((
                m.peer_name.to_lowercase(),
                m._bridge
                    .as_ref()
                    .map(|b| b.host_endpoint_id.clone())
                    .or(core_ep),
            ))
        });

    let mut p2p_peers = Vec::new();
    let mut p2p_rt_opt: Option<Arc<P2pRuntime>> = None;
    if !cfg.passphrase.trim().is_empty() {
        if let Ok(rt) = ensure_p2p_runtime(state).await {
            let _ = rt.announce_controller_presence(&cfg.device_name).await;
            p2p_peers = rt.discover_workspace_peers().await;
            p2p_rt_opt = Some(rt);
        }
    }

    let ts_peers = if cfg.enable_tailscale_fallback {
        tauri::async_runtime::spawn_blocking(discover_tailscale_peers)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let prefs = cfg.peer_route_prefs.clone();
    let relay_prefs = cfg.peer_relay_prefs.clone();
    let mut list = tauri::async_runtime::spawn_blocking(move || {
        merge_discovered_peers_with_relay_prefs(p2p_peers, ts_peers, &prefs, &relay_prefs, true)
    })
    .await
    .unwrap_or_default();

    if !cfg.device_group_id.is_empty(){
        let group_cfg=cfg.clone();
        let local_ep=p2p_rt_opt.as_ref().map(|r|r.canonical_host_endpoint_id());
        list=tokio::task::spawn_blocking(move || {
            device_group_ui::merge_hosts(&group_cfg,&mut list,local_ep);
            list
        }).await.unwrap_or_default();
    }
    if !cfg.hidden_peers.is_empty() {
        list.retain(|dev| !cfg.hidden_peers.iter().any(|h| matches_hidden_peer(dev, h)));
    }

    // Preserve previously discovered Tailscale-only FastDesk hosts as offline entries when they disconnect
    for prev_dev in prev_cat_snapshot.values() {
        if prev_dev.is_self || prev_dev.endpoint_id.is_some() {
            continue;
        }
        if !cfg.hidden_peers.is_empty()
            && cfg.hidden_peers.iter().any(|h| matches_hidden_peer(prev_dev, h))
        {
            continue;
        }
        if !list.iter().any(|d| d.name.eq_ignore_ascii_case(&prev_dev.name)) {
            let mut offline_dev = prev_dev.clone();
            offline_dev.online = false;
            offline_dev.host_ready = false;
            offline_dev.link_mode = "offline".into();
            offline_dev.rtt_ms = None;
            offline_dev.codec_summary = "设备已离线".into();
            for r in &mut offline_dev.routes {
                r.available = false;
                r.rtt_ms = None;
            }
            list.push(offline_dev);
        }
    }

    // Verify P2P peer liveness concurrently when not already proven reachable via LAN/Tailscale TCP
    if let Some(ref rt) = p2p_rt_opt {
        enum LivenessOutcome {
            Online(TunnelPathStatus),
            Offline,
        }
        let mut probes = tokio::task::JoinSet::new();
        for (idx, dev) in list.iter_mut().enumerate() {
            if dev.is_self {
                continue;
            }
            let matches_active_stream = active_stream_target
                .as_ref()
                .map(|(sname, sep)| {
                    dev.name.eq_ignore_ascii_case(sname)
                        || sep
                            .as_deref()
                            .zip(dev.endpoint_id.as_deref())
                            .map(|(a, b)| a.eq_ignore_ascii_case(b))
                            .unwrap_or(false)
                })
                .unwrap_or(false);
            if matches_active_stream {
                dev.online = true;
                dev.host_ready = true;
                if dev.endpoint_id.is_some() {
                    for r in &mut dev.routes {
                        if r.kind == RouteKind::P2pDirect {
                            r.available = true;
                        }
                    }
                }
                continue;
            }
            let lan_verified = dev
                .routes
                .iter()
                .any(|r| r.kind == RouteKind::LanDirect && r.available);
            let ts_verified = dev.online
                && dev
                    .routes
                    .iter()
                    .any(|r| r.kind == RouteKind::Tailscale && r.available && r.rtt_ms.is_some());
            let norm_liveness = dev.name.to_lowercase();
            let p2p_fresh_measured = is_peer_probe_fresh(&norm_liveness, Duration::from_secs(45))
                && prev_cat_snapshot
                    .get(&norm_liveness)
                    .and_then(|p| p.routes.iter().find(|r| r.kind == RouteKind::P2pDirect))
                    .and_then(|r| r.rtt_ms)
                    .is_some();
            if lan_verified || (ts_verified && p2p_fresh_measured) {
                continue;
            }
            let Some(ep) = dev
                .endpoint_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let ep_owned = ep.to_string();
            let sport = dev.sidecar_port;
            let rt_c = Arc::clone(rt);
            probes.spawn(async move {
                let existing_bridge = rt_c
                    .tunnels
                    .lock()
                    .await
                    .get(&ep_owned)
                    .filter(|b| !b.is_closed())
                    .cloned();
                if let Some(br) = existing_bridge {
                    let local_sp = br.local_tcp_port(sport);
                    let ok_opt = tokio::time::timeout(
                        Duration::from_millis(1200),
                        sidecar_client::fetch_sidecar_health(&br.local_ip, local_sp),
                    )
                    .await
                    .ok()
                    .flatten();
                    if ok_opt.is_some() {
                        return (idx, lan_verified, ts_verified, LivenessOutcome::Online(br.path_status()));
                    }
                    rt_c.drop_tunnel_for_peer(&ep_owned).await;
                }
                match rt_c.probe_peer_liveness(&ep_owned, sport).await {
                    Some(st) => (idx, lan_verified, ts_verified, LivenessOutcome::Online(st)),
                    None => (idx, lan_verified, ts_verified, LivenessOutcome::Offline),
                }
            });
        }

        while let Some(res) = probes.join_next().await {
            let Ok((idx, lan_verified, ts_verified, outcome)) = res else {
                continue;
            };
            let Some(dev) = list.get_mut(idx) else { continue };
            match outcome {
                LivenessOutcome::Online(st) => {
                    dev.online = true;
                    if matches!(dev.os, OsKind::Windows | OsKind::MacOS) {
                        dev.host_ready = true;
                    }
                    if st.is_relay {
                        let st_relay_norm = st
                            .remote_addr
                            .as_deref()
                            .map(normalize_relay_url)
                            .filter(|s| !s.is_empty());
                        let rel_idx = st_relay_norm
                            .as_ref()
                            .and_then(|norm_u| {
                                dev.routes.iter().position(|r| {
                                    r.kind == RouteKind::P2pRelay
                                        && r.relay_url
                                            .as_deref()
                                            .map(normalize_relay_url)
                                            .as_deref()
                                            == Some(norm_u.as_str())
                                })
                            })
                            .or_else(|| dev.routes.iter().position(|r| r.kind == RouteKind::P2pRelay));
                        if let Some(r_rel) = rel_idx.and_then(|i| dev.routes.get_mut(i)) {
                            r_rel.available = !cfg.direct_only;
                            r_rel.rtt_ms = st.rtt_ms;
                            r_rel.link_mode = "relay".into();
                            if let Some(ref addr) = st.remote_addr {
                                r_rel.detail = format!("经 {addr}");
                            }
                        }
                        if let Some(r_dir) = dev.routes.iter_mut().find(|r| r.kind == RouteKind::P2pDirect) {
                            // Reached only through the relay: direct is not usable until a direct
                            // path has carried packets (the background monitor keeps punching).
                            r_dir.available = false;
                            r_dir.rtt_ms = None;
                            r_dir.link_mode = "direct".into();
                            r_dir.label =
                                routing::route_label_for_kind(RouteKind::P2pDirect, "direct", "");
                            r_dir.detail = "正在打洞，暂未打通".into();
                        }
                    } else {
                        if let Some(r_dir) = dev.routes.iter_mut().find(|r| r.kind == RouteKind::P2pDirect) {
                            r_dir.available = true;
                            r_dir.rtt_ms = st.rtt_ms;
                            r_dir.link_mode = st.link_mode.clone();
                            if let Some(ref addr) = st.remote_addr {
                                r_dir.detail = format!("QUIC 直连 · {addr}");
                            }
                        }
                        for r_rel in dev.routes.iter_mut().filter(|r| r.kind == RouteKind::P2pRelay) {
                            r_rel.available = !cfg.direct_only && !r_rel.detail.starts_with("对端尚未");
                        }
                    }
                    if dev.codec_summary == "已配对 · 当前离线" || dev.codec_summary == "设备已离线" {
                        dev.codec_summary = "HEVC 10-bit 4:4:4 · P2P".into();
                    }
                    if let Some(best) = select_best_route_with_relay(
                        &dev.routes,
                        dev.preferred_route,
                        dev.preferred_relay_url.as_deref(),
                    )
                    .cloned()
                    {
                        apply_selected_route(dev, best);
                    }
                    record_peer_probe_time(&dev.name.to_lowercase());
                }
                LivenessOutcome::Offline => {
                    if lan_verified || ts_verified {
                        // Peer already confirmed online via Tailscale or LAN: mark only P2P unavailable
                        // instead of overwriting the peer as offline.
                        for r in &mut dev.routes {
                            if matches!(r.kind, RouteKind::P2pDirect | RouteKind::P2pRelay) {
                                r.available = false;
                                r.rtt_ms = None;
                            }
                        }
                        if let Some(best) = select_best_route_with_relay(
                            &dev.routes,
                            dev.preferred_route,
                            dev.preferred_relay_url.as_deref(),
                        )
                        .cloned()
                        {
                            apply_selected_route(dev, best);
                        }
                        record_peer_probe_time(&dev.name.to_lowercase());
                    } else {
                        dev.online = false;
                        dev.host_ready = false;
                        dev.link_mode = "offline".into();
                        dev.rtt_ms = None;
                        dev.codec_summary = "设备已离线".into();
                        for r in &mut dev.routes {
                            r.available = false;
                            r.rtt_ms = None;
                        }
                    }
                }
            }
        }
    }

    // Preserve recently probed (<= 60s) P2P/Relay RTTs for online peers when fresh discovery hasn't dialed yet,
    // EXCEPT never restore stale P2pDirect RTT if the peer's live bridge is currently on Relay.
    let live_relay_eps: std::collections::HashSet<String> = {
        let mut set = std::collections::HashSet::new();
        if let Some(rt) = state.p2p.lock().await.clone() {
            let tunnels = rt.tunnels.lock().await;
            for (ep, br) in tunnels.iter() {
                if !br.is_closed() && br.path_status().is_relay {
                    set.insert(ep.clone());
                }
            }
        }
        set
    };
    for dev in &mut list {
        if dev.is_self || !dev.online {
            continue;
        }
        let norm = dev.name.to_lowercase();
        let fresh = is_peer_probe_fresh(&norm, Duration::from_secs(60));
        let ep_on_relay = dev
            .endpoint_id
            .as_deref()
            .map(|ep| live_relay_eps.contains(ep))
            .unwrap_or(false);
        if fresh {
            if let Some(prev) = prev_cat_snapshot.get(&norm) {
                for r in &mut dev.routes {
                    if r.rtt_ms.is_none()
                        && matches!(r.kind, RouteKind::P2pDirect | RouteKind::P2pRelay)
                    {
                        if r.kind == RouteKind::P2pDirect && ep_on_relay {
                            continue;
                        }
                        if let Some(old_r) = prev.routes.iter().find(|pr| {
                            pr.kind == r.kind
                                && pr.rtt_ms.is_some()
                                && (r.kind != RouteKind::P2pRelay
                                    || r.relay_url.as_deref().map(normalize_relay_url)
                                        == pr.relay_url.as_deref().map(normalize_relay_url))
                        }) {
                            r.rtt_ms = old_r.rtt_ms;
                            if r.kind == RouteKind::P2pDirect {
                                // Preserve relay-fallback truth too so we never stamp a Relay RTT onto "direct"
                                r.link_mode = old_r.link_mode.clone();
                                if !old_r.detail.is_empty() {
                                    r.detail = old_r.detail.clone();
                                }
                                if !old_r.label.is_empty() {
                                    r.label = old_r.label.clone();
                                }
                            }
                        }
                    }
                }
                if let Some(best) = select_best_route_with_relay(
                    &dev.routes,
                    dev.preferred_route,
                    dev.preferred_relay_url.as_deref(),
                )
                .cloned()
                {
                    apply_selected_route(dev, best);
                }
            }
        }
    }

    // Live path truth from the background monitor wins over anything restored or probed above.
    if let Some(rt) = state.p2p.lock().await.clone() {
        for dev in &mut list {
            if dev.is_self || !dev.online {
                continue;
            }
            overlay_monitor_paths(dev, &rt);
            reselect_active_route(dev);
        }
    }

    // Backfill cached MAC addresses onto any peer entry whose fresh announcement omitted them
    // so offline known peers and Tailscale-discovered peers retain Wake-on-LAN capability.
    for dev in &mut list {
        if dev.is_self || !dev.mac_addrs.is_empty() {
            continue;
        }
        if let Some(ep) = dev.endpoint_id.as_deref() {
            if let Some(kp) = cfg
                .known_peers
                .iter()
                .find(|k| k.endpoint_id.eq_ignore_ascii_case(ep) && !k.mac_addrs.is_empty())
            {
                dev.mac_addrs = kp.mac_addrs.clone();
                continue;
            }
        }
        if let Some(prev) = prev_cat_snapshot.get(&dev.name.to_lowercase()) {
            if !prev.mac_addrs.is_empty() {
                dev.mac_addrs = prev.mac_addrs.clone();
            }
        }
    }

    // Auto-remember online P2P workspace peers into known_peers so they remain visible in grayscale when offline
    let mut updated_cfg_for_rt: Option<WorkspaceConfig> = None;
    if let Ok(mut cfg_guard) = state.workspace_cfg.lock() {
        let mut cfg_dirty = false;
        for dev in &list {
            if dev.is_self || !dev.online {
                continue;
            }
            let Some(ep) = dev
                .endpoint_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            if cfg_guard
                .hidden_peers
                .iter()
                .any(|h| matches_hidden_peer(dev, h))
            {
                continue;
            }
            let existing_idx = cfg_guard
                .known_peers
                .iter()
                .position(|k| k.endpoint_id.eq_ignore_ascii_case(ep));
            let existing_ref = existing_idx.map(|i| &cfg_guard.known_peers[i]);
            let mut merged_macs: Vec<String> = Vec::new();
            for raw_mac in dev
                .mac_addrs
                .iter()
                .chain(existing_ref.into_iter().flat_map(|e| e.mac_addrs.iter()))
            {
                if let Some(bytes) = fastdesk_p2p::wol::normalize_mac(raw_mac) {
                    let formatted = fastdesk_p2p::wol::format_mac(&bytes);
                    if !merged_macs.contains(&formatted) {
                        merged_macs.push(formatted);
                        if merged_macs.len() >= 6 {
                            break;
                        }
                    }
                }
            }
            let candidate = KnownPeer {
                endpoint_id: ep.to_string(),
                name: dev.name.clone(),
                os: dev.os,
                direct_addrs: dev.direct_addrs.clone(),
                relay_url: dev
                    .relay_url
                    .clone()
                    .or_else(|| existing_ref.and_then(|e| e.relay_url.clone())),
                media_port: if dev.media_port > 0 { dev.media_port } else { 37989 },
                sidecar_port: if dev.sidecar_port > 0 {
                    dev.sidecar_port
                } else {
                    27995
                },
                ssh_user: dev
                    .ssh_user
                    .clone()
                    .or_else(|| existing_ref.and_then(|e| e.ssh_user.clone())),
                mac_addrs: merged_macs,
            };
            match existing_idx {
                Some(i) if cfg_guard.known_peers[i] != candidate => {
                    cfg_guard.known_peers[i] = candidate;
                    cfg_dirty = true;
                }
                None => {
                    cfg_guard.known_peers.push(candidate);
                    cfg_dirty = true;
                }
                _ => {}
            }
        }
        if cfg_dirty {
            let _ = persist_workspace_config(&cfg_guard);
            updated_cfg_for_rt = Some(cfg_guard.clone());
        }
    }
    if let (Some(updated_cfg), Some(rt)) = (updated_cfg_for_rt, p2p_rt_opt.as_ref()) {
        *rt.cfg.lock().await = updated_cfg;
    }

    if !list.iter().any(|d| d.is_self) {
        let (local_ep, local_direct_addrs) = if let Some(rt) = state.p2p.lock().await.clone() {
            (Some(rt.canonical_host_endpoint_id()), rt.node.direct_addrs())
        } else {
            (None, Vec::new())
        };
        let (media_ready, _media_engine, media_port, phys_ip, local_macs) =
            tauri::async_runtime::spawn_blocking(|| {
                let (ready, eng, port) = detect_local_media_status();
                let ip = fastdesk_transport::net_bypass::inspect_network_bypass()
                    .primary_nic
                    .map(|n| n.ip.to_string())
                    .unwrap_or_default();
                let macs = fastdesk_p2p::wol::collect_local_mac_addrs();
                (ready, eng, port, ip, macs)
            })
            .await
            .unwrap_or((false, "none", 37989, String::new(), Vec::new()));
        let local_os = match std::env::consts::OS {
            "macos" => OsKind::MacOS,
            "windows" => OsKind::Windows,
            "linux" => OsKind::Linux,
            _ => OsKind::Unknown,
        };
        let self_ip = if !phys_ip.is_empty() {
            phys_ip
        } else {
            local_ep.clone().unwrap_or_else(|| "127.0.0.1".into())
        };
        let self_summary = if media_ready {
            "本机已就绪 · 支持低延迟远程连接".to_string()
        } else {
            "本机远程服务初始化中".to_string()
        };
        list.push(PeerDevice {
            id: local_ep.clone().unwrap_or_else(|| "local-self".into()),
            name: cfg.device_name.clone(),
            os: local_os,
            ip: self_ip,
            media_port,
            sidecar_port: 27995,
            online: true,
            is_self: true,
            host_ready: media_ready,
            codec_summary: self_summary,
            transport_kind: "P2P".into(),
            link_mode: "local".into(),
            relay_region: String::new(),
            rtt_ms: Some(1),
            endpoint_id: local_ep,
            direct_addrs: local_direct_addrs,
            relay_url: None,
            ssh_user: None,
            routes: Vec::new(),
            preferred_route: RouteKind::Auto,
            preferred_relay_url: None,
            mac_addrs: local_macs,
        });
    }

    list.sort_by(|a, b| {
        let rank = |d: &PeerDevice| -> u8 {
            if !d.is_self && d.host_ready {
                0
            } else if !d.is_self && d.online {
                1
            } else if d.is_self {
                2
            } else {
                3
            }
        };
        rank(a).cmp(&rank(b)).then_with(|| a.name.cmp(&b.name))
    });
    if let Ok(mut map) = state.peer_links.lock() {
        for d in &list {
            for r in &d.routes {
                if !r.target.is_empty() && r.kind != RouteKind::P2pRelay {
                    let reg = if !r.relay_region.is_empty() {
                        r.relay_region.clone()
                    } else {
                        d.relay_region.clone()
                    };
                    map.insert(r.target.clone(), (r.link_mode.clone(), reg));
                }
            }
            map.insert(d.ip.clone(), (d.link_mode.clone(), d.relay_region.clone()));
        }
    }
    // Discovery can outlive a route selection. Read preferences at publication
    // time, keeping the same lock order as the setter and probe completion.
    if let Ok(latest) = state.workspace_cfg.lock() {
        if let Ok(mut cat) = state.peer_catalog.lock() {
            cat.clear();
            for dev in &mut list {
                let key = dev.name.to_lowercase();
                sync_route_preference(dev, &latest, &key);
                cat.insert(key, dev.clone());
            }
        }
    }
    list
}

#[tauri::command]
async fn discover_devices(state: State<'_, AppState>) -> Result<Vec<PeerDevice>, String> {
    Ok(refresh_catalog_inner(&state).await)
}

fn sync_route_preference(dev: &mut PeerDevice, cfg: &WorkspaceConfig, key: &str) {
    if dev.is_self {
        return;
    }
    let kind = cfg
        .peer_route_prefs
        .get(key)
        .copied()
        .unwrap_or(RouteKind::Auto);
    let relay = cfg
        .peer_relay_prefs
        .get(key)
        .map(|u| normalize_relay_url(u))
        .filter(|u| kind == RouteKind::P2pRelay && !u.is_empty());
    if dev.preferred_route != kind || dev.preferred_relay_url != relay {
        dev.preferred_route = kind;
        dev.preferred_relay_url = relay;
        reselect_active_route(dev);
    }
}

#[tauri::command]
async fn set_peer_route_preference(
    state: State<'_, AppState>,
    peer_name: String,
    route_kind: RouteKind,
    relay_url: Option<String>,
) -> Result<WorkspaceConfig, String> {
    let key = peer_name.trim().to_lowercase();
    if key.is_empty() {
        return Err("无效的设备名".into());
    }
    let norm_relay = relay_url
        .as_deref()
        .map(normalize_relay_url)
        .filter(|u| !u.is_empty());
    let mut saved = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
    let mut next_cfg = saved.clone();
    if route_kind == RouteKind::Auto {
        next_cfg.peer_route_prefs.remove(&key);
    } else {
        next_cfg.peer_route_prefs.insert(key.clone(), route_kind);
    }
    if let Some(url) = norm_relay.filter(|_| route_kind == RouteKind::P2pRelay) {
        next_cfg.peer_relay_prefs.insert(key.clone(), url);
    } else {
        next_cfg.peer_relay_prefs.remove(&key);
    }
    persist_workspace_config(&next_cfg)?;
    *saved = next_cfg.clone();
    if let Ok(mut cat) = state.peer_catalog.lock() {
        if let Some(dev) = cat.get_mut(&key) {
            sync_route_preference(dev, &next_cfg, &key);
        }
    }
    Ok(next_cfg)
}

#[tauri::command]
async fn set_auto_switch_better_route(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<WorkspaceConfig, String> {
    let next_cfg = {
        let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
        let mut next = cfg.clone();
        next.auto_switch_better_route = enabled;
        persist_workspace_config(&next)?;
        *cfg = next.clone();
        next
    };
    let _ = app.emit("fastdesk-auto-switch-changed", enabled);
    Ok(next_cfg)
}

async fn probe_peer_routes_inner(
    state: &AppState,
    peer_key: &str,
    live_p2p_probe: bool,
    force_relay_probe: bool,
) -> Result<Vec<RouteCandidate>, String> {
    let mut dev = {
        let cat = state.peer_catalog.lock().map_err(|e| e.to_string())?;
        routing::find_peer_in_catalog(&cat, peer_key)
    };
    if dev.is_none() {
        let _ = refresh_catalog_inner(state).await;
        let cat = state.peer_catalog.lock().map_err(|e| e.to_string())?;
        dev = routing::find_peer_in_catalog(&cat, peer_key);
    }
    let mut dev = dev.ok_or_else(|| format!("未找到设备 {peer_key}"))?;
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let norm_name = dev.name.to_lowercase();

    // 1. Collect all private direct address hints for LAN probing
    let mut all_addrs = dev.direct_addrs.clone();
    for r in &dev.routes {
        for a in &r.direct_addrs {
            if !all_addrs.contains(a) {
                all_addrs.push(a.clone());
            }
        }
    }
    let mport = dev.media_port;
    let sport = dev.sidecar_port;
    let lan_peer_name = dev.name.clone();
    let self_ipv4s: Vec<std::net::Ipv4Addr> = state
        .peer_catalog
        .lock()
        .map(|cat| {
            let mut ips = Vec::new();
            for d in cat.values().filter(|d| d.is_self) {
                for raw in d.direct_addrs.iter().chain(std::iter::once(&d.ip)) {
                    let host = raw
                        .rsplit_once(':')
                        .map(|(h, _)| h)
                        .unwrap_or(raw)
                        .trim()
                        .trim_matches(['[', ']']);
                    if let Ok(v4) = host.parse::<std::net::Ipv4Addr>() {
                        if !ips.contains(&v4) {
                            ips.push(v4);
                        }
                    }
                }
            }
            ips
        })
        .unwrap_or_default();

    // Run LAN probe & Tailscale probe concurrently
    let lan_fut = tauri::async_runtime::spawn_blocking(move || {
        probe_fast_lan_candidate_verified(
            &all_addrs,
            mport,
            sport,
            Some(&lan_peer_name),
            &self_ipv4s,
        )
    });
    let ts_enabled = cfg.enable_tailscale_fallback;
    let ts_name = norm_name.clone();
    let ts_fut = tauri::async_runtime::spawn_blocking(move || {
        if !ts_enabled {
            return None;
        }
        probe_single_tailscale_peer(&ts_name)
            .and_then(|p| p.routes.into_iter().find(|r| r.kind == RouteKind::Tailscale))
    });

    // Check active session bridge or Core QUIC session so we avoid redialing an active iroh path
    let active_bridge_info = state.meta.lock().ok().and_then(|g| {
        let m = g.as_ref()?;
        if m.peer_name.to_lowercase() != norm_name {
            return None;
        }
        m._bridge
            .as_ref()
            .map(|b| (b.dial_mode(), b.path_status(), b.host_endpoint_id.clone()))
    });
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let active_core_info = state.meta.lock().ok().and_then(|g| {
        let m = g.as_ref()?;
        if m.peer_name.to_lowercase() != norm_name {
            return None;
        }
        let c = m.core.as_ref()?;
        let st = fastdesk_p2p::tunnel::inspect_connection_path(&c.client.current_connection());
        Some((m.active_route_kind, st, c.host_ep_id.clone()))
    });
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let active_core_info: Option<(RouteKind, TunnelPathStatus, String)> = None;
    let active_meta_relay: Option<String> = state.meta.lock().ok().and_then(|g| {
        let m = g.as_ref()?;
        if m.peer_name.to_lowercase() != norm_name {
            return None;
        }
        m.active_relay_url.clone()
    });

    let ep_opt = dev.endpoint_id.clone();
    let direct_only = cfg.direct_only;
    let peer_is_live_or_active = dev.online || active_bridge_info.is_some() || active_core_info.is_some();
    let active_bridge_is_relay = active_bridge_info
        .as_ref()
        .map(|(dm, st, _)| *dm == TunnelDialMode::RelayOnly || st.is_relay)
        .unwrap_or(false);
    let active_core_is_relay = active_core_info
        .as_ref()
        .map(|(rk, st, _)| *rk == RouteKind::P2pRelay || st.is_relay)
        .unwrap_or(false);

    // Probe P2P direct & all enabled relays concurrently
    let p2p_direct_fut = async {
        let Some(ref ep) = ep_opt else {
            return RouteCandidate {
                id: "p2p_direct".into(),
                kind: RouteKind::P2pDirect,
                label: "FastDesk P2P".into(),
                target: String::new(),
                detail: "同步工作区密钥后启用免 Tailscale 打洞".into(),
                link_mode: "direct".into(),
                available: false,
                rtt_ms: None,
                media_port: mport,
                sidecar_port: sport,
                relay_url: None,
                relay_region: String::new(),
                direct_addrs: Vec::new(),
            };
        };
        if let Some((dm, st, b_ep)) = active_bridge_info.clone() {
            if &b_ep == ep && dm != TunnelDialMode::RelayOnly && !st.is_relay {
                return RouteCandidate {
                    id: "p2p_direct".into(),
                    kind: RouteKind::P2pDirect,
                    label: routing::route_label_for_kind(RouteKind::P2pDirect, &st.link_mode, ""),
                    target: ep.clone(),
                    detail: st
                        .remote_addr
                        .unwrap_or_else(|| "当前活跃 QUIC 直连".into()),
                    link_mode: st.link_mode,
                    available: true,
                    rtt_ms: st.rtt_ms,
                    media_port: mport,
                    sidecar_port: sport,
                    relay_url: cfg.primary_relay_url(),
                    relay_region: "p2p-direct".into(),
                    direct_addrs: dev.direct_addrs.clone(),
                };
            }
        }
        if let Some((_, st, c_ep)) = active_core_info.clone() {
            if &c_ep == ep && !st.is_relay {
                return RouteCandidate {
                    id: "p2p_direct".into(),
                    kind: RouteKind::P2pDirect,
                    label: routing::route_label_for_kind(RouteKind::P2pDirect, &st.link_mode, ""),
                    target: ep.clone(),
                    detail: st
                        .remote_addr
                        .unwrap_or_else(|| "当前活跃 Core QUIC 直连".into()),
                    link_mode: st.link_mode,
                    available: true,
                    rtt_ms: st.rtt_ms,
                    media_port: mport,
                    sidecar_port: sport,
                    relay_url: cfg.primary_relay_url(),
                    relay_region: "p2p-direct".into(),
                    direct_addrs: dev.direct_addrs.clone(),
                };
            }
        }
        // When streaming on Core Relay (owned_relay_ep), rt.node.endpoint is idle and can safely
        // run a non-disruptive DirectPreferred NAT probe without disturbing the active stream.
        // The background monitor already keeps a probe connection to this peer; only dial a
        // throwaway one when it has no fresh view yet.
        let monitor_has_view = match state.p2p.lock().await.clone() {
            Some(rt) => rt.path_report(ep).is_some(),
            None => false,
        };
        if live_p2p_probe && !monitor_has_view && (!active_bridge_is_relay || active_core_is_relay)
        {
            if let Ok(rt) = ensure_p2p_runtime(state).await {
                if let Ok(Ok(pw)) = tokio::time::timeout(
                    Duration::from_millis(3600),
                    rt.prewarm_tunnel_for_peer_via_relay(ep, TunnelDialMode::DirectPreferred, None),
                )
                .await
                {
                    let st = pw.status.clone();
                    if !st.is_relay {
                        rt.store_prewarmed_tunnel(pw).await;
                        return RouteCandidate {
                            id: "p2p_direct".into(),
                            kind: RouteKind::P2pDirect,
                            label: routing::route_label_for_kind(
                                RouteKind::P2pDirect,
                                &st.link_mode,
                                "",
                            ),
                            target: ep.clone(),
                            detail: st
                                .remote_addr
                                .map(|a| format!("QUIC 直连 · {a}"))
                                .unwrap_or_else(|| "QUIC 直连已就绪".into()),
                            link_mode: st.link_mode,
                            available: true,
                            rtt_ms: st.rtt_ms,
                            media_port: mport,
                            sidecar_port: sport,
                            relay_url: cfg.primary_relay_url(),
                            relay_region: "p2p-direct".into(),
                            direct_addrs: dev.direct_addrs.clone(),
                        };
                    }
                    // Keep the relay landing alive as the monitor's probe so punching continues.
                    if let Some(pw) = rt.adopt_path_probe(pw).await {
                        pw.close();
                    }
                    return RouteCandidate {
                        id: "p2p_direct".into(),
                        kind: RouteKind::P2pDirect,
                        label: routing::route_label_for_kind(RouteKind::P2pDirect, "direct", ""),
                        target: ep.clone(),
                        detail: "正在打洞，暂未打通".into(),
                        link_mode: "direct".into(),
                        available: false,
                        rtt_ms: None,
                        media_port: mport,
                        sidecar_port: sport,
                        relay_url: cfg.primary_relay_url(),
                        relay_region: "p2p-direct".into(),
                        direct_addrs: dev.direct_addrs.clone(),
                    };
                }
            }
        }
        let mut cached_cand = dev
            .routes
            .iter()
            .find(|r| r.kind == RouteKind::P2pDirect)
            .cloned()
            .unwrap_or_else(|| RouteCandidate {
                id: "p2p_direct".into(),
                kind: RouteKind::P2pDirect,
                label: "FastDesk P2P".into(),
                target: ep.clone(),
                detail: if active_core_is_relay || active_bridge_is_relay {
                    "可尝试 QUIC 直连打洞（当前会话走中继）".into()
                } else {
                    "QUIC 打洞直连（端到端加密）".into()
                },
                link_mode: "direct".into(),
                available: peer_is_live_or_active,
                rtt_ms: None,
                media_port: mport,
                sidecar_port: sport,
                relay_url: cfg.primary_relay_url(),
                relay_region: "p2p-direct".into(),
                direct_addrs: dev.direct_addrs.clone(),
            });
        if !peer_is_live_or_active {
            cached_cand.available = false;
        } else if active_core_is_relay || active_bridge_is_relay {
            cached_cand.available = false;
            cached_cand.rtt_ms = None;
            cached_cand.link_mode = "direct".into();
            cached_cand.label = routing::route_label_for_kind(RouteKind::P2pDirect, "direct", "");
            cached_cand.detail = "当前会话经中继，直连暂未打通".into();
        } else if cached_cand.rtt_ms.is_none() {
            // Never offer an unmeasured direct route; the live overlay below fills it in.
            cached_cand.available = false;
        }
        cached_cand
    };

    let p2p_relay_fut = async {
        let Some(ref ep) = ep_opt else {
            return Vec::new();
        };
        let enabled_relays = cfg.enabled_relay_servers();
        if direct_only || enabled_relays.is_empty() {
            return vec![RouteCandidate {
                id: "p2p_relay".into(),
                kind: RouteKind::P2pRelay,
                label: "加密中继 (Relay)".into(),
                target: ep.clone(),
                detail: if direct_only {
                    "工作区已开启「仅限纯直连」".into()
                } else {
                    "未启用任何中继服务器".into()
                },
                link_mode: "relay".into(),
                available: false,
                rtt_ms: None,
                media_port: mport,
                sidecar_port: sport,
                relay_url: None,
                relay_region: String::new(),
                direct_addrs: Vec::new(),
            }];
        }

        let urls: Vec<String> = enabled_relays
            .iter()
            .map(|r| normalize_relay_url(&r.url))
            .filter(|u| !u.is_empty())
            .collect();
        let (probed_rtts, peer_ann_relays, peer_sole_relay) =
            if let Ok(rt) = ensure_p2p_runtime(state).await {
                let rtts = rt.probe_enabled_relays_cached(force_relay_probe).await;
                let (ann_list, ann_sole) = {
                    let cache = rt.cached_peers.lock().await;
                    cache
                        .iter()
                        .find(|(a, _)| a.endpoint_id == *ep)
                        .map(|(a, _)| {
                            (
                                a.relay_urls
                                    .iter()
                                    .map(|u| normalize_relay_url(u))
                                    .filter(|u| !u.is_empty())
                                    .collect::<Vec<_>>(),
                                a.relay_url
                                    .as_deref()
                                    .map(normalize_relay_url)
                                    .filter(|u| !u.is_empty()),
                            )
                        })
                        .unwrap_or_default()
                };
                (rtts, ann_list, ann_sole)
            } else {
                (
                    fastdesk_p2p::tunnel::probe_relay_urls_rtt(&urls, None).await,
                    Vec::new(),
                    None,
                )
            };

        let active_relay_info: Option<(Option<String>, Option<u32>)> =
            if let Some((rk, st, c_ep)) = active_core_info.clone() {
                if &c_ep == ep && (rk == RouteKind::P2pRelay || st.is_relay) {
                    let u = st
                        .remote_addr
                        .as_deref()
                        .map(normalize_relay_url)
                        .filter(|s| !s.is_empty())
                        .or_else(|| active_meta_relay.as_deref().map(normalize_relay_url));
                    Some((u, st.rtt_ms))
                } else {
                    None
                }
            } else if let Some((dm, st, b_ep)) = active_bridge_info.clone() {
                if &b_ep == ep && (dm == TunnelDialMode::RelayOnly || st.is_relay) {
                    let u = st
                        .remote_addr
                        .as_deref()
                        .map(normalize_relay_url)
                        .filter(|s| !s.is_empty())
                        .or_else(|| active_meta_relay.as_deref().map(normalize_relay_url));
                    Some((u, st.rtt_ms))
                } else {
                    None
                }
            } else {
                None
            };

        let mut cands = Vec::new();
        for (idx, entry) in enabled_relays.iter().enumerate() {
            let norm = normalize_relay_url(&entry.url);
            let is_active_server = active_relay_info
                .as_ref()
                .map(|(act_u, _)| match act_u {
                    Some(u) => u == &norm,
                    None => idx == 0,
                })
                .unwrap_or(false);
            let probed_rtt = probed_rtts.get(&norm).copied().flatten();
            let eff_rtt = if is_active_server {
                active_relay_info
                    .as_ref()
                    .and_then(|(_, quic_rtt)| *quic_rtt)
                    .or(probed_rtt)
            } else {
                probed_rtt
            };
            let peer_supports = if !peer_ann_relays.is_empty() {
                peer_ann_relays.iter().any(|u| u == &norm)
                    || peer_sole_relay.as_deref() == Some(norm.as_str())
            } else if let Some(ref sole) = peer_sole_relay {
                sole == &norm || norm == normalize_relay_url(DEFAULT_PUBLIC_RELAY_URL)
            } else {
                true
            };
            let detail = if !peer_is_live_or_active {
                "设备当前离线".into()
            } else if is_active_server {
                "当前活跃加密中继".into()
            } else if !peer_supports {
                format!("对端尚未启用此中继 ({norm})")
            } else if eff_rtt.is_none() {
                format!("中继响应超时 · 可尝试切换 ({norm})")
            } else if entry.builtin && norm == normalize_relay_url(DEFAULT_PUBLIC_RELAY_URL) {
                "经 FastDesk 深圳默认中继（端到端加密）".into()
            } else {
                format!("经中继节点 {norm}")
            };
            cands.push(RouteCandidate {
                id: format!("p2p_relay:{norm}"),
                kind: RouteKind::P2pRelay,
                label: format!("中继 · {}", entry.label),
                target: ep.clone(),
                detail,
                link_mode: "relay".into(),
                available: peer_is_live_or_active && (peer_supports || is_active_server),
                rtt_ms: eff_rtt,
                media_port: mport,
                sidecar_port: sport,
                relay_url: Some(norm),
                relay_region: if !entry.region.is_empty() {
                    entry.region.clone()
                } else {
                    entry.label.clone()
                },
                direct_addrs: Vec::new(),
            });
        }
        cands.sort_by(|a, b| {
            b.available
                .cmp(&a.available)
                .then_with(|| {
                    a.rtt_ms
                        .unwrap_or(u32::MAX)
                        .cmp(&b.rtt_ms.unwrap_or(u32::MAX))
                })
                .then_with(|| a.label.cmp(&b.label))
        });
        cands
    };

    let (lan_res, ts_res, p2p_direct_cand, p2p_relay_cands) =
        tokio::join!(lan_fut, ts_fut, p2p_direct_fut, p2p_relay_fut);

    let mut routes = Vec::new();
    if let Ok(lan_c) = lan_res {
        routes.push(lan_c);
    }
    routes.push(p2p_direct_cand);
    if let Ok(Some(ts_c)) = ts_res {
        routes.push(ts_c);
    } else if let Some(old_ts) = dev.routes.iter().find(|r| r.kind == RouteKind::Tailscale) {
        routes.push(old_ts.clone());
    }
    routes.extend(p2p_relay_cands);

    dev.routes = routes;
    if let Some(rt) = state.p2p.lock().await.clone() {
        overlay_monitor_paths(&mut dev, &rt);
    }
    let routes = dev.routes.clone();
    record_peer_probe_time(&norm_name);
    let latest = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
    sync_route_preference(&mut dev, &latest, &norm_name);
    reselect_active_route(&mut dev);
    if let Ok(mut cat) = state.peer_catalog.lock() {
        cat.insert(norm_name, dev);
    }
    Ok(routes)
}

#[tauri::command]
async fn probe_peer_routes(
    state: State<'_, AppState>,
    peer_key: String,
) -> Result<Vec<RouteCandidate>, String> {
    probe_peer_routes_inner(&state, &peer_key, true, true).await
}

#[tauri::command]
async fn get_active_session_routes(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<Value, String> {
    let meta_snap = state.meta.lock().map_err(|e| e.to_string())?.as_ref().map(|m| {
        (
            m.peer_name.clone(),
            m.active_route_kind,
            m.active_route_label.clone(),
            m.link_mode.clone(),
            m.active_rtt_ms,
            m.active_relay_url.clone(),
            {
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                {
                    m.core.is_some()
                }
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                {
                    false
                }
            },
        )
    });
    let Some((
        peer_name,
        active_kind,
        active_label,
        link_mode,
        active_rtt,
        active_relay_url,
        is_core_session,
    )) = meta_snap
    else {
        return Err("当前没有活跃远控会话".into());
    };
    let routes = if refresh.unwrap_or(false) {
        let active_is_core_relay =
            is_core_session && (active_kind == RouteKind::P2pRelay || link_mode == "relay");
        probe_peer_routes_inner(&state, &peer_name, active_is_core_relay, true).await?
    } else {
        let cached = state
            .peer_catalog
            .lock()
            .ok()
            .and_then(|c| routing::find_peer_in_catalog(&c, &peer_name))
            .map(|d| d.routes);
        match cached {
            Some(r) if !r.is_empty() => r,
            _ => probe_peer_routes_inner(&state, &peer_name, false, true).await?,
        }
    };
    let auto_switch = state
        .workspace_cfg
        .lock()
        .map(|c| c.auto_switch_better_route)
        .unwrap_or(false);
    Ok(json!({
        "peer_name": peer_name,
        "active_route_kind": active_kind.as_str(),
        "active_route_label": active_label,
        "active_relay_url": active_relay_url,
        "link_mode": link_mode,
        "active_rtt_ms": active_rtt,
        "auto_switch_better_route": auto_switch,
        "routes": routes,
    }))
}

#[tauri::command]
async fn check_host_status(
    state: State<'_, AppState>,
    ip: String,
    media_port: u16,
) -> Result<HostServerInfo, String> {
    let (eff_ip, _, eff_mport, _, bridge) =
        resolve_peer_endpoint(&state, &ip, media_port, 27995).await?;
    let https_override = bridge
        .as_ref()
        .map(|b| b.local_tcp_port(media_port.saturating_sub(5)));
    tauri::async_runtime::spawn_blocking(move || {
        fetch_server_info_with_https(&eff_ip, eff_mport, https_override)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn probe_device_rtt(
    state: State<'_, AppState>,
    ip: String,
    media_port: u16,
    sidecar_port: u16,
) -> Result<Value, String> {
    let raw_key = ip.clone();
    let (eff_ip, eff_sport, eff_mport, mut link_mode, bridge_opt) =
        resolve_peer_endpoint(&state, &ip, media_port, sidecar_port).await?;

    // For P2P tunnels, NEVER measure local 127.0.0.1 TCP accept (<1ms lie); read real QUIC path RTT!
    let mut live_ts_region = String::new();
    let probe_res = if let Some(ref br) = bridge_opt {
        let st = br.path_status();
        link_mode = st.link_mode;
        st.rtt_ms
    } else {
        let ip_for_probe = eff_ip.clone();
        let tcp_ms = tauri::async_runtime::spawn_blocking(move || {
            use std::net::ToSocketAddrs;
            let host_fmt = if ip_for_probe.contains(':') && !ip_for_probe.starts_with('[') {
                format!("[{ip_for_probe}]")
            } else {
                ip_for_probe
            };
            for port in [eff_mport, eff_sport] {
                if let Ok(mut addrs) = format!("{host_fmt}:{port}").to_socket_addrs() {
                    if let Some(sock) = addrs.next() {
                        let t0 = Instant::now();
                        if TcpStream::connect_timeout(&sock, Duration::from_millis(750)).is_ok() {
                            let ms = (t0.elapsed().as_millis() as u32).max(1);
                            return Some(ms);
                        }
                    }
                }
            }
            None
        })
        .await
        .map_err(|e| e.to_string())?;
        if eff_ip.starts_with("100.") {
            let ts_ip = eff_ip.clone();
            if let Ok(Some((lm, _, reg))) = tauri::async_runtime::spawn_blocking(move || {
                inspect_live_tailscale_peer(&ts_ip, tcp_ms)
            })
            .await
            {
                if lm != "offline" {
                    link_mode = lm;
                }
                live_ts_region = reg;
            }
        }
        tcp_ms
    };

    if let Some(rtt) = probe_res {
        if let Ok(mut cat) = state.peer_catalog.lock() {
            for (norm_name, dev) in cat.iter_mut() {
                let matched_route = dev.routes.iter_mut().find(|r| {
                    if bridge_opt.is_some() {
                        r.target == raw_key
                            && ((link_mode == "relay" && r.kind == RouteKind::P2pRelay)
                                || (link_mode != "relay" && r.kind == RouteKind::P2pDirect))
                    } else {
                        r.target == raw_key
                    }
                });
                if let Some(r) = matched_route {
                    r.rtt_ms = Some(rtt);
                    r.link_mode = link_mode.clone();
                    r.available = true;
                    if !live_ts_region.is_empty() {
                        r.relay_region = live_ts_region.clone();
                    }
                    dev.online = true;
                    if let Some(best) = select_best_route_with_relay(
                        &dev.routes,
                        dev.preferred_route,
                        dev.preferred_relay_url.as_deref(),
                    )
                    .cloned()
                    {
                        apply_selected_route(dev, best);
                    }
                    record_peer_probe_time(norm_name);
                } else if dev.ip == raw_key {
                    dev.rtt_ms = Some(rtt);
                    dev.link_mode = link_mode.clone();
                    dev.online = true;
                    record_peer_probe_time(norm_name);
                }
            }
        }
    }

    Ok(json!({
        "ok": probe_res.is_some(),
        "rtt_ms": probe_res,
        "link_mode": link_mode,
    }))
}

#[tauri::command]
fn generate_pair_pin() -> String {
    generate_pin()
}

#[tauri::command]
fn reset_peer_pinned_cert(
    state: State<'_, AppState>,
    ip: String,
    media_port: u16,
    extra_ips: Option<Vec<String>>,
) -> bool {
    let https_port = media_port.saturating_sub(5);
    let mut targets: Vec<String> = Vec::new();
    let push_unique = |list: &mut Vec<String>, s: &str| {
        let trimmed = s.trim();
        if !trimmed.is_empty() && !trimmed.starts_with("p2p://") && !list.iter().any(|x| x == trimmed) {
            list.push(trimmed.to_string());
        }
    };
    push_unique(&mut targets, &ip);
    if let Some(extras) = extra_ips {
        for e in extras {
            push_unique(&mut targets, &e);
        }
    }
    if let Ok(cat) = state.peer_catalog.lock() {
        if let Some(dev) = cat.values().find(|d| {
            d.ip == ip
                || d.endpoint_id.as_deref().map(|eid| format!("p2p://{eid}") == ip).unwrap_or(false)
        }) {
            push_unique(&mut targets, &dev.ip);
            for r in &dev.routes {
                push_unique(&mut targets, &r.target);
            }
        }
    }
    let mut cleared = false;
    for t in targets {
        if clear_pinned_cert(&t, https_port) {
            cleared = true;
        }
    }
    cleared
}

#[tauri::command]
async fn pair_host(
    state: State<'_, AppState>,
    ip: String,
    media_port: u16,
    pin: String,
) -> Result<String, String> {
    let (eff_ip, _, eff_mport, _, bridge) =
        resolve_peer_endpoint(&state, &ip, media_port, 27995).await?;
    let https_override = bridge
        .as_ref()
        .map(|b| b.local_tcp_port(media_port.saturating_sub(5)));
    tauri::async_runtime::spawn_blocking(move || {
        pair_with_host_with_https(&eff_ip, eff_mport, &pin, https_override)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn normalize_accent_color(raw: &str) -> String {
    let clean = raw.trim().to_ascii_lowercase();
    match clean.as_str() {
        "blue" | "indigo" | "rose" | "amber" | "emerald" | "cyan" | "graphite" => clean,
        _ => {
            if clean.len() == 7
                && clean.starts_with('#')
                && clean[1..].bytes().all(|b| b.is_ascii_hexdigit())
            {
                clean
            } else {
                "blue".to_string()
            }
        }
    }
}

#[tauri::command]
fn set_app_accent(
    app: AppHandle,
    state: State<'_, AppState>,
    accent: String,
) -> Result<String, String> {
    let clean = normalize_accent_color(&accent);
    {
        let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
        cfg.accent_color = clean.clone();
        persist_workspace_config(&cfg)?;
    }
    let _ = app.emit("fastdesk-accent-changed", clean.clone());
    Ok(clean)
}

fn normalize_surface_color(raw: &str) -> String {
    let clean = raw.trim().to_ascii_lowercase();
    match clean.as_str() {
        "default" | "paper" | "mist" | "sage" | "lavender" | "blush" | "obsidian" => clean,
        _ => {
            if clean.len() == 7
                && clean.starts_with('#')
                && clean[1..].bytes().all(|b| b.is_ascii_hexdigit())
            {
                clean
            } else {
                "default".to_string()
            }
        }
    }
}

fn normalize_language(raw: &str) -> String {
    let clean = raw.trim().to_ascii_lowercase();
    if clean == "en" || clean.starts_with("en-") || clean.starts_with("en_") {
        "en".to_string()
    } else {
        "zh-CN".to_string()
    }
}

fn normalize_ui_zoom(raw: f64) -> f64 {
    if !raw.is_finite() || raw <= 0.0 {
        1.0
    } else {
        ((raw * 20.0).round() / 20.0).clamp(0.8, 1.5)
    }
}

#[tauri::command]
fn set_app_zoom(
    app: AppHandle,
    state: State<'_, AppState>,
    zoom: f64,
) -> Result<f64, String> {
    let clean = normalize_ui_zoom(zoom);
    {
        let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
        cfg.ui_zoom = clean;
        persist_workspace_config(&cfg)?;
    }
    if let Some(main_win) = app.get_webview_window("main") {
        let _ = main_win.set_zoom(clean);
    }
    Ok(clean)
}

#[tauri::command]
fn set_app_surface(
    app: AppHandle,
    state: State<'_, AppState>,
    surface: String,
) -> Result<String, String> {
    let clean = normalize_surface_color(&surface);
    {
        let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
        cfg.surface_color = clean.clone();
        persist_workspace_config(&cfg)?;
    }
    let _ = app.emit("fastdesk-surface-changed", clean.clone());
    Ok(clean)
}

#[tauri::command]
fn set_app_language(
    app: AppHandle,
    state: State<'_, AppState>,
    language: String,
) -> Result<String, String> {
    let clean = normalize_language(&language);
    {
        let mut cfg = state.workspace_cfg.lock().map_err(|e| e.to_string())?;
        cfg.language = clean.clone();
        persist_workspace_config(&cfg)?;
    }
    let _ = app.emit("fastdesk-language-changed", clean.clone());
    Ok(clean)
}

#[tauri::command]
async fn set_app_theme(
    app: AppHandle,
    state: State<'_, AppState>,
    theme: String,
) -> Result<(), String> {
    let mode = parse_theme_int(&theme);
    if let Ok(mut g) = state.theme_mode.lock() {
        *g = mode;
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(main_win) = app.get_webview_window("main") {
            if let Ok(ns) = main_win.ns_window() {
                set_native_window_appearance(ns, mode);
            }
        }
        if let Ok(slot) = state.stream.lock() {
            if let Some(handle) = slot.as_ref() {
                handle.set_appearance(mode);
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Some(main_win) = app.get_webview_window("main") {
            if let Ok(hwnd) = main_win.hwnd() {
                set_native_window_appearance(hwnd.0 as *mut std::ffi::c_void, mode);
            }
        }
        if let Ok(slot) = state.stream.lock() {
            if let Some(handle) = slot.as_ref() {
                handle.set_appearance(mode);
            }
        }
    }
    let _ = app.emit("fastdesk-theme-changed", theme);
    Ok(())
}

#[tauri::command]
fn get_screen_resolution() -> (u32, u32) {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        get_main_screen_pixels()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        (2560, 1600)
    }
}

#[tauri::command]
async fn get_network_status(state: State<'_, AppState>) -> Result<Value, String> {
    let cfg = state.workspace_cfg.lock().unwrap().clone();
    let p2p_online = state.p2p.lock().await.is_some();
    let custom_relay = !cfg.relay_url.trim().is_empty() && !cfg.direct_only;
    if !cfg.passphrase.trim().is_empty() {
        return Ok(json!({
            "relay_region": if cfg.direct_only { "strict-direct" } else if custom_relay { "custom-relay" } else { "p2p-direct" },
            "relay_label": if cfg.direct_only {
                "纯直连模式（已禁用中继）".to_string()
            } else if custom_relay {
                format!("私有中继 ({})", cfg.relay_url)
            } else {
                "P2P 直连".to_string()
            },
            "relay_ip": cfg.relay_url,
            "active": p2p_online || cfg.enable_lan_mdns,
            "mode": "zk-p2p",
        }));
    }
    let (region, active) = tauri::async_runtime::spawn_blocking(get_tailscale_relay_summary)
        .await
        .unwrap_or_else(|_| ("p2p-direct".into(), false));
    Ok(json!({
        "relay_region": region,
        "relay_label": if active { "P2P / 直连优先" } else { "等待配置工作区" },
        "relay_ip": cfg.relay_url,
        "active": active,
        "mode": "direct",
    }))
}

#[tauri::command]
async fn fetch_host_preview(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    refresh: Option<bool>,
) -> Result<Value, String> {
    let (eff_ip, eff_sport) =
        resolve_sidecar_endpoint(&state, &ip, &ip, sidecar_port, 37989).await?;
    sidecar_client::fetch_preview(&eff_ip, eff_sport, refresh.unwrap_or(false), 960).await
}

fn parse_rtsp_port(url: &str) -> Option<u16> {
    let tail = url.rsplit(':').next()?;
    tail.split('/').next()?.parse::<u16>().ok()
}

fn rewrite_rtsp_url_host_port(url: &str, new_host: &str, new_port: u16) -> String {
    let Some((scheme, after_scheme)) = url.split_once("://") else {
        return rewrite_rtsp_url_port(url, new_port);
    };
    let path_start = after_scheme.find('/').unwrap_or(after_scheme.len());
    let path = &after_scheme[path_start..];
    format!("{scheme}://{new_host}:{new_port}{path}")
}

fn rewrite_rtsp_url_port(url: &str, new_port: u16) -> String {
    let Some((scheme_host, rest)) = url.rsplit_once(':') else {
        return url.to_string();
    };
    let digits_len = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if digits_len == 0 {
        return url.to_string();
    }
    format!("{scheme_host}:{new_port}{}", &rest[digits_len..])
}

struct ResolvedSessionRoute {
    eff_ip: String,
    eff_sport: u16,
    eff_mport: u16,
    remote_media_port: u16,
    remote_sidecar_port: u16,
    link_mode: String,
    relay_region: String,
    relay_url: Option<String>,
    route_kind: RouteKind,
    route_label: String,
    rtt_ms: Option<u32>,
    bridge: Option<Arc<TunnelBridge>>,
}

/// A pinned P2P direct route gets this much extra time for iroh to move onto the direct path.
const PINNED_DIRECT_WAIT: Duration = Duration::from_secs(3);
const PINNED_DIRECT_NOT_PUNCHED: &str =
    "P2P 直连暂不可用。线路已锁定，未切换到中继。可在线路菜单中选择「自动」或中继。";

/// A pinned route (anything but Auto) must be available in the catalog; returns why not.
/// Pinned routes never fall back silently to another route.
fn pinned_route_unavailable(
    dev: Option<&PeerDevice>,
    requested: RouteKind,
    pref_relay_url: Option<&str>,
) -> Option<String> {
    if requested == RouteKind::Auto {
        return None;
    }
    let d = dev?;
    let exact = if requested == RouteKind::P2pRelay {
        pref_relay_url
            .and_then(|pu| {
                let pn = normalize_relay_url(pu);
                d.routes.iter().find(|r| {
                    r.kind == RouteKind::P2pRelay
                        && r.relay_url.as_deref().map(normalize_relay_url).as_deref()
                            == Some(pn.as_str())
                })
            })
            .or_else(|| d.routes.iter().find(|r| r.kind == RouteKind::P2pRelay))
    } else {
        d.routes.iter().find(|r| r.kind == requested)
    }?;
    if exact.available {
        return None;
    }
    Some(format!(
        "{} 当前不可用：{}",
        exact.label,
        if exact.detail.is_empty() {
            "目标路径未就绪"
        } else {
            &exact.detail
        }
    ))
}

async fn resolve_route_for_session(
    state: &AppState,
    peer_name: &str,
    fallback_target: &str,
    media_port: u16,
    sidecar_port: u16,
    requested: RouteKind,
) -> Result<ResolvedSessionRoute, String> {
    let mut dev = state
        .peer_catalog
        .lock()
        .ok()
        .and_then(|cat| {
            routing::find_peer_in_catalog(&cat, peer_name)
                .or_else(|| routing::find_peer_in_catalog(&cat, fallback_target))
        });

    if dev.is_none() {
        let _ = refresh_catalog_inner(state).await;
        dev = state.peer_catalog.lock().ok().and_then(|cat| {
            routing::find_peer_in_catalog(&cat, peer_name)
                .or_else(|| routing::find_peer_in_catalog(&cat, fallback_target))
        });
    }

    let ws_cfg = state.workspace_cfg.lock().unwrap().clone();
    let pref_relay_url = dev
        .as_ref()
        .and_then(|d| d.preferred_relay_url.clone())
        .or_else(|| resolve_target_relay_for_peer(&ws_cfg, peer_name, dev.as_ref()));
    let chosen_opt = dev
        .as_ref()
        .and_then(|d| {
            select_best_route_with_relay(&d.routes, requested, pref_relay_url.as_deref()).cloned()
        });

    if let Some(reason) =
        pinned_route_unavailable(dev.as_ref(), requested, pref_relay_url.as_deref())
    {
        return Err(reason);
    }

    if let Some(cand) = chosen_opt {
        let r_mport = if cand.media_port > 0 {
            cand.media_port
        } else {
            media_port
        };
        let r_sport = if cand.sidecar_port > 0 {
            cand.sidecar_port
        } else {
            sidecar_port
        };
        let peer_relay_region = dev
            .as_ref()
            .map(|d| d.relay_region.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "p2p-direct".into());

        match cand.kind {
            RouteKind::LanDirect | RouteKind::Tailscale => {
                let target_ip = cand.target.clone();
                let mut rtt = cand.rtt_ms;
                let mut eff_link_mode = cand.link_mode.clone();
                let mut eff_relay_region = peer_relay_region.clone();
                // Quick RTT & Tailscale live CurAddr refresh when missing or previously cached as idle relay
                if rtt.is_none() || (cand.kind == RouteKind::Tailscale && eff_link_mode == "relay") {
                    let ip_p = target_ip.clone();
                    let probed = tauri::async_runtime::spawn_blocking(move || {
                        probe_host_media(&ip_p, &[r_mport]).map(|(_, _, ms)| ms)
                    })
                    .await
                    .ok()
                    .flatten();
                    if probed.is_some() {
                        rtt = probed;
                    }
                    if cand.kind == RouteKind::Tailscale {
                        let ip_ts = target_ip.clone();
                        if let Ok(Some((live_mode, _, live_reg))) =
                            tauri::async_runtime::spawn_blocking(move || {
                                inspect_live_tailscale_peer(&ip_ts, rtt)
                            })
                            .await
                        {
                            if live_mode != "offline" {
                                eff_link_mode = live_mode;
                            }
                            if !live_reg.is_empty() {
                                eff_relay_region = live_reg;
                            }
                        }
                    }
                }
                let label = routing::route_label_for_kind(
                    cand.kind,
                    &eff_link_mode,
                    &eff_relay_region,
                );
                return Ok(ResolvedSessionRoute {
                    eff_ip: target_ip,
                    eff_sport: r_sport,
                    eff_mport: r_mport,
                    remote_media_port: r_mport,
                    remote_sidecar_port: r_sport,
                    link_mode: eff_link_mode,
                    relay_region: eff_relay_region,
                    relay_url: None,
                    route_kind: cand.kind,
                    route_label: label,
                    rtt_ms: rtt,
                    bridge: None,
                });
            }
            RouteKind::P2pDirect | RouteKind::P2pRelay => {
                let dial_mode = if cand.kind == RouteKind::P2pRelay {
                    TunnelDialMode::RelayOnly
                } else {
                    TunnelDialMode::DirectPreferred
                };
                let cand_relay_override = if cand.kind == RouteKind::P2pRelay {
                    cand.relay_url.clone().or_else(|| pref_relay_url.clone())
                } else {
                    None
                };
                let rt = ensure_p2p_runtime(state).await?;
                // The background monitor's probe connection is already hole-punched: reuse it.
                let from_probe = if cand.kind == RouteKind::P2pDirect {
                    rt.take_path_probe(&cand.target, true).await
                } else {
                    None
                };
                let mut prewarmed = match from_probe {
                    Some(pw) => pw,
                    None => {
                        rt.prewarm_tunnel_for_peer_via_relay(
                            &cand.target,
                            dial_mode,
                            cand_relay_override.as_deref(),
                        )
                        .await?
                    }
                };
                if requested == RouteKind::P2pDirect && prewarmed.status.is_relay {
                    prewarmed.status = fastdesk_p2p::tunnel::wait_for_direct_path(
                        &prewarmed.conn,
                        PINNED_DIRECT_WAIT,
                    )
                    .await;
                    if prewarmed.status.is_relay {
                        if let Some(pw) = rt.adopt_path_probe(prewarmed).await {
                            pw.close();
                        }
                        return Err(PINNED_DIRECT_NOT_PUNCHED.into());
                    }
                }
                let pw_relay_addr = prewarmed
                    .status
                    .remote_addr
                    .as_deref()
                    .map(normalize_relay_url)
                    .filter(|s| !s.is_empty());
                let install_res = rt
                    .install_prewarmed_tunnel_for_stream(prewarmed, r_mport, r_sport)
                    .await;
                let (local_ip, link_mode, rtt_ms, bridge) = match install_res {
                    Ok(v) => v,
                    Err(err) => {
                        // In Auto mode on Windows, if local Hyper-V/WSL2 reserves the remote's UDP
                        // media port block (e.g. 47998-48000), seamlessly fall back to a direct
                        // LAN or Tailscale route which requires zero local loopback UDP binds.
                        if requested == RouteKind::Auto {
                            if let Some(ref d) = dev {
                                if let Some(direct_fb) = d.routes.iter().find(|r| {
                                    r.available
                                        && matches!(r.kind, RouteKind::LanDirect | RouteKind::Tailscale)
                                        && r.link_mode != "relay"
                                }) {
                                    let fb_mport = if direct_fb.media_port > 0 {
                                        direct_fb.media_port
                                    } else {
                                        r_mport
                                    };
                                    let fb_sport = if direct_fb.sidecar_port > 0 {
                                        direct_fb.sidecar_port
                                    } else {
                                        r_sport
                                    };
                                    let fb_label = routing::route_label_for_kind(
                                        direct_fb.kind,
                                        &direct_fb.link_mode,
                                        &direct_fb.relay_region,
                                    );
                                    return Ok(ResolvedSessionRoute {
                                        eff_ip: direct_fb.target.clone(),
                                        eff_sport: fb_sport,
                                        eff_mport: fb_mport,
                                        remote_media_port: fb_mport,
                                        remote_sidecar_port: fb_sport,
                                        link_mode: direct_fb.link_mode.clone(),
                                        relay_region: direct_fb.relay_region.clone(),
                                        relay_url: None,
                                        route_kind: direct_fb.kind,
                                        route_label: fb_label,
                                        rtt_ms: direct_fb.rtt_ms,
                                        bridge: None,
                                    });
                                }
                            }
                        }
                        return Err(err);
                    }
                };
                let eff_sport = bridge.local_tcp_port(r_sport);
                let eff_mport = bridge.local_tcp_port(r_mport);
                let actual_kind = if dial_mode == TunnelDialMode::RelayOnly || link_mode == "relay" {
                    RouteKind::P2pRelay
                } else {
                    RouteKind::P2pDirect
                };
                let active_relay = if actual_kind == RouteKind::P2pRelay {
                    pw_relay_addr.or(cand_relay_override)
                } else {
                    None
                };
                let r_reg = if link_mode == "relay" {
                    "p2p-relay".to_string()
                } else {
                    "p2p-direct".to_string()
                };
                let label = relay_route_label_for_cfg(
                    &ws_cfg,
                    actual_kind,
                    &link_mode,
                    active_relay.as_deref(),
                    &r_reg,
                );
                return Ok(ResolvedSessionRoute {
                    eff_ip: local_ip,
                    eff_sport,
                    eff_mport,
                    remote_media_port: r_mport,
                    remote_sidecar_port: r_sport,
                    link_mode,
                    relay_region: r_reg,
                    relay_url: active_relay,
                    route_kind: actual_kind,
                    route_label: label,
                    rtt_ms,
                    bridge: Some(bridge),
                });
            }
            RouteKind::Auto => {}
        }
    }

    // Fallback: resolve raw target directly (use exclusive stream bridge for non-IP EndpointId targets)
    let fallback_clean = fallback_target.trim();
    if is_loopback_target(fallback_clean) {
        return Err("拒绝访问本机回环地址".into());
    }
    let (eff_ip, eff_sport, eff_mport, link_mode, rtt_live, fb_relay, bridge) =
        if let Ok(parsed) = fallback_clean.trim_matches(&['[', ']'][..]).parse::<IpAddr>() {
            let host_fmt = parsed.to_string();
            let link = state
                .peer_links
                .lock()
                .ok()
                .and_then(|m| m.get(&host_fmt).or_else(|| m.get(fallback_clean)).map(|(lm, _)| lm.clone()))
                .unwrap_or_else(|| "direct".into());
            (host_fmt, sidecar_port, media_port, link, None, None, None)
        } else {
            let rt = ensure_p2p_runtime(state).await?;
            let pw = rt
                .prewarm_tunnel_for_peer_via_relay(
                    fallback_clean,
                    TunnelDialMode::Auto,
                    pref_relay_url.as_deref(),
                )
                .await?;
            let pw_relay = pw
                .status
                .remote_addr
                .as_deref()
                .map(normalize_relay_url)
                .filter(|s| !s.is_empty());
            let (local_ip, lm, rtt_ms, br) = rt
                .install_prewarmed_tunnel_for_stream(pw, media_port, sidecar_port)
                .await?;
            let sp = br.local_tcp_port(sidecar_port);
            let mp = br.local_tcp_port(media_port);
            (local_ip, sp, mp, lm, rtt_ms, pw_relay, Some(br))
        };
    let inferred_kind = if bridge.is_some() {
        if link_mode == "relay" {
            RouteKind::P2pRelay
        } else {
            RouteKind::P2pDirect
        }
    } else if fallback_target.starts_with("100.") {
        RouteKind::Tailscale
    } else {
        RouteKind::LanDirect
    };
    let rtt = rtt_live.or_else(|| dev.as_ref().and_then(|d| d.rtt_ms));
    let active_relay = if inferred_kind == RouteKind::P2pRelay {
        fb_relay.or(pref_relay_url)
    } else {
        None
    };
    let r_reg = if link_mode == "relay" {
        "p2p-relay".into()
    } else {
        dev.as_ref()
            .map(|d| d.relay_region.clone())
            .filter(|s| !s.is_empty() && s != "custom-relay")
            .unwrap_or_else(|| "p2p-direct".into())
    };
    let label = relay_route_label_for_cfg(
        &ws_cfg,
        inferred_kind,
        &link_mode,
        active_relay.as_deref(),
        &r_reg,
    );
    Ok(ResolvedSessionRoute {
        eff_ip,
        eff_sport,
        eff_mport,
        remote_media_port: media_port,
        remote_sidecar_port: sidecar_port,
        link_mode,
        relay_region: r_reg,
        relay_url: active_relay,
        route_kind: inferred_kind,
        route_label: label,
        rtt_ms: rtt,
        bridge,
    })
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
enum PreparedRouteSwitch {
    DirectIp {
        ip: String,
        link_mode: String,
        relay_region: String,
        rtt_ms: Option<u32>,
        remote_media_port: u16,
        remote_sidecar_port: u16,
        kind: RouteKind,
        server_info: HostServerInfo,
    },
    IrohTunnel {
        bridge: Arc<TunnelBridge>,
        local_ip: String,
        eff_sport: u16,
        eff_mport: u16,
        link_mode: String,
        rtt_ms: Option<u32>,
        relay_region: String,
        relay_url: Option<String>,
        kind: RouteKind,
        server_info: HostServerInfo,
    },
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl PreparedRouteSwitch {
    fn close_in_background(self) {
        if let PreparedRouteSwitch::IrohTunnel { bridge, .. } = self {
            tokio::spawn(async move {
                bridge.close().await;
            });
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn execute_route_switch(
    app: &AppHandle,
    state: &AppState,
    target_route: RouteKind,
    target_relay_url: Option<String>,
    auto_triggered: bool,
    expected_session_id: Option<u64>,
    expected_cur_kind: Option<RouteKind>,
) -> Result<Value, String> {
    if target_route == RouteKind::Auto {
        return Err("请指定具体的目标链路".into());
    }

    let target_relay_norm = target_relay_url
        .as_deref()
        .map(normalize_relay_url)
        .filter(|s| !s.is_empty());

    // Snapshot session metadata WITHOUT holding session_op_lock during Stage A network prewarm
    // so the live 120fps stream and UI controls remain 100% responsive while prewarming.
    let (
        session_id,
        peer_name,
        remote_mport,
        remote_sport,
        cur_kind,
        cur_relay_url,
        cur_cfg,
        cur_bridge_snap,
        cur_core_snap,
    ) = {
        let g = state.meta.lock().map_err(|e| e.to_string())?;
        let m = g.as_ref().ok_or_else(|| "当前没有活跃远控会话".to_string())?;
        if let Some(eid) = expected_session_id {
            if m.session_id != eid {
                return Err("会话已切换，取消过期切路".into());
            }
        }
        if let Some(ek) = expected_cur_kind {
            if m.active_route_kind != ek {
                return Err("链路已变化，取消过期自动切路".into());
            }
        }
        (
            m.session_id,
            m.peer_name.clone(),
            m.remote_media_port,
            m.remote_sidecar_port,
            m.active_route_kind,
            m.active_relay_url.clone(),
            m.current_config.clone(),
            m._bridge.clone(),
            m.core.clone(),
        )
    };
    let cur_relay_norm = cur_relay_url
        .as_deref()
        .map(normalize_relay_url)
        .filter(|s| !s.is_empty());

    // FastDesk Core v1 <50ms zero-restart hot path migration (NO encoder/window restart!)
    if let Some(core_sess) = cur_core_snap {
        let same_route = target_route == cur_kind
            && (target_route != RouteKind::P2pRelay
                || target_relay_norm.is_none()
                || target_relay_norm == cur_relay_norm);
        if same_route {
            return Err("当前已在使用该链路".into());
        }
        let target_dial = match target_route {
            RouteKind::P2pRelay => TunnelDialMode::RelayOnly,
            RouteKind::P2pDirect | RouteKind::LanDirect | RouteKind::Tailscale => {
                TunnelDialMode::DirectPreferred
            }
            RouteKind::Auto => TunnelDialMode::Auto,
        };
        let rt = ensure_p2p_runtime(state).await?;
        let relay_hint = if target_route == RouteKind::P2pRelay {
            target_relay_norm.as_deref()
        } else {
            None
        };
        // Stage A: lock-free background pre-dial while current Core path keeps streaming at full fps!
        let dialed = rt
            .connect_core_for_peer_via_relay(&core_sess.host_ep_id, target_dial, relay_hint)
            .await?;
        let (new_conn, new_relay_ep, path_st, _) = dialed.into_parts();
        let path_st = if target_route == RouteKind::P2pDirect && path_st.is_relay {
            let waited =
                fastdesk_p2p::tunnel::wait_for_direct_path(&new_conn, PINNED_DIRECT_WAIT).await;
            if waited.is_relay {
                new_conn.close(0u32.into(), b"direct_not_punched");
                if let Some(ep) = new_relay_ep {
                    ep.close().await;
                }
                return Err("P2P 直连暂不可用，保持当前线路".into());
            }
            waited
        } else {
            path_st
        };

        let _op_guard = state.session_op_lock.lock().await;
        // Re-check session still active after lock-free dial
        let still_same = state
            .meta
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|m| m.session_id == session_id))
            .unwrap_or(false);
        if !still_same {
            new_conn.close(0u32.into(), b"switch_aborted");
            if let Some(ep) = new_relay_ep {
                ep.close().await;
            }
            return Err("会话已结束，取消切路".into());
        }

        let mut next_spec = core_sess
            .spec
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        let next_is_relay = path_st.is_relay || target_route == RouteKind::P2pRelay;
        let next_bitrate = fastdesk_core_proto::abr::AdaptiveBitrateController::for_stream_start(
            cur_cfg.bitrate_kbps,
            next_is_relay,
            path_st.link_mode == "lan",
            path_st.rtt_ms,
        )
        .current_bitrate_kbps();
        next_spec.bitrate_kbps = next_bitrate;
        next_spec.fec_group_size =
            fastdesk_core_proto::control::StreamSpec::sanitize_fec_group_size(
                cur_cfg.fec_group_size,
            );

        let _resumed_hello = core_sess
            .client
            .hot_switch_connection(new_conn, next_spec.clone())
            .await?;
        let _ = core_sess
            .client
            .send_control(fastdesk_core_proto::control::ControlMessage::SetBitrate {
                bitrate_kbps: next_bitrate,
            })
            .await;
        if let Ok(mut sg) = core_sess.spec.lock() {
            *sg = next_spec;
        }
        let prev_ep = core_sess
            .owned_relay_ep
            .lock()
            .ok()
            .and_then(|mut g| std::mem::replace(&mut *g, new_relay_ep));
        if let Some(ep) = prev_ep {
            tauri::async_runtime::spawn(async move {
                ep.close().await;
            });
        }

        let new_link_mode = if target_route == RouteKind::P2pRelay {
            "relay".to_string()
        } else {
            path_st.link_mode.clone()
        };
        let actual_route = if new_link_mode == "relay" {
            RouteKind::P2pRelay
        } else {
            target_route
        };
        let actual_relay = if actual_route == RouteKind::P2pRelay {
            path_st
                .remote_addr
                .as_deref()
                .map(normalize_relay_url)
                .filter(|s| !s.is_empty())
                .or(target_relay_norm.clone())
        } else {
            None
        };
        let new_region = if new_link_mode == "relay" {
            "p2p-relay".to_string()
        } else {
            "p2p-direct".to_string()
        };
        let ws_snap = state.workspace_cfg.lock().unwrap().clone();
        let new_label = relay_route_label_for_cfg(
            &ws_snap,
            actual_route,
            &new_link_mode,
            actual_relay.as_deref(),
            &new_region,
        );
        if let Ok(slot) = state.stream.lock() {
            if let Some(handle) = slot.as_ref() {
                handle.set_route_info(
                    new_link_mode.clone(),
                    new_region.clone(),
                    actual_route.as_str().into(),
                    new_label.clone(),
                    path_st.rtt_ms,
                );
                handle.set_target_bitrate_kbps(next_bitrate);
                if let Some(r) = path_st.rtt_ms {
                    handle.update_core_rtt(r);
                }
            }
        }
        if let Ok(mut g) = state.meta.lock() {
            if let Some(m) = g.as_mut().filter(|m| m.session_id == session_id) {
                m.link_mode = new_link_mode.clone();
                m._relay_region = new_region;
                m.active_route_kind = actual_route;
                m.active_route_label = new_label.clone();
                m.active_rtt_ms = path_st.rtt_ms;
                m.active_relay_url = actual_relay.clone();
                m.last_switch_at = Instant::now();
                if !auto_triggered {
                    m.manual_route_pinned = target_route != RouteKind::Auto;
                }
            }
        }
        let _ = app.emit(
            "fastdesk-route-switched",
            RouteSwitchedEvent {
                route_kind: actual_route,
                route_label: new_label.clone(),
                link_mode: new_link_mode.clone(),
                rtt_ms: path_st.rtt_ms,
                relay_url: actual_relay.clone(),
                bitrate_kbps: next_bitrate,
                auto_triggered,
                seamless: true,
            },
        );
        return Ok(json!({
            "route_kind": actual_route.as_str(),
            "route_label": new_label,
            "relay_url": actual_relay,
            "link_mode": new_link_mode,
            "rtt_ms": path_st.rtt_ms,
            "bitrate_kbps": next_bitrate,
            "seamless": true,
            "core_hot_switched": true,
        }));
    }

    // Fast 0-blackout path: already on an active iroh bridge that natively migrated to direct!
    if target_route == RouteKind::P2pDirect {
        if let Some(ref br) = cur_bridge_snap {
            let st = br.path_status();
            if br.dial_mode() != TunnelDialMode::RelayOnly && !st.is_relay {
                let label = routing::route_label_for_kind(RouteKind::P2pDirect, &st.link_mode, "");
                if let Ok(slot) = state.stream.lock() {
                    if let Some(handle) = slot.as_ref() {
                        handle.set_route_info(
                            st.link_mode.clone(),
                            "p2p-direct".into(),
                            RouteKind::P2pDirect.as_str().into(),
                            label.clone(),
                            st.rtt_ms,
                        );
                    }
                }
                if let Ok(mut g) = state.meta.lock() {
                    if let Some(m) = g.as_mut().filter(|m| m.session_id == session_id) {
                        m.link_mode = st.link_mode.clone();
                        m.active_route_kind = RouteKind::P2pDirect;
                        m.active_route_label = label.clone();
                        m.active_rtt_ms = st.rtt_ms;
                        m.active_relay_url = None;
                        m.last_switch_at = Instant::now();
                    }
                }
                let _ = app.emit(
                    "fastdesk-route-switched",
                    RouteSwitchedEvent {
                        route_kind: RouteKind::P2pDirect,
                        route_label: label.clone(),
                        link_mode: st.link_mode.clone(),
                        rtt_ms: st.rtt_ms,
                        relay_url: None,
                        bitrate_kbps: cur_cfg.bitrate_kbps,
                        auto_triggered,
                        seamless: true,
                    },
                );
                return Ok(json!({
                    "route_kind": RouteKind::P2pDirect.as_str(),
                    "route_label": label,
                    "relay_url": Value::Null,
                    "link_mode": st.link_mode,
                    "rtt_ms": st.rtt_ms,
                    "seamless": true,
                }));
            }
        }
    }
    drop(cur_bridge_snap);

    let same_legacy = target_route == cur_kind
        && (target_route != RouteKind::P2pRelay
            || target_relay_norm.is_none()
            || target_relay_norm == cur_relay_norm);
    if same_legacy {
        return Err("当前已在使用该链路".into());
    }

    // Look up candidate route (refreshing if absent)
    let mut peer_opt = state
        .peer_catalog
        .lock()
        .ok()
        .and_then(|c| routing::find_peer_in_catalog(&c, &peer_name));
    if peer_opt.is_none() {
        let _ = refresh_catalog_inner(state).await;
        peer_opt = state
            .peer_catalog
            .lock()
            .ok()
            .and_then(|c| routing::find_peer_in_catalog(&c, &peer_name));
    }
    let peer = peer_opt.ok_or_else(|| format!("未找到主机 {peer_name} 的路由清单"))?;
    let cand = if target_route == RouteKind::P2pRelay {
        if let Some(ref tr) = target_relay_norm {
            peer.routes
                .iter()
                .find(|r| {
                    r.kind == RouteKind::P2pRelay
                        && r.relay_url
                            .as_deref()
                            .map(normalize_relay_url)
                            .as_deref()
                            == Some(tr.as_str())
                })
                .or_else(|| peer.routes.iter().find(|r| r.kind == RouteKind::P2pRelay))
                .cloned()
        } else {
            peer.routes.iter().find(|r| r.kind == RouteKind::P2pRelay).cloned()
        }
    } else {
        peer.routes.iter().find(|r| r.kind == target_route).cloned()
    }
    .ok_or_else(|| format!("该主机暂不支持 {}", target_route.display_name()))?;
    if !cand.available || cand.target.trim().is_empty() {
        return Err(format!(
            "{} 当前不可用：{}",
            cand.label,
            if cand.detail.is_empty() {
                "路径未就绪"
            } else {
                &cand.detail
            }
        ));
    }

    let eff_remote_mport = if cand.media_port > 0 {
        cand.media_port
    } else {
        remote_mport
    };
    let eff_remote_sport = if cand.sidecar_port > 0 {
        cand.sidecar_port
    } else {
        remote_sport
    };
    let local_dev_name = state
        .workspace_cfg
        .lock()
        .map(|c| c.device_name.clone())
        .unwrap_or_else(|_| "FastDesk-Client".into());

    // ===== STAGE A: LOCK-FREE BACKGROUND PRE-WARM (Old session keeps streaming at 120fps!) =====
    // TunnelBridge binds ephemeral :0 loopback ports, so we can activate the new bridge AND run
    // serverinfo / auto-pairing completely BEFORE touching the live stream!
    let prepared = match target_route {
        RouteKind::LanDirect | RouteKind::Tailscale => {
            let test_ip = cand.target.clone();
            let probe_ip = test_ip.clone();
            let (mut info, actual_rtt) = tauri::async_runtime::spawn_blocking(move || {
                let t0 = Instant::now();
                let info = fetch_server_info_with_https(&probe_ip, eff_remote_mport, None)?;
                let ms = (t0.elapsed().as_millis() as u32).max(1);
                Ok::<(HostServerInfo, u32), String>((info, ms))
            })
            .await
            .map_err(|e| e.to_string())??;

            if !info.paired {
                if let Some((sc_ip, sc_port)) = resolve_managed_sidecar_for_pairing(
                    state,
                    &cur_cfg.host_name,
                    &test_ip,
                    eff_remote_sport,
                    eff_remote_mport,
                )
                .await
                {
                    sidecar_client::auto_pair_via_sidecar_split(
                        &test_ip,
                        eff_remote_mport,
                        &sc_ip,
                        sc_port,
                        &local_dev_name,
                        None,
                    )
                    .await?;
                    let re_ip = test_ip.clone();
                    if let Ok(Ok(fresh_info)) = tauri::async_runtime::spawn_blocking(move || {
                        fetch_server_info_with_https(&re_ip, eff_remote_mport, None)
                    })
                    .await
                    {
                        info = fresh_info;
                    }
                }
            }

            let mut live_mode = cand.link_mode.clone();
            let mut live_region = peer.relay_region.clone();
            if target_route == RouteKind::Tailscale {
                let ip_ts = test_ip.clone();
                if let Ok(Some((lm, _, lreg))) = tauri::async_runtime::spawn_blocking(move || {
                    inspect_live_tailscale_peer(&ip_ts, Some(actual_rtt))
                })
                .await
                {
                    if lm != "offline" {
                        live_mode = lm;
                    }
                    if !lreg.is_empty() {
                        live_region = lreg;
                    }
                }
            }
            PreparedRouteSwitch::DirectIp {
                ip: test_ip,
                link_mode: live_mode,
                relay_region: live_region,
                rtt_ms: Some(actual_rtt),
                remote_media_port: eff_remote_mport,
                remote_sidecar_port: eff_remote_sport,
                kind: target_route,
                server_info: info,
            }
        }
        RouteKind::P2pDirect | RouteKind::P2pRelay => {
            let dial_mode = if target_route == RouteKind::P2pRelay {
                TunnelDialMode::RelayOnly
            } else {
                TunnelDialMode::DirectPreferred
            };
            let leg_relay_ovr = if target_route == RouteKind::P2pRelay {
                cand.relay_url.clone().or(target_relay_norm.clone())
            } else {
                None
            };
            let rt = ensure_p2p_runtime(state).await?;
            let from_probe = if target_route == RouteKind::P2pDirect {
                rt.take_path_probe(&cand.target, true).await
            } else {
                None
            };
            let mut pw = match from_probe {
                Some(pw) => pw,
                None => rt
                    .prewarm_tunnel_for_peer_via_relay(
                        &cand.target,
                        dial_mode,
                        leg_relay_ovr.as_deref(),
                    )
                    .await
                    .map_err(|e| format!("预热 {} 失败（原会话保持不变）：{e}", cand.label))?,
            };
            if target_route == RouteKind::P2pDirect && pw.status.is_relay {
                pw.status =
                    fastdesk_p2p::tunnel::wait_for_direct_path(&pw.conn, PINNED_DIRECT_WAIT).await;
                if pw.status.is_relay {
                    if let Some(pw) = rt.adopt_path_probe(pw).await {
                        pw.close();
                    }
                    return Err("P2P 直连暂不可用，保持当前线路".into());
                }
            }
            let pw_relay_addr = pw
                .status
                .remote_addr
                .as_deref()
                .map(normalize_relay_url)
                .filter(|s| !s.is_empty());
            let r_reg = if pw.status.is_relay {
                "p2p-relay".to_string()
            } else {
                "p2p-direct".to_string()
            };
            // Activate on fresh ephemeral :0 loopback ports right now (zero conflict with live bridge!)
            let br = Arc::new(
                TunnelBridge::activate_prewarmed_strict(pw, eff_remote_mport, eff_remote_sport)
                    .await
                    .map_err(|e| format!("准备 {} 隧道失败（原会话保持不变）：{e}", cand.label))?,
            );
            let local_ip = br.local_ip.clone();
            let eff_sport = br.local_tcp_port(eff_remote_sport);
            let eff_mport = br.local_tcp_port(eff_remote_mport);
            let https_ovr = Some(br.local_tcp_port(eff_remote_mport.saturating_sub(5)));
            let st = br.path_status();

            // Pre-check serverinfo & auto-pair on the new bridge BEFORE interrupting the live video!
            let ip_chk = local_ip.clone();
            let mut info = match tauri::async_runtime::spawn_blocking(move || {
                fetch_server_info_with_https(&ip_chk, eff_mport, https_ovr)
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r)
            {
                Ok(i) => i,
                Err(e) => {
                    tokio::spawn(async move {
                        br.close().await;
                    });
                    return Err(format!("验证 {} 连通性失败（原会话保持不变）：{e}", cand.label));
                }
            };

            if !info.paired {
                if let Err(e) = sidecar_client::auto_pair_via_sidecar_split(
                    &local_ip,
                    eff_mport,
                    &local_ip,
                    eff_sport,
                    &local_dev_name,
                    https_ovr,
                )
                .await
                {
                    tokio::spawn(async move {
                        br.close().await;
                    });
                    return Err(e);
                }
                let re_ip = local_ip.clone();
                if let Ok(Ok(fresh_info)) = tauri::async_runtime::spawn_blocking(move || {
                    fetch_server_info_with_https(&re_ip, eff_mport, https_ovr)
                })
                .await
                {
                    info = fresh_info;
                }
            }

            PreparedRouteSwitch::IrohTunnel {
                bridge: br,
                local_ip,
                eff_sport,
                eff_mport,
                link_mode: st.link_mode,
                rtt_ms: st.rtt_ms,
                relay_region: r_reg,
                relay_url: if target_route == RouteKind::P2pRelay {
                    pw_relay_addr.or(leg_relay_ovr)
                } else {
                    None
                },
                kind: target_route,
                server_info: info,
            }
        }
        RouteKind::Auto => unreachable!(),
    };

    // ===== STAGE B: FAST HOT CUTOVER (~150-350ms via /resume, zero VDD teardown or display flash) =====
    let _op_guard = state.session_op_lock.lock().await;

    let (raw_target, cur_cfg, old_bridge) = {
        let g = state.meta.lock().map_err(|e| e.to_string())?;
        let Some(m) = g.as_ref() else {
            prepared.close_in_background();
            return Err("当前远控会话已关闭".into());
        };
        if m.session_id != session_id || m.active_route_kind != cur_kind {
            prepared.close_in_background();
            return Err("链路已变化，取消过期切路".into());
        }
        (
            m.raw_target.clone(),
            m.current_config.clone(),
            m._bridge.clone(),
        )
    };

    // 1. Stop old clipboard sync & monitor flags, and stop old local Moonlight client
    //    WITHOUT sending /cancel to the host so the virtual display & NVENC pipeline stay hot!
    if let Ok(mut g) = state.meta.lock() {
        if let Some(m) = g.as_mut() {
            m.clip_stop.store(true, Ordering::Relaxed);
            m.monitor_stop.store(true, Ordering::Relaxed);
        }
    }
    let _ = tauri::async_runtime::spawn_blocking(stop_moonlight_sync).await;

    // 2. Unpack already-activated transport & swap into P2pRuntime (defer closing old bridges!)
    let mut bridges_to_close_async: Vec<Arc<TunnelBridge>> = Vec::new();
    if let Some(ob) = old_bridge {
        bridges_to_close_async.push(ob);
    }

    let (
        new_ip,
        new_sport,
        new_mport,
        new_link_mode,
        new_relay_region,
        new_relay_url,
        new_kind,
        new_rtt,
        new_bridge,
        pre_info,
    ) = match prepared {
        PreparedRouteSwitch::DirectIp {
            ip,
            link_mode,
            relay_region,
            rtt_ms,
            remote_media_port,
            remote_sidecar_port,
            kind,
            server_info,
        } => {
            if let Some(ref ep) = peer.endpoint_id {
                if let Some(rt) = state.p2p.lock().await.clone() {
                    if let Some(evicted) = rt.tunnels.lock().await.remove(ep) {
                        bridges_to_close_async.push(evicted);
                    }
                }
            }
            (
                ip,
                remote_sidecar_port,
                remote_media_port,
                link_mode,
                relay_region,
                None,
                kind,
                rtt_ms,
                None,
                server_info,
            )
        }
        PreparedRouteSwitch::IrohTunnel {
            bridge,
            local_ip,
            eff_sport,
            eff_mport,
            link_mode,
            rtt_ms,
            relay_region,
            relay_url,
            kind,
            server_info,
        } => {
            if let Some(rt) = state.p2p.lock().await.clone() {
                let evicted = rt.replace_tunnel_for_stream(Arc::clone(&bridge)).await;
                bridges_to_close_async.extend(evicted);
            }
            (
                local_ip,
                eff_sport,
                eff_mport,
                link_mode,
                relay_region,
                relay_url,
                kind,
                rtt_ms,
                Some(bridge),
                server_info,
            )
        }
    };

    // 3. Auto-adapt bitrate on Relay <-> Direct switch when bitrate is Auto (0)
    let chroma444 = matches!(cur_cfg.preset, QualityPreset::TrueColorOffice);
    let eff_bitrate = if cur_cfg.bitrate_kbps == 0 {
        if new_link_mode == "relay" {
            20_000
        } else if chroma444 {
            160_000
        } else {
            60_000
        }
    } else {
        cur_cfg.bitrate_kbps
    };

    let new_https_override = new_bridge
        .as_ref()
        .map(|b| b.local_tcp_port(eff_remote_mport.saturating_sub(5)));

    // 4. Resume hot host session on the new path (falls back to /launch only if needed)
    let launch_ip = new_ip.clone();
    let tw = cur_cfg.width;
    let th = cur_cfg.height;
    let tfps = cur_cfg.fps;
    let tvd = cur_cfg.virtual_display;
    let mut launched = match tauri::async_runtime::spawn_blocking(move || {
        resume_or_launch_desktop_session_with_https(
            &launch_ip,
            new_mport,
            new_https_override,
            Some(pre_info),
            tw,
            th,
            tfps,
            eff_bitrate,
            tvd,
        )
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r)
    {
        Ok(l) => l,
        Err(e) => {
            if let Some(br) = new_bridge {
                let ep = br.host_endpoint_id.clone();
                if let Some(rt) = state.p2p.lock().await.clone() {
                    let _ = rt.tunnels.lock().await.remove(&ep);
                }
                bridges_to_close_async.push(br);
            }
            tokio::spawn(async move {
                for br in bridges_to_close_async {
                    br.close().await;
                }
            });
            teardown_active_session_locked(app, state, Some(session_id)).await;
            return Err(format!("切换链路恢复画面失败，已关闭当前窗口: {e}"));
        }
    };

    if let Some(ref br) = new_bridge {
        if let Some(rtsp_p) = parse_rtsp_port(&launched.rtsp_session_url) {
            if let Ok(local_rtsp) = br.ensure_tcp_port(rtsp_p).await {
                launched.rtsp_session_url =
                    rewrite_rtsp_url_host_port(&launched.rtsp_session_url, &br.local_ip, local_rtsp);
            }
        }
        let (uv, uc, ua) = br.local_media_udp_ports();
        launched.local_udp_video_port = uv;
        launched.local_udp_control_port = uc;
        launched.local_udp_audio_port = ua;
    }

    let ws_snap = state.workspace_cfg.lock().unwrap().clone();
    let new_label = relay_route_label_for_cfg(
        &ws_snap,
        new_kind,
        &new_link_mode,
        new_relay_url.as_deref(),
        &new_relay_region,
    );

    if let Ok(slot) = state.stream.lock() {
        if let Some(handle) = slot.as_ref() {
            handle.set_route_info(
                new_link_mode.clone(),
                new_relay_region.clone(),
                new_kind.as_str().into(),
                new_label.clone(),
                new_rtt,
            );
            handle.restart_stream(tvd, chroma444, tfps, eff_bitrate, &launched);
        }
    }

    // 5. Commit updated session metadata immediately, then close old bridges & reattach clipboard in background
    let (new_sc_ip, new_sc_port) = (new_ip.clone(), new_sport);
    let new_clip_stop = Arc::new(AtomicBool::new(false));
    let new_mon_stop = Arc::new(AtomicBool::new(false));
    let mut updated_cfg = cur_cfg;
    updated_cfg.host_ip = new_ip.clone();
    updated_cfg.media_port = new_mport;
    updated_cfg.preferred_route = new_kind;

    if let Ok(mut g) = state.meta.lock() {
        *g = Some(ActiveSessionMeta {
            session_id,
            peer_name: peer_name.clone(),
            raw_target,
            host_ip: new_ip,
            https_port: launched.https_port,
            sidecar_ip: new_sc_ip.clone(),
            sidecar_port: new_sc_port,
            remote_media_port: eff_remote_mport,
            remote_sidecar_port: eff_remote_sport,
            clip_stop: Arc::clone(&new_clip_stop),
            monitor_stop: Arc::clone(&new_mon_stop),
            last_privacy: updated_cfg.privacy_screen,
            current_config: updated_cfg,
            link_mode: new_link_mode.clone(),
            _relay_region: new_relay_region,
            active_route_kind: new_kind,
            active_route_label: new_label.clone(),
            active_rtt_ms: new_rtt,
            active_relay_url: new_relay_url.clone(),
            last_switch_at: Instant::now(),
            manual_route_pinned: !auto_triggered && target_route != RouteKind::Auto,
            _bridge: new_bridge,
            core: None,
        });
    }

    spawn_route_monitor(app.clone(), session_id, new_mon_stop);

    // Non-blocking teardown of evicted bridges & clipboard reattachment
    let clip_paused = Arc::clone(&state.clip_paused);
    let clip_history = Arc::clone(&state.clip_history);
    let app_clip_switch = app.clone();
    tokio::spawn(async move {
        for br in bridges_to_close_async {
            br.close().await;
        }
        if sidecar_client::is_sidecar_online(&new_sc_ip, new_sc_port).await {
            sidecar_client::spawn_clipboard_sync(
                new_sc_ip,
                new_sc_port,
                new_clip_stop,
                clip_paused,
                clip_history,
                Some(app_clip_switch),
            );
        }
    });

    let _ = app.emit(
        "fastdesk-route-switched",
        RouteSwitchedEvent {
            route_kind: new_kind,
            route_label: new_label.clone(),
            link_mode: new_link_mode.clone(),
            rtt_ms: new_rtt,
            relay_url: new_relay_url.clone(),
            bitrate_kbps: eff_bitrate,
            auto_triggered,
            seamless: false,
        },
    );

    Ok(json!({
        "route_kind": new_kind.as_str(),
        "route_label": new_label,
        "relay_url": new_relay_url,
        "link_mode": new_link_mode,
        "rtt_ms": new_rtt,
        "bitrate_kbps": eff_bitrate,
        "seamless": false,
    }))
}

/// Live route latencies of one peer, pushed to the UI once per second as
/// `fastdesk-route-latency`.
#[derive(Clone, Serialize)]
struct RouteLatencyUpdate {
    name: String,
    routes: Vec<RouteCandidate>,
    /// Kind of the route the backend picked ("LAN", "P2P", "Tailscale" or "Relay").
    transport_kind: String,
    link_mode: String,
    rtt_ms: Option<u32>,
    relay_url: Option<String>,
    ip: String,
}

const ROUTE_LATENCY_TICK: Duration = Duration::from_secs(1);
/// Tailscale direct/DERP state comes from `tailscale status`, so read it less often.
const TAILSCALE_MODE_EVERY_TICKS: u64 = 5;
/// Consecutive failed TCP handshakes before a LAN/Tailscale route stops showing its last RTT.
const TCP_RTT_MAX_MISSES: u8 = 3;

/// One TCP handshake to the host; the connect time is one network round trip. Tries `ports` in
/// order (Core-only hosts expose only the sidecar port) and returns the RTT and the port that
/// answered.
fn tcp_handshake_rtt_ms(ip: &str, ports: &[u16]) -> Option<(u32, u16)> {
    let clean = ip.trim().trim_matches(['[', ']']);
    let ip_addr: std::net::IpAddr = clean.parse().ok()?;
    for &port in ports.iter().filter(|p| **p > 0) {
        let addr = std::net::SocketAddr::new(ip_addr, port);
        let t0 = Instant::now();
        if let Ok(stream) = fastdesk_transport::net_bypass::connect_tcp_with_physical_bypass(
            addr,
            Duration::from_millis(600),
        ) {
            let ms = (t0.elapsed().as_millis() as u32).max(1);
            drop(stream);
            return Some((ms, port));
        }
    }
    None
}

/// Re-pick the device's active route after its candidates changed.
fn reselect_active_route(dev: &mut PeerDevice) {
    if let Some(best) = select_best_route_with_relay(
        &dev.routes,
        dev.preferred_route,
        dev.preferred_relay_url.as_deref(),
    )
    .cloned()
    {
        apply_selected_route(dev, best);
    }
}

/// Apply the background monitor's live paths to a catalog device. When the monitor has no view
/// of this peer yet, an unmeasured P2P direct route is not offered (it would otherwise win Auto
/// with a made-up score and land on the relay).
fn overlay_monitor_paths(dev: &mut PeerDevice, rt: &P2pRuntime) {
    if dev.is_self {
        return;
    }
    let report = dev.endpoint_id.as_deref().and_then(|ep| rt.path_report(ep));
    match report {
        Some(rep) => routing::apply_live_paths(dev, &rep),
        None => {
            if let Some(cand) = dev
                .routes
                .iter_mut()
                .find(|r| r.kind == RouteKind::P2pDirect && r.rtt_ms.is_none())
            {
                cand.available = false;
                cand.link_mode = "direct".into();
                cand.label = routing::route_label_for_kind(RouteKind::P2pDirect, "direct", "");
                cand.detail = if dev.online {
                    "正在建立探测连接".into()
                } else {
                    "设备当前离线".into()
                };
            }
        }
    }
}

/// Background route-latency loop: every second it measures every route of every online peer and
/// pushes the result to the UI, including while a session is streaming.
///
/// * P2P direct and relay: read from the monitor's long-lived probe connection (each iroh path
///   has its own RTT, refreshed by a 1 s keep-alive), so no new handshakes are needed.
/// * LAN and Tailscale: one TCP handshake to the host's media port.
/// * Tailscale direct vs DERP relay: from `tailscale status` every few seconds.
fn spawn_route_latency_monitor(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut tick: u64 = 0;
        let mut tcp_misses: HashMap<String, u8> = HashMap::new();
        let mut tcp_ports: HashMap<String, u16> = HashMap::new();
        let mut ts_modes: HashMap<String, (String, String)> = HashMap::new();
        loop {
            tokio::time::sleep(ROUTE_LATENCY_TICK).await;
            let st = app.state::<AppState>();
            if st.exiting.load(Ordering::SeqCst) {
                break;
            }
            tick = tick.wrapping_add(1);
            let Some(rt) = st.p2p.lock().await.clone() else {
                continue;
            };

            let peers: Vec<(String, PeerDevice)> = st
                .peer_catalog
                .lock()
                .map(|cat| {
                    let mut v: Vec<(String, PeerDevice)> = cat
                        .iter()
                        .filter(|(_, d)| !d.is_self && d.online)
                        .map(|(k, d)| (k.clone(), d.clone()))
                        .collect();
                    v.sort_by(|a, b| a.0.cmp(&b.0));
                    v
                })
                .unwrap_or_default();
            let eps: Vec<String> = peers
                .iter()
                .filter_map(|(_, d)| d.endpoint_id.clone())
                .collect();
            // The active Core session's own connection also reports its direct paths.
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            let core_conns: Vec<(String, fastdesk_p2p::iroh::endpoint::Connection)> = st
                .meta
                .lock()
                .ok()
                .and_then(|g| {
                    let c = g.as_ref()?.core.as_ref()?;
                    Some(vec![(c.host_ep_id.clone(), c.client.current_connection())])
                })
                .unwrap_or_default();
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            let core_conns: Vec<(String, fastdesk_p2p::iroh::endpoint::Connection)> = Vec::new();
            // Always tick, even with no peers, so probes of peers that went offline get closed.
            let reports = rt.path_monitor_tick(&eps, &core_conns).await;
            if peers.is_empty() {
                continue;
            }

            let mut handshakes = Vec::new();
            let mut ts_lookups = Vec::new();
            let refresh_ts = tick % TAILSCALE_MODE_EVERY_TICKS == 1;
            for (key, dev) in &peers {
                for r in &dev.routes {
                    if !matches!(r.kind, RouteKind::LanDirect | RouteKind::Tailscale)
                        || !r.available
                        || r.target.trim().is_empty()
                    {
                        continue;
                    }
                    let media = if r.media_port > 0 {
                        r.media_port
                    } else {
                        dev.media_port
                    };
                    let sidecar = if r.sidecar_port > 0 {
                        r.sidecar_port
                    } else {
                        dev.sidecar_port
                    };
                    let id = format!("{key}|{}", r.id);
                    let mut ports = vec![sidecar, media];
                    if let Some(last) = tcp_ports.get(&id) {
                        ports.retain(|p| p != last);
                        ports.insert(0, *last);
                    }
                    ports.retain(|p| *p > 0);
                    ports.dedup();
                    if ports.is_empty() {
                        continue;
                    }
                    let ip = r.target.clone();
                    handshakes.push((
                        id,
                        tauri::async_runtime::spawn_blocking(move || {
                            tcp_handshake_rtt_ms(&ip, &ports)
                        }),
                    ));
                    if r.kind == RouteKind::Tailscale && refresh_ts {
                        let ip_ts = r.target.clone();
                        let rtt = r.rtt_ms;
                        ts_lookups.push((
                            r.target.clone(),
                            tauri::async_runtime::spawn_blocking(move || {
                                inspect_live_tailscale_peer(&ip_ts, rtt)
                            }),
                        ));
                    }
                }
            }
            let mut tcp_rtts: HashMap<String, Option<u32>> = HashMap::new();
            for (id, h) in handshakes {
                // Do not let one unreachable host stretch the one-second cadence.
                let res = tokio::time::timeout(Duration::from_millis(900), h)
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .flatten();
                if let Some((_, port)) = res {
                    tcp_ports.insert(id.clone(), port);
                }
                tcp_rtts.insert(id, res.map(|(ms, _)| ms));
            }
            for (ip, h) in ts_lookups {
                if let Ok(Some((mode, _, region))) = h.await {
                    ts_modes.insert(ip, (mode, region));
                }
            }
            if st.exiting.load(Ordering::SeqCst) {
                break;
            }

            let mut updates = Vec::new();
            if let Ok(mut cat) = st.peer_catalog.lock() {
                for (key, _) in &peers {
                    let Some(dev) = cat.get_mut(key) else {
                        continue;
                    };
                    if !dev.online || dev.is_self {
                        continue;
                    }
                    if let Some(rep) = dev
                        .endpoint_id
                        .as_deref()
                        .and_then(|ep| reports.get(ep.trim()))
                    {
                        routing::apply_live_paths(dev, rep);
                    }
                    for r in dev.routes.iter_mut() {
                        let id = format!("{key}|{}", r.id);
                        if let Some(res) = tcp_rtts.get(&id) {
                            match res {
                                Some(ms) => {
                                    r.rtt_ms = Some(*ms);
                                    tcp_misses.remove(&id);
                                }
                                None => {
                                    let n = tcp_misses.entry(id).or_insert(0);
                                    *n = n.saturating_add(1);
                                    if *n >= TCP_RTT_MAX_MISSES {
                                        r.rtt_ms = None;
                                    }
                                }
                            }
                        }
                        if r.kind == RouteKind::Tailscale {
                            if let Some((mode, region)) = ts_modes.get(&r.target) {
                                if mode != "offline" && !mode.is_empty() {
                                    r.link_mode = mode.clone();
                                    r.relay_region = region.clone();
                                    r.label = routing::route_label_for_kind(
                                        RouteKind::Tailscale,
                                        mode,
                                        region,
                                    );
                                }
                            }
                        }
                    }
                    reselect_active_route(dev);
                    updates.push(RouteLatencyUpdate {
                        name: dev.name.clone(),
                        routes: dev.routes.clone(),
                        transport_kind: dev.transport_kind.clone(),
                        link_mode: dev.link_mode.clone(),
                        rtt_ms: dev.rtt_ms,
                        relay_url: dev.relay_url.clone(),
                        ip: dev.ip.clone(),
                    });
                }
            }
            if !updates.is_empty() {
                let _ = app.emit("fastdesk-route-latency", &updates);
            }
        }
    });
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn spawn_route_monitor(app: AppHandle, expected_session_id: u64, stop_flag: Arc<AtomicBool>) {
    tauri::async_runtime::spawn(async move {
        let mut tick: u32 = 0;
        let mut candidate_streak: Option<(RouteKind, u8)> = None;
        let mut last_offered: Option<RouteKind> = None;

        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }
            tick = tick.wrapping_add(1);

            let st = app.state::<AppState>();
            let snap = {
                let Ok(g) = st.meta.lock() else {
                    break;
                };
                let Some(m) = g.as_ref() else {
                    break;
                };
                if m.session_id != expected_session_id {
                    break;
                }
                (
                    m.peer_name.clone(),
                    m.host_ip.clone(),
                    m.active_route_kind,
                    m.active_route_label.clone(),
                    m.link_mode.clone(),
                    m._relay_region.clone(),
                    m.active_rtt_ms,
                    m.current_config.bitrate_kbps,
                    m.last_switch_at,
                    m.manual_route_pinned,
                    m.core.is_some(),
                    m._bridge.clone(),
                )
            };

            let (
                peer_name,
                cur_host_ip,
                cur_kind,
                cur_label,
                cur_mode,
                cur_region,
                cur_rtt,
                cur_bitrate_kbps,
                last_switch,
                manual_route_pinned,
                has_core,
                mut bridge_opt,
            ) = snap;

            // 0. Auto-recover if the underlying P2P QUIC tunnel dropped unexpectedly (Wi-Fi roam / NAT rebind).
            //    Core sessions manage their own QUIC connection & reconnect loop; never let an auxiliary bridge
            //    flip a live Core video stream.
            if !has_core && bridge_opt.as_ref().map(|b| b.is_closed()).unwrap_or(false) {
                let fallback_target = if cur_kind == RouteKind::P2pDirect {
                    RouteKind::P2pRelay
                } else {
                    RouteKind::P2pDirect
                };
                bridge_opt = None;
                let _ = &bridge_opt;
                if execute_route_switch(
                    &app,
                    &st,
                    fallback_target,
                    None,
                    true,
                    Some(expected_session_id),
                    Some(cur_kind),
                )
                .await
                .is_ok()
                {
                    break; // new monitor spawned by execute_route_switch
                }
            }

            // 1. Keep iroh QUIC path truth synchronized in real time (Relay <-> Direct + RTT)
            if let Some(br) = bridge_opt.as_ref().filter(|_| !has_core) {
                let pst = br.path_status();
                if br.dial_mode() != TunnelDialMode::RelayOnly {
                    if cur_mode == "relay" && !pst.is_relay {
                        let new_label =
                            routing::route_label_for_kind(RouteKind::P2pDirect, &pst.link_mode, "");
                        let mut applied = false;
                        if let Ok(mut g) = st.meta.lock() {
                            if let Some(m) = g.as_mut().filter(|m| m.session_id == expected_session_id) {
                                m.link_mode = pst.link_mode.clone();
                                m.active_route_kind = RouteKind::P2pDirect;
                                m.active_route_label = new_label.clone();
                                m.active_rtt_ms = pst.rtt_ms;
                                m.last_switch_at = Instant::now();
                                applied = true;
                            }
                        }
                        if applied {
                            if let Ok(slot) = st.stream.lock() {
                                if let Some(h) = slot.as_ref() {
                                    h.set_route_info(
                                        pst.link_mode.clone(),
                                        "p2p-direct".into(),
                                        RouteKind::P2pDirect.as_str().into(),
                                        new_label.clone(),
                                        pst.rtt_ms,
                                    );
                                }
                            }
                            let _ = app.emit(
                                "fastdesk-route-switched",
                                RouteSwitchedEvent {
                                    route_kind: RouteKind::P2pDirect,
                                    route_label: new_label,
                                    link_mode: pst.link_mode,
                                    rtt_ms: pst.rtt_ms,
                                    relay_url: None,
                                    bitrate_kbps: cur_bitrate_kbps,
                                    auto_triggered: true,
                                    seamless: true,
                                },
                            );
                        }
                        continue;
                    } else if pst.link_mode != cur_mode || pst.rtt_ms != cur_rtt {
                        let actual_kind = if pst.is_relay {
                            RouteKind::P2pRelay
                        } else {
                            RouteKind::P2pDirect
                        };
                        let region = if pst.is_relay {
                            if cur_region == "custom-relay" {
                                "custom-relay".to_string()
                            } else {
                                "iroh-relay".to_string()
                            }
                        } else {
                            "p2p-direct".to_string()
                        };
                        let new_label =
                            routing::route_label_for_kind(actual_kind, &pst.link_mode, &region);
                        let mut applied = false;
                        if let Ok(mut g) = st.meta.lock() {
                            if let Some(m) = g.as_mut().filter(|m| m.session_id == expected_session_id) {
                                m.link_mode = pst.link_mode.clone();
                                m.active_route_kind = actual_kind;
                                m.active_route_label = new_label.clone();
                                m.active_rtt_ms = pst.rtt_ms;
                                applied = true;
                            }
                        }
                        if applied {
                            if let Ok(slot) = st.stream.lock() {
                                if let Some(h) = slot.as_ref() {
                                    h.set_route_info(
                                        pst.link_mode,
                                        region,
                                        actual_kind.as_str().into(),
                                        new_label,
                                        pst.rtt_ms,
                                    );
                                }
                            }
                        }
                    }
                } else if pst.rtt_ms != cur_rtt {
                    let mut applied = false;
                    if let Ok(mut g) = st.meta.lock() {
                        if let Some(m) = g.as_mut().filter(|m| m.session_id == expected_session_id) {
                            m.active_rtt_ms = pst.rtt_ms;
                            applied = true;
                        }
                    }
                    if applied {
                        if let Ok(slot) = st.stream.lock() {
                            if let Some(h) = slot.as_ref() {
                                h.set_route_info(
                                    cur_mode.clone(),
                                    cur_region.clone(),
                                    cur_kind.as_str().into(),
                                    cur_label.clone(),
                                    pst.rtt_ms,
                                );
                            }
                        }
                    }
                }
            } else if cur_kind == RouteKind::Tailscale && cur_mode == "relay" && tick % 2 == 0 {
                // 1b. Detect Tailscale WireGuard DERP -> Direct promotion seamlessly
                let ts_ip = cur_host_ip.clone();
                if let Ok(Some((live_mode, _, live_reg))) = tauri::async_runtime::spawn_blocking(
                    move || inspect_live_tailscale_peer(&ts_ip, cur_rtt),
                )
                .await
                {
                    if stop_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    let same_session = st
                        .meta
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|m| m.session_id == expected_session_id))
                        .unwrap_or(false);
                    if !same_session {
                        break;
                    }
                    if live_mode != "relay" && live_mode != "offline" {
                        let new_label = routing::route_label_for_kind(
                            RouteKind::Tailscale,
                            &live_mode,
                            &live_reg,
                        );
                        let mut applied = false;
                        if let Ok(mut g) = st.meta.lock() {
                            if !stop_flag.load(Ordering::Relaxed) {
                                if let Some(m) = g.as_mut().filter(|m| {
                                    m.session_id == expected_session_id
                                        && m.active_route_kind == RouteKind::Tailscale
                                }) {
                                    m.link_mode = live_mode.clone();
                                    m._relay_region = live_reg.clone();
                                    m.active_route_label = new_label.clone();
                                    m.last_switch_at = Instant::now();
                                    applied = true;
                                }
                            }
                        }
                        if applied {
                            if let Ok(slot) = st.stream.lock() {
                                if let Some(h) = slot.as_ref() {
                                    h.set_route_info(
                                        live_mode.clone(),
                                        live_reg,
                                        RouteKind::Tailscale.as_str().into(),
                                        new_label.clone(),
                                        cur_rtt,
                                    );
                                }
                            }
                            let _ = app.emit(
                                "fastdesk-route-switched",
                                RouteSwitchedEvent {
                                    route_kind: RouteKind::Tailscale,
                                    route_label: new_label,
                                    link_mode: live_mode,
                                    rtt_ms: cur_rtt,
                                    relay_url: None,
                                    bitrate_kbps: cur_bitrate_kbps,
                                    auto_triggered: true,
                                    seamless: true,
                                },
                            );
                        }
                        continue;
                    }
                }
            }

            // 2. Every 18 seconds, when on Relay or slow link (>= 25ms), probe lightweight alternate routes
            //    without spawning duplicate disposable QUIC handshakes that contend with the live video stream.
            if manual_route_pinned || tick % 9 != 0 {
                continue;
            }
            let cur_is_relay = cur_kind == RouteKind::P2pRelay || cur_mode == "relay";
            let cur_is_slow = cur_rtt.map(|ms| ms >= 25).unwrap_or(false);
            if !cur_is_relay && !cur_is_slow {
                candidate_streak = None;
                continue;
            }

            // Anti-flap cooldown: wait >= 15s after a manual/auto switch before offering another
            let min_cooldown = if cur_is_relay { 10 } else { 20 };
            if last_switch.elapsed() < Duration::from_secs(min_cooldown) {
                continue;
            }

            // Lightweight TCP/LAN/Tailscale probe only — never dial disposable P2P QUIC handshakes
            // on the shared iroh endpoint while video is actively streaming (iroh hole-punches natively).
            let Ok(routes) = probe_peer_routes_inner(&st, &peer_name, false, false).await else {
                continue;
            };
            if stop_flag.load(Ordering::Relaxed) {
                break;
            }

            let best_upgrade = routes
                .into_iter()
                .filter(|c| routing::should_offer_upgrade(cur_kind, &cur_mode, cur_rtt, c))
                .min_by_key(|c| fastdesk_transport::route_auto_score(c));

            let Some(cand) = best_upgrade else {
                candidate_streak = None;
                continue;
            };

            let streak = match candidate_streak {
                Some((k, n)) if k == cand.kind => n.saturating_add(1),
                _ => 1,
            };
            candidate_streak = Some((cand.kind, streak));

            // Require 2 consecutive confirmations (or 1 immediate confirmation if recovering from relay to <= 15ms direct)
            let required_hits = if cur_is_relay && cand.rtt_ms.map(|m| m <= 15).unwrap_or(false) {
                1
            } else {
                2
            };
            if streak < required_hits {
                continue;
            }

            let auto_switch = st
                .workspace_cfg
                .lock()
                .map(|c| c.auto_switch_better_route)
                .unwrap_or(false);

            if auto_switch {
                // CRITICAL: Drop our Arc<TunnelBridge> BEFORE calling execute_route_switch
                // so Stage B releases 127.0.0.1 TCP/UDP ports cleanly!
                bridge_opt = None;
                let _ = &bridge_opt;
                if let Ok(res_val) = execute_route_switch(
                    &app,
                    &st,
                    cand.kind,
                    cand.relay_url.clone(),
                    true,
                    Some(expected_session_id),
                    Some(cur_kind),
                )
                .await
                {
                    let seamless = res_val
                        .get("seamless")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if !seamless {
                        break; // new monitor spawned by execute_route_switch
                    }
                    candidate_streak = None;
                }
            } else if last_offered != Some(cand.kind) {
                last_offered = Some(cand.kind);
                let _ = app.emit(
                    "fastdesk-better-route-available",
                    BetterRouteEvent {
                        route_kind: cand.kind,
                        route_label: cand.label,
                        link_mode: cand.link_mode,
                        rtt_ms: cand.rtt_ms,
                        current_label: cur_label,
                        current_rtt_ms: cur_rtt,
                        detail: cand.detail,
                    },
                );
            }
        }
    });
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn reconnect_active_core_session(
    app: &AppHandle,
    state: &AppState,
    expected_session_id: u64,
    automatic: bool,
) -> Result<(), String> {
    struct ReconnectFlagReset<'a>(&'a AtomicBool);
    impl Drop for ReconnectFlagReset<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::Release);
        }
    }

    let (session_id, peer_name, cur_kind, cur_relay_url, cur_cfg, core_sess) = {
        let g = state.meta.lock().map_err(|e| e.to_string())?;
        let m = g.as_ref().ok_or_else(|| "当前没有活跃远控会话".to_string())?;
        if m.session_id != expected_session_id {
            return Err("会话已切换".into());
        }
        let core_sess = m
            .core
            .clone()
            .ok_or_else(|| "当前会话未使用 Core 内核".to_string())?;
        (
            m.session_id,
            m.peer_name.clone(),
            m.active_route_kind,
            m.active_relay_url.clone(),
            m.current_config.clone(),
            core_sess,
        )
    };

    if core_sess
        .reconnecting
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("正在重连中".into());
    }
    #[cfg(target_os = "macos")]
    core_sess.voice.set_normal(false);
    #[cfg(target_os = "macos")]
    core_sess.agent.interrupt();
    let _reset_guard = ReconnectFlagReset(&core_sess.reconnecting);

    let unlock_pw = core_sess
        .unlock_password
        .lock()
        .ok()
        .and_then(|g| g.clone());
    let rt = ensure_p2p_runtime(state).await?;
    let max_attempts = 20u32;

    for attempt in 1..=max_attempts {
        if core_sess.stop.load(Ordering::Relaxed) {
            return Err("会话已结束".into());
        }
        let still_active = state
            .meta
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|m| m.session_id == session_id))
            .unwrap_or(false);
        if !still_active {
            return Err("会话已结束".into());
        }

        emit_stream_health(
            app,
            "reconnecting",
            attempt,
            max_attempts,
            format!("远端连接中断，正在自动重连 ({attempt}/{max_attempts})..."),
        );

        let _ = tokio::time::timeout(Duration::from_secs(4), rt.discover_workspace_peers()).await;
        if core_sess.stop.load(Ordering::Relaxed) {
            return Err("会话已结束".into());
        }

        let ws_cfg = state
            .workspace_cfg
            .lock()
            .map(|c| c.clone())
            .unwrap_or_default();
        let pinned_relay =
            cur_kind == RouteKind::P2pRelay && cur_cfg.preferred_route == RouteKind::P2pRelay;
        let dial_mode = if ws_cfg.direct_only {
            TunnelDialMode::DirectPreferred
        } else if attempt == 1 {
            if cur_kind == RouteKind::P2pRelay {
                TunnelDialMode::RelayOnly
            } else {
                TunnelDialMode::DirectPreferred
            }
        } else if pinned_relay {
            TunnelDialMode::RelayOnly
        } else {
            TunnelDialMode::Auto
        };
        let relay_hint = if dial_mode != TunnelDialMode::DirectPreferred {
            cur_relay_url
                .as_deref()
                .map(normalize_relay_url)
                .filter(|s| !s.is_empty())
        } else {
            None
        };

        let dial_res = tokio::time::timeout(
            Duration::from_secs(8),
            rt.connect_core_for_peer_via_relay(
                &core_sess.host_ep_id,
                dial_mode,
                relay_hint.as_deref(),
            ),
        )
        .await;

        if let Ok(Ok(dialed)) = dial_res {
            let (new_conn, new_relay_ep, path_st, _) = dialed.into_parts();
            let _op_guard = state.session_op_lock.lock().await;
            let still_same = !core_sess.stop.load(Ordering::Relaxed)
                && state
                    .meta
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|m| m.session_id == session_id))
                    .unwrap_or(false);
            if !still_same {
                new_conn.close(0u32.into(), b"reconnect_aborted");
                if let Some(ep) = new_relay_ep {
                    ep.close().await;
                }
                return Err("会话已结束".into());
            }

            let mut next_spec = core_sess
                .spec
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            let next_is_relay = path_st.is_relay || dial_mode == TunnelDialMode::RelayOnly;
            let next_bitrate = fastdesk_core_proto::abr::AdaptiveBitrateController::for_stream_start(
                cur_cfg.bitrate_kbps,
                next_is_relay,
                path_st.link_mode == "lan",
                path_st.rtt_ms,
            )
            .current_bitrate_kbps();
            next_spec.bitrate_kbps = next_bitrate;
            next_spec.fec_group_size =
                fastdesk_core_proto::control::StreamSpec::sanitize_fec_group_size(
                    cur_cfg.fec_group_size,
                );

            match core_sess
                .client
                .reconnect_connection(new_conn.clone(), next_spec.clone(), unlock_pw.clone(), automatic)
                .await
            {
                Ok(new_hello) => {
                    let neg = new_hello.negotiated.clone();
                    if let Ok(mut sg) = core_sess.spec.lock() {
                        *sg = neg.clone();
                    }
                    if !new_hello.displays.is_empty() {
                        if let Ok(mut dg) = core_sess.displays.lock() {
                            *dg = new_hello.displays.clone();
                        }
                    }
                    if !new_hello.active_display_id.is_empty() {
                        if let Ok(mut ad) = core_sess.active_display_id.lock() {
                            *ad = new_hello.active_display_id.clone();
                        }
                    }
                    let prev_ep = core_sess
                        .owned_relay_ep
                        .lock()
                        .ok()
                        .and_then(|mut g| std::mem::replace(&mut *g, new_relay_ep));
                    if let Some(ep) = prev_ep {
                        tauri::async_runtime::spawn(async move {
                            ep.close().await;
                        });
                    }

                    if neg.vfr_enabled {
                        let _ = core_sess
                            .client
                            .send_control(fastdesk_core_proto::control::ControlMessage::SetVfr {
                                enabled: true,
                                min_idle_fps: 15,
                            })
                            .await;
                    }
                    let _ = core_sess
                        .client
                        .send_control(fastdesk_core_proto::control::ControlMessage::SetBitrate {
                            bitrate_kbps: next_bitrate,
                        })
                        .await;
                    core_sess
                        .client
                        .request_idr_throttled("auto_reconnect")
                        .await;

                    let new_link_mode = if dial_mode == TunnelDialMode::RelayOnly {
                        "relay".to_string()
                    } else {
                        path_st.link_mode.clone()
                    };
                    let actual_route = if new_link_mode == "relay" {
                        RouteKind::P2pRelay
                    } else {
                        RouteKind::P2pDirect
                    };
                    let actual_relay = if actual_route == RouteKind::P2pRelay {
                        path_st
                            .remote_addr
                            .as_deref()
                            .map(normalize_relay_url)
                            .filter(|s| !s.is_empty())
                            .or(relay_hint.clone())
                    } else {
                        None
                    };
                    let new_region = if new_link_mode == "relay" {
                        "p2p-relay".to_string()
                    } else {
                        "p2p-direct".to_string()
                    };
                    let ws_snap = state
                        .workspace_cfg
                        .lock()
                        .map(|c| c.clone())
                        .unwrap_or_default();
                    let new_label = relay_route_label_for_cfg(
                        &ws_snap,
                        actual_route,
                        &new_link_mode,
                        actual_relay.as_deref(),
                        &new_region,
                    );

                    if let Ok(slot) = state.stream.lock() {
                        if let Some(handle) = slot.as_ref() {
                            handle.set_route_info(
                                new_link_mode.clone(),
                                new_region.clone(),
                                actual_route.as_str().into(),
                                new_label.clone(),
                                path_st.rtt_ms,
                            );
                            handle.set_display_mode(neg.display_mode);
                            handle.update_video_size(neg.width, neg.height);
                            handle.set_target_bitrate_kbps(next_bitrate);
                            if let Some(r) = path_st.rtt_ms {
                                handle.update_core_rtt(r);
                            }
                        }
                    }
                    if let Ok(mut g) = state.meta.lock() {
                        if let Some(m) = g.as_mut().filter(|m| m.session_id == session_id) {
                            m.link_mode = new_link_mode.clone();
                            m._relay_region = new_region;
                            m.active_route_kind = actual_route;
                            m.active_route_label = new_label.clone();
                            m.active_rtt_ms = path_st.rtt_ms;
                            m.active_relay_url = actual_relay.clone();
                            m.last_switch_at = Instant::now();
                            m.current_config.width = neg.width;
                            m.current_config.height = neg.height;
                            m.current_config.fps = neg.fps;
                            m.current_config.display_mode = neg.display_mode;
                            m.current_config.virtual_display =
                                neg.display_mode.uses_virtual_display();
                            m.current_config.privacy_screen =
                                neg.display_mode.hides_physical_displays();
                            m.current_config.dpi_percent = neg.dpi_percent;
                        }
                    }

                    emit_stream_health(app, "connected", attempt, max_attempts, "已自动恢复连接");
                    let _ = app.emit(
                        "fastdesk-route-switched",
                        RouteSwitchedEvent {
                            route_kind: actual_route,
                            route_label: new_label,
                            link_mode: new_link_mode,
                            rtt_ms: path_st.rtt_ms,
                            relay_url: actual_relay,
                            bitrate_kbps: next_bitrate,
                            auto_triggered: true,
                            seamless: true,
                        },
                    );
                    return Ok(());
                }
                Err(_) => {
                    let by = fastdesk_core_proto::session::turned_away_by(&new_conn).await;
                    if let Some(ep) = new_relay_ep {
                        ep.close().await;
                    }
                    if let Some(by) = by {
                        report_taken_over(app, state, by).await;
                        return Err("另一台设备正在控制这台电脑".into());
                    }
                }
            }
        }

        let wait_ms = if attempt <= 8 { 1500 } else { 2500 };
        let steps = wait_ms / 250;
        for _ in 0..steps {
            if core_sess.stop.load(Ordering::Relaxed) {
                return Err("会话已结束".into());
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }

    if !core_sess.stop.load(Ordering::Relaxed) {
        emit_stream_health(
            app,
            "disconnected",
            max_attempts,
            max_attempts,
            "远端未响应，连接已断开",
        );
    }
    Err(format!("未能重连到 {peer_name}，请确认远端已恢复后点击重试"))
}

#[tauri::command]
async fn reconnect_active_stream(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let sid = state
            .meta
            .lock()
            .map_err(|e| e.to_string())?
            .as_ref()
            .map(|m| m.session_id)
            .ok_or_else(|| "当前没有活跃远控会话".to_string())?;
        reconnect_active_core_session(&app, &state, sid, false).await
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (app, state);
        Err("Desktop only".into())
    }
}

#[tauri::command]
async fn switch_active_route(
    app: AppHandle,
    state: State<'_, AppState>,
    route_kind: RouteKind,
    relay_url: Option<String>,
) -> Result<Value, String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        execute_route_switch(&app, &state, route_kind, relay_url, false, None, None).await
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (app, state, route_kind, relay_url);
        Err("Desktop only".into())
    }
}

async fn teardown_active_session(app: &AppHandle, state: &AppState) {
    let _op_guard = state.session_op_lock.lock().await;
    teardown_active_session_locked(app, state, None).await;
}

async fn teardown_active_session_for(app: &AppHandle, state: &AppState, expected_session_id: u64) {
    let _op_guard = state.session_op_lock.lock().await;
    teardown_active_session_locked(app, state, Some(expected_session_id)).await;
}

/// Another device controls this computer now. Stay disconnected until the user
/// takes it back. The message is that device's name.
#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn report_taken_over(app: &AppHandle, state: &AppState, by: String) {
    close_all_aux_windows(state).await;
    emit_stream_health(app, "taken_over", 0, 0, by);
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn close_all_aux_windows(state: &AppState) {
    let drained: Vec<ActiveAuxDisplay> = state
        .aux_windows
        .lock()
        .ok()
        .map(|mut map| map.drain().map(|(_, v)| v).collect())
        .unwrap_or_default();
    for aux in drained {
        aux.stop.store(true, Ordering::SeqCst);
        let handle = aux.handle;
        let _ = tauri::async_runtime::spawn_blocking(move || {
            handle.close();
            drop(handle);
        })
        .await;
        let _ = tokio::time::timeout(Duration::from_millis(400), aux.client.close(false)).await;
        if let Some(ep) = aux.owned_relay_ep.lock().ok().and_then(|mut g| g.take()) {
            ep.close().await;
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn close_one_aux_window(state: &AppState, display_id: &str) {
    let removed = state
        .aux_windows
        .lock()
        .ok()
        .and_then(|mut map| map.remove(display_id));
    if let Some(aux) = removed {
        let _ = &aux.display_id;
        aux.stop.store(true, Ordering::SeqCst);
        let handle = aux.handle;
        let _ = tauri::async_runtime::spawn_blocking(move || {
            handle.close();
            drop(handle);
        })
        .await;
        let _ = tokio::time::timeout(Duration::from_millis(400), aux.client.close(false)).await;
        if let Some(ep) = aux.owned_relay_ep.lock().ok().and_then(|mut g| g.take()) {
            ep.close().await;
        }
    }
}

async fn teardown_active_session_locked(
    app: &AppHandle,
    state: &AppState,
    expected_session_id: Option<u64>,
) {
    if let Some(eid) = expected_session_id {
        let matches = state
            .meta
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|m| m.session_id == eid))
            .unwrap_or(false);
        if !matches {
            return;
        }
    }

    // Close all independent secondary monitor windows FIRST so remote host stops auxiliary
    // capture streams cleanly before primary teardown restores physical monitors.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    close_all_aux_windows(state).await;

    if let Some(orb) = app.get_webview_window("orb") {
        let _ = orb.hide();
    }

    let meta_opt = state.take_stop_meta_full();
    let auto_lock = state
        .auto_lock_on_disconnect
        .lock()
        .map(|mut g| {
            let v = *g;
            *g = false;
            v
        })
        .unwrap_or(false);
    let was_muted = state
        .host_muted
        .lock()
        .map(|mut g| {
            let v = *g;
            *g = false;
            v
        })
        .unwrap_or(false);

    // Keep meta_opt._bridge alive UNTIL cancel_session + sidecar unmute/lock complete!
    // Extract prev_handle WITHOUT dropping it inside state.stream.lock() so Tokio workers never block.
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let prev_handle = state.stream.lock().ok().and_then(|mut slot| slot.take());
        let prev_cancel = prev_handle.as_ref().and_then(|h| h.take_cancel_on_close());
        let fallback_cancel = meta_opt
            .as_ref()
            .filter(|m| !m.host_ip.is_empty() && m.https_port > 0)
            .map(|m| (m.host_ip.clone(), m.https_port));
        let eff_cancel = prev_cancel.or(fallback_cancel);
        let _ = tauri::async_runtime::spawn_blocking(move || {
            drop(prev_handle);
            stop_moonlight_sync();
            if let Some((cip, chp)) = eff_cancel {
                let _ = cancel_session(&cip, chp);
            }
        })
        .await;
    }

    if let Some(m) = meta_opt {
        let ended_peer_name = m.peer_name.clone();
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let core_ep_id = m.core.as_ref().map(|c| c.host_ep_id.clone());
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let core_ep_id: Option<String> = None;
        let bridge_ep_id = m._bridge.as_ref().map(|b| b.host_endpoint_id.clone());
        let ended_ep_id = bridge_ep_id.or(core_ep_id);

        #[cfg(any(target_os = "macos", target_os = "windows"))]
        if let Some(core_sess) = m.core {
            core_sess.stop.store(true, Ordering::SeqCst);
            let _ = tokio::time::timeout(
                Duration::from_millis(450),
                core_sess.client.close(auto_lock),
            )
            .await;
            if let Some(ep) = core_sess.owned_relay_ep.lock().ok().and_then(|mut g| g.take()) {
                ep.close().await;
            }
        }
        if was_muted && !m.sidecar_ip.is_empty() && m.sidecar_port > 0 {
            let _ = sidecar_client::send_system_action(
                &m.sidecar_ip,
                m.sidecar_port,
                "mute_host",
                Some(false),
            )
            .await;
        }
        if auto_lock && !m.sidecar_ip.is_empty() && m.sidecar_port > 0 {
            let _ = sidecar_client::send_system_action(&m.sidecar_ip, m.sidecar_port, "lock", None)
                .await;
        }
        if let Some(br) = m._bridge {
            br.close().await;
        }
        if let Some(ref ep) = ended_ep_id {
            if let Some(rt) = state.p2p.lock().await.clone() {
                rt.drop_tunnel_for_peer(ep).await;
            }
        }
        invalidate_peer_probe_time(&ended_peer_name.to_lowercase());
        let _ = app.emit(
            "fastdesk-session-ended",
            json!({ "peer_name": ended_peer_name }),
        );
    }
}

#[tauri::command]
async fn open_stream_window(
    app: AppHandle,
    state: State<'_, AppState>,
    config: StreamConfig,
    guest_uri: Option<String>,
) -> Result<String, String> {
    // A host that just started, woke up or changed networks may need a moment, and its
    // addresses may have changed. Look it up again and retry.
    let give_up = Instant::now() + CORE_RETRY_FOR;
    loop {
        let result = open_stream_attempt(&app, &state, config.clone(), guest_uri.clone()).await;
        let Err(reason) = &result else { return result };
        let Some(reason) = reason.strip_prefix(CORE_RETRY) else { return result };
        if Instant::now() >= give_up || reason == fastdesk_core_proto::session::HOST_PAUSED {
            return Err(reason.to_string());
        }
        if let Ok(rt) = ensure_p2p_runtime(&state).await {
            let _ = tokio::time::timeout(Duration::from_secs(3), rt.discover_workspace_peers()).await;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Marks a failure of the current engine that a retry may fix.
const CORE_RETRY: &str = "core-retry:";
const CORE_RETRY_FOR: Duration = Duration::from_secs(20);

fn desktop_core_only_error(guest: bool, has_endpoint: bool, core_err: Option<&str>) -> String {
    if guest {
        return "临时分享无法连接，请重新邀请".into();
    }
    if !has_endpoint {
        return "未找到远端设备的 FastDesk Core 标识，请确认双方已加入同一工作区并升级至最新版 FastDesk".into();
    }
    match core_err {
        Some(err) if fastdesk_core_proto::session::core_unsupported(err) => {
            "远端设备不支持 FastDesk Core 原生连接，请升级远端电脑上的 FastDesk 后重试".into()
        }
        Some(err) if !err.trim().is_empty() => format!("FastDesk Core 连接失败：{err}"),
        _ => "FastDesk Core 未能建立连接，请检查网络或升级远端 FastDesk 后重试".into(),
    }
}

async fn open_stream_attempt(
    app: &AppHandle,
    state: &State<'_, AppState>,
    mut config: StreamConfig,
    guest_uri: Option<String>,
) -> Result<String, String> {
    let guest=guest_uri.as_deref().map(device_group_ui::GuestInvite::parse).transpose()?;
    if let Some(ref g)=guest{
        config.host_ip=g.endpoint.clone();
        config.host_name=g.name.clone();
        config.host_os=g.os;
        config.display_mode=DisplayMode::Physical;
        config.preferred_route=RouteKind::Auto;
    }
    let target_ip = config.host_ip.trim();
    let is_loopback_target_addr = is_loopback_target(target_ip);
    let is_local_ep = state
        .p2p
        .lock()
        .await
        .as_ref()
        .map(|rt| rt.is_local_endpoint(target_ip))
        .unwrap_or(false);
    let catalog_is_self = state
        .peer_catalog
        .lock()
        .ok()
        .map(|cat| cat.values().any(|d| d.is_self && d.ip == target_ip))
        .unwrap_or(false);
    if is_loopback_target_addr || is_local_ep || catalog_is_self {
        return Err("当前为本机，无需远控连接自身".to_string());
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let _op_guard = state.session_op_lock.lock().await;
        teardown_active_session_locked(&app, &state, None).await;

        if config.width == 0 || config.height == 0 {
            let (sw, sh) = get_main_screen_pixels();
            config.width = sw;
            config.height = sh;
        }
        // Keep legacy virtual_display / privacy_screen flags strictly aligned with display_mode
        config.virtual_display = config.display_mode.uses_virtual_display();
        config.privacy_screen = config.display_mode.hides_physical_displays();
        let ws_defaults = state
            .workspace_cfg
            .lock()
            .map(|c| c.clone())
            .unwrap_or_default();
        let raw_pref_codec = if config.preferred_codec.trim().is_empty() {
            ws_defaults.preferred_codec.as_str()
        } else {
            config.preferred_codec.as_str()
        };
        config.preferred_codec =
            fastdesk_core_proto::control::StreamSpec::normalize_preferred_codec(raw_pref_codec)
                .to_string();
        let raw_chroma_profile = if config.chroma_profile.trim().is_empty() {
            ws_defaults.chroma_profile.as_str()
        } else {
            config.chroma_profile.as_str()
        };
        config.chroma_profile =
            fastdesk_core_proto::control::StreamSpec::normalize_chroma_profile(raw_chroma_profile)
                .to_string();
        config.fec_group_size =
            fastdesk_core_proto::control::StreamSpec::sanitize_fec_group_size(
                config.fec_group_size,
            );
        let preset_chroma444 = matches!(config.preset, QualityPreset::TrueColorOffice);
        let (req_codec, req_chroma444, req_ten_bit) =
            fastdesk_core_proto::control::StreamSpec::resolve_encoding_profile(
                &config.preferred_codec,
                &config.chroma_profile,
                preset_chroma444,
            );
        let chroma444 = req_chroma444;
        let sidecar_port = 27995u16;
        let raw_target = config.host_ip.clone();
        let display_host_name = {
            let matched = state
                .peer_catalog
                .lock()
                .ok()
                .and_then(|cat| {
                    routing::find_peer_in_catalog(&cat, &config.host_name)
                        .or_else(|| routing::find_peer_in_catalog(&cat, &raw_target))
                });
            resolve_peer_display_name(
                &ws_defaults,
                matched.as_ref().and_then(|d| d.endpoint_id.as_deref()),
                matched.as_ref().map(|d| d.id.as_str()),
                &config.host_name,
            )
        };
        let local_dev_name = ws_defaults.device_name.clone();

        let seq = CONNECT_SEQ.fetch_add(1, Ordering::Relaxed);
        let t0 = Instant::now();
        let mut steps = vec![
            ConnectStepItem {
                idx: 1,
                label: "查找线路".into(),
                state: "active".into(),
                ms: None,
                meta: "查找中".into(),
            },
            ConnectStepItem {
                idx: 2,
                label: "验证设备".into(),
                state: "pending".into(),
                ms: None,
                meta: String::new(),
            },
            ConnectStepItem {
                idx: 3,
                label: "设置画面".into(),
                state: "pending".into(),
                ms: None,
                meta: String::new(),
            },
            ConnectStepItem {
                idx: 4,
                label: "启动解码".into(),
                state: "pending".into(),
                ms: None,
                meta: String::new(),
            },
        ];

        let emit_stage = |milestone: &'static str,
                          stage_idx: u8,
                          status: &str,
                          pct: u8,
                          lmode: &str,
                          rtt: Option<u32>,
                          pline: String,
                          cur_steps: &[ConnectStepItem]| {
            fastdesk_p2p::diag::note(&format!(
                "client {seq} {milestone} {status} at {} ms, {lmode} {rtt:?}",
                t0.elapsed().as_millis()
            ));
            let _ = app.emit(
                "fastdesk-connect-stage",
                ConnectStageEvent {
                    milestone,
                    session_seq: seq,
                    stage: stage_idx,
                    status: status.into(),
                    percent: pct,
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                    host_name: config.host_name.clone(),
                    local_name: local_dev_name.clone(),
                    link_mode: lmode.into(),
                    rtt_ms: rtt,
                    protocol_line: pline,
                    steps: cur_steps.to_vec(),
                },
            );
        };

        emit_stage(
            "probe",
            1,
            "running",
            16,
            "probing",
            None,
            "正在查找可用线路...".into(),
            &steps,
        );

        let step1_t = Instant::now();
        // Fast media-readiness precheck BEFORE binding strict loopback media ports:
        // if the remote peer advertises no active streaming engine,
        // confirm via lightweight non-strict Sidecar health check and surface a clear guidance
        // message instead of failing on a local Windows Hyper-V/WSL2 UDP port bind.
        let known_not_ready = state
            .peer_catalog
            .lock()
            .ok()
            .and_then(|cat| {
                routing::find_peer_in_catalog(&cat, &config.host_name)
                    .or_else(|| routing::find_peer_in_catalog(&cat, &raw_target))
            })
            .map(|d| !d.host_ready)
            .unwrap_or(false);
        if guest.is_none() && known_not_ready {
            if let Ok((probe_ip, probe_sport, _, _, _)) =
                resolve_peer_endpoint(&state, &raw_target, config.media_port, sidecar_port).await
            {
                if let Some(h) = sidecar_client::fetch_sidecar_health(&probe_ip, probe_sport).await
                {
                    let ready = h
                        .get("media_ready")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    if !ready {
                        let remote_os = h
                            .get("os")
                            .and_then(|v| v.as_str())
                            .unwrap_or(match config.host_os {
                                OsKind::MacOS => "macos",
                                OsKind::Windows => "windows",
                                _ => "unknown",
                            });
                        let err_msg = if remote_os == "macos" {
                            format!(
                                "目标 Mac（{}）的远程桌面服务尚未就绪，请在目标 Mac 上重启 FastDesk 后重试。",
                                config.host_name
                            )
                        } else {
                            format!(
                                "目标电脑（{}）的远程桌面服务尚未启动，请在对方电脑上打开 FastDesk 后重试。",
                                config.host_name
                            )
                        };
                        steps[0].state = "error".into();
                        steps[0].ms = Some(step1_t.elapsed().as_millis() as u64);
                        steps[0].meta = "未就绪".into();
                        emit_stage("failed", 1, "error", 16, "probing", None, err_msg.clone(), &steps);
                        return Err(err_msg);
                    }
                }
            }
        }

        let requested_route = if guest.is_some(){RouteKind::Auto} else if config.preferred_route != RouteKind::Auto {
            config.preferred_route
        } else {
            state
                .workspace_cfg
                .lock()
                .ok()
                .and_then(|c| c.peer_route_prefs.get(&config.host_name.to_lowercase()).copied())
                .unwrap_or(RouteKind::Auto)
        };

        // FastDesk Core v1 is the unified native single-QUIC engine.
        // Legacy Moonlight/Apollo fallback is disabled by default (opt-in only via
        // `--features legacy-moonlight-fallback`), while preserving all Core retries,
        // direct/relay/Tailscale routing, standby relays, and auto-unlock behavior.
        let use_core_engine = if cfg!(feature = "legacy-moonlight-fallback") {
            state
                .workspace_cfg
                .lock()
                .map(|c| !c.use_apollo_fallback)
                .unwrap_or(true)
        } else {
            true
        };
        let mut core_ep_present = false;
        let mut core_err: Option<String> = None;
        if use_core_engine || guest.is_some() {
            let core_ep_opt = guest.as_ref().map(|g|g.endpoint.clone()).or_else(||state
                .peer_catalog
                .lock()
                .ok()
                .and_then(|cat| {
                    routing::find_peer_in_catalog(&cat, &config.host_name)
                        .or_else(|| routing::find_peer_in_catalog(&cat, &raw_target))
                        .and_then(|d| d.endpoint_id.clone())
                })
                .or_else(|| {
                    raw_target
                        .trim()
                        .parse::<fastdesk_p2p::iroh::EndpointId>()
                        .ok()
                        .map(|_| raw_target.trim().to_string())
                }));
            core_ep_present = core_ep_opt.is_some();
            if let Some(peer_ep_id) = core_ep_opt {
                if let Ok(rt) = ensure_p2p_runtime(&state).await {
                    let keyset=if let Some(ref g)=guest {
                        let secret=g.guest_secret.clone();
                        Some(tokio::task::spawn_blocking(move||derive_workspace_keys(&secret)).await.map_err(|_|"临时分享验证失败")??)
                    }else{rt.workspace_keys().await};
                    if let Some(keys) = keyset {
                        let dial_mode = match requested_route {
                            RouteKind::P2pRelay => TunnelDialMode::RelayOnly,
                            RouteKind::P2pDirect | RouteKind::LanDirect | RouteKind::Tailscale => {
                                TunnelDialMode::DirectPreferred
                            }
                            RouteKind::Auto => TunnelDialMode::Auto,
                        };
                        // A pinned route must really be usable; never fall back silently.
                        {
                            let ws_cfg_pin = state.workspace_cfg.lock().unwrap().clone();
                            let dev_pin = state.peer_catalog.lock().ok().and_then(|cat| {
                                routing::find_peer_in_catalog(&cat, &config.host_name)
                                    .or_else(|| routing::find_peer_in_catalog(&cat, &peer_ep_id))
                            });
                            let pref_relay_pin = dev_pin
                                .as_ref()
                                .and_then(|d| d.preferred_relay_url.clone())
                                .or_else(|| {
                                    resolve_target_relay_for_peer(
                                        &ws_cfg_pin,
                                        &config.host_name,
                                        dev_pin.as_ref(),
                                    )
                                });
                            if let Some(reason) = pinned_route_unavailable(
                                dev_pin.as_ref(),
                                requested_route,
                                pref_relay_pin.as_deref(),
                            ) {
                                steps[0].state = "error".into();
                                steps[0].meta = "失败".into();
                                emit_stage(
                                    "failed",
                                    1,
                                    "error",
                                    16,
                                    "probing",
                                    None,
                                    format!("连接中断：{reason}"),
                                    &steps,
                                );
                                return Err(reason);
                            }
                        }
                        // Pre-resolve saved Windows auto-unlock password in parallel with QUIC dial
                        // & Core handshake so PBKDF2 adds 0ms once the session attaches!
                        let pre_unlock_task = {
                            let snap = state.workspace_cfg.lock().ok().and_then(|c| {
                                if guest.is_none() && c.auto_unlock_on_connect && !c.peer_unlock_secrets.is_empty() {
                                    Some((
                                        c.clone(),
                                        vec![
                                            peer_ep_id.clone(),
                                            raw_target.clone(),
                                            config.host_name.clone(),
                                        ],
                                    ))
                                } else {
                                    None
                                }
                            });
                            snap.map(|(cfg_u, cands)| {
                                tokio::task::spawn_blocking(move || {
                                    let refs: Vec<&str> = cands.iter().map(|s| s.as_str()).collect();
                                    resolve_peer_unlock_password(&cfg_u, &refs)
                                })
                            })
                        };
                        emit_stage(
                            "dial",
                            1,
                            "running",
                            24,
                            "probing",
                            None,
                            "正在建立连接...".into(),
                            &steps,
                        );
                        let ws_cfg_snap = state.workspace_cfg.lock().unwrap().clone();
                        let peer_dev_snap = state
                            .peer_catalog
                            .lock()
                            .ok()
                            .and_then(|cat| {
                                routing::find_peer_in_catalog(&cat, &config.host_name)
                                    .or_else(|| routing::find_peer_in_catalog(&cat, &peer_ep_id))
                            });
                        let target_relay_opt = if requested_route == RouteKind::P2pRelay {
                            resolve_target_relay_for_peer(
                                &ws_cfg_snap,
                                &config.host_name,
                                peer_dev_snap.as_ref(),
                            )
                        } else {
                            None
                        };
                        let dial = if let Some(ref g)=guest {
                            rt.node.connect_core(&g.endpoint,&g.direct_addrs,g.relay_url.as_deref(),dial_mode).await
                        } else { rt
                            .connect_core_observed(
                                &peer_ep_id,
                                dial_mode,
                                target_relay_opt.as_deref(),
                                &|path| {
                                    emit_stage(
                                        "reached",
                                        1,
                                        "running",
                                        30,
                                        &path.link_mode,
                                        path.rtt_ms,
                                        if path.is_relay && dial_mode != TunnelDialMode::RelayOnly {
                                            "中继可达，正在尝试直连…".into()
                                        } else {
                                            "正在确认线路…".into()
                                        },
                                        &steps,
                                    );
                                },
                            )
                            .await };
                        if let Err(e) = &dial {
                            fastdesk_p2p::diag::note(&format!("client {seq} dial failed: {e}"));
                            if guest.is_none() && !fastdesk_core_proto::session::core_unsupported(e) {
                                return Err(format!("{CORE_RETRY}{e}"));
                            }
                            core_err = Some(e.clone());
                        }
                        if let Ok(dialed) = dial {
                            let (conn, owned_relay_ep, path_st, _) = dialed.into_parts();
                            let path_st =
                                if requested_route == RouteKind::P2pDirect && path_st.is_relay {
                                    let waited = fastdesk_p2p::tunnel::wait_for_direct_path(
                                        &conn,
                                        PINNED_DIRECT_WAIT,
                                    )
                                    .await;
                                    if waited.is_relay {
                                        conn.close(0u32.into(), b"pinned_direct_not_punched");
                                        if let Some(ep) = owned_relay_ep {
                                            ep.close().await;
                                        }
                                        steps[0].state = "error".into();
                                        steps[0].meta = "失败".into();
                                        emit_stage(
                                            "failed",
                                            1,
                                            "error",
                                            16,
                                            "probing",
                                            None,
                                            format!("连接中断：{PINNED_DIRECT_NOT_PUNCHED}"),
                                            &steps,
                                        );
                                        return Err(PINNED_DIRECT_NOT_PUNCHED.into());
                                    }
                                    waited
                                } else {
                                    path_st
                                };
                            if guest.is_none() && dial_mode != TunnelDialMode::RelayOnly && path_st.is_relay {
                                let rt_punch = Arc::clone(&rt);
                                let ep_punch = peer_ep_id.clone();
                                let auth_punch = keys.auth_key;
                                let direct_punch = state
                                    .peer_catalog
                                    .lock()
                                    .ok()
                                    .and_then(|cat| routing::find_peer_in_catalog(&cat, &ep_punch))
                                    .map(|d| d.direct_addrs)
                                    .unwrap_or_default();
                                let relay_punch = state
                                    .workspace_cfg
                                    .lock()
                                    .ok()
                                    .and_then(|c| c.primary_relay_url());
                                tauri::async_runtime::spawn(async move {
                                    let _ = rt_punch
                                        .node
                                        .attempt_birthday_punch(
                                            &ep_punch,
                                            &direct_punch,
                                            relay_punch.as_deref(),
                                            &auth_punch,
                                        )
                                        .await;
                                });
                            }
                            let core_link_mode = if requested_route == RouteKind::P2pRelay {
                                "relay".to_string()
                            } else {
                                path_st.link_mode.clone()
                            };
                            let core_route_kind = if core_link_mode == "relay" {
                                RouteKind::P2pRelay
                            } else {
                                RouteKind::P2pDirect
                            };
                            let core_active_relay = if core_route_kind == RouteKind::P2pRelay {
                                path_st
                                    .remote_addr
                                    .as_deref()
                                    .map(normalize_relay_url)
                                    .filter(|s| !s.is_empty())
                                    .or(target_relay_opt.clone())
                            } else {
                                None
                            };
                            let core_route_label = relay_route_label_for_cfg(
                                &ws_cfg_snap,
                                core_route_kind,
                                &core_link_mode,
                                core_active_relay.as_deref(),
                                "",
                            );
                            let core_lane = routing::ui_lane_for_route(core_route_kind, &core_link_mode);
                            steps[0].state = "done".into();
                            steps[0].ms = Some(step1_t.elapsed().as_millis() as u64);
                            steps[0].meta = core_route_label.clone();
                            steps[1].state = "active".into();
                            steps[1].meta = "验证中".into();
                            let verify_started = Instant::now();
                            emit_stage(
                                "route",
                                2,
                                "running",
                                42,
                                &core_lane,
                                path_st.rtt_ms,
                                "正在验证设备并协商画质...".into(),
                                &steps,
                            );
                            let eff_fps = if config.fps == 0 { 60 } else { config.fps };
                            let req_fec = config.fec_group_size;
                            let mut req_spec = fastdesk_core_proto::control::StreamSpec {
                                width: config.width,
                                height: config.height,
                                fps: eff_fps,
                                bitrate_kbps: config.bitrate_kbps,
                                codec: req_codec,
                                chroma444: req_chroma444,
                                ten_bit: req_ten_bit,
                                color_full_range: config.color_full_range,
                                virtual_display: config.display_mode.uses_virtual_display(),
                                privacy_screen: config.display_mode.hides_physical_displays(),
                                display_mode: config.display_mode,
                                dpi_percent: config.dpi_percent,
                                target_display_id: None,
                                secondary_display: false,
                                vfr_enabled: config.vfr_enabled,
                                fec_group_size: req_fec,
                            };
                            // Automatically clamp requested codec/chroma/bit-depth to real local
                            // hardware decode capabilities so Windows/Intel Macs never black-screen!
                            req_spec.clamp_to_decoder_caps(probe_local_decoder_caps());
                            let startup_abr = fastdesk_core_proto::abr::AdaptiveBitrateController::for_stream_start(
                                config.bitrate_kbps,
                                core_link_mode == "relay",
                                core_link_mode == "lan",
                                path_st.rtt_ms,
                            );
                            req_spec.bitrate_kbps = startup_abr.current_bitrate_kbps();
                            let resolved_unlock_pw: Option<String> =
                                if config.host_os != OsKind::MacOS {
                                    match pre_unlock_task {
                                        Some(h) => h.await.ok().flatten(),
                                        None => None,
                                    }
                                } else {
                                    None
                                };
                            match fastdesk_core_proto::session::CoreClientSession::attach_observed(
                                conn,
                                *rt.node.endpoint_id().as_bytes(),
                                keys.auth_key,
                                local_dev_name.clone(),
                                P2pRuntime::local_os(),
                                req_spec.clone(),
                                resolved_unlock_pw.clone(),
                                || emit_stage("client_hello", 2, "running", 52, &core_lane,
                                    path_st.rtt_ms, "ClientHello".into(), &steps),
                            )
                            .await
                            {
                                Ok((client, mut streams)) => {
                                    let mut neg = client.server_hello.negotiated.clone();
                                    steps[1].state = "done".into();
                                    steps[1].ms = Some(verify_started.elapsed().as_millis() as u64);
                                    let codec = match neg.codec {
                                        fastdesk_core_proto::wire::VideoCodec::H264 => "H.264",
                                        fastdesk_core_proto::wire::VideoCodec::Hevc => "HEVC",
                                        fastdesk_core_proto::wire::VideoCodec::Av1 => "AV1",
                                    };
                                    steps[1].meta = format!("{codec} · {} Hz", neg.fps);
                                    steps[2].state = "active".into();
                                    steps[2].meta = "设置中".into();
                                    let display_started = Instant::now();
                                    emit_stage(
                                        "server_hello",
                                        3,
                                        "running",
                                        72,
                                        &core_lane,
                                        path_st.rtt_ms,
                                        "正在设置远端屏幕…".into(),
                                        &steps,
                                    );
                                    let mut init_displays = client.server_hello.displays.clone();
                                    let mut init_active_display_id =
                                        client.server_hello.active_display_id.clone();
                                    let eff_host_os = if client.server_hello.host_os != OsKind::Unknown {
                                        client.server_hello.host_os
                                    } else {
                                        config.host_os
                                    };
                                    let client_arc = Arc::new(client);
                                    if neg.vfr_enabled {
                                        let _ = client_arc
                                            .send_control(
                                                fastdesk_core_proto::control::ControlMessage::SetVfr {
                                                    enabled: true,
                                                    min_idle_fps: 15,
                                                },
                                            )
                                            .await;
                                    }
                                    let auto_unlock_pw: Option<String> =
                                        if eff_host_os == OsKind::Windows {
                                            resolved_unlock_pw
                                        } else {
                                            None
                                        };
                                    let mut pre_unlock_done_ok =
                                        client_arc.server_hello.pre_unlock_ok;
                                    let mut pre_unlock_failed =
                                        client_arc.server_hello.pre_unlock_attempted
                                            && !client_arc.server_hello.pre_unlock_ok;
                                    let mut first_keyframe: Option<
                                        fastdesk_core_proto::wire::VideoFrame,
                                    > = None;

                                    let expect_deferred_promote =
                                        if req_spec.display_mode.uses_virtual_display() {
                                            client_arc
                                                .server_hello
                                                .capabilities
                                                .supports_virtual_display
                                        } else if req_spec.display_mode
                                            == DisplayMode::PhysicalPrivacy
                                        {
                                            client_arc
                                                .server_hello
                                                .capabilities
                                                .supports_privacy_screen
                                        } else {
                                            false
                                        };

                                    // Backwards-compatibility pre-open gate for older v0.2.10 Windows
                                    // hosts without handshake-time `unlock_password` support: complete
                                    // unlock + deferred Super Screen promotion BEFORE opening the native
                                    // window so there is zero flash of Physical -> SuperScreen after entry.
                                    if eff_host_os == OsKind::Windows
                                        && !client_arc.server_hello.pre_unlock_attempted
                                        && req_spec.display_mode != DisplayMode::Physical
                                        && neg.display_mode == DisplayMode::Physical
                                        && expect_deferred_promote
                                    {
                                        if let Some(ref pw) = auto_unlock_pw {
                                            emit_stage(
                                                "unlock",
                                                3,
                                                "running",
                                                82,
                                                &core_lane,
                                                path_st.rtt_ms,
                                                "远端处于锁屏，正在自动解锁...".into(),
                                                &steps,
                                            );
                                            let unlock_t0 = Instant::now();
                                            let _ = client_arc
                                                .send_control(
                                                    fastdesk_core_proto::control::ControlMessage::UnlockDesktop {
                                                        password: pw.clone(),
                                                    },
                                                )
                                                .await;
                                            let mut unlock_phase_done = false;
                                            let mut phase_deadline =
                                                Instant::now() + Duration::from_secs(5);
                                            let mut nudge_stage = 0u8;
                                            loop {
                                                let now = Instant::now();
                                                if now >= phase_deadline {
                                                    break;
                                                }
                                                let remain = phase_deadline - now;
                                                let step_wait =
                                                    remain.min(Duration::from_millis(120));
                                                tokio::select! {
                                                    _ = streams.video_rx.recv() => {}
                                                    _ = streams.audio_rx.recv() => {}
                                                    msg_opt = streams.control_rx.recv() => {
                                                        let Some(msg) = msg_opt else { break; };
                                                        match msg {
                                                            fastdesk_core_proto::control::ControlMessage::UnlockResult { ok, .. } => {
                                                                if !ok {
                                                                    pre_unlock_failed = true;
                                                                    break;
                                                                }
                                                                pre_unlock_done_ok = true;
                                                                unlock_phase_done = true;
                                                                let wait_ms = if unlock_t0.elapsed() < Duration::from_millis(120) {
                                                                    1000
                                                                } else {
                                                                    4200
                                                                };
                                                                phase_deadline = Instant::now() + Duration::from_millis(wait_ms);
                                                            }
                                                            fastdesk_core_proto::control::ControlMessage::DisplayChanged {
                                                                width,
                                                                height,
                                                                fps,
                                                                virtual_display: _,
                                                                display_mode,
                                                                dpi_percent,
                                                                active_display_id,
                                                                displays,
                                                            } => {
                                                                neg.width = width;
                                                                neg.height = height;
                                                                neg.fps = fps;
                                                                neg.display_mode = display_mode;
                                                                neg.virtual_display = display_mode.uses_virtual_display();
                                                                neg.privacy_screen = display_mode.hides_physical_displays();
                                                                if dpi_percent.is_some() {
                                                                    neg.dpi_percent = dpi_percent;
                                                                }
                                                                if !displays.is_empty() {
                                                                    init_displays = displays;
                                                                }
                                                                if !active_display_id.is_empty() {
                                                                    init_active_display_id = active_display_id;
                                                                }
                                                                if display_mode != DisplayMode::Physical {
                                                                    pre_unlock_done_ok = true;
                                                                    break;
                                                                }
                                                            }
                                                            _ => {}
                                                        }
                                                    }
                                                    _ = tokio::time::sleep(step_wait) => {
                                                        if unlock_phase_done {
                                                            let elapsed = unlock_t0.elapsed();
                                                            if nudge_stage == 0 && elapsed >= Duration::from_millis(300) {
                                                                nudge_stage = 1;
                                                                let _ = client_arc
                                                                    .send_control(
                                                                        fastdesk_core_proto::control::ControlMessage::Ping {
                                                                            seq: 9001,
                                                                            client_ts_us: 0,
                                                                        },
                                                                    )
                                                                    .await;
                                                            } else if nudge_stage == 1 && elapsed >= Duration::from_millis(1100) {
                                                                nudge_stage = 2;
                                                                let _ = client_arc
                                                                    .send_control(
                                                                        fastdesk_core_proto::control::ControlMessage::Ping {
                                                                            seq: 9002,
                                                                            client_ts_us: 0,
                                                                        },
                                                                    )
                                                                    .await;
                                                            }
                                                        }
                                                    }
                                                }
                                            }

                                            if neg.display_mode != DisplayMode::Physical {
                                                // Flush any stale pre-switch Physical / lock-screen frames
                                                // and grab a clean post-switch Super Screen keyframe.
                                                let flush_until =
                                                    Instant::now() + Duration::from_millis(140);
                                                loop {
                                                    let now = Instant::now();
                                                    if now >= flush_until {
                                                        break;
                                                    }
                                                    tokio::select! {
                                                        _ = streams.video_rx.recv() => {}
                                                        _ = streams.audio_rx.recv() => {}
                                                        _ = tokio::time::sleep(flush_until - now) => break,
                                                    }
                                                }
                                                while streams.video_rx.try_recv().is_ok() {}
                                                let _ = client_arc
                                                    .send_control(
                                                        fastdesk_core_proto::control::ControlMessage::ForceIdr {
                                                            reason: "post_pre_unlock_ready".into(),
                                                        },
                                                    )
                                                    .await;
                                                let idr_deadline =
                                                    Instant::now() + Duration::from_millis(450);
                                                loop {
                                                    let now = Instant::now();
                                                    if now >= idr_deadline {
                                                        break;
                                                    }
                                                    tokio::select! {
                                                        _ = streams.audio_rx.recv() => {}
                                                        vf_opt = streams.video_rx.recv() => {
                                                            let Some(vf) = vf_opt else { break; };
                                                            if vf.meta.is_keyframe() {
                                                                first_keyframe = Some(vf);
                                                                break;
                                                            }
                                                        }
                                                        _ = tokio::time::sleep(idr_deadline - now) => break,
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    // Keep showing the connection steps until there is a picture: the
                                    // host holds its first frame while its desktop is still black.
                                    // Open the window anyway after a while.
                                    if first_keyframe.is_none() {
                                        first_keyframe = video_queue::first_keyframe(
                                            &mut streams.video_rx,
                                            |vf| vf.meta.is_keyframe(),
                                            Duration::from_millis(3500),
                                        )
                                        .await;
                                    }
                                    let core_stop = Arc::new(AtomicBool::new(false));
                                    let clip_stop = Arc::new(AtomicBool::new(false));
                                    let monitor_stop = Arc::new(AtomicBool::new(false));
                                    let core_clip = if guest.is_none() && client_arc.supports_clipboard {
                                        Some(Arc::new(CoreClipboardSync::new(
                                            app.clone(),
                                            Arc::clone(&client_arc),
                                            Arc::clone(&state.clip_paused),
                                            Arc::clone(&state.clip_history),
                                        )))
                                    } else {
                                        None
                                    };
                                    let (mut video_queue, video_queue_depth) =
                                        video_queue::VideoQueue::new(streams.video_rx);
                                    let active_core = Arc::new(ActiveCoreSession {
                                        #[cfg(target_os = "macos")]
                                        voice: Arc::default(),
                                        #[cfg(target_os = "macos")]
                                        agent: Arc::default(),
                                        client: Arc::clone(&client_arc),
                                        host_ep_id: peer_ep_id.clone(),
                                        owned_relay_ep: Mutex::new(owned_relay_ep),
                                        spec: Mutex::new(neg.clone()),
                                        fec_pinned: AtomicBool::new(req_fec != 4),
                                        displays: Mutex::new(init_displays),
                                        active_display_id: Mutex::new(init_active_display_id),
                                        stop: Arc::clone(&core_stop),
                                        reconnecting: AtomicBool::new(false),
                                        video_queue_depth,
                                        unlock_password: Mutex::new(auto_unlock_pw.clone()),
                                        pending_unlock: Mutex::new(None),
                                        pending_display: Mutex::new(None),
                                        clipboard: core_clip.clone(),
                                    });

                                    steps[2].state = "done".into();
                                    steps[2].ms = Some(display_started.elapsed().as_millis() as u64);
                                    let decoder_started = Instant::now();
                                    steps[2].meta = format!("{}×{}", neg.width, neg.height);
                                    steps[3].state = "active".into();
                                    steps[3].meta = "解码中".into();
                                    emit_stage(
                                        "display",
                                        4,
                                        "running",
                                        90,
                                        &core_lane,
                                        path_st.rtt_ms,
                                        "已连接，正在启动解码...".into(),
                                        &steps,
                                    );

                                    let orb_win = app
                                        .get_webview_window("orb")
                                        .ok_or_else(|| "orb window not found".to_string())?;
                                    #[cfg(target_os = "macos")]
                                    let orb_native_addr: usize = orb_win
                                        .ns_window()
                                        .map(|p| p as usize)
                                        .map_err(|e| format!("failed to get orb ns_window: {e}"))?;
                                    #[cfg(target_os = "windows")]
                                    let orb_native_addr: usize = orb_win
                                        .hwnd()
                                        .map(|h| h.0 as usize)
                                        .map_err(|e| format!("failed to get orb hwnd: {e}"))?;
                                    let orb_native = orb_native_addr as *mut std::ffi::c_void;
                                    let title = format!("FastDesk Core · {display_host_name}");
                                    let theme_mode =
                                        state.theme_mode.lock().map(|g| *g).unwrap_or(0);
                                    if let Ok(mut g) = state.host_muted.lock() {
                                        *g = false;
                                    }
                                    if let Ok(mut g) = state.auto_lock_on_disconnect.lock() {
                                        *g = false;
                                    }
                                    if let Ok(mut g) = state.hide_local_cursor.lock() {
                                        *g = None;
                                    }

                                    let (input_tx, input_rx) =
                                        tokio::sync::mpsc::unbounded_channel::<
                                            fastdesk_core_proto::control::CoreInputEvent,
                                        >();
                                    let core_feeder = {
                                        let mut slot =
                                            state.stream.lock().map_err(|e| e.to_string())?;
                                        let handle = NativeStreamHandle::open(
                                            &title,
                                            config.host_name.clone(),
                                            eff_host_os,
                                            1280.0,
                                            820.0,
                                            orb_native,
                                            config.keymap_mode,
                                            config.mouse_mode,
                                            neg.privacy_screen,
                                            neg.virtual_display,
                                            neg.chroma444,
                                            core_link_mode.clone(),
                                            if core_link_mode == "relay" {
                                                "p2p-relay".into()
                                            } else {
                                                "p2p-direct".into()
                                            },
                                            neg.fps,
                                            neg.bitrate_kbps,
                                            None,
                                        );
                                        handle.set_route_info(
                                            core_link_mode.clone(),
                                            if core_link_mode == "relay" {
                                                "p2p-relay".into()
                                            } else {
                                                "p2p-direct".into()
                                            },
                                            core_route_kind.as_str().into(),
                                            core_route_label.clone(),
                                            path_st.rtt_ms,
                                        );
                                        handle.set_display_mode(neg.display_mode);
                                        handle.set_stream_engine("core");
                                        handle.set_appearance(theme_mode);
                                        handle.set_core_color_full_range(neg.color_full_range);
                                        handle.set_display_shortcut_hook(display_shortcut_hook(
                                            app.clone(),
                                            Arc::downgrade(&active_core),
                                        ));
                                        #[cfg(target_os = "macos")]
                                        let voice_input = Arc::clone(&active_core.voice);
                                        #[cfg(target_os = "macos")]
                                        let agent_input = Arc::clone(&active_core.agent);
                                        handle.attach_core_session(
                                            neg.width,
                                            neg.height,
                                            neg.fps,
                                            neg.codec
                                                != fastdesk_core_proto::wire::VideoCodec::H264,
                                            neg.chroma444,
                                            neg.ten_bit,
                                            Arc::new(move |ev| {
                                                #[cfg(target_os = "macos")]
                                                voice_input.manual(&ev);
                                                #[cfg(target_os = "macos")]
                                                agent_input.manual(&ev);
                                                let _ = input_tx.send(ev);
                                            }),
                                        );
                                        if let Some(r) = path_st.rtt_ms {
                                            handle.update_core_rtt(r);
                                        }
                                        let feeder = handle.core_feeder();
                                        #[cfg(target_os = "windows")]
                                        {
                                            let app_menu = app.clone();
                                            handle.set_dismiss_menu_hook(Arc::new(move || {
                                                let _ = app_menu.emit_to("orb", "fastdesk-dismiss-menu", ());
                                            }));
                                        }
                                        let app_orb = app.clone();
                                        handle.set_orb_state_hook(Arc::new(move |is_fs, visible| {
                                            let _ = app_orb.emit_to(
                                                "orb",
                                                "fastdesk-orb-state",
                                                json!({ "is_fullscreen": is_fs, "visible": visible }),
                                            );
                                        }));
                                        let app_on_close = app.clone();
                                        handle.set_on_closed_hook(Arc::new(move || {
                                            let app_c = app_on_close.clone();
                                            tauri::async_runtime::spawn(async move {
                                                let st = app_c.state::<AppState>();
                                                teardown_active_session_for(&app_c, &st, seq).await;
                                            });
                                        }));
                                        if let Ok(f) = state.display_filter.lock() {
                                            handle.set_display_filter(f.0, f.1);
                                        }
                                        *slot = Some(handle);
                                        feeder
                                    };

                                    let mut stored_cfg = config.clone();
                                    stored_cfg.host_os = eff_host_os;
                                    stored_cfg.width = neg.width;
                                    stored_cfg.height = neg.height;
                                    stored_cfg.fps = neg.fps;
                                    stored_cfg.display_mode = neg.display_mode;
                                    stored_cfg.virtual_display = neg.display_mode.uses_virtual_display();
                                    stored_cfg.privacy_screen = neg.display_mode.hides_physical_displays();
                                    stored_cfg.dpi_percent = neg.dpi_percent;
                                    stored_cfg.preferred_route = core_route_kind;
                                    stored_cfg.color_full_range = neg.color_full_range;
                                    stored_cfg.fec_group_size = req_fec;
                                    stored_cfg.vfr_enabled = neg.vfr_enabled;
                                    if let Ok(mut g) = state.meta.lock() {
                                        *g = Some(ActiveSessionMeta {
                                            session_id: seq,
                                            peer_name: config.host_name.clone(),
                                            raw_target: raw_target.clone(),
                                            host_ip: String::new(),
                                            https_port: 0,
                                            sidecar_ip: String::new(),
                                            sidecar_port: 0,
                                            remote_media_port: config.media_port,
                                            remote_sidecar_port: sidecar_port,
                                            clip_stop: Arc::clone(&clip_stop),
                                            monitor_stop: Arc::clone(&monitor_stop),
                                            last_privacy: stored_cfg.privacy_screen,
                                            current_config: stored_cfg,
                                            link_mode: core_link_mode.clone(),
                                            _relay_region: if core_link_mode == "relay" {
                                                "p2p-relay".into()
                                            } else {
                                                "p2p-direct".into()
                                            },
                                            active_route_kind: core_route_kind,
                                            active_route_label: core_route_label.clone(),
                                            active_rtt_ms: path_st.rtt_ms,
                                            active_relay_url: core_active_relay.clone(),
                                            last_switch_at: Instant::now(),
                                            manual_route_pinned: false,
                                            _bridge: None,
                                            core: Some(Arc::clone(&active_core)),
                                        });
                                    }
                                    spawn_mute_host_on_connect(app.clone(), seq);

                                    video_queue.prime(first_keyframe, |vf| vf.meta.is_keyframe());
                                    // Never replay a window creation backlog of old audio.
                                    for _ in 0..streams.audio_rx.len().saturating_sub(3) {
                                        let _ = streams.audio_rx.try_recv();
                                    }
                                    if pre_unlock_failed {
                                        let _ = app.emit_to(
                                            "orb",
                                            "fastdesk-unlock-status",
                                            json!({
                                                "phase": "done",
                                                "ok": false,
                                                "message": "自动解锁未成功，请手动输入或核对密码"
                                            }),
                                        );
                                    }

                                    // The window can open before any video arrives. Finish the trace
                                    // only on an actual keyframe, without blocking window creation.
                                    let mut first_video = Some((app.clone(), ConnectStageEvent {
                                        milestone: "keyframe",
                                        session_seq: seq,
                                        stage: 4,
                                        status: "done".into(),
                                        percent: 100,
                                        elapsed_ms: 0,
                                        host_name: config.host_name.clone(),
                                        local_name: local_dev_name.clone(),
                                        link_mode: core_lane.clone(),
                                        rtt_ms: path_st.rtt_ms,
                                        protocol_line: "IDR".into(),
                                        steps: steps.clone(),
                                    }));

                                    // Pump 1: Queued video frames -> native hardware decoder without the state.stream lock.
                                    let feeder_v = core_feeder.clone();
                                    let stop_v = Arc::clone(&core_stop);
                                    let cli_v = Arc::clone(&client_arc);
                                    tauri::async_runtime::spawn(async move {
                                        while let Some(vf) = video_queue.recv().await {
                                            if stop_v.load(Ordering::Relaxed) {
                                                break;
                                            }
                                            let need_idr = feeder_v.submit_video(
                                                &vf.payload,
                                                vf.meta.is_keyframe(),
                                                vf.meta.frame_id,
                                                vf.meta.capture_ts_us as u64,
                                            );
                                            if first_video.is_some() && vf.meta.is_keyframe() {
                                                if let Some((app, mut event)) = first_video.take() {
                                                    event.elapsed_ms = t0.elapsed().as_millis() as u64;
                                                    fastdesk_p2p::diag::note(&format!("client {seq} keyframe at {} ms", event.elapsed_ms));
                                                    event.steps[3].state = "done".into();
                                                    event.steps[3].ms = Some(decoder_started.elapsed().as_millis() as u64);
                                                    event.steps[3].meta = "IDR".into();
                                                    // The video pump must never wait on the WebView.
                                                    tauri::async_runtime::spawn(async move {
                                                        let _ = app.emit("fastdesk-connect-stage", event);
                                                    });
                                                }
                                            }
                                            if need_idr {
                                                cli_v.request_idr_throttled("decoder_need_idr").await;
                                            }
                                        }
                                    });

                                    // Pump 2: Lock-free Opus audio packets -> CoreAudio / WASAPI (ZERO state.stream lock!)
                                    #[cfg(target_os = "macos")]
                                    let voice_audio = Arc::clone(&active_core.voice);
                                    let feeder_a = core_feeder;
                                    let stop_a = Arc::clone(&core_stop);
                                    tauri::async_runtime::spawn(async move {
                                        while let Some(ap) = streams.audio_rx.recv().await {
                                            if stop_a.load(Ordering::Relaxed) {
                                                break;
                                            }
                                            #[cfg(target_os = "macos")]
                                            if voice_audio.active() {
                                                continue;
                                            }
                                            feeder_a.submit_audio(&ap.opus_payload);
                                        }
                                    });

                                    // Native bidirectional QUIC clipboard sync (text + PNG, 60ms change-seq watch + pre-paste ACK)
                                    if let Some(ref clip) = core_clip {
                                        let clip_c = Arc::clone(clip);
                                        let stop_core_c = Arc::clone(&core_stop);
                                        let stop_clip_c = Arc::clone(&clip_stop);
                                        let mut clip_rx = streams.clipboard_rx;
                                        tauri::async_runtime::spawn(async move {
                                            clip_c
                                                .sync_local_if_changed(
                                                    Some(Duration::from_millis(500)),
                                                    true,
                                                )
                                                .await;
                                            let mut tick =
                                                tokio::time::interval(Duration::from_millis(60));
                                            tick.set_missed_tick_behavior(
                                                tokio::time::MissedTickBehavior::Skip,
                                            );
                                            loop {
                                                if stop_core_c.load(Ordering::Relaxed)
                                                    || stop_clip_c.load(Ordering::Relaxed)
                                                {
                                                    break;
                                                }
                                                tokio::select! {
                                                    _ = tick.tick() => {
                                                        clip_c
                                                            .sync_local_if_changed(
                                                                Some(Duration::from_millis(300)),
                                                                false,
                                                            )
                                                            .await;
                                                    }
                                                    pkt_opt = clip_rx.recv() => {
                                                        match pkt_opt {
                                                            Some(pkt) => clip_c.apply_remote_packet(pkt).await,
                                                            None => break,
                                                        }
                                                    }
                                                }
                                            }
                                        });
                                    }

                                    // Pump 3: Coalesced & batched binary input forwarding + Pre-Paste Flush + Post-Copy hints
                                    spawn_core_input_pump(
                                        input_rx,
                                        Arc::clone(&core_stop),
                                        Arc::clone(&client_arc),
                                        core_clip.clone(),
                                        client_arc
                                            .supports_clipboard
                                            .then(|| Arc::clone(&client_arc)),
                                    );

                                    // Pump 4: Control telemetry, live QUIC path sync, real loss_ppm -> ABR, RTT & auto-unlock
                                    let app_c = app.clone();
                                    let stop_c = Arc::clone(&core_stop);
                                    let cli_c = Arc::clone(&client_arc);
                                    let active_core_c = Arc::clone(&active_core);
                                    let mut cur_cfg_bitrate = config.bitrate_kbps;
                                    let init_is_relay = core_link_mode == "relay";
                                    let core_session_id = seq;
                                    let core_peer_norm = config.host_name.to_lowercase();
                                    let core_peer_ep = peer_ep_id.clone();
                                    let core_custom_relay = !ws_defaults.relay_url.trim().is_empty();
                                    let mut last_link_mode = core_link_mode.clone();
                                    let mut last_is_relay = init_is_relay;
                                    let mut last_reported_rtt: Option<u32> = path_st.rtt_ms;
                                    tauri::async_runtime::spawn(async move {
                                        // Keep the controller that negotiated the startup bitrate.
                                        let mut abr = startup_abr;
                                        let mut last_abr_nack_recovered = Some(cli_c.smoothness_stats().0);
                                        // Fast one-shot auto-unlock: triggers immediately on the first
                                        // LockScreen state (arrives in ~6ms from Ping #1), with a 220ms
                                        // fallback if initial state is Reattaching; never retries in a loop!
                                        let mut auto_unlock_armed =
                                            auto_unlock_pw.is_some() && !pre_unlock_failed;
                                        let mut auto_unlock_in_flight = false;
                                        let mut saw_normal_desktop = pre_unlock_done_ok;
                                        let mut initial_unlock_done = !auto_unlock_armed
                                            || pre_unlock_done_ok
                                            || pre_unlock_failed;
                                        let fallback_unlock_sleep =
                                            tokio::time::sleep(Duration::from_millis(220));
                                        tokio::pin!(fallback_unlock_sleep);
                                        let ping_epoch = Instant::now();
                                        let mut pending_ping: Option<(u64, Instant)> = None;
                                        let mut last_app_rtt_ms: Option<u32> = None;
                                        let mut last_pong_at: Option<Instant> = None;
                                        let mut ping_seq = 1u64;
                                        let mut health_notified_disconnected = false;
                                        let mut tick =
                                            tokio::time::interval(Duration::from_secs(1));
                                        // Missed ticks cannot provide independent queue samples.
                                        tick.set_missed_tick_behavior(
                                            tokio::time::MissedTickBehavior::Delay,
                                        );
                                        loop {
                                            tokio::select! {
                                                _ = &mut fallback_unlock_sleep, if !initial_unlock_done && auto_unlock_armed && !auto_unlock_in_flight => {
                                                    initial_unlock_done = true;
                                                    if let Some(ref pw) = auto_unlock_pw {
                                                        auto_unlock_armed = false;
                                                        auto_unlock_in_flight = true;
                                                        let _ = app_c.emit_to(
                                                            "orb",
                                                            "fastdesk-unlock-status",
                                                            json!({ "phase": "unlocking", "ok": true, "message": "" }),
                                                        );
                                                        let _ = cli_c
                                                            .send_control(
                                                                fastdesk_core_proto::control::ControlMessage::UnlockDesktop {
                                                                    password: pw.clone(),
                                                                },
                                                            )
                                                            .await;
                                                    }
                                                }
                                                _ = tick.tick() => {
                                                    if stop_c.load(Ordering::Relaxed) {
                                                        break;
                                                    }
                                                    if active_core_c.reconnecting.load(Ordering::Acquire) {
                                                        last_abr_nack_recovered = None;
                                                        abr.reset_client_queue_streak();
                                                        let _ = cli_c.take_video_rx();
                                                        pending_ping = None;
                                                        last_app_rtt_ms = None;
                                                        last_pong_at = None;
                                                        continue;
                                                    }
                                                    if !cli_c.is_connection_broken()
                                                        && cli_c.ms_since_last_control() < 3500
                                                    {
                                                        health_notified_disconnected = false;
                                                    }
                                                    let inflight_ping_ms = pending_ping
                                                        .map(|(_, sent_at)| sent_at.elapsed().as_millis().min(10_000) as u32)
                                                        .unwrap_or(0);
                                                    let cur_ping_seq = ping_seq;
                                                    let ping_ts_us = ping_epoch.elapsed().as_micros().max(1) as u64;
                                                    let ping_res = cli_c
                                                        .send_control(
                                                            fastdesk_core_proto::control::ControlMessage::Ping {
                                                                seq: cur_ping_seq,
                                                                client_ts_us: ping_ts_us,
                                                            },
                                                        )
                                                        .await;
                                                    ping_seq = ping_seq.wrapping_add(1);
                                                    if ping_res.is_ok() && pending_ping.is_none() {
                                                        pending_ping = Some((cur_ping_seq, Instant::now()));
                                                    }
                                                    if cli_c.is_migrating() {
                                                        continue;
                                                    }
                                                    let conn_dead = cli_c.is_connection_broken() || ping_res.is_err();
                                                    let stalled = cli_c.ms_since_last_control() >= 4000
                                                        && cli_c.ms_since_last_video() >= 3500;
                                                    if (conn_dead || stalled) && !health_notified_disconnected {
                                                        last_abr_nack_recovered = None;
                                                        abr.reset_client_queue_streak();
                                                        let _ = cli_c.take_video_rx();
                                                        pending_ping = None;
                                                        last_app_rtt_ms = None;
                                                        last_pong_at = None;
                                                        let st = app_c.state::<AppState>();
                                                        fastdesk_p2p::diag::note(&format!(
                                                            "client {core_session_id} link lost: {}, no control for {} ms, no video for {} ms",
                                                            cli_c.current_connection().close_reason().map_or("open".into(), |r| r.to_string()),
                                                            cli_c.ms_since_last_control(),
                                                            cli_c.ms_since_last_video(),
                                                        ));
                                                        if let Some(by) = cli_c.taken_over_by() {
                                                            health_notified_disconnected = true;
                                                            report_taken_over(&app_c, &st, by).await;
                                                            continue;
                                                        }
                                                        match reconnect_active_core_session(&app_c, &st, core_session_id, true).await {
                                                            Ok(()) => {
                                                                health_notified_disconnected = false;
                                                                if let Ok(g) = st.meta.lock() {
                                                                    if let Some(m) = g.as_ref().filter(|m| m.session_id == core_session_id) {
                                                                        last_link_mode = m.link_mode.clone();
                                                                        last_is_relay = m.active_route_kind == RouteKind::P2pRelay;
                                                                        last_reported_rtt = m.active_rtt_ms;
                                                                        abr = fastdesk_core_proto::abr::AdaptiveBitrateController::for_stream_start(
                                                                            cur_cfg_bitrate,
                                                                            last_is_relay,
                                                                            last_link_mode == "lan",
                                                                            last_reported_rtt,
                                                                        );
                                                                    }
                                                                }
                                                            }
                                                            Err(_) => {
                                                                health_notified_disconnected = true;
                                                            }
                                                        }
                                                        continue;
                                                    }
                                                    if health_notified_disconnected {
                                                        continue;
                                                    }
                                                    let path = fastdesk_p2p::tunnel::inspect_connection_path(
                                                        &cli_c.current_connection(),
                                                    );
                                                    let fresh_app_rtt = last_pong_at
                                                        .filter(|t| t.elapsed() <= Duration::from_secs(3))
                                                        .and_then(|_| last_app_rtt_ms);
                                                    let overdue_ping_rtt = (inflight_ping_ms >= 150)
                                                        .then_some(inflight_ping_ms);
                                                    // Combine QUIC path RTT with real end-to-end control Ping-Pong
                                                    // RTT (and overdue in-flight Ping age) so video queue bloat on
                                                    // TCP-backed relays triggers immediate ABR backoff, without
                                                    // fabricating a baseline RTT when no sample is available yet.
                                                    let measured_rtt = [path.rtt_ms, fresh_app_rtt, overdue_ping_rtt]
                                                        .into_iter()
                                                        .flatten()
                                                        .max();
                                                    let real_loss_ppm = cli_c.take_loss_ppm();
                                                    let rx = cli_c.take_video_rx();
                                                    let display_rtt_opt = measured_rtt;
                                                    let st = app_c.state::<AppState>();
                                                    if let Ok(slot) = st.stream.lock() {
                                                        if let (Some(h), Some(rtt)) = (slot.as_ref(), measured_rtt) {
                                                            h.update_core_rtt(rtt);
                                                        }
                                                    }
                                                    if path.link_mode != last_link_mode
                                                        || path.is_relay != last_is_relay
                                                        || display_rtt_opt != last_reported_rtt
                                                    {
                                                        let upgraded_to_direct =
                                                            last_is_relay && !path.is_relay;
                                                        let actual_kind = if path.is_relay {
                                                            RouteKind::P2pRelay
                                                        } else {
                                                            RouteKind::P2pDirect
                                                        };
                                                        let region = if path.is_relay {
                                                            if core_custom_relay {
                                                                "custom-relay".to_string()
                                                            } else {
                                                                "iroh-relay".to_string()
                                                            }
                                                        } else {
                                                            "p2p-direct".to_string()
                                                        };
                                                        let path_relay = if path.is_relay {
                                                            path.remote_addr
                                                                .as_deref()
                                                                .map(normalize_relay_url)
                                                                .filter(|s| !s.is_empty())
                                                        } else {
                                                            None
                                                        };
                                                        let ws_cfg_loop = st
                                                            .workspace_cfg
                                                            .lock()
                                                            .map(|c| c.clone())
                                                            .unwrap_or_default();
                                                        let new_label = relay_route_label_for_cfg(
                                                            &ws_cfg_loop,
                                                            actual_kind,
                                                            &path.link_mode,
                                                            path_relay.as_deref(),
                                                            &region,
                                                        );
                                                        let mut meta_matched = false;
                                                        let mut meta_bitrate_kbps = 0u32;
                                                        if let Ok(mut g) = st.meta.lock() {
                                                            if let Some(m) = g
                                                                .as_mut()
                                                                .filter(|m| m.session_id == core_session_id)
                                                            {
                                                                m.link_mode = path.link_mode.clone();
                                                                m.active_route_kind = actual_kind;
                                                                m.active_route_label =
                                                                    new_label.clone();
                                                                m.active_rtt_ms = display_rtt_opt;
                                                                if path_relay.is_some() || !path.is_relay {
                                                                    m.active_relay_url = path_relay.clone();
                                                                }
                                                                if upgraded_to_direct {
                                                                    m.last_switch_at = Instant::now();
                                                                }
                                                                meta_bitrate_kbps =
                                                                    m.current_config.bitrate_kbps;
                                                                meta_matched = true;
                                                            }
                                                        }
                                                        if meta_matched {
                                                            if let Ok(slot) = st.stream.lock() {
                                                                if let Some(h) = slot.as_ref() {
                                                                    h.set_route_info(
                                                                        path.link_mode.clone(),
                                                                        region.clone(),
                                                                        actual_kind.as_str().into(),
                                                                        new_label.clone(),
                                                                        display_rtt_opt,
                                                                    );
                                                                }
                                                            }
                                                            if let Ok(mut cat) = st.peer_catalog.lock() {
                                                                if let Some(dev) = cat.values_mut().find(|d| {
                                                                    d.name.eq_ignore_ascii_case(&core_peer_norm)
                                                                        || d.endpoint_id.as_deref()
                                                                            == Some(core_peer_ep.as_str())
                                                                }) {
                                                                    if !path.is_relay {
                                                                        if let Some(r_dir) = dev
                                                                            .routes
                                                                            .iter_mut()
                                                                            .find(|r| r.kind == RouteKind::P2pDirect)
                                                                        {
                                                                            r_dir.available = true;
                                                                            r_dir.rtt_ms = path.rtt_ms;
                                                                            r_dir.link_mode =
                                                                                path.link_mode.clone();
                                                                            if let Some(ref addr) = path.remote_addr {
                                                                                r_dir.detail = format!(
                                                                                    "QUIC 直连 · {addr}"
                                                                                );
                                                                            }
                                                                        }
                                                                    } else {
                                                                        let rel_idx = path_relay
                                                                            .as_ref()
                                                                            .and_then(|pr| {
                                                                                dev.routes.iter().position(|r| {
                                                                                    r.kind == RouteKind::P2pRelay
                                                                                        && r.relay_url.as_deref().map(normalize_relay_url).as_deref() == Some(pr.as_str())
                                                                                })
                                                                            })
                                                                            .or_else(|| {
                                                                                dev.routes.iter().position(|r| r.kind == RouteKind::P2pRelay)
                                                                            });
                                                                        if let Some(r_rel) = rel_idx.and_then(|i| dev.routes.get_mut(i)) {
                                                                            r_rel.available = true;
                                                                            r_rel.rtt_ms = path.rtt_ms;
                                                                            r_rel.link_mode = "relay".into();
                                                                        }
                                                                    }
                                                                    if dev.preferred_route == RouteKind::Auto
                                                                        || dev.preferred_route == actual_kind
                                                                    {
                                                                        if let Some(best) = select_best_route_with_relay(
                                                                            &dev.routes,
                                                                            dev.preferred_route,
                                                                            dev.preferred_relay_url.as_deref(),
                                                                        )
                                                                        .cloned()
                                                                        {
                                                                            apply_selected_route(dev, best);
                                                                        }
                                                                    }
                                                                }
                                                            }
                                                            if upgraded_to_direct {
                                                                let _ = app_c.emit(
                                                                    "fastdesk-route-switched",
                                                                    RouteSwitchedEvent {
                                                                        route_kind: RouteKind::P2pDirect,
                                                                        route_label: new_label,
                                                                        link_mode: path.link_mode.clone(),
                                                                        rtt_ms: path.rtt_ms,
                                                                        relay_url: None,
                                                                        bitrate_kbps: meta_bitrate_kbps,
                                                                        auto_triggered: true,
                                                                        seamless: true,
                                                                    },
                                                                );
                                                            }
                                                            last_link_mode = path.link_mode.clone();
                                                            last_is_relay = path.is_relay;
                                                            last_reported_rtt = display_rtt_opt;
                                                        }
                                                    }
                                                    // A fabricated RTT during path selection can permanently lower
                                                    // the controller's baseline and trigger repeated bitrate cuts.
                                                    if let Some(latest_cfg_br) = st
                                                        .meta
                                                        .lock()
                                                        .ok()
                                                        .and_then(|g| {
                                                            g.as_ref()
                                                                .filter(|m| m.session_id == core_session_id)
                                                                .map(|m| m.current_config.bitrate_kbps)
                                                        })
                                                    {
                                                        if latest_cfg_br != cur_cfg_bitrate {
                                                            cur_cfg_bitrate = latest_cfg_br;
                                                            abr.set_ceiling(if cur_cfg_bitrate == 0 {
                                                                200_000
                                                            } else {
                                                                cur_cfg_bitrate
                                                            });
                                                        }
                                                    }
                                                    if let (true, Some(rtt)) = (cur_cfg_bitrate == 0, measured_rtt) {
                                                        let nack_recovered = cli_c.smoothness_stats().0;
                                                        let interval_nack_recovered = last_abr_nack_recovered
                                                            .replace(nack_recovered)
                                                            .map_or(0, |last| nack_recovered.saturating_sub(last));
                                                        let previous_bitrate = abr.current_bitrate_kbps();
                                                        let dec = abr.on_sample_with_nack_recoveries(
                                                            fastdesk_core_proto::abr::NetworkSample {
                                                                rtt_ms: rtt,
                                                                loss_ppm: real_loss_ppm,
                                                                is_relay: path.is_relay,
                                                                is_lan: path.link_mode == "lan",
                                                                client_queue_frames: active_core_c.decode_queue_frames(),
                                                                observed_rx_kbps: Some(rx.average_kbps),
                                                                peak_rx_kbps: Some(rx.peak_kbps),
                                                            },
                                                            interval_nack_recovered,
                                                        );
                                                        if dec.target_bitrate_kbps != previous_bitrate {
                                                            let _ = cli_c
                                                                .send_control(
                                                                    fastdesk_core_proto::control::ControlMessage::SetBitrate {
                                                                        bitrate_kbps: dec.target_bitrate_kbps,
                                                                    },
                                                                )
                                                                .await;
                                                            if let Ok(slot) = st.stream.lock() {
                                                                if let Some(h) = slot.as_ref() {
                                                                    h.set_target_bitrate_kbps(dec.target_bitrate_kbps);
                                                                }
                                                            }
                                                        }
                                                        if dec.changed {
                                                            if !active_core_c.fec_pinned.load(Ordering::Relaxed) {
                                                                let _ = cli_c
                                                                    .send_control(
                                                                        fastdesk_core_proto::control::ControlMessage::SetFec {
                                                                            group_size: dec.fec_group_size,
                                                                        },
                                                                    )
                                                                    .await;
                                                            }
                                                        }
                                                    } else {
                                                        last_abr_nack_recovered = None;
                                                    }
                                                }
                                                msg_opt = streams.control_rx.recv() => {
                                                    let Some(msg) = msg_opt else {
                                                        break;
                                                    };
                                                    if stop_c.load(Ordering::Relaxed) {
                                                        break;
                                                    }
                                                    match msg {
                                                        fastdesk_core_proto::control::ControlMessage::DisplayChanged {
                                                            width,
                                                            height,
                                                            fps,
                                                            virtual_display: _,
                                                            display_mode,
                                                            dpi_percent,
                                                            active_display_id,
                                                            displays,
                                                        } => {
                                                            if let Ok(mut sg) = active_core_c.spec.lock() {
                                                                sg.width = width;
                                                                sg.height = height;
                                                                sg.fps = fps;
                                                                sg.display_mode = display_mode;
                                                                sg.virtual_display = display_mode.uses_virtual_display();
                                                                sg.privacy_screen = display_mode.hides_physical_displays();
                                                                if dpi_percent.is_some() {
                                                                    sg.dpi_percent = dpi_percent;
                                                                }
                                                            }
                                                            if !active_display_id.is_empty() {
                                                                if let Ok(mut ad) = active_core_c.active_display_id.lock() {
                                                                    *ad = active_display_id.clone();
                                                                }
                                                            }
                                                            if !displays.is_empty() {
                                                                if let Ok(mut dl) = active_core_c.displays.lock() {
                                                                    *dl = displays.clone();
                                                                }
                                                            }
                                                            let st = app_c.state::<AppState>();
                                                            if let Ok(mut mg) = st.meta.lock() {
                                                                if let Some(m) = mg.as_mut() {
                                                                    m.current_config.width = width;
                                                                    m.current_config.height = height;
                                                                    m.current_config.fps = fps;
                                                                    m.current_config.display_mode = display_mode;
                                                                    m.current_config.virtual_display = display_mode.uses_virtual_display();
                                                                    m.current_config.privacy_screen = display_mode.hides_physical_displays();
                                                                    m.last_privacy = display_mode.hides_physical_displays();
                                                                    if dpi_percent.is_some() {
                                                                        m.current_config.dpi_percent = dpi_percent;
                                                                    }
                                                                }
                                                            }
                                                            if let Ok(slot) = st.stream.lock() {
                                                                if let Some(h) = slot.as_ref() {
                                                                    h.set_display_mode(display_mode);
                                                                    h.update_video_size(width, height);
                                                                }
                                                            }
                                                            if let Ok(mut slot) = active_core_c.pending_display.lock() {
                                                                if let Some(tx) = slot.take() {
                                                                    let _ = tx.send((
                                                                        width,
                                                                        height,
                                                                        fps,
                                                                        display_mode,
                                                                        dpi_percent,
                                                                        active_display_id,
                                                                        displays,
                                                                    ));
                                                                }
                                                            }
                                                        }
                                                        fastdesk_core_proto::control::ControlMessage::DisplayList {
                                                            active_display_id,
                                                            displays,
                                                        } => {
                                                            if !active_display_id.is_empty() {
                                                                if let Ok(mut ad) = active_core_c.active_display_id.lock() {
                                                                    *ad = active_display_id;
                                                                }
                                                            }
                                                            if !displays.is_empty() {
                                                                if let Ok(mut dl) = active_core_c.displays.lock() {
                                                                    *dl = displays;
                                                                }
                                                            }
                                                        }
                                                        fastdesk_core_proto::control::ControlMessage::UnlockResult { ok, message } => {
                                                            let was_auto = auto_unlock_in_flight;
                                                            auto_unlock_in_flight = false;
                                                            let manual_waiter = active_core_c
                                                                .pending_unlock
                                                                .lock()
                                                                .ok()
                                                                .and_then(|mut slot| slot.take());
                                                            if let Some(tx) = manual_waiter {
                                                                let _ = tx.send((ok, message));
                                                            } else if was_auto {
                                                                // Never spam retries on failed auto-unlock; update topbar cleanly.
                                                                let _ = app_c.emit_to(
                                                                    "orb",
                                                                    "fastdesk-unlock-status",
                                                                    json!({ "phase": "done", "ok": ok, "message": message }),
                                                                );
                                                            }
                                                        }
                                                        fastdesk_core_proto::control::ControlMessage::EncoderStats {
                                                            desktop_state,
                                                            ..
                                                        } => {
                                                            #[cfg(target_os = "macos")]
                                                            {
                                                                let normal = matches!(desktop_state, fastdesk_core_proto::control::DesktopState::Normal);
                                                                active_core_c.voice.set_normal(normal);
                                                                if !normal {
                                                                    active_core_c.agent.interrupt();
                                                                }
                                                            }
                                                            match desktop_state {
                                                                fastdesk_core_proto::control::DesktopState::Normal => {
                                                                    saw_normal_desktop = true;
                                                                    initial_unlock_done = true;
                                                                    // Re-arm once the desktop has genuinely been unlocked
                                                                    if auto_unlock_pw.is_some() && !auto_unlock_in_flight {
                                                                        auto_unlock_armed = true;
                                                                    }
                                                                }
                                                                fastdesk_core_proto::control::DesktopState::LockScreen => {
                                                                    if (!initial_unlock_done || saw_normal_desktop)
                                                                        && auto_unlock_armed
                                                                        && !auto_unlock_in_flight
                                                                    {
                                                                        initial_unlock_done = true;
                                                                        if let Some(ref pw) = auto_unlock_pw {
                                                                            auto_unlock_armed = false;
                                                                            auto_unlock_in_flight = true;
                                                                            let _ = app_c.emit_to(
                                                                                "orb",
                                                                                "fastdesk-unlock-status",
                                                                                json!({ "phase": "unlocking", "ok": true, "message": "" }),
                                                                            );
                                                                            let _ = cli_c
                                                                                .send_control(
                                                                                    fastdesk_core_proto::control::ControlMessage::UnlockDesktop {
                                                                                        password: pw.clone(),
                                                                                    },
                                                                                )
                                                                                .await;
                                                                        }
                                                                    }
                                                                }
                                                                _ => {}
                                                            }
                                                        }
                                                        fastdesk_core_proto::control::ControlMessage::Pong {
                                                            seq,
                                                            client_ts_us,
                                                            ..
                                                        } => {
                                                            if client_ts_us > 0 {
                                                                let now_us = ping_epoch.elapsed().as_micros() as u64;
                                                                if now_us >= client_ts_us {
                                                                    let app_rtt = (((now_us - client_ts_us) / 1000) as u32)
                                                                        .clamp(1, 10_000);
                                                                    last_app_rtt_ms = Some(app_rtt);
                                                                    last_pong_at = Some(Instant::now());
                                                                }
                                                            }
                                                            if pending_ping.is_some_and(|(pseq, _)| seq >= pseq) {
                                                                pending_ping = None;
                                                            }
                                                        }
                                                        _ => {}
                                                    }
                                                }
                                            }
                                        }
                                    });

                                    spawn_route_monitor(app.clone(), seq, monitor_stop);
                                    return Ok("live_stream_core".into());
                                }
                                Err(e) => {
                                    fastdesk_p2p::diag::note(&format!("client {seq} handshake failed: {e}"));
                                    if let Some(ep) = owned_relay_ep {
                                        ep.close().await;
                                    }
                                    if guest.is_none() && !fastdesk_core_proto::session::core_unsupported(&e) {
                                        return Err(format!("{CORE_RETRY}{e}"));
                                    }
                                    core_err = Some(e);
                                    if cfg!(feature = "legacy-moonlight-fallback") {
                                        steps[0].state = "active".into();
                                        steps[0].ms = None;
                                        steps[0].meta = "查找中".into();
                                        steps[1].state = "pending".into();
                                        steps[1].meta.clear();
                                        emit_stage(
                                            "fallback",
                                            1,
                                            "running",
                                            20,
                                            "probing",
                                            None,
                                            "正在改用兼容方式连接...".into(),
                                            &steps,
                                        );
                                    }
                                }
                            }
                        } else if cfg!(feature = "legacy-moonlight-fallback") {
                            emit_stage(
                                "fallback",
                                1,
                                "running",
                                20,
                                "probing",
                                None,
                                "正在改用兼容方式连接...".into(),
                                &steps,
                            );
                        }
                    }
                }
            }
        }
        if !cfg!(feature = "legacy-moonlight-fallback") {
            let err = desktop_core_only_error(
                guest.is_some(),
                core_ep_present,
                core_err.as_deref(),
            );
            steps[0].state = "error".into();
            steps[0].ms = Some(step1_t.elapsed().as_millis() as u64);
            steps[0].meta = "失败".into();
            emit_stage(
                "failed",
                1,
                "error",
                16,
                "probing",
                None,
                format!("连接中断：{err}"),
                &steps,
            );
            return Err(err);
        }
        if guest.is_some() {return Err("临时分享无法连接，请重新邀请".into())}
        let resolved = match resolve_route_for_session(
            &state,
            &config.host_name,
            &raw_target,
            config.media_port,
            sidecar_port,
            requested_route,
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                steps[0].state = "error".into();
                steps[0].meta = "失败".into();
                emit_stage("failed", 1, "error", 16, "probing", None, format!("连接中断：{e}"), &steps);
                return Err(e);
            }
        };

        let ResolvedSessionRoute {
            mut eff_ip,
            mut eff_sport,
            eff_mport,
            mut remote_media_port,
            mut remote_sidecar_port,
            mut link_mode,
            mut relay_region,
            relay_url: mut leg_relay_url,
            mut route_kind,
            mut route_label,
            rtt_ms: mut known_rtt,
            bridge: mut bridge_opt,
        } = resolved;

        let mut ui_link_lane = routing::ui_lane_for_route(route_kind, &link_mode);

        steps[0].state = "done".into();
        steps[0].ms = Some(step1_t.elapsed().as_millis() as u64);
        steps[0].meta = route_label.clone();
        steps[1].state = "active".into();
        steps[1].meta = "验证中".into();

        // Auto bitrate adapts to direct vs relay so direct 4:4:4 gets full 160 Mbps VBR headroom
        // while relay stays smooth and frugal at 20 Mbps
        let mut effective_bitrate = if config.bitrate_kbps == 0 {
            if link_mode == "relay" {
                20_000
            } else if chroma444 {
                160_000
            } else {
                60_000
            }
        } else {
            config.bitrate_kbps
        };

        let w = config.width;
        let h = config.height;
        let fps = config.fps;
        let vd = config.virtual_display;

        emit_stage(
            "legacy_route",
            2,
            "running",
            38,
            &ui_link_lane,
            known_rtt,
            "正在验证设备并协商画质...".into(),
            &steps,
        );

        let step2_t = Instant::now();
        let ip_chk = eff_ip.clone();
        let mut eff_mport_live = eff_mport;
        let mut https_override = bridge_opt
            .as_ref()
            .map(|b| b.local_tcp_port(remote_media_port.saturating_sub(5)));
        let cleanup_bridge = |b_opt: Option<Arc<TunnelBridge>>| async {
            if let Some(br) = b_opt {
                let ep = br.host_endpoint_id.clone();
                br.close().await;
                if let Some(rt) = state.p2p.lock().await.clone() {
                    rt.drop_tunnel_for_peer(&ep).await;
                }
            }
        };
        let mut info_opt = match tauri::async_runtime::spawn_blocking(move || {
            fetch_server_info_with_https(&ip_chk, eff_mport_live, https_override)
        })
        .await
        .map_err(|e| e.to_string())?
        {
            Ok(info) => Some(info),
            Err(e) if is_cert_pin_mismatch(&e) => {
                steps[1].state = "error".into();
                steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
                steps[1].meta = "证书异常".into();
                emit_stage("failed", 2, "error", 42, &ui_link_lane, known_rtt, e.clone(), &steps);
                cleanup_bridge(bridge_opt).await;
                return Err(e);
            }
            Err(_) => None,
        };

        // If configured media port did not answer, first try alternate routes in Auto mode
        // (e.g. raw LanDirect blocked by Clash/Mihomo/CorpLink TUN -> seamlessly fall back to
        // FastDesk P2P physical-NIC bypass or Tailscale), then inspect remote Sidecar health.
        if info_opt.is_none() && requested_route == RouteKind::Auto && bridge_opt.is_none() {
            for fb_kind in [RouteKind::P2pDirect, RouteKind::Tailscale] {
                if fb_kind == route_kind {
                    continue;
                }
                let Ok(fb_res) = resolve_route_for_session(
                    &state,
                    &config.host_name,
                    &raw_target,
                    config.media_port,
                    sidecar_port,
                    fb_kind,
                )
                .await
                else {
                    continue;
                };
                let fb_https = fb_res
                    .bridge
                    .as_ref()
                    .map(|b| b.local_tcp_port(fb_res.remote_media_port.saturating_sub(5)));
                let fb_ip = fb_res.eff_ip.clone();
                let fb_mport = fb_res.eff_mport;
                match tauri::async_runtime::spawn_blocking(move || {
                    fetch_server_info_with_https(&fb_ip, fb_mport, fb_https)
                })
                .await
                {
                    Ok(Ok(fb_info)) => {
                        eff_ip = fb_res.eff_ip;
                        eff_sport = fb_res.eff_sport;
                        eff_mport_live = fb_res.eff_mport;
                        remote_media_port = fb_res.remote_media_port;
                        remote_sidecar_port = fb_res.remote_sidecar_port;
                        link_mode = fb_res.link_mode;
                        relay_region = fb_res.relay_region;
                        leg_relay_url = fb_res.relay_url;
                        route_kind = fb_res.route_kind;
                        route_label = fb_res.route_label;
                        known_rtt = fb_res.rtt_ms;
                        bridge_opt = fb_res.bridge;
                        https_override = fb_https;
                        ui_link_lane = routing::ui_lane_for_route(route_kind, &link_mode);
                        steps[0].meta = route_label.clone();
                        if config.bitrate_kbps == 0 {
                            effective_bitrate = if link_mode == "relay" {
                                20_000
                            } else if chroma444 {
                                160_000
                            } else {
                                60_000
                            };
                        }
                        info_opt = Some(fb_info);
                        break;
                    }
                    Ok(Err(e)) if is_cert_pin_mismatch(&e) => {
                        cleanup_bridge(fb_res.bridge).await;
                        steps[1].state = "error".into();
                        steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
                        steps[1].meta = "证书异常".into();
                        emit_stage("failed", 2, "error", 42, &ui_link_lane, known_rtt, e.clone(), &steps);
                        return Err(e);
                    }
                    _ => {
                        cleanup_bridge(fb_res.bridge).await;
                    }
                }
            }
        }

        if info_opt.is_none() {
            let (health_ip, health_sport) = if bridge_opt.is_some() {
                (eff_ip.clone(), eff_sport)
            } else {
                resolve_sidecar_endpoint(
                    &state,
                    &config.host_name,
                    &eff_ip,
                    eff_sport,
                    remote_media_port,
                )
                .await
                .unwrap_or_else(|_| (eff_ip.clone(), eff_sport))
            };
            let health = sidecar_client::fetch_sidecar_health(&health_ip, health_sport).await;
            if let Some(ref h) = health {
                let alt_port = h.get("media_port").and_then(|v| v.as_u64()).unwrap_or(0) as u16;
                let ready = h.get("media_ready").and_then(|v| v.as_bool()).unwrap_or(false);
                if ready && alt_port > 0 && alt_port != remote_media_port {
                    if bridge_opt.is_none() {
                        let ip_retry = eff_ip.clone();
                        match tauri::async_runtime::spawn_blocking(move || {
                            fetch_server_info_with_https(&ip_retry, alt_port, None)
                        })
                        .await
                        {
                            Ok(Ok(alt_info)) => {
                                eff_mport_live = alt_port;
                                remote_media_port = alt_port;
                                info_opt = Some(alt_info);
                            }
                            Ok(Err(e)) if is_cert_pin_mismatch(&e) => {
                                steps[1].state = "error".into();
                                steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
                                steps[1].meta = "证书异常".into();
                                emit_stage("failed", 2, "error", 42, &ui_link_lane, known_rtt, e.clone(), &steps);
                                cleanup_bridge(bridge_opt).await;
                                return Err(e);
                            }
                            _ => {}
                        }
                    } else {
                        // P2P bridge was opened with a stale media_port (e.g. 27989 vs 37989);
                        // rebuild the tunnel on the live media_port reported by remote Sidecar!
                        cleanup_bridge(bridge_opt.take()).await;
                        if let Ok(rebuilt) = resolve_route_for_session(
                            &state,
                            &config.host_name,
                            &raw_target,
                            alt_port,
                            sidecar_port,
                            route_kind,
                        )
                        .await
                        {
                            let rb_https = rebuilt
                                .bridge
                                .as_ref()
                                .map(|b| b.local_tcp_port(alt_port.saturating_sub(5)));
                            let rb_ip = rebuilt.eff_ip.clone();
                            let rb_mport = rebuilt.eff_mport;
                            match tauri::async_runtime::spawn_blocking(move || {
                                fetch_server_info_with_https(&rb_ip, rb_mport, rb_https)
                            })
                            .await
                            {
                                Ok(Ok(alt_info)) => {
                                    eff_ip = rebuilt.eff_ip;
                                    eff_sport = rebuilt.eff_sport;
                                    eff_mport_live = rebuilt.eff_mport;
                                    remote_media_port = alt_port;
                                    remote_sidecar_port = rebuilt.remote_sidecar_port;
                                    bridge_opt = rebuilt.bridge;
                                    https_override = rb_https;
                                    info_opt = Some(alt_info);
                                }
                                Ok(Err(e)) if is_cert_pin_mismatch(&e) => {
                                    cleanup_bridge(rebuilt.bridge).await;
                                    steps[1].state = "error".into();
                                    steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
                                    steps[1].meta = "证书异常".into();
                                    emit_stage("failed", 2, "error", 42, &ui_link_lane, known_rtt, e.clone(), &steps);
                                    return Err(e);
                                }
                                _ => {
                                    cleanup_bridge(rebuilt.bridge).await;
                                }
                            }
                        }
                    }
                }
            }
            if info_opt.is_none() {
                let remote_os = health
                    .as_ref()
                    .and_then(|h| h.get("os").and_then(|v| v.as_str()))
                    .unwrap_or(match config.host_os {
                        OsKind::MacOS => "macos",
                        OsKind::Windows => "windows",
                        _ => "unknown",
                    });
                let err_msg = if health.is_some() {
                    if remote_os == "macos" {
                        format!(
                            "目标 Mac（{}）的远程桌面服务未响应，请在目标 Mac 上重启 FastDesk 并确认已开启屏幕录制权限。",
                            config.host_name
                        )
                    } else {
                        format!(
                            "目标电脑（{}）的远程桌面服务未响应，请确认对方电脑已打开 FastDesk 且允许被远程连接。",
                            config.host_name
                        )
                    }
                } else {
                    format!(
                        "无法连接目标主机（{}）的视频流服务（端口 {} 无响应），请确认设备在线且允许当前链路访问。",
                        config.host_name, remote_media_port
                    )
                };
                steps[1].state = "error".into();
                steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
                steps[1].meta = "未就绪".into();
                emit_stage("failed", 2, "error", 42, &ui_link_lane, known_rtt, err_msg.clone(), &steps);
                cleanup_bridge(bridge_opt).await;
                return Err(err_msg);
            }
        }

        let eff_mport = eff_mport_live;
        let info = info_opt.expect("checked above");
        let (session_sc_ip, session_sc_port) = if bridge_opt.is_some() {
            (eff_ip.clone(), eff_sport)
        } else {
            resolve_sidecar_endpoint(
                &state,
                &config.host_name,
                &eff_ip,
                eff_sport,
                remote_media_port,
            )
            .await
            .unwrap_or_else(|_| (eff_ip.clone(), eff_sport))
        };
        let launch_res = {
            if !info.paired {
                if let Some((sc_ip, sc_port)) = resolve_managed_sidecar_for_pairing(
                    &state,
                    &config.host_name,
                    &session_sc_ip,
                    session_sc_port,
                    remote_media_port,
                )
                .await
                {
                    if let Err(e) = sidecar_client::auto_pair_via_sidecar_split(
                        &eff_ip,
                        eff_mport,
                        &sc_ip,
                        sc_port,
                        &local_dev_name,
                        https_override,
                    )
                    .await
                    {
                        steps[1].state = "error".into();
                        steps[1].meta = "失败".into();
                        emit_stage("failed", 2, "error", 42, &ui_link_lane, known_rtt, format!("鉴权失败：{e}"), &steps);
                        cleanup_bridge(bridge_opt).await;
                        return Err(e);
                    }
                } else {
                    // Return NOT_PAIRED directly without emitting an error stage event
                    // so the frontend cleanly opens the PIN pairing dialog without racing an error overlay.
                    cleanup_bridge(bridge_opt).await;
                    return Err("NOT_PAIRED".to_string());
                }
            }
            sidecar_client::set_remote_privacy(&session_sc_ip, session_sc_port, config.privacy_screen).await;
            steps[1].state = "done".into();
            steps[1].ms = Some(step2_t.elapsed().as_millis() as u64);
            steps[1].meta = if chroma444 { "4:4:4 10-bit".into() } else { "HEVC Main10".into() };

            steps[2].state = "active".into();
            steps[2].meta = "设置中".into();
            emit_stage(
                "legacy_verified",
                3,
                "running",
                72,
                &ui_link_lane,
                known_rtt,
                format!("正在配置显示输出 {}×{} @ {}Hz...", w, h, fps),
                &steps,
            );

            let step3_t = Instant::now();
            let ip_launch = eff_ip.clone();
            let mut launched = match tauri::async_runtime::spawn_blocking(move || {
                launch_desktop_session_with_https(
                    &ip_launch,
                    eff_mport,
                    https_override,
                    w,
                    h,
                    fps,
                    effective_bitrate,
                    vd,
                )
            })
            .await
            .map_err(|e| e.to_string())?
            {
                Ok(l) => l,
                Err(e) => {
                    steps[2].state = "error".into();
                    steps[2].meta = "失败".into();
                    emit_stage("failed", 3, "error", 72, &ui_link_lane, known_rtt, format!("启动桌面失败：{e}"), &steps);
                    cleanup_bridge(bridge_opt).await;
                    return Err(e);
                }
            };

            if let Some(ref br) = bridge_opt {
                if let Some(rtsp_p) = parse_rtsp_port(&launched.rtsp_session_url) {
                    if let Ok(local_rtsp) = br.ensure_tcp_port(rtsp_p).await {
                        launched.rtsp_session_url = rewrite_rtsp_url_host_port(
                            &launched.rtsp_session_url,
                            &br.local_ip,
                            local_rtsp,
                        );
                    }
                }
                let (uv, uc, ua) = br.local_media_udp_ports();
                launched.local_udp_video_port = uv;
                launched.local_udp_control_port = uc;
                launched.local_udp_audio_port = ua;
            }
            steps[2].state = "done".into();
            steps[2].ms = Some(step3_t.elapsed().as_millis() as u64);
            steps[2].meta = format!("{}×{}", w, h);
            Some(launched)
        };

        let orb_win = match app.get_webview_window("orb") {
            Some(w) => w,
            None => {
                cleanup_bridge(bridge_opt).await;
                return Err("orb window not found".to_string());
            }
        };
        #[cfg(target_os = "macos")]
        let orb_native_res: Result<usize, String> = orb_win
            .ns_window()
            .map(|p| p as usize)
            .map_err(|e| format!("failed to get orb ns_window: {e}"));
        #[cfg(target_os = "windows")]
        let orb_native_res: Result<usize, String> = orb_win
            .hwnd()
            .map(|h| h.0 as usize)
            .map_err(|e| format!("failed to get orb hwnd: {e}"));
        let orb_native_addr = match orb_native_res {
            Ok(addr) => addr,
            Err(e) => {
                cleanup_bridge(bridge_opt).await;
                return Err(e);
            }
        };
        let orb_native = orb_native_addr as *mut std::ffi::c_void;

        let title = format!("FastDesk · {display_host_name}");
        let theme_mode = state.theme_mode.lock().map(|g| *g).unwrap_or(0);

        if let Ok(mut g) = state.host_muted.lock() {
            *g = false;
        }
        if let Ok(mut g) = state.auto_lock_on_disconnect.lock() {
            *g = false;
        }
        if let Ok(mut g) = state.hide_local_cursor.lock() {
            *g = None;
        }

        {
            let mut slot = state.stream.lock().map_err(|e| e.to_string())?;
            let handle = NativeStreamHandle::open(
                &title,
                config.host_name.clone(),
                config.host_os,
                1280.0,
                820.0,
                orb_native,
                config.keymap_mode,
                config.mouse_mode,
                config.privacy_screen,
                config.virtual_display,
                chroma444,
                link_mode.clone(),
                relay_region.clone(),
                fps,
                effective_bitrate,
                launch_res.as_ref(),
            );
            handle.set_route_info(
                link_mode.clone(),
                relay_region.clone(),
                route_kind.as_str().into(),
                route_label.clone(),
                known_rtt,
            );
            handle.set_display_mode(config.display_mode);
            handle.set_stream_engine("apollo");
            handle.set_appearance(theme_mode);
            #[cfg(target_os = "windows")]
            {
                let app_menu = app.clone();
                handle.set_dismiss_menu_hook(Arc::new(move || {
                    let _ = app_menu.emit_to("orb", "fastdesk-dismiss-menu", ());
                }));
            }
            let app_orb = app.clone();
            handle.set_orb_state_hook(Arc::new(move |is_fs, visible| {
                let _ = app_orb.emit_to(
                    "orb",
                    "fastdesk-orb-state",
                    json!({ "is_fullscreen": is_fs, "visible": visible }),
                );
            }));
            let app_on_close = app.clone();
            handle.set_on_closed_hook(Arc::new(move || {
                let app_c = app_on_close.clone();
                tauri::async_runtime::spawn(async move {
                    let st = app_c.state::<AppState>();
                    teardown_active_session_for(&app_c, &st, seq).await;
                });
            }));
            if let Ok(f) = state.display_filter.lock() {
                handle.set_display_filter(f.0, f.1);
            }
            *slot = Some(handle);
        }

        // Populate state.meta IMMEDIATELY (with session_id = seq) BEFORE spawning the Stage-4 IDR poller
        // and BEFORE any async sidecar probe so the IDR poller never observes state.meta == None!
        if let Some(ref launched_info) = launch_res {
            let stop_flag = Arc::new(AtomicBool::new(false));
            let monitor_stop = Arc::new(AtomicBool::new(false));
            let peer_name_stored = config.host_name.clone();
            let mut stored_cfg = config.clone();
            stored_cfg.host_ip = eff_ip.clone();
            stored_cfg.media_port = eff_mport;
            stored_cfg.preferred_route = route_kind;
            if let Ok(mut g) = state.meta.lock() {
                *g = Some(ActiveSessionMeta {
                    session_id: seq,
                    peer_name: peer_name_stored,
                    raw_target: raw_target.clone(),
                    host_ip: eff_ip.clone(),
                    https_port: launched_info.https_port,
                    sidecar_ip: session_sc_ip.clone(),
                    sidecar_port: session_sc_port,
                    remote_media_port,
                    remote_sidecar_port,
                    clip_stop: Arc::clone(&stop_flag),
                    monitor_stop: Arc::clone(&monitor_stop),
                    last_privacy: stored_cfg.privacy_screen,
                    current_config: stored_cfg,
                    link_mode,
                    _relay_region: relay_region,
                    active_route_kind: route_kind,
                    active_route_label: route_label,
                    active_rtt_ms: known_rtt,
                    active_relay_url: leg_relay_url,
                    last_switch_at: Instant::now(),
                    manual_route_pinned: false,
                    _bridge: bridge_opt,
                    core: None,
                });
            }
            // Start sidecar clipboard sync asynchronously (guarded by stop_flag)
            let legacy_auto_unlock_pw: Option<String> = if config.host_os == OsKind::Windows {
                state.workspace_cfg.lock().ok().and_then(|c| {
                    if c.auto_unlock_on_connect {
                        resolve_peer_unlock_password(
                            &c,
                            &[raw_target.as_str(), config.host_name.as_str()],
                        )
                    } else {
                        None
                    }
                })
            } else {
                None
            };
            let clip_ip = session_sc_ip;
            let clip_sport = session_sc_port;
            let init_privacy = config.privacy_screen;
            let clip_paused = Arc::clone(&state.clip_paused);
            let clip_history = Arc::clone(&state.clip_history);
            let app_clip = app.clone();
            tauri::async_runtime::spawn(async move {
                if stop_flag.load(Ordering::Relaxed) {
                    return;
                }
                if sidecar_client::is_sidecar_online(&clip_ip, clip_sport).await
                    && !stop_flag.load(Ordering::Relaxed)
                {
                    if init_privacy {
                        sidecar_client::set_remote_privacy(&clip_ip, clip_sport, true).await;
                    }
                    if let Some(pw) = legacy_auto_unlock_pw {
                        let _ = sidecar_client::unlock_remote_desktop(&clip_ip, clip_sport, &pw).await;
                    }
                    sidecar_client::spawn_clipboard_sync(
                        clip_ip,
                        clip_sport,
                        stop_flag,
                        clip_paused,
                        clip_history,
                        Some(app_clip),
                    );
                }
            });
            spawn_route_monitor(app.clone(), seq, monitor_stop);
            spawn_mute_host_on_connect(app.clone(), seq);
        }

        steps[3].state = "active".into();
        steps[3].meta = "解码中".into();
        emit_stage(
            "legacy_decode",
            4,
            "running",
            92,
            &ui_link_lane,
            known_rtt,
            if cfg!(target_os = "macos") {
                "正在初始化 VideoToolbox 硬件解码...".into()
            } else {
                "正在初始化 Direct3D11 硬件解码...".into()
            },
            &steps,
        );

        let app_fin = app.clone();
        let host_fin = config.host_name.clone();
        let local_fin = local_dev_name.clone();
        let lane_fin = ui_link_lane.clone();
        let mut steps_fin = steps.clone();
        tauri::async_runtime::spawn(async move {
            let idr_t = Instant::now();
            let mut video_observed = false;
            for _ in 0..36 {
                let (still_current, ready) = {
                    let st = app_fin.state::<AppState>();
                    let cur = st
                        .meta
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|m| m.session_id == seq))
                        .unwrap_or(false);
                    if !cur {
                        (false, false)
                    } else {
                        let ok = if let Ok(slot) = st.stream.lock() {
                            slot.as_ref()
                                .map(|h| {
                                    let tel = h.telemetry();
                                    tel.active && tel.measured_fps > 0.5
                                })
                                .unwrap_or(false)
                        } else {
                            false
                        };
                        (true, ok)
                    }
                };
                if !still_current {
                    return;
                }
                if ready {
                    video_observed = true;
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            let still_active = {
                let st = app_fin.state::<AppState>();
                st.meta
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|m| m.session_id == seq))
                    .unwrap_or(false)
            };
            if !still_active {
                return;
            }
            steps_fin[3].state = "done".into();
            steps_fin[3].ms = Some(idr_t.elapsed().as_millis() as u64);
            steps_fin[3].meta = "就绪".into();
            let _ = app_fin.emit(
                "fastdesk-connect-stage",
                ConnectStageEvent {
                    milestone: if video_observed { "video" } else { "window" },
                    session_seq: seq,
                    stage: 4,
                    status: "done".into(),
                    percent: 100,
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                    host_name: host_fin,
                    local_name: local_fin,
                    link_mode: lane_fin,
                    rtt_ms: known_rtt,
                    protocol_line: "已打开远控窗口".into(),
                    steps: steps_fin,
                },
            );
        });

        Ok(if launch_res.is_some() {
            "live_stream".into()
        } else {
            "local_metal".into()
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (app, state, config);
        Err("Desktop stream window supported on macOS and Windows".into())
    }
}

#[tauri::command]
async fn reconfigure_stream(
    state: State<'_, AppState>,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    chroma444: bool,
    virtual_display: bool,
    display_mode: Option<DisplayMode>,
    dpi_percent: Option<u32>,
    target_display_id: Option<String>,
    fec_group_size: Option<u8>,
    preferred_codec: Option<String>,
    chroma_profile: Option<String>,
    color_full_range: Option<bool>,
    vfr_enabled: Option<bool>,
) -> Result<Value, String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let _op_guard = state.session_op_lock.lock().await;
        let eff_fec_opt = fec_group_size
            .map(fastdesk_core_proto::control::StreamSpec::sanitize_fec_group_size);
        let eff_codec_opt = preferred_codec.as_deref().map(|s| {
            fastdesk_core_proto::control::StreamSpec::normalize_preferred_codec(s).to_string()
        });
        let eff_chroma_opt = chroma_profile.as_deref().map(|s| {
            fastdesk_core_proto::control::StreamSpec::normalize_chroma_profile(s).to_string()
        });
        let any_enc_pref = eff_fec_opt.is_some()
            || eff_codec_opt.is_some()
            || eff_chroma_opt.is_some()
            || color_full_range.is_some()
            || vfr_enabled.is_some();
        if any_enc_pref {
            if let Ok(mut wcfg) = state.workspace_cfg.lock() {
                if let Some(g) = eff_fec_opt {
                    wcfg.fec_group_size = g;
                }
                if let Some(ref c) = eff_codec_opt {
                    wcfg.preferred_codec = c.clone();
                }
                if let Some(ref cp) = eff_chroma_opt {
                    wcfg.chroma_profile = cp.clone();
                }
                if let Some(fr) = color_full_range {
                    wcfg.color_full_range = fr;
                }
                if let Some(vfr) = vfr_enabled {
                    wcfg.vfr_enabled = vfr;
                }
                let _ = persist_workspace_config(&wcfg);
            }
        }
        let (mut cfg, link_mode, active_rtt_ms, sidecar_ip, sidecar_port, https_port, br_opt, core_opt) = {
            let g = state.meta.lock().map_err(|e| e.to_string())?;
            let m = g.as_ref().ok_or_else(|| "当前没有活跃远控会话".to_string())?;
            (
                m.current_config.clone(),
                m.link_mode.clone(),
                m.active_rtt_ms,
                m.sidecar_ip.clone(),
                m.sidecar_port,
                m.https_port,
                m._bridge.clone(),
                m.core.clone(),
            )
        };

        let eff_mode = display_mode.unwrap_or_else(|| {
            if !virtual_display {
                if cfg.display_mode == DisplayMode::PhysicalPrivacy {
                    DisplayMode::PhysicalPrivacy
                } else {
                    DisplayMode::Physical
                }
            } else if cfg.display_mode.uses_virtual_display() {
                cfg.display_mode
            } else {
                DisplayMode::SuperScreen
            }
        });
        let eff_vd = eff_mode.uses_virtual_display();
        let eff_priv = eff_mode.hides_physical_displays();

        let (tw, th) = if width == 0 || height == 0 {
            get_main_screen_pixels()
        } else {
            (width, height)
        };
        let eff_bitrate = if bitrate_kbps == 0 {
            if core_opt.is_some() {
                fastdesk_core_proto::abr::AdaptiveBitrateController::for_stream_start(
                    0,
                    link_mode == "relay",
                    link_mode == "lan",
                    active_rtt_ms,
                )
                .current_bitrate_kbps()
            } else if link_mode == "relay" {
                20_000
            } else if chroma444 {
                80_000
            } else {
                60_000
            }
        } else {
            bitrate_kbps
        };

        // FastDesk Core v1 zero-restart live bitrate, FEC, VFR, 4-mode display & multi-monitor switching!
        if let Some(core_sess) = core_opt {
            if eff_mode == DisplayMode::SuperScreen {
                // SuperScreen turns off physical monitors, so close auxiliary physical monitor windows;
                // keep aux windows intact for Physical, PhysicalPrivacy, and VirtualExtended modes.
                close_all_aux_windows(&state).await;
            }
            let need_display = tw != cfg.width
                || th != cfg.height
                || fps != cfg.fps
                || eff_mode != cfg.display_mode
                || dpi_percent.is_some()
                || target_display_id.is_some();
            let bitrate_changed = bitrate_kbps != cfg.bitrate_kbps;
            let fec_changed = eff_fec_opt.map(|g| g != cfg.fec_group_size).unwrap_or(false);
            let vfr_changed = vfr_enabled.map(|v| v != cfg.vfr_enabled).unwrap_or(false);
            let codec_changed = eff_codec_opt
                .as_ref()
                .map(|c| c != &cfg.preferred_codec)
                .unwrap_or(false);
            let chroma_changed = eff_chroma_opt
                .as_ref()
                .map(|cp| cp != &cfg.chroma_profile)
                .unwrap_or(false);
            let range_changed = color_full_range
                .map(|fr| fr != cfg.color_full_range)
                .unwrap_or(false);
            let any_enc_changed =
                fec_changed || vfr_changed || codec_changed || chroma_changed || range_changed;
            let apply_bitrate = bitrate_changed || need_display || !any_enc_changed;
            if apply_bitrate {
                let _ = core_sess
                    .client
                    .send_control(fastdesk_core_proto::control::ControlMessage::SetBitrate {
                        bitrate_kbps: eff_bitrate,
                    })
                    .await;
            }
            if let Some(g) = eff_fec_opt {
                if fec_changed {
                    core_sess.fec_pinned.store(g != 4, Ordering::Relaxed);
                    let _ = core_sess
                        .client
                        .send_control(fastdesk_core_proto::control::ControlMessage::SetFec {
                            group_size: g,
                        })
                        .await;
                }
            }
            if let Some(vfr) = vfr_enabled {
                if vfr_changed {
                    let _ = core_sess
                        .client
                        .send_control(fastdesk_core_proto::control::ControlMessage::SetVfr {
                            enabled: vfr,
                            min_idle_fps: if vfr { 15 } else { 0 },
                        })
                        .await;
                }
            }
            let (mut out_w, mut out_h, mut out_fps, mut out_mode, mut out_dpi) = (
                cfg.width,
                cfg.height,
                cfg.fps,
                cfg.display_mode,
                cfg.dpi_percent,
            );
            let mut out_active_id = core_sess
                .active_display_id
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            let mut out_displays = core_sess
                .displays
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            if need_display {
                if let Some((aw, ah, afps, amode, adpi, aid, adisps)) = core_sess
                    .request_display_update(
                        fastdesk_core_proto::control::ControlMessage::SetDisplay {
                            width: tw,
                            height: th,
                            fps,
                            virtual_display: eff_vd,
                            dpi_percent,
                            display_mode: Some(eff_mode),
                            target_display_id: target_display_id.clone(),
                        },
                        Duration::from_secs(6),
                    )
                    .await?
                {
                    out_w = aw;
                    out_h = ah;
                    out_fps = afps;
                    out_mode = amode;
                    out_dpi = adpi.or(dpi_percent);
                    if !aid.is_empty() {
                        out_active_id = aid;
                    }
                    if !adisps.is_empty() {
                        out_displays = adisps;
                    }
                } else {
                    out_w = tw;
                    out_h = th;
                    out_fps = fps;
                    out_mode = eff_mode;
                    out_dpi = dpi_percent.or(cfg.dpi_percent);
                }
            }
            let mut actual_chroma444 = chroma444;
            let mut out_bitrate = eff_bitrate;
            let mut actual_fec = eff_fec_opt.unwrap_or(cfg.fec_group_size);
            let mut actual_full_range = color_full_range.unwrap_or(cfg.color_full_range);
            let mut actual_vfr = vfr_enabled.unwrap_or(cfg.vfr_enabled);
            let mut requires_reconnect = false;
            if let Ok(mut sg) = core_sess.spec.lock() {
                if apply_bitrate {
                    sg.bitrate_kbps = eff_bitrate;
                } else {
                    out_bitrate = sg.bitrate_kbps;
                }
                sg.width = out_w;
                sg.height = out_h;
                sg.fps = out_fps;
                sg.display_mode = out_mode;
                sg.virtual_display = out_mode.uses_virtual_display();
                sg.privacy_screen = out_mode.hides_physical_displays();
                if out_dpi.is_some() {
                    sg.dpi_percent = out_dpi;
                }
                if let Some(g) = eff_fec_opt {
                    sg.fec_group_size = g;
                }
                if let Some(vfr) = vfr_enabled {
                    sg.vfr_enabled = vfr;
                }
                if codec_changed || chroma_changed {
                    let next_codec_str = eff_codec_opt.as_deref().unwrap_or(&cfg.preferred_codec);
                    let next_chroma_str = eff_chroma_opt.as_deref().unwrap_or(&cfg.chroma_profile);
                    let (req_c, req_c444, req_t10) =
                        fastdesk_core_proto::control::StreamSpec::resolve_encoding_profile(
                            next_codec_str,
                            next_chroma_str,
                            chroma444,
                        );
                    let mut probe_spec = sg.clone();
                    probe_spec.codec = req_c;
                    probe_spec.chroma444 = req_c444;
                    probe_spec.ten_bit = req_t10;
                    probe_spec.clamp_to_decoder_caps(probe_local_decoder_caps());
                    if probe_spec.codec != sg.codec
                        || probe_spec.chroma444 != sg.chroma444
                        || probe_spec.ten_bit != sg.ten_bit
                    {
                        requires_reconnect = true;
                    }
                }
                if let Some(fr) = color_full_range {
                    if fr != sg.color_full_range {
                        requires_reconnect = true;
                    }
                    sg.color_full_range = fr;
                }
                actual_chroma444 = sg.chroma444;
                actual_fec = sg.fec_group_size;
                actual_full_range = sg.color_full_range;
                actual_vfr = sg.vfr_enabled;
            }
            cfg.width = out_w;
            cfg.height = out_h;
            cfg.fps = out_fps;
            cfg.bitrate_kbps = bitrate_kbps;
            cfg.display_mode = out_mode;
            cfg.virtual_display = out_mode.uses_virtual_display();
            cfg.privacy_screen = out_mode.hides_physical_displays();
            if out_dpi.is_some() {
                cfg.dpi_percent = out_dpi;
            }
            if let Some(g) = eff_fec_opt {
                cfg.fec_group_size = g;
            }
            if let Some(ref c) = eff_codec_opt {
                cfg.preferred_codec = c.clone();
            }
            if let Some(ref cp) = eff_chroma_opt {
                cfg.chroma_profile = cp.clone();
            }
            if let Some(fr) = color_full_range {
                cfg.color_full_range = fr;
            }
            if let Some(vfr) = vfr_enabled {
                cfg.vfr_enabled = vfr;
            }
            let resp_pref_codec = cfg.preferred_codec.clone();
            let resp_chroma_profile = cfg.chroma_profile.clone();
            if let Ok(slot) = state.stream.lock() {
                if let Some(handle) = slot.as_ref() {
                    if apply_bitrate {
                        handle.set_target_bitrate_kbps(out_bitrate);
                    }
                    handle.set_display_mode(out_mode);
                    handle.update_video_size(out_w, out_h);
                    if range_changed {
                        if let Some(fr) = color_full_range {
                            handle.set_core_color_full_range(fr);
                        }
                    }
                }
            }
            if let Ok(mut g) = state.meta.lock() {
                if let Some(m) = g.as_mut() {
                    m.last_privacy = cfg.privacy_screen;
                    m.current_config = cfg;
                }
            }
            return Ok(json!({
                "width": out_w,
                "height": out_h,
                "fps": out_fps,
                "bitrate_kbps": out_bitrate,
                "chroma444": actual_chroma444,
                "virtual_display": out_mode.uses_virtual_display(),
                "privacy_screen": out_mode.hides_physical_displays(),
                "display_mode": out_mode.as_str(),
                "dpi_percent": out_dpi,
                "active_display_id": out_active_id,
                "displays": out_displays,
                "fec_group_size": actual_fec,
                "preferred_codec": resp_pref_codec,
                "chroma_profile": resp_chroma_profile,
                "color_full_range": actual_full_range,
                "vfr_enabled": actual_vfr,
                "requires_reconnect": requires_reconnect,
                "core_live_reconfigured": true,
            }));
        }

        // Heal legacy paired clients that had always_use_virtual_display=true so switching to physical display works
        if !eff_vd && cfg.host_os == OsKind::Windows {
            let (sc_ip, sc_port) = if let Some(ref br) = br_opt {
                (br.local_ip.clone(), br.local_tcp_port(sidecar_port))
            } else {
                (cfg.host_ip.clone(), sidecar_port)
            };
            let local_dev_name = state
                .workspace_cfg
                .lock()
                .ok()
                .map(|w| w.device_name.clone())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "FastDesk-Mac".into());
            sidecar_client::ensure_client_dynamic_display(&sc_ip, sc_port, &local_dev_name).await;
        }
        let ip = cfg.host_ip.clone();
        let port = cfg.media_port;
        let hp_override = if https_port > 0 { Some(https_port) } else { None };
        let prev_w = cfg.width.max(1280);
        let prev_h = cfg.height.max(800);
        let prev_fps = cfg.fps.max(60);
        let prev_c444 = !matches!(cfg.preset, QualityPreset::SmoothLowBandwidth);
        let prev_vd = cfg.virtual_display;
        let prev_eff_bitrate = if cfg.bitrate_kbps == 0 {
            if link_mode == "relay" {
                20_000
            } else if prev_c444 {
                160_000
            } else {
                60_000
            }
        } else {
            cfg.bitrate_kbps
        };
        let ip_relaunch = ip.clone();
        let launch_res = tauri::async_runtime::spawn_blocking(move || {
            stop_moonlight_sync();
            let hp = if https_port > 0 {
                https_port
            } else {
                port.saturating_sub(5)
            };
            let _ = cancel_session(&ip_relaunch, hp);
            launch_desktop_session_with_https(
                &ip_relaunch,
                port,
                hp_override,
                tw,
                th,
                fps,
                eff_bitrate,
                eff_vd,
            )
        })
        .await
        .map_err(|e| e.to_string())?;

        let mut launched = match launch_res {
            Ok(l) => l,
            Err(orig_err) => {
                // Roll back to previous working configuration so the window never becomes a dead zombie
                let ip_rb = ip.clone();
                if let Ok(Ok(mut rb)) = tauri::async_runtime::spawn_blocking(move || {
                    launch_desktop_session_with_https(
                        &ip_rb,
                        port,
                        hp_override,
                        prev_w,
                        prev_h,
                        prev_fps,
                        prev_eff_bitrate,
                        prev_vd,
                    )
                })
                .await
                {
                    if let Some(ref br) = br_opt {
                        if let Some(rtsp_p) = parse_rtsp_port(&rb.rtsp_session_url) {
                            if let Ok(local_rtsp) = br.ensure_tcp_port(rtsp_p).await {
                                rb.rtsp_session_url = rewrite_rtsp_url_host_port(
                                    &rb.rtsp_session_url,
                                    &br.local_ip,
                                    local_rtsp,
                                );
                            }
                        }
                        let (uv, uc, ua) = br.local_media_udp_ports();
                        rb.local_udp_video_port = uv;
                        rb.local_udp_control_port = uc;
                        rb.local_udp_audio_port = ua;
                    }
                    if let Ok(slot) = state.stream.lock() {
                        if let Some(handle) = slot.as_ref() {
                            handle.restart_stream(prev_vd, prev_c444, prev_fps, prev_eff_bitrate, &rb);
                        }
                    }
                }
                return Err(orig_err);
            }
        };

        if let Some(ref br) = br_opt {
            if let Some(rtsp_p) = parse_rtsp_port(&launched.rtsp_session_url) {
                if let Ok(local_rtsp) = br.ensure_tcp_port(rtsp_p).await {
                    launched.rtsp_session_url = rewrite_rtsp_url_host_port(
                        &launched.rtsp_session_url,
                        &br.local_ip,
                        local_rtsp,
                    );
                }
            }
            let (uv, uc, ua) = br.local_media_udp_ports();
            launched.local_udp_video_port = uv;
            launched.local_udp_control_port = uc;
            launched.local_udp_audio_port = ua;
        }

        cfg.width = tw;
        cfg.height = th;
        cfg.fps = fps;
        cfg.bitrate_kbps = bitrate_kbps;
        cfg.display_mode = eff_mode;
        cfg.virtual_display = eff_vd;
        cfg.privacy_screen = eff_priv;
        cfg.preset = if chroma444 {
            QualityPreset::TrueColorOffice
        } else {
            QualityPreset::SmoothLowBandwidth
        };
        if let Some(g) = eff_fec_opt {
            cfg.fec_group_size = g;
        }
        if let Some(ref c) = eff_codec_opt {
            cfg.preferred_codec = c.clone();
        }
        if let Some(ref cp) = eff_chroma_opt {
            cfg.chroma_profile = cp.clone();
        }
        if let Some(fr) = color_full_range {
            cfg.color_full_range = fr;
        }
        if let Some(vfr) = vfr_enabled {
            cfg.vfr_enabled = vfr;
        }
        let resp_fec = cfg.fec_group_size;
        let resp_codec = cfg.preferred_codec.clone();
        let resp_chroma = cfg.chroma_profile.clone();
        let resp_full_range = cfg.color_full_range;
        let resp_vfr = cfg.vfr_enabled;

        if let Ok(slot) = state.stream.lock() {
            if let Some(handle) = slot.as_ref() {
                handle.restart_stream(eff_vd, chroma444, fps, eff_bitrate, &launched);
                handle.set_display_mode(eff_mode);
            }
        }

        if cfg.host_os == OsKind::Windows && !sidecar_ip.is_empty() && sidecar_port > 0 {
            sidecar_client::set_remote_privacy(&sidecar_ip, sidecar_port, eff_priv).await;
        }

        if let Ok(mut g) = state.meta.lock() {
            if let Some(m) = g.as_mut() {
                m.https_port = launched.https_port;
                m.last_privacy = eff_priv;
                m.current_config = cfg;
            }
        }

        let _ = sidecar_port;
        Ok(json!({
            "width": tw,
            "height": th,
            "fps": fps,
            "bitrate_kbps": eff_bitrate,
            "chroma444": chroma444,
            "virtual_display": eff_vd,
            "privacy_screen": eff_priv,
            "display_mode": eff_mode.as_str(),
            "fec_group_size": resp_fec,
            "preferred_codec": resp_codec,
            "chroma_profile": resp_chroma,
            "color_full_range": resp_full_range,
            "vfr_enabled": resp_vfr,
            "requires_reconnect": false,
        }))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (
            state,
            width,
            height,
            fps,
            bitrate_kbps,
            chroma444,
            virtual_display,
            display_mode,
            dpi_percent,
            target_display_id,
            fec_group_size,
            preferred_codec,
            chroma_profile,
            color_full_range,
            vfr_enabled,
        );
        Err("Desktop only".into())
    }
}

fn cap_aspect_even(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let cap_w = (max_w & !1).max(64);
    let cap_h = (max_h & !1).max(64);
    let src_w = w.max(64);
    let src_h = h.max(64);
    if src_w <= cap_w && src_h <= cap_h {
        return ((src_w & !1).max(64), (src_h & !1).max(64));
    }
    let scale = (cap_w as f64 / src_w as f64).min(cap_h as f64 / src_h as f64);
    let out_w = ((((src_w as f64 * scale) / 2.0).round() as u32) * 2).clamp(64, cap_w);
    let out_h = ((((src_h as f64 * scale) / 2.0).round() as u32) * 2).clamp(64, cap_h);
    (out_w, out_h)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl ActiveCoreSession {
    // Every caller holds session_op_lock until this request releases the shared reply slot.
    async fn request_display_update(
        &self,
        message: fastdesk_core_proto::control::ControlMessage,
        timeout: Duration,
    ) -> Result<Option<PendingDisplayReply>, String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _request = display_request::PendingDisplayRequest::reserve(&self.pending_display, tx)?;
        self.client.send_control(message).await?;
        Ok(tokio::time::timeout(timeout, rx)
            .await
            .ok()
            .and_then(Result::ok))
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn emit_display_switch_state(
    app: &tauri::AppHandle,
    status: &str,
    display_id: &str,
    error: Option<&str>,
) {
    let payload = match error {
        Some(err) => json!({
            "status": status,
            "display_id": display_id,
            "error": err,
        }),
        None => json!({
            "status": status,
            "display_id": display_id,
        }),
    };
    let _ = app.emit_to("orb", "fastdesk-display-switch-state", payload);
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn display_shortcut_hook(
    app: tauri::AppHandle,
    session: std::sync::Weak<ActiveCoreSession>,
) -> Arc<dyn Fn(usize) -> bool + Send + Sync> {
    Arc::new(move |index| {
        let Some(core) = session.upgrade() else {
            return false;
        };
        let Some(id) = core
            .displays
            .lock()
            .ok()
            .and_then(|list| display_request::shortcut_target(&list, index))
        else {
            return false;
        };
        // Never wait for a host reply on the native input thread. Bind to
        // the original session so a delayed key cannot affect a new host.
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let state = app.state::<AppState>();
            let Ok(_op) = state.session_op_lock.try_lock() else {
                if !core.stop.load(Ordering::Acquire) && !core.reconnecting.load(Ordering::Acquire)
                {
                    emit_display_switch_state(&app, "busy", &id, None);
                }
                return;
            };
            if core.stop.load(Ordering::Acquire)
                || core.reconnecting.load(Ordering::Acquire)
                || core.active_display_id.lock().is_ok_and(|active| *active == id)
            {
                return;
            }
            emit_display_switch_state(&app, "switching", &id, None);
            match core.switch_display(id.clone()).await {
                Ok(_) => emit_display_switch_state(&app, "done", &id, None),
                Err(error) => emit_display_switch_state(&app, "error", &id, Some(&error)),
            }
        });
        true
    })
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl ActiveCoreSession {
    async fn switch_display(&self, display_id: String) -> Result<Value, String> {
        #[cfg(target_os = "macos")]
        self.agent.interrupt();
        let spec = self
            .spec
            .lock()
            .map(|s| s.clone())
            .map_err(|e| e.to_string())?;
        let target_disp = self
            .displays
            .lock()
            .map_err(|e| e.to_string())?
            .iter()
            .find(|d| d.enabled && !d.id.is_empty() && d.id == display_id)
            .cloned()
            .ok_or("远端显示器不存在或已禁用")?;
        let (target_w, target_h) = if target_disp.width >= 320 && target_disp.height >= 240 {
            (target_disp.width, target_disp.height)
        } else {
            (spec.width, spec.height)
        };
        let reply = self
            .request_display_update(
                fastdesk_core_proto::control::ControlMessage::SetDisplay {
                    width: target_w,
                    height: target_h,
                    fps: spec.fps,
                    virtual_display: spec.display_mode.uses_virtual_display(),
                    dpi_percent: spec.dpi_percent,
                    display_mode: Some(spec.display_mode),
                    target_display_id: Some(display_id.clone()),
                },
                Duration::from_secs(4),
            )
            .await?;
        let (aw, ah, afps, amode, adpi, aid, adisps) =
            display_request::confirm_display_switch(&display_id, reply, |r| r.5.as_str())?;
        Ok(json!({
            "ok": true,
            "width": aw,
            "height": ah,
            "fps": afps,
            "display_mode": amode.as_str(),
            "dpi_percent": adpi,
            "active_display_id": aid,
            "displays": adisps,
        }))
    }
}

#[tauri::command]
async fn switch_remote_display(
    state: State<'_, AppState>,
    display_id: String,
) -> Result<Value, String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let _op_guard = state.session_op_lock.lock().await;
        let core_sess = state
            .meta
            .lock()
            .ok()
            .and_then(|g| g.as_ref().and_then(|m| m.core.clone()))
            .ok_or_else(|| "多屏无缝 Tab 切换需要 FastDesk Core 会话".to_string())?;
        core_sess.switch_display(display_id).await
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (state, display_id);
        Err("Desktop only".into())
    }
}

#[tauri::command]
async fn set_remote_display_enabled(
    state: State<'_, AppState>,
    display_id: String,
    enabled: bool,
) -> Result<Value, String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let _op_guard = state.session_op_lock.lock().await;
        if !enabled {
            close_one_aux_window(&state, &display_id).await;
        }
        let core_sess = state
            .meta
            .lock()
            .ok()
            .and_then(|g| g.as_ref().and_then(|m| m.core.clone()))
            .ok_or_else(|| "开关单个显示器需要 FastDesk Core 会话".to_string())?;
        let (aw, ah, afps, amode, adpi, aid, adisps) = core_sess
            .request_display_update(
                fastdesk_core_proto::control::ControlMessage::SetDisplayEnabled {
                    display_id: display_id.clone(),
                    enabled,
                },
                Duration::from_secs(6),
            )
            .await?
            .ok_or("远端响应开关显示器超时")?;
        if !enabled
            && adisps
                .iter()
                .any(|d| d.enabled && d.id.eq_ignore_ascii_case(display_id.trim()))
        {
            return Err("无法关闭该显示器（至少需保留一个活跃屏幕）".into());
        }
        if enabled
            && adisps
                .iter()
                .any(|d| !d.enabled && d.id.eq_ignore_ascii_case(display_id.trim()))
        {
            return Err("开启该显示器未生效，请检查远端显示设置".into());
        }
        Ok(json!({
            "ok": true,
            "width": aw,
            "height": ah,
            "fps": afps,
            "display_mode": amode.as_str(),
            "dpi_percent": adpi,
            "active_display_id": aid,
            "displays": adisps,
        }))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (state, display_id, enabled);
        Err("Desktop only".into())
    }
}

#[tauri::command]
async fn open_aux_display_window(
    app: AppHandle,
    state: State<'_, AppState>,
    display_id: String,
) -> Result<Value, String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let _op_guard = state.session_op_lock.lock().await;
        if let Ok(map) = state.aux_windows.lock() {
            if map.contains_key(&display_id) {
                return Ok(json!({
                    "ok": true,
                    "already_open": true,
                    "display_id": display_id,
                }));
            }
        }
        let (core_sess, peer_name, route_kind, link_mode, stored_host_os, stored_keymap_mode) =
            state
                .meta
                .lock()
                .ok()
                .and_then(|g| {
                    g.as_ref().and_then(|m| {
                        m.core.clone().map(|c| {
                            (
                                c,
                                m.peer_name.clone(),
                                m.active_route_kind,
                                m.link_mode.clone(),
                                m.current_config.host_os,
                                m.current_config.keymap_mode,
                            )
                        })
                    })
                })
                .ok_or_else(|| "双窗口多屏查看需要活跃的 FastDesk Core 会话".to_string())?;

        let primary_clip = core_sess.clipboard.clone();
        let primary_client = Arc::clone(&core_sess.client);
        let base_spec = core_sess
            .spec
            .lock()
            .map(|s| s.clone())
            .map_err(|e| e.to_string())?;
        let target_disp = core_sess
            .displays
            .lock()
            .ok()
            .and_then(|dl| dl.iter().find(|d| d.id == display_id).cloned());
        let (raw_tw, raw_th, tfps, disp_label) = if let Some(ref d) = target_disp {
            (
                d.width.max(640),
                d.height.max(480),
                if d.fps > 0 {
                    d.fps.clamp(30, 144)
                } else {
                    base_spec.fps.clamp(30, 144)
                },
                if d.name.trim().is_empty() {
                    format!("显示器 {}", display_id)
                } else {
                    d.name.clone()
                },
            )
        } else {
            (
                base_spec.width.max(640),
                base_spec.height.max(480),
                base_spec.fps.clamp(30, 144),
                format!("显示器 {}", display_id),
            )
        };
        let dec_caps = probe_local_decoder_caps();
        let (max_w, max_h) = if dec_caps.hevc {
            (3840u32, 2400u32)
        } else {
            (2560u32, 1600u32)
        };
        let (tw, th) = cap_aspect_even(raw_tw, raw_th, max_w, max_h);

        let rt = ensure_p2p_runtime(&state).await?;
        let keys = rt
            .workspace_keys()
            .await
            .ok_or_else(|| "P2P 工作区密钥未就绪".to_string())?;
        let dial_mode = match route_kind {
            RouteKind::P2pRelay => TunnelDialMode::RelayOnly,
            RouteKind::P2pDirect | RouteKind::LanDirect | RouteKind::Tailscale => {
                TunnelDialMode::DirectPreferred
            }
            RouteKind::Auto => TunnelDialMode::Auto,
        };
        let aux_relay_override = state
            .meta
            .lock()
            .ok()
            .and_then(|g| g.as_ref().and_then(|m| m.active_relay_url.clone()));
        let dialed = rt
            .connect_core_for_peer_via_relay(
                &core_sess.host_ep_id,
                dial_mode,
                aux_relay_override.as_deref(),
            )
            .await?;
        let (conn, owned_relay_ep, _path_st, _) = dialed.into_parts();

        let is_relay = link_mode == "relay";
        let mut aux_spec = fastdesk_core_proto::control::StreamSpec {
            width: tw,
            height: th,
            fps: if is_relay { tfps.min(60) } else { tfps },
            bitrate_kbps: if is_relay { 12_000 } else { 28_000 },
            codec: base_spec.codec,
            chroma444: base_spec.chroma444,
            ten_bit: base_spec.ten_bit,
            color_full_range: base_spec.color_full_range,
            virtual_display: false,
            privacy_screen: false,
            display_mode: DisplayMode::Physical,
            dpi_percent: None,
            target_display_id: Some(display_id.clone()),
            secondary_display: true,
            vfr_enabled: base_spec.vfr_enabled,
            fec_group_size: base_spec.fec_group_size,
        };
        aux_spec.clamp_to_decoder_caps(dec_caps);

        let local_dev_name = state
            .workspace_cfg
            .lock()
            .map(|c| c.device_name.clone())
            .unwrap_or_else(|_| "FastDesk-Client".into());

        let (client, mut streams) = match fastdesk_core_proto::session::CoreClientSession::attach(
            conn,
            *rt.node.endpoint_id().as_bytes(),
            keys.auth_key,
            format!("{local_dev_name}-Aux"),
            P2pRuntime::local_os(),
            aux_spec,
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                if let Some(ep) = owned_relay_ep {
                    ep.close().await;
                }
                return Err(format!("打开独立显示器窗口失败：{e}"));
            }
        };

        let eff_host_os = if client.server_hello.host_os != OsKind::Unknown {
            client.server_hello.host_os
        } else {
            stored_host_os
        };
        let neg = client.server_hello.negotiated.clone();
        let client_arc = Arc::new(client);
        let aux_stop = Arc::new(AtomicBool::new(false));
        let (input_tx, input_rx) =
            tokio::sync::mpsc::unbounded_channel::<fastdesk_core_proto::control::CoreInputEvent>();

        let app_for_close = app.clone();
        let did_for_close = display_id.clone();
        let title = format!("FastDesk · {} · {}", peer_name, disp_label);
        let handle = NativeAuxStreamHandle::open_ex(
            &title,
            1160.0,
            720.0,
            neg.width,
            neg.height,
            neg.fps,
            neg.codec != fastdesk_core_proto::wire::VideoCodec::H264,
            neg.chroma444,
            neg.ten_bit,
            Arc::new(move |ev| {
                let _ = input_tx.send(ev);
            }),
            Arc::new(move || {
                let app_c = app_for_close.clone();
                let did_c = did_for_close.clone();
                tauri::async_runtime::spawn(async move {
                    let st = app_c.state::<AppState>();
                    close_one_aux_window(&st, &did_c).await;
                });
            }),
            eff_host_os,
            stored_keymap_mode,
            neg.color_full_range,
        );
        let feeder = handle.feeder();

        // Pump 1: Secondary monitor video frames -> independent native decoder
        let stop_v = Arc::clone(&aux_stop);
        let cli_v = Arc::clone(&client_arc);
        tauri::async_runtime::spawn(async move {
            while let Some(vf) = streams.video_rx.recv().await {
                if stop_v.load(Ordering::Relaxed) {
                    break;
                }
                let need_idr = feeder.submit_video(
                    &vf.payload,
                    vf.meta.is_keyframe(),
                    vf.meta.frame_id,
                    vf.meta.capture_ts_us as u64,
                );
                if need_idr {
                    cli_v.request_idr_throttled("aux_decoder_need_idr").await;
                }
            }
        });

        // Pump 2: Coalesced input forwarding + Pre-Paste Flush for secondary monitor window
        let aux_hint_cli = primary_client
            .supports_clipboard
            .then_some(primary_client);
        spawn_core_input_pump(
            input_rx,
            Arc::clone(&aux_stop),
            Arc::clone(&client_arc),
            primary_clip,
            aux_hint_cli,
        );

        // Pump 3: Keepalive ping + drain control messages
        let stop_c = Arc::clone(&aux_stop);
        let cli_c = Arc::clone(&client_arc);
        tauri::async_runtime::spawn(async move {
            let mut seq = 1u64;
            let mut tick = tokio::time::interval(Duration::from_secs(2));
            loop {
                tokio::select! {
                    _ = tick.tick() => {
                        if stop_c.load(Ordering::Relaxed) {
                            break;
                        }
                        if cli_c
                            .send_control(fastdesk_core_proto::control::ControlMessage::Ping {
                                seq,
                                client_ts_us: 0,
                            })
                            .await
                            .is_err()
                        {
                            break;
                        }
                        seq = seq.wrapping_add(1);
                    }
                    msg = streams.control_rx.recv() => {
                        if msg.is_none() || stop_c.load(Ordering::Relaxed) {
                            break;
                        }
                    }
                }
            }
        });

        if let Ok(mut map) = state.aux_windows.lock() {
            map.insert(
                display_id.clone(),
                ActiveAuxDisplay {
                    display_id: display_id.clone(),
                    handle,
                    client: client_arc,
                    owned_relay_ep: Mutex::new(owned_relay_ep),
                    stop: aux_stop,
                },
            );
        }

        Ok(json!({
            "ok": true,
            "display_id": display_id,
            "width": neg.width,
            "height": neg.height,
            "fps": neg.fps,
            "name": disp_label,
        }))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (app, state, display_id);
        Err("Desktop only".into())
    }
}

#[tauri::command]
async fn close_aux_display_window(
    state: State<'_, AppState>,
    display_id: String,
) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let _op_guard = state.session_op_lock.lock().await;
        close_one_aux_window(&state, &display_id).await;
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = (state, display_id);
    Ok(())
}

#[tauri::command]
async fn close_stream_window(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    teardown_active_session(&app, &state).await;
    Ok(())
}

#[tauri::command]
fn set_windows_glass(
    window: tauri::WebviewWindow,
    rects: Vec<[f64; 5]>,
    width: f64,
    dark: bool,
    material: String,
) -> u32 {
    #[cfg(target_os = "windows")]
    {
        // Sync Tauri commands run on the WebView UI thread. Do not touch
        // the stream mutex or apply a backdrop to the video swap chain.
        let orb = match window.label() {
            "main" if rects.is_empty() => false,
            "orb" if rects.len() == 5 => true,
            _ => return 0,
        };
        let Ok(hwnd) = window.hwnd() else { return 0 };
        fastdesk_render_win::sync_window_glass(hwnd.0, orb, &rects, width, dark, &material)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, rects, width, dark, material);
        0
    }
}

#[tauri::command]
async fn set_console_glass(
    window: tauri::WebviewWindow,
    rects: [[f64; 5]; 9],
    width: f64,
) -> Result<u32, String> {
    if window.label() != "main"
        || !(1.0..=65536.0).contains(&width)
        || !rects.iter().flatten().all(|v| v.abs() <= 65536.0)
    {
        return Ok(0);
    }
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        window
            .with_webview(move |web| {
                // Tauri keeps the WKWebView alive on the main thread for this call.
                let mask =
                    unsafe { fastdesk_render_mac::set_console_glass(web.inner(), &rects, width) };
                let _ = tx.send(mask);
            })
            .map_err(|e| e.to_string())?;
        Ok(rx.await.unwrap_or(0))
    }
    #[cfg(not(target_os = "macos"))]
    Ok(0)
}

#[tauri::command]
async fn set_orb_glass(
    window: tauri::WebviewWindow,
    rects: [[f64; 5]; 5],
    width: f64,
    fullscreen: bool,
) -> Result<u32, String> {
    if window.label() != "orb"
        || !(1.0..=65536.0).contains(&width)
        || !rects.iter().flatten().all(|v| v.abs() <= 65536.0)
    {
        return Ok(0);
    }
    #[cfg(target_os = "macos")]
    {
        // Acquire the stream handle on the UI thread, never hold its lock
        // while awaiting the UI thread or pass a raw pointer across tasks.
        let app = window.app_handle().clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        window
            .run_on_main_thread(move || {
                let state = app.state::<AppState>();
                let mask = state
                    .stream
                    .lock()
                    .ok()
                    .and_then(|slot| {
                        slot.as_ref()
                            .map(|stream| stream.set_orb_glass(&rects, width, fullscreen))
                    })
                    .unwrap_or(0);
                let _ = tx.send(mask);
            })
            .map_err(|e| e.to_string())?;
        Ok(rx.await.unwrap_or(0))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = fullscreen;
        Ok(0)
    }
}

#[tauri::command]
fn set_orb_expanded(
    state: State<'_, AppState>,
    expanded: bool,
    width: f64,
    height: f64,
) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.resize_orb(expanded, width, height);
        }
    }
    Ok(())
}

#[tauri::command]
fn toggle_fullscreen(state: State<'_, AppState>) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.toggle_fullscreen();
        }
    }
    Ok(())
}

#[tauri::command]
fn set_topbar_dragging(state: State<'_, AppState>, dragging: bool) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.set_topbar_dragging(dragging);
        }
    }
    Ok(())
}

#[tauri::command]
fn move_stream_window(state: State<'_, AppState>, dx: f64, dy: f64) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.move_stream_by(dx, dy);
        }
    }
    Ok(())
}

#[tauri::command]
fn windows_text_paste(
    window: tauri::Window,
    enabled: Option<bool>,
) -> Result<bool, String> {
    if window.label() != "orb" {
        return Err("Use the remote toolbar".into());
    }
    #[cfg(target_os = "macos")]
    return mac_paste::preference(enabled);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = enabled;
        Ok(false)
    }
}

#[tauri::command]
fn control_local_agent(
    window: tauri::Window,
    state: State<'_, AppState>,
    operation: String,
) -> Result<Value, String> {
    if window.label() != "orb" {
        return Err("Agent requires the remote toolbar".into());
    }
    #[cfg(target_os = "macos")]
    return mac_agent::control(window.app_handle(), &state, &operation).map(|status| json!(status));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (state, operation);
        Err("Agent unavailable".into())
    }
}

/// Endpoint IDs of the computers AI apps on this Mac may use, after an optional change.
#[tauri::command]
fn agent_access(
    window: tauri::Window,
    endpoint: Option<String>,
    allow: Option<bool>,
) -> Result<Vec<String>, String> {
    if window.label() != "main" {
        return Err("AI access requires the main window".into());
    }
    #[cfg(target_os = "macos")]
    {
        if let (Some(endpoint), Some(allow)) = (endpoint, allow) {
            mac_agent::access::set(&endpoint, allow)?;
            if !allow {
                mac_agent::remote::halt(window.app_handle(), &endpoint);
            }
        }
        Ok(mac_agent::access::list())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (endpoint, allow);
        Err("Agent unavailable".into())
    }
}

#[tauri::command]
fn agent_attempt_ended() {
    #[cfg(target_os = "macos")]
    mac_agent::attempt_ended();
}

#[tauri::command]
fn control_voice(
    window: tauri::Window,
    app: AppHandle,
    state: State<'_, AppState>,
    operation: String,
) -> Result<(), String> {
    if window.label() != "orb" {
        return Err("Voice requires the remote toolbar".into());
    }
    #[cfg(target_os = "macos")]
    return mac_voice::control(app, &state, &operation);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, state, operation);
        Err("Voice unavailable".into())
    }
}

#[tauri::command]
fn set_topbar_hover(state: State<'_, AppState>, hovered: bool) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.set_topbar_hover(hovered);
        }
    }
    Ok(())
}

#[tauri::command]
fn set_hud_prefs(
    state: State<'_, AppState>,
    show_hud: Option<bool>,
    opacity: Option<f32>,
) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.set_hud_prefs(show_hud, opacity);
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = (state, show_hud, opacity);
    Ok(())
}

#[tauri::command]
fn set_display_filter(
    app: AppHandle,
    state: State<'_, AppState>,
    mode: i32,
    strength: f32,
) -> Result<(), String> {
    let clean_mode = if (0..=5).contains(&mode) { mode } else { 0 };
    let clean_strength = if strength.is_finite() {
        strength.clamp(0.0, 1.0)
    } else {
        0.65
    };
    if let Ok(mut g) = state.display_filter.lock() {
        *g = (clean_mode, clean_strength);
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.set_display_filter(clean_mode, clean_strength);
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = (clean_mode, clean_strength);
    let _ = app.emit(
        "fastdesk-display-filter-changed",
        serde_json::json!({
            "mode": clean_mode,
            "strength": (clean_strength * 100.0).round() as i32,
        }),
    );
    Ok(())
}

#[tauri::command]
async fn update_stream_options(
    state: State<'_, AppState>,
    keymap_mode: KeymapMode,
    mouse_mode: MouseMode,
    privacy_screen: bool,
    virtual_display: bool,
    chroma444: bool,
    show_hud: bool,
    audio_muted: Option<bool>,
    hide_local_cursor: Option<bool>,
) -> Result<(), String> {
    if let Some(h) = hide_local_cursor {
        if let Ok(mut g) = state.hide_local_cursor.lock() {
            *g = Some(h);
        }
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.update_options(
                keymap_mode,
                mouse_mode,
                privacy_screen,
                virtual_display,
                chroma444,
                show_hud,
                audio_muted.unwrap_or(false),
            );
            if let Some(h) = hide_local_cursor {
                handle.set_hide_local_cursor(h);
            }
        }
    }
    let target = state.meta.lock().ok().and_then(|mut g| {
        let m = g.as_mut()?;
        m.current_config.keymap_mode = keymap_mode;
        m.current_config.mouse_mode = mouse_mode;
        m.current_config.privacy_screen = privacy_screen;
        m.current_config.virtual_display = virtual_display;
        m.current_config.preset = if chroma444 {
            QualityPreset::TrueColorOffice
        } else {
            QualityPreset::SmoothLowBandwidth
        };
        if m.last_privacy != privacy_screen {
            m.last_privacy = privacy_screen;
            Some((m.sidecar_ip.clone(), m.sidecar_port))
        } else {
            None
        }
    });
    if let Some((ip, sport)) = target {
        sidecar_client::set_remote_privacy(&ip, sport, privacy_screen).await;
    }
    Ok(())
}

#[tauri::command]
async fn update_window_options(
    state: State<'_, AppState>,
    scale_mode: String,
    always_on_top: bool,
    mini_mode: bool,
    read_only: bool,
    fs_pin_topbar: bool,
    host_muted: Option<bool>,
    auto_lock_on_disconnect: Option<bool>,
) -> Result<(), String> {
    let scale_i = match scale_mode.as_str() {
        "actual" => 1,
        "fill" => 2,
        _ => 0,
    };
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let slot = state.stream.lock().map_err(|e| e.to_string())?;
        if let Some(handle) = slot.as_ref() {
            handle.set_window_options(
                scale_i,
                always_on_top,
                mini_mode,
                read_only,
                fs_pin_topbar,
            );
        }
    }

    if let Some(lock) = auto_lock_on_disconnect {
        if let Ok(mut g) = state.auto_lock_on_disconnect.lock() {
            *g = lock;
        }
    }

    if let Some(hm) = host_muted {
        let cur = state.host_muted.lock().map(|g| *g).unwrap_or(false);
        if cur != hm {
            let (ip, sport) = resolve_active_session_sidecar(&state).await?;
            if !ip.trim().is_empty() && sport > 0 {
                sidecar_client::send_system_action(&ip, sport, "mute_host", Some(hm)).await?;
            }
            if let Ok(mut g) = state.host_muted.lock() {
                *g = hm;
            }
        }
    }
    Ok(())
}

#[tauri::command]
async fn send_special_combo(state: State<'_, AppState>, combo: String) -> Result<(), String> {
    let target = state
        .meta
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|m| (m.sidecar_ip.clone(), m.sidecar_port)));

    match combo.as_str() {
        "cad" => {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_send_special_combo(0);
            Ok(())
        }
        "taskmgr" => {
            if let Some((ip, sport)) = target {
                if sidecar_client::send_system_action(&ip, sport, "taskmgr", None)
                    .await
                    .is_ok()
                {
                    return Ok(());
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_send_special_combo(1);
            Ok(())
        }
        "show_desktop" => {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_send_special_combo(2);
            Ok(())
        }
        "lock" => {
            if let Some((ip, sport)) = target {
                if sidecar_client::send_system_action(&ip, sport, "lock", None)
                    .await
                    .is_ok()
                {
                    return Ok(());
                }
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            native_send_special_combo(3);
            Ok(())
        }
        "sleep" | "reboot" => {
            let (ip, sport) = target.ok_or_else(|| "当前没有活跃远控会话".to_string())?;
            sidecar_client::send_system_action(&ip, sport, combo.as_str(), None).await
        }
        other => Err(format!("未知快捷键动作: {other}")),
    }
}

#[tauri::command]
async fn send_host_system_action(
    state: State<'_, AppState>,
    action: String,
    enabled: Option<bool>,
    ip: Option<String>,
    sidecar_port: Option<u16>,
) -> Result<(), String> {
    let act = action.trim().to_ascii_lowercase();
    if !matches!(
        act.as_str(),
        "lock" | "taskmgr" | "mute_host" | "sleep" | "reboot"
    ) {
        return Err(format!("不支持的系统操作: {action}"));
    }

    let (eff_ip, eff_sport) = if let Some(raw_ip) = ip.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        resolve_sidecar_endpoint(&state, raw_ip, raw_ip, sidecar_port.unwrap_or(27995), 37989)
            .await?
    } else {
        let active = state.meta.lock().ok().and_then(|g| {
            g.as_ref().map(|m| {
                (
                    m.sidecar_ip.clone(),
                    m.sidecar_port,
                    m.peer_name.clone(),
                    m.raw_target.clone(),
                    m.remote_sidecar_port,
                    m.remote_media_port,
                )
            })
        });
        let Some((sc_ip, sc_port, peer_name, raw_target, rem_sp, rem_mp)) = active else {
            return Err("当前没有活跃远控会话".into());
        };
        if !sc_ip.trim().is_empty() && sc_port > 0 {
            (sc_ip, sc_port)
        } else {
            resolve_sidecar_endpoint(&state, &peer_name, &raw_target, rem_sp, rem_mp).await?
        }
    };

    sidecar_client::send_system_action(&eff_ip, eff_sport, &act, enabled).await
}

#[tauri::command]
async fn capture_remote_screenshot(state: State<'_, AppState>) -> Result<String, String> {
    let (ip, sport, host_name) = state
        .meta
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|m| {
                (
                    m.sidecar_ip.clone(),
                    m.sidecar_port,
                    m.current_config.host_name.clone(),
                )
            })
        })
        .ok_or_else(|| "当前没有活跃远控会话".to_string())?;

    let val = sidecar_client::fetch_preview(&ip, sport, true, 1920).await?;
    let b64 = val
        .get("data_base64")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "截屏返回数据为空".to_string())?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| format!("解码截屏失败: {e}"))?;

    let desktop = dirs::desktop_dir().unwrap_or_else(|| PathBuf::from("."));
    let safe_host: String = host_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let out_path = desktop.join(format!("FastDesk_{safe_host}_{ts}.jpg"));
    let out_str = out_path.to_string_lossy().to_string();

    tauri::async_runtime::spawn_blocking(move || fs::write(&out_path, &bytes))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("保存截屏失败: {e}"))?;

    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "set the clipboard to (read (POSIX file \"{}\") as JPEG picture)",
            out_str.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let _ = Command::new("osascript").args(["-e", &script]).output();
    }

    Ok(out_str)
}

#[tauri::command]
async fn get_remote_display_scale(state: State<'_, AppState>) -> Result<Value, String> {
    let (ip, sport, core_snap) = state
        .meta
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|m| {
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                let c = m.core.clone();
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                let c: Option<()> = None;
                (m.sidecar_ip.clone(), m.sidecar_port, c)
            })
        })
        .ok_or_else(|| "当前没有活跃远控会话".to_string())?;
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if let Some(core_sess) = core_snap {
        let (w, dpi_opt, mode) = core_sess
            .spec
            .lock()
            .map(|s| (s.width, s.dpi_percent, s.display_mode))
            .unwrap_or((2560, Some(150), DisplayMode::SuperScreen));
        let rec = if w >= 3400 {
            200
        } else if w >= 2400 {
            150
        } else if w >= 1900 {
            125
        } else {
            100
        };
        let cur = dpi_opt.unwrap_or(rec);
        return Ok(json!({
            "ok": true,
            "percent": cur,
            "available": [100, 125, 150, 175, 200],
            "current_percent": cur,
            "recommended_percent": rec,
            "supported_percents": [100, 125, 150, 175, 200],
            "display_mode": mode.as_str(),
        }));
    }
    sidecar_client::get_display_scale(&ip, sport).await
}

#[tauri::command]
async fn set_remote_display_scale(
    state: State<'_, AppState>,
    percent: u32,
) -> Result<Value, String> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let _op_guard = state.session_op_lock.lock().await;
    let (ip, sport, core_snap) = state
        .meta
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|m| {
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                let c = m.core.clone();
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                let c: Option<()> = None;
                (m.sidecar_ip.clone(), m.sidecar_port, c)
            })
        })
        .ok_or_else(|| "当前没有活跃远控会话".to_string())?;
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    if let Some(core_sess) = core_snap {
        let spec = core_sess
            .spec
            .lock()
            .map(|s| s.clone())
            .map_err(|e| e.to_string())?;
        let applied = core_sess
            .request_display_update(
                fastdesk_core_proto::control::ControlMessage::SetDisplay {
                    width: spec.width,
                    height: spec.height,
                    fps: spec.fps,
                    virtual_display: spec.display_mode.uses_virtual_display(),
                    dpi_percent: Some(percent),
                    display_mode: Some(spec.display_mode),
                    target_display_id: None,
                },
                Duration::from_secs(4),
            )
            .await?
            .and_then(|(_, _, _, _, adpi, _, _)| adpi)
            .unwrap_or(percent);
        if let Ok(mut sg) = core_sess.spec.lock() {
            sg.dpi_percent = Some(applied);
        }
        if let Ok(mut mg) = state.meta.lock() {
            if let Some(m) = mg.as_mut() {
                m.current_config.dpi_percent = Some(applied);
            }
        }
        return Ok(json!({
            "ok": true,
            "percent": applied,
            "applied_percent": applied,
            "current_percent": applied,
            "available": [100, 125, 150, 175, 200],
            "supported_percents": [100, 125, 150, 175, 200],
        }));
    }
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    drop(_op_guard);
    sidecar_client::set_display_scale(&ip, sport, percent).await
}

#[tauri::command]
async fn set_host_display_scale(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    percent: u32,
) -> Result<Value, String> {
    let (eff_ip, eff_sport) =
        resolve_sidecar_endpoint(&state, &ip, &ip, sidecar_port, 37989).await?;
    sidecar_client::set_display_scale(&eff_ip, eff_sport, percent).await
}

#[tauri::command]
async fn list_remote_files(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    path: Option<String>,
) -> Result<Value, String> {
    let (eff_ip, eff_sport) =
        resolve_sidecar_endpoint(&state, &ip, &ip, sidecar_port, 37989).await?;
    sidecar_client::list_remote_files(&eff_ip, eff_sport, path).await
}

#[tauri::command]
async fn upload_local_file(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    remote_dir: String,
    local_path: String,
) -> Result<Value, String> {
    let p = PathBuf::from(&local_path);
    let fname = p
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "无效的本地文件名".to_string())?
        .to_string();
    let bytes = tauri::async_runtime::spawn_blocking(move || fs::read(&p))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("读取本地文件失败: {e}"))?;
    let (eff_ip, eff_sport) =
        resolve_sidecar_endpoint(&state, &ip, &ip, sidecar_port, 37989).await?;
    sidecar_client::upload_remote_file(&eff_ip, eff_sport, &remote_dir, &fname, bytes, true).await
}

#[tauri::command]
async fn upload_file_bytes(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    remote_dir: String,
    filename: String,
    bytes: Vec<u8>,
) -> Result<Value, String> {
    let (eff_ip, eff_sport) =
        resolve_sidecar_endpoint(&state, &ip, &ip, sidecar_port, 37989).await?;
    sidecar_client::upload_remote_file(&eff_ip, eff_sport, &remote_dir, &filename, bytes, true).await
}

#[tauri::command]
async fn download_remote_file(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    remote_path: String,
) -> Result<String, String> {
    let dest = download_destination(&remote_path);
    let (eff_ip, eff_sport) =
        resolve_sidecar_endpoint(&state, &ip, &ip, sidecar_port, 37989).await?;
    sidecar_client::download_remote_file(&eff_ip, eff_sport, &remote_path, &dest).await?;
    Ok(dest.to_string_lossy().to_string())
}

/// A new file in Downloads named after the remote one. Never an existing file.
fn download_destination(remote_path: &str) -> PathBuf {
    let raw_name = remote_path
        .rsplit(['/', '\\'])
        .find(|s| !s.is_empty())
        .unwrap_or("downloaded.bin");
    let cleaned: String = raw_name
        .chars()
        .filter(|&c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect::<String>()
        .trim_end_matches(|c| c == '.' || c == ' ')
        .to_string();
    let stem_upper = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    let is_win_reserved = matches!(
        stem_upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    let fname = if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "downloaded.bin".to_string()
    } else if is_win_reserved {
        format!("_{cleaned}")
    } else {
        cleaned
    };
    let downloads = dirs::download_dir().unwrap_or_else(|| PathBuf::from("."));
    let mut dest = downloads.join(&fname);
    if dest.exists() {
        let stem = dest
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();
        let ext = dest
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{e}"))
            .unwrap_or_default();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        dest = downloads.join(format!("{stem}_{ts}{ext}"));
    }
    dest
}

#[tauri::command]
async fn open_remote_terminal(
    state: State<'_, AppState>,
    ip: String,
    host_os: OsKind,
    shell: String,
) -> Result<(), String> {
    let target = resolve_ssh_target_async(&state, &ip).await?;
    #[cfg(target_os = "macos")]
    {
        let cmd = match (host_os, shell.as_str()) {
            (OsKind::Windows, "wsl2") => format!("ssh -t -o ConnectTimeout=5 -- {target} wsl"),
            (OsKind::Windows, "powershell") => {
                format!("ssh -t -o ConnectTimeout=5 -- {target} powershell")
            }
            _ => format!("ssh -o ConnectTimeout=5 -- {target}"),
        };
        let status = Command::new("osascript")
            .env("FD_SSH_CMD", &cmd)
            .args([
                "-e",
                "tell application \"Terminal\" to activate",
                "-e",
                "tell application \"Terminal\" to do script (system attribute \"FD_SSH_CMD\")",
            ])
            .status()
            .map_err(|e| format!("拉起 Terminal 失败: {e}"))?;
        if !status.success() {
            return Err("AppleScript 打开 Terminal 失败".into());
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        let remote_args = match (host_os, shell.as_str()) {
            (OsKind::Windows, "wsl2") => vec!["-t", "-o", "ConnectTimeout=5", "--", &target, "wsl"],
            (OsKind::Windows, "powershell") => {
                vec!["-t", "-o", "ConnectTimeout=5", "--", &target, "powershell"]
            }
            _ => vec!["-o", "ConnectTimeout=5", "--", &target],
        };
        Command::new("powershell.exe")
            .env("FD_SSH_ARGS", remote_args.join(" "))
            .args([
                "-NoProfile",
                "-Command",
                "Start-Process -FilePath ssh -ArgumentList $env:FD_SSH_ARGS",
            ])
            .spawn()
            .map_err(|e| format!("拉起终端失败: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (host_os, shell, target);
        Err("Desktop only".into())
    }
}

#[tauri::command]
async fn wake_peer_device(
    state: State<'_, AppState>,
    peer_id: Option<String>,
    mac_addrs: Vec<String>,
) -> Result<Value, String> {
    let mut valid_macs: Vec<String> = Vec::new();
    let mut push_mac = |raw: &str| {
        if let Some(bytes) = fastdesk_p2p::wol::normalize_mac(raw) {
            let formatted = fastdesk_p2p::wol::format_mac(&bytes);
            if !valid_macs.contains(&formatted) && valid_macs.len() < 16 {
                valid_macs.push(formatted);
            }
        }
    };

    for m in &mac_addrs {
        push_mac(m);
    }

    if let Some(pid) = peer_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(cat) = state.peer_catalog.lock() {
            if let Some(dev) = routing::find_peer_in_catalog(&cat, pid) {
                for m in &dev.mac_addrs {
                    push_mac(m);
                }
            }
        }
        if let Ok(cfg) = state.workspace_cfg.lock() {
            for kp in &cfg.known_peers {
                if kp.endpoint_id.eq_ignore_ascii_case(pid) || kp.name.eq_ignore_ascii_case(pid) {
                    for m in &kp.mac_addrs {
                        push_mac(m);
                    }
                }
            }
        }
    }

    if valid_macs.is_empty() {
        return Err("该设备暂无已记录的网卡 MAC 地址（需至少在线发现一次后自动保存）".into());
    }

    // 1. Broadcast local LAN Wake-on-LAN Magic Packets directly from this machine
    let local_macs = valid_macs.clone();
    let local_sent = tauri::async_runtime::spawn_blocking(move || {
        let mut total = 0usize;
        for mac in local_macs {
            if let Ok(n) = fastdesk_p2p::wol::send_magic_packet(&mac, None) {
                total += n;
            }
        }
        total
    })
    .await
    .unwrap_or(0);

    // 2. Best-effort LAN-relay wake via currently online workspace peers (excluding self and target)
    let relay_candidates: Vec<(String, String, u16, u16)> = state
        .peer_catalog
        .lock()
        .map(|cat| {
            let pid_lower = peer_id
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            cat.values()
                .filter(|d| {
                    if d.is_self || !d.online {
                        return false;
                    }
                    if !pid_lower.is_empty() {
                        let is_target = d.id.to_ascii_lowercase() == pid_lower
                            || d.name.to_ascii_lowercase() == pid_lower
                            || d.endpoint_id
                                .as_deref()
                                .map(|e| e.to_ascii_lowercase() == pid_lower)
                                .unwrap_or(false);
                        if is_target {
                            return false;
                        }
                    }
                    true
                })
                .take(6)
                .map(|d| {
                    let target = d
                        .endpoint_id
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| d.ip.clone());
                    (
                        d.name.clone(),
                        target,
                        if d.sidecar_port > 0 { d.sidecar_port } else { 27995 },
                        if d.media_port > 0 { d.media_port } else { 37989 },
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    let relay_hosts_attempted = relay_candidates.len();
    let mut relay_sent = 0usize;

    if !relay_candidates.is_empty() {
        let mut resolved_targets: Vec<(String, u16)> = Vec::new();
        for (peer_name, target, sp, mp) in relay_candidates {
            if let Ok(Ok((sc_ip, sc_port))) = tokio::time::timeout(
                Duration::from_secs(3),
                resolve_sidecar_endpoint(&state, &peer_name, &target, sp, mp),
            )
            .await
            {
                resolved_targets.push((sc_ip, sc_port));
            }
        }
        let mut join_set = tokio::task::JoinSet::new();
        for (sc_ip, sc_port) in resolved_targets {
            let macs_c = valid_macs.clone();
            join_set.spawn(async move {
                sidecar_client::send_wol(&sc_ip, sc_port, &macs_c)
                    .await
                    .unwrap_or(0)
            });
        }
        while let Some(res) = join_set.join_next().await {
            if let Ok(n) = res {
                relay_sent += n;
            }
        }
    }

    if local_sent == 0 && relay_sent == 0 {
        return Err("发送唤醒包失败：本机局域网接口不可用且无在线协作节点".into());
    }

    Ok(json!({
        "ok": true,
        "local_sent": local_sent,
        "relay_hosts_attempted": relay_hosts_attempted,
        "relay_sent": relay_sent,
    }))
}

#[tauri::command]
fn get_clipboard_history(state: State<'_, AppState>) -> Value {
    let paused = state.clip_paused.load(Ordering::Relaxed);
    let items = state
        .clip_history
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    json!({ "paused": paused, "items": items })
}

#[tauri::command]
fn set_clipboard_paused(state: State<'_, AppState>, paused: bool) -> Result<(), String> {
    state.clip_paused.store(paused, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
async fn push_clipboard_item(
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
    sha256: String,
) -> Result<(), String> {
    let payload = state
        .clip_history
        .lock()
        .ok()
        .and_then(|g| {
            g.iter()
                .find(|item| item.sha256 == sha256)
                .and_then(|item| item.full_payload.clone())
        })
        .ok_or_else(|| "未找到该条剪贴板历史".to_string())?;

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let core_clip = state.meta.lock().ok().and_then(|g| {
            g.as_ref()
                .and_then(|m| m.core.as_ref().and_then(|c| c.clipboard.clone()))
        });
        if let Some(clip) = core_clip {
            return clip.push_explicit(&payload).await;
        }
    }

    let (eff_ip, eff_sport) =
        resolve_sidecar_endpoint(&state, &ip, &ip, sidecar_port, 37989).await?;
    sidecar_client::push_clipboard_payload(&eff_ip, eff_sport, &payload).await
}

#[tauri::command]
async fn copy_clipboard_history_item(
    state: State<'_, AppState>,
    sha256: String,
) -> Result<(), String> {
    let payload = state
        .clip_history
        .lock()
        .ok()
        .and_then(|g| {
            g.iter()
                .find(|item| item.sha256 == sha256)
                .and_then(|item| item.full_payload.clone())
        })
        .ok_or_else(|| "未找到该条剪贴板历史".to_string())?;
    tauri::async_runtime::spawn_blocking(move || fastdesk_clipboard::write_clipboard(&payload))
        .await
        .map_err(|e| format!("clipboard write join: {e}"))?
}

#[tauri::command]
fn clear_clipboard_history(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(mut g) = state.clip_history.lock() {
        g.clear();
    }
    let _ = app.emit("fastdesk-clipboard-updated", ());
    Ok(())
}

#[tauri::command]
async fn sync_local_clipboard_now(
    app: AppHandle,
    state: State<'_, AppState>,
    ip: String,
    sidecar_port: u16,
) -> Result<(), String> {
    let payload = tauri::async_runtime::spawn_blocking(fastdesk_clipboard::read_clipboard)
        .await
        .map_err(|e| format!("clipboard read join: {e}"))?
        .ok_or_else(|| "本机剪贴板为空或暂无可同步的文字/图片".to_string())?;

    let mut sent_via_core = false;
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        let core_clip = state.meta.lock().ok().and_then(|g| {
            g.as_ref()
                .and_then(|m| m.core.as_ref().and_then(|c| c.clipboard.clone()))
        });
        if let Some(clip) = core_clip {
            clip.push_explicit(&payload).await?;
            sent_via_core = true;
        }
    }

    if !sent_via_core {
        let (eff_ip, eff_sport) =
            resolve_sidecar_endpoint(&state, &ip, &ip, sidecar_port, 37989).await?;
        sidecar_client::push_clipboard_payload(&eff_ip, eff_sport, &payload).await?;
    }

    if sidecar_client::record_clip_history(&state.clip_history, "local->remote", &payload) {
        let _ = app.emit("fastdesk-clipboard-updated", ());
    }
    Ok(())
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url.trim()).map_err(|_| "无效的链接地址".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("仅支持打开 http/https 地址".into());
    }
    let safe_url = parsed.to_string();
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&safe_url)
            .spawn()
            .map_err(|e| format!("打开浏览器失败: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("powershell.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .env("FD_EXT_URL", &safe_url)
            .args(["-NoProfile", "-Command", "Start-Process -FilePath $env:FD_EXT_URL"])
            .spawn()
            .map_err(|e| format!("打开浏览器失败: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = safe_url;
        Err("Desktop only".into())
    }
}

#[derive(Serialize)]
struct DesktopStreamTelemetry {
    #[serde(flatten)]
    stream: StreamTelemetry,
    decode_queue_frames: Option<usize>,
}

#[tauri::command]
fn get_stream_telemetry(state: State<'_, AppState>) -> DesktopStreamTelemetry {
    let (auto_switch, ws_pref_codec, ws_chroma_profile, ws_full_range, ws_fec, ws_vfr) = state
        .workspace_cfg
        .lock()
        .map(|c| {
            (
                c.auto_switch_better_route,
                c.preferred_codec.clone(),
                c.chroma_profile.clone(),
                c.color_full_range,
                c.fec_group_size,
                c.vfr_enabled,
            )
        })
        .unwrap_or((false, "auto".into(), "auto".into(), true, 4, false));
    let host_muted = state.host_muted.lock().map(|g| *g).unwrap_or(false);
    let auto_lock = state
        .auto_lock_on_disconnect
        .lock()
        .map(|g| *g)
        .unwrap_or(false);
    let hide_local_cursor_override = state
        .hide_local_cursor
        .lock()
        .map(|g| *g)
        .unwrap_or(None);
    let (
        host_os_opt,
        cfg_bitrate_opt,
        supports_vd,
        supports_priv,
        disp_mode,
        eng_name,
        displays,
        active_display_id,
        active_pref_codec,
        active_chroma_profile,
        active_full_range,
        active_fec,
        active_vfr,
        nack_recovered,
        idr_count,
        decode_queue_frames,
    ) = state
        .meta
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|m| {
                let is_win = m.current_config.host_os == OsKind::Windows;
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                let queue_frames = m.core.as_ref().and_then(|c| c.decode_queue_frames());
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                let queue_frames: Option<usize> = None;
                #[cfg(any(target_os = "macos", target_os = "windows"))]
                let (svd, spriv, eng, disps, act_id, spec_full_range, spec_vfr, nack_rec, idr_cnt) =
                    if let Some(ref c) = m.core {
                        let caps = &c.client.server_hello.capabilities;
                        let dlist = c.displays.lock().map(|v| v.clone()).unwrap_or_default();
                        let aid = c
                            .active_display_id
                            .lock()
                            .map(|v| v.clone())
                            .unwrap_or_default();
                        let (sfr, svfr) = c
                            .spec
                            .lock()
                            .map(|s| (s.color_full_range, s.vfr_enabled))
                            .unwrap_or((
                                m.current_config.color_full_range,
                                m.current_config.vfr_enabled,
                            ));
                        let (n_rec, i_cnt) = c.client.smoothness_stats();
                        (
                            caps.supports_virtual_display,
                            caps.supports_privacy_screen,
                            "core".to_string(),
                            dlist,
                            aid,
                            sfr,
                            svfr,
                            n_rec,
                            i_cnt,
                        )
                    } else {
                        (
                            is_win,
                            is_win,
                            "apollo".to_string(),
                            Vec::new(),
                            String::new(),
                            m.current_config.color_full_range,
                            m.current_config.vfr_enabled,
                            0u64,
                            0u64,
                        )
                    };
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                let (svd, spriv, eng, disps, act_id, spec_full_range, spec_vfr, nack_rec, idr_cnt) = (
                    is_win,
                    is_win,
                    "apollo".to_string(),
                    Vec::new(),
                    String::new(),
                    m.current_config.color_full_range,
                    m.current_config.vfr_enabled,
                    0u64,
                    0u64,
                );
                (
                    Some(m.current_config.host_os),
                    Some(m.current_config.bitrate_kbps),
                    svd,
                    spriv,
                    m.current_config.display_mode,
                    eng,
                    disps,
                    act_id,
                    m.current_config.preferred_codec.clone(),
                    m.current_config.chroma_profile.clone(),
                    spec_full_range,
                    m.current_config.fec_group_size,
                    spec_vfr,
                    nack_rec,
                    idr_cnt,
                    queue_frames,
                )
            })
        })
        .unwrap_or((
            None,
            None,
            false,
            false,
            DisplayMode::SuperScreen,
            String::new(),
            Vec::new(),
            String::new(),
            ws_pref_codec.clone(),
            ws_chroma_profile.clone(),
            ws_full_range,
            ws_fec,
            ws_vfr,
            0,
            0,
            None,
        ));
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let open_aux_display_ids: Vec<String> = state
        .aux_windows
        .lock()
        .ok()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        if let Ok(slot) = state.stream.lock() {
            if let Some(handle) = slot.as_ref() {
                let mut tel = handle.telemetry();
                tel.auto_switch_better_route = auto_switch;
                tel.host_muted = host_muted;
                tel.auto_lock_on_disconnect = auto_lock;
                tel.host_os = host_os_opt;
                tel.configured_bitrate_kbps = cfg_bitrate_opt;
                tel.supports_virtual_display = supports_vd;
                tel.supports_privacy_screen = supports_priv;
                tel.display_mode = disp_mode;
                tel.virtual_display = disp_mode.uses_virtual_display();
                tel.privacy_screen = disp_mode.hides_physical_displays();
                tel.displays = displays;
                tel.active_display_id = active_display_id;
                tel.open_aux_display_ids = open_aux_display_ids;
                tel.preferred_codec = active_pref_codec;
                tel.chroma_profile = active_chroma_profile;
                tel.color_full_range = active_full_range;
                tel.fec_group_size = active_fec;
                tel.vfr_enabled = active_vfr;
                tel.nack_recovered = nack_recovered;
                tel.idr_count = idr_count;
                if let Some(h) = hide_local_cursor_override {
                    tel.hide_local_cursor = h;
                }
                if !eng_name.is_empty() {
                    tel.stream_engine = eng_name;
                }
                return DesktopStreamTelemetry {
                    stream: tel,
                    decode_queue_frames,
                };
            }
        }
    }
    let stream = StreamTelemetry {
        active: false,
        host_name: String::new(),
        chroma: "HEVC 10-bit 4:4:4".into(),
        show_hud: true,
        mouse_mode: format!("{:?}", MouseMode::FreeAbsolute),
        keymap_mode: format!("{:?}", KeymapMode::OfficeSmart),
        scale_mode: "fit".into(),
        auto_switch_better_route: auto_switch,
        host_muted,
        auto_lock_on_disconnect: auto_lock,
        preferred_codec: ws_pref_codec,
        chroma_profile: ws_chroma_profile,
        color_full_range: ws_full_range,
        fec_group_size: ws_fec,
        vfr_enabled: ws_vfr,
        ..Default::default()
    };
    DesktopStreamTelemetry {
        stream,
        decode_queue_frames: None,
    }
}

#[tauri::command]
fn local_os() -> OsKind {
    #[cfg(target_os = "macos")]
    {
        OsKind::MacOS
    }
    #[cfg(target_os = "windows")]
    {
        OsKind::Windows
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        OsKind::Linux
    }
}

#[tauri::command]
fn get_app_version_info() -> Value {
    let (install_kind, target_path, is_installed_app) = updater::detect_install_target();
    json!({
        "version": updater::current_app_version(),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "install_kind": install_kind,
        "install_target": target_path.display().to_string(),
        "is_installed_app": is_installed_app,
        "local_revision": option_env!("FASTDESK_LOCAL_REVISION"),
    })
}

#[tauri::command]
async fn check_app_update() -> Result<updater::AppUpdateInfo, String> {
    updater::check_for_updates_with_version(updater::current_app_version()).await
}

#[tauri::command]
async fn install_app_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if state
        .update_in_progress
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("更新正在进行中，请稍候".into());
    }

    let result: Result<(), String> = async {
        let _ = app.emit(
            "fastdesk-update-progress",
            updater::UpdateProgressEvent {
                phase: "checking".into(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 2.0,
                message: "正在获取最新版本清单...".into(),
            },
        );

        let info =
            updater::check_for_updates_with_version(updater::current_app_version()).await?;
        if info.download_url.trim().is_empty() {
            return Err("当前版本未发布适用于本系统的自动更新包".into());
        }

        #[cfg(target_os = "windows")]
        if let Some(ctrl_tok) = local_sidecar_token_for_control(&state) {
            if sidecar_client::local_sidecar_supports_silent_update().await {
                let _ = app.emit(
                    "fastdesk-update-progress",
                    updater::UpdateProgressEvent {
                        phase: "downloading".into(),
                        downloaded_bytes: 0,
                        total_bytes: info.asset_size,
                        percent: 3.0,
                        message: "已由系统后台服务接管更新（免管理员弹窗）...".into(),
                    },
                );

                teardown_active_session(&app, &state).await;
                let tag = format!("v{}", info.latest_version.trim_start_matches(['v', 'V']));
                sidecar_client::trigger_local_silent_update(
                    &ctrl_tok,
                    Some(&tag),
                    std::process::id(),
                    true,
                )
                .await?;

                let deadline = Instant::now() + Duration::from_secs(240);
                let mut consecutive_poll_errs = 0u32;
                let mut last_phase = String::new();
                loop {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    if Instant::now() >= deadline {
                        return Err("后台静默更新超时，请稍后重试".into());
                    }
                    match sidecar_client::fetch_local_silent_update_status(&ctrl_tok).await {
                        Ok(st) => {
                            consecutive_poll_errs = 0;
                            let phase = st
                                .get("phase")
                                .and_then(|v| v.as_str())
                                .unwrap_or("downloading")
                                .to_string();
                            last_phase = phase.clone();
                            let downloaded = st
                                .get("downloaded_bytes")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            let total = st
                                .get("total_bytes")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(info.asset_size);
                            let percent = st
                                .get("percent")
                                .and_then(|v| v.as_f64())
                                .unwrap_or(0.0);
                            let msg = st
                                .get("message")
                                .and_then(|v| v.as_str())
                                .unwrap_or("后台服务正在更新...")
                                .to_string();

                            if phase == "error" {
                                let err_msg = st
                                    .get("error")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or(&msg)
                                    .to_string();
                                return Err(err_msg);
                            }

                            if phase == "applying" || phase == "restarting" {
                                let _ = app.emit(
                                    "fastdesk-update-progress",
                                    updater::UpdateProgressEvent {
                                        phase: "restarting".into(),
                                        downloaded_bytes: total,
                                        total_bytes: total,
                                        percent: 100.0,
                                        message: "校验通过，后台服务正在静默替换并重启 FastDesk..."
                                            .into(),
                                    },
                                );
                                tokio::time::sleep(Duration::from_millis(240)).await;
                                state.exiting.store(true, Ordering::SeqCst);
                                remove_ui_wake_file();
                                app.exit(0);
                                return Ok(());
                            }

                            let _ = app.emit(
                                "fastdesk-update-progress",
                                updater::UpdateProgressEvent {
                                    phase,
                                    downloaded_bytes: downloaded,
                                    total_bytes: total,
                                    percent,
                                    message: msg,
                                },
                            );
                        }
                        Err(e) => {
                            consecutive_poll_errs += 1;
                            if last_phase == "verifying" && consecutive_poll_errs >= 2 {
                                state.exiting.store(true, Ordering::SeqCst);
                                remove_ui_wake_file();
                                app.exit(0);
                                return Ok(());
                            }
                            if consecutive_poll_errs >= 16 {
                                return Err(e);
                            }
                        }
                    }
                }
            }
        }

        let dl_dir = std::env::temp_dir().join("fastdesk-updates");
        let app_emit = app.clone();
        let pkg_path = updater::download_and_verify_asset(
            &info.download_url,
            &info.asset_name,
            info.asset_size,
            info.asset_sha256.as_deref(),
            &dl_dir,
            move |ev| {
                let _ = app_emit.emit("fastdesk-update-progress", ev);
            },
        )
        .await?;

        let _ = app.emit(
            "fastdesk-update-progress",
            updater::UpdateProgressEvent {
                phase: "installing".into(),
                downloaded_bytes: info.asset_size,
                total_bytes: info.asset_size,
                percent: 100.0,
                message: "校验通过，正在原地替换应用并准备重启...".into(),
            },
        );

        // Cleanly close any active remote desktop session & restore remote host state before restarting
        teardown_active_session(&app, &state).await;

        // Stop managed child sidecar & in-process macOS host cleanly before swapping binaries
        #[cfg(target_os = "macos")]
        {
            if let Ok(mut mh) = state.local_mac_host.lock() {
                let _ = mh.take();
            }
            let core_srv = state.local_mac_core.lock().ok().and_then(|mut g| g.take());
            if let Some(srv) = core_srv {
                srv.set_enabled(false);
                srv.stop_active_session().await;
            }
        }
        if let Ok(mut sc) = state.local_sidecar.lock() {
            if let Some(mut child) = sc.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }

        let (_, target_path, _) = updater::detect_install_target();
        #[cfg(target_os = "macos")]
        updater::stage_and_spawn_macos_update(&pkg_path, &target_path)?;

        #[cfg(target_os = "windows")]
        updater::stage_and_spawn_windows_update(&pkg_path, &info.install_kind, &target_path)?;

        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (&pkg_path, &target_path);
            return Err("当前平台暂不支持自动替换".into());
        }

        let _ = app.emit(
            "fastdesk-update-progress",
            updater::UpdateProgressEvent {
                phase: "restarting".into(),
                downloaded_bytes: info.asset_size,
                total_bytes: info.asset_size,
                percent: 100.0,
                message: "更新已完成，正在重新启动 FastDesk...".into(),
            },
        );

        tokio::time::sleep(Duration::from_millis(240)).await;
        state.exiting.store(true, Ordering::SeqCst);
        remove_ui_wake_file();
        app.exit(0);
        Ok(())
    }
    .await;

    if let Err(ref e) = result {
        let _ = app.emit(
            "fastdesk-update-progress",
            updater::UpdateProgressEvent {
                phase: "error".into(),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 0.0,
                message: e.clone(),
            },
        );
        state.update_in_progress.store(false, Ordering::SeqCst);
    }
    result
}

fn ui_wake_file_path() -> PathBuf {
    workspace_config_path().with_file_name("ui-wake.json")
}

fn remove_ui_wake_file() {
    let _ = fs::remove_file(ui_wake_file_path());
}

fn try_wake_existing_instance(start_bg: bool) -> bool {
    let Ok(raw) = fs::read_to_string(ui_wake_file_path()) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };
    let Some(port) = val.get("port").and_then(|v| v.as_u64()).map(|p| p as u16) else {
        return false;
    };
    let Some(token) = val.get("token").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
        return false;
    };
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(350)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
    let cmd = if start_bg { "PING" } else { "SHOW" };
    if writeln!(stream, "{cmd} {token}").is_err() {
        return false;
    }
    let mut reply = String::new();
    let mut reader = BufReader::new(stream);
    reader.read_line(&mut reply).is_ok() && reply.trim() == "OK"
}

fn bind_single_instance_listener() -> Option<(TcpListener, String)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    let token = generate_hex_secret(16);
    let path = ui_wake_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body = json!({ "port": port, "token": token }).to_string();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(mut f) = fs::File::create(&path) {
            let _ = f.set_permissions(fs::Permissions::from_mode(0o600));
            let _ = f.write_all(body.as_bytes());
        }
    }
    #[cfg(not(unix))]
    {
        let _ = fs::write(&path, body);
    }
    Some((listener, token))
}

fn spawn_single_instance_listener(app: AppHandle, listener: TcpListener, expected_token: String) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            if reader.read_line(&mut line).is_ok() {
                let mut parts = line.trim().splitn(2, ' ');
                let verb = parts.next().unwrap_or("");
                let tok = parts.next().unwrap_or("");
                if tok == expected_token && matches!(verb, "SHOW" | "PING") {
                    if verb == "SHOW" {
                        show_main_window(&app);
                    }
                    let mut sock = reader.into_inner();
                    let _ = writeln!(sock, "OK");
                }
            }
        }
    });
}

const WEBSITE: &str = "https://fastdesk.pages.dev";

fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

fn local_sidecar_token_for_control(state: &AppState) -> Option<String> {
    if let Ok(g) = state.local_sidecar_token.lock() {
        if let Some(ref t) = *g {
            if !t.trim().is_empty() {
                return Some(t.clone());
            }
        }
    }
    let cfg_path = default_sidecar_config_path();
    let raw = fs::read_to_string(cfg_path).ok()?;
    let val = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')).ok()?;
    val.get("trust_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn sync_tray_host_status(state: &AppState, host_enabled: bool) {
    if let Ok(g) = state.tray_status.lock() {
        if let Some(ref item) = *g {
            let text = if host_enabled {
                "后台运行中 · 可被远程连接"
            } else {
                "后台运行中 · 仅主控模式"
            };
            let _ = item.set_text(text);
        }
    }
}

fn sync_tray_autostart(state: &AppState, enabled: bool) {
    if let Ok(g) = state.tray_autostart.lock() {
        if let Some(ref item) = *g {
            let _ = item.set_checked(enabled);
        }
    }
}

async fn quit_app_completely(app: AppHandle) {
    let state = app.state::<AppState>();
    if state
        .exiting
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    // 1. Cleanly close any active outgoing remote session
    teardown_active_session(&app, &state).await;

    // 2. Stop local host engine & P2P acceptor (including FastDeskService's managed engine on Windows!)
    //    Persist pause across reboot if autostart is OFF or host_mode_enabled is OFF.
    let persist_pause = !state
        .workspace_cfg
        .lock()
        .map(|c| c.host_mode_enabled)
        .unwrap_or(true)
        || !is_autostart_enabled();
    if let Some(tok) = local_sidecar_token_for_control(&state) {
        let _ = sidecar_client::set_local_host_active(&tok, false, persist_pause).await;
    }

    // 3. Stop in-process macOS host, managed child sidecar, and P2P endpoint
    #[cfg(target_os = "macos")]
    {
        if let Ok(mut mh) = state.local_mac_host.lock() {
            let _ = mh.take();
        }
        let core_srv = state.local_mac_core.lock().ok().and_then(|mut g| g.take());
        if let Some(srv) = core_srv {
            srv.set_enabled(false);
            srv.stop_active_session().await;
        }
    }
    if let Ok(mut sc) = state.local_sidecar.lock() {
        if let Some(mut child) = sc.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    state.port_forwards.stop_all();
    if let Some(old_rt) = state.p2p.lock().await.take() {
        old_rt.close_all_tunnels().await;
        old_rt.close_incoming_host_conns();
        old_rt.node.endpoint.close().await;
    }
    remove_ui_wake_file();
    app.exit(0);
}

fn main() {
    #[cfg(target_os = "macos")]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--mcp")) {
        if mac_agent::mcp::stdio().is_err() {
            std::process::exit(1);
        }
        return;
    }
    let start_bg = std::env::args().any(|a| a == "--background" || a == "--autostart");
    if try_wake_existing_instance(start_bg) {
        return;
    }
    let wake_listener = bind_single_instance_listener();

    let first_run = !workspace_config_path().exists();
    let initial_ws = load_workspace_config();
    let initial_host_enabled = initial_ws.host_mode_enabled;
    let context = tauri::generate_context!();
    #[cfg(target_os = "windows")]
    let context = {
        // WebView2 must start transparent for the compositor to be visible
        // behind HTML. Keep an opaque CSS surface until the DWM call succeeds.
        let mut context = context;
        if let Some(main) = context.config_mut().app.windows.iter_mut().find(|w| w.label == "main") {
            main.transparent = true;
            main.background_color = None;
        }
        context
    };
    tauri::Builder::default()
        .manage(AppState {
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            stream: Mutex::new(None),
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            aux_windows: Mutex::new(HashMap::new()),
            session_op_lock: tauri::async_runtime::Mutex::new(()),
            meta: Mutex::new(None),
            peer_links: Mutex::new(HashMap::new()),
            peer_catalog: Mutex::new(HashMap::new()),
            workspace_cfg: Mutex::new(initial_ws),
            p2p: tokio::sync::Mutex::new(None),
            theme_mode: Mutex::new(0),
            clip_paused: Arc::new(AtomicBool::new(false)),
            clip_history: Arc::new(Mutex::new(Vec::new())),
            host_muted: Mutex::new(false),
            auto_lock_on_disconnect: Mutex::new(false),
            hide_local_cursor: Mutex::new(None),
            display_filter: Mutex::new((0, 0.65)),
            port_forwards: Default::default(),
            local_sidecar: Mutex::new(None),
            #[cfg(target_os = "macos")]
            local_mac_host: Mutex::new(None),
            #[cfg(target_os = "macos")]
            local_mac_core: Mutex::new(None),
            local_sidecar_token: Mutex::new(None),
            update_in_progress: AtomicBool::new(false),
            exiting: AtomicBool::new(false),
            tray_status: Mutex::new(None),
            tray_autostart: Mutex::new(None),
        })
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            mac_voice::prepare();
            // 1. Native system tray icon (Windows bottom-right notification area / macOS menu bar)
            let autostart_now = is_autostart_enabled();
            let status_txt = if initial_host_enabled {
                "后台运行中 · 可被远程连接"
            } else {
                "后台运行中 · 仅主控模式"
            };
            let item_show = MenuItem::with_id(app, "tray_show", "打开 FastDesk 主界面", true, None::<&str>)?;
            let item_site = MenuItem::with_id(app, "tray_site", "打开官网", true, None::<&str>)?;
            let item_status = MenuItem::with_id(app, "tray_status", status_txt, false, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let item_autostart = CheckMenuItem::with_id(
                app,
                "tray_autostart",
                "开机自动启动",
                true,
                autostart_now,
                None::<&str>,
            )?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let item_quit = MenuItem::with_id(app, "tray_quit", "退出 FastDesk", true, None::<&str>)?;
            let tray_menu = Menu::with_items(
                app,
                &[
                    &item_show,
                    &item_status,
                    &sep1,
                    &item_autostart,
                    &item_site,
                    &sep2,
                    &item_quit,
                ],
            )?;

            {
                let st = app.state::<AppState>();
                if let Ok(mut g) = st.tray_status.lock() {
                    *g = Some(item_status);
                };
                if let Ok(mut g) = st.tray_autostart.lock() {
                    *g = Some(item_autostart);
                };
            }

            let mut tray_builder = TrayIconBuilder::with_id("fastdesk-tray")
                .tooltip("FastDesk · 后台运行中")
                .menu(&tray_menu)
                .show_menu_on_left_click(cfg!(target_os = "macos"))
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "tray_show" => show_main_window(app),
                    "tray_site" => {
                        let _ = open_external_url(WEBSITE.into());
                    }
                    "tray_autostart" => {
                        let app_c = app.clone();
                        tauri::async_runtime::spawn(async move {
                            let target = !is_autostart_enabled();
                            if let Ok(Ok(actual)) = tauri::async_runtime::spawn_blocking(move || {
                                apply_autostart_enabled(target)
                            })
                            .await
                            {
                                let st = app_c.state::<AppState>();
                                sync_tray_autostart(&st, actual);
                                let _ = app_c.emit("fastdesk-autostart-changed", actual);
                            }
                        });
                    }
                    "tray_quit" => {
                        let app_c = app.clone();
                        tauri::async_runtime::spawn(quit_app_completely(app_c));
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                    | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } = event
                    {
                        if cfg!(not(target_os = "macos")) {
                            show_main_window(tray.app_handle());
                        }
                    }
                });
            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app)?;

            // 2. Use borderless integrated chrome on Windows for macOS UI parity,
            // apply persisted console zoom factor to the main window (never Orb),
            // then show window on normal launch (stay in tray on --background autostart).
            if let Some(main_win) = app.get_webview_window("main") {
                #[cfg(target_os = "windows")]
                let _ = main_win.set_decorations(false);
                let initial_zoom = app
                    .state::<AppState>()
                    .workspace_cfg
                    .lock()
                    .map(|c| normalize_ui_zoom(c.ui_zoom))
                    .unwrap_or(1.0);
                if (initial_zoom - 1.0).abs() > 0.001 {
                    let _ = main_win.set_zoom(initial_zoom);
                }
            }
            if !start_bg {
                show_main_window(app.handle());
            }

            // 3. Single-instance wake listener so relaunching FastDesk from Start Menu / Desktop restores tray window
            if let Some((listener, tok)) = wake_listener {
                spawn_single_instance_listener(app.handle().clone(), listener, tok);
            }

            // 4. Start P2P runtime, sync local host engine/sidecar config & keep rendezvous warm
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let st = handle.state::<AppState>();
                let cfg_snap = st.workspace_cfg.lock().unwrap().clone();
                let host_enabled = cfg_snap.host_mode_enabled;
                if let Ok(rt) = ensure_p2p_runtime(&st).await {
                    if host_enabled && !cfg_snap.passphrase.trim().is_empty() {
                        let _ = rt.announce_controller_presence(&cfg_snap.device_name).await;
                    }
                }
                if let Some(ctrl_tok) = local_sidecar_token_for_control(&st) {
                    let _ = sidecar_client::set_local_host_active(
                        &ctrl_tok,
                        host_enabled,
                        !host_enabled,
                    )
                    .await;
                    #[cfg(target_os = "windows")]
                    {
                        let _ = sidecar_client::sync_local_p2p_config(&ctrl_tok, &cfg_snap).await;
                    }
                }
                loop {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    if st.exiting.load(Ordering::SeqCst) {
                        break;
                    }
                    let cfg_cur = st.workspace_cfg.lock().unwrap().clone();
                    if cfg_cur.host_mode_enabled && !cfg_cur.passphrase.trim().is_empty() {
                        if let Ok(rt) = ensure_p2p_runtime(&st).await {
                            let _ = rt.announce_controller_presence(&cfg_cur.device_name).await;
                        }
                    }
                }
            });

            let group_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if first_run {
                    let st = group_app.state::<AppState>();
                    let _ = device_group_ui::create_device_group(st).await;
                }
                device_group_ui::watch(group_app).await;
            });
            tauri::async_runtime::spawn(port_forward::watch(app.handle().clone()));
            #[cfg(target_os = "macos")]
            tauri::async_runtime::spawn(mac_agent::listen(app.handle().clone()));
            // 5. Measure every route of every online peer once per second in the background
            spawn_route_latency_monitor(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    let st = window.state::<AppState>();
                    if !st.exiting.load(Ordering::SeqCst) {
                        // Hide to system tray (Windows右下角 / macOS菜单栏) so FastDesk stays
                        // visibly running in background; tray menu "退出 FastDesk" fully stops it.
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_workspace_config,
            device_group_ui::device_group_status,
            device_group_ui::create_device_group,
            device_group_ui::device_group_action,
            device_group_ui::join_device_group,
            device_group_ui::device_group_recovery,
            save_workspace_config,
            save_peer_unlock_secret,
            unlock_remote_desktop,
            generate_workspace_passphrase,
            assess_passphrase,
            get_workspace_qr,
            device_group_ui::pair_link_version,
            device_group_ui::temporary_share,
            import_workspace_qr,
            import_relay_uri,
            export_relay_uri,
            list_relay_servers,
            add_relay_server,
            remove_relay_server,
            set_relay_server_enabled,
            set_relay_selection,
            get_local_host_status,
            set_autostart_enabled,
            restart_local_host_service,
            remove_known_peer,
            remove_device,
            restore_hidden_devices,
            relaunch_app,
            open_system_permission,
            verify_server_invite,
            get_p2p_status,
            discover_devices,
            set_peer_alias,
            set_peer_route_preference,
            set_auto_switch_better_route,
            probe_peer_routes,
            get_active_session_routes,
            switch_active_route,
            reconnect_active_stream,
            check_host_status,
            probe_device_rtt,
            generate_pair_pin,
            reset_peer_pinned_cert,
            pair_host,
            set_app_theme,
            set_app_accent,
            set_app_surface,
            set_app_language,
            set_app_zoom,
            get_screen_resolution,
            get_network_status,
            fetch_host_preview,
            open_stream_window,
            reconfigure_stream,
            switch_remote_display,
            set_remote_display_enabled,
            open_aux_display_window,
            close_aux_display_window,
            close_stream_window,
            set_orb_expanded,
            set_orb_glass,
            set_windows_glass,
            set_console_glass,
            toggle_fullscreen,
            set_topbar_dragging,
            move_stream_window,
            control_voice,
            windows_text_paste,
            control_local_agent,
            agent_access,
            agent_attempt_ended,
            set_topbar_hover,
            set_hud_prefs,
            set_display_filter,
            update_stream_options,
            update_window_options,
            send_special_combo,
            send_host_system_action,
            capture_remote_screenshot,
            get_remote_display_scale,
            set_remote_display_scale,
            set_host_display_scale,
            list_remote_files,
            upload_local_file,
            upload_file_bytes,
            download_remote_file,
            open_remote_terminal,
            wake_peer_device,
            get_clipboard_history,
            set_clipboard_paused,
            push_clipboard_item,
            copy_clipboard_history_item,
            clear_clipboard_history,
            sync_local_clipboard_now,
            port_forward::list_port_forwards,
            port_forward::save_port_forward,
            port_forward::save_forward_access,
            port_forward::delete_port_forward,
            port_forward::start_port_forward,
            port_forward::stop_port_forward,
            port_forward::suggest_local_port,
            port_forward::scan_remote_ports,
            open_external_url,
            get_stream_telemetry,
            local_os,
            get_app_version_info,
            check_app_update,
            install_app_update,
        ])
        .build(context)
        .expect("error while building FastDesk")
        .run(|app_handle, event| match event {
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } => {
                if !has_visible_windows {
                    show_main_window(app_handle);
                }
            }
            tauri::RunEvent::ExitRequested { api, .. } => {
                let st = app_handle.state::<AppState>();
                if !st.exiting.load(Ordering::SeqCst) {
                    api.prevent_exit();
                    let app_c = app_handle.clone();
                    tauri::async_runtime::spawn(quit_app_completely(app_c));
                }
            }
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_peer(id: &str, name: &str, endpoint_id: Option<&str>, is_self: bool) -> PeerDevice {
        PeerDevice {
            id: id.into(),
            name: name.into(),
            os: OsKind::Windows,
            ip: "100.64.0.10".into(),
            media_port: 37989,
            sidecar_port: 27995,
            online: true,
            is_self,
            host_ready: true,
            codec_summary: String::new(),
            transport_kind: "P2P".into(),
            link_mode: "direct".into(),
            relay_region: String::new(),
            rtt_ms: Some(4),
            endpoint_id: endpoint_id.map(ToString::to_string),
            direct_addrs: vec![],
            relay_url: None,
            ssh_user: None,
            routes: vec![],
            preferred_route: RouteKind::Auto,
            preferred_relay_url: None,
            mac_addrs: vec![],
        }
    }

    #[test]
    fn old_discovery_and_probe_results_follow_latest_route_choice() {
        let mut dev = mk_peer("peer", "Studio", None, false);
        let mut cfg = WorkspaceConfig::default();
        cfg.peer_route_prefs
            .insert("studio".into(), RouteKind::P2pRelay);
        cfg.peer_relay_prefs
            .insert("studio".into(), "https://relay.example".into());
        sync_route_preference(&mut dev, &cfg, "studio");
        assert_eq!(dev.preferred_route, RouteKind::P2pRelay);
        assert!(dev.preferred_relay_url.is_some());
        cfg.peer_route_prefs.clear();
        sync_route_preference(&mut dev, &cfg, "studio");
        assert_eq!(dev.preferred_route, RouteKind::Auto);
        assert_eq!(dev.preferred_relay_url, None);
        cfg.peer_route_prefs
            .insert("studio".into(), RouteKind::P2pDirect);
        sync_route_preference(&mut dev, &cfg, "studio");
        assert_eq!(dev.preferred_route, RouteKind::P2pDirect);
        assert_eq!(dev.preferred_relay_url, None);
    }

    #[test]
    fn hidden_peer_matching_never_hides_self_and_matches_case_insensitively() {
        let hidden = HiddenPeer {
            id: "dev-abc".into(),
            name: "Studio-PC".into(),
            endpoint_id: Some("ep-12345".into()),
        };
        assert!(!matches_hidden_peer(
            &mk_peer("dev-abc", "Studio-PC", Some("ep-12345"), true),
            &hidden
        ));
        assert!(matches_hidden_peer(
            &mk_peer("other", "other", Some("EP-12345"), false),
            &hidden
        ));
        assert!(matches_hidden_peer(
            &mk_peer("DEV-ABC", "renamed", None, false),
            &hidden
        ));
        assert!(matches_hidden_peer(
            &mk_peer("tailscale-1", "studio-pc", None, false),
            &hidden
        ));
        assert!(!matches_hidden_peer(
            &mk_peer("tailscale-2", "Office-Mac", Some("ep-99999"), false),
            &hidden
        ));
    }

    #[test]
    fn cap_aspect_even_scales_5k_6k_and_portrait_without_distortion() {
        assert_eq!(cap_aspect_even(5120, 2880, 3840, 2400), (3840, 2160));
        assert_eq!(cap_aspect_even(6016, 3384, 3840, 2400), (3840, 2160));
        assert_eq!(cap_aspect_even(5120, 2880, 2560, 1600), (2560, 1440));
        assert_eq!(cap_aspect_even(2160, 3840, 3840, 2400), (1350, 2400));
        assert_eq!(cap_aspect_even(2560, 1440, 3840, 2400), (2560, 1440));
    }

    #[test]
    fn peer_display_name_prefers_endpoint_alias_then_fallbacks() {
        let mut cfg = WorkspaceConfig::default();
        cfg.peer_aliases
            .insert("ep-xyz".into(), "实验室主工作站".into());
        cfg.peer_aliases.insert("legacy-host".into(), "旧别名".into());

        // EndpointId wins over canonical name
        assert_eq!(
            resolve_peer_display_name(&cfg, Some("EP-XYZ"), Some("id-1"), "legacy-host"),
            "实验室主工作站"
        );
        // Falls back to id or canonical name when endpoint_id has no alias
        assert_eq!(
            resolve_peer_display_name(&cfg, Some("ep-other"), Some("id-2"), "Legacy-Host"),
            "旧别名"
        );
        // Falls back to canonical hostname when no alias matches or alias is blank
        cfg.peer_aliases.insert("blank-ep".into(), "   ".into());
        assert_eq!(
            resolve_peer_display_name(&cfg, Some("blank-ep"), None, "Studio-Mac"),
            "Studio-Mac"
        );
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    #[test]
    fn core_clip_track_syncs_initial_clears_echo_and_retries_unacked() {
        let sha_a = [0xAAu8; 32];
        let sha_b = [0xBBu8; 32];
        let sha_r = [0xCCu8; 32];

        // 1. Pre-connect local clipboard must never be skipped even if seq matches initial seq
        let mut st = CoreClipTrack {
            initial_synced: false,
            last_local_seq: Some(10),
            ..Default::default()
        };
        assert!(!st.can_skip_poll(Some(10)));
        assert!(!st.should_skip_locked(Some(10), true));
        assert!(!st.can_skip_flush(Some(10)));

        // 2. Receiving remote item sets last_written_sha; pressing Cmd+V after local changes must NOT skip
        st.on_remote_written(sha_r, sha_r, Some(11));
        assert!(st.can_skip_flush(Some(11)));
        // Local clipboard changes to seq=12
        assert!(!st.can_skip_flush(Some(12)));
        assert!(!st.should_skip_local_payload(sha_a, true));
        // Previously received item sha_r MUST have been cleared from last_written_sha when sha_a was seen
        assert_eq!(st.last_written_sha, None);

        // 3. Unacked send must retry on Cmd+V flush until ACK arrives
        st.on_local_sent(sha_a, Some(12), false);
        assert!(!st.can_skip_flush(Some(12)));
        assert!(!st.should_skip_locked(Some(12), true));
        assert!(!st.should_skip_local_payload(sha_a, true));

        // 4. Once ACK arrives, same seq skips immediately on Cmd+V
        st.on_local_sent(sha_a, Some(12), true);
        assert!(st.can_skip_flush(Some(12)));
        assert!(st.should_skip_locked(Some(12), true));

        // 5. Re-copying sha_r after diverging to sha_b works cleanly without echo suppression
        st.on_local_sent(sha_b, Some(13), true);
        assert_eq!(st.last_written_sha, None);
        assert!(!st.should_skip_local_payload(sha_r, false));
    }

    #[test]
    fn appearance_and_language_normalizers_enforce_valid_values() {
        assert_eq!(normalize_accent_color("Rose"), "rose");
        assert_eq!(normalize_accent_color("#A1B2C3"), "#a1b2c3");
        assert_eq!(normalize_accent_color("not-a-color"), "blue");

        assert_eq!(normalize_surface_color("Paper"), "paper");
        assert_eq!(normalize_surface_color("  #FAF6EE "), "#faf6ee");
        assert_eq!(normalize_surface_color("#123"), "default");
        assert_eq!(normalize_surface_color("invalid"), "default");

        assert_eq!(normalize_language("en"), "en");
        assert_eq!(normalize_language("en-US"), "en");
        assert_eq!(normalize_language("en_GB"), "en");
        assert_eq!(normalize_language("zh-CN"), "zh-CN");
        assert_eq!(normalize_language(""), "zh-CN");
        assert_eq!(normalize_language("fr"), "zh-CN");

        assert!((normalize_ui_zoom(0.0) - 1.0).abs() < 1e-9);
        assert!((normalize_ui_zoom(f64::NAN) - 1.0).abs() < 1e-9);
        assert!((normalize_ui_zoom(0.5) - 0.8).abs() < 1e-9);
        assert!((normalize_ui_zoom(2.2) - 1.5).abs() < 1e-9);
        assert!((normalize_ui_zoom(1.124) - 1.1).abs() < 1e-9);
        assert!((normalize_ui_zoom(1.251) - 1.25).abs() < 1e-9);
    }

    #[test]
    fn multi_relay_validation_label_and_target_resolution() {
        assert!(validate_relay_http_url("").is_err());
        assert!(validate_relay_http_url("ftp://bad.example.com").is_err());
        assert_eq!(
            validate_relay_http_url("HTTPS://Sh.Example.COM/").unwrap(),
            "https://sh.example.com"
        );

        let mut ws = WorkspaceConfig::default();
        ws.relay_servers.push(RelayServerEntry {
            id: "sh-1".into(),
            label: "上海电信".into(),
            url: "https://sh.example.com".into(),
            region: "上海".into(),
            enabled: true,
            builtin: false,
            invite_code: String::new(),
        });
        assert_eq!(
            relay_route_label_for_cfg(
                &ws,
                RouteKind::P2pRelay,
                "relay",
                Some("https://sh.example.com/"),
                ""
            ),
            "中继 · 上海电信"
        );
        assert_eq!(
            relay_route_label_for_cfg(
                &ws,
                RouteKind::P2pRelay,
                "relay",
                Some(DEFAULT_PUBLIC_RELAY_URL),
                ""
            ),
            "中继 · 深圳 · 阿里云"
        );

        ws.peer_relay_prefs
            .insert("studio-pc".into(), "https://sh.example.com/".into());
        assert_eq!(
            resolve_target_relay_for_peer(&ws, "Studio-PC", None).as_deref(),
            Some("https://sh.example.com")
        );
    }

    #[test]
    fn desktop_core_only_errors_and_default_feature_state() {
        assert!(!cfg!(feature = "legacy-moonlight-fallback"));
        assert!(desktop_core_only_error(true, false, None).contains("临时分享"));
        assert!(desktop_core_only_error(false, false, None).contains("FastDesk Core"));
        assert!(
            desktop_core_only_error(false, true, Some("ALPN protocol unsupported"))
                .contains("升级远端电脑")
        );
        assert!(
            desktop_core_only_error(false, true, Some("timeout"))
                .contains("timeout")
        );
    }
}
