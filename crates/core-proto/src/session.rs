//! Single-QUIC FastDesk Core host & client session engine with <50ms hot path migration.

use crate::abr::{RxMeter, RxRate};
use crate::control::{
    read_json_frame, write_json_frame, ClientHello, ControlMessage, CoreInputEvent, DesktopState,
    HostCapabilities, ServerHello, StreamSpec,
};
use crate::input_queue::{coalesce_input_slice, ClientInputJournal, HostInputDeduper};
use crate::wire::{
    decode_gop_stream_header, decode_mic_audio_pcm16, decode_uni_video_frame,
    encode_audio_datagram, encode_clipboard_stream, encode_gop_stream_frame,
    encode_ima_adpcm_mono, encode_mic_audio_datagram, encode_uni_video_frame,
    encode_video_nack_datagram, packetize_video_frame, parse_media_datagram,
    read_clipboard_stream_after_magic, video_shard_capacity, AudioPacket, CoreClipboardPacket,
    MicAudioPacket, ParsedMediaDatagram, VideoFrame, VideoFrameMeta, VideoReassembler,
    DGRAM_KIND_VIDEO_DATA, MAGIC_CLIPBOARD_STREAM, MAGIC_GOP_VIDEO_STREAM, MAGIC_UNI_VIDEO,
    MIC_CODEC_IMA_ADPCM,
};
use crate::CORE_PROTOCOL_VERSION;
use bytes::{Bytes, BytesMut};
use fastdesk_p2p::crypto::{compute_tunnel_hmac, verify_tunnel_hmac};
use fastdesk_proto::{DisplayMode, OsKind, RemoteDisplayInfo};
use fastdesk_workspace_sync::policy::Standing;
use iroh::endpoint::{Connection, ConnectionError, RecvStream, SendStream};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot, Mutex as AsyncMutex, Notify};

static SESSION_ID_SEQ: AtomicU64 = AtomicU64::new(1);

/// The host's owner paused remote access. Trying again would not help.
pub const HOST_PAUSED: &str = "被控主机当前已暂停或关闭远程受控服务";

/// Only a host too old for this engine, or without it, needs the compatible one.
/// Every other failure is worth another try.
pub fn core_unsupported(error: &str) -> bool {
    let e = error.to_ascii_lowercase();
    ["known protocol", "application protocol", "alpn", "core_host_unavailable", "协议版本不兼容"]
        .iter()
        .any(|m| e.contains(m))
}

/// The host has no fresh list of the user's devices yet. Trying again may work.
pub const CLOSE_UNVERIFIED: u32 = 8;

/// How long a new connection waits for that list, within the client's handshake timeout.
/// Quick enough to follow a hand, slow enough to cost nothing next to the picture.
const POINTER_INTERVAL: Duration = Duration::from_millis(100);
const VERIFY_PATIENCE: Duration = Duration::from_secs(5);

/// Another device now controls the host. The close reason carries its name.
pub const CLOSE_TAKEN_OVER: u32 = 7;

fn taken_over_by(reason: &ConnectionError) -> Option<String> {
    match reason {
        ConnectionError::ApplicationClosed(c) if u64::from(c.error_code) == u64::from(CLOSE_TAKEN_OVER) => {
            Some(String::from_utf8_lossy(&c.reason).into_owned())
        }
        _ => None,
    }
}

/// The name of the device that turned away an automatic reconnect. Call it after
/// a failed handshake. The close can arrive just after the host's answer.
pub async fn turned_away_by(conn: &Connection) -> Option<String> {
    let reason = tokio::time::timeout(Duration::from_millis(300), conn.closed()).await.ok()?;
    taken_over_by(&reason)
}

/// Device names go into a single close packet.
fn close_taken_over(conn: &Connection, by: &str) {
    let name: String = by.chars().take(60).collect();
    conn.close(CLOSE_TAKEN_OVER.into(), name.as_bytes());
}

/// Host closes the superseded QUIC connection with code 0 and `"migrated_to_new_path"`
/// as soon as a hot route cutover resumes the session on a new path.
fn is_migrated_close(reason: &ConnectionError) -> bool {
    matches!(
        reason,
        ConnectionError::ApplicationClosed(c)
            if u64::from(c.error_code) == 0 && c.reason.as_ref() == b"migrated_to_new_path"
    )
}

/// Send a rejected `ServerHello` and give the peer a brief window to read the
/// control stream before closing the QUIC connection, otherwise `CONNECTION_CLOSE`
/// can discard the unacknowledged reason and surface a generic connection-lost error.
async fn reject_and_close(
    conn: &Connection,
    ctrl_send: &mut iroh::endpoint::SendStream,
    reply: &ServerHello,
    code: u32,
    reason: &[u8],
) {
    let _ = write_json_frame(ctrl_send, reply).await;
    let _ = ctrl_send.finish();
    let _ = tokio::time::timeout(Duration::from_millis(200), conn.closed()).await;
    conn.close(code.into(), reason);
}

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

/// Matches `datagram_send_buffer_size` of the endpoints in `fastdesk-p2p`.
const DATAGRAM_SEND_BUFFER: usize = 2 * 1024 * 1024;
/// Larger frames, which hardly ever happen, go over a stream of their own. Datagrams overtake it,
/// so nothing else may leave before it has arrived.
const MAX_DATAGRAM_FRAME: usize = 1_000_000;
const MAX_SEND_DELAY: Duration = Duration::from_millis(120);
const MIN_KBPS: u32 = 400;
const BBR_PAUSE: Duration = Duration::from_millis(150);
/// One parity shard for so many where each leg of the way repairs its own losses.
const FEC_GROUP_OVER_UDP_RELAY: u8 = 10;
const RATE_WINDOW: Duration = Duration::from_millis(400);

/// The loss of a picture shows when the next one arrives. After the last one of a movement, or a
/// letter typed on a still screen, none follows soon. Packets get lost in bursts, so the copies
/// leave a little later.
fn send_again_unless_followed(conn: Connection, picture: Bytes, frame_id: u32, latest: Arc<AtomicU32>) {
    tokio::spawn(async move {
        for _ in 0..2 {
            tokio::time::sleep(Duration::from_millis(25)).await;
            if latest.load(Ordering::Relaxed) != frame_id || conn.send_datagram(picture.clone()).is_err() {
                return;
            }
        }
    });
}

fn selected_rtt(conn: &Connection) -> Option<Duration> {
    conn.paths().iter().find(|p| p.is_selected()).map(|p| p.rtt()).filter(|rtt| !rtt.is_zero())
}

/// Measures how long video has been waiting in the QUIC send queue. An estimate from the
/// congestion window can be wrong by seconds.
#[derive(Default)]
struct SendQueue {
    /// When each frame was queued, and the total number of bytes queued up to its end.
    frames: VecDeque<(Instant, u64)>,
    queued: u64,
    /// How much had left at recent moments, for the rate the path really carries.
    left: VecDeque<(Instant, u64)>,
}

impl SendQueue {
    fn pushed(&mut self, bytes: usize, now: Instant) {
        self.queued += bytes as u64;
        self.frames.push_back((now, self.queued));
    }

    /// `unsent` is what the connection still holds. Zero once everything has left.
    fn delay(&mut self, unsent: usize, now: Instant) -> Duration {
        let left = self.queued.saturating_sub(unsent as u64);
        while self.frames.front().is_some_and(|(_, end)| *end <= left) {
            self.frames.pop_front();
        }
        if self.frames.is_empty() {
            // What leaves an empty queue says how much there was to send, not what the path carries.
            self.left.clear();
        }
        self.left.push_back((now, left));
        while self.left.len() > 2 && now.saturating_duration_since(self.left[1].0) >= RATE_WINDOW {
            self.left.pop_front();
        }
        self.frames.front().map_or(Duration::ZERO, |(at, _)| now.saturating_duration_since(*at))
    }
}

/// An empty queue still reports a few bytes of bookkeeping as used.
impl SendQueue {
    fn carried_kbps(&self) -> Option<u32> {
        let ((from, a), (to, b)) = (self.left.front()?, self.left.back()?);
        let ms = to.saturating_duration_since(*from).as_millis() as u64;
        (ms >= 100).then(|| ((b - a) * 8 / ms) as u32)
    }
}

/// The client chooses the bitrate, but learns about a full send queue much later than the
/// host. Until the queue is short again, the host encodes less than it was asked to.
#[derive(Default)]
struct RateLimit {
    wanted: u32,
    limit: Option<u32>,
    changed: Option<Instant>,
    slow_since: Option<Instant>,
    /// How often the queue was full. The first time only says how fast a new connection was so far.
    cuts: u32,
}

impl RateLimit {
    fn target(&self) -> u32 {
        self.limit.map_or(self.wanted, |limit| limit.min(self.wanted))
    }

    /// Clears any congestion limit learned on a previous transport (e.g. a slow relay before
    /// migrating to LAN) or stale display topology so the new path starts unthrottled.
    fn reset_limit(&mut self) -> Option<u32> {
        let before = self.target();
        self.limit = None;
        self.changed = None;
        self.slow_since = None;
        self.cuts = 0;
        Some(self.target()).filter(|next| *next != before && *next > 0)
    }

    /// Returns the new bitrate when the encoder has to change.
    fn observe(&mut self, waiting: Duration, carried_kbps: Option<u32>, now: Instant) -> Option<u32> {
        let before = self.target();
        let since = self.changed.map(|at| now.saturating_duration_since(at));
        if waiting <= MAX_SEND_DELAY {
            self.slow_since = None;
        }
        let (step, pause) = if self.cuts > 1 { (5, Duration::from_secs(1)) } else { (6, Duration::from_millis(400)) };
        if waiting > MAX_SEND_DELAY {
            let slow_since = *self.slow_since.get_or_insert(now);
            // BBR holds back for a moment every five seconds to measure the round trip.
            if waiting < MAX_SEND_DELAY * 3 / 2 && now.saturating_duration_since(slow_since) < BBR_PAUSE {
                return None;
            }
            let carried = carried_kbps?;
            if since.is_some_and(|t| t < RATE_WINDOW) {
                return None;
            }
            // Leave room for parity shards, headers and the backlog itself.
            self.limit = Some((carried * 6 / 10).clamp(MIN_KBPS, before.max(MIN_KBPS)));
            self.changed = Some(now);
            self.cuts += 1;
        } else if waiting < MAX_SEND_DELAY / 3 && since.is_some_and(|t| t >= pause) {
            self.limit = self.limit.map(|limit| limit * step / 4).filter(|limit| *limit < self.wanted);
            self.changed = self.limit.map(|_| now);
        }
        Some(self.target()).filter(|next| *next != before)
    }
}

fn unsent(conn: &Connection) -> usize {
    DATAGRAM_SEND_BUFFER.saturating_sub(conn.datagram_send_buffer_space() + 64)
}

/// Asks the host for a keyframe without blocking the media readers.
fn request_keyframe(
    reason: &'static str,
    gap: Duration,
    ctrl: &Arc<AsyncMutex<SendStream>>,
    last: &Mutex<Option<Instant>>,
) {
    {
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|at| at.elapsed() < gap) {
            return;
        }
        *last = Some(Instant::now());
    }
    let ctrl = Arc::clone(ctrl);
    tokio::spawn(async move {
        let mut w = ctrl.lock().await;
        let _ = write_json_frame(&mut *w, &ControlMessage::ForceIdr { reason: reason.into() }).await;
    });
}

/// Platform-specific encoder session (implemented by `host-mac`, `host-win`, or test doubles).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerSpot {
    pub at: (u16, u16),
    pub caret: Option<(u16, u16)>,
}

