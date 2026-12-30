//! Native FastDesk Core (`fastdesk-core/1`) mobile client streaming engine.
//!
//! Wire-compatible byte-for-byte with `crates/core-proto`:
//! - ALPN: `b"fastdesk-core/1"` (`CORE_ALPN`)
//! - Stream 0 (BiStream): 1-RTT `ClientHello` / `ServerHello` HMAC-SHA256 workspace auth
//!   and `u32 BE len + JSON` `ControlMessage` frames (`MAX_CONTROL_FRAME_BYTES = 256 KiB`)
//! - Stream 1 (Client UniStream): compact binary `CoreInputEvent` stream
//! - Media downlink: QUIC datagrams (with stride-interleaved XOR-FEC recovery) +
//!   host-opened QUIC uni-streams (`MAGIC_GOP_VIDEO_STREAM` persistent stream &
//!   `MAGIC_UNI_VIDEO` one-shot giant IDR fallback)
//! - Reassembled Annex-B HEVC/H.264 frames feed directly into `stream_engine` so existing
//!   iOS `AVSampleBufferDisplayLayer` (HVCC/AVCC) and Android `MediaCodec` (Annex-B) render
//!   frames seamlessly with zero decoder changes.

use crate::crypto::{compute_tunnel_hmac, derive_workspace_keys, WorkspaceKeys};
use crate::cursor;
use crate::shared_runtime;
use crate::stream_engine::{
    self, StreamStartRequest,
};
use crate::touch::{
    MoonlightInputEvent, BUTTON_ACTION_PRESS,
};
use crate::abr::{AdaptiveBitrateController, NetworkSample, RxMeter};
use crate::lines::{self, Line, LineStatus, Road, Route, Target};
use crate::tunnel::{classify_connection_path, parse_relay_url};
pub use crate::wire::*;
use bytes::{BufMut, Bytes, BytesMut};
use iroh::endpoint::{Connection, SendStream};
use iroh::{EndpointId, TransportAddr};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, Mutex as AsyncMutex};

/// Dedicated QUIC ALPN for FastDesk Core v1 (matches `crates/core-proto::CORE_ALPN`).
pub const CORE_ALPN: &[u8] = b"fastdesk-core/1";

/// Current FastDesk Core protocol version (matches `crates/core-proto::CORE_PROTOCOL_VERSION`).
pub const CORE_PROTOCOL_VERSION: u16 = 1;

/// Maximum JSON control frame size (256 KiB, matches `crates/core-proto::control::MAX_CONTROL_FRAME_BYTES`).
pub const MAX_CONTROL_FRAME_BYTES: usize = 256 * 1024;

const MAX_UNCONFIRMED_CLIPBOARD_WRITES: usize = 64;
const UNCONFIRMED_CLIPBOARD_TTL: Duration = Duration::from_secs(20);
const CLIPBOARD_WRITE_TIMEOUT: Duration = Duration::from_secs(8);
const CLIPBOARD_ACK_BASE_TIMEOUT: Duration = Duration::from_secs(2);
const CLIPBOARD_ACK_MAX_TIMEOUT: Duration = Duration::from_secs(10);
const CLIPBOARD_ACK_BYTES_PER_SEC: usize = 256 * 1024;

fn clipboard_ack_timeout(payload_len: usize) -> Duration {
    let extra_secs = (payload_len / CLIPBOARD_ACK_BYTES_PER_SEC) as u64;
    CLIPBOARD_ACK_BASE_TIMEOUT
        .saturating_add(Duration::from_secs(extra_secs))
        .min(CLIPBOARD_ACK_MAX_TIMEOUT)
}

const INPUT_TAG_MOUSE_ABS: u8 = 1;
const INPUT_TAG_MOUSE_REL: u8 = 2;
const INPUT_TAG_MOUSE_BTN: u8 = 3;
const INPUT_TAG_SCROLL: u8 = 4;
const INPUT_TAG_KEY: u8 = 5;
const INPUT_TAG_COMBO: u8 = 6;
const INPUT_TAG_RESET: u8 = 7;

fn default_true() -> bool {
    true
}

fn default_fec_group() -> u8 {
    4
}

fn default_client_name() -> String {
    "FastDesk Mobile".into()
}

fn default_width() -> u32 {
    1920
}

fn default_height() -> u32 {
    1200
}

fn default_fps() -> u32 {
    60
}

fn default_bitrate() -> u32 {
    200_000
}

fn default_codec_str() -> String {
    "hevc".into()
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

// ================= Shared Protocol Types (byte-for-byte JSON parity) =================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OsKind {
    MacOS,
    Windows,
    Linux,
    #[default]
    Unknown,
}

impl OsKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MacOS => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "macos" | "mac" | "darwin" => Self::MacOS,
            "windows" | "win" | "win32" => Self::Windows,
            "linux" => Self::Linux,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayMode {
    #[default]
    SuperScreen,
    VirtualExtended,
    Physical,
    PhysicalPrivacy,
}

impl DisplayMode {
    pub fn uses_virtual_display(self) -> bool {
        matches!(self, Self::SuperScreen | Self::VirtualExtended)
    }

