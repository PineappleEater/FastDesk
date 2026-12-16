use crate::wire::VideoCodec;
use bytes::{BufMut, BytesMut};
use fastdesk_proto::{DisplayMode, OsKind, RemoteDisplayInfo};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const MAX_CONTROL_FRAME_BYTES: usize = 256 * 1024;

#[cfg(test)]
mod compatibility_tests {
    use super::*;
    use crate::wire::{parse_media_datagram_with_stats, ParsedMediaDatagram};

    const SERIALIZES_INPUT_SEQ_CAPABILITY: bool = true;

    include!("../tests/fixtures/core_v1.rs");
}

/// Local client hardware video decode capabilities used for automatic, black-screen-free
/// codec/chroma negotiation before sending `ClientHello`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalDecoderCaps {
    pub hevc: bool,
    pub hevc_10bit: bool,
    pub hevc_444: bool,
}

impl Default for LocalDecoderCaps {
    fn default() -> Self {
        Self {
            hevc: true,
            hevc_10bit: false,
            hevc_444: false,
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
    /// Optional explicit remote display identifier (e.g. `\\.\DISPLAY2` or `cg:1`).
    #[serde(default)]
    pub target_display_id: Option<String>,
    /// When `true`, opens an independent auxiliary monitor stream alongside the primary session
    /// (for simultaneous dual-window multi-monitor viewing without disturbing primary audio/VDD).
    #[serde(default)]
    pub secondary_display: bool,
    #[serde(default = "default_true")]
    pub vfr_enabled: bool,
    #[serde(default = "default_fec_group")]
    pub fec_group_size: u8,
}

impl StreamSpec {
    /// Normalize a user-facing codec preference into canonical lowercase tokens:
    /// `"auto"` | `"hevc"` | `"h264"` | `"av1"`.
    pub fn normalize_preferred_codec(raw: &str) -> &'static str {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hevc" | "h265" | "h.265" => "hevc",
            "h264" | "h.264" | "avc" => "h264",
            "av1" => "av1",
            _ => "auto",
        }
    }