impl PointerSpot {
    /// `point` and `rect` (left, top, width, height) share one coordinate system.
    /// None for a point on another display.
    pub fn fraction(point: (f64, f64), rect: (f64, f64, f64, f64)) -> Option<(u16, u16)> {
        let part = |v: f64, start: f64, length: f64| {
            let f = (v - start) / length;
            (length > 0.0 && (0.0..=1.0).contains(&f)).then(|| (f * 65535.0).round() as u16)
        };
        Some((part(point.0, rect.0, rect.2)?, part(point.1, rect.1, rect.3)?))
    }
}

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

    /// Where the pointer and, when the focused app tells, the text caret are, as fractions
    /// of the streamed display from 0 to 65535.
    fn pointer(&self) -> Option<PointerSpot> {
        None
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

    /// Take over or release the host's virtual microphone input device.
    /// Returns the active virtual microphone name when `enabled` is true.
    fn set_microphone(&self, _enabled: bool) -> Result<String, String> {
        Err("当前主机暂不支持远程麦克风".into())
    }

    /// Feed decoded uplink microphone PCM samples into the host's virtual microphone.
    fn push_mic_audio(&self, _sample_rate: u32, _channels: u8, _pcm16: &[i16]) {}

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

    /// Like [`stop`](Self::stop), but the host may keep its virtual display for a short while so the
    /// same viewer can reconnect without another display switch.
    fn stop_keeping_display(&self) {
        self.stop();
    }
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

    /// Restore the host's own displays now if a virtual display is still kept from an ended session.
    fn release_idle_display(&self) {}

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

    /// Fast OS clipboard sequence counter (zero clipboard lock, zero payload copy).
    fn host_clipboard_seq(&self) -> Option<u64> {
        None
    }

    /// Read host OS clipboard if supported: `(kind, sha256_bytes, data_bytes, os_seq)`.
    fn read_host_clipboard(&self) -> Option<(u8, [u8; 32], Vec<u8>, Option<u64>)> {
        None
    }

    /// Write host OS clipboard if supported: returns `(post_sha256_bytes, post_os_seq)`.
    fn write_host_clipboard(
        &self,
        _kind: u8,
        _data: &[u8],
    ) -> Result<([u8; 32], Option<u64>), String> {
        Err("当前主机系统暂不支持原生剪贴板直传".into())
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
    #[allow(dead_code)]
    target_fps: AtomicU32,
    retransmit_ring: Mutex<VecDeque<(u32, Vec<Bytes>)>>,
    #[cfg(test)]
    stream_fallbacks: AtomicU32,
    awaiting_clean_idr: AtomicBool,
    keyframe_busy_until: Mutex<Option<Instant>>,
    rate: Mutex<RateLimit>,
    rate_cb: Mutex<Option<Arc<dyn Fn(u32) + Send + Sync>>>,
    idr_cb: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    tx_queue: mpsc::Sender<(VideoFrameMeta, Bytes)>,
}

impl CoreFrameSinkInner {
    fn limit_rate(&self, waiting: Duration, carried_kbps: Option<u32>) {
        let mut rate = self.rate.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(kbps) = rate.observe(waiting, carried_kbps, Instant::now()) {
            if let Some(cb) = self.rate_cb.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                cb(kbps);
            }
        }
    }

    fn keyframe_busy(&self, time: Duration) {
        *self.keyframe_busy_until.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + time);
    }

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
        let (tx_queue, mut rx_queue) = mpsc::channel::<(VideoFrameMeta, Bytes)>(12);
        let inner = Arc::new(CoreFrameSinkInner {
            conn: RwLock::new(conn),
            conn_gen: AtomicU32::new(1),
            rt: rt.clone(),
            frame_seq: AtomicU32::new(1),
            audio_seq: AtomicU32::new(1),
            fec_group_size: AtomicU8::new(fec_group_size),
            target_fps: AtomicU32::new(120),
            retransmit_ring: Mutex::new(VecDeque::with_capacity(24)),
            #[cfg(test)]
            stream_fallbacks: AtomicU32::new(0),
            awaiting_clean_idr: AtomicBool::new(false),
            keyframe_busy_until: Mutex::new(None),
            rate: Mutex::default(),
            rate_cb: Mutex::new(None),
            idr_cb: Mutex::new(None),
            tx_queue,
        });
        let weak = Arc::downgrade(&inner);
        rt.spawn(async move {
            // Hybrid Adaptive Video Transport (best of both worlds!):
            // 1. DIRECT LAN / Wi-Fi, and a relay over UDP: Paced QUIC Datagrams + 25% Stride-Interleaved XOR-FEC
            //    -> survives up to 15-30 consecutive dropped Wi-Fi packets in 0.0ms with ZERO 72ms QUIC PTO HoL stall!
            // 2. RELAY over TCP (`over_tcp`): Persistent GOP-Framed QUIC Uni-Stream (`MAGIC_GOP_VIDEO_STREAM`)
            //    -> ZERO datagram burst loss over TCP-backed Relay, ZERO 25% FEC bandwidth tax, 100+ FPS!
            let mut active_stream: Option<(u32, SendStream)> = None;
            let (mut over_tcp, mut relayed) = (true, true);
            let latest = Arc::new(AtomicU32::new(0));
            let mut last_path_check_gen = 0u32;
            let mut frames_since_path_check = 0u32;
            let mut keyframe_leaving = false;
            let mut queue = SendQueue::default();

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
                    let path = fastdesk_p2p::tunnel::inspect_connection_path(&conn);
                    (over_tcp, relayed) = (path.over_tcp, path.is_relay);
                    last_path_check_gen = cur_gen;
                    frames_since_path_check = 0;
                } else {
                    frames_since_path_check += 1;
                }

                // Path A: Direct UDP -> Paced Stride-Interleaved XOR-FEC Datagrams (0ms HoL loss recovery!)
                let max_dgram = conn.max_datagram_size().unwrap_or(0);
                let fec_g = match st.fec_group_size.load(Ordering::Relaxed) {
                    group if relayed && !over_tcp && group > 0 => group.max(FEC_GROUP_OVER_UDP_RELAY),
                    group => group,
                };
                let direct_cap = video_shard_capacity(max_dgram, fec_g)
                    .filter(|_| !over_tcp && payload.len() <= MAX_DATAGRAM_FRAME);

                if let Some(shard_cap) = direct_cap {
                    if let Some((_, mut old)) = active_stream.take() {
                        let _ = old.finish();
                    }
                    // A full queue sheds its oldest datagrams, a piece of every frame, and the
                    // picture never recovers. Drop whole frames early and start afresh instead.
                    // On a slow link a keyframe alone takes longer than that. Let it through.
                    let waiting = queue.delay(unsent(&conn), Instant::now());
                    if waiting.is_zero() && keyframe_leaving {
                        keyframe_leaving = false;
                        st.keyframe_busy(selected_rtt(&conn).unwrap_or_default());
                    }
                    st.limit_rate(waiting, queue.carried_kbps());
                    if waiting > if keyframe_leaving { MAX_SEND_DELAY * 6 } else { MAX_SEND_DELAY * 2 } {
                        while !queue.delay(unsent(&conn), Instant::now()).is_zero()
                            && conn.close_reason().is_none()
                        {
                            while rx_queue.try_recv().is_ok() {}
                            tokio::time::sleep(Duration::from_millis(5)).await;
                        }
                        keyframe_leaving = false;
                        st.trigger_host_idr_recovery();
                        continue;
                    }
                    if meta.is_keyframe() {
                        keyframe_leaving = true;
                        st.keyframe_busy(MAX_SEND_DELAY * 6);
                    }
                    let dgrams = packetize_video_frame(meta, &payload, shard_cap, fec_g);
                    let total = dgrams.len();
                    latest.store(meta.frame_id, Ordering::Relaxed);
                    if total == 1 {
                        send_again_unless_followed(conn.clone(), dgrams[0].clone(), meta.frame_id, Arc::clone(&latest));
                    }
                    let (bytes, ready) = (dgrams.iter().map(Bytes::len).sum(), Instant::now());
                    while unsent(&conn) + bytes > DATAGRAM_SEND_BUFFER - 64 * 1024
                        && ready.elapsed() < MAX_SEND_DELAY * 2
                        && conn.close_reason().is_none()
                    {
                        tokio::time::sleep(Duration::from_millis(2)).await;
                    }
                    queue.pushed(bytes, ready);
                    let data_cnt = dgrams
                        .iter()
                        .take_while(|pkt| pkt.get(1).copied() == Some(DGRAM_KIND_VIDEO_DATA))
                        .count();
                    if data_cnt > 0 {
                        if let Ok(mut ring) = st.retransmit_ring.lock() {
                            if ring.len() >= 24 {
                                ring.pop_front();
                            }
                            ring.push_back((meta.frame_id, dgrams[..data_cnt].to_vec()));
                        }
                    }
                    let mut all_sent = true;
                    for (i, pkt) in dgrams.into_iter().enumerate() {
                        if conn.send_datagram(pkt).is_err() {
                            all_sent = false;
                            break;
                        }
                        if total > 20 && (i + 1) % 12 == 0 && (i + 1) < total {
                            tokio::task::yield_now().await;
                        }
                    }
                    if all_sent {
                        continue;
                    }
                    // Transient PMTU / datagram send error -> fall through seamlessly to reliable stream
                } else if !over_tcp && payload.len() > MAX_DATAGRAM_FRAME {
                    if let Some((_, mut old)) = active_stream.take() {
                        let _ = old.finish();
                    }
                    let framed = encode_uni_video_frame(meta, &payload);
                    let sent_ok = match tokio::time::timeout(Duration::from_millis(250), conn.open_uni()).await {
                        Ok(Ok(mut send)) => {
                            let _ = send.set_priority(4);
                            let ok = tokio::time::timeout(Duration::from_millis(400), send.write_all(&framed))
                                .await
                                .map(|r| r.is_ok())
                                .unwrap_or(false);
                            if ok {
                                let _ = send.finish();
                                let _ = tokio::time::timeout(MAX_SEND_DELAY * 6, send.stopped()).await;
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
                #[cfg(test)]
                st.stream_fallbacks.fetch_add(1, Ordering::Relaxed);
                // If capture already queued >= 4 frames behind slow relay writes, drop stale P-frames
                // and reset the GOP stream cleanly rather than compounding multi-second bufferbloat.
                if !meta.is_keyframe() && rx_queue.len() >= 4 {
                    if let Some((_, mut stale)) = active_stream.take() {
                        let _ = stale.reset(1u32.into());
                    }
                    st.trigger_host_idr_recovery();
                    continue;
                }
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
                            let _ = send.set_priority(4);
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
                let timeout_ms = if meta.is_keyframe() { 450 } else { 150 };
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

    /// `cb` changes the encoder bitrate while the path carries less than the client asked for.
    fn set_rate_callback(&self, wanted_kbps: u32, cb: Arc<dyn Fn(u32) + Send + Sync>) {
        self.inner.rate.lock().unwrap_or_else(|e| e.into_inner()).wanted = wanted_kbps;
        *self.inner.rate_cb.lock().unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Takes the client's bitrate and returns what the encoder may use now.
    fn allowed_bitrate(&self, wanted_kbps: u32) -> u32 {
        let mut rate = self.inner.rate.lock().unwrap_or_else(|e| e.into_inner());
        rate.wanted = wanted_kbps;
        rate.target()
    }

    pub fn set_idr_callback(&self, cb: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut g) = self.inner.idr_cb.lock() {
            *g = Some(cb);
        }
    }

    /// Clears any transient congestion cap (e.g. after switching transports or displays)
    /// and notifies the encoder if the allowed bitrate increased back to `wanted`.
    pub fn reset_rate_limit(&self) {
        let next = self
            .inner
            .rate
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reset_limit();
        if let Some(kbps) = next {
            if let Some(cb) = self.inner.rate_cb.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                cb(kbps);
            }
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
        drop(g);
        self.reset_rate_limit();
        old
    }

    pub fn set_fec_group_size(&self, group_size: u8) {
        self.inner.fec_group_size.store(group_size, Ordering::Relaxed);
    }

    pub fn set_target_fps(&self, fps: u32) {
        self.inner
            .target_fps
            .store(fps.clamp(15, 240), Ordering::Relaxed);
    }

    /// Immediately resend specific cached data shards on NACK receipt without generating a heavy IDR.
    pub fn retransmit_shards(&self, frame_id: u32, shard_indices: &[u16]) -> usize {
        let pkts: Vec<Bytes> = {
            let Ok(ring) = self.inner.retransmit_ring.lock() else {
                return 0;
            };
            let Some((_, shards)) = ring.iter().rev().find(|(fid, _)| *fid == frame_id) else {
                return 0;
            };
            shard_indices
                .iter()
                .take(24)
                .filter_map(|&idx| shards.get(idx as usize).cloned())
                .collect()
        };
        if pkts.is_empty() {
            return 0;
        }
        let conn = self
            .inner
            .conn
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mut sent = 0usize;
        for pkt in pkts {
            if conn.send_datagram(pkt).is_ok() {
                sent += 1;
            } else {
                break;
            }
        }
        sent
    }

    pub fn next_frame_id(&self) -> u32 {
        self.inner.frame_seq.fetch_add(1, Ordering::Relaxed)
    }

    /// Enqueue an encoded video frame non-blockingly from the hardware encoder callback thread.
    /// Never stalls DXGI/NVENC/VideoToolbox capture while QUIC packetization & pacing run on Tokio.
    pub fn send_video_frame(&self, mut meta: VideoFrameMeta, payload: &[u8]) -> Result<(), String> {
        if meta.frame_id == 0 {
            meta.frame_id = self.next_frame_id();
        } else {
            let next = meta.frame_id.wrapping_add(1).max(1);
            self.inner.frame_seq.fetch_max(next, Ordering::Relaxed);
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

    /// A keyframe is still on its way. Another one would only delay both.
    pub fn keyframe_on_its_way(&self) -> bool {
        self.inner
            .keyframe_busy_until
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some_and(|until| Instant::now() < until)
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
    pub membership: Option<Arc<fastdesk_workspace_sync::policy::Policy>>,
}

#[derive(Default)]
struct HostClipboardEchoState {
    last_written_os_seq: Option<u64>,
    last_synced_sha: Option<[u8; 32]>,
    last_written_sha: Option<[u8; 32]>,
}

struct ActiveHostSession {
    session_id: u64,
    client_ep_id: String,
    client_name: String,
    knows_takeover: bool,
    spec: StreamSpec,
    sink: CoreFrameSink,
    encoder: Arc<Box<dyn CoreEncoderSession>>,
    ctrl_send: Arc<AsyncMutex<SendStream>>,
    input_deduper: Arc<Mutex<HostInputDeduper>>,
    active_conn: Arc<RwLock<Connection>>,
    clip_echo: Arc<Mutex<HostClipboardEchoState>>,
    clip_op_lock: Arc<AsyncMutex<()>>,
    clip_sync_hint: Arc<Notify>,
    clip_stop: Arc<AtomicBool>,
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

    /// Whether a device is watching this computer right now.
    pub async fn has_session(&self) -> bool {
        self.active.lock().await.is_some() || !self.aux_sessions.lock().await.is_empty()
    }

    pub async fn stop_active_session(&self) {
        {
            let mut aux = self.aux_sessions.lock().await;
            for (_, sess) in aux.drain() {
                sess.clip_stop.store(true, Ordering::Release);
                sess.clip_sync_hint.notify_one();
                sess.encoder.stop();
            }
        }
        let mut g = self.active.lock().await;
        if let Some(sess) = g.take() {
            sess.clip_stop.store(true, Ordering::Release);
            sess.clip_sync_hint.notify_one();
            sess.encoder.stop();
        }
        self.backend.release_idle_display();
    }

    /// Handle a single accepted `iroh` QUIC connection whose ALPN is `CORE_ALPN`.
    pub async fn handle_connection(self: Arc<Self>, conn: Connection, host_ep_bytes: [u8; 32]) {
        let started = Instant::now();
        let from: String = conn.remote_id().to_string().chars().take(8).collect();
        let path = fastdesk_p2p::tunnel::inspect_connection_path(&conn);
        let way = match (path.is_relay, path.over_tcp) {
            (true, true) => "relay over TCP",
            (true, false) => "relay over UDP",
            _ => &path.link_mode,
        };
        fastdesk_p2p::diag::note(&format!("host {from} connected, {way}"));
        self.serve(conn.clone(), host_ep_bytes).await;
        let reason = tokio::time::timeout(Duration::from_millis(300), conn.closed()).await;
        fastdesk_p2p::diag::note(&format!(
            "host {from} ended after {} ms: {}",
            started.elapsed().as_millis(),
            reason.map_or("still open".into(), |r| r.to_string())
        ));
    }

    async fn serve(self: Arc<Self>, conn: Connection, host_ep_bytes: [u8; 32]) {
        let remote_ep = conn.remote_id();
        let remote_ep_str = remote_ep.to_string();

        // 1. Accept Stream 0 (Control + 1-RTT Workspace HMAC Auth)
        let Ok(Ok((mut ctrl_send, mut ctrl_recv))) =
            tokio::time::timeout(Duration::from_secs(6), conn.accept_bi()).await
        else {
            conn.close(1u32.into(), b"hello_timeout");
            return;
        };

        let Ok(mut hello) = tokio::time::timeout(
            Duration::from_secs(5),
            read_json_frame::<_, ClientHello>(&mut ctrl_recv),
        )
        .await
        .unwrap_or_else(|_| Err("hello read timeout".into()))
        else {
            conn.close(2u32.into(), b"bad_hello");
            return;
        };

        let hello_at = Instant::now();
        if !self.is_enabled() {
            reject_and_close(
                &conn,
                &mut ctrl_send,
                &ServerHello {
                    accepted: false,
                    reject_reason: HOST_PAUSED.into(),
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
                3,
                b"host_paused",
            )
            .await;
            return;
        }

        let (auth_key, mut allowed, membership) = {
            let g = self.cfg.read().unwrap_or_else(|e| e.into_inner());
            (g.auth_key, g.allowed_clients.clone(), g.membership.clone())
        };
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
        let guest_session = if !auth_ok && hello.protocol_version == CORE_PROTOCOL_VERSION && hello.resume_session_id.is_none() {
            tag_bytes.and_then(|tag| crate::guest::consume(&hex::encode(host_ep_bytes), |pass| {
                verify_tunnel_hmac(pass, remote_ep.as_bytes(), &host_ep_bytes, hello.timestamp_secs, now_unix_secs(), &tag)
            }))
        } else { None };
        let guest = guest_session.is_some();
        let mut standing = Standing::Member;
        if guest {
            hello.unlock_password = None;
            hello.requested.display_mode = DisplayMode::Physical;
            hello.requested.virtual_display = false;
            hello.requested.privacy_screen = false;
            hello.requested.target_display_id = None;
            hello.requested.dpi_percent = None;
            hello.requested.secondary_display = false;
            allowed = None;
        } else if let Some(policy) = membership.as_ref() {
            // Only a client that knows the workspace key may make the host fetch the list.
            let patience = if auth_ok { VERIFY_PATIENCE } else { Duration::ZERO };
            standing = policy.verify(&remote_ep_str, patience).await;
            if standing != Standing::Member {
                allowed = Some(HashSet::new());
            }
        }

        if let Some(allowset) = allowed {
            if !allowset.contains(&remote_ep_str) {
                let unverified = standing == Standing::Unverified;
                fastdesk_p2p::diag::note(&format!(
                    "host {} turned away: {standing:?}, key accepted {auth_ok}",
                    remote_ep_str.chars().take(8).collect::<String>()
                ));
                reject_and_close(
                    &conn,
                    &mut ctrl_send,
                    &ServerHello {
                        accepted: false,
                        reject_reason: if unverified {
                            "这台电脑还没核对完设备列表，请稍后再试".into()
                        } else {
                            "设备未获授权，或设备列表需要更新".into()
                        },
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
                    if unverified { CLOSE_UNVERIFIED } else { 3 },
                    if unverified { b"roster_unverified" } else { b"not_allowlisted" },
                )
                .await;
                return;
            }
        }

        if (!auth_ok && !guest) || hello.protocol_version != CORE_PROTOCOL_VERSION {
            reject_and_close(
                &conn,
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
                4,
                b"auth_rejected",
            )
            .await;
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
            input_deduper,
            active_conn_arc,
            clip_echo,
            clip_op_lock,
            clip_sync_hint,
            clip_stop,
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
                    let enc_rate = Arc::clone(&enc_arc);
                    let rate_cb = Arc::new(move |kbps| drop(enc_rate.set_bitrate(kbps)));
                    sink.set_rate_callback(neg.bitrate_kbps, rate_cb);
                    let ctrl_arc = Arc::new(AsyncMutex::new(ctrl_send));
                    let deduper = Arc::new(Mutex::new(HostInputDeduper::default()));
                    let conn_arc = Arc::new(RwLock::new(conn.clone()));
                    let echo = Arc::new(Mutex::new(HostClipboardEchoState::default()));
                    let op_lock = Arc::new(AsyncMutex::new(()));
                    let hint = Arc::new(Notify::new());
                    let cstop = Arc::new(AtomicBool::new(false));
                    aux_guard.insert(
                        sid,
                        ActiveHostSession {
                            session_id: sid,
                            client_ep_id: remote_ep_str.clone(),
                            client_name: hello.client_name.clone(),
                            knows_takeover: hello.knows_takeover,
                            spec: neg.clone(),
                            sink: sink.clone(),
                            encoder: Arc::clone(&enc_arc),
                            ctrl_send: Arc::clone(&ctrl_arc),
                            input_deduper: Arc::clone(&deduper),
                            active_conn: Arc::clone(&conn_arc),
                            clip_echo: Arc::clone(&echo),
                            clip_op_lock: Arc::clone(&op_lock),
                            clip_sync_hint: Arc::clone(&hint),
                            clip_stop: Arc::clone(&cstop),
                        },
                    );
                    (
                        sid, false, neg, sink, enc_arc, ctrl_arc, None, false, false, deduper,
                        conn_arc, echo, op_lock, hint, cstop,
                    )
                }
                Err(e) => {
                    reject_and_close(
                        &conn,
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
                        5,
                        b"aux_backend_start_failed",
                    )
                    .await;
                    return;
                }
            }
        } else {
            let mut active_guard = self.active.lock().await;
            if guest && (active_guard.is_some() || !self.aux_sessions.lock().await.is_empty()) {
                conn.close(3u32.into(), b"host_busy");
                return;
            }
            let viewer = active_guard.as_ref().filter(|s| s.client_ep_id != remote_ep_str);
            if let Some(viewer) = viewer.filter(|_| hello.automatic) {
                let name = viewer.client_name.clone();
                drop(active_guard);
                let _ = write_json_frame(
                    &mut ctrl_send,
                    &ServerHello {
                        accepted: false,
                        reject_reason: "另一台设备正在控制这台电脑".into(),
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
                close_taken_over(&conn, &name);
                return;
            }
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
                if let Ok(mut cg) = sess.active_conn.write() {
                    *cg = conn.clone();
                }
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
                    Arc::clone(&sess.input_deduper),
                    Arc::clone(&sess.active_conn),
                    Arc::clone(&sess.clip_echo),
                    Arc::clone(&sess.clip_op_lock),
                    Arc::clone(&sess.clip_sync_hint),
                    Arc::clone(&sess.clip_stop),
                )
            } else {
                // New primary session: cleanly stop any orphaned aux sessions and prior primary first
                {
                    let mut aux = self.aux_sessions.lock().await;
                    for (_, s) in aux.drain() {
                        s.clip_stop.store(true, Ordering::Release);
                        s.clip_sync_hint.notify_one();
                        s.encoder.stop();
                    }
                }
                if let Some(old) = active_guard.take() {
                    old.clip_stop.store(true, Ordering::Release);
                    old.clip_sync_hint.notify_one();
                    old.encoder.stop_keeping_display();
                    if old.knows_takeover && old.client_ep_id != remote_ep_str {
                        let conn = old.active_conn.read().unwrap_or_else(|e| e.into_inner());
                        close_taken_over(&conn, &hello.client_name);
                    }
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
                        let enc_rate = Arc::clone(&enc_arc);
                        let rate_cb = Arc::new(move |kbps| drop(enc_rate.set_bitrate(kbps)));
                        sink.set_rate_callback(neg.bitrate_kbps, rate_cb);
                        let ctrl_arc = Arc::new(AsyncMutex::new(ctrl_send));
                        let deduper = Arc::new(Mutex::new(HostInputDeduper::default()));
                        let conn_arc = Arc::new(RwLock::new(conn.clone()));
                        let echo = Arc::new(Mutex::new(HostClipboardEchoState::default()));
                        let op_lock = Arc::new(AsyncMutex::new(()));
                        let hint = Arc::new(Notify::new());
                        let cstop = Arc::new(AtomicBool::new(false));
                        *active_guard = Some(ActiveHostSession {
                            session_id: sid,
                            client_ep_id: remote_ep_str.clone(),
                            client_name: hello.client_name.clone(),
                            knows_takeover: hello.knows_takeover,
                            spec: neg.clone(),
                            sink: sink.clone(),
                            encoder: Arc::clone(&enc_arc),
                            ctrl_send: Arc::clone(&ctrl_arc),
                            input_deduper: Arc::clone(&deduper),
                            active_conn: Arc::clone(&conn_arc),
                            clip_echo: Arc::clone(&echo),
                            clip_op_lock: Arc::clone(&op_lock),
                            clip_sync_hint: Arc::clone(&hint),
                            clip_stop: Arc::clone(&cstop),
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
                            deduper,
                            conn_arc,
                            echo,
                            op_lock,
                            hint,
                            cstop,
                        )
                    }
                    Err(e) => {
                        reject_and_close(
                            &conn,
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
                            5,
                            b"backend_start_failed",
                        )
                        .await;
                        return;
                    }
                }
            }
        };

        // 3. Send ServerHello on the newly established connection
        sink.set_target_fps(negotiated.fps);
        let displays = self.backend.list_displays();
        let active_display_id = encoder.active_display_id();
        let deferred_display_pending = if is_secondary {
            false
        } else {
            encoder.has_deferred_display()
        };
        if let Some(drop) = hello.last_drop.as_deref() {
            let drop: String = drop.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(160).collect();
            fastdesk_p2p::diag::note(&format!("host session {session_id} follows a lost one: {drop}"));
        }
        fastdesk_p2p::diag::note(&format!(
            "host {} session {session_id} ready {} ms after hello, resumed {resumed}, automatic {}, unlocked {pre_unlock_attempted}/{pre_unlock_ok}, aux {is_secondary}",
            remote_ep_str.chars().take(8).collect::<String>(),
            hello_at.elapsed().as_millis(),
            hello.automatic,
        ));
        let reply = ServerHello {
            accepted: true,
            reject_reason: String::new(),
            session_id,
            resumed,
            host_name: self.backend.host_name(),
            host_os: self.backend.host_os(),
            capabilities: {
                let mut caps = self.backend.capabilities();
                if guest {
                    caps.supports_clipboard = false;
                    caps.supports_virtual_display = false;
                    caps.supports_privacy_screen = false;
                    caps.supports_microphone = false;
                }
                caps
            },
            negotiated,
            displays,
            active_display_id,
            pre_unlock_attempted,
            pre_unlock_ok,
            deferred_display_pending,
        };
        {
            let mut w = ctrl_send_arc.lock().await;
            let _ = w.set_priority(8);
            if write_json_frame(&mut *w, &reply).await.is_err() {
                conn.close(6u32.into(), b"hello_reply_failed");
                return;
            }
        }

        let membership_watch = {
            let server = Arc::clone(&self);
            let connection = conn.clone();
            let endpoint = remote_ep_str.clone();
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_secs(1));
                loop {
                    tokio::select! {
                        _ = connection.closed() => break,
                        _ = tick.tick() => {
                            let permitted = if let Some(id) = guest_session { crate::guest::live(id) } else {
                                let cfg = server.cfg.read().unwrap_or_else(|e| e.into_inner());
                                cfg.membership.as_ref().is_none_or(|p| p.permits(&endpoint))
                                    && cfg.allowed_clients.as_ref().is_none_or(|set| set.contains(&endpoint))
                            };
                            if !permitted {
                                let unverified = guest_session.is_none()
                                    && server.cfg.read().unwrap_or_else(|e| e.into_inner()).membership.as_ref()
                                        .is_some_and(|p| p.standing(&endpoint) == Standing::Unverified);
                                if unverified {
                                    connection.close(CLOSE_UNVERIFIED.into(), b"roster_unverified");
                                } else {
                                    connection.close(3u32.into(), b"membership_no_longer_valid");
                                }
                                break;
                            }
                        }
                    }
                }
            })
        };

        // Close evicted connection asynchronously AFTER ServerHello & IDR are in flight!
        if let Some(old_conn) = prev_conn_to_close {
            tokio::spawn(async move {
                old_conn.close(0u32.into(), b"migrated_to_new_path");
            });
        }

        // 3b. Launch primary host->client clipboard watcher once per session when supported
        if !guest && !is_secondary && !resumed && self.backend.capabilities().supports_clipboard {
            Self::spawn_clipboard_watcher(
                Arc::clone(&self.backend),
                Arc::clone(&active_conn_arc),
                Arc::clone(&clip_echo),
                Arc::clone(&clip_op_lock),
                Arc::clone(&clip_sync_hint),
                Arc::clone(&clip_stop),
            );
        }

        // 4. Spawn Stream 1 binary input & native clipboard uni-stream acceptor for this connection
        let backend_in = Arc::clone(&self.backend);
        let enc_in = Arc::clone(&encoder);
        let conn_in = conn.clone();
        let deduper_in = Arc::clone(&input_deduper);
        let clip_echo_in = Arc::clone(&clip_echo);
        let clip_op_in = Arc::clone(&clip_op_lock);
        let ctrl_ack_base = Arc::clone(&ctrl_send_arc);
        let latest_seq_in = Arc::new(AtomicU64::new(0));
        let ack_notify = Arc::new(Notify::new());
        let latest_seq_ack = Arc::clone(&latest_seq_in);
        let ack_notify_rx = Arc::clone(&ack_notify);
        let ctrl_input_ack = Arc::clone(&ctrl_send_arc);
        let input_ack_task = tokio::spawn(async move {
            let mut sent_ack = 0u64;
            loop {
                ack_notify_rx.notified().await;
                tokio::time::sleep(Duration::from_millis(12)).await;
                let latest = latest_seq_ack.load(Ordering::Acquire);
                if latest > sent_ack {
                    let mut w = ctrl_input_ack.lock().await;
                    if write_json_frame(&mut *w, &ControlMessage::InputAck { last_seq: latest })
                        .await
                        .is_ok()
                    {
                        sent_ack = latest;
                    }
                }
            }
        });
        let input_task = tokio::spawn(async move {
            while let Ok(mut recv_uni) = conn_in.accept_uni().await {
                let backend_c = Arc::clone(&backend_in);
                let enc_c = Arc::clone(&enc_in);
                let deduper_c = Arc::clone(&deduper_in);
                let clip_echo_c = Arc::clone(&clip_echo_in);
                let clip_op_c = Arc::clone(&clip_op_in);
                let ctrl_clip_c = Arc::clone(&ctrl_ack_base);
                let latest_seq_c = Arc::clone(&latest_seq_in);
                let ack_notify_c = Arc::clone(&ack_notify);
                tokio::spawn(async move {
                    let mut magic = [0u8; 1];
                    if recv_uni.read_exact(&mut magic).await.is_err() {
                        return;
                    }
                    if magic[0] == MAGIC_CLIPBOARD_STREAM {
                        if guest { return; }
                        if let Ok(pkt) = read_clipboard_stream_after_magic(&mut recv_uni).await {
                            if backend_c.capabilities().supports_clipboard {
                                let _clip_guard = clip_op_c.lock().await;
                                let b_write = Arc::clone(&backend_c);
                                let data_vec = pkt.data.to_vec();
                                let kind = pkt.kind;
                                let write_res = tokio::task::spawn_blocking(move || {
                                    b_write.write_host_clipboard(kind, &data_vec)
                                })
                                .await
                                .unwrap_or_else(|e| Err(format!("clipboard write join: {e}")));
                                match write_res {
                                    Ok((written_sha, post_seq)) => {
                                        if let Ok(mut echo) = clip_echo_c.lock() {
                                            echo.last_written_os_seq = post_seq;
                                            echo.last_synced_sha = Some(pkt.sha256);
                                            echo.last_written_sha = Some(written_sha);
                                        }
                                        let mut w = ctrl_clip_c.lock().await;
                                        let _ = write_json_frame(
                                            &mut *w,
                                            &ControlMessage::ClipboardAck {
                                                sha256: hex::encode(pkt.sha256),
                                            },
                                        )
                                        .await;
                                    }
                                    Err(err) => {
                                        eprintln!(
                                            "[FastDesk Core] write_host_clipboard failed (kind={kind}, len={}): {err}",
                                            pkt.data.len()
                                        );
                                    }
                                }
                            }
                        }
                        return;
                    }

                    let mut next_first = Some(magic[0]);
                    loop {
                        let tag = match next_first.take() {
                            Some(b) => b,
                            None => {
                                let mut b = [0u8; 1];
                                if recv_uni.read_exact(&mut b).await.is_err() {
                                    break;
                                }
                                b[0]
                            }
                        };
                        let Ok((seq_opt, ev)) =
                            CoreInputEvent::read_from_with_first_byte(tag, &mut recv_uni).await
                        else {
                            break;
                        };
                        let accept = deduper_c
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .accept(seq_opt);
                        if accept {
                            if !enc_c.handle_input(ev) {
                                backend_c.handle_input(ev);
                            }
                            if let Some(seq) = seq_opt {
                                latest_seq_c.store(seq, Ordering::Release);
                                ack_notify_c.notify_one();
                            }
                        }
                    }
                });
            }
        });

        // 4b. Spawn fast NACK + uplink microphone datagram responder
        let conn_nack = conn.clone();
        let sink_nack = sink.clone();
        let enc_mic = Arc::clone(&encoder);
        let nack_task = tokio::spawn(async move {
            while let Ok(raw) = conn_nack.read_datagram().await {
                match parse_media_datagram(raw) {
                    Some(ParsedMediaDatagram::VideoNack(nack)) => {
                        let _ = sink_nack.retransmit_shards(nack.frame_id, &nack.missing_shards);
                    }
                    Some(ParsedMediaDatagram::MicAudio(pkt)) if !guest => {
                        if let Some(pcm) = decode_mic_audio_pcm16(&pkt) {
                            enc_mic.push_mic_audio(pkt.sample_rate, pkt.channels, &pcm);
                        }
                    }
                    _ => {}
                }
            }
        });

        // 4c. While a phone types, tell it where the pointer and the caret are.
        let watch_pointer = Arc::new(AtomicBool::new(false));
        let pointer_task = {
            let (on, encoder, ctrl) = (Arc::clone(&watch_pointer), Arc::clone(&encoder), Arc::clone(&ctrl_send_arc));
            tokio::spawn(async move {
                let mut last = None;
                loop {
                    tokio::time::sleep(POINTER_INTERVAL).await;
                    if !on.load(Ordering::Relaxed) {
                        last = None;
                        continue;
                    }
                    let source = Arc::clone(&encoder);
                    let Ok(spot) = tokio::task::spawn_blocking(move || source.pointer()).await else { break };
                    if spot == last { continue; }
                    last = spot;
                    let Some(PointerSpot { at: (x, y), caret }) = spot else { continue };
                    let mut w = ctrl.lock().await;
                    if write_json_frame(&mut *w, &ControlMessage::PointerAt { x, y, caret }).await.is_err() { break; }
                }
            })
        };

        // 5. Pump Stream 0 live control messages
        let mut disconnect_requested = false;
        let mut lock_on_disconnect = false;
        let promote_busy = Arc::new(AtomicBool::new(false));
        while let Ok(msg) = read_json_frame::<_, ControlMessage>(&mut ctrl_recv).await {
            if guest && !matches!(&msg, ControlMessage::Ping {..} | ControlMessage::ForceIdr {..}
                | ControlMessage::Disconnect {..} | ControlMessage::SetBitrate {..} | ControlMessage::SetFec {..}) {
                continue;
            }
            match msg {
                ControlMessage::SetBitrate { bitrate_kbps } => {
                    if encoder.set_bitrate(sink.allowed_bitrate(bitrate_kbps)).is_ok() {
                        let mut w = ctrl_send_arc.lock().await;
                        let _ = write_json_frame(
                            &mut *w,
                            &ControlMessage::BitrateApplied { bitrate_kbps },
                        )
                        .await;
                    }
                }
                ControlMessage::WatchPointer { enabled } => watch_pointer.store(enabled, Ordering::Relaxed),
                ControlMessage::SetMicrophone { enabled } => {
                    let enc_m = Arc::clone(&encoder);
                    let res = tokio::task::spawn_blocking(move || enc_m.set_microphone(enabled))
                        .await
                        .unwrap_or_else(|e| Err(format!("set_microphone join error: {e}")));
                    let (active, device_name, message) = match res {
                        Ok(name) => (enabled, name, String::new()),
                        Err(err) => (false, String::new(), err),
                    };
                    let mut w = ctrl_send_arc.lock().await;
                    let _ = write_json_frame(
                        &mut *w,
                        &ControlMessage::MicrophoneStatus {
                            active,
                            device_name,
                            message,
                        },
                    )
                    .await;
                }
                ControlMessage::ForceIdr { .. } => {
                    if !sink.keyframe_on_its_way() {
                        encoder.force_idr();
                    }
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
                            sink.set_target_fps(nfps);
                            sink.reset_rate_limit();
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
                            sink.set_target_fps(nfps);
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
                    lock_on_disconnect = !guest && lock_host;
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
                ControlMessage::ClipboardSyncHint { .. } => {
                    clip_sync_hint.notify_one();
                }
                ControlMessage::ClientTelemetry { .. }
                | ControlMessage::InputAck { .. }
                | ControlMessage::ClipboardAck { .. }
                | ControlMessage::Pong { .. }
                | ControlMessage::UnlockResult { .. }
                | ControlMessage::BitrateApplied { .. }
                | ControlMessage::DisplayChanged { .. }
                | ControlMessage::DisplayList { .. }
                | ControlMessage::PointerAt { .. }
                | ControlMessage::MicrophoneStatus { .. }
                | ControlMessage::EncoderStats { .. } => {}
            }
        }

        fastdesk_p2p::diag::note(&format!(
            "host session {session_id} stopped: {}",
            conn.close_reason().map_or("the control stream ended".into(), |r| r.to_string())
        ));
        membership_watch.abort();
        input_task.abort();
        input_ack_task.abort();
        nack_task.abort();
        pointer_task.abort();

        if is_secondary {
            let mut aux = self.aux_sessions.lock().await;
            if let Some(sess) = aux.remove(&session_id) {
                sess.clip_stop.store(true, Ordering::Release);
                sess.clip_sync_hint.notify_one();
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
                        aux_sess.clip_stop.store(true, Ordering::Release);
                        aux_sess.clip_sync_hint.notify_one();
                        aux_sess.encoder.stop();
                    }
                }
            }
            if let Some(sess) = active_guard.take() {
                sess.clip_stop.store(true, Ordering::Release);
                sess.clip_sync_hint.notify_one();
                let lock_host = disconnect_requested && lock_on_disconnect;
                // Display changes are unreliable on the lock screen, so restore before locking.
                // A guest's host user is likely at the machine and needs the monitors back at once.
                if lock_host || guest {
                    sess.encoder.stop();
                } else {
                    sess.encoder.stop_keeping_display();
                }
                self.backend.handle_input(CoreInputEvent::ResetInput);
                if lock_host {
                    self.backend.lock_host_screen();
                }
            }
        }
        conn.close(0u32.into(), b"session_ended");
    }

    fn spawn_clipboard_watcher(
        backend: Arc<B>,
        active_conn: Arc<RwLock<Connection>>,
        clip_echo: Arc<Mutex<HostClipboardEchoState>>,
        clip_op_lock: Arc<AsyncMutex<()>>,
        clip_sync_hint: Arc<Notify>,
        stop: Arc<AtomicBool>,
    ) {
        tokio::spawn(async move {
            let mut seq_counter = 1u64;
            let mut last_seen_os_seq = backend.host_clipboard_seq();
            let mut baseline_checked = last_seen_os_seq.is_some();

            while !stop.load(Ordering::Acquire) {
                tokio::select! {
                    _ = clip_sync_hint.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(50)) => {}
                }
                if stop.load(Ordering::Acquire) {
                    break;
                }

                let cur_os_seq = backend.host_clipboard_seq();
                let mut should_read = false;
                if let Some(seq) = cur_os_seq {
                    let suppressed = clip_echo
                        .lock()
                        .ok()
                        .and_then(|e| e.last_written_os_seq)
                        == Some(seq);
                    if !suppressed && last_seen_os_seq != Some(seq) {
                        should_read = true;
                    } else if suppressed {
                        last_seen_os_seq = Some(seq);
                    }
                } else {
                    should_read = true;
                }

                if !should_read {
                    continue;
                }

                let _guard = clip_op_lock.lock().await;
                if stop.load(Ordering::Acquire) {
                    break;
                }
                let cur_os_seq_locked = backend.host_clipboard_seq();
                if let Some(seq) = cur_os_seq_locked {
                    let suppressed_now = clip_echo
                        .lock()
                        .ok()
                        .and_then(|e| e.last_written_os_seq)
                        == Some(seq);
                    if suppressed_now {
                        last_seen_os_seq = Some(seq);
                        continue;
                    }
                }
                let b_read = Arc::clone(&backend);
                let item = tokio::task::spawn_blocking(move || b_read.read_host_clipboard())
                    .await
                    .ok()
                    .flatten();
                let Some((kind, sha256, data_bytes, read_seq)) = item else {
                    let post_seq = backend.host_clipboard_seq().or(cur_os_seq_locked);
                    if let Ok(mut echo) = clip_echo.lock() {
                        let seq_moved = post_seq
                            .map(|s| echo.last_written_os_seq != Some(s))
                            .unwrap_or(true);
                        if seq_moved {
                            echo.last_written_sha = None;
                            echo.last_written_os_seq = None;
                            echo.last_synced_sha = None;
                        }
                    }
                    if let Some(seq) = post_seq {
                        last_seen_os_seq = Some(seq);
                    }
                    baseline_checked = true;
                    continue;
                };

                if !baseline_checked {
                    baseline_checked = true;
                    if let Ok(mut echo) = clip_echo.lock() {
                        if echo.last_synced_sha.is_none() {
                            echo.last_synced_sha = Some(sha256);
                        }
                    }
                    last_seen_os_seq = read_seq.or(cur_os_seq_locked);
                    continue;
                }

                let is_echo = clip_echo
                    .lock()
                    .ok()
                    .map(|e| e.last_synced_sha == Some(sha256) || e.last_written_sha == Some(sha256))
                    .unwrap_or(false);
                if is_echo {
                    last_seen_os_seq = read_seq.or(cur_os_seq_locked);
                    continue;
                }

                let pkt = CoreClipboardPacket {
                    kind,
                    seq: seq_counter,
                    sha256,
                    data: Bytes::from(data_bytes),
                };
                let Ok(frame) = encode_clipboard_stream(&pkt) else {
                    last_seen_os_seq = read_seq.or(cur_os_seq_locked);
                    continue;
                };

                let conn = active_conn
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if let Ok(mut send) = conn.open_uni().await {
                    let _ = send.set_priority(2);
                    if send.write_all(&frame).await.is_ok() && send.finish().is_ok() {
                        seq_counter = seq_counter.saturating_add(1);
                        last_seen_os_seq = read_seq.or(cur_os_seq_locked);
                        if let Ok(mut echo) = clip_echo.lock() {
                            echo.last_synced_sha = Some(sha256);
                            // Host clipboard diverged from last client write; clear echo suppression so re-copying works later.
                            echo.last_written_sha = None;
                            echo.last_written_os_seq = None;
                        }
                    }
                }
            }
        });
    }
}

/// Client-side native FastDesk Core session with seamless hot path cutover.
pub struct CoreClientSession {
    pub server_hello: ServerHello,
    session_id: AtomicU64,
    auth_key: [u8; 32],
    client_ep_bytes: [u8; 32],
    client_name: String,
    client_os: OsKind,
    conn: Arc<RwLock<Connection>>,
    conn_gen: Arc<AtomicU64>,
    conn_broken: Arc<AtomicBool>,
    migrating: Arc<AtomicBool>,
    started_at: Instant,
    last_control_rx_ms: Arc<AtomicU64>,
    last_video_rx_ms: Arc<AtomicU64>,
    video_rx_rate: Arc<RxMeter>,
    ctrl_send: Arc<AsyncMutex<SendStream>>,
    input_send: Arc<AsyncMutex<SendStream>>,
    input_journal: Arc<Mutex<ClientInputJournal>>,
    pending_clip_acks: Arc<Mutex<Vec<(String, oneshot::Sender<()>)>>>,
    clipboard_tx: mpsc::Sender<CoreClipboardPacket>,
    clip_seq: AtomicU64,
    supports_input_seq: bool,
    pub supports_clipboard: bool,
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
    pub clipboard_rx: mpsc::Receiver<CoreClipboardPacket>,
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
        Self::attach_observed(
            conn,
            client_ep_bytes,
            auth_key,
            client_name,
            client_os,
            requested,
            unlock_password,
            || {},
        )
        .await
    }

    /// Report the completed ClientHello write without exposing its payload.
    #[allow(clippy::too_many_arguments)]
    pub async fn attach_observed(
        conn: Connection,
        client_ep_bytes: [u8; 32],
        auth_key: [u8; 32],
        client_name: String,
        client_os: OsKind,
        requested: StreamSpec,
        unlock_password: Option<String>,
        on_sent: impl FnOnce(),
    ) -> Result<(Self, CoreClientStreams), String> {
        let (server_hello, ctrl_send, ctrl_recv, input_send) = Self::handshake_on_conn(
            &conn,
            client_ep_bytes,
            &auth_key,
            &client_name,
            client_os,
            None,
            false,
            requested,
            unlock_password,
            on_sent,
        )
        .await?;

        let (video_tx, video_rx) = mpsc::channel(128);
        let (audio_tx, audio_rx) = mpsc::channel(64);
        let (control_tx, control_rx) = mpsc::channel(64);
        let (clipboard_tx, clipboard_rx) = mpsc::channel(16);
        let reassembler = Arc::new(Mutex::new(VideoReassembler::default()));
        let supports_input_seq = server_hello.capabilities.supports_input_seq;
        let supports_clipboard = server_hello.capabilities.supports_clipboard;
        let init_session_id = server_hello.session_id;

        let sess = Self {
            server_hello,
            session_id: AtomicU64::new(init_session_id),
            auth_key,
            client_ep_bytes,
            client_name,
            client_os,
            conn: Arc::new(RwLock::new(conn.clone())),
            conn_gen: Arc::new(AtomicU64::new(0)),
            conn_broken: Arc::new(AtomicBool::new(false)),
            migrating: Arc::new(AtomicBool::new(false)),
            started_at: Instant::now(),
            last_control_rx_ms: Arc::new(AtomicU64::new(0)),
            last_video_rx_ms: Arc::new(AtomicU64::new(0)),
            video_rx_rate: Arc::default(),
            ctrl_send: Arc::new(AsyncMutex::new(ctrl_send)),
            input_send: Arc::new(AsyncMutex::new(input_send)),
            input_journal: Arc::new(Mutex::new(ClientInputJournal::default())),
            pending_clip_acks: Arc::new(Mutex::new(Vec::new())),
            clipboard_tx,
            clip_seq: AtomicU64::new(1),
            supports_input_seq,
            supports_clipboard,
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
                clipboard_rx,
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
        automatic: bool,
        requested: StreamSpec,
        unlock_password: Option<String>,
        on_sent: impl FnOnce(),
    ) -> Result<(ServerHello, SendStream, RecvStream, SendStream), String> {
        let host_ep = conn.remote_id();
        let now = now_unix_secs();
        let hmac_tag = compute_tunnel_hmac(auth_key, &client_ep_bytes, host_ep.as_bytes(), now);
        let has_unlock = unlock_password.as_deref().map(|s| !s.is_empty()).unwrap_or(false);

        let (mut ctrl_send, mut ctrl_recv) = conn
            .open_bi()
            .await
            .map_err(|e| format!("open core control stream: {e}"))?;
        let _ = ctrl_send.set_priority(8);
        let hello = ClientHello {
            protocol_version: CORE_PROTOCOL_VERSION,
            client_name: client_name.to_string(),
            client_os,
            timestamp_secs: now,
            hmac_hex: hex::encode(hmac_tag),
            resume_session_id,
            requested,
            unlock_password,
            knows_takeover: true,
            automatic,
            last_drop: None,
        };
        write_json_frame(&mut ctrl_send, &hello).await?;
        on_sent();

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
        let _ = input_send.set_priority(10);

        Ok((server_hello, ctrl_send, ctrl_recv, input_send))
    }

    fn spawn_connection_readers(&self, conn: Connection, mut ctrl_recv: RecvStream) {
        let my_gen = self.conn_gen.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        let conn_ctrl = conn.clone();
        let gen_arc_ctrl = Arc::clone(&self.conn_gen);
        let broken_ctrl = Arc::clone(&self.conn_broken);
        let migrating_ctrl = Arc::clone(&self.migrating);
        let started_at_ctrl = self.started_at;
        let last_ctrl_rx = Arc::clone(&self.last_control_rx_ms);
        let ctrl_tx = self.control_tx.clone();
        let journal_ack = Arc::clone(&self.input_journal);
        let clip_acks = Arc::clone(&self.pending_clip_acks);
        let t_ctrl = tokio::spawn(async move {
            while let Ok(msg) = read_json_frame::<_, ControlMessage>(&mut ctrl_recv).await {
                last_ctrl_rx.store(
                    started_at_ctrl.elapsed().as_millis() as u64,
                    Ordering::Relaxed,
                );
                match msg {
                    ControlMessage::InputAck { last_seq } => {
                        if let Ok(mut j) = journal_ack.lock() {
                            j.ack(last_seq);
                        }
                    }
                    ControlMessage::ClipboardAck { sha256 } => {
                        if let Ok(mut waiters) = clip_acks.lock() {
                            let mut idx = 0;
                            while idx < waiters.len() {
                                if waiters[idx].0 == sha256 {
                                    let (_, tx) = waiters.remove(idx);
                                    let _ = tx.send(());
                                } else if waiters[idx].1.is_closed() {
                                    waiters.remove(idx);
                                } else {
                                    idx += 1;
                                }
                            }
                        }
                    }
                    other => {
                        if ctrl_tx.send(other).await.is_err() {
                            break;
                        }
                    }
                }
            }
            if gen_arc_ctrl.load(Ordering::Acquire) == my_gen
                && !migrating_ctrl.load(Ordering::Acquire)
                && !conn_ctrl.close_reason().as_ref().is_some_and(is_migrated_close)
            {
                broken_ctrl.store(true, Ordering::Release);
            }
        });

        let conn_dg = conn.clone();
        let gen_arc_dg = Arc::clone(&self.conn_gen);
        let broken_dg = Arc::clone(&self.conn_broken);
        let migrating_dg = Arc::clone(&self.migrating);
        let started_at_dg = self.started_at;
        let last_vid_dg = Arc::clone(&self.last_video_rx_ms);
        let vid_bytes_dg = Arc::clone(&self.video_rx_rate);
        let v_tx = self.video_tx.clone();
        let a_tx = self.audio_tx.clone();
        let reasm_dg = Arc::clone(&self.reassembler);
        let ctrl_send_idr = Arc::clone(&self.ctrl_send);
        let last_idr_dg = Arc::clone(&self.last_idr_req);
        let t_dg = tokio::spawn(async move {
            let mut nack_tick = tokio::time::interval(Duration::from_millis(2));
            nack_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut rtt_read: Option<Instant> = None;
            loop {
                tokio::select! {
                    biased;
                    dg_res = conn_dg.read_datagram() => {
                        let Ok(raw) = dg_res else {
                            if gen_arc_dg.load(Ordering::Acquire) == my_gen
                                && !migrating_dg.load(Ordering::Acquire)
                                && !conn_dg.close_reason().as_ref().is_some_and(is_migrated_close)
                            {
                                broken_dg.store(true, Ordering::Release);
                            }
                            break;
                        };
                        match parse_media_datagram(raw) {
                            Some(ParsedMediaDatagram::VideoShard { header, payload }) => {
                                last_vid_dg.store(
                                    started_at_dg.elapsed().as_millis() as u64,
                                    Ordering::Relaxed,
                                );
                                let (nacks, need_idr_reason, gap) = {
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
                                        let flen = frame.payload.len();
                                        if v_tx.try_send(frame).is_err() {
                                            g.mark_awaiting_keyframe();
                                            reason = Some("client_queue_full");
                                            break;
                                        }
                                        vid_bytes_dg.add(flen);
                                    }
                                    (ev.nacks, reason, g.keyframe_request_gap())
                                };
                                for nack in nacks {
                                    let _ = conn_dg.send_datagram(encode_video_nack_datagram(&nack));
                                }
                                if let Some(reason) = need_idr_reason {
                                    request_keyframe(reason, gap, &ctrl_send_idr, &last_idr_dg);
                                }
                            }
                            Some(ParsedMediaDatagram::Audio(pkt)) => {
                                let _ = a_tx.try_send(pkt);
                            }
                            Some(ParsedMediaDatagram::VideoNack(_))
                            | Some(ParsedMediaDatagram::MicAudio(_))
                            | None => {}
                        }
                    }
                    _ = nack_tick.tick() => {
                        let rtt = rtt_read
                            .is_none_or(|at| at.elapsed() >= Duration::from_millis(250))
                            .then(|| {
                                rtt_read = Some(Instant::now());
                                selected_rtt(&conn_dg)
                            })
                            .flatten();
                        let (nacks, need_idr, gap) = {
                            let mut g = reasm_dg.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(rtt) = rtt {
                                g.set_path_rtt(rtt);
                            }
                            let ev = g.poll_nacks();
                            (ev.nacks, ev.request_idr, g.keyframe_request_gap())
                        };
                        for nack in nacks {
                            let _ = conn_dg.send_datagram(encode_video_nack_datagram(&nack));
                        }
                        if need_idr {
                            request_keyframe("reassembler_timeout", gap, &ctrl_send_idr, &last_idr_dg);
                        }
                    }
                }
            }
        });

        let conn_uni = conn;
        let gen_arc_uni = Arc::clone(&self.conn_gen);
        let broken_uni = Arc::clone(&self.conn_broken);
        let migrating_uni = Arc::clone(&self.migrating);
        let started_at_uni = self.started_at;
        let last_vid_uni = Arc::clone(&self.last_video_rx_ms);
        let vid_bytes_uni = Arc::clone(&self.video_rx_rate);
        let v_tx_uni = self.video_tx.clone();
        let reasm_uni = Arc::clone(&self.reassembler);
        let ctrl_send_uni = Arc::clone(&self.ctrl_send);
        let last_idr_uni = Arc::clone(&self.last_idr_req);
        let clip_tx_uni = self.clipboard_tx.clone();
        let t_uni = tokio::spawn(async move {
            while let Ok(mut recv) = conn_uni.accept_uni().await {
                let v_tx_c = v_tx_uni.clone();
                let reasm_c = Arc::clone(&reasm_uni);
                let ctrl_c = Arc::clone(&ctrl_send_uni);
                let idr_gate = Arc::clone(&last_idr_uni);
                let clip_tx_c = clip_tx_uni.clone();
                let last_vid_task = Arc::clone(&last_vid_uni);
                let vid_bytes_task = Arc::clone(&vid_bytes_uni);
                tokio::spawn(async move {
                    let mut magic = [0u8; 1];
                    if recv.read_exact(&mut magic).await.is_err() {
                        return;
                    }
                    let push_frame = |frame: VideoFrame| -> Option<&'static str> {
                        last_vid_task.store(
                            started_at_uni.elapsed().as_millis() as u64,
                            Ordering::Relaxed,
                        );
                        let mut g = reasm_c.lock().unwrap_or_else(|e| e.into_inner());
                        let ev = g.push_external_frame(frame);
                        let mut reason = if ev.request_idr {
                            Some("uni_gap_loss")
                        } else {
                            None
                        };
                        for f in ev.frames {
                            let flen = f.payload.len();
                            if v_tx_c.try_send(f).is_err() {
                                g.mark_awaiting_keyframe();
                                reason = Some("uni_queue_full");
                                break;
                            }
                            vid_bytes_task.add(flen);
                        }
                        reason
                    };
                    let fire_idr = |reason: &'static str| {
                        let gap = reasm_c.lock().unwrap_or_else(|e| e.into_inner()).keyframe_request_gap();
                        request_keyframe(reason, gap, &ctrl_c, &idr_gate);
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
                    } else if magic[0] == MAGIC_CLIPBOARD_STREAM {
                        if let Ok(pkt) = read_clipboard_stream_after_magic(&mut recv).await {
                            let _ = clip_tx_c.send(pkt).await;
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
            if gen_arc_uni.load(Ordering::Acquire) == my_gen
                && !migrating_uni.load(Ordering::Acquire)
                && !conn_uni.close_reason().as_ref().is_some_and(is_migrated_close)
            {
                broken_uni.store(true, Ordering::Release);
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

    pub fn current_session_id(&self) -> u64 {
        self.session_id.load(Ordering::Acquire)
    }

    pub fn is_migrating(&self) -> bool {
        self.migrating.load(Ordering::Acquire)
    }

    pub fn is_connection_broken(&self) -> bool {
        if self.migrating.load(Ordering::Acquire) {
            return false;
        }
        if self.conn_broken.load(Ordering::Acquire) {
            return true;
        }
        self.current_connection()
            .close_reason()
            .is_some_and(|r| !is_migrated_close(&r))
    }

    /// The device that took over the host, if that is why this connection ended.
    pub fn taken_over_by(&self) -> Option<String> {
        self.current_connection().close_reason().as_ref().and_then(taken_over_by)
    }

    pub fn ms_since_last_control(&self) -> u64 {
        (self.started_at.elapsed().as_millis() as u64)
            .saturating_sub(self.last_control_rx_ms.load(Ordering::Relaxed))
    }

    pub fn ms_since_last_video(&self) -> u64 {
        (self.started_at.elapsed().as_millis() as u64)
            .saturating_sub(self.last_video_rx_ms.load(Ordering::Relaxed))
    }

    /// How much video arrived since the last call.
    pub fn take_video_rx(&self) -> RxRate {
        self.video_rx_rate.take()
    }

    /// Encode mono 16-bit PCM into a stateless IMA-ADPCM datagram and send it to the host mic.
    pub fn send_mic_pcm(&self, seq: u16, sample_rate: u32, pcm16: &[i16]) -> Result<(), String> {
        if pcm16.is_empty() {
            return Ok(());
        }
        let conn = self.conn.read().unwrap_or_else(|e| e.into_inner()).clone();
        if conn.close_reason().is_some() {
            return Err("connection closed".into());
        }
        let pkt = MicAudioPacket {
            seq,
            codec: MIC_CODEC_IMA_ADPCM,
            channels: 1,
            sample_rate,
            payload: encode_ima_adpcm_mono(pcm16),
        };
        conn.send_datagram(encode_mic_audio_datagram(&pkt))
            .map_err(|e| format!("send mic datagram: {e}"))
    }

    /// Reconnect or hot-migrate this live session onto a freshly dialed QUIC `new_conn`.
    ///
    /// Keeps `video_rx`, `audio_rx`, `control_rx`, and the native playback window intact.
    /// If the remote host restarted (`!new_hello.resumed`), cleanly resets `VideoReassembler`
    /// so frame sequence `1..` from the restarted host is accepted immediately without stalls.
    pub async fn reconnect_connection(
        &self,
        new_conn: Connection,
        updated_spec: StreamSpec,
        unlock_password: Option<String>,
        automatic: bool,
    ) -> Result<ServerHello, String> {
        struct MigratingGuard<'a>(&'a AtomicBool);
        impl Drop for MigratingGuard<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        self.migrating.store(true, Ordering::Release);
        let _migrating_guard = MigratingGuard(&self.migrating);

        let (new_hello, new_ctrl_send, new_ctrl_recv, mut new_input_send) =
            Self::handshake_on_conn(
                &new_conn,
                self.client_ep_bytes,
                &self.auth_key,
                &self.client_name,
                self.client_os,
                Some(self.current_session_id()),
                automatic,
                updated_spec,
                unlock_password,
                || {},
            )
            .await?;

        self.session_id
            .store(new_hello.session_id, Ordering::Release);

        let mut input_guard = self.input_send.lock().await;
        let _ = new_input_send.set_priority(10);
        if !new_hello.resumed {
            if let Ok(mut g) = self.reassembler.lock() {
                g.reset_for_new_stream();
            }
            if let Ok(mut j) = self.input_journal.lock() {
                *j = ClientInputJournal::default();
            }
        } else if self.supports_input_seq {
            let replay = self
                .input_journal
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pending_replay();
            if !replay.is_empty() {
                let mut rbuf = BytesMut::with_capacity(replay.len() * 16);
                for (seq, ev) in replay {
                    ev.encode_sequenced_into(seq, &mut rbuf);
                }
                let _ = new_input_send.write_all(&rbuf).await;
            }
        }

        let old_conn = {
            let mut g = self.conn.write().unwrap_or_else(|e| e.into_inner());
            std::mem::replace(&mut *g, new_conn.clone())
        };
        *self.ctrl_send.lock().await = new_ctrl_send;
        *input_guard = new_input_send;
        drop(input_guard);

        let now_ms = self.started_at.elapsed().as_millis() as u64;
        self.last_control_rx_ms.store(now_ms, Ordering::Relaxed);
        self.last_video_rx_ms.store(now_ms, Ordering::Relaxed);
        self.conn_broken.store(false, Ordering::Release);
        self.spawn_connection_readers(new_conn, new_ctrl_recv);

        tokio::spawn(async move {
            old_conn.close(0u32.into(), b"client_hot_switched");
        });

        Ok(new_hello)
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
        // Changing the route must not take the computer from another device.
        self.reconnect_connection(new_conn, updated_spec, None, true)
            .await
    }

    pub fn current_connection(&self) -> Connection {
        self.conn.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn unacked_input_count(&self) -> usize {
        self.input_journal
            .lock()
            .map(|j| j.unacked_len())
            .unwrap_or(0)
    }

    pub async fn send_control(&self, msg: ControlMessage) -> Result<(), String> {
        let mut w = self.ctrl_send.lock().await;
        write_json_frame(&mut *w, &msg).await
    }

    pub async fn send_clipboard_raw(
        &self,
        kind: u8,
        sha256: [u8; 32],
        data: Bytes,
        wait_ack: Option<Duration>,
    ) -> Result<bool, String> {
        if !self.supports_clipboard {
            return Err("对端主机暂不支持原生剪贴板通道".into());
        }
        let seq = self.clip_seq.fetch_add(1, Ordering::Relaxed);
        let pkt = CoreClipboardPacket {
            kind,
            seq,
            sha256,
            data,
        };
        let frame = encode_clipboard_stream(&pkt)?;
        let sha_hex = hex::encode(sha256);
        let ack_rx = wait_ack.map(|_| {
            let (tx, rx) = oneshot::channel();
            if let Ok(mut waiters) = self.pending_clip_acks.lock() {
                waiters.retain(|(_, s)| !s.is_closed());
                if waiters.len() >= 8 {
                    waiters.remove(0);
                }
                waiters.push((sha_hex.clone(), tx));
            }
            rx
        });

        let conn = self.current_connection();
        let mut send = conn
            .open_uni()
            .await
            .map_err(|e| format!("open clipboard stream: {e}"))?;
        let _ = send.set_priority(2);
        send.write_all(&frame)
            .await
            .map_err(|e| format!("send clipboard frame: {e}"))?;
        let _ = send.finish();

        if let (Some(dur), Some(rx)) = (wait_ack, ack_rx) {
            let acked = matches!(tokio::time::timeout(dur, rx).await, Ok(Ok(())));
            if let Ok(mut waiters) = self.pending_clip_acks.lock() {
                waiters.retain(|(s, tx)| s != &sha_hex && !tx.is_closed());
            }
            return Ok(acked);
        }
        Ok(false)
    }

    pub async fn send_input(&self, event: CoreInputEvent) -> Result<(), String> {
        self.send_input_batch(&[event]).await
    }

    pub async fn send_input_batch(&self, events: &[CoreInputEvent]) -> Result<(), String> {
        if events.is_empty() {
            return Ok(());
        }
        let entries: Vec<(Option<u64>, CoreInputEvent)> = if self.supports_input_seq {
            self.input_journal
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .record_batch(events)
        } else {
            coalesce_input_slice(events)
                .into_iter()
                .map(|e| (None, e))
                .collect()
        };
        let mut buf = BytesMut::with_capacity(entries.len() * 16);
        for &(seq_opt, ev) in &entries {
            if let Some(seq) = seq_opt {
                ev.encode_sequenced_into(seq, &mut buf);
            } else {
                ev.encode_into(&mut buf);
            }
        }
        let mut w = self.input_send.lock().await;
        if w.write_all(&buf).await.is_ok() {
            return Ok(());
        }

        // Input uni-stream broke during a network blip or concurrent hot-switch:
        // open a fresh priority-10 uni-stream on current_connection() and replay all unacked!
        let conn = self.current_connection();
        let mut fresh = conn
            .open_uni()
            .await
            .map_err(|e| format!("reopen input stream: {e}"))?;
        let _ = fresh.set_priority(10);
        if self.supports_input_seq {
            let replay = self
                .input_journal
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pending_replay();
            let mut rbuf = BytesMut::with_capacity(replay.len() * 16 + entries.len() * 12);
            for (seq, ev) in replay {
                ev.encode_sequenced_into(seq, &mut rbuf);
            }
            for &(seq_opt, ev) in &entries {
                if seq_opt.is_none() {
                    ev.encode_into(&mut rbuf);
                }
            }
            fresh
                .write_all(&rbuf)
                .await
                .map_err(|e| format!("replay input batch: {e}"))?;
        } else {
            fresh
                .write_all(&buf)
                .await
                .map_err(|e| format!("retry input batch: {e}"))?;
        }
        *w = fresh;
        Ok(())
    }

    /// Snapshot and reset recent frame loss in parts-per-million for ABR control.
    pub fn take_loss_ppm(&self) -> u32 {
        self.reassembler
            .lock()
            .map(|mut g| g.take_loss_ppm())
            .unwrap_or(0)
    }

    /// Cumulative `(nack_recovered_frames, idr_requests_sent)` for live smoothness telemetry.
    pub fn smoothness_stats(&self) -> (u64, u64) {
        self.reassembler
            .lock()
            .map(|g| g.smoothness_stats())
            .unwrap_or((0, 0))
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
        // Closing a QUIC connection drops stream data the host has not received yet, which used to lose
        // `Disconnect` (and with it "lock on disconnect"). Wait briefly until the host has it.
        let _ = tokio::time::timeout(Duration::from_millis(200), async {
            let mut w = self.ctrl_send.lock().await;
            write_json_frame(&mut *w, &ControlMessage::Disconnect { lock_host }).await?;
            w.finish().map_err(|e| e.to_string())?;
            w.stopped().await.map(|_| ()).map_err(|e| e.to_string())
        })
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

    #[test]
    fn a_full_send_queue_lowers_the_bitrate_and_an_empty_one_restores_it() {
        let (mut rate, t) = (RateLimit { wanted: 10_000, ..Default::default() }, Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        let (short, long) = (Duration::from_millis(5), Duration::from_millis(200));
        assert_eq!(rate.observe(short, Some(9_000), at(0)), None);
        assert_eq!(rate.observe(long, None, at(50)), None);
        assert_eq!(rate.observe(long, Some(3_000), at(100)), Some(1_800));
        assert_eq!(rate.observe(long, Some(2_000), at(200)), None, "give a change time to work");
        assert_eq!(rate.observe(long, Some(100), at(600)), Some(MIN_KBPS));
        assert_eq!(rate.observe(short, Some(100), at(700)), None);
        let steps = (2..30).filter_map(|s| rate.observe(short, Some(0), at(s * 1_000))).collect::<Vec<_>>();
        assert_eq!((steps[0], *steps.last().unwrap()), (500, 10_000));
        assert!(rate.limit.is_none());
    }

    #[test]
    fn a_new_connection_finds_its_rate_quickly_and_a_short_wait_costs_nothing() {
        let (mut rate, t) = (RateLimit { wanted: 4_000, ..Default::default() }, Instant::now());
        let at = |ms| t + Duration::from_millis(ms);
        let (short, long) = (Duration::from_millis(5), Duration::from_millis(200));
        // The first keyframe meets a small window, which says little about the line.
        assert_eq!(rate.observe(long, Some(1_500), at(200)), Some(900));
        assert_eq!(rate.observe(short, Some(0), at(600)), Some(1_350));
        assert_eq!(rate.observe(short, Some(0), at(1_000)), Some(2_025));
        // BBR measures the round trip.
        let pause = Duration::from_millis(140);
        assert_eq!(rate.observe(pause, Some(1_500), at(1_100)), None);
        assert_eq!(rate.observe(pause, Some(1_500), at(1_200)), None);
        assert_eq!(rate.observe(short, Some(0), at(1_250)), None);
        assert_eq!(rate.observe(pause, Some(1_500), at(1_300)), None);
        // It lasts, so the line is full. From here on the rate goes up slowly.
        assert_eq!(rate.observe(pause, Some(2_000), at(1_500)), Some(1_200));
        assert_eq!(rate.observe(short, Some(0), at(2_000)), None);
        assert_eq!(rate.observe(short, Some(0), at(2_500)), Some(1_500));
    }

    #[test]
    fn send_queue_reports_how_long_the_oldest_frame_has_waited() {
        let (mut q, t) = (SendQueue::default(), Instant::now());
        let ms = Duration::from_millis;
        assert_eq!(q.delay(0, t), ms(0));
        q.pushed(1_000, t);
        q.pushed(500, t + ms(16));
        assert_eq!(q.delay(1_500, t + ms(40)), ms(40));
        // Part of the first frame left, then all of it, then everything.
        assert_eq!(q.delay(600, t + ms(50)), ms(50));
        assert_eq!(q.delay(500, t + ms(60)), ms(44));
        assert_eq!(q.delay(0, t + ms(70)), ms(0));
        q.pushed(200, t + ms(80));
        assert_eq!(q.delay(200, t + ms(90)), ms(10));
    }

    #[test]
    fn a_still_picture_does_not_count_for_what_the_path_carries() {
        let (mut q, t) = (SendQueue::default(), Instant::now());
        let ms = Duration::from_millis;
        for i in 0..40 {
            q.delay(0, t + ms(i * 16));
            q.pushed(100, t + ms(i * 16));
        }
        // A window opens. The path takes 40 Mbps, which is 5 KB a millisecond.
        let opened = t + ms(640);
        q.delay(0, opened);
        q.pushed(1_000_000, opened);
        for i in 1..=8 {
            q.delay(1_000_000 - i * 16 * 5_000, opened + ms(i as u64 * 16));
        }
        assert_eq!(q.carried_kbps(), Some(40_000));
    }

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
                        bounds_width: 2560,
                        bounds_height: 1600,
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
                        bounds_width: if enabled { 1920 } else { 0 },
                        bounds_height: if enabled { 1080 } else { 0 },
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
                supports_input_seq: true,
                supports_clipboard: false,
                supports_pointer: true,
                supports_microphone: true,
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
        let transport_cfg = iroh::endpoint::QuicTransportConfig::builder()
            .stream_receive_window((16 * 1024 * 1024u32).into())
            .receive_window((32 * 1024 * 1024u32).into())
            .send_window(16 * 1024 * 1024)
            .datagram_receive_buffer_size(Some(4 * 1024 * 1024))
            .datagram_send_buffer_size(2 * 1024 * 1024)
            .max_concurrent_uni_streams(512u32.into())
            .build();
        let mut builder = Endpoint::builder(presets::Minimal).transport_config(transport_cfg);
        if let Some(a) = alpn {
            builder = builder.alpns(vec![a.to_vec()]);
        }
        builder.bind().await.expect("bind local iroh endpoint")
    }

    #[tokio::test]
    async fn a_picture_that_none_follows_is_sent_again() {
        let host = bind_local_endpoint(Some(b"t")).await;
        let phone = bind_local_endpoint(None).await;
        let (there, here) = tokio::join!(phone.connect(host.addr(), b"t"), async { host.accept().await.unwrap().await });
        let (there, sink) = (there.unwrap(), CoreFrameSink::new(here.unwrap(), 4));
        let send = |size: usize| {
            let meta = VideoFrameMeta { frame_id: 0, codec: VideoCodec::Hevc, flags: 0, capture_ts_us: 0 };
            sink.send_video_frame(meta, &vec![5; size]).unwrap();
        };
        // A movement of ten pictures, then one letter, then something larger.
        for _ in 0..10 {
            send(300);
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
        send(300);
        tokio::time::sleep(Duration::from_millis(150)).await;
        send(5_000);
        let mut seen: std::collections::BTreeMap<u32, usize> = Default::default();
        while let Ok(Ok(raw)) = tokio::time::timeout(Duration::from_millis(200), there.read_datagram()).await {
            if let Some(ParsedMediaDatagram::VideoShard { header, .. }) = parse_media_datagram(raw) {
                *seen.entry(header.frame_id).or_default() += 1;
            }
        }
        let (first, large) = (*seen.keys().next().unwrap(), seen.len() - 1);
        let counts: Vec<usize> = seen.into_values().collect();
        assert_eq!(counts.len(), 12, "from {first}");
        assert_eq!((&counts[..9], &counts[9..large]), (&[1; 9][..], &[3, 3][..]), "{counts:?}");
        assert!(counts[large] >= 5 && counts[large] <= 8, "{counts:?}");
    }

    #[tokio::test]
    async fn guest_link_authenticates_once_without_workspace_access() {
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
                membership: None,
                auth_key: keys.auth_key,
                allowed_clients: Some(HashSet::new()),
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

        let pass=[58;32];
        crate::guest::set(hex::encode(host_id_bytes),Some(pass)).unwrap();
        for i in 0..2 {
            let conn=client_ep.connect(host_addr.clone(),crate::CORE_ALPN).await.unwrap();
            let result=CoreClientSession::attach(conn,*client_ep.id().as_bytes(),pass,"guest".into(),OsKind::MacOS,StreamSpec::default()).await;
            if i==0{
                let (client,_)=result.unwrap();
                assert!(!client.supports_clipboard);
                assert_eq!(client.server_hello.negotiated.display_mode,DisplayMode::Physical);
                assert!(!client.server_hello.capabilities.supports_virtual_display);
                client.close(false).await;
            }else{
                assert!(result.is_err());
            }
        }
        assert_eq!(starts.load(Ordering::SeqCst),1);
        accept_task.abort();
        host_ep.close().await;
        client_ep.close().await;
    }

    /// Records how the server ends sessions: "keep", "stop", "lock" or "release".
    struct DisplayLogBackend {
        log: Arc<Mutex<Vec<&'static str>>>,
    }

    struct DisplayLogEncoder {
        log: Arc<Mutex<Vec<&'static str>>>,
    }

    impl CoreEncoderSession for DisplayLogEncoder {
        fn set_bitrate(&self, _bitrate_kbps: u32) -> Result<(), String> {
            Ok(())
        }
        fn force_idr(&self) {}
        fn set_display(
            &self,
            _w: u32,
            _h: u32,
            _fps: u32,
            _mode: DisplayMode,
            _dpi: Option<u32>,
            _target_id: Option<String>,
        ) -> Result<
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
        > {
            Err("unused".into())
        }
        fn set_privacy_screen(&self, _enabled: bool) -> Result<(), String> {
            Ok(())
        }
        fn pointer(&self) -> Option<PointerSpot> {
            Some(PointerSpot { at: (1, 2), caret: Some((3, 4)) })
        }
        fn stop(&self) {
            self.log.lock().unwrap().push("stop");
        }
        fn stop_keeping_display(&self) {
            self.log.lock().unwrap().push("keep");
        }
    }

    impl CoreMediaBackend for DisplayLogBackend {
        fn host_name(&self) -> String {
            "DisplayLog-Host".into()
        }
        fn host_os(&self) -> OsKind {
            OsKind::Windows
        }
        fn capabilities(&self) -> HostCapabilities {
            HostCapabilities {
                codecs: vec![VideoCodec::Hevc],
                supports_444: true,
                supports_10bit: true,
                supports_virtual_display: true,
                supports_privacy_screen: true,
                supports_dynamic_bitrate: true,
                supports_vfr: false,
                supports_input_seq: true,
                supports_clipboard: false,
                supports_pointer: true,
                supports_microphone: false,
            }
        }
        fn start_session(
            &self,
            spec: StreamSpec,
            _sink: CoreFrameSink,
        ) -> Result<(StreamSpec, Box<dyn CoreEncoderSession>), String> {
            Ok((
                spec,
                Box::new(DisplayLogEncoder {
                    log: Arc::clone(&self.log),
                }),
            ))
        }
        fn handle_input(&self, _event: CoreInputEvent) {}
        fn lock_host_screen(&self) {
            self.log.lock().unwrap().push("lock");
        }
        fn release_idle_display(&self) {
            self.log.lock().unwrap().push("release");
        }
    }

    #[tokio::test]
    async fn display_is_kept_only_when_a_quick_reconnect_is_expected() {
        let keys = derive_workspace_keys("core-proto-e2e-passphrase-2026").unwrap();
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;
        let log = Arc::new(Mutex::new(Vec::new()));
        let server = CoreHostServer::new(
            Arc::new(DisplayLogBackend {
                log: Arc::clone(&log),
            }),
            CoreHostConfig {
                membership: None,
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
                    tokio::spawn(async move { s.handle_connection(conn, host_id_bytes).await });
                }
            }
        });
        let connect = || async {
            let conn = client_ep
                .connect(host_ep.addr(), crate::CORE_ALPN)
                .await
                .unwrap();
            CoreClientSession::attach(
                conn,
                *client_ep.id().as_bytes(),
                keys.auth_key,
                "Mac-Client".into(),
                OsKind::MacOS,
                StreamSpec::default(),
            )
            .await
            .unwrap()
        };
        let expect = |want: Vec<&'static str>| {
            let log = Arc::clone(&log);
            async move {
                for _ in 0..100 {
                    if log.lock().unwrap().len() >= want.len() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                assert_eq!(std::mem::take(&mut *log.lock().unwrap()), want);
            }
        };

        // An ordinary disconnect may be followed by a reconnect.
        let (client, _streams) = connect().await;
        client.close(false).await;
        expect(vec!["keep"]).await;

        // "Disconnect and lock" restores the displays first, then locks.
        let (client, _streams) = connect().await;
        client.close(true).await;
        expect(vec!["stop", "lock"]).await;

        // A new viewer replacing the current one reuses its display.
        let (_old, _old_streams) = connect().await;
        let (client, _streams) = connect().await;
        expect(vec!["keep"]).await;
        client.close(false).await;
        expect(vec!["keep"]).await;

        // Turning the host off must not leave the monitors dark, with or without a session.
        server.stop_active_session().await;
        expect(vec!["release"]).await;
        let (_client, _streams) = connect().await;
        server.stop_active_session().await;
        expect(vec!["stop", "release"]).await;

        accept_task.abort();
        host_ep.close().await;
        client_ep.close().await;
    }

    #[tokio::test]
    async fn only_an_old_host_needs_the_compatible_engine() {
        let old = bind_local_endpoint(Some(b"fastdesk-tunnel/1")).await;
        let client = bind_local_endpoint(None).await;
        let error = tokio::time::timeout(Duration::from_secs(5), client.connect(old.addr(), crate::CORE_ALPN));
        let accept = async { old.accept().await.unwrap().await.err() };
        let (error, _) = tokio::join!(error, accept);
        assert!(core_unsupported(&format!("{:#}", error.unwrap().unwrap_err())));
        for retry in ["Core QUIC 连接超时", "Core 握手超时", "设备未获授权，或设备列表需要更新", "timed out"] {
            assert!(!core_unsupported(retry));
        }
    }

    #[tokio::test]
    async fn a_host_that_just_started_waits_for_its_device_list() {
        use fastdesk_workspace_sync::policy::Policy;
        let keys = derive_workspace_keys("core-proto-e2e-passphrase-2026").unwrap();
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;
        let policy = Arc::new(Policy::new("group".into(), Duration::from_secs(90), host_ep.id().to_string()));
        let server = CoreHostServer::new(
            Arc::new(DisplayLogBackend { log: Arc::default() }),
            CoreHostConfig { membership: Some(Arc::clone(&policy)), auth_key: keys.auth_key, allowed_clients: None },
        );
        let host_id = *host_ep.id().as_bytes();
        let ep_accept = host_ep.clone();
        tokio::spawn(async move {
            while let Some(inc) = ep_accept.accept().await {
                if let Ok(conn) = inc.await {
                    tokio::spawn(Arc::clone(&server).handle_connection(conn, host_id));
                }
            }
        });
        let attach = |key: [u8; 32]| {
            let (client_ep, addr) = (client_ep.clone(), host_ep.addr());
            async move {
                let conn = client_ep.connect(addr, crate::CORE_ALPN).await.unwrap();
                let started = Instant::now();
                let id = *client_ep.id().as_bytes();
                let result = CoreClientSession::attach(conn.clone(), id, key, "Mac".into(), OsKind::MacOS, StreamSpec::default()).await;
                assert!(result.is_err());
                let reason = tokio::time::timeout(Duration::from_secs(2), conn.closed()).await.unwrap();
                (started.elapsed(), reason.to_string())
            }
        };
        // The list never comes: the host asked for it, waited, and says that a retry may work.
        let (waited, reason) = attach(keys.auth_key).await;
        assert!(waited >= VERIFY_PATIENCE && waited < Duration::from_secs(9), "{waited:?}");
        assert!(reason.contains("roster_unverified"), "{reason}");
        tokio::time::timeout(Duration::from_millis(50), policy.wanted()).await.expect("nobody asked for the list");
        // A stranger cannot make it wait or fetch.
        let (waited, _) = attach([9; 32]).await;
        assert!(waited < Duration::from_secs(2), "{waited:?}");
        assert!(tokio::time::timeout(Duration::from_millis(50), policy.wanted()).await.is_err());
    }

    #[tokio::test]
    async fn the_pointer_is_reported_once_and_only_when_asked() {
        let keys = derive_workspace_keys("core-proto-e2e-passphrase-2026").unwrap();
        let (host_ep, phone_ep) = (bind_local_endpoint(Some(crate::CORE_ALPN)).await, bind_local_endpoint(None).await);
        let server = CoreHostServer::new(
            Arc::new(DisplayLogBackend { log: Arc::default() }),
            CoreHostConfig { membership: None, auth_key: keys.auth_key, allowed_clients: None },
        );
        let (host_id, ep) = (*host_ep.id().as_bytes(), host_ep.clone());
        let host = tokio::spawn(async move {
            let conn = ep.accept().await.unwrap().await.unwrap();
            server.handle_connection(conn, host_id).await
        });
        let conn = phone_ep.connect(host_ep.addr(), crate::CORE_ALPN).await.unwrap();
        let (phone, mut streams) = CoreClientSession::attach(
            conn, *phone_ep.id().as_bytes(), keys.auth_key, "Phone".into(), OsKind::MacOS, StreamSpec::default(),
        ).await.unwrap();
        let mut seen = async |ms| {
            let mut count = 0;
            let until = Instant::now() + Duration::from_millis(ms);
            while let Ok(Some(msg)) = tokio::time::timeout_at(until.into(), streams.control_rx.recv()).await {
                if let ControlMessage::PointerAt { x, y, caret } = msg {
                    assert_eq!((x, y, caret), (1, 2, Some((3, 4))));
                    count += 1;
                }
            }
            count
        };
        assert_eq!(seen(350).await, 0);
        phone.send_control(ControlMessage::WatchPointer { enabled: true }).await.unwrap();
        // It does not move, so it is sent once.
        assert_eq!(seen(600).await, 1);
        phone.send_control(ControlMessage::WatchPointer { enabled: false }).await.unwrap();
        assert_eq!(seen(350).await, 0);
        phone.close(false).await;
        host.abort();
    }

    #[tokio::test]
    async fn a_second_device_is_named_and_only_the_user_takes_control_back() {
        let keys = derive_workspace_keys("core-proto-e2e-passphrase-2026").unwrap();
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let (mac_ep, phone_ep) = (bind_local_endpoint(None).await, bind_local_endpoint(None).await);
        let server = CoreHostServer::new(
            Arc::new(DisplayLogBackend { log: Arc::default() }),
            CoreHostConfig { membership: None, auth_key: keys.auth_key, allowed_clients: None },
        );
        let host_id = *host_ep.id().as_bytes();
        let ep_accept = host_ep.clone();
        let accept_task = tokio::spawn(async move {
            while let Some(inc) = ep_accept.accept().await {
                if let Ok(conn) = inc.await {
                    let s = Arc::clone(&server);
                    tokio::spawn(async move { s.handle_connection(conn, host_id).await });
                }
            }
        });
        let dial = |ep: &iroh::Endpoint| {
            let (ep, addr) = (ep.clone(), host_ep.addr());
            async move { ep.connect(addr, crate::CORE_ALPN).await.unwrap() }
        };
        let attach = |ep: &iroh::Endpoint, name: &str| {
            let (conn, id, name) = (dial(ep), *ep.id().as_bytes(), name.to_string());
            async move {
                CoreClientSession::attach(conn.await, id, keys.auth_key, name, OsKind::MacOS, StreamSpec::default())
                    .await
                    .unwrap()
            }
        };
        let ended = |c: Connection| async move {
            tokio::time::timeout(Duration::from_secs(3), c.closed()).await.expect("still open")
        };

        let (mac, _mac_streams) = attach(&mac_ep, "MacBook").await;
        assert_eq!(mac.taken_over_by(), None);
        let (phone, _phone_streams) = attach(&phone_ep, "梁的 iPhone").await;
        ended(mac.current_connection()).await;
        assert!(mac.is_connection_broken());
        assert_eq!(mac.taken_over_by().as_deref(), Some("梁的 iPhone"));

        // An automatic retry, or a route change, leaves the phone alone.
        let retry = dial(&mac_ep).await;
        assert!(mac.reconnect_connection(retry.clone(), StreamSpec::default(), None, true).await.is_err());
        assert_eq!(turned_away_by(&retry).await.as_deref(), Some("梁的 iPhone"));
        assert!(phone.current_connection().close_reason().is_none());

        // The user can take it back.
        let manual = dial(&mac_ep).await;
        mac.reconnect_connection(manual, StreamSpec::default(), None, false).await.unwrap();
        assert_eq!(mac.taken_over_by(), None);
        ended(phone.current_connection()).await;
        assert_eq!(phone.taken_over_by().as_deref(), Some("MacBook"));

        // Nobody else is there: an automatic retry of a lost session works.
        mac.close(false).await;
        ended(mac.current_connection()).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let retry = dial(&phone_ep).await;
        phone.reconnect_connection(retry, StreamSpec::default(), None, true).await.unwrap();

        // The same device replacing its own session is not told that someone took over.
        let (again, _streams) = attach(&phone_ep, "梁的 iPhone").await;
        assert_eq!(phone.taken_over_by(), None);
        assert_eq!(again.taken_over_by(), None);

        // An older client would fight back, so it keeps its frozen picture.
        let old = dial(&mac_ep).await;
        let (mut send, mut recv) = old.open_bi().await.unwrap();
        let now = now_unix_secs();
        let tag = compute_tunnel_hmac(&keys.auth_key, mac_ep.id().as_bytes(), &host_id, now);
        write_json_frame(&mut send, &serde_json::json!({
            "protocol_version": CORE_PROTOCOL_VERSION, "client_name": "Old", "client_os": "macos",
            "timestamp_secs": now, "hmac_hex": hex::encode(tag), "requested": StreamSpec::default(),
        })).await.unwrap();
        let hello: ServerHello = read_json_frame(&mut recv).await.unwrap();
        assert!(hello.accepted);
        let (_phone, _streams) = attach(&phone_ep, "梁的 iPhone").await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(old.close_reason().is_none());

        accept_task.abort();
        host_ep.close().await;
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
                membership: None,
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
                membership: None,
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
                membership: None,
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
        let mut hello_sent = false;
        let (cli_ok, _st_ok) = CoreClientSession::attach_observed(
            conn_ok,
            *client_ep.id().as_bytes(),
            keys.auth_key,
            "Mac".into(),
            OsKind::MacOS,
            want,
            Some("pin-9527".into()),
            || hello_sent = true,
        )
        .await
        .expect("valid unlock password");
        assert!(hello_sent);
        assert!(cli_ok.server_hello.pre_unlock_attempted);
        assert!(cli_ok.server_hello.pre_unlock_ok);
        assert!(!cli_ok.server_hello.deferred_display_pending);
        assert_eq!(cli_ok.server_hello.negotiated.display_mode, DisplayMode::SuperScreen);
        cli_ok.close(false).await;

        accept_task.abort();
        client_ep.close().await;
        host_ep.close().await;
    }

    #[tokio::test]
    async fn e2e_ten_digit_burst_and_hot_switch_zero_drop_zero_dup() {
        let keys = derive_workspace_keys("core-proto-input-burst-2026").unwrap();
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;

        let inputs = Arc::new(Mutex::new(Vec::new()));
        let backend = Arc::new(MockBackend {
            starts: Arc::new(AtomicU32::new(0)),
            bitrate: Arc::new(AtomicU32::new(0)),
            idr_count: Arc::new(AtomicU32::new(0)),
            inputs: Arc::clone(&inputs),
            last_sink: Arc::new(Mutex::new(None)),
        });
        let server = CoreHostServer::new(
            Arc::clone(&backend),
            CoreHostConfig {
                membership: None,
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
                    tokio::spawn(async move { s.handle_connection(conn, host_id_bytes).await });
                }
            }
        });

        let host_addr = host_ep.addr();
        let conn_a = client_ep.connect(host_addr.clone(), crate::CORE_ALPN).await.unwrap();
        let (client, _streams) = CoreClientSession::attach(
            conn_a,
            *client_ep.id().as_bytes(),
            keys.auth_key,
            "Mac".into(),
            OsKind::MacOS,
            StreamSpec::default(),
        )
        .await
        .expect("attach");
        assert!(client.server_hello.capabilities.supports_input_seq);

        // First 5 digits (10 key events) interleaved with mouse motion
        let mut expected_keys = Vec::new();
        let mut batch1 = Vec::new();
        for vk in 0x31u16..=0x35u16 {
            batch1.push(CoreInputEvent::MouseMoveAbs {
                x: vk as i16,
                y: 100,
                ref_w: 1920,
                ref_h: 1080,
            });
            let d = CoreInputEvent::Key {
                vk,
                scancode: 0,
                down: true,
                mods: 0,
            };
            let u = CoreInputEvent::Key {
                vk,
                scancode: 0,
                down: false,
                mods: 0,
            };
            expected_keys.push(d);
            expected_keys.push(u);
            batch1.push(d);
            batch1.push(u);
        }
        client.send_input_batch(&batch1).await.unwrap();

        // Hot-switch immediately (replays any unacked while HostInputDeduper blocks duplicates!)
        let conn_b = client_ep.connect(host_addr, crate::CORE_ALPN).await.unwrap();
        client
            .hot_switch_connection(conn_b, StreamSpec::default())
            .await
            .expect("hot switch");

        // Break client's current input stream explicitly to also exercise stream-reset recovery
        {
            let mut w = client.input_send.lock().await;
            let _ = w.reset(1u32.into());
        }

        // Remaining 5 digits (6..=0 -> 10 more key events)
        let mut batch2 = Vec::new();
        for vk in [0x36u16, 0x37, 0x38, 0x39, 0x30] {
            let d = CoreInputEvent::Key {
                vk,
                scancode: 0,
                down: true,
                mods: 0,
            };
            let u = CoreInputEvent::Key {
                vk,
                scancode: 0,
                down: false,
                mods: 0,
            };
            expected_keys.push(d);
            expected_keys.push(u);
            batch2.push(d);
            batch2.push(u);
        }
        client.send_input_batch(&batch2).await.unwrap();

        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let got_keys: Vec<CoreInputEvent> = inputs
                .lock()
                .unwrap()
                .iter()
                .copied()
                .filter(|e| matches!(e, CoreInputEvent::Key { .. }))
                .collect();
            if got_keys.len() >= expected_keys.len() && client.unacked_input_count() == 0 {
                assert_eq!(got_keys, expected_keys);
                break;
            }
            if Instant::now() >= deadline {
                panic!(
                    "expected {} unique ordered keys and 0 unacked, got {} keys and {} unacked: {:?}",
                    expected_keys.len(),
                    got_keys.len(),
                    client.unacked_input_count(),
                    got_keys
                );
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }

        client.close(false).await;
        accept_task.abort();
        client_ep.close().await;
        host_ep.close().await;
    }

    #[tokio::test]
    async fn e2e_bidirectional_core_clipboard_text_and_png_with_ack() {
        #[derive(Default)]
        struct ClipState {
            seq: u64,
            kind: u8,
            sha: [u8; 32],
            data: Vec<u8>,
            writes: u32,
        }
        struct ClipMockBackend {
            clip: Arc<Mutex<ClipState>>,
        }
        impl CoreMediaBackend for ClipMockBackend {
            fn host_name(&self) -> String {
                "Clip-Win".into()
            }
            fn host_os(&self) -> OsKind {
                OsKind::Windows
            }
            fn capabilities(&self) -> HostCapabilities {
                HostCapabilities {
                    supports_input_seq: true,
                    supports_clipboard: true,
                    supports_pointer: true,
                    ..Default::default()
                }
            }
            fn start_session(
                &self,
                spec: StreamSpec,
                sink: CoreFrameSink,
            ) -> Result<(StreamSpec, Box<dyn CoreEncoderSession>), String> {
                Ok((
                    spec,
                    Box::new(MockEncoder {
                        bitrate: Arc::new(AtomicU32::new(10_000)),
                        idr_count: Arc::new(AtomicU32::new(0)),
                        stopped: Arc::new(AtomicBool::new(false)),
                        sink,
                    }),
                ))
            }
            fn handle_input(&self, _ev: CoreInputEvent) {}
            fn host_clipboard_seq(&self) -> Option<u64> {
                Some(self.clip.lock().unwrap().seq)
            }
            fn read_host_clipboard(&self) -> Option<(u8, [u8; 32], Vec<u8>, Option<u64>)> {
                let g = self.clip.lock().unwrap();
                if g.data.is_empty() {
                    None
                } else {
                    Some((g.kind, g.sha, g.data.clone(), Some(g.seq)))
                }
            }
            fn write_host_clipboard(
                &self,
                kind: u8,
                data: &[u8],
            ) -> Result<([u8; 32], Option<u64>), String> {
                let mut g = self.clip.lock().unwrap();
                g.seq += 1;
                g.kind = kind;
                g.writes += 1;
                g.data = data.to_vec();
                let mut h = [0u8; 32];
                for (i, &b) in data.iter().enumerate() {
                    h[i % 32] ^= b;
                }
                g.sha = h;
                Ok((h, Some(g.seq)))
            }
        }

        let keys = derive_workspace_keys("core-proto-clipboard-e2e-2026").unwrap();
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;

        let clip_state = Arc::new(Mutex::new(ClipState {
            seq: 1,
            kind: 1,
            sha: [1u8; 32],
            data: b"initial-host-clip".to_vec(),
            writes: 0,
        }));
        let backend = Arc::new(ClipMockBackend {
            clip: Arc::clone(&clip_state),
        });
        let server = CoreHostServer::new(
            Arc::clone(&backend),
            CoreHostConfig {
                membership: None,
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
                    tokio::spawn(async move { s.handle_connection(conn, host_id_bytes).await });
                }
            }
        });

        let conn = client_ep
            .connect(host_ep.addr(), crate::CORE_ALPN)
            .await
            .unwrap();
        let (client, mut streams) = CoreClientSession::attach(
            conn,
            *client_ep.id().as_bytes(),
            keys.auth_key,
            "Mac".into(),
            OsKind::MacOS,
            StreamSpec::default(),
        )
        .await
        .expect("attach");
        assert!(client.supports_clipboard);

        // 1. Client -> Host PNG with wait_ack (simulates Pre-Paste Flush waiting for ClipboardAck)
        let png_bytes = Bytes::from_static(b"\x89PNG\r\n\x1a\nfake-png-body");
        let sha_png = [0x42u8; 32];
        let acked = client
            .send_clipboard_raw(
                crate::wire::CLIP_KIND_PNG,
                sha_png,
                png_bytes.clone(),
                Some(Duration::from_secs(2)),
            )
            .await
            .expect("send PNG clipboard with ack");
        assert!(acked, "expected real ClipboardAck when host write succeeds");
        {
            let g = clip_state.lock().unwrap();
            assert_eq!(g.kind, crate::wire::CLIP_KIND_PNG);
            assert_eq!(g.data.as_slice(), png_bytes.as_ref());
            assert_eq!(g.writes, 1);
        }

        // 2. Ensure host watcher does NOT echo the written PNG back!
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert!(streams.clipboard_rx.try_recv().is_err(), "echo must be suppressed");

        // 3. Host local clipboard changes to B -> pushed to client via MAGIC_CLIPBOARD_STREAM
        {
            let mut g = clip_state.lock().unwrap();
            g.seq += 1;
            g.kind = crate::wire::CLIP_KIND_TEXT;
            g.sha = [0x99u8; 32];
            g.data = b"copied-on-windows-123".to_vec();
        }
        let pushed = tokio::time::timeout(Duration::from_secs(2), streams.clipboard_rx.recv())
            .await
            .expect("clipboard push timeout")
            .expect("clipboard push packet");
        assert_eq!(pushed.kind, crate::wire::CLIP_KIND_TEXT);
        assert_eq!(pushed.data.as_ref(), b"copied-on-windows-123");

        // 4. Host re-copies original PNG content (A -> B -> A): must NOT remain suppressed as echo!
        {
            let mut g = clip_state.lock().unwrap();
            let mut h = [0u8; 32];
            for (i, &b) in png_bytes.iter().enumerate() {
                h[i % 32] ^= b;
            }
            g.seq += 1;
            g.kind = crate::wire::CLIP_KIND_PNG;
            g.sha = h;
            g.data = png_bytes.to_vec();
        }
        let pushed_again = tokio::time::timeout(Duration::from_secs(2), streams.clipboard_rx.recv())
            .await
            .expect("clipboard recopy timeout")
            .expect("clipboard recopy packet");
        assert_eq!(pushed_again.kind, crate::wire::CLIP_KIND_PNG);
        assert_eq!(pushed_again.data.as_ref(), png_bytes.as_ref());

        client.close(false).await;
        accept_task.abort();
        client_ep.close().await;
        host_ep.close().await;
    }

    #[tokio::test]
    async fn core_clipboard_wait_ack_returns_false_when_host_write_fails() {
        struct FailWriteClipBackend;
        impl CoreMediaBackend for FailWriteClipBackend {
            fn host_name(&self) -> String {
                "FailClip-Win".into()
            }
            fn host_os(&self) -> OsKind {
                OsKind::Windows
            }
            fn capabilities(&self) -> HostCapabilities {
                HostCapabilities {
                    supports_input_seq: true,
                    supports_clipboard: true,
                    supports_pointer: true,
                    ..Default::default()
                }
            }
            fn start_session(
                &self,
                spec: StreamSpec,
                sink: CoreFrameSink,
            ) -> Result<(StreamSpec, Box<dyn CoreEncoderSession>), String> {
                Ok((
                    spec,
                    Box::new(MockEncoder {
                        bitrate: Arc::new(AtomicU32::new(10_000)),
                        idr_count: Arc::new(AtomicU32::new(0)),
                        stopped: Arc::new(AtomicBool::new(false)),
                        sink,
                    }),
                ))
            }
            fn handle_input(&self, _ev: CoreInputEvent) {}
            fn write_host_clipboard(
                &self,
                _kind: u8,
                _data: &[u8],
            ) -> Result<([u8; 32], Option<u64>), String> {
                Err("simulated OpenClipboard denied".into())
            }
        }

        let keys = derive_workspace_keys("core-proto-clipboard-no-ack-2026").unwrap();
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;
        let backend = Arc::new(FailWriteClipBackend);
        let server = CoreHostServer::new(
            Arc::clone(&backend),
            CoreHostConfig {
                membership: None,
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
                    tokio::spawn(async move { s.handle_connection(conn, host_id_bytes).await });
                }
            }
        });

        let conn = client_ep
            .connect(host_ep.addr(), crate::CORE_ALPN)
            .await
            .unwrap();
        let (client, _streams) = CoreClientSession::attach(
            conn,
            *client_ep.id().as_bytes(),
            keys.auth_key,
            "Mac".into(),
            OsKind::MacOS,
            StreamSpec::default(),
        )
        .await
        .expect("attach");

        let acked = client
            .send_clipboard_raw(
                crate::wire::CLIP_KIND_TEXT,
                [0x11u8; 32],
                Bytes::from_static(b"must-not-ack"),
                Some(Duration::from_millis(120)),
            )
            .await
            .expect("stream write succeeds even if host write rejects");
        assert!(!acked, "must return false when host does not emit ClipboardAck");

        client.close(false).await;
        accept_task.abort();
        client_ep.close().await;
        host_ep.close().await;
    }

    #[tokio::test]
    async fn nack_retransmit_cache_resends_requested_shards_over_quic() {
        let keys = derive_workspace_keys("nack-test-passphrase").unwrap();
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;
        let host_id = *host_ep.id().as_bytes();
        let client_id = *client_ep.id().as_bytes();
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
        let srv = CoreHostServer::new(
            Arc::clone(&backend),
            CoreHostConfig {
                membership: None,
                auth_key: keys.auth_key,
                allowed_clients: None,
            },
        );
        let srv_accept = Arc::clone(&srv);
        let ep_accept = host_ep.clone();
        let accept_task = tokio::spawn(async move {
            while let Some(inc) = ep_accept.accept().await {
                if let Ok(conn) = inc.await {
                    let s = Arc::clone(&srv_accept);
                    tokio::spawn(async move { s.handle_connection(conn, host_id).await });
                }
            }
        });

        let mut spec = StreamSpec::default();
        spec.fps = 120;
        spec.fec_group_size = 0;
        let conn = client_ep
            .connect(host_ep.addr(), crate::CORE_ALPN)
            .await
            .unwrap();
        let (client, mut streams) = CoreClientSession::attach(
            conn,
            client_id,
            keys.auth_key,
            "Mac".into(),
            OsKind::MacOS,
            spec,
        )
        .await
        .expect("attach");

        // Trigger & drain initial IDR so last_sink is guaranteed populated and video_rx is live
        client.request_idr_throttled("nack_test_init").await;
        let _ = tokio::time::timeout(Duration::from_secs(2), streams.video_rx.recv())
            .await
            .expect("initial IDR");
        let sink = last_sink.lock().unwrap().clone().expect("active sink");

        // Send a multi-shard frame, then selectively retransmit cached shards without IDR
        let payload = vec![0xABu8; 4500];
        let meta = VideoFrameMeta {
            frame_id: 909,
            codec: VideoCodec::Hevc,
            flags: VIDEO_FLAG_KEYFRAME,
            capture_ts_us: 12_345,
        };
        sink.send_video_frame(meta, &payload).unwrap();
        let rx1 = tokio::time::timeout(Duration::from_secs(2), streams.video_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(rx1.payload.len(), 4500);

        let resent = sink.retransmit_shards(909, &[0, 2]);
        assert_eq!(resent, 2);

        client.close(false).await;
        accept_task.abort();
        client_ep.close().await;
        host_ep.close().await;
    }

    // Give the local sender and receiver separate scheduling capacity, as on two hosts.
    // A single worker serializes packetization, QUIC processing and reassembly.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn direct_datagram_sink_sustains_high_fps_without_timer_sleep() {
        // This fixture exercises the authenticated media path. Key derivation has its own tests.
        let auth_key = [0x42u8; 32];
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;
        let host_id = *host_ep.id().as_bytes();
        let client_id = *client_ep.id().as_bytes();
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
        let srv = CoreHostServer::new(
            Arc::clone(&backend),
            CoreHostConfig {
                membership: None,
                auth_key,
                allowed_clients: None,
            },
        );
        let srv_accept = Arc::clone(&srv);
        let ep_accept = host_ep.clone();
        let accept_task = tokio::spawn(async move {
            while let Some(inc) = ep_accept.accept().await {
                if let Ok(conn) = inc.await {
                    let s = Arc::clone(&srv_accept);
                    tokio::spawn(async move { s.handle_connection(conn, host_id).await });
                }
            }
        });

        let mut spec = StreamSpec::default();
        spec.fps = 120;
        spec.fec_group_size = 4;
        let conn = client_ep
            .connect(host_ep.addr(), crate::CORE_ALPN)
            .await
            .unwrap();
        let (client, mut streams) =
            CoreClientSession::attach(conn, client_id, auth_key, "Mac".into(), OsKind::MacOS, spec)
                .await
                .expect("attach");

        client.request_idr_throttled("fps_test_init").await;
        let first = tokio::time::timeout(Duration::from_secs(2), streams.video_rx.recv())
            .await
            .expect("initial IDR")
            .expect("initial frame");
        let sink = last_sink.lock().unwrap().clone().expect("active sink");
        sink.set_target_fps(120);

        let payload = vec![0x5Au8; 45 * 1024];
        let host_conn = sink.inner.conn.read().unwrap().clone();
        let initial_stats = host_conn.stats();
        let mut batches = Vec::with_capacity(15);
        let mut fec_recovered = 0;
        let t0 = Instant::now();
        let mut received = 0u32;
        let mut next_fid = first.meta.frame_id + 1;
        // Four frames fit in the 12-slot tx queue. Defer printing until after the timed section.
        for batch in 0..15u32 {
            let bt0 = Instant::now();
            let batch_start_fid = next_fid;
            let mut first_rx = Duration::ZERO;
            for j in 0..4u32 {
                let fid = next_fid;
                next_fid += 1;
                let flags = if batch == 0 && j == 0 {
                    VIDEO_FLAG_KEYFRAME | VIDEO_FLAG_CHROMA_444
                } else {
                    VIDEO_FLAG_CHROMA_444
                };
                sink.send_video_frame(
                    VideoFrameMeta {
                        frame_id: fid,
                        codec: VideoCodec::Hevc,
                        flags,
                        capture_ts_us: fid * 8_000,
                    },
                    &payload,
                )
                .unwrap();
            }
            for rx_idx in 0..4u32 {
                let f = match tokio::time::timeout(Duration::from_secs(2), streams.video_rx.recv())
                    .await
                {
                    Ok(Some(f)) => f,
                    other => {
                        let (nack_rec, idr_req) = client.smoothness_stats();
                        panic!(
                            "frame receive failed at batch={batch} rx_idx={rx_idx} sent_fids={batch_start_fid}..{} received={received} fec_rec={fec_recovered} nack_rec={nack_rec} idr_req={idr_req} host_idr={} fallbacks={} elapsed={:?} completed_batches={batches:?}: {other:?}",
                            next_fid - 1,
                            idr_count.load(Ordering::SeqCst),
                            sink.inner.stream_fallbacks.load(Ordering::Relaxed),
                            t0.elapsed()
                        );
                    }
                };
                if rx_idx == 0 {
                    first_rx = bt0.elapsed();
                }
                assert_eq!(
                    f.meta.frame_id,
                    batch_start_fid + rx_idx,
                    "batch={batch} rx_idx={rx_idx} bytes={} host_idr={} elapsed={:?}",
                    f.payload.len(),
                    idr_count.load(Ordering::SeqCst),
                    t0.elapsed()
                );
                assert!(
                    f.payload.as_ref() == payload.as_slice(),
                    "corrupt frame {}",
                    f.meta.frame_id
                );
                fec_recovered += u32::from(f.recovered_via_fec);
                received += 1;
            }
            batches.push((
                batch_start_fid,
                first_rx,
                bt0.elapsed(),
                client.smoothness_stats(),
            ));
        }
        let elapsed = t0.elapsed();
        let (nack_rec, idr_req) = client.smoothness_stats();
        let stats = host_conn.stats();
        let fallbacks = sink.inner.stream_fallbacks.load(Ordering::Relaxed);
        eprintln!(
            "direct datagram: received={received} elapsed={elapsed:?} max_dgram={:?} tx_datagrams={} lost_packets={} fallbacks={fallbacks} fec_rec={fec_recovered} nack_rec={nack_rec} idr_req={idr_req} batches=(first_fid, first_rx, last_rx, cumulative_nack_idr) {batches:?}",
            host_conn.max_datagram_size(),
            stats.frame_tx.datagram - initial_stats.frame_tx.datagram,
            stats.lost_packets - initial_stats.lost_packets,
        );
        assert_eq!(received, 60, "expected all 60 direct frames received");
        assert_eq!(
            fallbacks, 0,
            "stream fallback invalidates direct datagram measurement"
        );
        assert!(
            elapsed < Duration::from_millis(500),
            "all 60 frames arrived, but direct datagram pacing took {elapsed:?} (budget <500ms)"
        );

        client.close(false).await;
        accept_task.abort();
        client_ep.close().await;
        host_ep.close().await;
    }

    #[tokio::test]
    async fn core_session_reconnects_cleanly_after_host_restart_resets_frame_seq() {
        let keys = derive_workspace_keys("reconnect-test-passphrase").unwrap();
        let host_ep1 = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;
        let host_id1 = *host_ep1.id().as_bytes();
        let client_id = *client_ep.id().as_bytes();

        let make_backend = || {
            let last_sink = Arc::new(Mutex::new(None));
            let backend = Arc::new(MockBackend {
                starts: Arc::new(AtomicU32::new(0)),
                bitrate: Arc::new(AtomicU32::new(0)),
                idr_count: Arc::new(AtomicU32::new(0)),
                inputs: Arc::new(Mutex::new(Vec::new())),
                last_sink: Arc::clone(&last_sink),
            });
            (backend, last_sink)
        };

        let (backend1, sink1_slot) = make_backend();
        let srv1 = CoreHostServer::new(
            Arc::clone(&backend1),
            CoreHostConfig {
                membership: None,
                auth_key: keys.auth_key,
                allowed_clients: None,
            },
        );
        let srv1_c = Arc::clone(&srv1);
        let ep1_c = host_ep1.clone();
        let accept1 = tokio::spawn(async move {
            while let Some(inc) = ep1_c.accept().await {
                if let Ok(conn) = inc.await {
                    let s = Arc::clone(&srv1_c);
                    tokio::spawn(async move { s.handle_connection(conn, host_id1).await });
                }
            }
        });

        let mut spec = StreamSpec::default();
        spec.fps = 120;
        let conn1 = client_ep
            .connect(host_ep1.addr(), crate::CORE_ALPN)
            .await
            .unwrap();
        let (client, mut streams) = CoreClientSession::attach(
            conn1,
            client_id,
            keys.auth_key,
            "Mac".into(),
            OsKind::MacOS,
            spec.clone(),
        )
        .await
        .expect("attach host 1");

        client.request_idr_throttled("init").await;
        let init_f = tokio::time::timeout(Duration::from_secs(2), streams.video_rx.recv())
            .await
            .expect("initial frame from host 1")
            .expect("frame");
        let sink1 = sink1_slot.lock().unwrap().clone().expect("sink1");
        let start_fid = init_f.meta.frame_id + 1;
        for off in 0u32..10u32 {
            let fid = start_fid + off;
            sink1
                .send_video_frame(
                    VideoFrameMeta {
                        frame_id: fid,
                        codec: VideoCodec::Hevc,
                        flags: 0,
                        capture_ts_us: fid * 8_000,
                    },
                    &[0x11u8; 640],
                )
                .unwrap();
        }
        let mut last_host1_fid = init_f.meta.frame_id;
        for _ in 0..10 {
            let f = tokio::time::timeout(Duration::from_secs(2), streams.video_rx.recv())
                .await
                .unwrap()
                .unwrap();
            assert!(f.meta.frame_id > init_f.meta.frame_id);
            last_host1_fid = f.meta.frame_id;
        }
        assert!(last_host1_fid >= 10);

        // Abruptly tear down Host #1 (simulating remote service restart during update)
        accept1.abort();
        host_ep1.close().await;
        tokio::time::timeout(Duration::from_secs(3), async {
            while !client.is_connection_broken() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("client must detect broken connection when host stops");

        // Fresh Host #2 starts up whose frame_seq resets back to 1
        let host_ep2 = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let host_id2 = *host_ep2.id().as_bytes();
        let (backend2, sink2_slot) = make_backend();
        let srv2 = CoreHostServer::new(
            Arc::clone(&backend2),
            CoreHostConfig {
                membership: None,
                auth_key: keys.auth_key,
                allowed_clients: None,
            },
        );
        let srv2_c = Arc::clone(&srv2);
        let ep2_c = host_ep2.clone();
        let accept2 = tokio::spawn(async move {
            while let Some(inc) = ep2_c.accept().await {
                if let Ok(conn) = inc.await {
                    let s = Arc::clone(&srv2_c);
                    tokio::spawn(async move { s.handle_connection(conn, host_id2).await });
                }
            }
        });

        let conn2 = client_ep
            .connect(host_ep2.addr(), crate::CORE_ALPN)
            .await
            .unwrap();
        let new_hello = client
            .reconnect_connection(conn2, spec, None, true)
            .await
            .expect("reconnect onto host 2");
        assert!(!new_hello.resumed, "brand-new host process cannot resume prior session_id");
        assert!(!client.is_connection_broken());

        let sink2 = sink2_slot.lock().unwrap().clone().expect("sink2");
        // Send IDR with frame_id = 1 (< prior frame_id 29!) and P-frames 2, 3
        for fid in 1u32..=3u32 {
            let flags = if fid == 1 { VIDEO_FLAG_KEYFRAME } else { 0 };
            sink2
                .send_video_frame(
                    VideoFrameMeta {
                        frame_id: fid,
                        codec: VideoCodec::Hevc,
                        flags,
                        capture_ts_us: fid * 8_000,
                    },
                    &[0x22u8; 800],
                )
                .unwrap();
        }
        let mut recovered_ids = Vec::new();
        for _ in 0..3 {
            let f = tokio::time::timeout(Duration::from_secs(2), streams.video_rx.recv())
                .await
                .expect("video frame after reconnect")
                .unwrap();
            recovered_ids.push(f.meta.frame_id);
        }
        assert_eq!(recovered_ids, vec![1, 2, 3]);

        client.close(false).await;
        accept2.abort();
        client_ep.close().await;
        host_ep2.close().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn e2e_microphone_control_and_uplink_audio_datagrams() {
        struct MicEnc {
            active: Arc<AtomicBool>,
            samples: Arc<Mutex<Vec<i16>>>,
            rate: Arc<AtomicU32>,
        }
        impl CoreEncoderSession for MicEnc {
            fn set_bitrate(&self, _: u32) -> Result<(), String> { Ok(()) }
            fn force_idr(&self) {}
            fn set_display(
                &self, w: u32, h: u32, f: u32, m: DisplayMode, d: Option<u32>, t: Option<String>,
            ) -> Result<(u32, u32, u32, DisplayMode, Option<u32>, String, Vec<RemoteDisplayInfo>), String> {
                Ok((w, h, f, m, d, t.unwrap_or_default(), vec![]))
            }
            fn set_privacy_screen(&self, _: bool) -> Result<(), String> { Ok(()) }
            fn set_microphone(&self, enabled: bool) -> Result<String, String> {
                self.active.store(enabled, Ordering::SeqCst);
                Ok(if enabled { "FastDesk Microphone".into() } else { String::new() })
            }
            fn push_mic_audio(&self, sample_rate: u32, _channels: u8, pcm16: &[i16]) {
                if self.active.load(Ordering::SeqCst) {
                    self.rate.store(sample_rate, Ordering::SeqCst);
                    self.samples.lock().unwrap().extend_from_slice(pcm16);
                }
            }
            fn stop(&self) {
                self.active.store(false, Ordering::SeqCst);
            }
        }
        struct MicBackend {
            active: Arc<AtomicBool>,
            samples: Arc<Mutex<Vec<i16>>>,
            rate: Arc<AtomicU32>,
        }
        impl CoreMediaBackend for MicBackend {
            fn host_name(&self) -> String { "MicHost".into() }
            fn host_os(&self) -> OsKind { OsKind::MacOS }
            fn capabilities(&self) -> HostCapabilities {
                HostCapabilities { supports_microphone: true, ..Default::default() }
            }
            fn start_session(
                &self, spec: StreamSpec, _sink: CoreFrameSink,
            ) -> Result<(StreamSpec, Box<dyn CoreEncoderSession>), String> {
                Ok((spec, Box::new(MicEnc {
                    active: Arc::clone(&self.active),
                    samples: Arc::clone(&self.samples),
                    rate: Arc::clone(&self.rate),
                })))
            }
            fn handle_input(&self, _: CoreInputEvent) {}
        }

        let auth_key = [0x33u8; 32];
        let active = Arc::new(AtomicBool::new(false));
        let samples = Arc::new(Mutex::new(Vec::<i16>::new()));
        let rate = Arc::new(AtomicU32::new(0));
        let host_ep = bind_local_endpoint(Some(crate::CORE_ALPN)).await;
        let client_ep = bind_local_endpoint(None).await;
        let host_addr = host_ep.addr();
        let host_id_bytes = *host_ep.id().as_bytes();
        let client_id_bytes = *client_ep.id().as_bytes();
        let server = CoreHostServer::new(
            Arc::new(MicBackend {
                active: Arc::clone(&active),
                samples: Arc::clone(&samples),
                rate: Arc::clone(&rate),
            }),
            CoreHostConfig { auth_key, allowed_clients: None, membership: None },
        );
        let accept = tokio::spawn({
            let ep = host_ep.clone();
            async move {
                if let Some(inc) = ep.accept().await {
                    if let Ok(conn) = inc.await {
                        server.handle_connection(conn, host_id_bytes).await;
                    }
                }
            }
        });
        let conn = client_ep.connect(host_addr, crate::CORE_ALPN).await.unwrap();
        let (client, mut streams) = CoreClientSession::attach(
            conn,
            client_id_bytes,
            auth_key,
            "Phone".into(),
            OsKind::MacOS,
            StreamSpec::default(),
        )
        .await
        .unwrap();
        assert!(client.server_hello.capabilities.supports_microphone);

        client.send_control(ControlMessage::SetMicrophone { enabled: true }).await.unwrap();
        let status = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Some(ControlMessage::MicrophoneStatus { active, device_name, message }) =
                    streams.control_rx.recv().await
                {
                    return (active, device_name, message);
                }
            }
        }).await.unwrap();
        assert_eq!(status, (true, "FastDesk Microphone".into(), String::new()));
        assert!(active.load(Ordering::SeqCst));

        let tone: Vec<i16> = (0..480)
            .map(|i| (((i as f64 / 24_000.0) * 440.0 * std::f64::consts::TAU).sin() * 16_000.0) as i16)
            .collect();
        client.send_mic_pcm(1, 24_000, &tone).unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while samples.lock().unwrap().len() < 480 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        assert_eq!(rate.load(Ordering::SeqCst), 24_000);
        assert_eq!(samples.lock().unwrap().len(), 480);

        client.send_control(ControlMessage::SetMicrophone { enabled: false }).await.unwrap();
        let off = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if let Some(ControlMessage::MicrophoneStatus { active, .. }) =
                    streams.control_rx.recv().await
                {
                    return active;
                }
            }
        }).await.unwrap();
        assert!(!off);
        assert!(!active.load(Ordering::SeqCst));

        client.close(false).await;
        accept.abort();
        client_ep.close().await;
        host_ep.close().await;
    }
}