    pub fn hides_physical_displays(self) -> bool {
        matches!(self, Self::SuperScreen | Self::PhysicalPrivacy)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SuperScreen => "super_screen",
            Self::VirtualExtended => "virtual_extended",
            Self::Physical => "physical",
            Self::PhysicalPrivacy => "physical_privacy",
        }
    }

    pub fn from_str_lossy(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "super_screen" | "superscreen" | "virtual" => Some(Self::SuperScreen),
            "virtual_extended" | "extended" => Some(Self::VirtualExtended),
            "physical" | "mirror" => Some(Self::Physical),
            "physical_privacy" | "privacy" => Some(Self::PhysicalPrivacy),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RemoteDisplayInfo {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub left: i32,
    pub top: i32,
    #[serde(default)]
    pub bounds_width: u32,
    #[serde(default)]
    pub bounds_height: u32,
    pub is_primary: bool,
    pub is_virtual: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl VideoCodec {
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "h264" | "h.264" | "avc" => Self::H264,
            "av1" => Self::Av1,
            _ => Self::Hevc,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamSpec {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub codec: VideoCodec,
    pub chroma444: bool,
    pub ten_bit: bool,
    pub color_full_range: bool,
    pub virtual_display: bool,
    pub privacy_screen: bool,
    #[serde(default)]
    pub display_mode: DisplayMode,
    #[serde(default)]
    pub dpi_percent: Option<u32>,
    #[serde(default)]
    pub target_display_id: Option<String>,
    #[serde(default)]
    pub secondary_display: bool,
    #[serde(default = "default_true")]
    pub vfr_enabled: bool,
    #[serde(default = "default_fec_group")]
    pub fec_group_size: u8,
}

impl Default for StreamSpec {
    fn default() -> Self {
        Self {
            width: 1920,
            height: 1200,
            fps: 60,
            bitrate_kbps: 30_000,
            codec: VideoCodec::Hevc,
            chroma444: false,
            ten_bit: false,
            color_full_range: true,
            virtual_display: true,
            privacy_screen: true,
            display_mode: DisplayMode::SuperScreen,
            dpi_percent: None,
            target_display_id: None,
            secondary_display: false,
            vfr_enabled: true,
            fec_group_size: 4,
        }
    }
}

impl StreamSpec {
    pub fn codec_label(&self) -> String {
        match self.codec {
            VideoCodec::Hevc => match (self.ten_bit, self.chroma444) {
                (true, true) => "HEVC 10-bit 4:4:4".into(),
                (false, true) => "HEVC 8-bit 4:4:4".into(),
                (true, false) => "HEVC 10-bit 4:2:0".into(),
                (false, false) => "HEVC 8-bit 4:2:0".into(),
            },
            VideoCodec::H264 => "H.264".into(),
            VideoCodec::Av1 => "AV1".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCapabilities {
    pub codecs: Vec<VideoCodec>,
    pub supports_444: bool,
    pub supports_10bit: bool,
    pub supports_virtual_display: bool,
    pub supports_privacy_screen: bool,
    pub supports_dynamic_bitrate: bool,
    pub supports_vfr: bool,
    #[serde(default)]
    pub supports_clipboard: bool,
    #[serde(default)]
    pub supports_pointer: bool,
    #[serde(default)]
    pub supports_microphone: bool,
}

impl Default for HostCapabilities {
    fn default() -> Self {
        Self {
            codecs: vec![VideoCodec::Hevc, VideoCodec::H264],
            supports_444: false,
            supports_10bit: false,
            supports_virtual_display: false,
            supports_privacy_screen: false,
            supports_dynamic_bitrate: true,
            supports_vfr: true,
            supports_clipboard: false,
            supports_pointer: false,
            supports_microphone: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopState {
    #[default]
    Normal,
    LockScreen,
    UacSecureDesktop,
    Reattaching,
}

impl DesktopState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::LockScreen => "lock_screen",
            Self::UacSecureDesktop => "uac_secure_desktop",
            Self::Reattaching => "reattaching",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ClientHello {
    pub protocol_version: u16,
    pub client_name: String,
    pub client_os: OsKind,
    pub timestamp_secs: u64,
    pub hmac_hex: String,
    #[serde(default)]
    pub resume_session_id: Option<u64>,
    pub requested: StreamSpec,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlock_password: Option<String>,
    /// This app understands `CLOSE_TAKEN_OVER`. See the field in core-proto.
    #[serde(default)]
    pub knows_takeover: bool,
    /// Reconnecting without the user, who may be on another device by now.
    #[serde(default)]
    pub automatic: bool,
    /// How the previous connection was lost, for the log of the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_drop: Option<String>,
}

impl std::fmt::Debug for ClientHello {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientHello")
            .field("protocol_version", &self.protocol_version)
            .field("client_name", &self.client_name)
            .field("client_os", &self.client_os)
            .field("timestamp_secs", &self.timestamp_secs)
            .field("hmac_hex", &self.hmac_hex)
            .field("resume_session_id", &self.resume_session_id)
            .field("requested", &self.requested)
            .field(
                "unlock_password",
                &self.unlock_password.as_ref().map(|_| "[REDACTED]"),
            )
            .finish()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerHello {
    pub accepted: bool,
    #[serde(default)]
    pub reject_reason: String,
    pub session_id: u64,
    pub resumed: bool,
    pub host_name: String,
    pub host_os: OsKind,
    pub capabilities: HostCapabilities,
    pub negotiated: StreamSpec,
    #[serde(default)]
    pub displays: Vec<RemoteDisplayInfo>,
    #[serde(default)]
    pub active_display_id: String,
    #[serde(default)]
    pub pre_unlock_attempted: bool,
    #[serde(default)]
    pub pre_unlock_ok: bool,
    #[serde(default)]
    pub deferred_display_pending: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ControlMessage {
    // Client -> Host
    SetBitrate {
        bitrate_kbps: u32,
    },
    ForceIdr {
        reason: String,
    },
    SetDisplay {
        width: u32,
        height: u32,
        fps: u32,
        virtual_display: bool,
        dpi_percent: Option<u32>,
        #[serde(default)]
        display_mode: Option<DisplayMode>,
        #[serde(default)]
        target_display_id: Option<String>,
    },
    SetDisplayEnabled {
        display_id: String,
        enabled: bool,
    },
    SetPrivacyScreen {
        enabled: bool,
    },
    SetVfr {
        enabled: bool,
        min_idle_fps: u8,
    },
    SetFec {
        group_size: u8,
    },
    ClientTelemetry {
        rtt_ms: u32,
        loss_ppm: u32,
        decode_ms_x10: u16,
        fps_x10: u16,
        queue_frames: u8,
    },
    Ping {
        seq: u64,
        client_ts_us: u64,
    },
    Disconnect {
        lock_host: bool,
    },
    UnlockDesktop {
        password: String,
    },
    SetMicrophone {
        enabled: bool,
    },

    // Host -> Client
    MicrophoneStatus {
        active: bool,
        #[serde(default)]
        device_name: String,
        #[serde(default)]
        message: String,
    },
    UnlockResult {
        ok: bool,
        message: String,
    },
    ClipboardAck {
        sha256: String,
    },
    Pong {
        seq: u64,
        client_ts_us: u64,
        host_ts_us: u64,
    },
    BitrateApplied {
        bitrate_kbps: u32,
    },
    DisplayChanged {
        width: u32,
        height: u32,
        fps: u32,
        virtual_display: bool,
        #[serde(default)]
        display_mode: DisplayMode,
        #[serde(default)]
        dpi_percent: Option<u32>,
        #[serde(default)]
        active_display_id: String,
        #[serde(default)]
        displays: Vec<RemoteDisplayInfo>,
    },
    /// Only for hosts with `supports_pointer`. Others end the session on it.
    WatchPointer {
        enabled: bool,
    },
    /// Fractions of the streamed display, 0 to 65535.
    PointerAt {
        x: u16,
        y: u16,
        #[serde(default)]
        caret: Option<(u16, u16)>,
    },
    DisplayList {
        #[serde(default)]
        active_display_id: String,
        #[serde(default)]
        displays: Vec<RemoteDisplayInfo>,
    },
    EncoderStats {
        actual_bitrate_kbps: u32,
        actual_fps_x10: u16,
        encode_ms_x10: u16,
        width: u32,
        height: u32,
        desktop_state: DesktopState,
    },
}

pub async fn write_json_frame<W, T>(w: &mut W, msg: &T) -> Result<(), String>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let payload = serde_json::to_vec(msg).map_err(|e| format!("serialize control msg: {e}"))?;
    if payload.len() > MAX_CONTROL_FRAME_BYTES {
        return Err("control frame exceeds maximum size".into());
    }
    let len_be = (payload.len() as u32).to_be_bytes();
    w.write_all(&len_be)
        .await
        .map_err(|e| format!("write control len: {e}"))?;
    w.write_all(&payload)
        .await
        .map_err(|e| format!("write control payload: {e}"))?;
    Ok(())
}

pub async fn read_json_frame<R, T>(r: &mut R) -> Result<T, String>
where
    R: AsyncRead + Unpin,
    T: for<'de> Deserialize<'de>,
{
    let mut len_be = [0u8; 4];
    r.read_exact(&mut len_be)
        .await
        .map_err(|e| format!("read control len: {e}"))?;
    let len = u32::from_be_bytes(len_be) as usize;
    if len == 0 || len > MAX_CONTROL_FRAME_BYTES {
        return Err(format!("invalid control frame len: {len}"));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)
        .await
        .map_err(|e| format!("read control payload: {e}"))?;
    serde_json::from_slice(&buf).map_err(|e| format!("decode control msg: {e}"))
}

// ================= Compact Binary Input Events (Stream 1) =================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreInputEvent {
    MouseMoveAbs {
        x: i16,
        y: i16,
        ref_w: u16,
        ref_h: u16,
    },
    MouseMoveRel {
        dx: i16,
        dy: i16,
    },
    MouseButton {
        button: u8,
        down: bool,
    },
    MouseScroll {
        vertical: i16,
        horizontal: i16,
    },
    Key {
        vk: u16,
        scancode: u16,
        down: bool,
        mods: u8,
    },
    SpecialCombo {
        combo_id: u8,
    },
    ResetInput,
}

impl CoreInputEvent {
    pub fn encode_into(&self, dst: &mut BytesMut) {
        match *self {
            Self::MouseMoveAbs { x, y, ref_w, ref_h } => {
                dst.put_u8(INPUT_TAG_MOUSE_ABS);
                dst.put_i16(x);
                dst.put_i16(y);
                dst.put_u16(ref_w);
                dst.put_u16(ref_h);
            }
            Self::MouseMoveRel { dx, dy } => {
                dst.put_u8(INPUT_TAG_MOUSE_REL);
                dst.put_i16(dx);
                dst.put_i16(dy);
            }
            Self::MouseButton { button, down } => {
                dst.put_u8(INPUT_TAG_MOUSE_BTN);
                dst.put_u8(button);
                dst.put_u8(u8::from(down));
            }
            Self::MouseScroll {
                vertical,
                horizontal,
            } => {
                dst.put_u8(INPUT_TAG_SCROLL);
                dst.put_i16(vertical);
                dst.put_i16(horizontal);
            }
            Self::Key {
                vk,
                scancode,
                down,
                mods,
            } => {
                dst.put_u8(INPUT_TAG_KEY);
                dst.put_u16(vk);
                dst.put_u16(scancode);
                dst.put_u8(u8::from(down));
                dst.put_u8(mods);
            }
            Self::SpecialCombo { combo_id } => {
                dst.put_u8(INPUT_TAG_COMBO);
                dst.put_u8(combo_id);
            }
            Self::ResetInput => {
                dst.put_u8(INPUT_TAG_RESET);
            }
        }
    }

    pub async fn read_from<R: AsyncRead + Unpin>(r: &mut R) -> Result<Self, String> {
        let mut tag = [0u8; 1];
        r.read_exact(&mut tag).await.map_err(|e| e.to_string())?;
        match tag[0] {
            INPUT_TAG_MOUSE_ABS => {
                let mut b = [0u8; 8];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Ok(Self::MouseMoveAbs {
                    x: i16::from_be_bytes([b[0], b[1]]),
                    y: i16::from_be_bytes([b[2], b[3]]),
                    ref_w: u16::from_be_bytes([b[4], b[5]]),
                    ref_h: u16::from_be_bytes([b[6], b[7]]),
                })
            }
            INPUT_TAG_MOUSE_REL => {
                let mut b = [0u8; 4];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Ok(Self::MouseMoveRel {
                    dx: i16::from_be_bytes([b[0], b[1]]),
                    dy: i16::from_be_bytes([b[2], b[3]]),
                })
            }
            INPUT_TAG_MOUSE_BTN => {
                let mut b = [0u8; 2];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Ok(Self::MouseButton {
                    button: b[0],
                    down: b[1] != 0,
                })
            }
            INPUT_TAG_SCROLL => {
                let mut b = [0u8; 4];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Ok(Self::MouseScroll {
                    vertical: i16::from_be_bytes([b[0], b[1]]),
                    horizontal: i16::from_be_bytes([b[2], b[3]]),
                })
            }
            INPUT_TAG_KEY => {
                let mut b = [0u8; 6];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Ok(Self::Key {
                    vk: u16::from_be_bytes([b[0], b[1]]),
                    scancode: u16::from_be_bytes([b[2], b[3]]),
                    down: b[4] != 0,
                    mods: b[5],
                })
            }
            INPUT_TAG_COMBO => {
                let mut b = [0u8; 1];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Ok(Self::SpecialCombo { combo_id: b[0] })
            }
            INPUT_TAG_RESET => Ok(Self::ResetInput),
            other => Err(format!("unknown CoreInputEvent tag {other}")),
        }
    }
}

pub fn moonlight_event_to_core_input(ev: MoonlightInputEvent) -> Option<CoreInputEvent> {
    match ev {
        MoonlightInputEvent::MouseMoveRel { dx, dy } => {
            Some(CoreInputEvent::MouseMoveRel { dx, dy })
        }
        MoonlightInputEvent::MouseMoveAbs { x, y, ref_w, ref_h } => {
            Some(CoreInputEvent::MouseMoveAbs {
                x,
                y,
                ref_w: ref_w.max(1) as u16,
                ref_h: ref_h.max(1) as u16,
            })
        }
        MoonlightInputEvent::MouseButton { action, button } => Some(CoreInputEvent::MouseButton {
            button,
            down: action == BUTTON_ACTION_PRESS,
        }),
        MoonlightInputEvent::HighResScroll { delta_v, delta_h } => {
            Some(CoreInputEvent::MouseScroll {
                vertical: delta_v,
                horizontal: delta_h,
            })
        }
        MoonlightInputEvent::Keyboard {
            vk,
            down,
            modifiers,
        } => Some(CoreInputEvent::Key {
            vk: (vk as u16) & 0x00FF,
            scancode: 0,
            down,
            mods: modifiers,
        }),
        MoonlightInputEvent::ViewportChanged { .. } => None,
    }
}

// ================= Low-Level CoreClientSession =================

pub struct CoreClientStreams {
    pub video_rx: mpsc::Receiver<VideoFrame>,
    pub audio_rx: mpsc::Receiver<AudioPacket>,
    pub control_rx: mpsc::Receiver<ControlMessage>,
}

struct PendingClipboardAck {
    id: u64,
    sha256: [u8; 32],
    recorded_at: Instant,
    tx: oneshot::Sender<()>,
}

#[derive(Default)]
struct ClipboardAcks {
    next_id: u64,
    pending: Option<PendingClipboardAck>,
    unconfirmed: HashMap<[u8; 32], Instant>,
    closed: bool,
}

impl ClipboardAcks {
    fn prune_expired(&mut self, now: Instant) {
        self.unconfirmed.retain(|_, recorded_at| {
            now.saturating_duration_since(*recorded_at) < UNCONFIRMED_CLIPBOARD_TTL
        });
    }

    #[cfg(test)]
    fn begin(&mut self, sha256: [u8; 32]) -> Result<oneshot::Receiver<()>, String> {
        self.begin_at(sha256, Instant::now())
    }

    #[cfg(test)]
    fn begin_at(
        &mut self,
        sha256: [u8; 32],
        now: Instant,
    ) -> Result<oneshot::Receiver<()>, String> {
        self.begin_tracked_at(sha256, now).map(|(_, rx)| rx)
    }

    fn begin_tracked_at(
        &mut self,
        sha256: [u8; 32],
        now: Instant,
    ) -> Result<(u64, oneshot::Receiver<()>), String> {
        if self.closed {
            return Err("FastDesk Core control stream is closed".into());
        }
        // A serialized send can leave a waiter behind after timeout or cancellation.
        // ACKs have no sequence number, so that hash stays reserved until its ACK arrives
        // or the unconfirmed TTL expires.
        if let Some(previous) = self.pending.take() {
            self.unconfirmed
                .insert(previous.sha256, previous.recorded_at);
        }
        self.prune_expired(now);
        if self.unconfirmed.contains_key(&sha256) {
            return Err("previous write of this clipboard text is still unconfirmed".into());
        }
        if self.unconfirmed.len() >= MAX_UNCONFIRMED_CLIPBOARD_WRITES {
            return Err("too many unconfirmed clipboard writes on this session".into());
        }

        self.next_id = self.next_id.wrapping_add(1);
        let id = self.next_id;
        let (tx, rx) = oneshot::channel();
        self.pending = Some(PendingClipboardAck {
            id,
            sha256,
            recorded_at: now,
            tx,
        });
        Ok((id, rx))
    }

    fn cancel_pending(&mut self, id: u64, sha256: [u8; 32]) {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.id == id && p.sha256 == sha256)
        {
            self.pending = None;
        }
    }

    fn mark_unconfirmed(&mut self, id: u64, sha256: [u8; 32], now: Instant) {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.id == id && p.sha256 == sha256)
        {
            if let Some(previous) = self.pending.take() {
                self.unconfirmed.insert(previous.sha256, now);
            }
        }
    }

    fn resolve(&mut self, sha256: &str) {
        let mut digest = [0; 32];
        if hex::decode_to_slice(sha256, &mut digest).is_err() {
            return;
        }
        self.unconfirmed.remove(&digest);
        if self.pending.as_ref().map(|p| p.sha256) == Some(digest) {
            if let Some(pending) = self.pending.take() {
                let _ = pending.tx.send(());
            }
        }
    }

    fn close(&mut self) {
        self.closed = true;
        self.pending = None;
    }
}

struct ClipboardAcksCloseGuard(Arc<Mutex<ClipboardAcks>>);

impl Drop for ClipboardAcksCloseGuard {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .close();
    }
}

struct PendingHeaderGuard {
    acks: Arc<Mutex<ClipboardAcks>>,
    pending: Option<(u64, [u8; 32])>,
}

impl PendingHeaderGuard {
    fn disarm(&mut self) {
        self.pending = None;
    }
}

impl Drop for PendingHeaderGuard {
    fn drop(&mut self) {
        if let Some((id, sha256)) = self.pending.take() {
            self.acks
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .cancel_pending(id, sha256);
        }
    }
}

pub struct CoreClientSession {
    pub server_hello: ServerHello,
    conn: Connection,
    ctrl_send: Arc<AsyncMutex<SendStream>>,
    input_send: Arc<AsyncMutex<SendStream>>,
    clipboard_seq: AsyncMutex<u64>,
    clipboard_acks: Arc<Mutex<ClipboardAcks>>,
    reader_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    reassembler: Arc<Mutex<VideoReassembler>>,
    last_idr_req: Arc<Mutex<Option<Instant>>>,
    video_rx_rate: Arc<RxMeter>,
}

impl CoreClientSession {
    #[allow(clippy::too_many_arguments)]
    pub async fn attach(
        generation: u64,
        conn: Connection,
        client_ep_bytes: [u8; 32],
        auth_key: [u8; 32],
        client_name: String,
        client_os: OsKind,
        requested: StreamSpec,
        unlock_password: Option<String>,
        automatic: bool,
        last_drop: Option<String>,
        resume_session_id: Option<u64>,
    ) -> Result<(Self, CoreClientStreams), String> {
        let host_ep = conn.remote_id();
        let now = now_unix_secs();
        // CRITICAL: mobile crypto::compute_tunnel_hmac takes minute_bucket = unix_secs / 60!
        let hmac_tag = compute_tunnel_hmac(&auth_key, &client_ep_bytes, host_ep.as_bytes(), now / 60);
        let has_unlock = unlock_password
            .as_deref()
            .map(|s| !s.is_empty())
            .unwrap_or(false);

        let (mut ctrl_send, mut ctrl_recv) = conn
            .open_bi()
            .await
            .map_err(|e| format!("open core control stream: {e}"))?;

        let hello = ClientHello {
            protocol_version: CORE_PROTOCOL_VERSION,
            client_name,
            client_os,
            timestamp_secs: now,
            hmac_hex: hex::encode(hmac_tag),
            resume_session_id,
            requested,
            unlock_password,
            knows_takeover: true,
            automatic,
            last_drop,
        };
        write_json_frame(&mut ctrl_send, &hello).await?;
        stream_engine::mark_core_handshake(generation, "client_hello");

        let hello_timeout = if has_unlock {
            Duration::from_secs(14)
        } else {
            Duration::from_secs(10)
        };
        let server_hello: ServerHello =
            tokio::time::timeout(hello_timeout, read_json_frame(&mut ctrl_recv))
                .await
                .map_err(|_| "Core handshake timeout".to_string())??;

        if !server_hello.accepted {
            return Err(if server_hello.reject_reason.is_empty() {
                "remote host rejected FastDesk Core connection".into()
            } else {
                server_hello.reject_reason
            });
        }
        stream_engine::mark_core_handshake(generation, "server_hello");

        let input_send = conn
            .open_uni()
            .await
            .map_err(|e| format!("open core input stream: {e}"))?;

        // A bulk clipboard upload must not take priority over pointer/keyboard traffic.
        let _ = input_send.set_priority(8);

        let (video_tx, video_rx) = mpsc::channel(128);
        let (audio_tx, audio_rx) = mpsc::channel(64);
        let (control_tx, control_rx) = mpsc::channel(64);
        let reassembler = Arc::new(Mutex::new(VideoReassembler::default()));
        let ctrl_send_arc = Arc::new(AsyncMutex::new(ctrl_send));
        let last_idr_req = Arc::new(Mutex::new(None));
        let video_rx_rate = Arc::new(RxMeter::default());

        let mut tasks = Vec::new();

        // Control reader task (Stream 0)
        let ctrl_tx_bg = control_tx.clone();
        let clipboard_acks = Arc::new(Mutex::new(ClipboardAcks::default()));
        let acks_bg = Arc::clone(&clipboard_acks);
        let acks_close_guard = ClipboardAcksCloseGuard(Arc::clone(&clipboard_acks));
        tasks.push(tokio::spawn(async move {
            let _close_guard = acks_close_guard;
            while let Ok(msg) = read_json_frame::<_, ControlMessage>(&mut ctrl_recv).await {
                if let ControlMessage::ClipboardAck { sha256 } = msg {
                    acks_bg
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .resolve(&sha256);
                } else if ctrl_tx_bg.send(msg).await.is_err() {
                    break;
                }
            }
        }));

        // Datagram reader task (video shards + Opus audio)
        let conn_dg = conn.clone();
        let v_tx_dg = video_tx.clone();
        let a_tx_dg = audio_tx;
        let reasm_dg = Arc::clone(&reassembler);
        let ctrl_dg = Arc::clone(&ctrl_send_arc);
        let idr_dg = Arc::clone(&last_idr_req);
        let bytes_dg = Arc::clone(&video_rx_rate);
        tasks.push(tokio::spawn(async move {
            let mut nack_tick = tokio::time::interval(Duration::from_millis(4));
            nack_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut rtt_read: Option<Instant> = None;
            loop {
                let (nacks, reason, gap) = tokio::select! {
                    biased;
                    raw = conn_dg.read_datagram() => {
                        let Ok(raw) = raw else { break };
                        match parse_media_datagram(raw) {
                            Some(ParsedMediaDatagram::VideoShard { header, payload }) => {
                                bytes_dg.add(payload.len());
                                let mut g = reasm_dg.lock().unwrap_or_else(|e| e.into_inner());
                                let ev = g.push_shard(header, payload);
                                let mut reason = ev.request_idr.then_some("unrecoverable_loss");
                                for frame in ev.frames {
                                    if v_tx_dg.try_send(frame).is_err() {
                                        g.mark_awaiting_keyframe();
                                        reason = Some("client_queue_full");
                                        break;
                                    }
                                }
                                (ev.nacks, reason, g.keyframe_request_gap())
                            }
                            Some(ParsedMediaDatagram::Audio(pkt)) => {
                                let _ = a_tx_dg.try_send(pkt);
                                continue;
                            }
                            Some(ParsedMediaDatagram::VideoNack(_))
                            | Some(ParsedMediaDatagram::MicAudio(_))
                            | None => continue,
                        }
                    }
                    _ = nack_tick.tick() => {
                        let mut g = reasm_dg.lock().unwrap_or_else(|e| e.into_inner());
                        if rtt_read.is_none_or(|at| at.elapsed() >= Duration::from_millis(250)) {
                            rtt_read = Some(Instant::now());
                            let (_, ms) = classify_connection_path(&conn_dg);
                            if ms > 0 {
                                g.set_path_rtt(Duration::from_millis(ms.into()));
                            }
                        }
                        let ev = g.poll_nacks();
                        (ev.nacks, ev.request_idr.then_some("reassembler_timeout"), g.keyframe_request_gap())
                    }
                };
                for nack in nacks {
                    let _ = conn_dg.send_datagram(encode_video_nack_datagram(&nack));
                }
                if let Some(reason) = reason {
                    fire_idr_throttled(&ctrl_dg, &idr_dg, reason, gap);
                }
            }
        }));

        // Uni-stream reader task (persistent GOP stream 0xFB + one-shot giant IDR 0xFE)
        let conn_uni = conn.clone();
        let v_tx_uni = video_tx;
        let reasm_uni = Arc::clone(&reassembler);
        let ctrl_uni = Arc::clone(&ctrl_send_arc);
        let idr_uni = Arc::clone(&last_idr_req);
        let bytes_uni = Arc::clone(&video_rx_rate);
        tasks.push(tokio::spawn(async move {
            while let Ok(mut recv) = conn_uni.accept_uni().await {
                let v_tx_c = v_tx_uni.clone();
                let reasm_c = Arc::clone(&reasm_uni);
                let ctrl_c = Arc::clone(&ctrl_uni);
                let idr_c = Arc::clone(&idr_uni);
                let bytes_c = Arc::clone(&bytes_uni);
                tokio::spawn(async move {
                    let mut magic = [0u8; 1];
                    if recv.read_exact(&mut magic).await.is_err() {
                        return;
                    }
                    let push_frame = |frame: VideoFrame| -> Option<&'static str> {
                        bytes_c.add(frame.payload.len());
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
                                let gap = reasm_c.lock().unwrap_or_else(|e| e.into_inner()).keyframe_request_gap();
                                fire_idr_throttled(&ctrl_c, &idr_c, reason, gap);
                            }
                        }
                    } else if magic[0] == MAGIC_CLIPBOARD_STREAM {
                        match crate::host_clipboard::read(&mut recv).await {
                            Ok(copied) => crate::host_clipboard::put(generation, copied),
                            Err(e) => eprintln!("[FastDesk Core] host clipboard: {e}"),
                        }
                    } else if magic[0] == MAGIC_UNI_VIDEO {
                        if let Ok(rest) = recv.read_to_end(16 * 1024 * 1024).await {
                            let mut full = Vec::with_capacity(1 + rest.len());
                            full.push(magic[0]);
                            full.extend_from_slice(&rest);
                            if let Some(frame) = decode_uni_video_frame(Bytes::from(full)) {
                                if let Some(reason) = push_frame(frame) {
                                    let gap = reasm_c.lock().unwrap_or_else(|e| e.into_inner()).keyframe_request_gap();
                                fire_idr_throttled(&ctrl_c, &idr_c, reason, gap);
                                }
                            }
                        }
                    }
                });
            }
        }));

        Ok((
            Self {
                server_hello,
                conn,
                ctrl_send: ctrl_send_arc,
                input_send: Arc::new(AsyncMutex::new(input_send)),
                clipboard_seq: AsyncMutex::new(1),
                clipboard_acks,
                reader_tasks: Mutex::new(tasks),
                reassembler,
                last_idr_req,
                video_rx_rate,
            },
            CoreClientStreams {
                video_rx,
                audio_rx,
                control_rx,
            },
        ))
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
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
            .map_err(|e| format!("send core input: {e}"))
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
            .map_err(|e| format!("send core input batch: {e}"))
    }

    pub async fn reopen_input_stream(&self) -> Result<(), String> {
        if self.conn.close_reason().is_some() {
            return Err("connection closed".into());
        }
        let next = self
            .conn
            .open_uni()
            .await
            .map_err(|e| format!("reopen core input stream: {e}"))?;
        let _ = next.set_priority(10);
        let mut w = self.input_send.lock().await;
        *w = next;
        Ok(())
    }

    pub fn take_loss_ppm(&self) -> u32 {
        self.reassembler
            .lock()
            .map(|mut g| g.take_loss_ppm())
            .unwrap_or(0)
    }

    pub fn send_mic_pcm(&self, seq: u16, sample_rate: u32, pcm16: &[i16]) -> Result<(), String> {
        if pcm16.is_empty() {
            return Ok(());
        }
        if self.conn.close_reason().is_some() {
            return Err("connection closed".into());
        }
        let pkt = MicAudioPacket {
            seq,
            codec: MIC_CODEC_IMA_ADPCM,
            channels: 1,
            sample_rate,
            payload: encode_ima_adpcm_mono(pcm16),
        };
        self.conn
            .send_datagram(encode_mic_audio_datagram(&pkt))
            .map_err(|e| format!("send mic datagram: {e}"))
    }

    pub fn request_idr_throttled(&self, reason: &'static str) {
        if let Ok(mut g) = self.reassembler.lock() {
            g.mark_awaiting_keyframe();
        }
        fire_idr_throttled(
            &self.ctrl_send,
            &self.last_idr_req,
            reason,
            Duration::from_millis(250),
        );
    }

    /// The session goes on over another connection.
    fn leave(&self) {
        if let Ok(mut tasks) = self.reader_tasks.lock() {
            for t in tasks.drain(..) {
                t.abort();
            }
        }
        self.conn.close(0u32.into(), b"moved");
    }

    pub async fn close(&self, lock_host: bool) {
        self.clipboard_acks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .close();
        let _ = self
            .send_control(ControlMessage::Disconnect { lock_host })
            .await;
        if let Ok(mut tasks) = self.reader_tasks.lock() {
            for t in tasks.drain(..) {
                t.abort();
            }
        }
        self.conn.close(0u32.into(), b"client_closed");
    }

    #[cfg(test)]
    async fn push_clipboard_text(&self, text: &str) -> Result<bool, String> {
        self.push_clipboard_text_with_check(text, || Ok(())).await
    }

    async fn push_clipboard_text_with_check<F>(
        &self,
        text: &str,
        mut verify_active: F,
    ) -> Result<bool, String>
    where
        F: FnMut() -> Result<(), String>,
    {
        let data = text.as_bytes();
        if data.is_empty() || data.len() > MAX_CLIP_TEXT_BYTES {
            return Err(format!(
                "clipboard text length out of range ({} bytes)",
                data.len()
            ));
        }

        if !self.server_hello.capabilities.supports_clipboard {
            return Ok(false);
        }

        let mut seq = self
            .clipboard_seq
            .try_lock()
            .map_err(|_| "clipboard write already in progress".to_string())?;
        let sha256: [u8; 32] = Sha256::digest(data).into();
        let mut header = BytesMut::with_capacity(48);
        header.put_u8(MAGIC_CLIPBOARD_STREAM);
        header.put_u8(CLIP_KIND_TEXT);
        header.put_u16(0);
        header.put_u64(*seq);
        header.put_slice(&sha256);
        header.put_u32(data.len() as u32);

        let (ack_id, ack) = tokio::time::timeout(CLIPBOARD_WRITE_TIMEOUT, async {
            let mut stream = self
                .conn
                .open_uni()
                .await
                .map_err(|e| format!("open clipboard stream: {e}"))?;
            verify_active()?;
            let (ack_id, ack) = self
                .clipboard_acks
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .begin_tracked_at(sha256, Instant::now())?;
            let mut header_guard = PendingHeaderGuard {
                acks: Arc::clone(&self.clipboard_acks),
                pending: Some((ack_id, sha256)),
            };
            let _ = stream.set_priority(2);
            stream
                .write_all(&header)
                .await
                .map_err(|e| format!("send clipboard header: {e}"))?;
            header_guard.disarm();
            *seq = seq.saturating_add(1);
            stream
                .write_all(data)
                .await
                .map_err(|e| format!("send clipboard text: {e}"))?;
            stream
                .finish()
                .map_err(|e| format!("finish clipboard stream: {e}"))?;
            Ok::<_, String>((ack_id, ack))
        })
        .await
        .map_err(|_| "clipboard write timed out".to_string())??;

        let ack_timeout = clipboard_ack_timeout(data.len());
        match tokio::time::timeout(ack_timeout, ack).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) => {
                return Err(
                    "FastDesk Core control stream closed before clipboard confirmation"
                        .to_string(),
                );
            }
            Err(_) => {
                self.clipboard_acks
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .mark_unconfirmed(ack_id, sha256, Instant::now());
                return Err("host did not confirm the clipboard write".to_string());
            }
        }
        verify_active()?;
        Ok(true)
    }
}

fn fire_idr_throttled(
    ctrl_arc: &Arc<AsyncMutex<SendStream>>,
    gate: &Arc<Mutex<Option<Instant>>>,
    reason: &'static str,
    cooldown: Duration,
) {
    let should = {
        let mut g = gate.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if g.map(|prev| now.duration_since(prev) >= cooldown)
            .unwrap_or(true)
        {
            *g = Some(now);
            true
        } else {
            false
        }
    };
    if should {
        let ctrl_c = Arc::clone(ctrl_arc);
        crate::shared_runtime().spawn(async move {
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
}

// ================= High-Level Mobile Core Streaming Runtime =================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreStreamStartRequest {
    pub passphrase: String,
    pub peer_endpoint_id: String,
    #[serde(default)]
    pub direct_addrs: Vec<String>,
    #[serde(default)]
    pub relay_url: Option<String>,
    #[serde(default)]
    pub invite_code: Option<String>,
    #[serde(default)]
    pub secret_key_hex: Option<String>,
    #[serde(default = "default_client_name")]
    pub client_name: String,
    #[serde(default)]
    pub client_os: Option<String>,
    #[serde(default = "default_width")]
    pub width: u32,
    #[serde(default = "default_height")]
    pub height: u32,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default = "default_bitrate")]
    pub bitrate_kbps: u32,
    #[serde(default = "default_codec_str")]
    pub codec: String,
    #[serde(default)]
    pub chroma444: bool,
    #[serde(default)]
    pub ten_bit: bool,
    #[serde(default = "default_true")]
    pub color_full_range: bool,
    #[serde(default)]
    pub display_mode: Option<DisplayMode>,
    #[serde(default)]
    pub virtual_display: Option<bool>,
    #[serde(default)]
    pub privacy_screen: Option<bool>,
    #[serde(default)]
    pub dpi_percent: Option<u32>,
    #[serde(default)]
    pub target_display_id: Option<String>,
    #[serde(default)]
    pub vfr_enabled: Option<bool>,
    #[serde(default)]
    pub fec_group_size: Option<u8>,
    #[serde(default)]
    pub unlock_password: Option<String>,
    #[serde(default)]
    pub wire_format: u8,
    /// "auto", "direct", "tailscale", "relay" or "relay:<url>".
    #[serde(default)]
    pub line: String,
    /// Set for a reconnect the user did not ask for. It never takes the computer
    /// from another device.
    #[serde(default)]
    pub automatic: bool,
    /// The network of this device, such as "wifi" or "cellular". Only for the drop log.
    #[serde(default)]
    pub network: Option<String>,
    /// Optional Moonlight/Apollo fallback config used automatically when the peer rejects `fastdesk-core/1`.
    #[serde(default)]
    pub fallback_moonlight: Option<StreamStartRequest>,
}

impl CoreStreamStartRequest {
    pub fn to_stream_spec(&self) -> StreamSpec {
        let mut codec = VideoCodec::from_str_lossy(&self.codec);
        // Mobile hardware decoders currently target HEVC/H.264.
        if codec == VideoCodec::Av1 {
            codec = VideoCodec::Hevc;
        }
        let (chroma444, ten_bit) = if codec == VideoCodec::H264 {
            (false, false)
        } else {
            (self.chroma444, self.ten_bit)
        };
        let display_mode = self.display_mode.unwrap_or_else(|| {
            if self.virtual_display == Some(false) {
                DisplayMode::Physical
            } else {
                DisplayMode::SuperScreen
            }
        });
        let virtual_display = display_mode.uses_virtual_display();
        let privacy_screen = self
            .privacy_screen
            .unwrap_or_else(|| display_mode.hides_physical_displays());
        let fec = match self.fec_group_size.unwrap_or(4) {
            0 => 0,
            1 => 2,
            v => v.min(16),
        };
        StreamSpec {
            width: self.width.max(320),
            height: self.height.max(240),
            fps: self.fps.clamp(15, 240),
            bitrate_kbps: self.bitrate_kbps.clamp(1_000, 200_000),
            codec,
            chroma444,
            ten_bit,
            color_full_range: self.color_full_range,
            virtual_display,
            privacy_screen,
            display_mode,
            dpi_percent: self.dpi_percent,
            target_display_id: self
                .target_display_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            secondary_display: false,
            vfr_enabled: self.vfr_enabled.unwrap_or(true),
            fec_group_size: fec,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreDisplaysSnapshot {
    pub ok: bool,
    pub active: bool,
    pub session_id: u64,
    pub host_name: String,
    pub host_os: String,
    pub displays: Vec<RemoteDisplayInfo>,
    pub active_display_id: String,
    pub display_mode: DisplayMode,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub dpi_percent: Option<u32>,
    pub privacy_screen: bool,
    pub supports_virtual_display: bool,
    pub supports_privacy_screen: bool,
    pub supports_microphone: bool,
    pub mic_active: bool,
    pub mic_device: String,
    pub mic_message: String,
    pub desktop_state: String,
    pub last_unlock_ok: Option<bool>,
    pub last_unlock_message: Option<String>,
}

impl Default for CoreDisplaysSnapshot {
    fn default() -> Self {
        Self {
            ok: true,
            active: false,
            session_id: 0,
            host_name: String::new(),
            host_os: String::new(),
            displays: Vec::new(),
            active_display_id: String::new(),
            display_mode: DisplayMode::SuperScreen,
            codec: String::new(),
            width: 0,
            height: 0,
            fps: 0,
            dpi_percent: None,
            privacy_screen: false,
            supports_virtual_display: false,
            supports_privacy_screen: false,
            supports_microphone: false,
            mic_active: false,
            mic_device: String::new(),
            mic_message: String::new(),
            desktop_state: DesktopState::Normal.as_str().into(),
            last_unlock_ok: None,
            last_unlock_message: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreConnectResult {
    pub ok: bool,
    pub session_gen: u64,
    pub session_id: u64,
    pub host_name: String,
    pub host_os: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub link_mode: String,
    pub rtt_ms: u32,
    pub display_mode: DisplayMode,
    pub active_display_id: String,
    pub displays: Vec<RemoteDisplayInfo>,
    pub supports_virtual_display: bool,
    pub supports_privacy_screen: bool,
    pub supports_microphone: bool,
    pub pre_unlock_attempted: bool,
    pub pre_unlock_ok: bool,
    pub deferred_display_pending: bool,
}

#[derive(Debug, Clone)]
pub struct CoreConnectError {
    pub message: String,
    pub fallback_recommended: bool,
}

pub(crate) mod overview;

mod keeper;

struct ActiveCoreHandle {
    overview: overview::MonitorFeeds,
    session_gen: u64,
    road: Arc<Road>,
    session: Arc<CoreClientSession>,
    #[cfg(target_os = "android")]
    route_watch: crate::route_watch::RouteWatch,
    input_tx: mpsc::Sender<Vec<CoreInputEvent>>,
    abr: Mutex<AdaptiveBitrateController>,
    pump_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    closed: AtomicBool,
    /// Another connection is taking over. This one may end without ending the session.
    moving: AtomicBool,
    ended: AtomicBool,
    health: Mutex<Health>,
    /// The host's 32-bit capture clock, extended. It goes on over the next connection.
    clock: Arc<Mutex<CaptureClock>>,
}

/// Whether the path itself is bad. A direct path that loses pictures while it carries more than
/// a relay would only needs a lower bitrate.
fn loses_too_much(mode: &str, loss_ppm: u32, peak_kbps: u32) -> bool {
    loss_ppm >= 80_000 && (mode == "relay" || peak_kbps <= 8_000)
}

/// How the connection has been doing, once per second or more.
#[derive(Debug, Clone, Copy, Default)]
struct Health {
    /// Nothing arrives, although the host was asked.
    silent: bool,
    /// Seconds in a row in which a lot was lost or very late.
    bad: u32,
    /// Both devices are in the same local network.
    lan: bool,
    rtt_ms: u32,
}

#[derive(Default)]
struct CaptureClock {
    last: Option<u32>,
    us: u64,
}

impl CaptureClock {
    fn read(&mut self, capture_ts_us: u32, since_start: Duration) -> u64 {
        match self.last {
            None if capture_ts_us == 0 => return since_start.as_micros() as u64,
            None => self.us = capture_ts_us.into(),
            Some(last) => self.us = self.us.saturating_add(capture_ts_us.wrapping_sub(last).into()),
        }
        self.last = Some(capture_ts_us);
        self.us
    }
}

/// What the next connection takes over from the running one.
struct Resume {
    session_id: u64,
    kbps: u32,
    relayed: bool,
    clock: Arc<Mutex<CaptureClock>>,
    /// Why, for the log of the host.
    reason: Option<String>,
}

impl ActiveCoreHandle {
    async fn close(&self, lock_host: bool) {
        self.session.close(lock_host).await;
    }

    fn live(&self) -> bool {
        !self.closed.load(Ordering::Relaxed) && stream_engine::current_session_gen() == self.session_gen
    }

    /// Runs once, from whichever task sees the link end first.
    fn end(&self) {
        if !self.live() || self.moving.load(Ordering::SeqCst) || self.ended.swap(true, Ordering::SeqCst) {
            return;
        }
        {
            let mut ds = manager().display_state.lock().unwrap_or_else(|e| e.into_inner());
            ds.active = false;
            ds.mic_active = false;
            ds.mic_device.clear();
            ds.mic_message.clear();
        }
        if let Some(reason) = self.session.connection().close_reason() {
            stream_engine::set_end_reason(self.session_gen, crate::liveness::end_reason(&reason));
        }
        stream_engine::set_core_stopped(self.session_gen, "远端桌面连接已断开");
    }

    fn abort_pumps(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.overview.stop_all();
        self.session
            .clipboard_acks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .close();
        #[cfg(target_os = "android")]
        self.route_watch.abort();
        if let Ok(mut g) = self.pump_tasks.lock() {
            for t in g.drain(..) {
                t.abort();
            }
        }
    }
}

struct CoreManager {
    active: Mutex<Option<Arc<ActiveCoreHandle>>>,
    display_state: Mutex<CoreDisplaysSnapshot>,
    display_switch: tokio::sync::Mutex<()>,
    display_update: tokio::sync::Notify,
    display_change_seq: AtomicU64,
    resized: tokio::sync::Notify,
    unlocked: tokio::sync::Notify,
    mic_updated: tokio::sync::Notify,
    mic_seq: AtomicU32,
    /// Takes the line the user asks for during a session.
    lines: Mutex<Option<(u64, mpsc::UnboundedSender<Line>)>>,
    /// How the last connection ended, until the next one tells the host.
    last_drop: Mutex<Option<String>>,
    /// The most this session may use. The user can change the quality while it runs.
    ceiling_kbps: AtomicU32,
    /// Where the host last saw the pointer and the caret.
    pointer: Mutex<Option<PointerAt>>,
}

/// Fractions of the streamed display, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointerAt {
    pub mouse: (f32, f32),
    /// The caret of the focused text field, when the computer can tell.
    pub caret: Option<(f32, f32)>,
}

impl CoreManager {
    fn new() -> Self {
        Self {
            active: Mutex::new(None),
            display_state: Mutex::new(CoreDisplaysSnapshot::default()),
            lines: Mutex::new(None),
            last_drop: Mutex::new(None),
            ceiling_kbps: AtomicU32::new(0),
            pointer: Mutex::new(None),
            display_switch: tokio::sync::Mutex::new(()),
            display_update: tokio::sync::Notify::new(),
            display_change_seq: AtomicU64::new(0),
            resized: tokio::sync::Notify::new(),
            unlocked: tokio::sync::Notify::new(),
            mic_updated: tokio::sync::Notify::new(),
            mic_seq: AtomicU32::new(1),
        }
    }
}

fn manager() -> &'static CoreManager {
    static MGR: OnceLock<CoreManager> = OnceLock::new();
    MGR.get_or_init(CoreManager::new)
}

fn is_core_unsupported_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("alpn")
        || lower.contains("application protocol")
        || lower.contains("no_application_protocol")
        || lower.contains("core_host_unavailable")
        || lower.contains("protocol")
        || lower.contains("unsupported")
}

fn decode_secret_key_hex(raw: Option<&str>) -> Option<[u8; 32]> {
    let s = raw?.trim();
    let bytes = hex::decode(s).ok()?;
    let arr: [u8; 32] = bytes.try_into().ok()?;
    Some(arr)
}

async fn establish_core_session(
    req: &CoreStreamStartRequest,
    my_gen: u64,
) -> Result<CoreConnectResult, CoreConnectError> {
    let failed = |message: String| CoreConnectError { message, fallback_recommended: false };
    let keys: WorkspaceKeys = derive_workspace_keys(&req.passphrase).map_err(failed)?;
    let target = Target::new(
        &req.peer_endpoint_id,
        &req.direct_addrs,
        req.relay_url.as_deref(),
        req.invite_code.as_deref(),
        decode_secret_key_hex(req.secret_key_hex.as_deref()),
    )
    .map_err(failed)?;
    let line = Line::parse(&req.line);
    // Finding a direct path takes seconds and can fail. The picture comes first, over whatever
    // answers, and the session then moves to the line the user picked.
    let mut first = if matches!(line, Line::Relay(_)) { line.clone() } else { Line::Auto };
    lines::update_status(|s| *s = LineStatus { chosen: line.name(), switching: line != first, ..Default::default() });
    let route = lines::reach(&target, &first, CORE_ALPN, true).await.map_err(|e| {
        let message = format!("fastdesk-core/1 {e}");
        CoreConnectError { fallback_recommended: is_core_unsupported_error(&message), message }
    })?;
    if line == Line::Direct && route.road.direct {
        first = Line::Direct;
        lines::update_status(|s| s.switching = false);
    }
    let result = run_session(req, &keys, &target, route, my_gen, None).await?;
    keeper::start(req.clone(), keys, target, first, line, my_gen);
    Ok(result)
}

/// Runs the session over this connection. With `resume` it goes on where the last one left off:
/// the host keeps its encoder, and the picture does not go black.
async fn run_session(
    req: &CoreStreamStartRequest,
    keys: &WorkspaceKeys,
    target: &Target,
    route: Route,
    my_gen: u64,
    resume: Option<Resume>,
) -> Result<CoreConnectResult, CoreConnectError> {
    let Route { road, conn } = route;
    let endpoint = road.endpoint.clone();
    if stream_engine::current_session_gen() != my_gen {
        conn.close(0u32.into(), b"superseded");
        return Err(CoreConnectError {
            message: "session superseded".into(),
            fallback_recommended: false,
        });
    }

    let mut spec = req.to_stream_spec();
    let (route, rtt) = classify_connection_path(&conn);
    let relayed = route == "relay";
    let mut abr = AdaptiveBitrateController::for_stream_start(0, relayed, route == "lan", Some(rtt));
    abr.set_ceiling(manager().ceiling_kbps.load(Ordering::Relaxed));
    if let Some(old) = &resume {
        let start = abr.current_bitrate_kbps();
        // The rate that worked on a direct path may be too much for the relay, and what the
        // relay carried says nothing about a direct path.
        abr.start_at(match (relayed, old.relayed || route == "lan") {
            (true, _) => old.kbps.min(start),
            (false, true) => old.kbps.max(start),
            (false, false) => old.kbps.max(6_000),
        });
    }
    spec.bitrate_kbps = abr.current_bitrate_kbps();
    let client_os = req
        .client_os
        .as_deref()
        .map(OsKind::from_str_lossy)
        .unwrap_or(OsKind::Unknown);
    let unlock_pw = req
        .unlock_password
        .clone()
        .filter(|s| !s.is_empty() && resume.is_none());

    // Only a new session shows its steps.
    let shown = if resume.is_none() { my_gen } else { 0 };
    stream_engine::mark_core_handshake(shown, "quic");
    let last_drop = match &resume {
        Some(old) => old.reason.clone(),
        None => manager().last_drop.lock().unwrap_or_else(|e| e.into_inner()).take(),
    };
    let (session, streams) = match CoreClientSession::attach(
        shown,
        conn.clone(),
        *endpoint.id().as_bytes(),
        *keys.auth_key(),
        req.client_name.clone(),
        client_os,
        spec,
        unlock_pw,
        // Going on never takes the computer from another device.
        req.automatic || resume.is_some(),
        last_drop,
        resume.as_ref().map(|old| old.session_id),
    )
    .await
    {
        Ok(pair) => pair,
        Err(e) => {
            // The host's reason may arrive just after its answer.
            if let Ok(reason) = tokio::time::timeout(Duration::from_millis(300), conn.closed()).await {
                stream_engine::set_end_reason(my_gen, crate::liveness::end_reason(&reason));
            }
            conn.close(1u32.into(), b"handshake_failed");
            return Err(CoreConnectError {
                fallback_recommended: is_core_unsupported_error(&e),
                message: e,
            });
        }
    };

    if stream_engine::current_session_gen() != my_gen {
        session.close(false).await;
        return Err(CoreConnectError {
            message: "session superseded".into(),
            fallback_recommended: false,
        });
    }

    let hello = session.server_hello.clone();
    let (link_mode, rtt_ms) = classify_connection_path(session.connection());
    let codec_label = hello.negotiated.codec_label();
    let is_hevc = hello.negotiated.codec == VideoCodec::Hevc;

    let display_snap = CoreDisplaysSnapshot {
        ok: true,
        active: true,
        session_id: hello.session_id,
        host_name: hello.host_name.clone(),
        host_os: hello.host_os.as_str().into(),
        displays: hello.displays.clone(),
        active_display_id: hello.active_display_id.clone(),
        display_mode: hello.negotiated.display_mode,
        codec: codec_label.clone(),
        width: hello.negotiated.width,
        height: hello.negotiated.height,
        fps: hello.negotiated.fps,
        dpi_percent: hello.negotiated.dpi_percent,
        privacy_screen: hello.negotiated.privacy_screen,
        supports_virtual_display: hello.capabilities.supports_virtual_display,
        supports_privacy_screen: hello.capabilities.supports_privacy_screen,
        supports_microphone: hello.capabilities.supports_microphone,
        mic_active: false,
        mic_device: String::new(),
        mic_message: String::new(),
        desktop_state: DesktopState::Normal.as_str().into(),
        last_unlock_ok: if hello.pre_unlock_attempted {
            Some(hello.pre_unlock_ok)
        } else {
            None
        },
        last_unlock_message: None,
    };
    // A host that has lost the session starts a new one, with its own display and size.
    let goes_on = resume.is_some() && hello.resumed;
    let clock = resume.filter(|_| goes_on).map(|old| old.clock).unwrap_or_default();
    let session_arc = Arc::new(session);
    let (input_tx, mut input_rx) = mpsc::channel::<Vec<CoreInputEvent>>(256);

    let handle = Arc::new(ActiveCoreHandle {
        overview: overview::MonitorFeeds::new(*keys.auth_key(), client_os, target.clone()),
        session_gen: my_gen,
        road,
        session: Arc::clone(&session_arc),
        #[cfg(target_os = "android")]
        route_watch: crate::route_watch::RouteWatch::subscribe(&endpoint, session_arc.connection()),
        input_tx,
        abr: Mutex::new(abr),
        pump_tasks: Mutex::new(Vec::new()),
        closed: AtomicBool::new(false),
        moving: AtomicBool::new(false),
        ended: AtomicBool::new(false),
        health: Mutex::default(),
        clock: Arc::clone(&clock),
    });

    // Publish under the same lock used by stop. A late ServerHello must never
    // displace a newer session or restore the previous display after cancellation.
    let prev = {
        let mut g = manager().active.lock().unwrap_or_else(|e| e.into_inner());
        if stream_engine::current_session_gen() == my_gen {
            if !goes_on {
                *manager()
                    .display_state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = display_snap;
                stream_engine::set_core_connected(
                    my_gen,
                    is_hevc,
                    &codec_label,
                    hello.negotiated.width,
                    hello.negotiated.height,
                    hello.negotiated.fps,
                    &link_mode,
                    rtt_ms,
                    hello.negotiated.display_mode.as_str(),
                    &hello.active_display_id,
                );
            }
            Some(g.replace(Arc::clone(&handle)))
        } else {
            None
        }
    };
    let Some(prev) = prev else {
        session_arc.close(false).await;
        return Err(CoreConnectError {
            message: "session superseded".into(),
            fallback_recommended: false,
        });
    };
    if let Some(old) = prev {
        old.abort_pumps();
        if goes_on {
            old.session.leave();
        } else {
            tokio::spawn(async move {
                old.close(false).await;
            });
        }
    }
    if goes_on {
        stream_engine::core_moved(my_gen, link_mode.clone(), rtt_ms);
        // The host asks for these once per connection.
        let kbps = handle.abr.lock().unwrap_or_else(|e| e.into_inner()).current_bitrate_kbps();
        let _ = handle.session.send_control(ControlMessage::SetBitrate { bitrate_kbps: kbps }).await;
        if cursor::is_watched() {
            let _ = handle.session.send_control(ControlMessage::WatchPointer { enabled: true }).await;
        }
    } else {
        cursor::begin();
    }

    let CoreClientStreams {
        mut video_rx,
        mut audio_rx,
        mut control_rx,
    } = streams;

    // Task 1: Video frame pump -> stream_engine (Annex-B -> HVCC/AVCC or Annex-B)
    let sess_vid = Arc::clone(&session_arc);
    let h_vid = Arc::clone(&handle);
    let t_video = tokio::spawn(async move {
        let started_at = Instant::now();
        let mut watchdog = tokio::time::interval(Duration::from_secs(1));
        watchdog.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let frame = tokio::select! {
                frame = video_rx.recv() => match frame {
                    Some(frame) => frame,
                    None => break,
                },
                _ = watchdog.tick() => {
                    if h_vid.closed.load(Ordering::Relaxed)
                        || stream_engine::current_session_gen() != my_gen
                        || sess_vid.connection().close_reason().is_some()
                    {
                        break;
                    }
                    if stream_engine::core_video_probe_due(my_gen) {
                        // A quiet desktop may still have a usable reference frame.
                        // Request a refresh without dropping subsequent delta frames.
                        fire_idr_throttled(
                            &sess_vid.ctrl_send,
                            &sess_vid.last_idr_req,
                            "mobile_video_quiet",
                            Duration::from_millis(250),
                        );
                    }
                    continue;
                }
            };
            if h_vid.closed.load(Ordering::Relaxed)
                || stream_engine::current_session_gen() != my_gen
            {
                break;
            }
            let pts_us = clock
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .read(frame.meta.capture_ts_us, started_at.elapsed());

            let (cur_w, cur_h) = {
                let ds = manager()
                    .display_state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                (ds.width, ds.height)
            };
            let frame_is_hevc = frame.meta.codec == VideoCodec::Hevc;
            let ok = stream_engine::push_core_annexb_frame(
                my_gen,
                frame_is_hevc,
                cur_w,
                cur_h,
                frame.meta.is_keyframe(),
                pts_us,
                &frame.payload,
            );
            if !ok {
                sess_vid.request_idr_throttled("mobile_decoder_need_idr");
            }
        }
    });

    // Task 2: Forward Opus to the bounded mobile playback queue.
    let h_aud = Arc::clone(&handle);
    let t_audio = tokio::spawn(async move {
        while let Some(packet) = audio_rx.recv().await {
            if h_aud.closed.load(Ordering::Relaxed)
                || stream_engine::current_session_gen() != my_gen
            {
                break;
            }
            stream_engine::push_core_audio_packet(my_gen, packet);
        }
    });

    // Task 3: Control message pump (DisplayChanged, DisplayList, Pong, EncoderStats, UnlockResult)
    let h_ctrl = Arc::clone(&handle);
    let t_control = tokio::spawn(async move {
        while let Some(msg) = control_rx.recv().await {
            if h_ctrl.closed.load(Ordering::Relaxed)
                || stream_engine::current_session_gen() != my_gen
            {
                break;
            }
            match msg {
                ControlMessage::DisplayChanged {
                    width,
                    height,
                    fps,
                    display_mode,
                    dpi_percent,
                    active_display_id,
                    displays,
                    ..
                } => {
                    {
                        let mut ds = manager()
                            .display_state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        ds.width = width;
                        ds.height = height;
                        ds.fps = fps;
                        ds.display_mode = display_mode;
                        ds.dpi_percent = dpi_percent;
                        ds.privacy_screen = display_mode.hides_physical_displays();
                        if !active_display_id.is_empty() {
                            ds.active_display_id = active_display_id.clone();
                        }
                        if !displays.is_empty() {
                            ds.displays = displays;
                        }
                    }
                    manager()
                        .display_change_seq
                        .fetch_add(1, Ordering::Release);
                    manager().display_update.notify_waiters();
                    manager().resized.notify_waiters();
                    stream_engine::update_core_display(
                        my_gen,
                        width,
                        height,
                        fps,
                        display_mode.as_str(),
                        &active_display_id,
                    );
                }
                ControlMessage::DisplayList {
                    active_display_id,
                    displays,
                } => {
                    let mut ds = manager()
                        .display_state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    if !active_display_id.is_empty() {
                        ds.active_display_id = active_display_id;
                    }
                    ds.displays = displays;
                    manager().display_update.notify_waiters();
                }
                ControlMessage::PointerAt { x, y, caret } => {
                    let part = |v: u16| f32::from(v) / 65535.0;
                    cursor::reported((part(x).into(), part(y).into()));
                    *manager().pointer.lock().unwrap_or_else(|e| e.into_inner()) = Some(PointerAt {
                        mouse: (part(x), part(y)),
                        caret: caret.map(|(x, y)| (part(x), part(y))),
                    });
                }
                ControlMessage::Pong { seq, .. } => {
                    stream_engine::update_core_metrics(
                        my_gen,
                        stream_engine::CoreMetric::Pong(seq),
                    );
                }
                ControlMessage::EncoderStats {
                    width,
                    height,
                    desktop_state,
                    ..
                } => {
                    {
                        let mut ds = manager()
                            .display_state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        ds.desktop_state = desktop_state.as_str().into();
                        if width > 0 && height > 0 {
                            ds.width = width;
                            ds.height = height;
                        }
                    }
                    stream_engine::update_core_metrics(
                        my_gen,
                        stream_engine::CoreMetric::DesktopState(desktop_state.as_str()),
                    );
                }
                ControlMessage::UnlockResult { ok, message } => {
                    let mut ds = manager()
                        .display_state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    ds.last_unlock_ok = Some(ok);
                    ds.last_unlock_message = Some(message);
                    drop(ds);
                    manager().unlocked.notify_waiters();
                }
                ControlMessage::MicrophoneStatus {
                    active,
                    device_name,
                    message,
                } => {
                    let mut ds = manager()
                        .display_state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    ds.mic_active = active;
                    ds.mic_device = device_name;
                    ds.mic_message = message;
                    drop(ds);
                    manager().mic_updated.notify_waiters();
                }
                ControlMessage::BitrateApplied { .. } | _ => {}
            }
        }
        h_ctrl.end();
    });

    // Task 4: Non-blocking binary input writer (Stream 1)
    let sess_in = Arc::clone(&session_arc);
    let h_in = Arc::clone(&handle);
    let t_input = tokio::spawn(async move {
        while let Some(batch) = input_rx.recv().await {
            if h_in.closed.load(Ordering::Relaxed) || stream_engine::current_session_gen() != my_gen
            {
                break;
            }
            let batch = drain_ready_input(batch, &mut input_rx);
            if sess_in.send_input_batch(&batch).await.is_err() {
                if sess_in.reopen_input_stream().await.is_err()
                    || sess_in.send_input_batch(&batch).await.is_err()
                {
                    h_in.end();
                    break;
                }
            }
        }
    });

    // Task 5: Ping heartbeat (RTT measurement, dead-link detection + host desktop_state & deferred display promotion)
    let sess_ping = Arc::clone(&session_arc);
    let h_ping = Arc::clone(&handle);
    let network = req.network.clone().unwrap_or_default();
    let t_ping = tokio::spawn(async move {
        let seq = AtomicU64::new(1);
        let mut link = crate::liveness::Liveness::new(crate::liveness::received(sess_ping.connection()));
        let mut last_nacked = 0u64;
        let mut best_ms = u32::MAX;
        loop {
            tokio::time::sleep(link.wait()).await;
            if !h_ping.live() || sess_ping.connection().close_reason().is_some() {
                break;
            }
            // The keeper looks for another way as soon as this one is suspicious.
            let lost = link.lost(crate::liveness::received(sess_ping.connection()));
            h_ping.health.lock().unwrap_or_else(|e| e.into_inner()).silent = link.suspect();
            if lost && !h_ping.moving.load(Ordering::SeqCst) {
                let (mode, ms) = classify_connection_path(sess_ping.connection());
                *manager().last_drop.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(format!("{network} {mode} {ms} ms, silent {} ms, no answer", link.silence().as_millis()).trim().into());
                h_ping.end();
                break;
            }
            let s = seq.fetch_add(1, Ordering::Relaxed);
            let (mode, ms) = classify_connection_path(sess_ping.connection());
            // Without these samples a phone keeps asking a slow link for more than it can carry.
            let rx = sess_ping.video_rx_rate.take();
            // Silence says that the link is gone, not that it needs a lower rate.
            let heard = link.silence().is_zero();
            if let Some(rtt_ms) = stream_engine::core_rtt(my_gen, ms).filter(|_| heard) {
                let (loss_ppm, nacked) = {
                    let mut g = sess_ping.reassembler.lock().unwrap_or_else(|e| e.into_inner());
                    (g.take_loss_ppm(), g.smoothness_stats().0)
                };
                if ms > 0 {
                    best_ms = best_ms.min(ms);
                }
                {
                    let mut health = h_ping.health.lock().unwrap_or_else(|e| e.into_inner());
                    let late = rtt_ms >= best_ms.saturating_mul(4).max(400);
                    health.bad = if loses_too_much(&mode, loss_ppm, rx.peak_kbps) || late { health.bad + 1 } else { 0 };
                    // Once a direct connection proves itself on LAN, keep it latched as LAN so a
                    // transient Wi-Fi spike never kicks same-room traffic back to public relay.
                    if mode == "lan" {
                        health.lan = true;
                    } else if mode == "relay" {
                        health.lan = false;
                    }
                    health.rtt_ms = ms;
                }
                let effective_lan = mode == "lan"
                    || (mode != "relay" && h_ping.health.lock().unwrap_or_else(|e| e.into_inner()).lan);
                let sample = NetworkSample {
                    rtt_ms,
                    loss_ppm,
                    is_relay: mode == "relay",
                    is_lan: effective_lan,
                    client_queue_frames: None,
                    observed_rx_kbps: Some(rx.average_kbps),
                    peak_rx_kbps: Some(rx.peak_kbps),
                };
                let (before, next) = {
                    let mut abr = h_ping.abr.lock().unwrap_or_else(|e| e.into_inner());
                    let before = abr.current_bitrate_kbps();
                    (before, abr.on_sample_with_nack_recoveries(sample, nacked - last_nacked))
                };
                last_nacked = nacked;
                if next.target_bitrate_kbps != before {
                    let _ = sess_ping.send_control(ControlMessage::SetBitrate { bitrate_kbps: next.target_bitrate_kbps }).await;
                }
                if next.changed {
                    let _ = sess_ping.send_control(ControlMessage::SetFec { group_size: next.fec_group_size }).await;
                }
            }
            stream_engine::update_core_metrics(
                my_gen,
                stream_engine::CoreMetric::Probe(s, mode, ms),
            );
            if sess_ping
                .send_control(ControlMessage::Ping {
                    seq: s,
                    client_ts_us: now_unix_us(),
                })
                .await
                .is_err()
            {
                break;
            }
        }
    });

    if let Ok(mut g) = handle.pump_tasks.lock() {
        let tasks = [t_video, t_audio, t_control, t_input, t_ping];
        if handle.closed.load(Ordering::SeqCst) {
            // stop may have drained this list while the tasks were being spawned.
            for task in tasks {
                task.abort();
            }
        } else {
            g.extend(tasks);
        }
    }

    Ok(CoreConnectResult {
        ok: true,
        session_gen: my_gen,
        session_id: hello.session_id,
        host_name: hello.host_name,
        host_os: hello.host_os.as_str().into(),
        codec: codec_label,
        width: hello.negotiated.width,
        height: hello.negotiated.height,
        fps: hello.negotiated.fps,
        link_mode,
        rtt_ms,
        display_mode: hello.negotiated.display_mode,
        active_display_id: hello.active_display_id,
        displays: hello.displays,
        supports_virtual_display: hello.capabilities.supports_virtual_display,
        supports_privacy_screen: hello.capabilities.supports_privacy_screen,
        supports_microphone: hello.capabilities.supports_microphone,
        pre_unlock_attempted: hello.pre_unlock_attempted,
        pre_unlock_ok: hello.pre_unlock_ok,
        deferred_display_pending: hello.deferred_display_pending,
    })
}

/// Start a native FastDesk Core (`fastdesk-core/1`) stream asynchronously.
/// If `req.fallback_moonlight` is provided and the remote peer rejects `fastdesk-core/1`,
/// seamlessly falls back to Apollo/Moonlight under the same `session_gen`.
pub fn start_core_stream(req: CoreStreamStartRequest) -> u64 {
    let spec = req.to_stream_spec();
    manager().ceiling_kbps.store(spec.bitrate_kbps, Ordering::Relaxed);
    let codec_label = spec.codec_label();
    let is_hevc = spec.codec == VideoCodec::Hevc;
    let my_gen = stream_engine::begin_core_session(
        req.wire_format,
        spec.width,
        spec.height,
        spec.fps,
        &codec_label,
        is_hevc,
    );

    shared_runtime().spawn(async move {
        match establish_core_session(&req, my_gen).await {
            Ok(_) => {}
            Err(err) => {
                if stream_engine::current_session_gen() != my_gen {
                    return;
                }
                if err.fallback_recommended {
                    if let Some(ml_req) = req.fallback_moonlight.clone() {
                        stream_engine::fallback_to_moonlight(ml_req, my_gen);
                        return;
                    }
                }
                stream_engine::set_core_error(my_gen, err.message, err.fallback_recommended);
            }
        }
    });

    my_gen
}

/// Connect to a remote peer over `fastdesk-core/1` and wait for `ServerHello` before returning.
/// On failure, returns `CoreConnectError` indicating whether Apollo/Moonlight fallback is recommended.
pub async fn connect_core(req: CoreStreamStartRequest) -> Result<CoreConnectResult, CoreConnectError> {
    let spec = req.to_stream_spec();
    manager().ceiling_kbps.store(spec.bitrate_kbps, Ordering::Relaxed);
    let codec_label = spec.codec_label();
    let is_hevc = spec.codec == VideoCodec::Hevc;
    let my_gen = stream_engine::begin_core_session(
        req.wire_format,
        spec.width,
        spec.height,
        spec.fps,
        &codec_label,
        is_hevc,
    );

    match establish_core_session(&req, my_gen).await {
        Ok(res) => Ok(res),
        Err(err) => {
            if stream_engine::current_session_gen() == my_gen {
                stream_engine::set_core_error(
                    my_gen,
                    err.message.clone(),
                    err.fallback_recommended,
                );
            }
            Err(err)
        }
    }
}

/// Moves the running session to another line. The app reads the outcome from the stream status.
pub fn core_set_line(line: &str) -> bool {
    let lines = manager().lines.lock().unwrap_or_else(|e| e.into_inner());
    let Some((gen, ask)) = lines.as_ref() else { return false };
    *gen == stream_engine::current_session_gen() && ask.send(Line::parse(line)).is_ok()
}

/// The direct address in use, for other traffic to the same computer.
pub(crate) fn direct_route(peer: &EndpointId) -> Option<(Arc<Road>, std::net::SocketAddr)> {
    let h = active_handle().ok().filter(|h| h.road.direct && h.session.connection().remote_id() == *peer)?;
    let paths = h.session.connection().paths();
    let to = paths.iter().find(|p| p.is_selected()).map(|p| p.remote_addr().clone());
    match to {
        Some(TransportAddr::Ip(to)) => Some((Arc::clone(&h.road), to)),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) fn active_connection_id() -> Option<usize> {
    active_handle().ok().map(|h| h.session.connection().stable_id())
}

impl PointerAt {
    pub fn floats(&self) -> [f32; 4] {
        let (x, y) = self.caret.unwrap_or((-1.0, -1.0));
        [self.mouse.0, self.mouse.1, x, y]
    }
}

/// Ask the host to report the pointer while the phone has to follow it. False when it cannot.
pub fn core_watch_pointer(enabled: bool) -> bool {
    *manager().pointer.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let Ok(h) = active_handle() else { return false };
    if !h.session.server_hello.capabilities.supports_pointer {
        return false;
    }
    cursor::watch(enabled);
    shared_runtime().spawn(async move {
        let _ = h.session.send_control(ControlMessage::WatchPointer { enabled }).await;
    });
    true
}

pub fn core_pointer() -> Option<PointerAt> {
    *manager().pointer.lock().unwrap_or_else(|e| e.into_inner())
}

fn active_handle() -> Result<Arc<ActiveCoreHandle>, String> {
    let g = manager().active.lock().unwrap_or_else(|e| e.into_inner());
    let Some(h) = g.as_ref() else {
        return Err("no active FastDesk Core session".into());
    };
    if h.closed.load(Ordering::Relaxed)
        || h.session.connection().close_reason().is_some()
        || stream_engine::current_session_gen() != h.session_gen
    {
        return Err("FastDesk Core session is closed".into());
    }
    Ok(Arc::clone(h))
}

fn clipboard_handle(session_gen: u64) -> Result<Arc<ActiveCoreHandle>, String> {
    let handle = active_handle()?;
    if session_gen == 0 || handle.session_gen != session_gen {
        return Err("FastDesk Core clipboard session changed".into());
    }
    if handle
        .session
        .clipboard_acks
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .closed
    {
        return Err("FastDesk Core control stream is closed".into());
    }
    Ok(handle)
}

/// Returns true after the host confirms its OS clipboard write.
/// Returns false when the active host advertises no Core clipboard support.
pub async fn core_push_clipboard_text(session_gen: u64, text: &str) -> Result<bool, String> {
    let handle = clipboard_handle(session_gen)?;
    handle
        .session
        .push_clipboard_text_with_check(text, || clipboard_handle(session_gen).map(|_| ()))
        .await
}

pub async fn core_set_display(
    display_mode: &str,
    target_display_id: Option<&str>,
    width: u32,
    height: u32,
    fps: u32,
    dpi_percent: Option<u32>,
) -> Result<(), String> {
    let mgr = manager();
    let _guard = mgr.display_switch.lock().await;
    let h = active_handle()?;
    let (cur_w, cur_h, cur_fps, cur_mode) = {
        let ds = mgr
            .display_state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        (ds.width, ds.height, ds.fps, ds.display_mode)
    };
    let (eff_w, eff_h, eff_fps, mode) = (
        if width == 0 { cur_w.max(320) } else { width },
        if height == 0 { cur_h.max(240) } else { height },
        if fps == 0 { cur_fps.max(30) } else { fps },
        if display_mode.trim().is_empty() {
            cur_mode
        } else {
            DisplayMode::from_str_lossy(display_mode)
                .ok_or_else(|| format!("unknown display_mode: {display_mode}"))?
        },
    );
    let target = target_display_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let seq_before = mgr.display_change_seq.load(Ordering::Acquire);
    let notified = mgr.display_update.notified();
    tokio::pin!(notified);
    notified.as_mut().enable();

    h.session
        .send_control(ControlMessage::SetDisplay {
            width: eff_w,
            height: eff_h,
            fps: eff_fps,
            virtual_display: mode.uses_virtual_display(),
            dpi_percent,
            display_mode: Some(mode),
            target_display_id: target,
        })
        .await?;

    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if mgr.display_change_seq.load(Ordering::Acquire) > seq_before {
                let ds = mgr.display_state.lock().unwrap_or_else(|e| e.into_inner());
                if mode.uses_virtual_display() && !ds.display_mode.uses_virtual_display() {
                    return Err("host could not enable virtual display".to_string());
                }
                return Ok(());
            }
            notified.as_mut().await;
            notified.set(mgr.display_update.notified());
            notified.as_mut().enable();
        }
    })
    .await
    .map_err(|_| "display switch was not confirmed".to_string())?
}

/// Select an enabled capture target without changing the session's display mode,
/// privacy, frame rate or scaling. A successful write alone is not confirmation.
pub async fn core_switch_display(session_gen: u64, id: &str) -> Result<(), String> {
    let mgr = manager();
    let _guard = mgr.display_switch.try_lock().map_err(|_| "display switch busy")?;
    let handle = active_handle()?;
    if session_gen == 0 || handle.session_gen != session_gen {
        return Err("remote session changed".into());
    }
    let request = {
        let ds = mgr.display_state.lock().unwrap_or_else(|e| e.into_inner());
        let display = ds.displays.iter()
            .find(|d| d.enabled && !d.id.is_empty() && d.id == id)
            .ok_or("display unavailable")?;
        if ds.active_display_id == id {
            return Ok(());
        }
        let (width, height) = if display.width >= 320 && display.height >= 240 {
            (display.width, display.height)
        } else {
            (ds.width, ds.height)
        };
        ControlMessage::SetDisplay {
            width,
            height,
            fps: ds.fps,
            virtual_display: ds.display_mode.uses_virtual_display(),
            dpi_percent: ds.dpi_percent,
            display_mode: Some(ds.display_mode),
            target_display_id: Some(display.id.clone()),
        }
    };
    tokio::time::timeout(Duration::from_secs(4), async {
        handle.session.send_control(request).await?;
        loop {
            let update = mgr.display_update.notified();
            let selected = mgr.display_state.lock().unwrap_or_else(|e| e.into_inner())
                .active_display_id == id;
            if active_handle()?.session_gen != session_gen {
                return Err("remote session changed".to_string());
            }
            if selected {
                return Ok(());
            }
            update.await;
        }
    })
    .await
    .map_err(|_| "display switch was not confirmed")?
}

fn virtual_resize_accepted(ds: &CoreDisplaysSnapshot, width: u32, height: u32) -> bool {
    if !ds.display_mode.uses_virtual_display() || ds.width < 640 || ds.height < 480 {
        return false;
    }
    if ds.width.abs_diff(width) <= 16 && ds.height.abs_diff(height) <= 16 {
        return true;
    }
    let want_aspect = width as f64 / height.max(1) as f64;
    let got_aspect = ds.width as f64 / ds.height.max(1) as f64;
    ((got_aspect - want_aspect).abs() / want_aspect.max(0.01)) <= 0.08
}

// A resize is distinct from a monitor selection. Sending the active monitor ID
// takes the host's capture-only path, which cannot resize a virtual desktop.
fn virtual_resize_request(ds: &CoreDisplaysSnapshot, width: u32, height: u32) -> Result<ControlMessage, String> {
    let selected = ds.displays.iter().find(|d| d.id == ds.active_display_id);
    if !ds.active || !ds.display_mode.uses_virtual_display()
        || !ds.supports_virtual_display
        || selected.is_some_and(|d| !d.is_virtual || !d.enabled)
        || (ds.display_mode == DisplayMode::VirtualExtended && selected.is_none())
    {
        return Err("active display is not virtual".into());
    }
    if !(640..=4096).contains(&width) || !(480..=4096).contains(&height)
        || width % 2 != 0 || height % 2 != 0
    {
        return Err("invalid desktop size".into());
    }
    Ok(ControlMessage::SetDisplay {
        width,
        height,
        fps: ds.fps,
        virtual_display: true,
        dpi_percent: ds.dpi_percent,
        display_mode: Some(ds.display_mode),
        target_display_id: None,
    })
}

pub async fn resize_virtual_display(session_gen: u64, width: u32, height: u32) -> Result<(), String> {
    let mgr = manager();
    // Serialize rapid rotations with display switching. The generation check
    // happens after acquiring the lock, so a stale task cannot resize a new host.
    let _guard = mgr.display_switch.lock().await;
    let handle = active_handle()?;
    if session_gen == 0 || handle.session_gen != session_gen {
        return Err("remote session changed".into());
    }
    let request = {
        let ds = mgr.display_state.lock().unwrap_or_else(|e| e.into_inner());
        let request = virtual_resize_request(&ds, width, height)?;
        if (ds.width, ds.height) == (width, height) {
            return Ok(());
        }
        request
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        let ack = mgr.resized.notified();
        handle.session.send_control(request).await?;
        ack.await;
        if active_handle()?.session_gen != session_gen {
            return Err("remote session changed".to_string());
        }
        let ds = mgr.display_state.lock().unwrap_or_else(|e| e.into_inner());
        if !virtual_resize_accepted(&ds, width, height) {
            return Err("host selected another resolution".into());
        }
        Ok(())
    }).await.map_err(|_| "virtual resize was not confirmed")?
}

