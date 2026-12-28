//! Mobile real-time Moonlight video streaming & input engine.
//!
//! Bridges `moonlight-common-c` (`csrc/ml_bridge.c`) + pure-Rust pairing/launch (`ml_client.rs`)
//! to native hardware decoders:
//! - iOS (`AVSampleBufferDisplayLayer`): `WIRE_HVCC_AVCC = 0` via push C callback (or poll)
//! - Android (`MediaCodec`): `WIRE_ANNEX_B = 1` via bounded binary condvar frame queue

mod video_health;
use video_health::VideoHealth;

#[cfg(feature = "moonlight-fallback")]
use crate::audio_stream::{is_moonlight_stereo_opus, MAX_MOONLIGHT_OPUS_BYTES};
use crate::audio_stream::{AudioQueue, AudioState};
use crate::core_client::AudioPacket;
#[cfg(feature = "moonlight-fallback")]
use crate::ml_client::{
    ensure_paired_via_sidecar, launch_desktop_session, rewrite_rtsp_url_for_loopback,
    MobileClientIdentity,
};
#[cfg(feature = "moonlight-fallback")]
use crate::shared_runtime;
use crate::touch::MoonlightInputEvent;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
#[cfg(feature = "moonlight-fallback")]
use std::ffi::{c_char, c_int, CStr, CString};
use std::ffi::c_void;
#[cfg(feature = "moonlight-fallback")]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Condvar, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

mod network_stats;
use network_stats::NetworkStats;

pub const WIRE_HVCC_AVCC: u8 = 0;
pub const WIRE_ANNEX_B: u8 = 1;

pub const FRAME_FLAG_CONFIG: u8 = 0x01;
pub const FRAME_FLAG_IDR: u8 = 0x02;
pub const FRAME_FLAG_HEVC: u8 = 0x04;

const BACKEND_NONE: u8 = 0;
#[cfg(feature = "moonlight-fallback")]
const BACKEND_MOONLIGHT: u8 = 1;
const BACKEND_CORE: u8 = 2;

#[cfg(feature = "moonlight-fallback")]
const VIDEO_FORMAT_MASK_H265: i32 = 0x0F00;
#[cfg(feature = "moonlight-fallback")]
const VIDEO_FORMAT_H265_REXT10_444: i32 = 0x0800;
#[cfg(feature = "moonlight-fallback")]
const VIDEO_FORMAT_H265_REXT8_444: i32 = 0x0400;
#[cfg(feature = "moonlight-fallback")]
const VIDEO_FORMAT_H265_MAIN10: i32 = 0x0200;
#[cfg(feature = "moonlight-fallback")]
const VIDEO_FORMAT_H265: i32 = 0x0100;
#[cfg(feature = "moonlight-fallback")]
const VIDEO_FORMAT_H264_HIGH8_444: i32 = 0x0004;

#[cfg(feature = "moonlight-fallback")]
const FRAME_TYPE_IDR: i32 = 0x01;
#[cfg(feature = "moonlight-fallback")]
const DR_OK: c_int = 0;
#[cfg(feature = "moonlight-fallback")]
const DR_NEED_IDR: c_int = -1;

#[cfg(feature = "moonlight-fallback")]
const EV_STAGE_STARTING: c_int = 1;
#[cfg(feature = "moonlight-fallback")]
const EV_STAGE_FAILED: c_int = 2;
#[cfg(feature = "moonlight-fallback")]
const EV_CONNECTED: c_int = 3;
#[cfg(feature = "moonlight-fallback")]
const EV_TERMINATED: c_int = 4;
#[cfg(feature = "moonlight-fallback")]
const EV_CONN_STATUS: c_int = 5;

const MAX_QUEUED_FRAMES: usize = 16;

/// C video frame push callback (used by iOS `AVSampleBufferDisplayLayer`).
pub type FdVideoFrameCallback = extern "C" fn(
    user_data: *mut c_void,
    data_ptr: *const u8,
    data_len: usize,
    pts_us: u64,
    flags: u8,
    width: u32,
    height: u32,
);

#[cfg(feature = "moonlight-fallback")]
#[repr(C)]
struct FdMobMlParams {
    address: *const c_char,
    app_version: *const c_char,
    gfe_version: *const c_char,
    rtsp_session_url: *const c_char,
    codec_mask: u32,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    chroma444: u8,
    rikey: [u8; 16],
    rikey_id: u32,
    session_gen: u64,
}

