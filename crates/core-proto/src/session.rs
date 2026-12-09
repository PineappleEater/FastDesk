//! Single-QUIC FastDesk Core host & client session engine with <50ms hot path migration.

use crate::control::{
    read_json_frame, write_json_frame, ClientHello, ControlMessage, CoreInputEvent, DesktopState,
    HostCapabilities, ServerHello, StreamSpec,
};
use crate::wire::{
    decode_gop_stream_header, decode_uni_video_frame, encode_audio_datagram,
    encode_gop_stream_frame, encode_uni_video_frame, packetize_video_frame, parse_media_datagram,
    AudioPacket, ParsedMediaDatagram, VideoFrame, VideoFrameMeta, VideoReassembler,
    DEFAULT_MAX_VIDEO_SHARD_PAYLOAD, MAGIC_GOP_VIDEO_STREAM, MAGIC_UNI_VIDEO,
    VIDEO_DGRAM_HEADER_LEN,
};
use crate::CORE_PROTOCOL_VERSION;
use bytes::{Bytes, BytesMut};
use fastdesk_p2p::crypto::{compute_tunnel_hmac, verify_tunnel_hmac};
use fastdesk_proto::{DisplayMode, OsKind, RemoteDisplayInfo};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, Mutex as AsyncMutex};

static SESSION_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_unix_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0)
}

/// Platform-specific encoder session (implemented by `host-mac`, `host-win`, or test doubles).
pub trait CoreEncoderSession: Send + Sync {
    /// Dynamically adjust target encoder bitrate in-place (0 stream restart!).
    fn set_bitrate(&self, bitrate_kbps: u32) -> Result<(), String>;

    /// Request an immediate IDR keyframe (for hot path migration or unrecoverable loss).
    fn force_idr(&self);

    /// Dynamically adjust display mode / virtual display / active monitor without dropping the QUIC session.
    #[allow(clippy::too_many_arguments)]
    fn set_display(
        &self,
        width: u32,
        height: u32,
        fps: u32,
        display_mode: DisplayMode,
        dpi_percent: Option<u32>,
        target_display_id: Option<String>,
    ) -> Result<(u32, u32, u32, DisplayMode, Option<u32>, String, Vec<RemoteDisplayInfo>), String>;

    /// Enable or disable an individual display on the host (never disabling the last active display).
    fn set_display_enabled(
        &self,
        _display_id: &str,
        _enabled: bool,
    ) -> Result<(u32, u32, u32, DisplayMode, Option<u32>, String, Vec<RemoteDisplayInfo>), String> {
        Err("当前主机系统暂不支持开关单个显示器".into())
    }

    /// Currently active remote display ID for this session (e.g. `\\.\DISPLAY1`).
    fn active_display_id(&self) -> String {
        String::new()
    }

    /// Optional session-scoped input handler (returns `true` if handled, e.g. to map absolute mouse
    /// coordinates directly into an auxiliary monitor window's bounding rect without global races).
    fn handle_input(&self, _event: CoreInputEvent) -> bool {
        false
    }

    /// Toggle host privacy screen in-place.
    fn set_privacy_screen(&self, enabled: bool) -> Result<(), String>;

    /// Update variable frame rate (VFR) idle floor.
    fn set_vfr(&self, enabled: bool, min_idle_fps: u8) -> Result<(), String> {
        let _ = (enabled, min_idle_fps);
        Ok(())
    }

    /// Current host desktop state (Normal / LockScreen / UacSecureDesktop / Reattaching).
    fn desktop_state(&self) -> DesktopState {
        DesktopState::Normal
    }

    /// True if a deferred display topology promotion (e.g. lock-screen Super Screen) is waiting for unlock.
    fn has_deferred_display(&self) -> bool {
        false
    }

    /// If the host deferred a Super Screen / Virtual Extended / Privacy topology change while
    /// Windows was locked (to avoid `SetDisplayConfig rc=1610` and Win11 LogonUI freezes),
    /// promote it once the desktop is unlocked and return the new display tuple.
    fn maybe_promote_deferred_display(
        &self,
    ) -> Option<
        Result<
            (
                u32,
                u32,
                u32,
                DisplayMode,
                Option<u32>,
                String,
                Vec<RemoteDisplayInfo>,
            ),
            String,
        >,
    > {
        None
    }

    /// Cleanly stop capture & encoding when the session terminates.
    fn stop(&self);
}

/// Platform-specific media + input backend for `CoreHostServer`.
pub trait CoreMediaBackend: Send + Sync + 'static {
    fn host_name(&self) -> String;
    fn host_os(&self) -> OsKind;
    fn capabilities(&self) -> HostCapabilities;

    /// Enumerate all active physical and virtual displays on the host.
    fn list_displays(&self) -> Vec<RemoteDisplayInfo> {
        Vec::new()
    }

    fn start_session(
        &self,
        spec: StreamSpec,
        sink: CoreFrameSink,
    ) -> Result<(StreamSpec, Box<dyn CoreEncoderSession>), String>;

    fn handle_input(&self, event: CoreInputEvent);

    fn lock_host_screen(&self) {}

    /// Attempt to unlock a locked Windows desktop (Winlogon) BEFORE `start_session` applies display
    /// topology, so Super Screen initializes immediately without a visible post-connect switch.
    /// Returns `Ok(true)` if an unlock was performed, `Ok(false)` if already unlocked / unsupported.
    fn pre_unlock_if_locked(&self, _password: &str) -> Result<bool, String> {
        Ok(false)
    }

    /// Attempt to unlock a locked Windows desktop (Winlogon) using the end-to-end encrypted
    /// credential supplied by the authenticated workspace client. NEVER log `password`.
    fn unlock_host_desktop(&self, _password: &str) -> Result<(), String> {
        Err("当前主机系统暂不支持免密一键解锁".into())
    }
}

/// Thread-safe media sink held by the active encoder.
///
/// The underlying QUIC `Connection` sits behind an `RwLock` so hot path migration swaps
/// transports in <1us without pausing capture or restarting the hardware encoder.
#[derive(Clone)]
pub struct CoreFrameSink {
    inner: Arc<CoreFrameSinkInner>,
}

struct CoreFrameSinkInner {
    conn: RwLock<Connection>,
    conn_gen: AtomicU32,
    rt: tokio::runtime::Handle,
    frame_seq: AtomicU32,
    audio_seq: AtomicU32,
    fec_group_size: AtomicU8,
    awaiting_clean_idr: AtomicBool,
    idr_cb: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    tx_queue: mpsc::Sender<(VideoFrameMeta, Bytes)>,
}

impl CoreFrameSinkInner {
    fn trigger_host_idr_recovery(&self) {
        self.awaiting_clean_idr.store(true, Ordering::Release);
        if let Ok(g) = self.idr_cb.lock() {
            if let Some(cb) = g.as_ref() {
                cb();
            }
        }
    }
}