pub async fn core_set_display_enabled(display_id: &str, enabled: bool) -> Result<(), String> {
    let id = display_id.trim();
    if id.is_empty() {
        return Err("display_id cannot be empty".into());
    }
    let h = active_handle()?;
    h.session
        .send_control(ControlMessage::SetDisplayEnabled {
            display_id: id.to_string(),
            enabled,
        })
        .await
}

pub async fn core_set_privacy(enabled: bool) -> Result<(), String> {
    let h = active_handle()?;
    h.session
        .send_control(ControlMessage::SetPrivacyScreen { enabled })
        .await?;
    if let Ok(mut ds) = manager().display_state.lock() {
        ds.privacy_screen = enabled;
    }
    Ok(())
}

/// Request host virtual microphone takeover or release and wait for host confirmation.
pub async fn core_set_microphone(enabled: bool) -> Result<(bool, String, String), String> {
    let h = active_handle()?;
    if enabled && !h.session.server_hello.capabilities.supports_microphone {
        return Err("电脑端版本较旧，请先更新电脑端 FastDesk 后再使用麦克风".into());
    }
    let answered = manager().mic_updated.notified();
    tokio::pin!(answered);
    answered.as_mut().enable();
    h.session
        .send_control(ControlMessage::SetMicrophone { enabled })
        .await?;
    tokio::time::timeout(Duration::from_secs(4), answered)
        .await
        .map_err(|_| "电脑端未响应麦克风切换".to_string())?;
    let ds = manager()
        .display_state
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    Ok((ds.mic_active, ds.mic_device.clone(), ds.mic_message.clone()))
}