#[cfg(feature = "moonlight-fallback")]
extern "C" {
    fn fd_mob_ml_start(params: *const FdMobMlParams) -> c_int;
    fn fd_mob_ml_interrupt();
    fn fd_mob_ml_stop();
    fn fd_mob_ml_request_idr();
    fn fd_mob_ml_get_rtt(rtt_ms: *mut u32, rtt_var_ms: *mut u32) -> c_int;
    fn fd_mob_ml_send_mouse_rel(dx: i16, dy: i16) -> c_int;
    fn fd_mob_ml_send_mouse_abs(x: i16, y: i16, ref_w: i16, ref_h: i16) -> c_int;
    fn fd_mob_ml_send_mouse_btn(action: u8, button: u8) -> c_int;
    fn fd_mob_ml_send_scroll(delta_v: i16, delta_h: i16) -> c_int;
    fn fd_mob_ml_send_key(vk: i16, down: u8, modifiers: u8) -> c_int;
    fn fd_mob_ml_launch_query_params() -> *const c_char;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamStartRequest {
    #[serde(default = "default_host_ip")]
    pub host_ip: String,
    pub media_http_port: u16,
    #[serde(default)]
    pub media_https_port: u16,
    #[serde(default)]
    pub rtsp_port: u16,
    #[serde(default)]
    pub sidecar_base_url: String,
    #[serde(default)]
    pub trust_token: String,
    #[serde(default = "default_device_name")]
    pub device_name: String,
    #[serde(default)]
    pub storage_dir: Option<String>,
    #[serde(default = "default_width")]
    pub width: u32,
    #[serde(default = "default_height")]
    pub height: u32,
    #[serde(default = "default_fps")]
    pub fps: u32,
    #[serde(default = "default_bitrate")]
    pub bitrate_kbps: u32,
    #[serde(default = "default_true")]
    pub chroma444: bool,
    #[serde(default = "default_true")]
    pub virtual_display: bool,
    #[serde(default)]
    pub wire_format: u8,
}

fn default_host_ip() -> String {
    "127.0.0.1".into()
}
fn default_device_name() -> String {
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
    35000
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamStatusSnapshot {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connection_events: Vec<ConnectionEvent>,
    pub running: bool,
    pub connected: bool,
    pub stage: String,
    pub status_text: String,
    pub last_error: Option<String>,
    pub codec: String,
    pub is_hevc: bool,
    pub width: u32,
    pub height: u32,
    pub target_fps: u32,
    pub live_fps: f32,
    pub bitrate_mbps: f32,
    pub rtt_ms: u32,
    #[serde(default)]
    pub rtt_source: String,
    #[serde(default)]
    pub path_rtt_ms: Option<u32>,
    #[serde(default)]
    pub ping_rtt_ms: Option<u32>,
    pub frames_received: u64,
    pub idr_frames: u64,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub link_mode: String,
    #[serde(default)]
    pub display_mode: String,
    #[serde(default)]
    pub active_display_id: String,
    #[serde(default)]
    pub desktop_state: String,
    #[serde(default)]
    pub core_fallback_recommended: bool,
    /// The host turned this device away. Reconnecting would not help.
    #[serde(default)]
    pub host_refused: bool,
    /// Another device controls the host now. This is its name, which may be empty.
    #[serde(default)]
    pub taken_over_by: Option<String>,
    /// Something was copied on the computer and can be taken for this device.
    #[serde(default)]
    pub clipboard_waiting: bool,
    /// Core video ingress only. Decoder presentation is outside this layer.
    #[serde(default)]
    pub video_health: String,
    #[serde(default)]
    pub last_video_frame_age_ms: Option<u64>,
    #[serde(default)]
    pub line: crate::lines::LineStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedVideoFrame {
    pub flags: u8,
    pub width: u32,
    pub height: u32,
    pub pts_us: u64,
    pub payload: Vec<u8>,
}

impl EncodedVideoFrame {
    /// Binary packet layout for zero-overhead JNI / polling transport:
    /// `[u8 flags][u32 BE width][u32 BE height][u64 BE pts_us][payload...]`
    pub fn to_wire_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(17 + self.payload.len());
        out.push(self.flags);
        out.extend_from_slice(&self.width.to_be_bytes());
        out.extend_from_slice(&self.height.to_be_bytes());
        out.extend_from_slice(&self.pts_us.to_be_bytes());
        out.extend_from_slice(&self.payload);
        out
    }
}

struct RegisteredCallback {
    cb: FdVideoFrameCallback,
    user_data: usize,
}

struct FrameQueueState {
    session_gen: u64,
    frames: VecDeque<EncodedVideoFrame>,
    closed: bool,
}

pub(crate) struct VideoParserState {
    video_format: i32,
    is_hevc: bool,
    width: u32,
    height: u32,
    vps: Vec<Vec<u8>>,
    sps: Vec<Vec<u8>>,
    pps: Vec<Vec<u8>>,
    last_config_blob: Vec<u8>,
    config_emitted: bool,
    stat_win_start: Instant,
    stat_frames: u32,
    stat_bytes: u64,
}

impl Default for VideoParserState {
    fn default() -> Self {
        Self {
            video_format: 0,
            is_hevc: true,
            width: 0,
            height: 0,
            vps: Vec::new(),
            sps: Vec::new(),
            pps: Vec::new(),
            last_config_blob: Vec::new(),
            config_emitted: false,
            stat_win_start: Instant::now(),
            stat_frames: 0,
            stat_bytes: 0,
        }
    }
}

// Native views sample status asynchronously. Keep the sparse startup edges
// together so that a complete handshake between two polls is still visible.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionEvent {
    ms: u64,
    kind: String,
    detail: String,
}

struct ConnectionTrace {
    start: Instant,
    events: Vec<ConnectionEvent>,
}

impl ConnectionTrace {
    fn new(kind: &str) -> Self {
        let mut trace = Self {
            start: Instant::now(),
            events: Vec::new(),
        };
        trace.mark(kind, "");
        trace
    }

    fn mark(&mut self, kind: &str, detail: &str) {
        if self.events.len() >= 16 || self.events.last().is_some_and(|event| event.kind == kind) {
            return;
        }
        self.events.push(ConnectionEvent {
            ms: self.start.elapsed().as_millis() as u64,
            kind: kind.into(),
            detail: detail.into(),
        });
    }
}

pub(crate) fn mark_core_handshake(generation: u64, kind: &str) {
    let eng = engine();
    let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
    if eng.session_gen.load(Ordering::SeqCst) == generation
        && eng.active_backend.load(Ordering::SeqCst) == BACKEND_CORE
        && st.stage == "connecting"
    {
        st.trace.mark(kind, "");
    }
}

struct StatusState {
    trace: ConnectionTrace,
    stage: String,
    status_text: String,
    last_error: Option<String>,
    codec: String,
    is_hevc: bool,
    width: u32,
    height: u32,
    target_fps: u32,
    live_fps: f32,
    bitrate_mbps: f32,
    network: NetworkStats,
    frames_received: u64,
    idr_frames: u64,
    engine: String,
    display_mode: String,
    active_display_id: String,
    desktop_state: String,
    core_fallback_recommended: bool,
    host_refused: bool,
    taken_over_by: Option<String>,
    video: Option<VideoHealth>,
}

impl StatusState {
    fn active_video(&self, running: bool, connected: bool, backend: u8) -> Option<&VideoHealth> {
        self.video
            .as_ref()
            .filter(|_| running && connected && backend == BACKEND_CORE)
    }
}

impl Default for StatusState {
    fn default() -> Self {
        Self {
            trace: ConnectionTrace::new("idle"),
            stage: "idle".into(),
            status_text: "待连接".into(),
            last_error: None,
            codec: "HEVC 10-bit 4:4:4".into(),
            is_hevc: true,
            width: 0,
            height: 0,
            target_fps: 60,
            live_fps: 0.0,
            bitrate_mbps: 0.0,
            network: NetworkStats::default(),
            frames_received: 0,
            idr_frames: 0,
            engine: String::new(),
            display_mode: String::new(),
            active_display_id: String::new(),
            desktop_state: "normal".into(),
            core_fallback_recommended: false,
            host_refused: false,
            taken_over_by: None,
            video: None,
        }
    }
}

struct StreamEngine {
    session_gen: AtomicU64,
    active_backend: AtomicU8,
    running: AtomicBool,
    connected: AtomicBool,
    wire_format: AtomicU8,
    #[cfg(feature = "moonlight-fallback")]
    lifecycle_lock: Mutex<bool>, // holds `li_active`
    status: Mutex<StatusState>,
    parser: Mutex<VideoParserState>,
    callback: RwLock<Option<RegisteredCallback>>,
    queue_lock: Mutex<FrameQueueState>,
    queue_cv: Condvar,
    audio: AudioQueue,
}

impl StreamEngine {
    fn new() -> Self {
        Self {
            session_gen: AtomicU64::new(0),
            active_backend: AtomicU8::new(BACKEND_NONE),
            running: AtomicBool::new(false),
            connected: AtomicBool::new(false),
            wire_format: AtomicU8::new(WIRE_HVCC_AVCC),
            #[cfg(feature = "moonlight-fallback")]
            lifecycle_lock: Mutex::new(false),
            status: Mutex::new(StatusState::default()),
            parser: Mutex::new(VideoParserState::default()),
            callback: RwLock::new(None),
            queue_lock: Mutex::new(FrameQueueState {
                session_gen: 0,
                frames: VecDeque::with_capacity(MAX_QUEUED_FRAMES),
                closed: false,
            }),
            queue_cv: Condvar::new(),
            audio: AudioQueue::default(),
        }
    }

    fn set_stage(&self, stage: &str, text: &str, err: Option<String>) {
        let mut st = self.status.lock().unwrap_or_else(|e| e.into_inner());
        match stage {
            "launching" => st.trace.mark("legacy_verified", ""),
            "connecting" => st.trace.mark("legacy_decode", "RTSP"),
            "streaming" => st.trace.mark("wait_video", ""),
            _ => {}
        }
        st.stage = stage.to_string();
        st.status_text = text.to_string();
        if let Some(e) = err {
            st.last_error = Some(e);
        } else if stage != "error" {
            st.last_error = None;
        }
    }

    fn reset_queue(&self, session_gen: u64, mark_closed: bool) {
        let mut q = self.queue_lock.lock().unwrap_or_else(|e| e.into_inner());
        if session_gen < q.session_gen {
            return;
        }
        q.session_gen = session_gen;
        q.frames.clear();
        q.closed = mark_closed;
        self.queue_cv.notify_all();
    }

    fn deliver_frame(&self, expected_gen: u64, frame: EncodedVideoFrame) {
        if self.session_gen.load(Ordering::SeqCst) != expected_gen {
            return;
        }
        {
            let guard = self.callback.read().unwrap_or_else(|e| e.into_inner());
            if let Some(reg) = guard.as_ref() {
                if self.session_gen.load(Ordering::SeqCst) != expected_gen {
                    return;
                }
                (reg.cb)(
                    reg.user_data as *mut c_void,
                    frame.payload.as_ptr(),
                    frame.payload.len(),
                    frame.pts_us,
                    frame.flags,
                    frame.width,
                    frame.height,
                );
                return;
            }
        }

        let mut q = self.queue_lock.lock().unwrap_or_else(|e| e.into_inner());
        if q.closed || q.session_gen != expected_gen {
            return;
        }
        // A new random-access picture supersedes old decoder work. Keep the
        // newest configuration even if it was queued immediately before it.
        if frame.flags & FRAME_FLAG_IDR != 0 && frame.flags & FRAME_FLAG_CONFIG == 0 {
            let latest = q.frames.iter().rposition(|f| f.flags & FRAME_FLAG_CONFIG != 0)
                .and_then(|at| q.frames.remove(at));
            q.frames.clear();
            q.frames.extend(latest);
        }
        if q.frames.len() >= MAX_QUEUED_FRAMES {
            // Preserve config and IDR frames; drop oldest non-config P-frame under backpressure
            if let Some(pos) = q
                .frames
                .iter()
                .position(|f| (f.flags & (FRAME_FLAG_CONFIG | FRAME_FLAG_IDR)) == 0)
            {
                q.frames.remove(pos);
            } else if (frame.flags & FRAME_FLAG_CONFIG) == 0 {
                if let Some(pos) = q
                    .frames
                    .iter()
                    .position(|f| (f.flags & FRAME_FLAG_CONFIG) == 0)
                {
                    q.frames.remove(pos);
                }
            }
        }
        q.frames.push_back(frame);
        self.queue_cv.notify_one();
    }

    fn poll_frame_for_session(
        &self,
        expected_gen: u64,
        timeout_ms: u64,
    ) -> Option<EncodedVideoFrame> {
        let mut guard = self.queue_lock.lock().unwrap_or_else(|e| e.into_inner());
        let matches = |s: &FrameQueueState| expected_gen == 0 || s.session_gen == expected_gen;
        if !matches(&guard) || guard.closed {
            return None;
        }
        if let Some(f) = guard.frames.pop_front() {
            return Some(f);
        }
        if timeout_ms == 0 {
            return None;
        }
        let (mut g, _) = self
            .queue_cv
            .wait_timeout_while(guard, Duration::from_millis(timeout_ms), |s| {
                matches(s) && s.frames.is_empty() && !s.closed
            })
            .unwrap_or_else(|e| e.into_inner());
        if !matches(&g) || g.closed {
            return None;
        }
        g.frames.pop_front()
    }
}

fn engine() -> &'static StreamEngine {
    static ENGINE: OnceLock<StreamEngine> = OnceLock::new();
    ENGINE.get_or_init(StreamEngine::new)
}

#[cfg(feature = "moonlight-fallback")]
fn codec_label_from_format(video_format: i32) -> &'static str {
    match video_format {
        VIDEO_FORMAT_H265_REXT10_444 => "HEVC 10-bit 4:4:4",
        VIDEO_FORMAT_H265_REXT8_444 => "HEVC 8-bit 4:4:4",
        VIDEO_FORMAT_H265_MAIN10 => "HEVC 10-bit 4:2:0",
        VIDEO_FORMAT_H265 => "HEVC 8-bit 4:2:0",
        VIDEO_FORMAT_H264_HIGH8_444 => "H.264 4:4:4",
        _ => "H.264",
    }
}

/* =========================================================================
 * Annex-B NAL Splitting & Wire Formatting (Pure Rust, Unit-Tested)
 * ========================================================================= */

fn find_start_code(buf: &[u8], from: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i + 3 <= buf.len() {
        if buf[i] == 0 && buf[i + 1] == 0 {
            if buf[i + 2] == 1 {
                return Some((i, 3));
            }
            if i + 4 <= buf.len() && buf[i + 2] == 0 && buf[i + 3] == 1 {
                return Some((i, 4));
            }
        }
        i += 1;
    }
    None
}