impl CoreFrameSink {
    pub fn new(conn: Connection, fec_group_size: u8) -> Self {
        let rt = tokio::runtime::Handle::current();
        let (tx_queue, mut rx_queue) = mpsc::channel::<(VideoFrameMeta, Bytes)>(16);
        let inner = Arc::new(CoreFrameSinkInner {
            conn: RwLock::new(conn),
            conn_gen: AtomicU32::new(1),
            rt: rt.clone(),
            frame_seq: AtomicU32::new(1),
            audio_seq: AtomicU32::new(1),
            fec_group_size: AtomicU8::new(fec_group_size),
            awaiting_clean_idr: AtomicBool::new(false),
            idr_cb: Mutex::new(None),
            tx_queue,
        });
        let weak = Arc::downgrade(&inner);
        rt.spawn(async move {
            // Hybrid Adaptive Video Transport (best of both worlds!):
            // 1. DIRECT LAN / Wi-Fi (`!is_relay`): Paced QUIC Datagrams + 25% Stride-Interleaved XOR-FEC
            //    -> survives up to 15-30 consecutive dropped Wi-Fi packets in 0.0ms with ZERO 72ms QUIC PTO HoL stall!
            // 2. RELAY (`is_relay`): Persistent GOP-Framed QUIC Uni-Stream (`MAGIC_GOP_VIDEO_STREAM`)
            //    -> ZERO datagram burst loss over TCP-backed Relay, ZERO 25% FEC bandwidth tax, 100+ FPS!
            let mut active_stream: Option<(u32, SendStream)> = None;
            let mut cached_is_relay = true;
            let mut last_path_check_gen = 0u32;
            let mut frames_since_path_check = 0u32;

            while let Some((meta, payload)) = rx_queue.recv().await {
                let Some(st) = weak.upgrade() else {
                    break;
                };
                if meta.is_keyframe() {
                    st.awaiting_clean_idr.store(false, Ordering::Release);
                } else if st.awaiting_clean_idr.load(Ordering::Acquire) {
                    continue;
                }
                let cur_gen = st.conn_gen.load(Ordering::Acquire);
                let conn = st
                    .conn
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if conn.close_reason().is_some() {
                    if let Some((_, mut old)) = active_stream.take() {
                        let _ = old.reset(0u32.into());
                    }
                    continue;
                }

                // Refresh live Direct vs Relay classification on connection swap or every 24 frames (~200ms)
                if cur_gen != last_path_check_gen || frames_since_path_check >= 24 {
                    cached_is_relay = fastdesk_p2p::tunnel::inspect_connection_path(&conn).is_relay;
                    last_path_check_gen = cur_gen;
                    frames_since_path_check = 0;
                } else {
                    frames_since_path_check += 1;
                }

                // Path A: Direct UDP -> Paced Stride-Interleaved XOR-FEC Datagrams (0ms HoL loss recovery!)
                let max_dgram = conn.max_datagram_size().unwrap_or(0);
                let use_direct_dgram = !cached_is_relay
                    && max_dgram > VIDEO_DGRAM_HEADER_LEN + 256
                    && payload.len() <= 180_000;

                if use_direct_dgram {
                    if let Some((_, mut old)) = active_stream.take() {
                        let _ = old.finish();
                    }
                    let shard_cap = max_dgram
                        .saturating_sub(VIDEO_DGRAM_HEADER_LEN)
                        .min(DEFAULT_MAX_VIDEO_SHARD_PAYLOAD)
                        .max(256);
                    let fec_g = st.fec_group_size.load(Ordering::Relaxed);
                    let eff_fec = fec_g;
                    let dgrams = packetize_video_frame(meta, &payload, shard_cap, eff_fec);
                    let total = dgrams.len();
                    // Bounded 2-half micro-pacing for large frames (>36 shards): cuts instantaneous
                    // Wi-Fi TX ring burst in half while capping total sleep at <=1ms (never eating
                    // the 8.33ms 120Hz frame budget!).
                    let split_at = if total > 36 { total / 2 } else { 0 };
                    let mut all_sent = true;
                    for (i, pkt) in dgrams.into_iter().enumerate() {
                        if conn.send_datagram(pkt).is_err() {
                            all_sent = false;
                            break;
                        }
                        if split_at > 0 && (i + 1) == split_at {
                            tokio::time::sleep(Duration::from_millis(1)).await;
                        }
                    }
                    if all_sent {
                        continue;
                    }
                    // Transient PMTU / datagram send error -> fall through seamlessly to reliable stream
                } else if !cached_is_relay && payload.len() > 180_000 {
                    // Giant (>180 KB) direct IDR: deliver reliably in-order via one-shot uni-stream
                    // and await queue handoff before subsequent P-frames.
                    if let Some((_, mut old)) = active_stream.take() {
                        let _ = old.finish();
                    }
                    let framed = encode_uni_video_frame(meta, &payload);
                    let sent_ok = match tokio::time::timeout(Duration::from_millis(250), conn.open_uni()).await {
                        Ok(Ok(mut send)) => {
                            let ok = tokio::time::timeout(Duration::from_millis(400), send.write_all(&framed))
                                .await
                                .map(|r| r.is_ok())
                                .unwrap_or(false);
                            if ok {
                                let _ = send.finish();
                                true
                            } else {
                                let _ = send.reset(1u32.into());
                                false
                            }
                        }
                        _ => false,
                    };
                    if !sent_ok {
                        st.trigger_host_idr_recovery();
                    }
                    continue;
                }

                // Path B: Relay (or datagram fallback) -> Persistent GOP-Framed QUIC Uni-Stream
                let need_new_stream = match active_stream {
                    Some((gen, _)) => gen != cur_gen,
                    None => true,
                };
                if need_new_stream {
                    if let Some((_, mut old)) = active_stream.take() {
                        let _ = old.finish();
                    }
                    match tokio::time::timeout(Duration::from_millis(250), conn.open_uni()).await {
                        Ok(Ok(mut send)) => {
                            if send.write_all(&[MAGIC_GOP_VIDEO_STREAM]).await.is_ok() {
                                active_stream = Some((cur_gen, send));
                            } else {
                                let _ = send.reset(0u32.into());
                                st.trigger_host_idr_recovery();
                                continue;
                            }
                        }
                        _ => {
                            st.trigger_host_idr_recovery();
                            continue;
                        }
                    }
                }

                let framed = encode_gop_stream_frame(meta, &payload);
                let timeout_ms = if meta.is_keyframe() { 450 } else { 180 };
                let write_ok = if let Some((_, ref mut send)) = active_stream {
                    tokio::time::timeout(Duration::from_millis(timeout_ms), send.write_all(&framed))
                        .await
                        .map(|r| r.is_ok())
                        .unwrap_or(false)
                } else {
                    false
                };
                if !write_ok {
                    if let Some((_, mut bad)) = active_stream.take() {
                        let _ = bad.reset(1u32.into());
                    }
                    st.trigger_host_idr_recovery();
                }
            }
            if let Some((_, mut s)) = active_stream.take() {
                let _ = s.finish();
            }
        });
        Self { inner }
    }

    pub fn set_idr_callback(&self, cb: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut g) = self.inner.idr_cb.lock() {
            *g = Some(cb);
        }
    }

    /// Atomically swap the active QUIC connection for <50ms hot path migration.
    /// Marks `awaiting_clean_idr` so stale pre-switch P-frames are skipped and the new
    /// path's persistent GOP stream opens directly on the freshly forced IDR keyframe.
    pub fn swap_connection(&self, new_conn: Connection) -> Connection {
        let mut g = self.inner.conn.write().unwrap_or_else(|e| e.into_inner());
        let old = std::mem::replace(&mut *g, new_conn);
        self.inner.awaiting_clean_idr.store(true, Ordering::Release);
        self.inner.conn_gen.fetch_add(1, Ordering::Release);
        old
    }

    pub fn set_fec_group_size(&self, group_size: u8) {
        self.inner.fec_group_size.store(group_size, Ordering::Relaxed);
    }

    pub fn next_frame_id(&self) -> u32 {
        self.inner.frame_seq.fetch_add(1, Ordering::Relaxed)
    }

    /// Enqueue an encoded video frame non-blockingly from the hardware encoder callback thread.
    /// Never stalls DXGI/NVENC/VideoToolbox capture while QUIC packetization & pacing run on Tokio.
    pub fn send_video_frame(&self, mut meta: VideoFrameMeta, payload: &[u8]) -> Result<(), String> {
        if meta.frame_id == 0 {
            meta.frame_id = self.next_frame_id();
        }
        let closed = self
            .inner
            .conn
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .close_reason()
            .is_some();
        if closed {
            return Err("connection closed".into());
        }
        let bytes = Bytes::copy_from_slice(payload);
        match self.inner.tx_queue.try_send((meta, bytes)) {
            Ok(()) => Ok(()),
            Err(tokio::sync::mpsc::error::TrySendError::Full((m, b))) => {
                if m.is_keyframe() {
                    let tx = self.inner.tx_queue.clone();
                    self.inner.rt.spawn(async move {
                        let _ = tx.send((m, b)).await;
                    });
                } else {
                    self.inner.trigger_host_idr_recovery();
                }
                Ok(())
            }
            Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) => {
                Err("video sender task closed".into())
            }
        }
    }

    pub fn take_idr_recovery_needed(&self) -> bool {
        self.inner.awaiting_clean_idr.load(Ordering::Acquire)
    }

    pub fn send_audio_packet(
        &self,
        sample_rate: u32,
        capture_ts_us: u32,
        opus_payload: Bytes,
    ) -> Result<(), String> {
        let conn = self
            .inner
            .conn
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if conn.close_reason().is_some() {
            return Err("connection closed".into());
        }
        let seq = (self.inner.audio_seq.fetch_add(1, Ordering::Relaxed) & 0xFFFF) as u16;
        let pkt = AudioPacket {
            seq,
            sample_rate,
            capture_ts_us,
            opus_payload,
        };
        let raw = encode_audio_datagram(&pkt);
        let _ = conn.send_datagram(raw);
        Ok(())
    }
}

#[derive(Clone)]
pub struct CoreHostConfig {
    pub auth_key: [u8; 32],
    pub allowed_clients: Option<HashSet<String>>,
}

struct ActiveHostSession {
    session_id: u64,
    client_ep_id: String,
    spec: StreamSpec,
    sink: CoreFrameSink,
    encoder: Arc<Box<dyn CoreEncoderSession>>,
    ctrl_send: Arc<AsyncMutex<SendStream>>,
}

/// Native FastDesk Core host session manager.
///
/// Accepts `CORE_ALPN` connections on an `iroh::Endpoint`, validates 1-RTT workspace HMAC,
/// runs the active `CoreMediaBackend`, and supports zero-restart hot path migration whenever
/// the authenticated client reconnects with its existing `resume_session_id`.
pub struct CoreHostServer<B: CoreMediaBackend> {
    backend: Arc<B>,
    cfg: Arc<RwLock<CoreHostConfig>>,
    enabled: AtomicBool,
    active: Arc<AsyncMutex<Option<ActiveHostSession>>>,
    /// Independent auxiliary monitor sessions for simultaneous multi-window multi-monitor viewing.
    aux_sessions: Arc<AsyncMutex<HashMap<u64, ActiveHostSession>>>,
}

