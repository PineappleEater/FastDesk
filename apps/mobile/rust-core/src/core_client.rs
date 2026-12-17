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

use crate::crypto::{compute_tunnel_hmac, WorkspaceKeys};
use crate::cursor::MAGIC_CURSOR_STREAM;
use crate::cursor_stream::CursorTarget;
use crate::mic::MicPacket;
use crate::shared_runtime;
use crate::stream_engine::{self, StreamStartRequest};
use crate::touch::{MoonlightInputEvent, BUTTON_ACTION_PRESS};
use crate::tunnel::{build_endpoint_addr, classify_connection_path, parse_relay_url};
use bytes::{BufMut, Bytes, BytesMut};
use iroh::endpoint::{presets, Connection, SendStream};
use iroh::{Endpoint, RelayConfig, RelayMap, RelayMode, SecretKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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

#[cfg(test)]
#[path = "../../../../crates/core-proto/tests/fixtures/cursor_session.rs"]
mod cursor_session_tests;

#[cfg(test)]
#[path = "../../../../crates/core-proto/tests/fixtures/gamepad_session.rs"]
mod gamepad_session_tests;
#[cfg(test)]
#[path = "../../../../crates/core-proto/tests/fixtures/mic_session.rs"]
mod mic_session_tests;

#[cfg(test)]
mod compatibility_tests {
    use super::*;

    const SERIALIZES_INPUT_SEQ_CAPABILITY: bool = false;

    include!("../../../../crates/core-proto/tests/fixtures/core_v1.rs");
}

// ================= Wire Constants (exact match with crates/core-proto/src/wire.rs) =================

pub const MAGIC_GOP_VIDEO_STREAM: u8 = 0xFB;
const MAGIC_CLIPBOARD_STREAM: u8 = 0xFC;
pub const MAGIC_MEDIA_DGRAM: u8 = 0xFD;
pub const MAGIC_UNI_VIDEO: u8 = 0xFE;

const CLIP_KIND_TEXT: u8 = 1;
const MAX_CLIP_TEXT_BYTES: usize = 8 * 1024 * 1024;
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

pub const DGRAM_KIND_VIDEO_DATA: u8 = 0x01;
pub const DGRAM_KIND_VIDEO_PARITY: u8 = 0x02;
pub const DGRAM_KIND_AUDIO_OPUS: u8 = 0x03;
// Existing v1 upstream kind. Mobile receives only the downstream media.
const DGRAM_KIND_VIDEO_NACK: u8 = 0x04;

pub const VIDEO_FLAG_KEYFRAME: u8 = 1 << 0;
pub const VIDEO_FLAG_CONFIG: u8 = 1 << 1;
pub const VIDEO_FLAG_FULL_RANGE: u8 = 1 << 2;
pub const VIDEO_FLAG_CHROMA_444: u8 = 1 << 3;
pub const VIDEO_FLAG_BIT_DEPTH_10: u8 = 1 << 4;

pub const VIDEO_DGRAM_HEADER_LEN: usize = 20;
pub const AUDIO_DGRAM_HEADER_LEN: usize = 12;
pub const DEFAULT_MAX_VIDEO_SHARD_PAYLOAD: usize = 1120;
pub const MAX_DATAGRAM_SHARDS_PER_FRAME: usize = 120;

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
    30_000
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
    pub is_primary: bool,
    pub is_virtual: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Wire codec enum — intentionally uses default PascalCase serde names (`"H264"`, `"Hevc"`, `"Av1"`)
/// matching `crates/core-proto/src/wire.rs` byte-for-byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum VideoCodec {
    H264 = 0,
    Hevc = 1,
    Av1 = 2,
}

impl VideoCodec {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::H264),
            1 => Some(Self::Hevc),
            2 => Some(Self::Av1),
            _ => None,
        }
    }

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

/// Core v1 extensions are opt-in on both ends. Keep the fields flat on the wire
/// and omit disabled flags so an unextended hello retains its v1 encoding.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionCapabilities {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_cursor_sync: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_multipath_attach: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_mic_passthrough: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_gamepad: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub supports_agent_focus: bool,
}

impl ExtensionCapabilities {
    #[must_use]
    pub fn intersection(self, peer: Self) -> Self {
        Self {
            supports_cursor_sync: self.supports_cursor_sync && peer.supports_cursor_sync,
            supports_multipath_attach: self.supports_multipath_attach
                && peer.supports_multipath_attach,
            supports_mic_passthrough: self.supports_mic_passthrough
                && peer.supports_mic_passthrough,
            supports_gamepad: self.supports_gamepad && peer.supports_gamepad,
            supports_agent_focus: self.supports_agent_focus && peer.supports_agent_focus,
        }
    }
}

/// Counts unknown extensions only. Malformed frames are not extensions.
#[derive(Default)]
pub struct ExtensionStats {
    unknown_controls: AtomicU64,
    unknown_datagrams: AtomicU64,
}

impl ExtensionStats {
    pub fn unknown_controls(&self) -> u64 {
        self.unknown_controls.load(Ordering::Relaxed)
    }

    pub fn unknown_datagrams(&self) -> u64 {
        self.unknown_datagrams.load(Ordering::Relaxed)
    }