/// Encode mono 16-bit PCM into a compact stateless IMA-ADPCM datagram and send to the host.
pub fn core_send_mic_pcm(sample_rate: u32, pcm16: &[i16]) -> bool {
    let Ok(h) = active_handle() else { return false };
    if pcm16.is_empty() || !(8_000..=48_000).contains(&sample_rate) {
        return false;
    }
    let seq = (manager().mic_seq.fetch_add(1, Ordering::Relaxed) & 0xFFFF) as u16;
    h.session.send_mic_pcm(seq, sample_rate, pcm16).is_ok()
}

pub async fn core_set_bitrate(bitrate_kbps: u32) -> Result<(), String> {
    let ceiling = bitrate_kbps.clamp(1_000, 200_000);
    manager().ceiling_kbps.store(ceiling, Ordering::Relaxed);
    let h = active_handle()?;
    let kbps = {
        let mut abr = h.abr.lock().unwrap_or_else(|e| e.into_inner());
        abr.set_ceiling(ceiling);
        abr.current_bitrate_kbps()
    };
    h.session
        .send_control(ControlMessage::SetBitrate { bitrate_kbps: kbps })
        .await
}

pub async fn core_force_idr() -> Result<(), String> {
    let h = active_handle()?;
    h.session
        .send_control(ControlMessage::ForceIdr {
            reason: "client_manual_request".into(),
        })
        .await
}