impl<B: CoreMediaBackend> CoreHostServer<B> {
    pub fn new(backend: Arc<B>, cfg: CoreHostConfig) -> Arc<Self> {
        Arc::new(Self {
            backend,
            cfg: Arc::new(RwLock::new(cfg)),
            enabled: AtomicBool::new(true),
            active: Arc::new(AsyncMutex::new(None)),
            aux_sessions: Arc::new(AsyncMutex::new(HashMap::new())),
        })
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    pub fn update_config(&self, next: CoreHostConfig) {
        if let Ok(mut g) = self.cfg.write() {
            *g = next;
        }
    }

    pub async fn stop_active_session(&self) {
        {
            let mut aux = self.aux_sessions.lock().await;
            for (_, sess) in aux.drain() {
                sess.encoder.stop();
            }
        }
        let mut g = self.active.lock().await;
        if let Some(sess) = g.take() {
            sess.encoder.stop();
        }
    }

    /// Handle a single accepted `iroh` QUIC connection whose ALPN is `CORE_ALPN`.
    pub async fn handle_connection(self: Arc<Self>, conn: Connection, host_ep_bytes: [u8; 32]) {
        let remote_ep = conn.remote_id();
        let remote_ep_str = remote_ep.to_string();

        // 1. Accept Stream 0 (Control + 1-RTT Workspace HMAC Auth)
        let Ok(Ok((mut ctrl_send, mut ctrl_recv))) =
            tokio::time::timeout(Duration::from_secs(6), conn.accept_bi()).await
        else {
            conn.close(1u32.into(), b"hello_timeout");
            return;
        };

        let Ok(hello) = tokio::time::timeout(
            Duration::from_secs(5),
            read_json_frame::<_, ClientHello>(&mut ctrl_recv),
        )
        .await
        .unwrap_or_else(|_| Err("hello read timeout".into()))
        else {
            conn.close(2u32.into(), b"bad_hello");
            return;
        };

        if !self.is_enabled() {
            let _ = write_json_frame(
                &mut ctrl_send,
                &ServerHello {
                    accepted: false,
                    reject_reason: "被控主机当前已暂停或关闭远程受控服务".into(),
                    session_id: 0,
                    resumed: false,
                    host_name: self.backend.host_name(),
                    host_os: self.backend.host_os(),
                    capabilities: self.backend.capabilities(),
                    negotiated: hello.requested,
                    displays: Vec::new(),
                    active_display_id: String::new(),
                    pre_unlock_attempted: false,
                    pre_unlock_ok: false,
                    deferred_display_pending: false,
                },
            )
            .await;
            let _ = ctrl_send.finish();
            conn.close(3u32.into(), b"host_paused");
            return;
        }

        let (auth_key, allowed) = {
            let g = self.cfg.read().unwrap_or_else(|e| e.into_inner());
            (g.auth_key, g.allowed_clients.clone())
        };

        if let Some(allowset) = allowed {
            if !allowset.contains(&remote_ep_str) {
                let _ = write_json_frame(
                    &mut ctrl_send,
                    &ServerHello {
                        accepted: false,
                        reject_reason: "设备不在本机信任白名单中".into(),
                        session_id: 0,
                        resumed: false,
                        host_name: self.backend.host_name(),
                        host_os: self.backend.host_os(),
                        capabilities: self.backend.capabilities(),
                        negotiated: hello.requested,
                        displays: Vec::new(),
                        active_display_id: String::new(),
                        pre_unlock_attempted: false,
                        pre_unlock_ok: false,
                        deferred_display_pending: false,
                    },
                )
                .await;
                let _ = ctrl_send.finish();
                conn.close(3u32.into(), b"not_allowlisted");
                return;
            }
        }

        let tag_bytes = hex::decode(hello.hmac_hex.trim()).ok().and_then(|v| {
            let arr: [u8; 32] = v.try_into().ok()?;
            Some(arr)
        });
        let auth_ok = tag_bytes
            .map(|tag| {
                verify_tunnel_hmac(
                    &auth_key,
                    remote_ep.as_bytes(),
                    &host_ep_bytes,
                    hello.timestamp_secs,
                    now_unix_secs(),
                    &tag,
                )
            })
            .unwrap_or(false);
        if !auth_ok || hello.protocol_version != CORE_PROTOCOL_VERSION {
            let _ = write_json_frame(
                &mut ctrl_send,
                &ServerHello {
                    accepted: false,
                    reject_reason: "工作区鉴权失败或协议版本不兼容".into(),
                    session_id: 0,
                    resumed: false,
                    host_name: self.backend.host_name(),
                    host_os: self.backend.host_os(),
                    capabilities: self.backend.capabilities(),
                    negotiated: hello.requested,
                    displays: Vec::new(),
                    active_display_id: String::new(),
                    pre_unlock_attempted: false,
                    pre_unlock_ok: false,
                    deferred_display_pending: false,
                },
            )
            .await;
            let _ = ctrl_send.finish();
            conn.close(4u32.into(), b"auth_rejected");
            return;
        }

        // 2. Establish either an independent auxiliary monitor session (`secondary_display == true`)
        //    or the primary session (with zero-restart hot path migration via `resume_session_id`).
        let is_secondary = hello.requested.secondary_display;
        let (
            session_id,
            resumed,
            negotiated,
            sink,
            encoder,
            ctrl_send_arc,
            prev_conn_to_close,
            pre_unlock_attempted,
            pre_unlock_ok,
        ) = if is_secondary {
            let mut aux_guard = self.aux_sessions.lock().await;
            let sid = SESSION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
            let sink = CoreFrameSink::new(conn.clone(), hello.requested.fec_group_size);
            let backend_st = Arc::clone(&self.backend);
            let req_st = hello.requested.clone();
            let sink_st = sink.clone();
            let start_res = tokio::task::spawn_blocking(move || backend_st.start_session(req_st, sink_st))
                .await
                .unwrap_or_else(|e| Err(format!("start_session join error: {e}")));
            match start_res {
                Ok((neg, enc)) => {
                    let enc_arc = Arc::new(enc);
                    let enc_idr = Arc::clone(&enc_arc);
                    sink.set_idr_callback(Arc::new(move || enc_idr.force_idr()));
                    let ctrl_arc = Arc::new(AsyncMutex::new(ctrl_send));
                    aux_guard.insert(
                        sid,
                        ActiveHostSession {
                            session_id: sid,
                            client_ep_id: remote_ep_str.clone(),
                            spec: neg.clone(),
                            sink: sink.clone(),
                            encoder: Arc::clone(&enc_arc),
                            ctrl_send: Arc::clone(&ctrl_arc),
                        },
                    );
                    (sid, false, neg, sink, enc_arc, ctrl_arc, None, false, false)
                }
                Err(e) => {
                    let _ = write_json_frame(
                        &mut ctrl_send,
                        &ServerHello {
                            accepted: false,
                            reject_reason: e,
                            session_id: 0,
                            resumed: false,
                            host_name: self.backend.host_name(),
                            host_os: self.backend.host_os(),
                            capabilities: self.backend.capabilities(),
                            negotiated: hello.requested,
                            displays: Vec::new(),
                            active_display_id: String::new(),
                            pre_unlock_attempted: false,
                            pre_unlock_ok: false,
                            deferred_display_pending: false,
                        },
                    )
                    .await;
                    let _ = ctrl_send.finish();
                    conn.close(5u32.into(), b"aux_backend_start_failed");
                    return;
                }
            }
        } else {
            let mut active_guard = self.active.lock().await;
            let can_resume = hello.resume_session_id.is_some()
                && active_guard
                    .as_ref()
                    .map(|s| {
                        Some(s.session_id) == hello.resume_session_id
                            && s.client_ep_id == remote_ep_str
                    })
                    .unwrap_or(false);

            if can_resume {
                let sess = active_guard.as_mut().unwrap();
                let old_conn = sess.sink.swap_connection(conn.clone());
                sess.sink.set_fec_group_size(hello.requested.fec_group_size);
                let ctrl_arc = Arc::new(AsyncMutex::new(ctrl_send));
                sess.ctrl_send = Arc::clone(&ctrl_arc);
                // Immediately fire 1 IDR frame on the new path!
                sess.encoder.force_idr();
                (
                    sess.session_id,
                    true,
                    sess.spec.clone(),
                    sess.sink.clone(),
                    Arc::clone(&sess.encoder),
                    ctrl_arc,
                    Some(old_conn),
                    false,
                    false,
                )
            } else {
                // New primary session: cleanly stop any orphaned aux sessions and prior primary first
                {
                    let mut aux = self.aux_sessions.lock().await;
                    for (_, s) in aux.drain() {
                        s.encoder.stop();
                    }
                }
                if let Some(old) = active_guard.take() {
                    old.encoder.stop();
                }
                let sid = SESSION_ID_SEQ.fetch_add(1, Ordering::Relaxed);
                let sink = CoreFrameSink::new(conn.clone(), hello.requested.fec_group_size);
                let backend_st = Arc::clone(&self.backend);
                let req_st = hello.requested.clone();
                let sink_st = sink.clone();
                let pre_unlock_pw = hello.unlock_password.clone().filter(|p| !p.is_empty());
                let start_res = tokio::task::spawn_blocking(move || {
                    let (pre_attempted, pre_ok) = if let Some(ref pw) = pre_unlock_pw {
                        match backend_st.pre_unlock_if_locked(pw) {
                            Ok(true) => (true, true),
                            Ok(false) => (false, false),
                            Err(err) => {
                                eprintln!(
                                    "[FastDesk Core] pre-unlock before start_session failed: {err}"
                                );
                                (true, false)
                            }
                        }
                    } else {
                        (false, false)
                    };
                    backend_st
                        .start_session(req_st, sink_st)
                        .map(|(neg, enc)| (pre_attempted, pre_ok, neg, enc))
                })
                .await
                .unwrap_or_else(|e| Err(format!("start_session join error: {e}")));
                match start_res {
                    Ok((pre_attempted, pre_ok, neg, enc)) => {
                        let enc_arc = Arc::new(enc);
                        let enc_idr = Arc::clone(&enc_arc);
                        sink.set_idr_callback(Arc::new(move || enc_idr.force_idr()));
                        let ctrl_arc = Arc::new(AsyncMutex::new(ctrl_send));
                        *active_guard = Some(ActiveHostSession {
                            session_id: sid,
                            client_ep_id: remote_ep_str.clone(),
                            spec: neg.clone(),
                            sink: sink.clone(),
                            encoder: Arc::clone(&enc_arc),
                            ctrl_send: Arc::clone(&ctrl_arc),
                        });
                        (
                            sid,
                            false,
                            neg,
                            sink,
                            enc_arc,
                            ctrl_arc,
                            None,
                            pre_attempted,
                            pre_ok,
                        )
                    }
                    Err(e) => {
                        let _ = write_json_frame(
                            &mut ctrl_send,
                            &ServerHello {
                                accepted: false,
                                reject_reason: e,
                                session_id: 0,
                                resumed: false,
                                host_name: self.backend.host_name(),
                                host_os: self.backend.host_os(),
                                capabilities: self.backend.capabilities(),
                                negotiated: hello.requested,
                                displays: Vec::new(),
                                active_display_id: String::new(),
                                pre_unlock_attempted: false,
                                pre_unlock_ok: false,
                                deferred_display_pending: false,
                            },
                        )
                        .await;
                        let _ = ctrl_send.finish();
                        conn.close(5u32.into(), b"backend_start_failed");
                        return;
                    }
                }
            }
        };

        // 3. Send ServerHello on the newly established connection
        let displays = self.backend.list_displays();
        let active_display_id = encoder.active_display_id();
        let deferred_display_pending = if is_secondary {
            false
        } else {
            encoder.has_deferred_display()
        };
        let reply = ServerHello {
            accepted: true,
            reject_reason: String::new(),
            session_id,
            resumed,
            host_name: self.backend.host_name(),
            host_os: self.backend.host_os(),
            capabilities: self.backend.capabilities(),
            negotiated,
            displays,
            active_display_id,
            pre_unlock_attempted,
            pre_unlock_ok,
            deferred_display_pending,
        };
        {
            let mut w = ctrl_send_arc.lock().await;
            if write_json_frame(&mut *w, &reply).await.is_err() {
                conn.close(6u32.into(), b"hello_reply_failed");
                return;
            }
        }

        // Close evicted connection asynchronously AFTER ServerHello & IDR are in flight!
        if let Some(old_conn) = prev_conn_to_close {
            tokio::spawn(async move {
                old_conn.close(0u32.into(), b"migrated_to_new_path");
            });
        }

        // 4. Spawn Stream 1 binary input reader for this connection (session-scoped rect mapping!)
        let backend_in = Arc::clone(&self.backend);
        let enc_in = Arc::clone(&encoder);
        let conn_in = conn.clone();
        let input_task = tokio::spawn(async move {
            while let Ok(mut recv_uni) = conn_in.accept_uni().await {
                let backend_c = Arc::clone(&backend_in);
                let enc_c = Arc::clone(&enc_in);
                tokio::spawn(async move {
                    while let Ok(ev) = CoreInputEvent::read_from(&mut recv_uni).await {
                        if !enc_c.handle_input(ev) {
                            backend_c.handle_input(ev);
                        }
                    }
                });
            }
        });

        // 5. Pump Stream 0 live control messages
        let mut disconnect_requested = false;
        let mut lock_on_disconnect = false;
        let promote_busy = Arc::new(AtomicBool::new(false));
        while let Ok(msg) = read_json_frame::<_, ControlMessage>(&mut ctrl_recv).await {
            match msg {
                ControlMessage::SetBitrate { bitrate_kbps } => {
                    if encoder.set_bitrate(bitrate_kbps).is_ok() {
                        let mut w = ctrl_send_arc.lock().await;
                        let _ = write_json_frame(
                            &mut *w,
                            &ControlMessage::BitrateApplied { bitrate_kbps },
                        )
                        .await;
                    }
                }
                ControlMessage::ForceIdr { .. } => {
                    encoder.force_idr();
                }
                ControlMessage::SetDisplay {
                    width,
                    height,
                    fps,
                    virtual_display,
                    dpi_percent,
                    display_mode,
                    target_display_id,
                } => {
                    let eff_mode = display_mode.unwrap_or(if virtual_display {
                        DisplayMode::SuperScreen
                    } else {
                        DisplayMode::Physical
                    });
                    let enc_sd = Arc::clone(&encoder);
                    let sd_res = tokio::task::spawn_blocking(move || {
                        enc_sd.set_display(
                            width,
                            height,
                            fps,
                            eff_mode,
                            dpi_percent,
                            target_display_id,
                        )
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("set_display join error: {e}")));
                    match sd_res {
                        Ok((nw, nh, nfps, nmode, ndpi, active_id, displays)) => {
                            {
                                let mut ag = self.active.lock().await;
                                if let Some(sess) = ag.as_mut().filter(|s| s.session_id == session_id) {
                                    sess.spec.width = nw;
                                    sess.spec.height = nh;
                                    sess.spec.fps = nfps;
                                    sess.spec.display_mode = nmode;
                                    sess.spec.virtual_display = nmode.uses_virtual_display();
                                    sess.spec.privacy_screen = nmode.hides_physical_displays();
                                    sess.spec.dpi_percent = ndpi;
                                    if !active_id.is_empty() {
                                        sess.spec.target_display_id = Some(active_id.clone());
                                    }
                                }
                            }
                            let mut w = ctrl_send_arc.lock().await;
                            let _ = write_json_frame(
                                &mut *w,
                                &ControlMessage::DisplayChanged {
                                    width: nw,
                                    height: nh,
                                    fps: nfps,
                                    virtual_display: nmode.uses_virtual_display(),
                                    display_mode: nmode,
                                    dpi_percent: ndpi,
                                    active_display_id: active_id,
                                    displays,
                                },
                            )
                            .await;
                        }
                        Err(err) => {
                            eprintln!("[FastDesk Core] set_display failed: {err}");
                        }
                    }
                }
                ControlMessage::SetDisplayEnabled {
                    display_id,
                    enabled,
                } => {
                    let enc_se = Arc::clone(&encoder);
                    let did_clone = display_id.clone();
                    let se_res = tokio::task::spawn_blocking(move || {
                        enc_se.set_display_enabled(&did_clone, enabled)
                    })
                    .await
                    .unwrap_or_else(|e| Err(format!("set_display_enabled join error: {e}")));
                    match se_res {
                        Ok((nw, nh, nfps, nmode, ndpi, active_id, displays)) => {
                            {
                                let mut ag = self.active.lock().await;
                                if let Some(sess) = ag.as_mut().filter(|s| s.session_id == session_id) {
                                    sess.spec.width = nw;
                                    sess.spec.height = nh;
                                    sess.spec.fps = nfps;
                                    sess.spec.display_mode = nmode;
                                    sess.spec.virtual_display = nmode.uses_virtual_display();
                                    sess.spec.privacy_screen = nmode.hides_physical_displays();
                                    sess.spec.dpi_percent = ndpi;
                                    if !active_id.is_empty() {
                                        sess.spec.target_display_id = Some(active_id.clone());
                                    }
                                }
                            }
                            let mut w = ctrl_send_arc.lock().await;
                            let _ = write_json_frame(
                                &mut *w,
                                &ControlMessage::DisplayChanged {
                                    width: nw,
                                    height: nh,
                                    fps: nfps,
                                    virtual_display: nmode.uses_virtual_display(),
                                    display_mode: nmode,
                                    dpi_percent: ndpi,
                                    active_display_id: active_id,
                                    displays,
                                },
                            )
                            .await;
                        }
                        Err(err) => {
                            eprintln!("[FastDesk Core] set_display_enabled({display_id}, {enabled}) failed: {err}");
                            // Still send current DisplayChanged snapshot so client unblocks immediately
                            // and sees the authoritative state instead of waiting for a timeout.
                            let cur_spec = {
                                let ag = self.active.lock().await;
                                ag.as_ref()
                                    .filter(|s| s.session_id == session_id)
                                    .map(|s| s.spec.clone())
                            };
                            let displays = self.backend.list_displays();
                            let active_id = encoder.active_display_id();
                            if let Some(sp) = cur_spec {
                                let mut w = ctrl_send_arc.lock().await;
                                let _ = write_json_frame(
                                    &mut *w,
                                    &ControlMessage::DisplayChanged {
                                        width: sp.width,
                                        height: sp.height,
                                        fps: sp.fps,
                                        virtual_display: sp.display_mode.uses_virtual_display(),
                                        display_mode: sp.display_mode,
                                        dpi_percent: sp.dpi_percent,
                                        active_display_id: active_id,
                                        displays,
                                    },
                                )
                                .await;
                            }
                        }
                    }
                }
                ControlMessage::SetPrivacyScreen { enabled } => {
                    let _ = encoder.set_privacy_screen(enabled);
                }
                ControlMessage::SetVfr {
                    enabled,
                    min_idle_fps,
                } => {
                    let _ = encoder.set_vfr(enabled, min_idle_fps);
                }
                ControlMessage::SetFec { group_size } => {
                    sink.set_fec_group_size(group_size);
                }
                ControlMessage::Ping { seq, client_ts_us } => {
                    let mut w = ctrl_send_arc.lock().await;
                    let _ = write_json_frame(
                        &mut *w,
                        &ControlMessage::Pong {
                            seq,
                            client_ts_us,
                            host_ts_us: now_unix_us(),
                        },
                    )
                    .await;
                    let ds = encoder.desktop_state();
                    let _ = write_json_frame(
                        &mut *w,
                        &ControlMessage::EncoderStats {
                            actual_bitrate_kbps: 0,
                            actual_fps_x10: 0,
                            encode_ms_x10: 0,
                            width: 0,
                            height: 0,
                            desktop_state: ds,
                        },
                    )
                    .await;
                    drop(w);
                    // If user unlocked manually (or auto-unlock just completed), promote any deferred
                    // Super Screen / Virtual Extended topology cleanly on the unlocked Default desktop.
                    if ds == DesktopState::Normal
                        && !is_secondary
                        && promote_busy
                            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                            .is_ok()
                    {
                        let enc_p = Arc::clone(&encoder);
                        let ctrl_p = Arc::clone(&ctrl_send_arc);
                        let active_p = Arc::clone(&self.active);
                        let busy_p = Arc::clone(&promote_busy);
                        tokio::spawn(async move {
                            let res_opt = tokio::task::spawn_blocking(move || {
                                enc_p.maybe_promote_deferred_display()
                            })
                            .await
                            .ok()
                            .flatten();
                            if let Some(Ok((nw, nh, nfps, nmode, ndpi, active_id, displays))) =
                                res_opt
                            {
                                {
                                    let mut ag = active_p.lock().await;
                                    if let Some(sess) =
                                        ag.as_mut().filter(|s| s.session_id == session_id)
                                    {
                                        sess.spec.width = nw;
                                        sess.spec.height = nh;
                                        sess.spec.fps = nfps;
                                        sess.spec.display_mode = nmode;
                                        sess.spec.virtual_display = nmode.uses_virtual_display();
                                        sess.spec.privacy_screen =
                                            nmode.hides_physical_displays();
                                        sess.spec.dpi_percent = ndpi;
                                        if !active_id.is_empty() {
                                            sess.spec.target_display_id = Some(active_id.clone());
                                        }
                                    }
                                }
                                let mut w = ctrl_p.lock().await;
                                let _ = write_json_frame(
                                    &mut *w,
                                    &ControlMessage::DisplayChanged {
                                        width: nw,
                                        height: nh,
                                        fps: nfps,
                                        virtual_display: nmode.uses_virtual_display(),
                                        display_mode: nmode,
                                        dpi_percent: ndpi,
                                        active_display_id: active_id,
                                        displays,
                                    },
                                )
                                .await;
                            }
                            busy_p.store(false, Ordering::Release);
                        });
                    }
                }
                ControlMessage::Disconnect { lock_host } => {
                    disconnect_requested = true;
                    lock_on_disconnect = lock_host;
                    break;
                }
                ControlMessage::UnlockDesktop { password } => {
                    let backend_u = Arc::clone(&self.backend);
                    let ctrl_u = Arc::clone(&ctrl_send_arc);
                    let enc_u = Arc::clone(&encoder);
                    let active_u = Arc::clone(&self.active);
                    let busy_u = Arc::clone(&promote_busy);
                    let is_sec_u = is_secondary;
                    tokio::spawn(async move {
                        let res = tokio::task::spawn_blocking(move || {
                            backend_u.unlock_host_desktop(&password)
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("unlock task failed: {e}")));
                        let (ok, message) = match res {
                            Ok(()) => {
                                enc_u.force_idr();
                                (true, "已解锁远端桌面".to_string())
                            }
                            Err(e) => (false, e),
                        };
                        {
                            let mut w = ctrl_u.lock().await;
                            let _ = write_json_frame(
                                &mut *w,
                                &ControlMessage::UnlockResult { ok, message },
                            )
                            .await;
                        }
                        if ok
                            && !is_sec_u
                            && busy_u
                                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                                .is_ok()
                        {
                            // Allow unlocked Default desktop DWM 120ms to settle before promoting Super Screen
                            tokio::time::sleep(Duration::from_millis(120)).await;
                            let enc_p = Arc::clone(&enc_u);
                            let res_opt = tokio::task::spawn_blocking(move || {
                                enc_p.maybe_promote_deferred_display()
                            })
                            .await
                            .ok()
                            .flatten();
                            if let Some(Ok((nw, nh, nfps, nmode, ndpi, active_id, displays))) =
                                res_opt
                            {
                                {
                                    let mut ag = active_u.lock().await;
                                    if let Some(sess) =
                                        ag.as_mut().filter(|s| s.session_id == session_id)
                                    {
                                        sess.spec.width = nw;
                                        sess.spec.height = nh;
                                        sess.spec.fps = nfps;
                                        sess.spec.display_mode = nmode;
                                        sess.spec.virtual_display = nmode.uses_virtual_display();
                                        sess.spec.privacy_screen =
                                            nmode.hides_physical_displays();
                                        sess.spec.dpi_percent = ndpi;
                                        if !active_id.is_empty() {
                                            sess.spec.target_display_id = Some(active_id.clone());
                                        }
                                    }
                                }
                                let mut w = ctrl_u.lock().await;
                                let _ = write_json_frame(
                                    &mut *w,
                                    &ControlMessage::DisplayChanged {
                                        width: nw,
                                        height: nh,
                                        fps: nfps,
                                        virtual_display: nmode.uses_virtual_display(),
                                        display_mode: nmode,
                                        dpi_percent: ndpi,
                                        active_display_id: active_id,
                                        displays,
                                    },
                                )
                                .await;
                            }
                            busy_u.store(false, Ordering::Release);
                        }
                    });
                }
                ControlMessage::ClientTelemetry { .. }
                | ControlMessage::Pong { .. }
                | ControlMessage::UnlockResult { .. }
                | ControlMessage::BitrateApplied { .. }
                | ControlMessage::DisplayChanged { .. }
                | ControlMessage::DisplayList { .. }
                | ControlMessage::EncoderStats { .. } => {}
            }
        }

        input_task.abort();

        if is_secondary {
            let mut aux = self.aux_sessions.lock().await;
            if let Some(sess) = aux.remove(&session_id) {
                sess.encoder.stop();
            }
            conn.close(0u32.into(), b"aux_session_ended");
            return;
        }

        // Only tear down the primary session if this connection was NOT superseded by a hot migration!
        let mut active_guard = self.active.lock().await;
        let still_current = active_guard
            .as_ref()
            .map(|s| s.session_id == session_id && Arc::ptr_eq(&s.ctrl_send, &ctrl_send_arc))
            .unwrap_or(false);
        if still_current {
            // Stop any auxiliary windows belonging to this client BEFORE primary tears down virtual displays
            {
                let mut aux = self.aux_sessions.lock().await;
                let victim_ids: Vec<u64> = aux
                    .iter()
                    .filter(|(_, s)| s.client_ep_id == remote_ep_str)
                    .map(|(k, _)| *k)
                    .collect();
                for vid in victim_ids {
                    if let Some(aux_sess) = aux.remove(&vid) {
                        aux_sess.encoder.stop();
                    }
                }
            }
            if let Some(sess) = active_guard.take() {
                sess.encoder.stop();
                self.backend.handle_input(CoreInputEvent::ResetInput);
                if disconnect_requested && lock_on_disconnect {
                    self.backend.lock_host_screen();
                }
            }
        }
        conn.close(0u32.into(), b"session_ended");
    }
}

/// Client-side native FastDesk Core session with seamless hot path cutover.
pub struct CoreClientSession {
    pub server_hello: ServerHello,
    auth_key: [u8; 32],
    client_ep_bytes: [u8; 32],
    client_name: String,
    client_os: OsKind,
    conn: Arc<RwLock<Connection>>,
    ctrl_send: Arc<AsyncMutex<SendStream>>,
    input_send: Arc<AsyncMutex<SendStream>>,
    reader_tasks: Arc<Mutex<Vec<tokio::task::JoinHandle<()>>>>,
    video_tx: mpsc::Sender<VideoFrame>,
    audio_tx: mpsc::Sender<AudioPacket>,
    control_tx: mpsc::Sender<ControlMessage>,
    reassembler: Arc<Mutex<VideoReassembler>>,
    last_idr_req: Arc<Mutex<Option<Instant>>>,
}

pub struct CoreClientStreams {
    pub video_rx: mpsc::Receiver<VideoFrame>,
    pub audio_rx: mpsc::Receiver<AudioPacket>,
    pub control_rx: mpsc::Receiver<ControlMessage>,
}

impl CoreClientSession {
    pub async fn attach(
        conn: Connection,
        client_ep_bytes: [u8; 32],
        auth_key: [u8; 32],
        client_name: String,
        client_os: OsKind,
        requested: StreamSpec,
    ) -> Result<(Self, CoreClientStreams), String> {
        Self::attach_with_unlock(
            conn,
            client_ep_bytes,
            auth_key,
            client_name,
            client_os,
            requested,
            None,
        )
        .await
    }