    pub(crate) fn record_unknown_datagram(&self) {
        self.unknown_datagrams.fetch_add(1, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCapabilities {
    #[serde(default, flatten)]
    pub extensions: ExtensionCapabilities,
    pub codecs: Vec<VideoCodec>,
    pub supports_444: bool,
    pub supports_10bit: bool,
    pub supports_virtual_display: bool,
    pub supports_privacy_screen: bool,
    pub supports_dynamic_bitrate: bool,
    pub supports_vfr: bool,
    #[serde(default)]
    pub supports_clipboard: bool,
}

impl Default for HostCapabilities {
    fn default() -> Self {
        Self {
            extensions: ExtensionCapabilities::default(),
            codecs: vec![VideoCodec::Hevc, VideoCodec::H264],
            supports_444: false,
            supports_10bit: false,
            supports_virtual_display: false,
            supports_privacy_screen: false,
            supports_dynamic_bitrate: true,
            supports_vfr: true,
            supports_clipboard: false,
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
    #[serde(default, flatten)]
    pub extensions: ExtensionCapabilities,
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
    /// Only after both peers opt in on the authenticated primary connection.
    AgentAction {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        payload: serde_json::Value,
    },
    AgentResult {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        payload: serde_json::Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focus: Option<crate::agent::AgentFocusRoi>,
    },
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

    // Host -> Client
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
    /// Receive-only. Never serialize a placeholder back to a v1 peer.
    #[serde(other, skip_serializing)]
    Unknown,
}

/// Only the live control stream tolerates future tags. Hello frames, framing
/// errors and invalid payloads for known tags still fail closed.
pub(crate) async fn read_control_message<R: AsyncRead + Unpin>(
    r: &mut R,
    stats: &ExtensionStats,
) -> Result<ControlMessage, String> {
    loop {
        match read_json_frame(r).await? {
            ControlMessage::Unknown => {
                stats.unknown_controls.fetch_add(1, Ordering::Relaxed);
            }
            msg => return Ok(msg),
        }
    }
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

// ================= Video & Audio Wire Framing + Interleaved XOR-FEC Reassembler =================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFrameMeta {
    pub frame_id: u32,
    pub codec: VideoCodec,
    pub flags: u8,
    pub capture_ts_us: u32,
}

impl VideoFrameMeta {
    pub fn is_keyframe(&self) -> bool {
        (self.flags & VIDEO_FLAG_KEYFRAME) != 0
    }
    pub fn is_config(&self) -> bool {
        (self.flags & VIDEO_FLAG_CONFIG) != 0
    }
    pub fn is_chroma_444(&self) -> bool {
        (self.flags & VIDEO_FLAG_CHROMA_444) != 0
    }
    pub fn is_10bit(&self) -> bool {
        (self.flags & VIDEO_FLAG_BIT_DEPTH_10) != 0
    }
    pub fn is_full_range(&self) -> bool {
        (self.flags & VIDEO_FLAG_FULL_RANGE) != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrame {
    pub meta: VideoFrameMeta,
    pub payload: Bytes,
    pub recovered_via_fec: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioPacket {
    pub seq: u16,
    pub sample_rate: u32,
    pub capture_ts_us: u32,
    pub opus_payload: Bytes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoShardHeader {
    pub kind: u8,
    pub flags: u8,
    pub codec: VideoCodec,
    pub frame_id: u32,
    pub shard_idx: u16,
    pub data_shards: u16,
    pub parity_shards: u16,
    pub payload_len: u16,
    pub capture_ts_us: u32,
}

pub type PacketHeader = VideoShardHeader;

/// Split an encoded video access unit into MTU-safe datagrams with stride-interleaved XOR-FEC
/// parity shards (exact mirror of `crates/core-proto/src/wire.rs::packetize_video_frame`).
pub fn packetize_video_frame(
    meta: VideoFrameMeta,
    payload: &[u8],
    max_shard_payload: usize,
    fec_group_size: u8,
) -> Vec<Bytes> {
    let chunk_cap = max_shard_payload.clamp(256, 60_000);
    let data_chunks: Vec<&[u8]> = if payload.is_empty() {
        vec![&[]]
    } else {
        payload.chunks(chunk_cap).collect()
    };
    let data_shards = data_chunks.len() as u16;
    let group_sz = fec_group_size as usize;
    let parity_shards: u16 = if group_sz > 0 && data_chunks.len() > 1 {
        data_chunks.len().div_ceil(group_sz) as u16
    } else {
        0
    };

    let mut out = Vec::with_capacity(data_chunks.len() + parity_shards as usize);

    for (idx, chunk) in data_chunks.iter().enumerate() {
        let mut buf = BytesMut::with_capacity(VIDEO_DGRAM_HEADER_LEN + chunk.len());
        buf.put_u8(MAGIC_MEDIA_DGRAM);
        buf.put_u8(DGRAM_KIND_VIDEO_DATA);
        buf.put_u8(meta.flags);
        buf.put_u8(meta.codec as u8);
        buf.put_u32(meta.frame_id);
        buf.put_u16(idx as u16);
        buf.put_u16(data_shards);
        buf.put_u16(parity_shards);
        buf.put_u16(chunk.len() as u16);
        buf.put_u32(meta.capture_ts_us);
        buf.put_slice(chunk);
        out.push(buf.freeze());
    }

    if parity_shards > 0 {
        let p = parity_shards as usize;
        for g in 0..p {
            let mut max_len = 0usize;
            let mut idx = g;
            while idx < data_chunks.len() {
                max_len = max_len.max(data_chunks[idx].len());
                idx += p;
            }
            if g >= data_chunks.len() {
                break;
            }
            let mut xor_len: u16 = 0;
            let mut xor_bytes = vec![0u8; max_len];
            let mut idx = g;
            while idx < data_chunks.len() {
                let c = data_chunks[idx];
                xor_len ^= c.len() as u16;
                for (dst, src) in xor_bytes.iter_mut().zip(c.iter()) {
                    *dst ^= *src;
                }
                idx += p;
            }
            let parity_payload_len = 2 + max_len;
            let mut buf = BytesMut::with_capacity(VIDEO_DGRAM_HEADER_LEN + parity_payload_len);
            buf.put_u8(MAGIC_MEDIA_DGRAM);
            buf.put_u8(DGRAM_KIND_VIDEO_PARITY);
            buf.put_u8(meta.flags);
            buf.put_u8(meta.codec as u8);
            buf.put_u32(meta.frame_id);
            buf.put_u16(g as u16);
            buf.put_u16(data_shards);
            buf.put_u16(parity_shards);
            buf.put_u16(parity_payload_len as u16);
            buf.put_u32(meta.capture_ts_us);
            buf.put_u16(xor_len);
            buf.put_slice(&xor_bytes);
            out.push(buf.freeze());
        }
    }

    out
}

pub fn encode_audio_datagram(pkt: &AudioPacket) -> Bytes {
    let mut buf = BytesMut::with_capacity(AUDIO_DGRAM_HEADER_LEN + pkt.opus_payload.len());
    buf.put_u8(MAGIC_MEDIA_DGRAM);
    buf.put_u8(DGRAM_KIND_AUDIO_OPUS);
    buf.put_u16(pkt.seq);
    buf.put_u32(pkt.sample_rate);
    buf.put_u32(pkt.capture_ts_us);
    buf.put_slice(&pkt.opus_payload);
    buf.freeze()
}

pub enum ParsedMediaDatagram {
    VideoShard {
        header: VideoShardHeader,
        payload: Bytes,
    },
    Audio(AudioPacket),
}

pub fn parse_media_datagram(raw: Bytes) -> Option<ParsedMediaDatagram> {
    parse_media_datagram_with_stats(raw, None)
}

fn parse_media_datagram_with_stats(
    raw: Bytes,
    stats: Option<&ExtensionStats>,
) -> Option<ParsedMediaDatagram> {
    if raw.len() < 2 || raw[0] != MAGIC_MEDIA_DGRAM {
        return None;
    }
    match raw[1] {
        DGRAM_KIND_VIDEO_DATA | DGRAM_KIND_VIDEO_PARITY => {
            if raw.len() < VIDEO_DGRAM_HEADER_LEN {
                return None;
            }
            let codec = VideoCodec::from_u8(raw[3])?;
            let frame_id = u32::from_be_bytes(raw[4..8].try_into().ok()?);
            let shard_idx = u16::from_be_bytes(raw[8..10].try_into().ok()?);
            let data_shards = u16::from_be_bytes(raw[10..12].try_into().ok()?);
            let parity_shards = u16::from_be_bytes(raw[12..14].try_into().ok()?);
            let payload_len = u16::from_be_bytes(raw[14..16].try_into().ok()?);
            let capture_ts_us = u32::from_be_bytes(raw[16..20].try_into().ok()?);
            let body = raw.slice(VIDEO_DGRAM_HEADER_LEN..);
            if body.len() != payload_len as usize || data_shards == 0 {
                return None;
            }
            Some(ParsedMediaDatagram::VideoShard {
                header: VideoShardHeader {
                    kind: raw[1],
                    flags: raw[2],
                    codec,
                    frame_id,
                    shard_idx,
                    data_shards,
                    parity_shards,
                    payload_len,
                    capture_ts_us,
                },
                payload: body,
            })
        }
        DGRAM_KIND_AUDIO_OPUS => {
            if raw.len() < AUDIO_DGRAM_HEADER_LEN {
                return None;
            }
            let seq = u16::from_be_bytes(raw[2..4].try_into().ok()?);
            let sample_rate = u32::from_be_bytes(raw[4..8].try_into().ok()?);
            let capture_ts_us = u32::from_be_bytes(raw[8..12].try_into().ok()?);
            Some(ParsedMediaDatagram::Audio(AudioPacket {
                seq,
                sample_rate,
                capture_ts_us,
                opus_payload: raw.slice(AUDIO_DGRAM_HEADER_LEN..),
            }))
        }
        DGRAM_KIND_VIDEO_NACK => None,
        _ => {
            if let Some(stats) = stats {
                stats.record_unknown_datagram();
            }
            None
        }
    }
}

pub fn encode_uni_video_frame(meta: VideoFrameMeta, payload: &[u8]) -> Bytes {
    let mut buf = BytesMut::with_capacity(16 + payload.len());
    buf.put_u8(MAGIC_UNI_VIDEO);
    buf.put_u8(meta.flags);
    buf.put_u8(meta.codec as u8);
    buf.put_u8(0);
    buf.put_u32(meta.frame_id);
    buf.put_u32(meta.capture_ts_us);
    buf.put_u32(payload.len() as u32);
    buf.put_slice(payload);
    buf.freeze()
}

pub fn decode_uni_video_frame(raw: Bytes) -> Option<VideoFrame> {
    if raw.len() < 16 || raw[0] != MAGIC_UNI_VIDEO {
        return None;
    }
    let flags = raw[1];
    let codec = VideoCodec::from_u8(raw[2])?;
    let frame_id = u32::from_be_bytes(raw[4..8].try_into().ok()?);
    let capture_ts_us = u32::from_be_bytes(raw[8..12].try_into().ok()?);
    let payload_len = u32::from_be_bytes(raw[12..16].try_into().ok()?) as usize;
    if raw.len() != 16 + payload_len {
        return None;
    }
    Some(VideoFrame {
        meta: VideoFrameMeta {
            frame_id,
            codec,
            flags,
            capture_ts_us,
        },
        payload: raw.slice(16..),
        recovered_via_fec: false,
    })
}

pub fn encode_gop_stream_frame(meta: VideoFrameMeta, payload: &[u8]) -> Bytes {
    let mut buf = BytesMut::with_capacity(16 + payload.len());
    buf.put_u8(MAGIC_GOP_VIDEO_STREAM);
    buf.put_u8(meta.flags);
    buf.put_u8(meta.codec as u8);
    buf.put_u8(0);
    buf.put_u32(meta.frame_id);
    buf.put_u32(meta.capture_ts_us);
    buf.put_u32(payload.len() as u32);
    buf.put_slice(payload);
    buf.freeze()
}

pub fn decode_gop_stream_header(hdr: &[u8; 16]) -> Option<(VideoFrameMeta, usize)> {
    if hdr[0] != MAGIC_GOP_VIDEO_STREAM {
        return None;
    }
    let flags = hdr[1];
    let codec = VideoCodec::from_u8(hdr[2])?;
    let frame_id = u32::from_be_bytes(hdr[4..8].try_into().ok()?);
    let capture_ts_us = u32::from_be_bytes(hdr[8..12].try_into().ok()?);
    let payload_len = u32::from_be_bytes(hdr[12..16].try_into().ok()?) as usize;
    if payload_len > 16 * 1024 * 1024 {
        return None;
    }
    Some((
        VideoFrameMeta {
            frame_id,
            codec,
            flags,
            capture_ts_us,
        },
        payload_len,
    ))
}

struct InFlightFrame {
    meta: VideoFrameMeta,
    data_shards: usize,
    parity_shards: usize,
    received_data: usize,
    data: Vec<Option<Bytes>>,
    parity: Vec<Option<Bytes>>,
    first_seen: Instant,
    used_fec: bool,
}

impl InFlightFrame {
    fn try_recover_with_fec(&mut self) {
        if self.parity_shards == 0 || self.received_data >= self.data_shards {
            return;
        }
        let p = self.parity_shards;
        for g in 0..p {
            let Some(ref parity_buf) = self.parity[g] else {
                continue;
            };
            if parity_buf.len() < 2 || g >= self.data_shards {
                continue;
            }
            let mut missing_idx: Option<usize> = None;
            let mut missing_count = 0usize;
            let mut i = g;
            while i < self.data_shards {
                if self.data[i].is_none() {
                    missing_idx = Some(i);
                    missing_count += 1;
                }
                i += p;
            }
            if missing_count != 1 {
                continue;
            }
            let m = missing_idx.unwrap();
            let mut rec_len = u16::from_be_bytes([parity_buf[0], parity_buf[1]]);
            let mut rec = parity_buf[2..].to_vec();
            let mut i = g;
            while i < self.data_shards {
                if i != m {
                    if let Some(ref other) = self.data[i] {
                        rec_len ^= other.len() as u16;
                        for (dst, src) in rec.iter_mut().zip(other.iter()) {
                            *dst ^= *src;
                        }
                    }
                }
                i += p;
            }
            let final_len = rec_len as usize;
            if final_len <= rec.len() {
                rec.truncate(final_len);
                self.data[m] = Some(Bytes::from(rec));
                self.received_data += 1;
                self.used_fec = true;
            }
        }
    }

    fn assemble(self) -> VideoFrame {
        let total: usize = self
            .data
            .iter()
            .filter_map(|s| s.as_ref().map(|b| b.len()))
            .sum();
        let mut out = BytesMut::with_capacity(total);
        for shard in self.data.into_iter().flatten() {
            out.put_slice(&shard);
        }
        VideoFrame {
            meta: self.meta,
            payload: out.freeze(),
            recovered_via_fec: self.used_fec,
        }
    }
}

#[derive(Debug, Default)]
pub struct ReassembleEvent {
    pub frames: Vec<VideoFrame>,
    pub dropped_frames: u32,
    pub request_idr: bool,
}

pub struct VideoReassembler {
    in_flight: BTreeMap<u32, InFlightFrame>,
    ready: BTreeMap<u32, (VideoFrame, Instant)>,
    last_emitted_frame_id: Option<u32>,
    last_keyframe_id: Option<u32>,
    awaiting_keyframe: bool,
    interval_emitted: u64,
    interval_dropped: u64,
    max_frame_age: Duration,
    max_reorder_wait: Duration,
    max_in_flight: usize,
}

impl Default for VideoReassembler {
    fn default() -> Self {
        Self::new(Duration::from_millis(80), 12)
    }
}

impl VideoReassembler {
    pub fn new(max_frame_age: Duration, max_in_flight: usize) -> Self {
        Self {
            in_flight: BTreeMap::new(),
            ready: BTreeMap::new(),
            last_emitted_frame_id: None,
            last_keyframe_id: None,
            awaiting_keyframe: true,
            interval_emitted: 0,
            interval_dropped: 0,
            max_frame_age,
            max_reorder_wait: Duration::from_millis(24),
            max_in_flight: max_in_flight.max(6),
        }
    }

    pub fn mark_awaiting_keyframe(&mut self) {
        self.awaiting_keyframe = true;
        self.ready.clear();
    }

    pub fn take_loss_ppm(&mut self) -> u32 {
        let total = self.interval_emitted + self.interval_dropped;
        let ppm = if total > 0 {
            ((self.interval_dropped.saturating_mul(1_000_000)) / total).min(1_000_000) as u32
        } else {
            0
        };
        self.interval_emitted = 0;
        self.interval_dropped = 0;
        ppm
    }

    fn drain_ready_in_order(&mut self, ev: &mut ReassembleEvent) {
        while let Some(last) = self.last_emitted_frame_id {
            let next_id = last.wrapping_add(1);
            if let Some((f, _)) = self.ready.remove(&next_id) {
                self.in_flight.remove(&next_id);
                self.last_emitted_frame_id = Some(next_id);
                self.interval_emitted += 1;
                ev.frames.push(f);
            } else {
                break;
            }
        }
    }

    fn check_reorder_timeout(&mut self, ev: &mut ReassembleEvent) {
        if self.ready.is_empty() || self.awaiting_keyframe {
            return;
        }
        let now = Instant::now();
        let oldest_age = self
            .ready
            .values()
            .map(|(_, ts)| now.duration_since(*ts))
            .max()
            .unwrap_or_default();
        if oldest_age >= self.max_reorder_wait || self.ready.len() >= 5 {
            let drop_cnt = self.ready.len().max(1) as u32;
            self.ready.clear();
            self.in_flight.clear();
            ev.dropped_frames += drop_cnt;
            self.interval_dropped += drop_cnt as u64;
            self.awaiting_keyframe = true;
            ev.request_idr = true;
        }
    }

    fn on_frame_completed(&mut self, frame: VideoFrame, ev: &mut ReassembleEvent) {
        let completed_id = frame.meta.frame_id;
        let is_kf = frame.meta.is_keyframe();

        if is_kf {
            if let Some(last_kf) = self.last_keyframe_id {
                if completed_id <= last_kf && last_kf.wrapping_sub(completed_id) < 10_000 {
                    return;
                }
            }
            let stale_if: Vec<u32> = self
                .in_flight
                .keys()
                .copied()
                .filter(|&k| k <= completed_id && completed_id.wrapping_sub(k) < 10_000)
                .collect();
            for k in stale_if {
                self.in_flight.remove(&k);
            }
            let stale_r: Vec<u32> = self
                .ready
                .keys()
                .copied()
                .filter(|&k| k <= completed_id && completed_id.wrapping_sub(k) < 10_000)
                .collect();
            for k in stale_r {
                self.ready.remove(&k);
            }
            self.awaiting_keyframe = false;
            self.last_keyframe_id = Some(completed_id);
            self.last_emitted_frame_id = Some(completed_id);
            self.interval_emitted += 1;
            ev.frames.push(frame);
            self.drain_ready_in_order(ev);
            return;
        }

        if let Some(last) = self.last_emitted_frame_id {
            if completed_id <= last && last.wrapping_sub(completed_id) < 10_000 {
                return;
            }
        }

        if self.awaiting_keyframe {
            ev.request_idr = true;
            return;
        }

        let is_exact_next = self
            .last_emitted_frame_id
            .map(|prev| completed_id == prev.wrapping_add(1))
            .unwrap_or(false);
        if is_exact_next {
            self.last_emitted_frame_id = Some(completed_id);
            self.interval_emitted += 1;
            ev.frames.push(frame);
            self.drain_ready_in_order(ev);
        } else {
            self.ready
                .entry(completed_id)
                .or_insert((frame, Instant::now()));
            self.check_reorder_timeout(ev);
        }
    }

    pub fn push_shard(&mut self, header: VideoShardHeader, payload: Bytes) -> ReassembleEvent {
        let mut ev = ReassembleEvent::default();

        if let Some(last) = self.last_emitted_frame_id {
            if header.frame_id <= last && (last.wrapping_sub(header.frame_id) < 10_000) {
                return ev;
            }
        }
        if self.ready.contains_key(&header.frame_id) {
            return ev;
        }

        let ds = header.data_shards as usize;
        let ps = header.parity_shards as usize;
        if ds == 0 || ds > 4096 || ps > 2048 {
            return ev;
        }

        let entry = self
            .in_flight
            .entry(header.frame_id)
            .or_insert_with(|| InFlightFrame {
                meta: VideoFrameMeta {
                    frame_id: header.frame_id,
                    codec: header.codec,
                    flags: header.flags,
                    capture_ts_us: header.capture_ts_us,
                },
                data_shards: ds,
                parity_shards: ps,
                received_data: 0,
                data: vec![None; ds],
                parity: vec![None; ps],
                first_seen: Instant::now(),
                used_fec: false,
            });

        let idx = header.shard_idx as usize;
        match header.kind {
            DGRAM_KIND_VIDEO_DATA if idx < entry.data_shards => {
                if entry.data[idx].is_none() {
                    entry.data[idx] = Some(payload);
                    entry.received_data += 1;
                }
            }
            DGRAM_KIND_VIDEO_PARITY if idx < entry.parity_shards => {
                if entry.parity[idx].is_none() {
                    entry.parity[idx] = Some(payload);
                }
            }
            _ => return ev,
        }

        entry.try_recover_with_fec();

        if entry.received_data == entry.data_shards {
            let completed = self.in_flight.remove(&header.frame_id).unwrap();
            self.on_frame_completed(completed.assemble(), &mut ev);
        } else {
            self.gc_expired(&mut ev);
            self.check_reorder_timeout(&mut ev);
        }

        ev
    }

    pub fn push_external_frame(&mut self, frame: VideoFrame) -> ReassembleEvent {
        let mut ev = ReassembleEvent::default();
        self.in_flight.remove(&frame.meta.frame_id);
        self.on_frame_completed(frame, &mut ev);
        ev
    }

    fn gc_expired(&mut self, ev: &mut ReassembleEvent) {
        let now = Instant::now();
        let expired: Vec<u32> = self
            .in_flight
            .iter()
            .filter(|(_, f)| now.duration_since(f.first_seen) > self.max_frame_age)
            .map(|(&k, _)| k)
            .collect();
        for k in expired {
            self.in_flight.remove(&k);
            ev.dropped_frames += 1;
            self.interval_dropped += 1;
            self.awaiting_keyframe = true;
            self.ready.clear();
            ev.request_idr = true;
        }
        while self.in_flight.len() > self.max_in_flight {
            if let Some(&oldest) = self.in_flight.keys().next() {
                self.in_flight.remove(&oldest);
                ev.dropped_frames += 1;
                self.interval_dropped += 1;
                self.awaiting_keyframe = true;
                self.ready.clear();
                ev.request_idr = true;
            } else {
                break;
            }
        }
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
        self.0.lock().unwrap_or_else(|e| e.into_inner()).close();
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

struct MicUplinkCloseGuard(Arc<Mutex<bool>>);

impl Drop for MicUplinkCloseGuard {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }
}

type AgentReplies =
    Arc<Mutex<std::collections::HashMap<u64, tokio::sync::oneshot::Sender<serde_json::Value>>>>;

struct PendingAgentReply(AgentReplies, u64);
impl Drop for PendingAgentReply {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.1);
    }
}

pub fn agent_generation() -> String {
    active_handle()
        .ok()
        .filter(|h| {
            h.session
                .server_hello
                .capabilities
                .extensions
                .supports_agent_focus
        })
        .map(|h| h.session_gen.to_string())
        .unwrap_or_default()
}
pub async fn agent_action(mut payload: serde_json::Value) -> Result<serde_json::Value, String> {
    let h = active_handle().map_err(|_| "尚未连接电脑")?;
    let generation = payload.as_object_mut().and_then(|o| o.remove("generation"));
    if generation.as_ref().and_then(|g| g.as_str()) != Some(&h.session_gen.to_string()) {
        return Err("连接已切换，请重新开启助手".into());
    }
    h.session.agent_request(payload).await
}

pub struct CoreClientSession {
    agent_seq: std::sync::atomic::AtomicU64,
    agent_replies: AgentReplies,
    gamepad: Mutex<Option<crate::gamepad::GamepadClient>>,
    gamepad_feedback: Option<crate::gamepad::Feedback>,
    pub server_hello: ServerHello,
    cursor_target: Option<CursorTarget>,
    mic_negotiated: Arc<Mutex<bool>>,
    pub extension_stats: Arc<ExtensionStats>,
    conn: Connection,
    ctrl_send: Arc<AsyncMutex<SendStream>>,
    input_send: Arc<AsyncMutex<SendStream>>,
    clipboard_seq: AsyncMutex<u64>,
    clipboard_acks: Arc<Mutex<ClipboardAcks>>,
    reader_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    reassembler: Arc<Mutex<VideoReassembler>>,
    last_idr_req: Arc<Mutex<Option<Instant>>>,
}

impl CoreClientSession {
    pub async fn attach(
        conn: Connection,
        client_ep_bytes: [u8; 32],
        auth_key: [u8; 32],
        client_name: String,
        client_os: OsKind,
        requested: StreamSpec,
        unlock_password: Option<String>,
    ) -> Result<(Self, CoreClientStreams), String> {
        Self::attach_with_cursor(
            conn,
            client_ep_bytes,
            auth_key,
            client_name,
            client_os,
            requested,
            unlock_password,
            None,
        )
        .await
    }

    /// A caller must supply a live absolute-pointer consumer to opt in.
    /// Legacy, view-only and locked-relative clients keep the original attach API.
    #[allow(clippy::too_many_arguments)]
    pub async fn attach_with_cursor(
        conn: Connection,
        client_ep_bytes: [u8; 32],
        auth_key: [u8; 32],
        client_name: String,
        client_os: OsKind,
        requested: StreamSpec,
        unlock_password: Option<String>,
        cursor_target: Option<CursorTarget>,
    ) -> Result<(Self, CoreClientStreams), String> {
        Self::attach_with_extensions(
            conn,
            client_ep_bytes,
            auth_key,
            client_name,
            client_os,
            requested,
            unlock_password,
            cursor_target,
            false,
            false,
        )
        .await
    }

    /// Explicit microphone opt-in. Existing mobile entry points continue to use attach.
    pub async fn attach_with_mic(
        conn: Connection,
        client_ep_bytes: [u8; 32],
        auth_key: [u8; 32],
        client_name: String,
        client_os: OsKind,
        requested: StreamSpec,
        unlock_password: Option<String>,
    ) -> Result<(Self, CoreClientStreams), String> {
        Self::attach_with_extensions(
            conn,
            client_ep_bytes,
            auth_key,
            client_name,
            client_os,
            requested,
            unlock_password,
            None,
            true,
            false,
        )
        .await
    }

    /// Gamepad is explicitly scoped to one primary transport. Hot migration
    /// retires the handle. A new attachment requires another mutual handshake.
    pub async fn attach_with_gamepad(
        conn: Connection,
        client_ep_bytes: [u8; 32],
        auth_key: [u8; 32],
        client_name: String,
        client_os: OsKind,
        requested: StreamSpec,
    ) -> Result<(Self, CoreClientStreams), String> {
        Self::attach_with_extensions(
            conn,
            client_ep_bytes,
            auth_key,
            client_name,
            client_os,
            requested,
            None,
            None,
            false,
            true,
        )
        .await
    }

    pub fn take_gamepad(&self) -> Option<crate::gamepad::GamepadClient> {
        self.gamepad
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    #[allow(clippy::too_many_arguments)]
    async fn attach_with_extensions(
        conn: Connection,
        client_ep_bytes: [u8; 32],
        auth_key: [u8; 32],
        client_name: String,
        client_os: OsKind,
        requested: StreamSpec,
        unlock_password: Option<String>,
        cursor_target: Option<CursorTarget>,
        mic_opt_in: bool,
        gamepad_opt_in: bool,
    ) -> Result<(Self, CoreClientStreams), String> {
        let host_ep = conn.remote_id();
        let now = now_unix_secs();
        // CRITICAL: mobile crypto::compute_tunnel_hmac takes minute_bucket = unix_secs / 60!
        let hmac_tag =
            compute_tunnel_hmac(&auth_key, &client_ep_bytes, host_ep.as_bytes(), now / 60);
        let has_unlock = unlock_password
            .as_deref()
            .map(|s| !s.is_empty())
            .unwrap_or(false);

        let (mut ctrl_send, mut ctrl_recv) = conn
            .open_bi()
            .await
            .map_err(|e| format!("open core control stream: {e}"))?;

        let hello = ClientHello {
            extensions: ExtensionCapabilities {
                supports_cursor_sync: cursor_target.as_ref().is_some_and(CursorTarget::available),
                supports_agent_focus: !requested.secondary_display,
                supports_gamepad: gamepad_opt_in && !requested.secondary_display,
                supports_mic_passthrough: mic_opt_in && !requested.secondary_display,
                ..Default::default()
            },
            protocol_version: CORE_PROTOCOL_VERSION,
            client_name,
            client_os,
            timestamp_secs: now,
            hmac_hex: hex::encode(hmac_tag),
            resume_session_id: None,
            requested,
            unlock_password,
        };
        write_json_frame(&mut ctrl_send, &hello).await?;

        let hello_timeout = if has_unlock {
            Duration::from_secs(14)
        } else {
            Duration::from_secs(10)
        };
        let mut server_hello: ServerHello =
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

        // Never enable unsolicited capabilities, even from a newer host.
        server_hello.capabilities.extensions = hello
            .extensions
            .intersection(server_hello.capabilities.extensions);
        server_hello
            .capabilities
            .extensions
            .supports_mic_passthrough &= !server_hello.negotiated.secondary_display;
        server_hello.capabilities.extensions.supports_agent_focus &=
            !server_hello.negotiated.secondary_display;
        server_hello.capabilities.extensions.supports_gamepad &=
            !server_hello.negotiated.secondary_display;
        let (gamepad, gamepad_feedback) = crate::gamepad::GamepadClient::negotiated(
            conn.clone(),
            server_hello.capabilities.extensions.supports_gamepad,
        );
        let mic_negotiated = Arc::new(Mutex::new(
            server_hello
                .capabilities
                .extensions
                .supports_mic_passthrough,
        ));

        let input_send = conn
            .open_uni()
            .await
            .map_err(|e| format!("open core input stream: {e}"))?;

        let (video_tx, video_rx) = mpsc::channel(128);
        let (audio_tx, audio_rx) = mpsc::channel(64);
        let (control_tx, control_rx) = mpsc::channel(64);
        let reassembler = Arc::new(Mutex::new(VideoReassembler::default()));
        let ctrl_send_arc = Arc::new(AsyncMutex::new(ctrl_send));
        let last_idr_req = Arc::new(Mutex::new(None));

        let mut tasks = Vec::new();
        let extension_stats = Arc::new(ExtensionStats::default());
        let ctrl_stats = Arc::clone(&extension_stats);
        let dg_stats = Arc::clone(&extension_stats);

        // Control reader task (Stream 0)
        let agent_enabled = server_hello.capabilities.extensions.supports_agent_focus;
        let agent_replies: AgentReplies = Arc::default();
        let agent_rx = Arc::clone(&agent_replies);
        let ctrl_tx_bg = control_tx.clone();
        let clipboard_acks = Arc::new(Mutex::new(ClipboardAcks::default()));
        let acks_bg = Arc::clone(&clipboard_acks);
        let acks_close_guard = ClipboardAcksCloseGuard(Arc::clone(&clipboard_acks));
        let pad_feedback = gamepad_feedback.clone();
        let pad_guard = pad_feedback.as_ref().map(|p| p.guard());
        let mic_close_guard = MicUplinkCloseGuard(Arc::clone(&mic_negotiated));
        tasks.push(tokio::spawn(async move {
            let _close_guard = acks_close_guard;
            struct CloseReplies(AgentReplies);
            impl Drop for CloseReplies {
                fn drop(&mut self) {
                    self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
                }
            }
            let _agent_close_guard = CloseReplies(Arc::clone(&agent_rx));
            let _mic_close_guard = mic_close_guard;
            let _pad_guard = pad_guard;
            while let Ok(msg) = read_control_message(&mut ctrl_recv, &ctrl_stats).await {
                if let ControlMessage::AgentResult {
                    seq,
                    mut payload,
                    focus,
                } = msg
                {
                    if agent_enabled && payload.is_object() {
                        if let Some(tx) = agent_rx
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(&seq)
                        {
                            if let Some(obj) = payload.as_object_mut() {
                                obj.insert("seq".into(), seq.into());
                                obj.remove("focus");
                                if let Some(value) = focus.and_then(|f| f.native()) {
                                    obj.insert("focus".into(), value);
                                }
                            }
                            let _ = tx.send(payload);
                        }
                    }
                } else if matches!(msg, ControlMessage::AgentAction { .. }) {
                    continue;
                } else if let ControlMessage::ClipboardAck { sha256 } = msg {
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
        tasks.push(tokio::spawn(async move {
            while let Ok(raw) = conn_dg.read_datagram().await {
                if raw.starts_with(&[crate::gamepad::MAGIC, crate::gamepad::RUMBLE]) {
                    if let Some(p) = &pad_feedback {
                        p.route(&raw);
                        continue;
                    }
                }
                match parse_media_datagram_with_stats(raw, Some(&dg_stats)) {
                    Some(ParsedMediaDatagram::VideoShard { header, payload }) => {
                        let need_idr_reason: Option<&'static str> = {
                            let mut g = reasm_dg.lock().unwrap_or_else(|e| e.into_inner());
                            let ev = g.push_shard(header, payload);
                            let mut reason = if ev.request_idr {
                                Some("unrecoverable_loss")
                            } else {
                                None
                            };
                            for frame in ev.frames {
                                if v_tx_dg.try_send(frame).is_err() {
                                    g.mark_awaiting_keyframe();
                                    reason = Some("client_queue_full");
                                    break;
                                }
                            }
                            reason
                        };
                        if let Some(reason) = need_idr_reason {
                            fire_idr_throttled(
                                &ctrl_dg,
                                &idr_dg,
                                reason,
                                Duration::from_millis(65),
                            );
                        }
                    }
                    Some(ParsedMediaDatagram::Audio(pkt)) => {
                        let _ = a_tx_dg.try_send(pkt);
                    }
                    None => {}
                }
            }
        }));

        let cursor_route = cursor_target
            .as_ref()
            .and_then(|t| t.bind(server_hello.capabilities.extensions.supports_cursor_sync));

        // Uni-stream reader task (persistent GOP stream 0xFB + one-shot giant IDR 0xFE)
        let conn_uni = conn.clone();
        let v_tx_uni = video_tx;
        let reasm_uni = Arc::clone(&reassembler);
        let ctrl_uni = Arc::clone(&ctrl_send_arc);
        let idr_uni = Arc::clone(&last_idr_req);
        tasks.push(tokio::spawn(async move {
            while let Ok(mut recv) = conn_uni.accept_uni().await {
                let cursor = cursor_route
                    .as_ref()
                    .map(|route| (route.clone(), conn_uni.clone()));
                let v_tx_c = v_tx_uni.clone();
                let reasm_c = Arc::clone(&reasm_uni);
                let ctrl_c = Arc::clone(&ctrl_uni);
                let idr_c = Arc::clone(&idr_uni);
                tokio::spawn(async move {
                    let mut magic = [0u8; 1];
                    if recv.read_exact(&mut magic).await.is_err() {
                        return;
                    }
                    if magic[0] == MAGIC_CURSOR_STREAM {
                        if let Some((cursor, conn)) = cursor {
                            cursor.receive(recv, conn).await;
                        } else {
                            let _ = recv.stop(1u32.into());
                        }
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
                                fire_idr_throttled(
                                    &ctrl_c,
                                    &idr_c,
                                    reason,
                                    Duration::from_millis(65),
                                );
                            }
                        }
                    } else if magic[0] == MAGIC_UNI_VIDEO {
                        if let Ok(rest) = recv.read_to_end(16 * 1024 * 1024).await {
                            let mut full = Vec::with_capacity(1 + rest.len());
                            full.push(magic[0]);
                            full.extend_from_slice(&rest);
                            if let Some(frame) = decode_uni_video_frame(Bytes::from(full)) {
                                if let Some(reason) = push_frame(frame) {
                                    fire_idr_throttled(
                                        &ctrl_c,
                                        &idr_c,
                                        reason,
                                        Duration::from_millis(65),
                                    );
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
                cursor_target,
                mic_negotiated,
                gamepad: Mutex::new(gamepad),
                gamepad_feedback,
                extension_stats,
                conn,
                ctrl_send: ctrl_send_arc,
                input_send: Arc::new(AsyncMutex::new(input_send)),
                clipboard_seq: AsyncMutex::new(1),
                agent_seq: std::sync::atomic::AtomicU64::new(1),
                agent_replies,
                clipboard_acks,
                reader_tasks: Mutex::new(tasks),
                reassembler,
                last_idr_req,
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

    /// Queue an unreliable microphone packet on this negotiated connection.
    pub fn send_mic(&self, packet: &MicPacket) -> Result<(), String> {
        let negotiated = self
            .mic_negotiated
            .try_lock()
            .map_err(|_| "Microphone route is changing")?;
        if !*negotiated {
            return Err("Microphone uplink is inactive".into());
        }
        self.conn
            .send_datagram(packet.encode()?)
            .map_err(|e| format!("send microphone datagram: {e}"))
    }

    /// Revoke the local send gate for the lifetime of this connection.
    pub fn stop_mic(&self) {
        *self
            .mic_negotiated
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = false;
    }

    async fn agent_request(&self, payload: serde_json::Value) -> Result<serde_json::Value, String> {
        if !self
            .server_hello
            .capabilities
            .extensions
            .supports_agent_focus
            || self.server_hello.negotiated.secondary_display
        {
            return Err("当前电脑没有为本设备开启助手".into());
        }
        let seq = self
            .agent_seq
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if matches!(
            payload["action"].as_str(),
            Some("pause" | "cancel" | "manual")
        ) {
            // Priority takeover does not queue behind slow display reconfiguration.
            let conn = self.conn.clone();
            tokio::spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(1), async move {
                    if let Ok(mut stream) = conn.open_uni().await {
                        let _ = stream.set_priority(16);
                        let mut bytes = [crate::agent::MAGIC_TAKEOVER; 9];
                        bytes[1..].copy_from_slice(&seq.to_be_bytes());
                        let _ = stream.write_all(&bytes).await;
                        let _ = stream.finish();
                    }
                })
                .await;
            });
        }
        let (tx, rx) = tokio::sync::oneshot::channel();
        {
            let mut map = self.agent_replies.lock().unwrap_or_else(|e| e.into_inner());
            if map.len() >= 16 && payload["action"] != "pause" {
                return Err("请求过多".into());
            }
            if map.len() >= 20 {
                return Err("助手连接繁忙".into());
            }
            map.insert(seq, tx);
        }
        let _pending = PendingAgentReply(Arc::clone(&self.agent_replies), seq);
        self.send_control(ControlMessage::AgentAction { seq, payload })
            .await?;
        tokio::time::timeout(Duration::from_secs(3), rx)
            .await
            .map_err(|_| "助手响应超时")?
            .map_err(|_| "助手已断开".into())
    }

    pub async fn send_control(&self, msg: ControlMessage) -> Result<(), String> {
        if matches!(msg, ControlMessage::AgentResult { .. })
            || (matches!(msg, ControlMessage::AgentAction { .. })
                && !self
                    .server_hello
                    .capabilities
                    .extensions
                    .supports_agent_focus)
        {
            return Err("agent control not negotiated".into());
        }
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

    pub fn take_loss_ppm(&self) -> u32 {
        self.reassembler
            .lock()
            .map(|mut g| g.take_loss_ppm())
            .unwrap_or(0)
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

    pub async fn close(&self, lock_host: bool) {
        self.stop_mic();
        if let Some(p) = &self.gamepad_feedback {
            p.revoke();
        }
        if let Some(target) = &self.cursor_target {
            target.clear();
        }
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
                    "FastDesk Core control stream closed before clipboard confirmation".to_string(),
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
        // Surface callbacks can arrive on a platform UI thread with no Tokio
        // context. Dispatch on the mobile runtime so the JNI/C boundary stays
        // nonblocking when a decoder surface is recreated during a live stream.
        shared_runtime().spawn(async move {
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
    #[serde(default = "default_kdf_version")]
    pub kdf_version: u8,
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
    #[serde(default)]
    pub mic_opt_in: bool,
    #[serde(default)]
    pub gamepad_opt_in: bool,
    /// Optional Moonlight/Apollo fallback config used automatically when the peer rejects `fastdesk-core/1`.
    #[serde(default)]
    pub fallback_moonlight: Option<StreamStartRequest>,
}

fn default_kdf_version() -> u8 {
    1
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
    #[serde(default)]
    pub supports_mic_passthrough: bool,
    #[serde(default)]
    pub supports_gamepad: bool,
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
            supports_mic_passthrough: false,
            supports_gamepad: false,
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
    #[serde(default)]
    pub supports_mic_passthrough: bool,
    #[serde(default)]
    pub supports_gamepad: bool,
    pub pre_unlock_attempted: bool,
    pub pre_unlock_ok: bool,
    pub deferred_display_pending: bool,
}

#[derive(Debug, Clone)]
pub struct CoreConnectError {
    pub message: String,
    pub fallback_recommended: bool,
}

struct ActiveCoreHandle {
    session_gen: u64,
    endpoint: Endpoint,
    session: Arc<CoreClientSession>,
    #[cfg(target_os = "android")]
    route_watch: crate::route_watch::RouteWatch,
    input_tx: mpsc::Sender<Vec<CoreInputEvent>>,
    mic_sender: Mutex<ActiveMicSender>,
    gamepad_client: AsyncMutex<Option<crate::gamepad::GamepadClient>>,
    pump_tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    closed: AtomicBool,
}

impl ActiveCoreHandle {
    fn abort_pumps(&self) {
        self.closed.store(true, Ordering::SeqCst);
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
}

impl CoreManager {
    fn new() -> Self {
        Self {
            active: Mutex::new(None),
            display_state: Mutex::new(CoreDisplaysSnapshot::default()),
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

async fn build_core_iroh_endpoint(
    relay_url: Option<&str>,
    invite_code: Option<&str>,
    secret_key_bytes: Option<[u8; 32]>,
) -> Result<Endpoint, String> {
    let transport_cfg = iroh::endpoint::QuicTransportConfig::builder()
        .stream_receive_window((16 * 1024 * 1024u32).into())
        .receive_window((32 * 1024 * 1024u32).into())
        .send_window(16 * 1024 * 1024)
        .datagram_receive_buffer_size(Some(4 * 1024 * 1024))
        .datagram_send_buffer_size(2 * 1024 * 1024)
        .max_concurrent_uni_streams(512u32.into())
        .default_path_keep_alive_interval(Duration::from_secs(4))
        .build();

    let mut builder = Endpoint::builder(presets::N0).transport_config(transport_cfg);
    if let Some(sk) = secret_key_bytes {
        builder = builder.secret_key(SecretKey::from_bytes(&sk));
    }
    if let Some(raw_relay) = relay_url.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(url) = parse_relay_url(raw_relay)? {
            let mut rcfg = RelayConfig::new(url, None);
            if let Some(code) = invite_code.map(str::trim).filter(|s| !s.is_empty()) {
                rcfg = rcfg.with_auth_token(code);
            }
            let rmap: RelayMap = rcfg.into();
            builder = builder.relay_mode(RelayMode::Custom(rmap));
        }
    }
    let ep = builder
        .bind()
        .await
        .map_err(|e| format!("iroh core endpoint bind failed: {e}"))?;
    let _ = tokio::time::timeout(Duration::from_secs(3), ep.online()).await;
    Ok(ep)
}

/// Device opt-in only. The private seed stays in the native platform keystore.
/// Nothing from this helper is added to a pairing URI or a ClientHello.
pub fn agent_identity(raw: &str) -> serde_json::Value {
    let key = if raw.is_empty() {
        let mut key = [0; 32];
        if rand::RngCore::try_fill_bytes(&mut rand::rngs::OsRng, &mut key).is_err() {
            return serde_json::json!({"error":"无法创建本机标识"});
        }
        key
    } else if let Some(key) = decode_secret_key_hex(Some(raw)).filter(|k| *k != [0; 32]) {
        key
    } else {
        return serde_json::json!({"error":"本机标识无效"});
    };
    let secret = zeroize::Zeroizing::new(key);
    let public_id = SecretKey::from_bytes(&secret).public().to_string();
    serde_json::json!({"secret":hex::encode(secret.as_slice()),"public_id":public_id})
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
    let keys: WorkspaceKeys = WorkspaceKeys::cached(&req.passphrase, req.kdf_version)
        .await
        .map_err(|e| CoreConnectError {
            message: e,
            fallback_recommended: false,
        })?;
    let explicit_relay = req
        .relay_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let relay_opt = if explicit_relay.is_some() {
        explicit_relay
    } else if crate::addrs_are_loopback_only(&req.direct_addrs) {
        None
    } else {
        Some(crate::DEFAULT_PUBLIC_RELAY_URL)
    };
    let sk = decode_secret_key_hex(req.secret_key_hex.as_deref());
    let endpoint = build_core_iroh_endpoint(relay_opt, req.invite_code.as_deref(), sk)
        .await
        .map_err(|e| CoreConnectError {
            message: e,
            fallback_recommended: false,
        })?;

    if stream_engine::current_session_gen() != my_gen {
        endpoint.close().await;
        return Err(CoreConnectError {
            message: "session superseded".into(),
            fallback_recommended: false,
        });
    }

    let addr =
        build_endpoint_addr(&req.peer_endpoint_id, &req.direct_addrs, relay_opt).map_err(|e| {
            CoreConnectError {
                message: e,
                fallback_recommended: false,
            }
        })?;

    let conn = match tokio::time::timeout(
        Duration::from_secs(10),
        endpoint.connect(addr, CORE_ALPN),
    )
    .await
    {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => {
            endpoint.close().await;
            let msg = format!("fastdesk-core/1 connect failed: {e}");
            return Err(CoreConnectError {
                fallback_recommended: is_core_unsupported_error(&msg),
                message: msg,
            });
        }
        Err(_) => {
            endpoint.close().await;
            return Err(CoreConnectError {
                message: "fastdesk-core/1 connect timed out".into(),
                fallback_recommended: true,
            });
        }
    };

    if stream_engine::current_session_gen() != my_gen {
        conn.close(0u32.into(), b"superseded");
        endpoint.close().await;
        return Err(CoreConnectError {
            message: "session superseded".into(),
            fallback_recommended: false,
        });
    }

    let spec = req.to_stream_spec();
    let client_os = req
        .client_os
        .as_deref()
        .map(OsKind::from_str_lossy)
        .unwrap_or(OsKind::Unknown);
    let unlock_pw = req.unlock_password.clone().filter(|s| !s.is_empty());

    let (session, streams) = match CoreClientSession::attach_with_extensions(
        conn.clone(),
        *endpoint.id().as_bytes(),
        *keys.auth_key(),
        req.client_name.clone(),
        client_os,
        spec,
        unlock_pw,
        None,
        req.mic_opt_in,
        req.gamepad_opt_in,
    )
    .await
    {
        Ok(pair) => pair,
        Err(e) => {
            conn.close(1u32.into(), b"handshake_failed");
            endpoint.close().await;
            return Err(CoreConnectError {
                fallback_recommended: is_core_unsupported_error(&e),
                message: e,
            });
        }
    };

    if stream_engine::current_session_gen() != my_gen {
        session.close(false).await;
        endpoint.close().await;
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
        supports_mic_passthrough: hello.capabilities.extensions.supports_mic_passthrough,
        supports_gamepad: hello.capabilities.extensions.supports_gamepad,
        desktop_state: DesktopState::Normal.as_str().into(),
        last_unlock_ok: if hello.pre_unlock_attempted {
            Some(hello.pre_unlock_ok)
        } else {
            None
        },
        last_unlock_message: None,
    };
    let negotiated_gamepad = session.take_gamepad();
    let session_arc = Arc::new(session);
    let (input_tx, mut input_rx) = mpsc::channel::<Vec<CoreInputEvent>>(256);

    let handle = Arc::new(ActiveCoreHandle {
        session_gen: my_gen,
        endpoint: endpoint.clone(),
        session: Arc::clone(&session_arc),
        #[cfg(target_os = "android")]
        route_watch: crate::route_watch::RouteWatch::subscribe(&endpoint, session_arc.connection()),
        input_tx,
        mic_sender: Mutex::new(ActiveMicSender::default()),
        gamepad_client: AsyncMutex::new(negotiated_gamepad),
        pump_tasks: Mutex::new(Vec::new()),
        closed: AtomicBool::new(false),
    });

    // Publish under the same lock used by stop. A late ServerHello must never
    // displace a newer session or restore the previous display after cancellation.
    let prev = {
        let mut g = manager().active.lock().unwrap_or_else(|e| e.into_inner());
        if stream_engine::current_session_gen() == my_gen {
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
            Some(g.replace(Arc::clone(&handle)))
        } else {
            None
        }
    };
    let Some(prev) = prev else {
        session_arc.close(false).await;
        endpoint.close().await;
        return Err(CoreConnectError {
            message: "session superseded".into(),
            fallback_recommended: false,
        });
    };
    if let Some(old) = prev {
        old.abort_pumps();
        tokio::spawn(async move {
            old.session.close(false).await;
            old.endpoint.close().await;
        });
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
        let mut last_ts_u32: Option<u32> = None;
        let mut accum_pts_us: u64 = 0;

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
            let pts_us = if frame.meta.capture_ts_us == 0 && last_ts_u32.is_none() {
                started_at.elapsed().as_micros() as u64
            } else if let Some(prev) = last_ts_u32 {
                let delta = frame.meta.capture_ts_us.wrapping_sub(prev) as u64;
                last_ts_u32 = Some(frame.meta.capture_ts_us);
                accum_pts_us = accum_pts_us.saturating_add(delta);
                accum_pts_us
            } else {
                last_ts_u32 = Some(frame.meta.capture_ts_us);
                accum_pts_us = frame.meta.capture_ts_us as u64;
                accum_pts_us
            };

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
                }
                ControlMessage::BitrateApplied { .. } | _ => {}
            }
        }
        // Control stream closed -> mark session disconnected if still current
        if !h_ctrl.closed.load(Ordering::Relaxed) && stream_engine::current_session_gen() == my_gen
        {
            {
                let mut ds = manager()
                    .display_state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                ds.active = false;
            }
            stream_engine::set_core_stopped(my_gen, "远端桌面连接已断开");
        }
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
            if sess_in.send_input_batch(&batch).await.is_err() {
                break;
            }
        }
    });

    // Task 5: 2-second Ping heartbeat (RTT measurement + host desktop_state & deferred display promotion)
    let sess_ping = Arc::clone(&session_arc);
    let h_ping = Arc::clone(&handle);
    let t_ping = tokio::spawn(async move {
        let seq = AtomicU64::new(1);
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            if h_ping.closed.load(Ordering::Relaxed)
                || stream_engine::current_session_gen() != my_gen
                || sess_ping.connection().close_reason().is_some()
            {
                break;
            }
            let s = seq.fetch_add(1, Ordering::Relaxed);
            let (mode, ms) = classify_connection_path(sess_ping.connection());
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
        supports_mic_passthrough: hello.capabilities.extensions.supports_mic_passthrough,
        supports_gamepad: hello.capabilities.extensions.supports_gamepad,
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
pub async fn connect_core(
    req: CoreStreamStartRequest,
) -> Result<CoreConnectResult, CoreConnectError> {
    let spec = req.to_stream_spec();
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

#[cfg(test)]
pub(crate) fn active_test_session() -> Arc<CoreClientSession> {
    Arc::clone(&active_handle().unwrap().session)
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
    core_set_display_for_generation(
        None,
        display_mode,
        target_display_id,
        width,
        height,
        fps,
        dpi_percent,
    )
    .await
}

pub async fn core_set_display_for_generation(
    expected: Option<u64>,
    display_mode: &str,
    target_display_id: Option<&str>,
    width: u32,
    height: u32,
    fps: u32,
    dpi_percent: Option<u32>,
) -> Result<(), String> {
    let h = active_handle()?;
    if expected.is_some_and(|generation| generation == 0 || h.session_gen != generation) {
        return Err("FastDesk Core display session changed".into());
    }
    let (cur_w, cur_h, cur_fps, cur_mode) = {
        let ds = manager()
            .display_state
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        (ds.width, ds.height, ds.fps, ds.display_mode)
    };
    let mode = if display_mode.trim().is_empty() {
        cur_mode
    } else {
        DisplayMode::from_str_lossy(display_mode)
            .ok_or_else(|| format!("unknown display_mode: {display_mode}"))?
    };
    let eff_w = if width == 0 { cur_w.max(320) } else { width };
    let eff_h = if height == 0 { cur_h.max(240) } else { height };
    let eff_fps = if fps == 0 { cur_fps.max(30) } else { fps };
    let target = target_display_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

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
        .await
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

pub async fn core_set_bitrate(bitrate_kbps: u32) -> Result<(), String> {
    let kbps = bitrate_kbps.clamp(1_000, 200_000);
    let h = active_handle()?;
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
    h.session
        .send_control(ControlMessage::UnlockDesktop {
            password: password.to_string(),
        })
        .await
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

#[cfg(fastdesk_has_native_opus)]
mod native_mic_opus {
    use crate::mic::{FAST_FRAME_SAMPLES, MIC_RATE};
    use std::ffi::c_void;
    use std::ptr::NonNull;

    #[link(name = "opus", kind = "static")]
    extern "C" {
        fn opus_encoder_create(
            rate: i32,
            channels: i32,
            application: i32,
            err: *mut i32,
        ) -> *mut c_void;
        fn opus_encoder_ctl(enc: *mut c_void, request: i32, ...) -> i32;
        fn opus_encode(
            enc: *mut c_void,
            pcm: *const i16,
            frames: i32,
            buf: *mut u8,
            bytes: i32,
        ) -> i32;
        fn opus_encoder_destroy(enc: *mut c_void);
    }

    pub(super) struct MobileOpusEncoder(NonNull<c_void>);

    // Safety: MobileOpusEncoder is exclusively accessed behind ActiveCoreHandle::mic_sender Mutex.
    unsafe impl Send for MobileOpusEncoder {}

    impl MobileOpusEncoder {
        pub(super) fn new() -> Result<Self, String> {
            const OPUS_APPLICATION_VOIP: i32 = 2048;
            let mut status = 0;
            let ptr = unsafe {
                opus_encoder_create(MIC_RATE as i32, 1, OPUS_APPLICATION_VOIP, &mut status)
            };
            let enc =
                Self(NonNull::new(ptr).ok_or_else(|| format!("opus_encoder_create: {status}"))?);
            for (ctl, val) in [
                (4002, 24_000_i32), // OPUS_SET_BITRATE
                (4006, 1),          // OPUS_SET_VBR
                (4012, 1),          // OPUS_SET_INBAND_FEC
                (4014, 5),          // OPUS_SET_PACKET_LOSS_PERC
                (4016, 1),          // OPUS_SET_DTX
            ] {
                let rc = unsafe { opus_encoder_ctl(ptr, ctl, val) };
                if rc != 0 {
                    return Err(format!("opus_encoder_ctl({ctl}): {rc}"));
                }
            }
            Ok(enc)
        }

        pub(super) fn encode_10ms(
            &mut self,
            pcm: &[i16; FAST_FRAME_SAMPLES],
            out: &mut [u8; 512],
        ) -> Result<usize, String> {
            let n = unsafe {
                opus_encode(
                    self.0.as_ptr(),
                    pcm.as_ptr(),
                    FAST_FRAME_SAMPLES as i32,
                    out.as_mut_ptr(),
                    out.len() as i32,
                )
            };
            if n <= 0 {
                Err(format!("opus_encode failed: {n}"))
            } else {
                Ok(n as usize)
            }
        }
    }

    impl Drop for MobileOpusEncoder {
        fn drop(&mut self) {
            unsafe { opus_encoder_destroy(self.0.as_ptr()) };
        }
    }
}

#[derive(Default)]
struct ActiveMicSender {
    enabled: bool,
    seq: u16,
    capture_ts_us: u32,
    last_dtx_seq: Option<u16>,
    pcm_accum: Vec<i16>,
    #[cfg(fastdesk_has_native_opus)]
    encoder: Option<native_mic_opus::MobileOpusEncoder>,
}

pub fn core_mic_has_native_opus() -> bool {
    cfg!(fastdesk_has_native_opus)
}

pub fn core_mic_set_enabled(enabled: bool) -> Result<serde_json::Value, String> {
    let h = active_handle()?;
    if !h
        .session
        .server_hello
        .capabilities
        .extensions
        .supports_mic_passthrough
    {
        return Err("当前电脑端未开启麦克风回传".into());
    }
    let mut mic = h.mic_sender.lock().unwrap_or_else(|e| e.into_inner());
    if enabled {
        #[cfg(fastdesk_has_native_opus)]
        if mic.encoder.is_none() {
            mic.encoder = Some(native_mic_opus::MobileOpusEncoder::new()?);
        }
        mic.pcm_accum.clear();
        mic.last_dtx_seq = None;
        mic.enabled = true;
    } else {
        if mic.enabled {
            let seq = mic.seq;
            mic.seq = mic.seq.wrapping_add(1);
            let ts = mic.capture_ts_us;
            mic.capture_ts_us = mic.capture_ts_us.wrapping_add(crate::mic::FAST_FRAME_US);
            let _ = h.session.send_mic(&MicPacket {
                seq,
                capture_ts_us: ts,
                flags: crate::mic::LOW_LATENCY_10MS | crate::mic::DTX,
                opus_payload: Bytes::from_static(&[0x40]),
            });
        }
        mic.enabled = false;
        mic.pcm_accum.clear();
    }
    Ok(serde_json::json!({
        "ok": true,
        "enabled": mic.enabled,
        "native_opus": core_mic_has_native_opus(),
        "frame_samples": crate::mic::FAST_FRAME_SAMPLES,
    }))
}

pub fn core_mic_push_pcm(samples: &[i16]) -> Result<usize, String> {
    #[cfg(not(fastdesk_has_native_opus))]
    {
        let _ = samples;
        Err("native libopus not linked in this build".into())
    }
    #[cfg(fastdesk_has_native_opus)]
    {
        use crate::mic::{DTX, FAST_FRAME_SAMPLES, FAST_FRAME_US, FEC, LOW_LATENCY_10MS};
        const DTX_REFRESH_FRAMES: u16 = 40;
        let h = active_handle()?;
        let mut mic = h.mic_sender.lock().unwrap_or_else(|e| e.into_inner());
        if !mic.enabled {
            return Ok(0);
        }
        if mic.encoder.is_none() {
            mic.encoder = Some(native_mic_opus::MobileOpusEncoder::new()?);
        }
        mic.pcm_accum.extend_from_slice(samples);
        let mut sent = 0usize;
        let mut frame = [0i16; FAST_FRAME_SAMPLES];
        let mut out = [0u8; 512];
        while mic.pcm_accum.len() >= FAST_FRAME_SAMPLES {
            frame.copy_from_slice(&mic.pcm_accum[..FAST_FRAME_SAMPLES]);
            mic.pcm_accum.drain(..FAST_FRAME_SAMPLES);
            let len = mic
                .encoder
                .as_mut()
                .unwrap()
                .encode_10ms(&frame, &mut out)?;
            let seq = mic.seq;
            mic.seq = mic.seq.wrapping_add(1);
            let ts = mic.capture_ts_us;
            mic.capture_ts_us = mic.capture_ts_us.wrapping_add(FAST_FRAME_US);
            let is_dtx = len == 1;
            if is_dtx
                && mic
                    .last_dtx_seq
                    .is_some_and(|last| seq.wrapping_sub(last) < DTX_REFRESH_FRAMES)
            {
                continue;
            }
            mic.last_dtx_seq = is_dtx.then_some(seq);
            let pkt = MicPacket {
                seq,
                capture_ts_us: ts,
                flags: LOW_LATENCY_10MS | if is_dtx { DTX } else { FEC },
                opus_payload: Bytes::copy_from_slice(&out[..len]),
            };
            h.session.send_mic(&pkt)?;
            sent += 1;
        }
        Ok(sent)
    }
}

pub fn core_mic_send_opus(payload: &[u8], flags: u8, capture_ts_us: u32) -> Result<(), String> {
    let h = active_handle()?;
    let mut mic = h.mic_sender.lock().unwrap_or_else(|e| e.into_inner());
    if !mic.enabled {
        return Err("microphone is muted".into());
    }
    let seq = mic.seq;
    mic.seq = mic.seq.wrapping_add(1);
    let ts = if capture_ts_us != 0 {
        capture_ts_us
    } else {
        let cur = mic.capture_ts_us;
        let step = if flags & crate::mic::LOW_LATENCY_10MS != 0 {
            crate::mic::FAST_FRAME_US
        } else {
            crate::mic::FRAME_US
        };
        mic.capture_ts_us = mic.capture_ts_us.wrapping_add(step);
        cur
    };
    h.session.send_mic(&MicPacket {
        seq,
        capture_ts_us: ts,
        flags,
        opus_payload: Bytes::copy_from_slice(payload),
    })
}

pub async fn core_gamepad_arrive(slot: u8, kind_id: u8, capabilities: u16) -> Result<(), String> {
    let h = active_handle()?;
    let kind = match kind_id {
        2 => crate::gamepad::GamepadKind::DualShock4,
        3 => crate::gamepad::GamepadKind::DualSense,
        _ => crate::gamepad::GamepadKind::Xbox360,
    };
    let mut g = h.gamepad_client.lock().await;
    let client = g
        .as_mut()
        .ok_or_else(|| "当前主机未开启虚拟手柄支持".to_string())?;
    client.arrive(slot, kind, capabilities).await
}

pub async fn core_gamepad_disconnect(slot: u8) -> Result<(), String> {
    let h = active_handle()?;
    let mut g = h.gamepad_client.lock().await;
    let client = g
        .as_mut()
        .ok_or_else(|| "当前主机未开启虚拟手柄支持".to_string())?;
    client.disconnect(slot).await
}

pub async fn core_gamepad_refresh(slot: u8) -> Result<(), String> {
    let h = active_handle()?;
    let mut g = h.gamepad_client.lock().await;
    let client = g
        .as_mut()
        .ok_or_else(|| "当前主机未开启虚拟手柄支持".to_string())?;
    client.refresh(slot).await
}

pub fn core_gamepad_send_state(state: crate::gamepad::GamepadState) -> Result<(), String> {
    let h = active_handle()?;
    let Ok(mut g) = h.gamepad_client.try_lock() else {
        return Err("gamepad lifecycle busy".into());
    };
    let client = g
        .as_mut()
        .ok_or_else(|| "no active gamepad session".to_string())?;
    client.send(state)
}

pub async fn core_gamepad_poll_rumble() -> Option<crate::gamepad::GamepadRumble> {
    let h = active_handle().ok()?;
    let mut g = h.gamepad_client.lock().await;
    let client = g.as_mut()?;
    client.rumble().await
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
        shared_runtime().spawn(async move {
            old.session.close(lock_host).await;
            old.endpoint.close().await;
        });
    }
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;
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
        assert!(
            err.contains("too many unconfirmed"),
            "unexpected err: {err}"
        );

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
    fn clipboard_ack_timeout_scales_and_caps() {
        assert_eq!(clipboard_ack_timeout(1), Duration::from_secs(2));
        assert_eq!(
            clipboard_ack_timeout(256 * 1024 - 1),
            Duration::from_secs(2)
        );
        assert_eq!(clipboard_ack_timeout(256 * 1024), Duration::from_secs(3));
        assert_eq!(clipboard_ack_timeout(1024 * 1024), Duration::from_secs(6));
        assert_eq!(
            clipboard_ack_timeout(2 * 1024 * 1024),
            Duration::from_secs(10)
        );
        assert_eq!(
            clipboard_ack_timeout(MAX_CLIP_TEXT_BYTES),
            Duration::from_secs(10)
        );
    }

    async fn attach_loopback_clipboard_session_without_ack(
        idr_received: Option<Arc<tokio::sync::Notify>>,
    ) -> (
        Endpoint,
        Endpoint,
        Arc<CoreClientSession>,
        CoreClientStreams,
        Arc<tokio::sync::Notify>,
        tokio::task::JoinHandle<()>,
    ) {
        let keys = crate::crypto::derive_workspace_keys("clipboard-close-test-pass").unwrap();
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

            while let Ok(msg) = read_json_frame::<_, ControlMessage>(&mut ctrl_recv).await {
                if matches!(msg, ControlMessage::ForceIdr { reason } if reason == "client_request")
                {
                    if let Some(notify) = &idr_received {
                        notify.notify_one();
                    }
                }
            }
            uni_task.abort();
            drop(ctrl_send);
        });

        let client_ep = Endpoint::builder(presets::Minimal).bind().await.unwrap();
        let addr = build_endpoint_addr(&host_id.to_string(), &host_addrs, None).unwrap();
        let conn = client_ep.connect(addr, CORE_ALPN).await.unwrap();
        let (session, streams) = CoreClientSession::attach(
            conn,
            *client_ep.id().as_bytes(),
            auth_key,
            "Test-Mobile".into(),
            OsKind::MacOS,
            StreamSpec::default(),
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
    fn surface_rebind_can_request_a_keyframe_from_a_native_ui_thread() {
        shared_runtime().block_on(async {
            let received = Arc::new(tokio::sync::Notify::new());
            let (host, client, session, _streams, _, reader) =
                attach_loopback_clipboard_session_without_ack(Some(Arc::clone(&received))).await;
            let callback = Arc::clone(&session);
            std::thread::spawn(move || {
                assert!(tokio::runtime::Handle::try_current().is_err());
                callback.request_idr_throttled("client_request");
            })
            .join()
            .expect("native surface callback panicked");
            tokio::time::timeout(Duration::from_secs(3), received.notified())
                .await
                .expect("host did not receive the requested keyframe control");
            session.close(false).await;
            reader.abort();
            client.close().await;
            host.close().await;
        });
    }

    #[test]
    fn session_close_immediately_wakes_pending_clipboard_push() {
        shared_runtime().block_on(async {
            let (host_ep, client_ep, session, _streams, clipboard_received, host_task) =
                attach_loopback_clipboard_session_without_ack(None).await;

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
            let after_err = session
                .push_clipboard_text("after close")
                .await
                .unwrap_err();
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
                attach_loopback_clipboard_session_without_ack(None).await;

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

#[cfg(test)]
mod agent_tests {
    #[test]
    fn enrollment_roundtrips_and_corruption_never_replaces_a_phone_identity() {
        let first = super::agent_identity("");
        let public = first["public_id"].as_str().unwrap();
        assert_eq!(public.len(), 64);
        let secret = first["secret"].as_str().unwrap();
        assert_ne!(secret, public);
        assert_eq!(super::agent_identity(secret)["public_id"], public);
        assert_ne!(super::agent_identity("")["public_id"], public);
        assert!(super::agent_identity("invalid").get("error").is_some());
    }
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn agent_rpc_is_bound_to_the_negotiated_primary_and_correlates_focus() {
        let host = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .alpns(vec![CORE_ALPN.to_vec()])
            .bind()
            .await
            .unwrap();
        let client = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
            .bind()
            .await
            .unwrap();
        for (offered, secondary) in [(false, false), (true, false), (true, true)] {
            let connect = async {
                let conn = client.connect(host.addr(), CORE_ALPN).await.unwrap();
                CoreClientSession::attach(
                    conn,
                    *client.id().as_bytes(),
                    [3; 32],
                    "phone".into(),
                    OsKind::Windows,
                    StreamSpec {
                        secondary_display: secondary,
                        ..Default::default()
                    },
                    None,
                )
                .await
                .unwrap()
            };
            let accept = async {
                let conn = host.accept().await.unwrap().await.unwrap();
                let (mut send, mut recv) = conn.accept_bi().await.unwrap();
                let hello: ClientHello = read_json_frame(&mut recv).await.unwrap();
                assert_eq!(hello.extensions.supports_agent_focus, !secondary);
                let mut capabilities = HostCapabilities::default();
                capabilities.extensions.supports_agent_focus = offered;
                write_json_frame(
                    &mut send,
                    &ServerHello {
                        accepted: true,
                        reject_reason: String::new(),
                        session_id: 7,
                        resumed: false,
                        host_name: "test".into(),
                        host_os: OsKind::Windows,
                        capabilities,
                        negotiated: hello.requested,
                        displays: vec![],
                        active_display_id: String::new(),
                        pre_unlock_attempted: false,
                        pre_unlock_ok: false,
                        deferred_display_pending: false,
                    },
                )
                .await
                .unwrap();
                (conn, send, recv)
            };
            let ((session, _streams), (_conn, mut send, mut recv)) = tokio::join!(connect, accept);
            if !offered || secondary {
                assert!(session
                    .agent_request(json!({"action":"ask"}))
                    .await
                    .is_err());
                assert!(tokio::time::timeout(
                    Duration::from_millis(50),
                    read_json_frame::<_, ControlMessage>(&mut recv)
                )
                .await
                .is_err());
                continue;
            }
            let driver = async {
                let ControlMessage::AgentAction { seq, payload } =
                    read_json_frame(&mut recv).await.unwrap()
                else {
                    panic!()
                };
                assert_eq!(payload["text"], "分析这段内容");
                for reply in [seq + 1, seq] {
                    write_json_frame(
                        &mut send,
                        &ControlMessage::AgentResult {
                            seq: reply,
                            payload: json!({"id":reply,"state":"ready"}),
                            focus: Some(crate::agent::AgentFocusRoi {
                                x: 10,
                                y: 20,
                                w: 200,
                                h: 300,
                                step_label: "检查".into(),
                                requires_confirm: false,
                            }),
                        },
                    )
                    .await
                    .unwrap();
                }
            };
            let (result, _) = tokio::join!(
                session.agent_request(json!({"action":"ask","text":"分析这段内容"})),
                driver
            );
            let result = result.unwrap();
            assert_eq!(result["id"], 1);
            assert_eq!(result["focus"]["step_label"], "检查");
            assert!(session.agent_replies.lock().unwrap().is_empty());
        }
    }
}