pub async fn core_unlock_desktop(password: &str) -> Result<(), String> {
    if password.is_empty() {
        return Err("unlock password cannot be empty".into());
    }
    let h = active_handle()?;
    let answered = manager().unlocked.notified();
    tokio::pin!(answered);
    answered.as_mut().enable();
    h.session
        .send_control(ControlMessage::UnlockDesktop {
            password: password.to_string(),
        })
        .await?;
    tokio::time::timeout(Duration::from_secs(12), answered)
        .await
        .map_err(|_| "the computer did not answer")?;
    let ds = manager().display_state.lock().unwrap_or_else(|e| e.into_inner());
    match ds.last_unlock_ok {
        Some(true) => Ok(()),
        _ => Err(ds.last_unlock_message.clone().unwrap_or_default()),
    }
}

pub fn core_get_displays() -> CoreDisplaysSnapshot {
    let mut snap = manager()
        .display_state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    snap.active = active_handle().is_ok();
    snap
}

// Do not start a batching timer. If the sender fell behind, pack only events
// already in the channel into one write. Keep the full path of every drag and
// all key/button transitions in wire order (relative motion is not additive
// on a host with pointer acceleration).
fn drain_ready_input(
    mut batch: Vec<CoreInputEvent>,
    pending: &mut mpsc::Receiver<Vec<CoreInputEvent>>,
) -> Vec<CoreInputEvent> {
    let waiting = pending.len();
    for _ in 0..waiting {
        let Ok(events) = pending.try_recv() else { break };
        batch.extend(events);
    }
    batch
}