    pub async fn attach_with_unlock(
        conn: Connection,
        client_ep_bytes: [u8; 32],
        auth_key: [u8; 32],
        client_name: String,
        client_os: OsKind,
        requested: StreamSpec,
        unlock_password: Option<String>,
    ) -> Result<(Self, CoreClientStreams), String> {
        let (server_hello, ctrl_send, ctrl_recv, input_send) = Self::handshake_on_conn(
            &conn,
            client_ep_bytes,
            &auth_key,
            &client_name,
            client_os,
            None,
            requested,
            unlock_password,
        )
        .await?;

        let (video_tx, video_rx) = mpsc::channel(128);
        let (audio_tx, audio_rx) = mpsc::channel(64);
        let (control_tx, control_rx) = mpsc::channel(64);
        let reassembler = Arc::new(Mutex::new(VideoReassembler::default()));

        let sess = Self {
            server_hello,
            auth_key,
            client_ep_bytes,
            client_name,
            client_os,
            conn: Arc::new(RwLock::new(conn.clone())),
            ctrl_send: Arc::new(AsyncMutex::new(ctrl_send)),
            input_send: Arc::new(AsyncMutex::new(input_send)),
            reader_tasks: Arc::new(Mutex::new(Vec::new())),
            video_tx,
            audio_tx,
            control_tx,
            reassembler,
            last_idr_req: Arc::new(Mutex::new(None)),
        };
        sess.spawn_connection_readers(conn, ctrl_recv);

        Ok((
            sess,
            CoreClientStreams {
                video_rx,
                audio_rx,
                control_rx,
            },
        ))
    }