pub fn split_annexb_nals(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let Some((mut pos, mut sc_len)) = find_start_code(data, 0) else {
        if !data.is_empty() {
            out.push(data);
        }
        return out;
    };
    while pos < data.len() {
        let start = pos + sc_len;
        match find_start_code(data, start) {
            Some((next_pos, next_sc)) => {
                if next_pos > start {
                    out.push(&data[start..next_pos]);
                }
                pos = next_pos;
                sc_len = next_sc;
            }
            None => {
                if start < data.len() {
                    out.push(&data[start..]);
                }
                break;
            }
        }
    }
    out
}

fn push_unique(list: &mut Vec<Vec<u8>>, nal: &[u8]) {
    if !nal.is_empty() && !list.iter().any(|existing| existing.as_slice() == nal) {
        list.push(nal.to_vec());
    }
}

/// Encodes parameter sets for the selected target wire format:
/// - `WIRE_HVCC_AVCC`: `[u32 BE count][u32 BE len_0][nal_0]...`
/// - `WIRE_ANNEX_B`:   `[00 00 00 01][nal_0][00 00 00 01][nal_1]...`
pub fn encode_parameter_sets(ps_list: &[&[u8]], wire_format: u8) -> Vec<u8> {
    if wire_format == WIRE_ANNEX_B {
        let cap: usize = ps_list.iter().map(|s| 4 + s.len()).sum();
        let mut out = Vec::with_capacity(cap);
        for nal in ps_list {
            out.extend_from_slice(&[0x00, 0x00, 0x00, 0x01]);
            out.extend_from_slice(nal);
        }
        out
    } else {
        let cap: usize = 4 + ps_list.iter().map(|s| 4 + s.len()).sum::<usize>();
        let mut out = Vec::with_capacity(cap);
        out.extend_from_slice(&(ps_list.len() as u32).to_be_bytes());
        for nal in ps_list {
            out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
            out.extend_from_slice(nal);
        }
        out
    }
}

/// Encodes slice NALs for the selected target wire format:
/// - `WIRE_HVCC_AVCC`: `[u32 BE len_0][nal_0][u32 BE len_1][nal_1]...` (HVCC/AVCC ready for CMBlockBuffer)
/// - `WIRE_ANNEX_B`:   `[00 00 00 01][nal_0][00 00 00 01][nal_1]...` (ready for MediaCodec)
pub fn encode_access_unit(nals: &[&[u8]], wire_format: u8) -> Vec<u8> {
    let cap: usize = nals.iter().map(|s| 4 + s.len()).sum();
    let mut out = Vec::with_capacity(cap);
    for nal in nals {
        if wire_format == WIRE_ANNEX_B {
            out.extend_from_slice(&[0x00, 0x00, 0x00, 0x01]);
        } else {
            out.extend_from_slice(&(nal.len() as u32).to_be_bytes());
        }
        out.extend_from_slice(nal);
    }
    out
}

/// Stateless helper converting a single Annex-B access unit into `(optional_config_blob, optional_slice_blob)`
/// formatted for either iOS (`WIRE_HVCC_AVCC`) or Android (`WIRE_ANNEX_B`).
pub fn annexb_to_avcc_or_hvcc(
    data: &[u8],
    is_hevc: bool,
    wire_format: u8,
) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let mut parser = VideoParserState {
        is_hevc,
        ..Default::default()
    };
    match process_decode_unit_inner(&mut parser, data, true, 0, wire_format) {
        Ok((cfg, slice)) => (cfg.map(|f| f.payload), slice.map(|f| f.payload)),
        Err(()) => {
            // Parameter-set-less slice fallback: still convert the NALs directly
            let nals = split_annexb_nals(data);
            if nals.is_empty() {
                (None, None)
            } else {
                (None, Some(encode_access_unit(&nals, wire_format)))
            }
        }
    }
}

/// Processes a contiguous Annex-B decode unit into optional config frame + access unit frame.
/// Returns `Ok((optional_config_frame, optional_slice_frame))` or `Err(())` to signal `DR_NEED_IDR`.
impl VideoParserState {
    // An auxiliary stream must never reuse the primary decoder's codec state.
    pub(crate) fn for_monitor(width: u32, height: u32, is_hevc: bool) -> Self {
        Self { width, height, is_hevc, ..Self::default() }
    }
}

pub(crate) fn process_decode_unit_inner(
    parser: &mut VideoParserState,
    data: &[u8],
    is_idr: bool,
    pts_us: u64,
    wire_format: u8,
) -> Result<(Option<EncodedVideoFrame>, Option<EncodedVideoFrame>), ()> {
    let nals = split_annexb_nals(data);
    if nals.is_empty() {
        return Ok((None, None));
    }

    let incoming_has_ps = nals.iter().any(|nal| {
        if nal.is_empty() {
            return false;
        }
        if parser.is_hevc {
            matches!((nal[0] >> 1) & 0x3F, 32 | 33 | 34)
        } else {
            matches!(nal[0] & 0x1F, 7 | 8)
        }
    });
    if is_idr && incoming_has_ps {
        parser.vps.clear();
        parser.sps.clear();
        parser.pps.clear();
    }

    let mut slice_nals: Vec<&[u8]> = Vec::with_capacity(nals.len());
    for nal in nals {
        if nal.is_empty() {
            continue;
        }
        if parser.is_hevc {
            let nal_type = (nal[0] >> 1) & 0x3F;
            match nal_type {
                32 => push_unique(&mut parser.vps, nal),
                33 => push_unique(&mut parser.sps, nal),
                34 => push_unique(&mut parser.pps, nal),
                35 => {} // Access Unit Delimiter (skip)
                _ => slice_nals.push(nal),
            }
        } else {
            let nal_type = nal[0] & 0x1F;
            match nal_type {
                7 => push_unique(&mut parser.sps, nal),
                8 => push_unique(&mut parser.pps, nal),
                9 => {} // Access Unit Delimiter (skip)
                _ => slice_nals.push(nal),
            }
        }
    }

    let has_ps = if parser.is_hevc {
        !parser.vps.is_empty() && !parser.sps.is_empty() && !parser.pps.is_empty()
    } else {
        !parser.sps.is_empty() && !parser.pps.is_empty()
    };

    let codec_flag = if parser.is_hevc { FRAME_FLAG_HEVC } else { 0 };
    let mut config_frame = None;

    if has_ps && (incoming_has_ps || !parser.config_emitted) {
        let mut ps_refs: Vec<&[u8]> = Vec::new();
        if parser.is_hevc {
            ps_refs.extend(parser.vps.iter().map(|v| v.as_slice()));
        }
        ps_refs.extend(parser.sps.iter().map(|v| v.as_slice()));
        ps_refs.extend(parser.pps.iter().map(|v| v.as_slice()));
        let blob = encode_parameter_sets(&ps_refs, wire_format);
        if !parser.config_emitted || blob != parser.last_config_blob {
            parser.last_config_blob = blob.clone();
            parser.config_emitted = true;
            config_frame = Some(EncodedVideoFrame {
                flags: FRAME_FLAG_CONFIG | FRAME_FLAG_IDR | codec_flag,
                width: parser.width,
                height: parser.height,
                pts_us,
                payload: blob,
            });
        }
    } else if !parser.config_emitted {
        // Need an IDR frame with parameter sets before we can feed any P-frames to hardware decoder
        return Err(());
    }

    // Keep supplemental data alongside slices, but do not count a standalone
    // SEI or filler unit as a video picture.
    let has_picture = slice_nals.iter().any(|nal| {
        if parser.is_hevc {
            (nal[0] >> 1) & 0x3f <= 31
        } else {
            matches!(nal[0] & 0x1f, 1..=5 | 19..=21)
        }
    });
    let slice_frame = if has_picture {
        let payload = encode_access_unit(&slice_nals, wire_format);
        let flags = codec_flag | if is_idr { FRAME_FLAG_IDR } else { 0 };
        Some(EncodedVideoFrame {
            flags,
            width: parser.width,
            height: parser.height,
            pts_us,
            payload,
        })
    } else {
        None
    };

    Ok((config_frame, slice_frame))
}

/* =========================================================================
 * C Callbacks Invoked by csrc/ml_bridge.c
 * ========================================================================= */

#[cfg(feature = "moonlight-fallback")]
#[no_mangle]
pub extern "C" fn fd_mob_rust_on_video_setup(
    video_format: c_int,
    width: c_int,
    height: c_int,
    redraw_rate: c_int,
) {
    let eng = engine();
    let is_hevc = (video_format & VIDEO_FORMAT_MASK_H265) != 0;
    let w = width.max(0) as u32;
    let h = height.max(0) as u32;
    let fps = redraw_rate.max(0) as u32;
    let label = codec_label_from_format(video_format);

    {
        let mut p = eng.parser.lock().unwrap_or_else(|e| e.into_inner());
        p.video_format = video_format;
        p.is_hevc = is_hevc;
        p.width = w;
        p.height = h;
        p.vps.clear();
        p.sps.clear();
        p.pps.clear();
        p.last_config_blob.clear();
        p.config_emitted = false;
        p.stat_win_start = Instant::now();
        p.stat_frames = 0;
        p.stat_bytes = 0;
    }

    {
        let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
        st.codec = label.to_string();
        st.is_hevc = is_hevc;
        st.width = w;
        st.height = h;
        if fps > 0 {
            st.target_fps = fps;
        }
    }
}