pub(crate) fn send_moonlight_input_events(events: &[MoonlightInputEvent]) -> usize {
    let Ok(h) = active_handle() else {
        return 0;
    };
    let core_events: Vec<CoreInputEvent> = events
        .iter()
        .copied()
        .filter_map(moonlight_event_to_core_input)
        .collect();
    let count = core_events.len();
    if count == 0 {
        return 0;
    }
    if h.input_tx.try_send(core_events).is_ok() {
        count
    } else {
        0
    }
}

pub(crate) fn core_force_idr_nonblocking(reason: &'static str) {
    if let Ok(h) = active_handle() {
        h.session.request_idr_throttled(reason);
    }
}

pub(crate) fn stop_core_session_internal(lock_host: bool) {
    let prev = {
        let mut g = manager().active.lock().unwrap_or_else(|e| e.into_inner());
        g.take()
    };
    {
        let mut ds = manager()
            .display_state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        ds.active = false;
    }
    if let Some(old) = prev {
        old.abort_pumps();
        shared_runtime().spawn(async move { old.close(lock_host).await });
    }
}

#[cfg(test)]
mod interactive_tests {
    use super::*;

    #[test]
    fn ready_input_keeps_drag_and_release_in_order_without_waiting() {
        let (tx, mut rx) = mpsc::channel(256);
        let down = CoreInputEvent::MouseButton { button: 1, down: true };
        let up = CoreInputEvent::MouseButton { button: 1, down: false };
        let mut expected = vec![down];
        for dx in -60..60 {
            let ev = CoreInputEvent::MouseMoveRel { dx, dy: 3 };
            tx.try_send(vec![ev]).unwrap();
            expected.push(ev);
        }
        tx.try_send(vec![up]).unwrap();
        expected.push(up);
        assert_eq!(drain_ready_input(vec![down], &mut rx), expected);
        assert_eq!(drain_ready_input(vec![up], &mut rx), [up]);
    }