    #[allow(clippy::too_many_arguments)]
    async fn handshake_on_conn(
        conn: &Connection,
        client_ep_bytes: [u8; 32],
        auth_key: &[u8; 32],
        client_name: &str,
        client_os: OsKind,
        resume_session_id: Option<u64>,
        requested: StreamSpec,
        unlock_password: Option<String>,
    ) -> Result<(ServerHello, SendStream, RecvStream, SendStream), String> {
        let host_ep = conn.remote_id();
        let now = now_unix_secs();
        let hmac_tag = compute_tunnel_hmac(auth_key, &client_ep_bytes, host_ep.as_bytes(), now);
        let has_unlock = unlock_password.as_deref().map(|s| !s.is_empty()).unwrap_or(false);

        let (mut ctrl_send, mut ctrl_recv) = conn
            .open_bi()
            .await
            .map_err(|e| format!("open core control stream: {e}"))?;
        let hello = ClientHello {
            protocol_version: CORE_PROTOCOL_VERSION,
            client_name: client_name.to_string(),
            client_os,
            timestamp_secs: now,
            hmac_hex: hex::encode(hmac_tag),
            resume_session_id,
            requested,
            unlock_password,
        };
        write_json_frame(&mut ctrl_send, &hello).await?;

        let hello_timeout = if has_unlock {
            Duration::from_secs(14)
        } else {
            Duration::from_secs(10)
        };
        let server_hello: ServerHello = tokio::time::timeout(
            hello_timeout,
            read_json_frame(&mut ctrl_recv),
        )
        .await
        .map_err(|_| "Core 握手超时".to_string())??;

        if !server_hello.accepted {
            return Err(if server_hello.reject_reason.is_empty() {
                "远端拒绝 Core 连接".into()
            } else {
                server_hello.reject_reason
            });
        }

        let input_send = conn
            .open_uni()
            .await
            .map_err(|e| format!("open core input stream: {e}"))?;

        Ok((server_hello, ctrl_send, ctrl_recv, input_send))
    }