#[cfg(feature = "moonlight-fallback")]
#[no_mangle]
pub extern "C" fn fd_mob_rust_on_video_cleanup() {
    let eng = engine();
    let mut p = eng.parser.lock().unwrap_or_else(|e| e.into_inner());
    p.vps.clear();
    p.sps.clear();
    p.pps.clear();
    p.last_config_blob.clear();
    p.config_emitted = false;
}

#[cfg(feature = "moonlight-fallback")]
#[no_mangle]
pub unsafe extern "C" fn fd_mob_rust_on_video_unit(
    data: *const u8,
    len: usize,
    frame_type: c_int,
    _frame_number: c_int,
    pts_us: u64,
    _rtp_ts: u32,
) -> c_int {
    let eng = engine();
    if data.is_null()
        || len == 0
        || !eng.running.load(Ordering::SeqCst)
        || eng.active_backend.load(Ordering::SeqCst) != BACKEND_MOONLIGHT
    {
        return DR_OK;
    }
    let my_gen = eng.session_gen.load(Ordering::SeqCst);
    let slice = std::slice::from_raw_parts(data, len);
    let is_idr = frame_type == FRAME_TYPE_IDR;
    let wire_format = eng.wire_format.load(Ordering::Relaxed);

    let (cfg_opt, frame_opt, stats_update) = {
        let mut p = eng.parser.lock().unwrap_or_else(|e| e.into_inner());
        let res = process_decode_unit_inner(&mut p, slice, is_idr, pts_us, wire_format);
        let Ok((cfg, frm)) = res else {
            return DR_NEED_IDR;
        };

        p.stat_frames += 1;
        p.stat_bytes += len as u64;
        let elapsed = p.stat_win_start.elapsed().as_secs_f32();
        let update = if elapsed >= 0.5 {
            let live_fps = p.stat_frames as f32 / elapsed;
            let mbps = (p.stat_bytes as f32 * 8.0) / (elapsed * 1_000_000.0);
            p.stat_win_start = Instant::now();
            p.stat_frames = 0;
            p.stat_bytes = 0;
            Some((live_fps, mbps))
        } else {
            None
        };
        (cfg, frm, update)
    };

    {
        let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
        if st.frames_received == 0 {
            st.trace.mark("video", if is_idr { "IDR" } else { "" });
        }
        st.frames_received += 1;
        if is_idr {
            st.idr_frames += 1;
        }
        if st.stage != "streaming" {
            st.stage = "streaming".into();
            st.status_text = "画面串流中".into();
        }
        if let Some((fps, mbps)) = stats_update {
            st.live_fps = (fps * 10.0).round() / 10.0;
            st.bitrate_mbps = (mbps * 10.0).round() / 10.0;
        }
    }

    if let Some(cfg) = cfg_opt {
        eng.deliver_frame(my_gen, cfg);
    }
    if let Some(frm) = frame_opt {
        eng.deliver_frame(my_gen, frm);
    }

    DR_OK
}

#[cfg(feature = "moonlight-fallback")]
#[no_mangle]
pub unsafe extern "C" fn fd_mob_rust_on_conn_event(
    event_kind: c_int,
    code: c_int,
    detail: *const c_char,
) {
    let eng = engine();
    let detail_str = if detail.is_null() {
        ""
    } else {
        CStr::from_ptr(detail).to_str().unwrap_or("")
    };

    match event_kind {
        EV_STAGE_STARTING => {
            eng.set_stage("connecting", &format!("正在握手: {detail_str}"), None);
        }
        EV_STAGE_FAILED => {
            eng.connected.store(false, Ordering::SeqCst);
            let msg = format!("握手阶段 {detail_str} 失败 (code {code})");
            eng.set_stage("error", &msg, Some(msg.clone()));
        }
        EV_CONNECTED => {
            eng.connected.store(true, Ordering::SeqCst);
            eng.set_stage("streaming", "已连接，等待关键帧...", None);
        }
        EV_TERMINATED => {
            eng.connected.store(false, Ordering::SeqCst);
            if code == 0 {
                eng.set_stage("stopped", "远端桌面会话已结束", None);
            } else {
                let msg = format!("串流连接中断 ({code})");
                eng.set_stage("error", &msg, Some(msg.clone()));
            }
        }
        EV_CONN_STATUS => {
            if code == 1 {
                let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
                st.status_text = "网络波动，正在自适应".into();
            }
        }
        _ => {}
    }
}

#[cfg(feature = "moonlight-fallback")]
#[no_mangle]
pub extern "C" fn fd_mob_rust_on_moonlight_audio_start(generation: u64) {
    let eng = engine();
    if eng.session_gen.load(Ordering::SeqCst) == generation
        && eng.active_backend.load(Ordering::SeqCst) == BACKEND_MOONLIGHT
    {
        eng.audio.start_moonlight(generation);
    }
}

#[cfg(feature = "moonlight-fallback")]
#[no_mangle]
pub extern "C" fn fd_mob_rust_on_moonlight_audio_stop(generation: u64) {
    engine().audio.stop(generation, AudioState::Moonlight);
}

/// The C audio callback owns the Opus buffer for the duration of this call.
#[cfg(feature = "moonlight-fallback")]
#[no_mangle]
pub unsafe extern "C" fn fd_mob_rust_on_moonlight_audio_packet(
    generation: u64,
    sequence: u16,
    samples_per_packet: c_int,
    data: *const u8,
    len: usize,
) {
    let eng = engine();
    if data.is_null()
        || len == 0
        || len > MAX_MOONLIGHT_OPUS_BYTES
        || eng.session_gen.load(Ordering::SeqCst) != generation
        || eng.active_backend.load(Ordering::SeqCst) != BACKEND_MOONLIGHT
        || !eng.connected.load(Ordering::SeqCst)
    {
        return;
    }
    let payload = std::slice::from_raw_parts(data, len);
    if is_moonlight_stereo_opus(payload, samples_per_packet as usize) {
        eng.audio.push(
            generation,
            AudioState::Moonlight,
            AudioPacket {
                seq: sequence,
                sample_rate: 48_000,
                capture_ts_us: 0,
                opus_payload: bytes::Bytes::copy_from_slice(payload),
            },
        );
    }
}

/* =========================================================================
 * Public Mobile Streaming Control API (used by FFI & JNI)
 * ========================================================================= */

pub fn register_video_callback(cb: Option<FdVideoFrameCallback>, user_data: *mut c_void) {
    let eng = engine();
    let mut guard = eng.callback.write().unwrap_or_else(|e| e.into_inner());
    *guard = cb.map(|f| RegisteredCallback {
        cb: f,
        user_data: user_data as usize,
    });
}

pub fn poll_next_frame_for_session(
    expected_gen: u64,
    timeout_ms: u64,
) -> Option<EncodedVideoFrame> {
    engine().poll_frame_for_session(expected_gen, timeout_ms)
}

pub fn poll_next_frame(timeout_ms: u64) -> Option<EncodedVideoFrame> {
    poll_next_frame_for_session(0, timeout_ms)
}

pub fn request_idr_frame() {
    let eng = engine();
    if !eng.connected.load(Ordering::Relaxed) {
        return;
    }
    match eng.active_backend.load(Ordering::Relaxed) {
        BACKEND_CORE => crate::core_client::core_force_idr_nonblocking("client_request"),
        #[cfg(feature = "moonlight-fallback")]
        BACKEND_MOONLIGHT => unsafe { fd_mob_ml_request_idr() },
        _ => {}
    }
}

pub fn stream_status() -> StreamStatusSnapshot {
    let eng = engine();
    let running = eng.running.load(Ordering::Relaxed);
    let connected = eng.connected.load(Ordering::Relaxed);
    let backend = eng.active_backend.load(Ordering::Relaxed);
    #[allow(unused_mut)]
    let mut rtt_ms = 0u32;
    #[cfg(feature = "moonlight-fallback")]
    {
        let mut rtt_var = 0u32;
        if connected && backend == BACKEND_MOONLIGHT {
            let ok = unsafe { fd_mob_ml_get_rtt(&mut rtt_ms, &mut rtt_var) };
            if ok == 0 {
                rtt_ms = 0;
            }
        }
    }
    let st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
    let core = if connected && backend == BACKEND_CORE {
        st.network.readings(Instant::now())
    } else {
        Default::default()
    };
    let (rtt_ms, source) = if rtt_ms > 0 {
        (rtt_ms, "enet")
    } else {
        core.primary()
    };
    StreamStatusSnapshot {
        // Avoid serializing the history on every steady-state telemetry poll.
        connection_events: if st.frames_received > 0 && st.trace.start.elapsed() > Duration::from_secs(30) {
            Vec::new()
        } else {
            st.trace.events.clone()
        },
        running,
        connected,
        stage: st.stage.clone(),
        status_text: st.status_text.clone(),
        last_error: st.last_error.clone(),
        codec: st.codec.clone(),
        is_hevc: st.is_hevc,
        width: st.width,
        height: st.height,
        target_fps: st.target_fps,
        live_fps: st.live_fps,
        bitrate_mbps: st.bitrate_mbps,
        rtt_ms,
        rtt_source: source.into(),
        path_rtt_ms: core.path_ms,
        ping_rtt_ms: core.ping_ms,
        frames_received: st.frames_received,
        idr_frames: st.idr_frames,
        engine: st.engine.clone(),
        link_mode: core.mode.into(),
        display_mode: st.display_mode.clone(),
        active_display_id: st.active_display_id.clone(),
        desktop_state: st.desktop_state.clone(),
        core_fallback_recommended: st.core_fallback_recommended,
        host_refused: st.host_refused,
        taken_over_by: st.taken_over_by.clone(),
        clipboard_waiting: crate::host_clipboard::has(eng.session_gen.load(Ordering::SeqCst)),
        video_health: st
            .active_video(running, connected, backend)
            .map_or("inactive", |v| v.state(Instant::now()))
            .into(),
        last_video_frame_age_ms: st
            .active_video(running, connected, backend)
            .and_then(|v| v.age_ms(Instant::now())),
        line: crate::lines::status(),
    }
}