    #[test]
    fn losing_pictures_at_a_high_bitrate_does_not_make_a_direct_path_bad() {
        assert!(!loses_too_much("lan", 120_000, 90_000));
        assert!(!loses_too_much("direct", 120_000, 30_000));
        assert!(loses_too_much("direct", 120_000, 2_000));
        assert!(loses_too_much("relay", 120_000, 12_000));
        assert!(!loses_too_much("direct", 30_000, 2_000));
    }
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;
    use crate::tunnel::build_endpoint_addr;
    use iroh::{endpoint::presets, Endpoint};
    use std::net::SocketAddr;

    #[test]
    fn older_host_clipboard_capability_defaults_to_false() {
        let mut caps = serde_json::to_value(HostCapabilities::default()).unwrap();
        caps.as_object_mut().unwrap().remove("supports_clipboard");
        let caps: HostCapabilities = serde_json::from_value(caps).unwrap();
        assert!(!caps.supports_clipboard);
    }

    #[test]
    fn late_clipboard_ack_does_not_confirm_a_different_write() {
        let mut acks = ClipboardAcks::default();
        let first = [1; 32];
        let second = [2; 32];
        drop(acks.begin(first).unwrap());
        assert!(acks.begin(first).is_err());

        let mut pending = acks.begin(second).unwrap();
        acks.resolve(&hex::encode(first));
        assert_eq!(pending.try_recv(), Err(oneshot::error::TryRecvError::Empty));
        acks.resolve(&hex::encode(second));
        assert_eq!(pending.try_recv(), Ok(()));

        let mut repeat = acks.begin(first).unwrap();
        acks.resolve(&hex::encode(first));
        assert_eq!(repeat.try_recv(), Ok(()));
    }