    fn spawn_connection_readers(&self, conn: Connection, mut ctrl_recv: RecvStream) {
        let ctrl_tx = self.control_tx.clone();
        let t_ctrl = tokio::spawn(async move {
            while let Ok(msg) = read_json_frame::<_, ControlMessage>(&mut ctrl_recv).await {
                if ctrl_tx.send(msg).await.is_err() {
                    break;
                }
            }
        });

        let conn_dg = conn.clone();
        let v_tx = self.video_tx.clone();
        let a_tx = self.audio_tx.clone();
        let reasm_dg = Arc::clone(&self.reassembler);
        let ctrl_send_idr = Arc::clone(&self.ctrl_send);
        let last_idr_dg = Arc::clone(&self.last_idr_req);
        let trigger_idr_nonblocking =
            move |reason: &'static str, ctrl_arc: &Arc<AsyncMutex<SendStream>>, gate: &Arc<Mutex<Option<Instant>>>| {
                let should_send = {
                    let mut g = gate.lock().unwrap_or_else(|e| e.into_inner());
                    let now = Instant::now();
                    if g.map(|prev| now.duration_since(prev) >= Duration::from_millis(65))
                        .unwrap_or(true)
                    {
                        *g = Some(now);
                        true
                    } else {
                        false
                    }
                };
                if should_send {
                    let ctrl_c = Arc::clone(ctrl_arc);
                    tokio::spawn(async move {
                        let mut w = ctrl_c.lock().await;
                        let _ = write_json_frame(
                            &mut *w,
                            &ControlMessage::ForceIdr {
                                reason: reason.into(),
                            },
                        )
                        .await;
                    });
                }
            };
        let t_dg = tokio::spawn(async move {
            while let Ok(raw) = conn_dg.read_datagram().await {
                match parse_media_datagram(raw) {
                    Some(ParsedMediaDatagram::VideoShard { header, payload }) => {
                        let need_idr_reason: Option<&'static str> = {
                            // CRITICAL: hold reassembler lock across v_tx.try_send so datagram and
                            // uni-stream frames enter video_tx in strict monotonic frame_id order!
                            let mut g = reasm_dg.lock().unwrap_or_else(|e| e.into_inner());
                            let ev = g.push_shard(header, payload);
                            let mut reason = if ev.request_idr {
                                Some("unrecoverable_loss")
                            } else {
                                None
                            };
                            for frame in ev.frames {
                                if v_tx.try_send(frame).is_err() {
                                    g.mark_awaiting_keyframe();
                                    reason = Some("client_queue_full");
                                    break;
                                }
                            }
                            reason
                        };
                        if let Some(reason) = need_idr_reason {
                            trigger_idr_nonblocking(reason, &ctrl_send_idr, &last_idr_dg);
                        }
                    }
                    Some(ParsedMediaDatagram::Audio(pkt)) => {
                        let _ = a_tx.try_send(pkt);
                    }
                    None => {}
                }
            }
        });