pub fn send_input_events(events: &[MoonlightInputEvent]) -> usize {
    let eng = engine();
    if !eng.connected.load(Ordering::Relaxed) || events.is_empty() {
        return 0;
    }
    let desktop = {
        let st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
        (st.width, st.height)
    };
    crate::cursor::sent(events, desktop);
    if eng.active_backend.load(Ordering::Relaxed) == BACKEND_CORE {
        return crate::core_client::send_moonlight_input_events(events);
    }
    #[cfg(feature = "moonlight-fallback")]
    {
        let mut sent = 0usize;
        for ev in events {
            match *ev {
                MoonlightInputEvent::MouseMoveRel { dx, dy } => {
                    unsafe {
                        fd_mob_ml_send_mouse_rel(dx, dy);
                    }
                    sent += 1;
                }
                MoonlightInputEvent::MouseMoveAbs { x, y, ref_w, ref_h } => {
                    unsafe {
                        fd_mob_ml_send_mouse_abs(x, y, ref_w, ref_h);
                    }
                    sent += 1;
                }
                MoonlightInputEvent::MouseButton { action, button } => {
                    unsafe {
                        fd_mob_ml_send_mouse_btn(action, button);
                    }
                    sent += 1;
                }
                MoonlightInputEvent::HighResScroll { delta_v, delta_h } => {
                    unsafe {
                        fd_mob_ml_send_scroll(delta_v, delta_h);
                    }
                    sent += 1;
                }
                MoonlightInputEvent::Keyboard {
                    vk,
                    down,
                    modifiers,
                } => {
                    unsafe {
                        fd_mob_ml_send_key(vk, if down { 1 } else { 0 }, modifiers);
                    }
                    sent += 1;
                }
                MoonlightInputEvent::ViewportChanged { .. } => {}
            }
        }
        sent
    }
    #[cfg(not(feature = "moonlight-fallback"))]
    {
        0
    }
}

#[cfg(feature = "moonlight-fallback")]
fn is_loopback_ip(ip: &str) -> bool {
    let t = ip.trim().trim_matches(&['[', ']'][..]);
    t == "127.0.0.1" || t == "::1" || t.eq_ignore_ascii_case("localhost")
}

/* =========================================================================
 * FastDesk Core (`fastdesk-core/1`) Unified Video Output & Lifecycle Hooks
 * ========================================================================= */

pub(crate) fn current_session_gen() -> u64 {
    engine().session_gen.load(Ordering::SeqCst)
}

/// The active audio playback generation, or zero while audio is unavailable.
pub fn core_audio_generation() -> u64 {
    engine().audio.generation()
}

/// Consume an Opus packet from the given playback generation. Polling with zero waits for audio to start.
pub fn poll_core_audio_packet(generation: u64, timeout: Duration) -> Option<AudioPacket> {
    engine().audio.poll(generation, timeout)
}

pub(crate) fn push_core_audio_packet(generation: u64, packet: AudioPacket) {
    engine().audio.push(generation, AudioState::Core, packet);
}

pub(crate) fn begin_core_session(
    wire_format: u8,
    width: u32,
    height: u32,
    fps: u32,
    codec_label: &str,
    is_hevc: bool,
) -> u64 {
    let eng = engine();
    let my_gen = eng.session_gen.fetch_add(1, Ordering::SeqCst) + 1;
    eng.audio.reset(my_gen, AudioState::Core);
    // Invalidate pending handshakes before detaching the old active handle.
    crate::core_client::stop_core_session_internal(false);
    eng.active_backend.store(BACKEND_CORE, Ordering::SeqCst);
    eng.wire_format.store(wire_format, Ordering::SeqCst);
    eng.running.store(true, Ordering::SeqCst);
    eng.connected.store(false, Ordering::SeqCst);
    eng.reset_queue(my_gen, false);

    {
        let mut p = eng.parser.lock().unwrap_or_else(|e| e.into_inner());
        p.video_format = 0;
        p.is_hevc = is_hevc;
        p.width = width;
        p.height = height;
        p.vps.clear();
        p.sps.clear();
        p.pps.clear();
        p.last_config_blob.clear();
        p.config_emitted = false;
        p.stat_win_start = Instant::now();
        p.stat_frames = 0;
        p.stat_bytes = 0;
    }
    {
        let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
        st.trace = ConnectionTrace::new("dial");
        st.stage = "connecting".into();
        st.status_text = "正在建立 FastDesk Core 原生连接...".into();
        st.last_error = None;
        st.codec = codec_label.to_string();
        st.is_hevc = is_hevc;
        st.width = width;
        st.height = height;
        st.target_fps = fps;
        st.live_fps = 0.0;
        st.bitrate_mbps = 0.0;
        st.network = NetworkStats::default();
        st.frames_received = 0;
        st.idr_frames = 0;
        st.engine = "core".into();
        st.display_mode.clear();
        st.active_display_id.clear();
        st.desktop_state = "normal".into();
        st.core_fallback_recommended = false;
        st.host_refused = false;
        st.taken_over_by = None;
    }

    // Ensure any previous Moonlight connection is interrupted & torn down cleanly
    #[cfg(feature = "moonlight-fallback")]
    {
        unsafe { fd_mob_ml_interrupt() };
        shared_runtime().spawn_blocking(move || {
            let mut active = eng.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());
            if *active {
                unsafe {
                    fd_mob_ml_interrupt();
                    fd_mob_ml_stop();
                }
                *active = false;
            }
        });
    }

    my_gen
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn set_core_connected(
    my_gen: u64,
    is_hevc: bool,
    codec_label: &str,
    width: u32,
    height: u32,
    fps: u32,
    link_mode: &str,
    rtt_ms: u32,
    display_mode: &str,
    active_display_id: &str,
) {
    let eng = engine();
    if eng.session_gen.load(Ordering::SeqCst) != my_gen {
        return;
    }
    {
        let mut p = eng.parser.lock().unwrap_or_else(|e| e.into_inner());
        p.is_hevc = is_hevc;
        p.width = width;
        p.height = height;
        p.vps.clear();
        p.sps.clear();
        p.pps.clear();
        p.last_config_blob.clear();
        p.config_emitted = false;
        p.stat_win_start = Instant::now();
        p.stat_frames = 0;
        p.stat_bytes = 0;
    }
    eng.connected.store(true, Ordering::SeqCst);
    {
        let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
        st.stage = "streaming".into();
        st.status_text = "FastDesk Core 已连接，等待关键帧...".into();
        let codec = codec_label.split_whitespace().next().unwrap_or(codec_label);
        st.trace.mark("quality", &format!("{codec} · {fps} Hz"));
        st.trace.mark("display", &format!("{width} × {height}"));
        st.trace.mark("wait_video", "");
        st.video = Some(VideoHealth::new(Instant::now()));
        st.last_error = None;
        st.codec = codec_label.to_string();
        st.is_hevc = is_hevc;
        st.width = width;
        st.height = height;
        st.target_fps = fps;
        st.network.observe(link_mode.into(), rtt_ms, Instant::now());
        st.engine = "core".into();
        st.display_mode = display_mode.to_string();
        st.active_display_id = active_display_id.to_string();
        st.core_fallback_recommended = false;
        st.host_refused = false;
        st.taken_over_by = None;
    }
}

pub(crate) fn update_core_display(
    my_gen: u64,
    width: u32,
    height: u32,
    fps: u32,
    display_mode: &str,
    active_display_id: &str,
) {
    let eng = engine();
    if eng.session_gen.load(Ordering::SeqCst) != my_gen {
        return;
    }
    {
        let mut p = eng.parser.lock().unwrap_or_else(|e| e.into_inner());
        if p.width != width || p.height != height {
            p.width = width;
            p.height = height;
            p.last_config_blob.clear();
            p.config_emitted = false;
        }
    }
    {
        let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
        if width > 0 {
            st.width = width;
        }
        if height > 0 {
            st.height = height;
        }
        if fps > 0 {
            st.target_fps = fps;
        }
        st.display_mode = display_mode.to_string();
        if !active_display_id.is_empty() {
            st.active_display_id = active_display_id.to_string();
        }
    }
}

pub(crate) enum CoreMetric<'a> {
    Probe(u64, String, u32),
    Pong(u64),
    DesktopState(&'a str),
}

pub(crate) fn update_core_metrics(my_gen: u64, metric: CoreMetric<'_>) {
    let eng = engine();
    let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
    if eng.session_gen.load(Ordering::SeqCst) != my_gen
        || eng.active_backend.load(Ordering::SeqCst) != BACKEND_CORE
        || !eng.connected.load(Ordering::SeqCst)
    {
        return;
    }
    match metric {
        CoreMetric::Probe(seq, mode, ms) => st.network.probe(seq, mode, ms, Instant::now()),
        CoreMetric::Pong(seq) => st.network.pong(seq, Instant::now()),
        CoreMetric::DesktopState(ds) => st.desktop_state = ds.to_string(),
    }
}