    /// Normalize a user-facing chroma/bit-depth preference into canonical tokens:
    /// `"auto"` | `"444_10"` | `"444_8"` | `"420_10"` | `"420_8"`.
    pub fn normalize_chroma_profile(raw: &str) -> &'static str {
        match raw.trim().to_ascii_lowercase().as_str() {
            "444_10" => "444_10",
            "444_8" => "444_8",
            "420_10" => "420_10",
            "420_8" => "420_8",
            _ => "auto",
        }
    }

    /// Clamp XOR-FEC stripe group size: `0` = off, `2..=16` = active stripe size (`1` promoted to `2`).
    pub fn sanitize_fec_group_size(v: u8) -> u8 {
        match v {
            0 => 0,
            1 => 2,
            2..=16 => v,
            _ => 16,
        }
    }

    /// Resolve user encoding rules (`preferred_codec`, `chroma_profile`) plus the fallback
    /// preset 4:4:4 flag into concrete `(VideoCodec, chroma444, ten_bit)` targets BEFORE
    /// clamping to local hardware decoder capabilities.
    pub fn resolve_encoding_profile(
        preferred_codec: &str,
        chroma_profile: &str,
        preset_chroma444: bool,
    ) -> (VideoCodec, bool, bool) {
        let codec = match Self::normalize_preferred_codec(preferred_codec) {
            "h264" => VideoCodec::H264,
            "av1" => VideoCodec::Av1,
            _ => VideoCodec::Hevc,
        };
        let (mut chroma444, mut ten_bit) = match Self::normalize_chroma_profile(chroma_profile) {
            "444_10" => (true, true),
            "444_8" => (true, false),
            "420_10" => (false, true),
            "420_8" => (false, false),
            _ => (preset_chroma444, preset_chroma444),
        };
        if codec == VideoCodec::H264 {
            chroma444 = false;
            ten_bit = false;
        }
        (codec, chroma444, ten_bit)
    }

    /// Clamp requested codec / 10-bit / 4:4:4 profile to what the local client hardware decoder
    /// can actually decode so Intel Macs and Windows PCs without HEVC/4:4:4/AV1 never see a black screen.
    pub fn clamp_to_decoder_caps(&mut self, caps: LocalDecoderCaps) {
        match self.codec {
            VideoCodec::H264 => {
                self.chroma444 = false;
                self.ten_bit = false;
            }
            VideoCodec::Av1 => {
                // Local FastDesk Core hardware decoders currently probe HEVC/H.264;
                // safely clamp AV1 requests down to HEVC (if available) or H.264.
                if caps.hevc {
                    self.codec = VideoCodec::Hevc;
                    if !caps.hevc_444 {
                        self.chroma444 = false;
                    }
                    if !caps.hevc_10bit {
                        self.ten_bit = false;
                    }
                } else {
                    self.codec = VideoCodec::H264;
                    self.chroma444 = false;
                    self.ten_bit = false;
                }
            }
            VideoCodec::Hevc => {
                if !caps.hevc {
                    self.codec = VideoCodec::H264;
                    self.chroma444 = false;
                    self.ten_bit = false;
                    return;
                }
                if !caps.hevc_444 {
                    self.chroma444 = false;
                }
                if !caps.hevc_10bit {
                    self.ten_bit = false;
                }
            }
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_fec_group() -> u8 {
    4
}

impl Default for StreamSpec {
    fn default() -> Self {
        Self {
            width: 2560,
            height: 1600,
            fps: 120,
            bitrate_kbps: 80_000,
            codec: VideoCodec::Hevc,
            chroma444: true,
            ten_bit: true,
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
    pub supports_input_seq: bool,
    #[serde(default)]
    pub supports_clipboard: bool,
}

impl Default for HostCapabilities {
    fn default() -> Self {
        Self {
            extensions: ExtensionCapabilities::default(),
            codecs: vec![VideoCodec::Hevc, VideoCodec::H264],
            supports_444: true,
            supports_10bit: true,
            supports_virtual_display: false,
            supports_privacy_screen: false,
            supports_dynamic_bitrate: true,
            supports_vfr: true,
            supports_input_seq: false,
            supports_clipboard: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopState {
    Normal,
    LockScreen,
    UacSecureDesktop,
    Reattaching,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ClientHello {
    #[serde(default, flatten)]
    pub extensions: ExtensionCapabilities,
    pub protocol_version: u16,
    pub client_name: String,
    pub client_os: OsKind,
    pub timestamp_secs: u64,
    /// Hex-encoded 32-byte HMAC-SHA256 matching `fastdesk_p2p::crypto::compute_tunnel_hmac`.
    pub hmac_hex: String,
    /// Present when hot-switching an active session onto a new QUIC path (<50ms cutover).
    #[serde(default)]
    pub resume_session_id: Option<u64>,
    pub requested: StreamSpec,
    /// Optional E2E-encrypted Windows lock-screen unlock secret supplied on initial connect
    /// so hosts unlock and activate Super Screen before opening the client stream window.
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
    /// Enable or disable an individual host display (e.g. close an unwanted extra monitor or
    /// re-enable a connected inactive monitor without dropping the QUIC session).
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
    /// UU-style end-to-end encrypted Windows Lock Screen / Winlogon passwordless unlock.
    /// Travels strictly over QUIC TLS 1.3 + Workspace HMAC; NEVER logged on client or host.
    UnlockDesktop {
        password: String,
    },
    /// Hint host clipboard watcher to check immediately after a user Ctrl/Cmd+C or Ctrl/Cmd+X.
    ClipboardSyncHint {
        reason: String,
    },

    // Host -> Client
    UnlockResult {
        ok: bool,
        message: String,
    },
    InputAck {
        last_seq: u64,
    },
    // Bidirectional ack after applying a native Core clipboard stream item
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

// ================= Compact Binary Input Stream (Stream 1) =================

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

const INPUT_TAG_MOUSE_ABS: u8 = 1;
const INPUT_TAG_MOUSE_REL: u8 = 2;
const INPUT_TAG_MOUSE_BTN: u8 = 3;
const INPUT_TAG_SCROLL: u8 = 4;
const INPUT_TAG_KEY: u8 = 5;
const INPUT_TAG_COMBO: u8 = 6;
const INPUT_TAG_RESET: u8 = 7;
pub const INPUT_TAG_SEQ_ENVELOPE: u8 = 8;

impl CoreInputEvent {
    pub fn is_discrete(&self) -> bool {
        matches!(
            self,
            Self::Key { .. }
                | Self::MouseButton { .. }
                | Self::SpecialCombo { .. }
                | Self::ResetInput
        )
    }

    pub fn encode_sequenced_into(&self, seq: u64, dst: &mut BytesMut) {
        dst.put_u8(INPUT_TAG_SEQ_ENVELOPE);
        dst.put_u64(seq);
        self.encode_into(dst);
    }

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
            Self::MouseScroll { vertical, horizontal } => {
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
        let (_seq, ev) = Self::read_from_with_first_byte(tag[0], r).await?;
        Ok(ev)
    }

    pub async fn read_from_with_first_byte<R: AsyncRead + Unpin>(
        first_byte: u8,
        r: &mut R,
    ) -> Result<(Option<u64>, Self), String> {
        let (seq, tag) = if first_byte == INPUT_TAG_SEQ_ENVELOPE {
            let mut sb = [0u8; 8];
            r.read_exact(&mut sb).await.map_err(|e| e.to_string())?;
            let mut inner_tag = [0u8; 1];
            r.read_exact(&mut inner_tag)
                .await
                .map_err(|e| e.to_string())?;
            (Some(u64::from_be_bytes(sb)), inner_tag[0])
        } else {
            (None, first_byte)
        };
        let ev = match tag {
            INPUT_TAG_MOUSE_ABS => {
                let mut b = [0u8; 8];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Self::MouseMoveAbs {
                    x: i16::from_be_bytes([b[0], b[1]]),
                    y: i16::from_be_bytes([b[2], b[3]]),
                    ref_w: u16::from_be_bytes([b[4], b[5]]),
                    ref_h: u16::from_be_bytes([b[6], b[7]]),
                }
            }
            INPUT_TAG_MOUSE_REL => {
                let mut b = [0u8; 4];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Self::MouseMoveRel {
                    dx: i16::from_be_bytes([b[0], b[1]]),
                    dy: i16::from_be_bytes([b[2], b[3]]),
                }
            }
            INPUT_TAG_MOUSE_BTN => {
                let mut b = [0u8; 2];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Self::MouseButton {
                    button: b[0],
                    down: b[1] != 0,
                }
            }
            INPUT_TAG_SCROLL => {
                let mut b = [0u8; 4];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Self::MouseScroll {
                    vertical: i16::from_be_bytes([b[0], b[1]]),
                    horizontal: i16::from_be_bytes([b[2], b[3]]),
                }
            }
            INPUT_TAG_KEY => {
                let mut b = [0u8; 6];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Self::Key {
                    vk: u16::from_be_bytes([b[0], b[1]]),
                    scancode: u16::from_be_bytes([b[2], b[3]]),
                    down: b[4] != 0,
                    mods: b[5],
                }
            }
            INPUT_TAG_COMBO => {
                let mut b = [0u8; 1];
                r.read_exact(&mut b).await.map_err(|e| e.to_string())?;
                Self::SpecialCombo { combo_id: b[0] }
            }
            INPUT_TAG_RESET => Self::ResetInput,
            other => return Err(format!("unknown CoreInputEvent tag {other}")),
        };
        Ok((seq, ev))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[tokio::test]
    async fn binary_input_events_roundtrip_exact() {
        let events = [
            CoreInputEvent::MouseMoveAbs {
                x: 1280,
                y: 800,
                ref_w: 2560,
                ref_h: 1600,
            },
            CoreInputEvent::MouseMoveRel { dx: -15, dy: 24 },
            CoreInputEvent::MouseButton {
                button: 1,
                down: true,
            },
            CoreInputEvent::MouseScroll {
                vertical: -120,
                horizontal: 60,
            },
            CoreInputEvent::Key {
                vk: 0x43,
                scancode: 0x2E,
                down: true,
                mods: 0x02,
            },
            CoreInputEvent::SpecialCombo { combo_id: 0 },
            CoreInputEvent::ResetInput,
        ];
        let mut buf = BytesMut::new();
        for ev in &events {
            ev.encode_into(&mut buf);
        }
        let mut cur = Cursor::new(buf.freeze());
        for expected in &events {
            let decoded = CoreInputEvent::read_from(&mut cur).await.unwrap();
            assert_eq!(&decoded, expected);
        }

        // Sequenced envelope roundtrip alongside legacy events
        let mut sbuf = BytesMut::new();
        events[4].encode_sequenced_into(101, &mut sbuf);
        events[0].encode_into(&mut sbuf);
        let mut scur = Cursor::new(sbuf.freeze());
        let mut tag = [0u8; 1];
        tokio::io::AsyncReadExt::read_exact(&mut scur, &mut tag).await.unwrap();
        let (seq1, ev1) = CoreInputEvent::read_from_with_first_byte(tag[0], &mut scur)
            .await
            .unwrap();
        assert_eq!(seq1, Some(101));
        assert_eq!(ev1, events[4]);
        tokio::io::AsyncReadExt::read_exact(&mut scur, &mut tag).await.unwrap();
        let (seq2, ev2) = CoreInputEvent::read_from_with_first_byte(tag[0], &mut scur)
            .await
            .unwrap();
        assert_eq!(seq2, None);
        assert_eq!(ev2, events[0]);
    }

    #[test]
    fn decoder_capability_clamping_prevents_unsupported_profiles() {
        // Apple Silicon Mac: full HEVC 10-bit 4:4:4 preserved
        let mut s_arm = StreamSpec::default();
        s_arm.clamp_to_decoder_caps(LocalDecoderCaps {
            hevc: true,
            hevc_10bit: true,
            hevc_444: true,
        });
        assert_eq!(s_arm.codec, VideoCodec::Hevc);
        assert!(s_arm.ten_bit);
        assert!(s_arm.chroma444);

        // Windows / Intel Mac with HEVC 4:2:0 decoder (no 4:4:4): drops 4:4:4 cleanly, keeps HEVC 10-bit
        let mut s_win = StreamSpec::default();
        s_win.clamp_to_decoder_caps(LocalDecoderCaps {
            hevc: true,
            hevc_10bit: true,
            hevc_444: false,
        });
        assert_eq!(s_win.codec, VideoCodec::Hevc);
        assert!(s_win.ten_bit);
        assert!(!s_win.chroma444);

        // Windows PC without HEVC Video Extensions: cleanly negotiates H.264 8-bit 4:2:0
        let mut s_h264 = StreamSpec::default();
        s_h264.clamp_to_decoder_caps(LocalDecoderCaps {
            hevc: false,
            hevc_10bit: false,
            hevc_444: false,
        });
        assert_eq!(s_h264.codec, VideoCodec::H264);
        assert!(!s_h264.ten_bit);
        assert!(!s_h264.chroma444);
    }

    #[test]
    fn encoding_profile_resolution_and_clamping_respects_user_rules_safely() {
        let caps_full = LocalDecoderCaps {
            hevc: true,
            hevc_10bit: true,
            hevc_444: true,
        };
        let caps_420_only = LocalDecoderCaps {
            hevc: true,
            hevc_10bit: true,
            hevc_444: false,
        };
        let caps_h264_only = LocalDecoderCaps {
            hevc: false,
            hevc_10bit: false,
            hevc_444: false,
        };

        // Explicit H.264 stays H.264 8-bit 4:2:0 even on full HEVC 4:4:4 hardware
        let (codec, c444, t10) = StreamSpec::resolve_encoding_profile("h264", "444_10", true);
        let mut s = StreamSpec {
            codec,
            chroma444: c444,
            ten_bit: t10,
            ..Default::default()
        };
        s.clamp_to_decoder_caps(caps_full);
        assert_eq!(s.codec, VideoCodec::H264);
        assert!(!s.chroma444);
        assert!(!s.ten_bit);

        // Explicit HEVC 4:4:4 8-bit preserved on full hardware, drops 4:4:4 on 4:2:0 hardware
        let (codec, c444, t10) = StreamSpec::resolve_encoding_profile("hevc", "444_8", false);
        assert_eq!((codec, c444, t10), (VideoCodec::Hevc, true, false));
        let mut s_full = StreamSpec {
            codec,
            chroma444: c444,
            ten_bit: t10,
            ..Default::default()
        };
        s_full.clamp_to_decoder_caps(caps_full);
        assert_eq!((s_full.codec, s_full.chroma444, s_full.ten_bit), (VideoCodec::Hevc, true, false));
        let mut s_win = StreamSpec {
            codec,
            chroma444: c444,
            ten_bit: t10,
            ..Default::default()
        };
        s_win.clamp_to_decoder_caps(caps_420_only);
        assert_eq!((s_win.codec, s_win.chroma444, s_win.ten_bit), (VideoCodec::Hevc, false, false));

        // Explicit 4:2:0 10-bit overrides TrueColorOffice preset
        let (codec, c444, t10) = StreamSpec::resolve_encoding_profile("auto", "420_10", true);
        assert_eq!((codec, c444, t10), (VideoCodec::Hevc, false, true));

        // Explicit 4:2:0 8-bit overrides TrueColorOffice preset
        let (codec, c444, t10) = StreamSpec::resolve_encoding_profile("auto", "420_8", true);
        assert_eq!((codec, c444, t10), (VideoCodec::Hevc, false, false));

        // AV1 maps to VideoCodec::Av1 then safely clamps to HEVC or H.264 per local decoder caps
        let (codec, c444, t10) = StreamSpec::resolve_encoding_profile("av1", "444_10", true);
        assert_eq!(codec, VideoCodec::Av1);
        let mut s_av1_hevc = StreamSpec {
            codec,
            chroma444: c444,
            ten_bit: t10,
            ..Default::default()
        };
        s_av1_hevc.clamp_to_decoder_caps(caps_420_only);
        assert_eq!((s_av1_hevc.codec, s_av1_hevc.chroma444, s_av1_hevc.ten_bit), (VideoCodec::Hevc, false, true));

        let mut s_av1_h264 = StreamSpec {
            codec,
            chroma444: c444,
            ten_bit: t10,
            ..Default::default()
        };
        s_av1_h264.clamp_to_decoder_caps(caps_h264_only);
        assert_eq!((s_av1_h264.codec, s_av1_h264.chroma444, s_av1_h264.ten_bit), (VideoCodec::H264, false, false));

        // FEC sanitization preserves 0, 2, 4, 8 and clamps extremes
        assert_eq!(StreamSpec::sanitize_fec_group_size(0), 0);
        assert_eq!(StreamSpec::sanitize_fec_group_size(1), 2);
        assert_eq!(StreamSpec::sanitize_fec_group_size(2), 2);
        assert_eq!(StreamSpec::sanitize_fec_group_size(4), 4);
        assert_eq!(StreamSpec::sanitize_fec_group_size(8), 8);
        assert_eq!(StreamSpec::sanitize_fec_group_size(99), 16);
    }

    #[test]
    fn hello_unlock_fields_are_backwards_compatible_and_redacted() {
        let hello = ClientHello {
            extensions: Default::default(),
            protocol_version: 1,
            client_name: "MacBook".into(),
            client_os: OsKind::MacOS,
            timestamp_secs: 1_700_000_000,
            hmac_hex: "00".repeat(32),
            resume_session_id: None,
            requested: StreamSpec::default(),
            unlock_password: Some("super-secret-pin-1234".into()),
        };
        let dbg = format!("{hello:?}");
        assert!(dbg.contains("[REDACTED]"));
        assert!(!dbg.contains("super-secret-pin-1234"));

        // Older v0.2.10 ClientHello JSON without unlock_password deserializes cleanly.
        let legacy_client_json = serde_json::json!({
            "protocol_version": 1,
            "client_name": "MacBook",
            "client_os": "macos",
            "timestamp_secs": 1_700_000_000u64,
            "hmac_hex": "aa",
            "requested": StreamSpec::default(),
        });
        let legacy_client: ClientHello = serde_json::from_value(legacy_client_json).unwrap();
        assert_eq!(legacy_client.unlock_password, None);

        // Older v0.2.10 ServerHello JSON without pre_unlock_* / deferred_display_pending deserializes cleanly.
        let legacy_server_json = serde_json::json!({
            "accepted": true,
            "session_id": 7u64,
            "resumed": false,
            "host_name": "WinPC",
            "host_os": "windows",
            "capabilities": HostCapabilities::default(),
            "negotiated": StreamSpec::default(),
        });
        let legacy_server: ServerHello = serde_json::from_value(legacy_server_json).unwrap();
        assert!(!legacy_server.pre_unlock_attempted);
        assert!(!legacy_server.pre_unlock_ok);
        assert!(!legacy_server.deferred_display_pending);
    }
}