        let conn_uni = conn;
        let v_tx_uni = self.video_tx.clone();
        let reasm_uni = Arc::clone(&self.reassembler);
        let ctrl_send_uni = Arc::clone(&self.ctrl_send);
        let last_idr_uni = Arc::clone(&self.last_idr_req);
        let t_uni = tokio::spawn(async move {
            while let Ok(mut recv) = conn_uni.accept_uni().await {
                let v_tx_c = v_tx_uni.clone();
                let reasm_c = Arc::clone(&reasm_uni);
                let ctrl_c = Arc::clone(&ctrl_send_uni);
                let idr_gate = Arc::clone(&last_idr_uni);
                tokio::spawn(async move {
                    let mut magic = [0u8; 1];
                    if recv.read_exact(&mut magic).await.is_err() {
                        return;
                    }
                    let push_frame = |frame: VideoFrame| -> Option<&'static str> {
                        let mut g = reasm_c.lock().unwrap_or_else(|e| e.into_inner());
                        let ev = g.push_external_frame(frame);
                        let mut reason = if ev.request_idr {
                            Some("uni_gap_loss")
                        } else {
                            None
                        };
                        for f in ev.frames {
                            if v_tx_c.try_send(f).is_err() {
                                g.mark_awaiting_keyframe();
                                reason = Some("uni_queue_full");
                                break;
                            }
                        }
                        reason
                    };
                    let fire_idr = |reason: &'static str| {
                        let should = {
                            let mut g = idr_gate.lock().unwrap_or_else(|e| e.into_inner());
                            let now = Instant::now();
                            if g.map(|p| now.duration_since(p) >= Duration::from_millis(65))
                                .unwrap_or(true)
                            {
                                *g = Some(now);
                                true
                            } else {
                                false
                            }
                        };
                        if should {
                            let ctrl_inner = Arc::clone(&ctrl_c);
                            tokio::spawn(async move {
                                let mut w = ctrl_inner.lock().await;
                                let _ = write_json_frame(
                                    &mut *w,
                                    &ControlMessage::ForceIdr {
                                        reason: reason.into(),
                                    },
                                )
                                .await;
                            });
                        }
                    };

                    if magic[0] == MAGIC_GOP_VIDEO_STREAM {
                        let mut hdr = [0u8; 16];
                        while recv.read_exact(&mut hdr).await.is_ok() {
                            let Some((meta, len)) = decode_gop_stream_header(&hdr) else {
                                break;
                            };
                            let mut body = vec![0u8; len];
                            if recv.read_exact(&mut body).await.is_err() {
                                break;
                            }
                            let frame = VideoFrame {
                                meta,
                                payload: Bytes::from(body),
                                recovered_via_fec: false,
                            };
                            if let Some(reason) = push_frame(frame) {
                                fire_idr(reason);
                            }
                        }
                    } else if magic[0] == MAGIC_UNI_VIDEO {
                        if let Ok(rest) = recv.read_to_end(8 * 1024 * 1024).await {
                            let mut full = Vec::with_capacity(1 + rest.len());
                            full.push(magic[0]);
                            full.extend_from_slice(&rest);
                            if let Some(frame) = decode_uni_video_frame(Bytes::from(full)) {
                                if let Some(reason) = push_frame(frame) {
                                    fire_idr(reason);
                                }
                            }
                        }
                    }
                });
            }
        });

        if let Ok(mut tasks) = self.reader_tasks.lock() {
            for old in tasks.drain(..) {
                old.abort();
            }
            tasks.push(t_ctrl);
            tasks.push(t_dg);
            tasks.push(t_uni);
        }
    }

    /// Hot-migrate this live session onto a pre-dialed QUIC `new_conn` in <50ms.
    ///
    /// Keeps `video_rx`, `audio_rx`, `control_rx`, and the remote hardware encoder / virtual
    /// display completely intact — ZERO window recreation, ZERO encoder restart.
    pub async fn hot_switch_connection(
        &self,
        new_conn: Connection,
        updated_spec: StreamSpec,
    ) -> Result<ServerHello, String> {
        let (new_hello, new_ctrl_send, new_ctrl_recv, new_input_send) = Self::handshake_on_conn(
            &new_conn,
            self.client_ep_bytes,
            &self.auth_key,
            &self.client_name,
            self.client_os,
            Some(self.server_hello.session_id),
            updated_spec,
            None,
        )
        .await?;

        let old_conn = {
            let mut g = self.conn.write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *g, new_conn.clone())
        };
        *self.ctrl_send.lock().await = new_ctrl_send;
        *self.input_send.lock().await = new_input_send;
        self.spawn_connection_readers(new_conn, new_ctrl_recv);

        tokio::spawn(async move {
            old_conn.close(0u32.into(), b"client_hot_switched");
        });

        Ok(new_hello)
    }

    pub fn current_connection(&self) -> Connection {
        self.conn.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub async fn send_control(&self, msg: ControlMessage) -> Result<(), String> {
        let mut w = self.ctrl_send.lock().await;
        write_json_frame(&mut *w, &msg).await
    }

    pub async fn send_input(&self, event: CoreInputEvent) -> Result<(), String> {
        let mut buf = BytesMut::with_capacity(16);
        event.encode_into(&mut buf);
        let mut w = self.input_send.lock().await;
        w.write_all(&buf)
            .await
            .map_err(|e| format!("send input: {e}"))
    }

    pub async fn send_input_batch(&self, events: &[CoreInputEvent]) -> Result<(), String> {
        if events.is_empty() {
            return Ok(());
        }
        let mut buf = BytesMut::with_capacity(events.len() * 12);
        for ev in events {
            ev.encode_into(&mut buf);
        }
        let mut w = self.input_send.lock().await;
        w.write_all(&buf)
            .await
            .map_err(|e| format!("send input batch: {e}"))
    }

    /// Snapshot and reset recent frame loss in parts-per-million for ABR control.
    pub fn take_loss_ppm(&self) -> u32 {
        self.reassembler
            .lock()
            .map(|mut g| g.take_loss_ppm())
            .unwrap_or(0)
    }

    /// Notify that the local hardware decoder needs a fresh keyframe (rate-limited to avoid IDR storms).
    pub async fn request_idr_throttled(&self, reason: &str) {
        if let Ok(mut g) = self.reassembler.lock() {
            g.mark_awaiting_keyframe();
        }
        let should = {
            let mut g = self.last_idr_req.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            if g.map(|p| now.duration_since(p) >= Duration::from_millis(250))
                .unwrap_or(true)
            {
                *g = Some(now);
                true
            } else {
                false
            }
        };
        if should {
            let _ = self
                .send_control(ControlMessage::ForceIdr {
                    reason: reason.into(),
                })
                .await;
        }
    }

    pub async fn close(&self, lock_host: bool) {
        let _ = self
            .send_control(ControlMessage::Disconnect { lock_host })
            .await;
        if let Ok(mut tasks) = self.reader_tasks.lock() {
            for t in tasks.drain(..) {
                t.abort();
            }
        }
        let conn = self.conn.read().unwrap_or_else(|e| e.into_inner()).clone();
        conn.close(0u32.into(), b"client_closed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{
        VideoCodec, VIDEO_FLAG_BIT_DEPTH_10, VIDEO_FLAG_CHROMA_444, VIDEO_FLAG_FULL_RANGE,
        VIDEO_FLAG_KEYFRAME,
    };
    use fastdesk_p2p::crypto::derive_workspace_keys;
    use iroh::endpoint::presets;
    use iroh::{Endpoint, EndpointAddr};
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;

    struct MockEncoder {
        bitrate: Arc<AtomicU32>,
        idr_count: Arc<AtomicU32>,
        stopped: Arc<AtomicBool>,
        sink: CoreFrameSink,
    }

    impl CoreEncoderSession for MockEncoder {
        fn set_bitrate(&self, bitrate_kbps: u32) -> Result<(), String> {
            self.bitrate.store(bitrate_kbps, Ordering::SeqCst);
            Ok(())
        }
        fn force_idr(&self) {
            self.idr_count.fetch_add(1, Ordering::SeqCst);
            let _ = self.sink.send_video_frame(
                VideoFrameMeta {
                    frame_id: 0,
                    codec: VideoCodec::Hevc,
                    flags: VIDEO_FLAG_KEYFRAME
                        | VIDEO_FLAG_CHROMA_444
                        | VIDEO_FLAG_BIT_DEPTH_10
                        | VIDEO_FLAG_FULL_RANGE,
                    capture_ts_us: 111_222,
                },
                &vec![0xAB; 4_200],
            );
        }
        fn set_display(
            &self,
            w: u32,
            h: u32,
            fps: u32,
            mode: DisplayMode,
            dpi: Option<u32>,
            target_id: Option<String>,
        ) -> Result<(u32, u32, u32, DisplayMode, Option<u32>, String, Vec<RemoteDisplayInfo>), String> {
            Ok((w, h, fps, mode, dpi, target_id.unwrap_or_else(|| "disp-1".into()), Vec::new()))
        }
        fn set_display_enabled(
            &self,
            display_id: &str,
            enabled: bool,
        ) -> Result<(u32, u32, u32, DisplayMode, Option<u32>, String, Vec<RemoteDisplayInfo>), String> {
            if !enabled && display_id == "disp-1" {
                return Err("cannot disable last active display".into());
            }
            Ok((
                2560,
                1600,
                120,
                DisplayMode::Physical,
                None,
                "disp-1".into(),
                vec![
                    RemoteDisplayInfo {
                        id: "disp-1".into(),
                        name: "BOE".into(),
                        width: 2560,
                        height: 1600,
                        fps: 120,
                        left: 0,
                        top: 0,
                        is_primary: true,
                        is_virtual: false,
                        enabled: true,
                    },
                    RemoteDisplayInfo {
                        id: display_id.into(),
                        name: "DELL".into(),
                        width: if enabled { 1920 } else { 0 },
                        height: if enabled { 1080 } else { 0 },
                        fps: if enabled { 60 } else { 0 },
                        left: 0,
                        top: -1080,
                        is_primary: false,
                        is_virtual: false,
                        enabled,
                    },
                ],
            ))
        }
        fn set_privacy_screen(&self, _enabled: bool) -> Result<(), String> {
            Ok(())
        }
        fn stop(&self) {
            self.stopped.store(true, Ordering::SeqCst);
        }
    }

    struct MockBackend {
        starts: Arc<AtomicU32>,
        bitrate: Arc<AtomicU32>,
        idr_count: Arc<AtomicU32>,
        inputs: Arc<Mutex<Vec<CoreInputEvent>>>,
        last_sink: Arc<Mutex<Option<CoreFrameSink>>>,
    }

    impl CoreMediaBackend for MockBackend {
        fn host_name(&self) -> String {
            "CoreTest-Host".into()
        }
        fn host_os(&self) -> OsKind {
            OsKind::Windows
        }
        fn capabilities(&self) -> HostCapabilities {
            HostCapabilities {
                codecs: vec![VideoCodec::Hevc, VideoCodec::H264],
                supports_444: true,
                supports_10bit: true,
                supports_virtual_display: true,
                supports_privacy_screen: true,
                supports_dynamic_bitrate: true,
                supports_vfr: true,
            }
        }
        fn start_session(
            &self,
            spec: StreamSpec,
            sink: CoreFrameSink,
        ) -> Result<(StreamSpec, Box<dyn CoreEncoderSession>), String> {
            self.starts.fetch_add(1, Ordering::SeqCst);
            self.bitrate.store(spec.bitrate_kbps, Ordering::SeqCst);
            *self.last_sink.lock().unwrap() = Some(sink.clone());
            let enc = MockEncoder {
                bitrate: Arc::clone(&self.bitrate),
                idr_count: Arc::clone(&self.idr_count),
                stopped: Arc::new(AtomicBool::new(false)),
                sink,
            };
            Ok((spec, Box::new(enc)))
        }
        fn handle_input(&self, event: CoreInputEvent) {
            self.inputs.lock().unwrap().push(event);
        }
    }

    async fn bind_local_endpoint(alpn: Option<&[u8]>) -> Endpoint {
        let mut builder = Endpoint::builder(presets::Minimal);
        if let Some(a) = alpn {
            builder = builder.alpns(vec![a.to_vec()]);
        }
        builder.bind().await.expect("bind local iroh endpoint")
    }

    #[tokio::test]
    async fn e2e_single_quic_session_hot_path_switch_and_live_bitrate_reconfigure() {
        let keys = derive_workspace_keys("core-proto-e2e-passphrase-2026").unwrap();
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;

        let starts = Arc::new(AtomicU32::new(0));
        let bitrate = Arc::new(AtomicU32::new(0));
        let idr_count = Arc::new(AtomicU32::new(0));
        let inputs = Arc::new(Mutex::new(Vec::new()));
        let last_sink = Arc::new(Mutex::new(None));

        let backend = Arc::new(MockBackend {
            starts: Arc::clone(&starts),
            bitrate: Arc::clone(&bitrate),
            idr_count: Arc::clone(&idr_count),
            inputs: Arc::clone(&inputs),
            last_sink: Arc::clone(&last_sink),
        });
        let server = CoreHostServer::new(
            Arc::clone(&backend),
            CoreHostConfig {
                auth_key: keys.auth_key,
                allowed_clients: None,
            },
        );

        let host_id_bytes = *host_ep.id().as_bytes();
        let srv_accept = Arc::clone(&server);
        let ep_accept = host_ep.clone();
        let accept_task = tokio::spawn(async move {
            while let Some(inc) = ep_accept.accept().await {
                if let Ok(conn) = inc.await {
                    let s = Arc::clone(&srv_accept);
                    tokio::spawn(async move {
                        s.handle_connection(conn, host_id_bytes).await;
                    });
                }
            }
        });

        let host_addr: EndpointAddr = host_ep.addr();

        // 1. Wrong auth key must be rejected cleanly in 1-RTT
        let bad_keys = derive_workspace_keys("wrong-workspace-key").unwrap();
        let bad_conn = client_ep
            .connect(host_addr.clone(), crate::CORE_ALPN)
            .await
            .unwrap();
        let bad_res = CoreClientSession::attach(
            bad_conn,
            *client_ep.id().as_bytes(),
            bad_keys.auth_key,
            "BadClient".into(),
            OsKind::MacOS,
            StreamSpec::default(),
        )
        .await;
        assert!(bad_res.is_err());

        // 2. Legitimate 1-RTT connect
        let conn_a = client_ep
            .connect(host_addr.clone(), crate::CORE_ALPN)
            .await
            .unwrap();
        let mut initial_spec = StreamSpec::default();
        initial_spec.bitrate_kbps = 20_000;
        let (client, mut streams) = CoreClientSession::attach(
            conn_a,
            *client_ep.id().as_bytes(),
            keys.auth_key,
            "Mac-Client".into(),
            OsKind::MacOS,
            initial_spec.clone(),
        )
        .await
        .expect("core client attach");
        assert!(client.server_hello.accepted);
        assert!(!client.server_hello.resumed);
        assert_eq!(starts.load(Ordering::SeqCst), 1);

        // 3. Push video frame (datagram), giant IDR frame (uni-stream fallback), audio & input
        let sink = last_sink.lock().unwrap().clone().unwrap();
        let payload_a: Vec<u8> = (0..6_500u32).map(|i| (i & 0xFF) as u8).collect();
        sink.send_video_frame(
            VideoFrameMeta {
                frame_id: 0,
                codec: VideoCodec::Hevc,
                flags: VIDEO_FLAG_KEYFRAME | VIDEO_FLAG_CHROMA_444 | VIDEO_FLAG_BIT_DEPTH_10,
                capture_ts_us: 10_000,
            },
            &payload_a,
        )
        .unwrap();
        let rx_a = tokio::time::timeout(Duration::from_secs(3), streams.video_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rx_a.payload.as_ref(), payload_a.as_slice());

        // Giant 400KB IDR frame automatically takes reliable uni-stream without dropping!
        let giant_idr: Vec<u8> = (0..400_000u32).map(|i| ((i * 13) & 0xFF) as u8).collect();
        sink.send_video_frame(
            VideoFrameMeta {
                frame_id: 0,
                codec: VideoCodec::Hevc,
                flags: VIDEO_FLAG_KEYFRAME | VIDEO_FLAG_CHROMA_444 | VIDEO_FLAG_BIT_DEPTH_10,
                capture_ts_us: 20_000,
            },
            &giant_idr,
        )
        .unwrap();
        let rx_giant = tokio::time::timeout(Duration::from_secs(3), streams.video_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rx_giant.payload.as_ref(), giant_idr.as_slice());

        // Audio datagram
        sink.send_audio_packet(48_000, 30_000, Bytes::from_static(b"opus-stereo-20ms"))
            .unwrap();
        let rx_aud = tokio::time::timeout(Duration::from_secs(3), streams.audio_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rx_aud.opus_payload.as_ref(), b"opus-stereo-20ms");

        // Binary input event over Stream 1
        client
            .send_input(CoreInputEvent::MouseMoveAbs {
                x: 640,
                y: 480,
                ref_w: 2560,
                ref_h: 1600,
            })
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(inputs.lock().unwrap().iter().any(|e| matches!(
            e,
            CoreInputEvent::MouseMoveAbs { x: 640, y: 480, .. }
        )));

        // 4. Hot-migrate onto Connection B WITHOUT restarting encoder!
        let conn_b = client_ep
            .connect(host_addr, crate::CORE_ALPN)
            .await
            .unwrap();
        let t_cut = Instant::now();
        let mut direct_spec = initial_spec;
        direct_spec.fec_group_size = 0;
        let resumed_hello = client
            .hot_switch_connection(conn_b, direct_spec)
            .await
            .expect("hot switch");
        let cutover_ms = t_cut.elapsed().as_millis();
        assert!(resumed_hello.resumed);
        assert_eq!(resumed_hello.session_id, client.server_hello.session_id);
        // CRITICAL INVARIANT: encoder was NEVER restarted!
        assert_eq!(starts.load(Ordering::SeqCst), 1);
        assert!(idr_count.load(Ordering::SeqCst) >= 1);
        assert!(cutover_ms < 500, "hot cutover took {cutover_ms}ms");

        // Receive immediate post-switch IDR frame on the EXACT SAME video_rx!
        let rx_after = tokio::time::timeout(Duration::from_secs(3), streams.video_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(rx_after.meta.is_keyframe());
        assert_eq!(rx_after.payload.len(), 4_200);

        // 5. Online live bitrate upgrade (20 Mbps -> 160 Mbps) on the migrated path with 0 restart!
        client
            .send_control(ControlMessage::SetBitrate {
                bitrate_kbps: 160_000,
            })
            .await
            .unwrap();
        let ack = tokio::time::timeout(Duration::from_secs(3), streams.control_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            ack,
            ControlMessage::BitrateApplied {
                bitrate_kbps: 160_000
            }
        );
        assert_eq!(bitrate.load(Ordering::SeqCst), 160_000);
        assert_eq!(starts.load(Ordering::SeqCst), 1);

        // 6. Per-display enable/disable roundtrip over QUIC control stream
        client
            .send_control(ControlMessage::SetDisplayEnabled {
                display_id: "\\\\.\\DISPLAY2".into(),
                enabled: false,
            })
            .await
            .unwrap();
        let disp_ack = tokio::time::timeout(Duration::from_secs(3), streams.control_rx.recv())
            .await
            .unwrap()
            .unwrap();
        match disp_ack {
            ControlMessage::DisplayChanged {
                active_display_id,
                displays,
                ..
            } => {
                assert_eq!(active_display_id, "disp-1");
                assert_eq!(displays.len(), 2);
                assert!(displays[0].enabled);
                assert!(!displays[1].enabled);
            }
            other => panic!("expected DisplayChanged, got {other:?}"),
        }

        client.close(false).await;
        accept_task.abort();
        client_ep.close().await;
        host_ep.close().await;
    }

    #[tokio::test]
    async fn simultaneous_primary_and_auxiliary_display_sessions_coexist_cleanly() {
        let keys = derive_workspace_keys("core-proto-aux-multi-window-2026").unwrap();
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;

        let starts = Arc::new(AtomicU32::new(0));
        let backend = Arc::new(MockBackend {
            starts: Arc::clone(&starts),
            bitrate: Arc::new(AtomicU32::new(0)),
            idr_count: Arc::new(AtomicU32::new(0)),
            inputs: Arc::new(Mutex::new(Vec::new())),
            last_sink: Arc::new(Mutex::new(None)),
        });
        let server = CoreHostServer::new(
            Arc::clone(&backend),
            CoreHostConfig {
                auth_key: keys.auth_key,
                allowed_clients: None,
            },
        );
        let host_ep_bytes = *host_ep.id().as_bytes();
        let server_bg = Arc::clone(&server);
        let host_bg = host_ep.clone();
        let accept_task = tokio::spawn(async move {
            while let Some(inc) = host_bg.accept().await {
                if let Ok(conn) = inc.await {
                    let s = Arc::clone(&server_bg);
                    tokio::spawn(async move { s.handle_connection(conn, host_ep_bytes).await });
                }
            }
        });

        let host_addr = host_ep.addr();
        let conn_primary = client_ep.connect(host_addr.clone(), crate::CORE_ALPN).await.unwrap();
        let (primary, _p_streams) = CoreClientSession::attach(
            conn_primary,
            *client_ep.id().as_bytes(),
            keys.auth_key,
            "Mac-Primary".into(),
            OsKind::MacOS,
            StreamSpec::default(),
        )
        .await
        .expect("attach primary");
        assert_eq!(starts.load(Ordering::SeqCst), 1);

        // Open simultaneous auxiliary monitor window WITHOUT stopping primary!
        let conn_aux = client_ep.connect(host_addr, crate::CORE_ALPN).await.unwrap();
        let mut aux_spec = StreamSpec::default();
        aux_spec.secondary_display = true;
        aux_spec.target_display_id = Some("\\\\.\\DISPLAY2".into());
        let (aux, _a_streams) = CoreClientSession::attach(
            conn_aux,
            *client_ep.id().as_bytes(),
            keys.auth_key,
            "Mac-Aux".into(),
            OsKind::MacOS,
            aux_spec,
        )
        .await
        .expect("attach aux");
        assert_eq!(starts.load(Ordering::SeqCst), 2);
        assert_ne!(primary.server_hello.session_id, aux.server_hello.session_id);

        // Closing auxiliary window must leave primary session alive!
        aux.close(false).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(server.active.lock().await.is_some());
        assert!(server.aux_sessions.lock().await.is_empty());

        primary.close(false).await;
        accept_task.abort();
        client_ep.close().await;
        host_ep.close().await;
    }

    #[tokio::test]
    async fn e2e_pre_unlock_on_hello_applies_super_screen_without_post_connect_switch() {
        struct LockedMockEncoder {
            deferred: bool,
        }
        impl CoreEncoderSession for LockedMockEncoder {
            fn set_bitrate(&self, _bitrate_kbps: u32) -> Result<(), String> {
                Ok(())
            }
            fn force_idr(&self) {}
            fn set_display(
                &self,
                w: u32,
                h: u32,
                fps: u32,
                mode: DisplayMode,
                dpi: Option<u32>,
                target_id: Option<String>,
            ) -> Result<(u32, u32, u32, DisplayMode, Option<u32>, String, Vec<RemoteDisplayInfo>), String> {
                Ok((w, h, fps, mode, dpi, target_id.unwrap_or_default(), Vec::new()))
            }
            fn set_privacy_screen(&self, _enabled: bool) -> Result<(), String> {
                Ok(())
            }
            fn has_deferred_display(&self) -> bool {
                self.deferred
            }
            fn stop(&self) {}
        }

        struct LockedMockBackend {
            locked: AtomicBool,
            expected_pw: String,
        }
        impl CoreMediaBackend for LockedMockBackend {
            fn host_name(&self) -> String {
                "Locked-Win11".into()
            }
            fn host_os(&self) -> OsKind {
                OsKind::Windows
            }
            fn capabilities(&self) -> HostCapabilities {
                HostCapabilities {
                    supports_virtual_display: true,
                    supports_privacy_screen: true,
                    ..Default::default()
                }
            }
            fn pre_unlock_if_locked(&self, password: &str) -> Result<bool, String> {
                if !self.locked.load(Ordering::SeqCst) {
                    return Ok(false);
                }
                if password == self.expected_pw {
                    self.locked.store(false, Ordering::SeqCst);
                    Ok(true)
                } else {
                    Err("wrong password".into())
                }
            }
            fn start_session(
                &self,
                mut spec: StreamSpec,
                _sink: CoreFrameSink,
            ) -> Result<(StreamSpec, Box<dyn CoreEncoderSession>), String> {
                let locked = self.locked.load(Ordering::SeqCst);
                if locked && spec.display_mode != DisplayMode::Physical {
                    spec.display_mode = DisplayMode::Physical;
                    spec.virtual_display = false;
                    spec.privacy_screen = false;
                    Ok((spec, Box::new(LockedMockEncoder { deferred: true })))
                } else {
                    Ok((spec, Box::new(LockedMockEncoder { deferred: false })))
                }
            }
            fn handle_input(&self, _event: CoreInputEvent) {}
        }

        let keys = derive_workspace_keys("core-proto-pre-unlock-2026").unwrap();
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;

        let backend = Arc::new(LockedMockBackend {
            locked: AtomicBool::new(true),
            expected_pw: "pin-9527".into(),
        });
        let server = CoreHostServer::new(
            Arc::clone(&backend),
            CoreHostConfig {
                auth_key: keys.auth_key,
                allowed_clients: None,
            },
        );
        let host_ep_bytes = *host_ep.id().as_bytes();
        let server_bg = Arc::clone(&server);
        let host_bg = host_ep.clone();
        let accept_task = tokio::spawn(async move {
            while let Some(inc) = host_bg.accept().await {
                if let Ok(conn) = inc.await {
                    let s = Arc::clone(&server_bg);
                    tokio::spawn(async move { s.handle_connection(conn, host_ep_bytes).await });
                }
            }
        });

        let host_addr = host_ep.addr();
        let mut want = StreamSpec::default();
        want.display_mode = DisplayMode::SuperScreen;
        want.virtual_display = true;
        want.privacy_screen = true;

        // Wrong password: falls back cleanly to Physical lock screen with deferred pending
        let conn_bad = client_ep.connect(host_addr.clone(), crate::CORE_ALPN).await.unwrap();
        let (cli_bad, _st_bad) = CoreClientSession::attach_with_unlock(
            conn_bad,
            *client_ep.id().as_bytes(),
            keys.auth_key,
            "Mac".into(),
            OsKind::MacOS,
            want.clone(),
            Some("wrong-pin".into()),
        )
        .await
        .expect("wrong unlock password should still open physical lock screen");
        assert!(cli_bad.server_hello.pre_unlock_attempted);
        assert!(!cli_bad.server_hello.pre_unlock_ok);
        assert!(cli_bad.server_hello.deferred_display_pending);
        assert_eq!(cli_bad.server_hello.negotiated.display_mode, DisplayMode::Physical);
        cli_bad.close(false).await;

        // Valid password: host unlocks BEFORE start_session and returns SuperScreen directly
        let conn_ok = client_ep.connect(host_addr, crate::CORE_ALPN).await.unwrap();
        let (cli_ok, _st_ok) = CoreClientSession::attach_with_unlock(
            conn_ok,
            *client_ep.id().as_bytes(),
            keys.auth_key,
            "Mac".into(),
            OsKind::MacOS,
            want,
            Some("pin-9527".into()),
        )
        .await
        .expect("valid unlock password");
        assert!(cli_ok.server_hello.pre_unlock_attempted);
        assert!(cli_ok.server_hello.pre_unlock_ok);
        assert!(!cli_ok.server_hello.deferred_display_pending);
        assert_eq!(cli_ok.server_hello.negotiated.display_mode, DisplayMode::SuperScreen);
        cli_ok.close(false).await;

        accept_task.abort();
        client_ep.close().await;
        host_ep.close().await;
    }
}