/// The session goes on over another connection. Probes over the old one stay unanswered and would
/// count as delay.
pub(crate) fn core_moved(my_gen: u64, mode: String, ms: u32) {
    let eng = engine();
    let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
    if eng.session_gen.load(Ordering::SeqCst) == my_gen {
        st.network = NetworkStats::default();
        st.network.observe(mode, ms, Instant::now());
    }
}

/// The round trip a frame sees now, including the time a late answer has been missing.
pub(crate) fn core_rtt(my_gen: u64, path_ms: u32) -> Option<u32> {
    let eng = engine();
    let st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
    if eng.session_gen.load(Ordering::SeqCst) != my_gen {
        return None;
    }
    st.network.felt_rtt(path_ms, Instant::now())
}

pub(crate) fn set_core_error(my_gen: u64, msg: String, fallback_recommended: bool) {
    let eng = engine();
    if eng.session_gen.load(Ordering::SeqCst) != my_gen {
        return;
    }
    eng.audio.stop(my_gen, AudioState::Core);
    eng.connected.store(false, Ordering::SeqCst);
    eng.running.store(false, Ordering::SeqCst);
    eng.reset_queue(my_gen, true);
    let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
    st.stage = "error".into();
    st.status_text = msg.clone();
    st.last_error = Some(msg);
    st.core_fallback_recommended = fallback_recommended;
}

pub(crate) fn set_end_reason(my_gen: u64, reason: Option<crate::liveness::EndReason>) {
    use crate::liveness::EndReason;
    let eng = engine();
    let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
    if eng.session_gen.load(Ordering::SeqCst) == my_gen {
        match reason {
            Some(EndReason::Refused) => st.host_refused = true,
            Some(EndReason::TakenOver(by)) => st.taken_over_by = Some(by),
            None => {}
        }
    }
}

pub(crate) fn set_core_stopped(my_gen: u64, reason: &str) {
    let eng = engine();
    if eng.session_gen.load(Ordering::SeqCst) != my_gen {
        return;
    }
    eng.audio.stop(my_gen, AudioState::Core);
    eng.connected.store(false, Ordering::SeqCst);
    eng.running.store(false, Ordering::SeqCst);
    eng.reset_queue(my_gen, true);
    eng.set_stage("stopped", reason, None);
}

pub(crate) fn core_video_probe_due(my_gen: u64) -> bool {
    let eng = engine();
    let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
    eng.session_gen.load(Ordering::SeqCst) == my_gen
        && eng.active_backend.load(Ordering::SeqCst) == BACKEND_CORE
        && eng.connected.load(Ordering::SeqCst)
        && eng.running.load(Ordering::SeqCst)
        && st
            .video
            .as_mut()
            .is_some_and(|v| v.probe_due(Instant::now()))
}

/// Push a reassembled Annex-B HEVC/H.264 video frame from `core_client` through the exact same
/// NAL parameter-set extractor, HVCC/AVCC or Annex-B wire formatter, and callback/queue path as
/// Moonlight so iOS `AVSampleBufferDisplayLayer` and Android `MediaCodec` render seamlessly.
/// Returns `false` if parameter sets are missing and the host should emit a fresh IDR.
pub(crate) fn push_core_annexb_frame(
    my_gen: u64,
    is_hevc: bool,
    width: u32,
    height: u32,
    is_idr: bool,
    pts_us: u64,
    annexb: &[u8],
) -> bool {
    let eng = engine();
    if annexb.is_empty()
        || !eng.running.load(Ordering::Relaxed)
        || eng.session_gen.load(Ordering::Relaxed) != my_gen
    {
        return true;
    }
    let wire_format = eng.wire_format.load(Ordering::Relaxed);
    let (cfg_opt, frame_opt, stats_update) = {
        let mut p = eng.parser.lock().unwrap_or_else(|e| e.into_inner());
        if p.is_hevc != is_hevc {
            p.is_hevc = is_hevc;
            p.vps.clear();
            p.sps.clear();
            p.pps.clear();
            p.last_config_blob.clear();
            p.config_emitted = false;
        }
        if width > 0 && height > 0 {
            p.width = width;
            p.height = height;
        }
        let Ok((cfg, frm)) = process_decode_unit_inner(&mut p, annexb, is_idr, pts_us, wire_format)
        else {
            return false;
        };

        p.stat_frames += u32::from(frm.is_some());
        p.stat_bytes += annexb.len() as u64;
        let elapsed = p.stat_win_start.elapsed().as_secs_f32();
        let update = if elapsed >= 0.5 {
            let live_fps = p.stat_frames as f32 / elapsed;
            let mbps = (p.stat_bytes as f32 * 8.0) / (elapsed * 1_000_000.0);
            p.stat_win_start = Instant::now();
            p.stat_frames = 0;
            p.stat_bytes = 0;
            Some((live_fps, mbps))
        } else {
            None
        };
        (cfg, frm, update)
    };

    if frame_opt.is_some() {
        let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
        if eng.session_gen.load(Ordering::SeqCst) != my_gen
            || !eng.connected.load(Ordering::SeqCst)
            || eng.active_backend.load(Ordering::SeqCst) != BACKEND_CORE
        {
            return true;
        }
        if let Some(video) = st.video.as_mut() {
            video.frame(Instant::now());
        }
        if st.frames_received == 0 {
            st.trace.mark("video", if is_idr { "IDR" } else { "" });
        }
        st.frames_received += 1;
        if is_idr {
            st.idr_frames += 1;
        }
        if st.stage != "streaming" || st.status_text.contains("等待关键帧") {
            st.stage = "streaming".into();
            st.status_text = "画面串流中".into();
        }
        if let Some((fps, mbps)) = stats_update {
            st.live_fps = (fps * 10.0).round() / 10.0;
            st.bitrate_mbps = (mbps * 10.0).round() / 10.0;
        }
    }

    if let Some(cfg) = cfg_opt {
        eng.deliver_frame(my_gen, cfg);
    }
    if let Some(frm) = frame_opt {
        eng.deliver_frame(my_gen, frm);
    }

    true
}

#[cfg(feature = "moonlight-fallback")]
pub(crate) fn fallback_to_moonlight(req: StreamStartRequest, my_gen: u64) {
    let eng = engine();
    if eng.session_gen.load(Ordering::SeqCst) != my_gen {
        return;
    }
    eng.audio.fallback_to_moonlight(my_gen);
    eng.active_backend.store(BACKEND_MOONLIGHT, Ordering::SeqCst);
    eng.wire_format.store(req.wire_format, Ordering::SeqCst);
    eng.running.store(true, Ordering::SeqCst);
    eng.connected.store(false, Ordering::SeqCst);
    eng.reset_queue(my_gen, false);
    {
        let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
        st.trace.mark("fallback", "");
        st.engine = "moonlight".into();
        st.stage = "pairing".into();
        st.status_text = "远端不支持 Core，正在回退兼容串流...".into();
        st.last_error = None;
        st.core_fallback_recommended = false;
        st.host_refused = false;
        st.taken_over_by = None;
        st.width = req.width;
        st.height = req.height;
        st.target_fps = req.fps;
    }
    spawn_moonlight_session_task(req, my_gen);
}

#[cfg(not(feature = "moonlight-fallback"))]
pub(crate) fn fallback_to_moonlight(_req: StreamStartRequest, my_gen: u64) {
    set_core_error(
        my_gen,
        "当前版本仅支持 FastDesk 原生连接，请升级电脑端 FastDesk 后重试".into(),
        false,
    );
}

/// Starts (or hot-restarts) a live Moonlight stream asynchronously on the shared Tokio runtime.
/// Returns the monotonically increasing `session_gen` immediately so mobile UI threads never block.
#[cfg(feature = "moonlight-fallback")]
pub fn start_stream(req: StreamStartRequest) -> u64 {
    let eng = engine();
    let my_gen = eng.session_gen.fetch_add(1, Ordering::SeqCst) + 1;
    eng.audio.reset(my_gen, AudioState::StartingMoonlight);
    crate::core_client::stop_core_session_internal(false);
    eng.active_backend.store(BACKEND_MOONLIGHT, Ordering::SeqCst);
    eng.wire_format.store(req.wire_format, Ordering::SeqCst);
    eng.running.store(true, Ordering::SeqCst);
    eng.connected.store(false, Ordering::SeqCst);
    eng.reset_queue(my_gen, false);

    {
        let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
        st.stage = "pairing".into();
        st.trace = ConnectionTrace::new("pairing");
        st.status_text = "正在校验宿主机配对...".into();
        st.last_error = None;
        st.width = req.width;
        st.height = req.height;
        st.target_fps = req.fps;
        st.live_fps = 0.0;
        st.bitrate_mbps = 0.0;
        st.network = NetworkStats::default();
        st.frames_received = 0;
        st.idr_frames = 0;
        st.engine = "moonlight".into();
        st.core_fallback_recommended = false;
        st.host_refused = false;
        st.taken_over_by = None;
        st.codec = if req.chroma444 {
            "HEVC 10-bit 4:4:4".into()
        } else {
            "HEVC 10-bit 4:2:0".into()
        };
    }

    unsafe { fd_mob_ml_interrupt() };
    spawn_moonlight_session_task(req, my_gen);
    my_gen
}