    #[test]
    fn unconfirmed_clipboard_entries_expire_after_ttl() {
        let mut acks = ClipboardAcks::default();
        let digest = [7; 32];
        let t0 = Instant::now();

        drop(acks.begin_at(digest, t0).unwrap());
        // Still rejected just before TTL expires.
        let before_expiry = t0 + UNCONFIRMED_CLIPBOARD_TTL - Duration::from_secs(1);
        assert!(acks.begin_at(digest, before_expiry).is_err());

        // Allowed once TTL has elapsed, and ACK resolves the retry cleanly.
        let at_expiry = t0 + UNCONFIRMED_CLIPBOARD_TTL;
        let mut retry = acks.begin_at(digest, at_expiry).unwrap();
        acks.resolve(&hex::encode(digest));
        assert_eq!(retry.try_recv(), Ok(()));
    }

    #[test]
    fn unconfirmed_clipboard_cap_recovers_after_ttl_expiry() {
        let mut acks = ClipboardAcks::default();
        let t0 = Instant::now();

        for i in 0..MAX_UNCONFIRMED_CLIPBOARD_WRITES {
            let mut digest = [0u8; 32];
            digest[..8].copy_from_slice(&(i as u64).to_be_bytes());
            drop(acks.begin_at(digest, t0).unwrap());
        }

        let extra = [0xFF; 32];
        let before_expiry = t0 + UNCONFIRMED_CLIPBOARD_TTL - Duration::from_secs(1);
        let err = acks.begin_at(extra, before_expiry).unwrap_err();
        assert!(err.contains("too many unconfirmed"), "unexpected err: {err}");

        // Once expired, pruning clears the cap so new writes succeed.
        let at_expiry = t0 + UNCONFIRMED_CLIPBOARD_TTL;
        let mut ok_rx = acks.begin_at(extra, at_expiry).unwrap();
        acks.resolve(&hex::encode(extra));
        assert_eq!(ok_rx.try_recv(), Ok(()));
    }

    #[test]
    fn cancel_pending_prevents_unconfirmed_lockout_on_header_write_error() {
        let mut acks = ClipboardAcks::default();
        let digest = [9; 32];
        let other = [10; 32];
        let t0 = Instant::now();

        let (id, rx) = acks.begin_tracked_at(digest, t0).unwrap();
        drop(rx);
        // Mismatched digest or id must not clear the pending entry.
        acks.cancel_pending(id, other);
        acks.cancel_pending(id.wrapping_add(1), digest);
        assert!(acks.pending.is_some());

        // Matching cancel clears pending without placing digest into unconfirmed.
        acks.cancel_pending(id, digest);
        assert!(acks.pending.is_none());
        assert!(acks.unconfirmed.is_empty());

        // Immediate retry at t0 succeeds without waiting for TTL.
        let mut retry = acks.begin_at(digest, t0).unwrap();
        acks.resolve(&hex::encode(digest));
        assert_eq!(retry.try_recv(), Ok(()));
    }

    #[test]
    fn virtual_resize_accepted_handles_alignment_and_rejects_physical() {
        let mut ds = CoreDisplaysSnapshot::default();
        ds.display_mode = DisplayMode::SuperScreen;
        ds.width = 1120;
        ds.height = 640;
        assert!(virtual_resize_accepted(&ds, 1120, 640));
        // Small alignment / clamping delta is accepted.
        assert!(virtual_resize_accepted(&ds, 1112, 648));
        // Same aspect ratio (within 8%) above minimum dimensions is accepted.
        ds.width = 800;
        ds.height = 1424;
        assert!(virtual_resize_accepted(&ds, 784, 1400));
        // Completely mismatched aspect ratio is rejected.
        assert!(!virtual_resize_accepted(&ds, 1400, 784));
        // Physical fallback is always rejected.
        ds.display_mode = DisplayMode::Physical;
        ds.width = 1120;
        ds.height = 640;
        assert!(!virtual_resize_accepted(&ds, 1120, 640));
    }

    #[test]
    fn clipboard_ack_timeout_scales_and_caps() {
        assert_eq!(clipboard_ack_timeout(1), Duration::from_secs(2));
        assert_eq!(clipboard_ack_timeout(256 * 1024 - 1), Duration::from_secs(2));
        assert_eq!(clipboard_ack_timeout(256 * 1024), Duration::from_secs(3));
        assert_eq!(clipboard_ack_timeout(1024 * 1024), Duration::from_secs(6));
        assert_eq!(clipboard_ack_timeout(2 * 1024 * 1024), Duration::from_secs(10));
        assert_eq!(clipboard_ack_timeout(MAX_CLIP_TEXT_BYTES), Duration::from_secs(10));
    }

    async fn attach_loopback_clipboard_session_without_ack(
    ) -> (
        Endpoint,
        Endpoint,
        Arc<CoreClientSession>,
        CoreClientStreams,
        Arc<tokio::sync::Notify>,
        tokio::task::JoinHandle<()>,
    ) {
        let keys = derive_workspace_keys("clipboard-close-test-pass").unwrap();
        let auth_key = *keys.auth_key();
        let host_ep = Endpoint::builder(presets::Minimal)
            .alpns(vec![CORE_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let host_id = host_ep.id();
        let host_addrs: Vec<String> = host_ep
            .bound_sockets()
            .into_iter()
            .map(|sa| {
                if sa.ip().is_unspecified() {
                    SocketAddr::from(([127, 0, 0, 1], sa.port())).to_string()
                } else {
                    sa.to_string()
                }
            })
            .collect();

        let clipboard_received = Arc::new(tokio::sync::Notify::new());
        let clip_rx_host = Arc::clone(&clipboard_received);
        let host_ep_bg = host_ep.clone();
        let host_task = tokio::spawn(async move {
            let Some(inc) = host_ep_bg.accept().await else {
                return;
            };
            let Ok(conn) = inc.await else {
                return;
            };
            let Ok((mut ctrl_send, mut ctrl_recv)) = conn.accept_bi().await else {
                return;
            };
            let Ok(hello) = read_json_frame::<_, ClientHello>(&mut ctrl_recv).await else {
                return;
            };
            let reply = ServerHello {
                accepted: true,
                reject_reason: String::new(),
                session_id: 42,
                resumed: false,
                host_name: "Test-Clipboard-Host".into(),
                host_os: OsKind::Windows,
                capabilities: HostCapabilities {
                    supports_clipboard: true,
                    ..HostCapabilities::default()
                },
                negotiated: hello.requested,
                displays: Vec::new(),
                active_display_id: String::new(),
                pre_unlock_attempted: false,
                pre_unlock_ok: false,
                deferred_display_pending: false,
            };
            let _ = write_json_frame(&mut ctrl_send, &reply).await;

            // Keep ctrl_send alive without sending ClipboardAck until peer closes.
            let conn_uni = conn.clone();
            let uni_task = tokio::spawn(async move {
                while let Ok(mut u) = conn_uni.accept_uni().await {
                    let clip_rx = Arc::clone(&clip_rx_host);
                    tokio::spawn(async move {
                        let mut first = [0u8; 1];
                        if u.read_exact(&mut first).await.is_err() {
                            return;
                        }
                        if first[0] == MAGIC_CLIPBOARD_STREAM {
                            let mut hdr = [0u8; 47];
                            if u.read_exact(&mut hdr).await.is_err() {
                                return;
                            }
                            let len = u32::from_be_bytes(hdr[43..47].try_into().unwrap()) as usize;
                            let mut body = vec![0u8; len];
                            if u.read_exact(&mut body).await.is_ok() {
                                clip_rx.notify_one();
                            }
                        }
                    });
                }
            });

            while read_json_frame::<_, ControlMessage>(&mut ctrl_recv)
                .await
                .is_ok()
            {}
            uni_task.abort();
            drop(ctrl_send);
        });

        let client_ep = Endpoint::builder(presets::Minimal).bind().await.unwrap();
        let addr = build_endpoint_addr(&host_id.to_string(), &host_addrs, None).unwrap();
        let conn = client_ep.connect(addr, CORE_ALPN).await.unwrap();
        let (session, streams) = CoreClientSession::attach(
            0,
            conn,
            *client_ep.id().as_bytes(),
            auth_key,
            "Test-Mobile".into(),
            OsKind::MacOS,
            StreamSpec::default(),
            None,
            false,
            None,
            None,
        )
        .await
        .unwrap();

        (
            host_ep,
            client_ep,
            Arc::new(session),
            streams,
            clipboard_received,
            host_task,
        )
    }

    #[test]
    fn session_close_immediately_wakes_pending_clipboard_push() {
        shared_runtime().block_on(async {
            let (host_ep, client_ep, session, _streams, clipboard_received, host_task) =
                attach_loopback_clipboard_session_without_ack().await;

            let push = session.push_clipboard_text("wake on close");
            tokio::pin!(push);
            tokio::select! {
                _ = clipboard_received.notified() => {}
                res = &mut push => panic!("clipboard push completed before close: {res:?}"),
            }

            let started = Instant::now();
            session.close(false).await;
            let err = push
                .await
                .expect_err("close() must fail pending clipboard push");
            assert!(
                started.elapsed() < Duration::from_millis(500),
                "close() took {:?} to wake clipboard waiter (expected well under 2s)",
                started.elapsed()
            );
            assert!(
                err.contains("closed"),
                "expected stream closed error, got: {err}"
            );

            // Subsequent pushes on the closed session also fail immediately.
            let after_err = session.push_clipboard_text("after close").await.unwrap_err();
            assert!(
                after_err.contains("closed") || after_err.contains("open clipboard stream"),
                "unexpected post-close error: {after_err}"
            );

            host_task.abort();
            client_ep.close().await;
            host_ep.close().await;
        });
    }

    #[test]
    fn aborting_control_reader_task_wakes_pending_clipboard_push() {
        shared_runtime().block_on(async {
            let (host_ep, client_ep, session, _streams, clipboard_received, host_task) =
                attach_loopback_clipboard_session_without_ack().await;

            let push = session.push_clipboard_text("wake on reader abort");
            tokio::pin!(push);
            tokio::select! {
                _ = clipboard_received.notified() => {}
                res = &mut push => panic!("clipboard push completed before reader abort: {res:?}"),
            }

            let started = Instant::now();
            // Abort reader tasks directly without calling CoreClientSession::close()
            // to prove the control reader task's Drop guard wakes pending waiters.
            if let Ok(mut tasks) = session.reader_tasks.lock() {
                for task in tasks.drain(..) {
                    task.abort();
                }
            }
            let err = push
                .await
                .expect_err("aborting control reader must fail pending clipboard push");
            assert!(
                started.elapsed() < Duration::from_millis(500),
                "reader abort took {:?} to wake clipboard waiter",
                started.elapsed()
            );
            assert!(
                err.contains("closed"),
                "expected stream closed error, got: {err}"
            );
            assert!(
                session
                    .clipboard_acks
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .closed
            );

            session.close(false).await;
            host_task.abort();
            client_ep.close().await;
            host_ep.close().await;
        });
    }
}