/// App Store / Core-only builds omit third-party GPLv3 Moonlight fallback while keeping the C/JNI ABI intact.
#[cfg(not(feature = "moonlight-fallback"))]
pub fn start_stream(req: StreamStartRequest) -> u64 {
    let eng = engine();
    let my_gen = eng.session_gen.fetch_add(1, Ordering::SeqCst) + 1;
    eng.audio.reset(my_gen, AudioState::Inactive);
    crate::core_client::stop_core_session_internal(false);
    eng.active_backend.store(BACKEND_NONE, Ordering::SeqCst);
    eng.wire_format.store(req.wire_format, Ordering::SeqCst);
    eng.running.store(false, Ordering::SeqCst);
    eng.connected.store(false, Ordering::SeqCst);
    eng.reset_queue(my_gen, false);
    let msg = "当前版本仅支持 FastDesk 原生连接，请升级电脑端 FastDesk 后重试".to_string();
    {
        let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
        st.stage = "error".into();
        st.trace = ConnectionTrace::new("error");
        st.status_text = msg.clone();
        st.last_error = Some(msg);
        st.engine = "core".into();
        st.core_fallback_recommended = false;
        st.host_refused = false;
        st.taken_over_by = None;
    }
    my_gen
}

#[cfg(feature = "moonlight-fallback")]
fn spawn_moonlight_session_task(req: StreamStartRequest, my_gen: u64) {
    let eng = engine();
    shared_runtime().spawn(async move {
        // 1. Ensure any previous Limelight connection is torn down cleanly first
        let _ = tokio::task::spawn_blocking(move || {
            let mut active = eng.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());
            if *active {
                unsafe {
                    fd_mob_ml_interrupt();
                    fd_mob_ml_stop();
                }
                *active = false;
            }
        })
        .await;

        if eng.session_gen.load(Ordering::SeqCst) != my_gen {
            return;
        }

        // 2. Load or generate persisted RSA-2048 identity off the async reactor
        let storage_path = req
            .storage_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let id = match tokio::task::spawn_blocking(move || {
            MobileClientIdentity::load_or_create(storage_path.as_deref())
        })
        .await
        {
            Ok(Ok(id)) => id,
            Ok(Err(e)) => {
                eng.running.store(false, Ordering::SeqCst);
                eng.set_stage("error", &format!("客户端证书初始化失败: {e}"), Some(e));
                return;
            }
            Err(e) => {
                let msg = format!("identity task panic: {e}");
                eng.running.store(false, Ordering::SeqCst);
                eng.set_stage("error", &msg, Some(msg.clone()));
                return;
            }
        };

        if eng.session_gen.load(Ordering::SeqCst) != my_gen {
            return;
        }

        let https_override = if req.media_https_port > 0 {
            Some(req.media_https_port)
        } else {
            None
        };

        // 3. Auto-pair silently via Sidecar when needed
        if !req.sidecar_base_url.trim().is_empty() {
            if let Err(e) = ensure_paired_via_sidecar(
                &req.host_ip,
                req.media_http_port,
                https_override,
                &req.sidecar_base_url,
                &req.trust_token,
                &req.device_name,
                &id,
            )
            .await
            {
                if eng.session_gen.load(Ordering::SeqCst) == my_gen {
                    eng.running.store(false, Ordering::SeqCst);
                    eng.set_stage("error", &format!("宿主机自动配对失败: {e}"), Some(e));
                }
                return;
            }
        }

        if eng.session_gen.load(Ordering::SeqCst) != my_gen {
            return;
        }

        // 4. Launch (or resume) Desktop session on Apollo/Sunshine
        eng.set_stage("launching", "正在启动远端桌面会话...", None);
        let extra_query = unsafe {
            let p = fd_mob_ml_launch_query_params();
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        };

        let mut launch = match launch_desktop_session(
            &req.host_ip,
            req.media_http_port,
            https_override,
            req.width,
            req.height,
            req.fps,
            req.bitrate_kbps,
            req.virtual_display,
            &extra_query,
            &id,
        )
        .await
        {
            Ok(info) => info,
            Err(e) => {
                if eng.session_gen.load(Ordering::SeqCst) == my_gen {
                    eng.running.store(false, Ordering::SeqCst);
                    eng.set_stage("error", &format!("启动远端桌面失败: {e}"), Some(e));
                }
                return;
            }
        };

        if eng.session_gen.load(Ordering::SeqCst) != my_gen {
            return;
        }

        if is_loopback_ip(&req.host_ip) && req.rtsp_port > 0 {
            launch.rtsp_session_url =
                rewrite_rtsp_url_for_loopback(&launch.rtsp_session_url, req.rtsp_port);
        }

        eng.set_stage("connecting", "正在建立 RTSP 与视频流通道...", None);

        // 5. Start moonlight-common-c RTSP + Video + ENet Control session
        let chroma444 = req.chroma444;
        let _ = tokio::task::spawn_blocking(move || {
            let mut active = eng.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());
            if eng.session_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }
            let c_addr = CString::new(launch.ip.clone()).unwrap_or_default();
            let c_app = CString::new(launch.app_version.clone()).unwrap_or_default();
            let c_gfe = CString::new(launch.gfe_version.clone()).unwrap_or_default();
            let c_rtsp = CString::new(launch.rtsp_session_url.clone()).unwrap_or_default();
            let params = FdMobMlParams {
                address: c_addr.as_ptr(),
                app_version: c_app.as_ptr(),
                gfe_version: c_gfe.as_ptr(),
                rtsp_session_url: c_rtsp.as_ptr(),
                codec_mask: launch.codec_mask,
                width: launch.width,
                height: launch.height,
                fps: launch.fps,
                bitrate_kbps: launch.bitrate_kbps,
                chroma444: if chroma444 { 1 } else { 0 },
                rikey: launch.rikey,
                rikey_id: launch.rikey_id,
                session_gen: my_gen,
            };

            let rc = unsafe { fd_mob_ml_start(&params) };
            if rc == 0 {
                *active = true;
                if eng.session_gen.load(Ordering::SeqCst) != my_gen {
                    unsafe {
                        fd_mob_ml_interrupt();
                        fd_mob_ml_stop();
                    }
                    *active = false;
                }
            } else {
                *active = false;
                eng.audio.stop(my_gen, AudioState::Moonlight);
                eng.connected.store(false, Ordering::SeqCst);
                eng.running.store(false, Ordering::SeqCst);
                let mut st = eng.status.lock().unwrap_or_else(|e| e.into_inner());
                if st.stage != "error" {
                    let msg = format!("视频流建立失败 (rc={rc})");
                    st.stage = "error".into();
                    st.status_text = msg.clone();
                    st.last_error = Some(msg);
                }
            }
        })
        .await;
    });
}

/// Stops any active or in-progress streaming session (FastDesk Core or Moonlight) cleanly without blocking the UI thread.
pub fn stop_stream() {
    let eng = engine();
    let my_gen = eng.session_gen.fetch_add(1, Ordering::SeqCst) + 1;
    eng.audio.reset(my_gen, AudioState::Inactive);
    crate::core_client::stop_core_session_internal(false);
    eng.active_backend.store(BACKEND_NONE, Ordering::SeqCst);
    eng.running.store(false, Ordering::SeqCst);
    eng.connected.store(false, Ordering::SeqCst);
    eng.reset_queue(my_gen, true);
    eng.set_stage("stopped", "已断开", None);
    crate::host_clipboard::clear();
    #[cfg(feature = "moonlight-fallback")]
    {
        unsafe { fd_mob_ml_interrupt() };

        shared_runtime().spawn_blocking(move || {
            let mut active = eng.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());
            if *active {
                unsafe {
                    fd_mob_ml_interrupt();
                    fd_mob_ml_stop();
                }
                *active = false;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_and_supplemental_data_are_not_video_progress() {
        let mut p = VideoParserState {
            is_hevc: false,
            ..Default::default()
        };
        let config = [0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2];
        let (cfg, picture) =
            process_decode_unit_inner(&mut p, &config, true, 0, WIRE_ANNEX_B).unwrap();
        assert!(cfg.is_some() && picture.is_none());
        let sei = [0, 0, 1, 6, 1];
        let (_, picture) = process_decode_unit_inner(&mut p, &sei, false, 1, WIRE_ANNEX_B).unwrap();
        assert!(picture.is_none());
        let slice = [0, 0, 1, 0x65, 1];
        let (_, picture) =
            process_decode_unit_inner(&mut p, &slice, true, 2, WIRE_ANNEX_B).unwrap();
        assert!(picture.is_some());
    }

    #[test]
    fn new_keyframe_replaces_obsolete_work_but_preserves_config_and_dependencies() {
        let engine = StreamEngine::new();
        let send = |flags, pts_us| engine.deliver_frame(0, EncodedVideoFrame {
            flags, pts_us, width: 1280, height: 720, payload: vec![1],
        });
        send(FRAME_FLAG_CONFIG | FRAME_FLAG_IDR, 0);
        send(FRAME_FLAG_IDR, 1);
        send(0, 2);
        send(0, 3);
        assert_eq!(engine.queue_lock.lock().unwrap().frames.len(), 4);
        send(FRAME_FLAG_CONFIG | FRAME_FLAG_IDR, 4);
        send(FRAME_FLAG_IDR, 5);
        send(0, 6);
        let q = engine.queue_lock.lock().unwrap();
        assert_eq!(q.frames.iter().map(|f| f.pts_us).collect::<Vec<_>>(), [4, 5, 6]);
    }

    #[test]
    fn test_hevc_annexb_to_hvcc_and_annexb_wire_formats() {
        // Synthetic HEVC IDR decode unit: VPS(32) + SPS(33) + PPS(34) + AUD(35) + IDR_W_RADL(19)
        let mut idr = Vec::new();
        idr.extend_from_slice(&[0, 0, 0, 1, 0x40, 0x01, 0xAA, 0xBB]); // VPS (32 << 1 = 0x40)
        idr.extend_from_slice(&[0, 0, 1, 0x42, 0x01, 0xCC, 0xDD]); // SPS (33 << 1 = 0x42), 3-byte start code
        idr.extend_from_slice(&[0, 0, 0, 1, 0x44, 0x01, 0xEE]); // PPS (34 << 1 = 0x44)
        idr.extend_from_slice(&[0, 0, 0, 1, 0x46, 0x01, 0x10]); // AUD (35 << 1 = 0x46) -> skipped
        idr.extend_from_slice(&[0, 0, 0, 1, 0x26, 0x01, 0x11, 0x22, 0x33]); // IDR slice (19 << 1 = 0x26)

        // 1. iOS HVCC/AVCC format
        let mut p_ios = VideoParserState {
            is_hevc: true,
            width: 2560,
            height: 1600,
            ..Default::default()
        };
        let (cfg, slice) =
            process_decode_unit_inner(&mut p_ios, &idr, true, 1000, WIRE_HVCC_AVCC).unwrap();
        let cfg = cfg.expect("must emit config frame on first IDR");
        assert_eq!(cfg.flags, FRAME_FLAG_CONFIG | FRAME_FLAG_IDR | FRAME_FLAG_HEVC);
        assert_eq!(u32::from_be_bytes(cfg.payload[0..4].try_into().unwrap()), 3); // 3 PS (VPS, SPS, PPS)
        let len0 = u32::from_be_bytes(cfg.payload[4..8].try_into().unwrap()) as usize;
        assert_eq!(&cfg.payload[8..8 + len0], &[0x40, 0x01, 0xAA, 0xBB]);

        let slice = slice.expect("must emit slice frame");
        assert_eq!(slice.flags, FRAME_FLAG_IDR | FRAME_FLAG_HEVC);
        assert_eq!(
            slice.payload,
            vec![0, 0, 0, 5, 0x26, 0x01, 0x11, 0x22, 0x33]
        );

        // Subsequent P-frame with same PS emits no duplicate config frame
        let pframe = vec![0, 0, 0, 1, 0x02, 0x01, 0x99, 0x88]; // TRAIL_R (1 << 1 = 0x02)
        let (cfg2, slice2) =
            process_decode_unit_inner(&mut p_ios, &pframe, false, 16666, WIRE_HVCC_AVCC).unwrap();
        assert!(cfg2.is_none());
        let slice2 = slice2.unwrap();
        assert_eq!(slice2.flags, FRAME_FLAG_HEVC);
        assert_eq!(slice2.payload, vec![0, 0, 0, 4, 0x02, 0x01, 0x99, 0x88]);

        // 2. Android Annex-B format
        let mut p_and = VideoParserState {
            is_hevc: true,
            width: 2560,
            height: 1600,
            ..Default::default()
        };
        let (cfg_a, slice_a) =
            process_decode_unit_inner(&mut p_and, &idr, true, 1000, WIRE_ANNEX_B).unwrap();
        let cfg_a = cfg_a.unwrap();
        assert_eq!(&cfg_a.payload[0..4], &[0, 0, 0, 1]);
        assert_eq!(&cfg_a.payload[4..8], &[0x40, 0x01, 0xAA, 0xBB]);
        let slice_a = slice_a.unwrap();
        assert_eq!(
            slice_a.payload,
            vec![0, 0, 0, 1, 0x26, 0x01, 0x11, 0x22, 0x33]
        );

        // Wire packet serialization check (17-byte header + payload)
        let wire = slice_a.to_wire_bytes();
        assert_eq!(wire[0], FRAME_FLAG_IDR | FRAME_FLAG_HEVC);
        assert_eq!(u32::from_be_bytes(wire[1..5].try_into().unwrap()), 2560);
        assert_eq!(u32::from_be_bytes(wire[5..9].try_into().unwrap()), 1600);
        assert_eq!(u64::from_be_bytes(wire[9..17].try_into().unwrap()), 1000);
        assert_eq!(&wire[17..], slice_a.payload.as_slice());
    }

    #[test]
    fn test_h264_requests_idr_if_pframe_arrives_before_sps_pps() {
        let mut p = VideoParserState {
            is_hevc: false,
            width: 1920,
            height: 1080,
            ..Default::default()
        };
        let pframe = vec![0, 0, 0, 1, 0x41, 0x9A, 0x01]; // non-IDR slice (type 1)
        assert!(process_decode_unit_inner(&mut p, &pframe, false, 100, WIRE_HVCC_AVCC).is_err());

        // Now send SPS(7) + PPS(8) + IDR(5)
        let mut idr = Vec::new();
        idr.extend_from_slice(&[0, 0, 0, 1, 0x67, 0x64, 0x00, 0x28]);
        idr.extend_from_slice(&[0, 0, 0, 1, 0x68, 0xEE, 0x3C, 0x80]);
        idr.extend_from_slice(&[0, 0, 0, 1, 0x65, 0x88, 0x84, 0x21]);
        let (cfg, slice) =
            process_decode_unit_inner(&mut p, &idr, true, 200, WIRE_HVCC_AVCC).unwrap();
        assert!(cfg.is_some());
        assert_eq!(cfg.unwrap().flags, FRAME_FLAG_CONFIG | FRAME_FLAG_IDR);
        assert_eq!(slice.unwrap().flags, FRAME_FLAG_IDR);
    }

    #[test]
    fn test_session_gen_isolates_frame_polling_across_restart() {
        use std::sync::{Arc, Barrier};

        let eng = Arc::new(StreamEngine::new());
        let old_gen = 1u64;
        let new_gen = 2u64;
        eng.session_gen.store(old_gen, Ordering::SeqCst);
        eng.reset_queue(old_gen, false);

        // Start a blocked poller for old_gen, then restart to new_gen and push CONFIG + IDR.
        let eng_bg = Arc::clone(&eng);
        let ready = Arc::new(Barrier::new(2));
        let ready_bg = Arc::clone(&ready);
        let old_poller = std::thread::spawn(move || {
            ready_bg.wait();
            eng_bg.poll_frame_for_session(old_gen, 2000)
        });

        ready.wait();
        std::thread::sleep(Duration::from_millis(20));

        eng.session_gen.store(new_gen, Ordering::SeqCst);
        eng.reset_queue(new_gen, false);
        let cfg = EncodedVideoFrame {
            flags: FRAME_FLAG_CONFIG | FRAME_FLAG_IDR | FRAME_FLAG_HEVC,
            width: 1920,
            height: 1080,
            pts_us: 1,
            payload: vec![0, 0, 0, 1, 0x40],
        };
        let idr = EncodedVideoFrame {
            flags: FRAME_FLAG_IDR | FRAME_FLAG_HEVC,
            width: 1920,
            height: 1080,
            pts_us: 2,
            payload: vec![0, 0, 0, 1, 0x26],
        };
        // Stale frame from old_gen must be ignored.
        eng.deliver_frame(
            old_gen,
            EncodedVideoFrame {
                flags: FRAME_FLAG_HEVC,
                width: 1920,
                height: 1080,
                pts_us: 99,
                payload: vec![0, 0, 0, 1, 0x02],
            },
        );
        eng.deliver_frame(new_gen, cfg.clone());
        eng.deliver_frame(new_gen, idr.clone());

        // Old poller must wake up and return None without stealing new_gen's CONFIG/IDR frames.
        assert_eq!(old_poller.join().unwrap(), None);
        assert_eq!(eng.poll_frame_for_session(old_gen, 0), None);
        assert_eq!(eng.poll_frame_for_session(new_gen, 0), Some(cfg));
        assert_eq!(eng.poll_frame_for_session(new_gen, 0), Some(idr));
        assert_eq!(eng.poll_frame_for_session(new_gen, 0), None);
    }
}

#[cfg(test)]
mod connection_trace_tests {
    use super::*;

    #[test]
    fn fast_handshake_survives_one_poll_and_retry_resets_it() {
        let mut trace = ConnectionTrace::new("dial");
        for kind in ["quic", "client_hello", "server_hello", "wait_video", "wait_video", "video"] {
            trace.mark(kind, "");
        }
        assert_eq!(trace.events.len(), 6);
        assert!(trace.events.windows(2).all(|pair| pair[0].ms <= pair[1].ms));
        assert_eq!(trace.events[2].kind, "client_hello");
        assert_eq!(trace.events[3].kind, "server_hello");
        trace = ConnectionTrace::new("pairing");
        assert_eq!(trace.events.len(), 1);
        for _ in 0..50 {
            trace.mark("fallback", "");
            trace.mark("legacy_decode", "RTSP");
        }
        assert_eq!(trace.events.len(), 16);
    }

    #[cfg(not(feature = "moonlight-fallback"))]
    #[test]
    fn app_store_core_only_build_rejects_legacy_moonlight_stream_cleanly() {
        let req = StreamStartRequest {
            host_ip: "127.0.0.1".into(),
            media_http_port: 47989,
            media_https_port: 47984,
            rtsp_port: 48010,
            sidecar_base_url: String::new(),
            trust_token: String::new(),
            device_name: "TestPhone".into(),
            storage_dir: None,
            width: 1920,
            height: 1080,
            fps: 60,
            bitrate_kbps: 20_000,
            chroma444: false,
            virtual_display: false,
            wire_format: WIRE_HVCC_AVCC,
        };
        let gen = start_stream(req);
        assert!(gen > 0);
        let st = stream_status();
        assert_eq!(st.stage, "error");
        assert!(!st.running);
        assert!(!st.core_fallback_recommended);
        assert!(st.status_text.contains("FastDesk"));
    }
}
