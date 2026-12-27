use fastdesk_core_proto::control::{CoreInputEvent, HostCapabilities, StreamSpec};
use fastdesk_core_proto::session::{CoreEncoderSession, CoreFrameSink, CoreMediaBackend, PointerSpot};
use fastdesk_core_proto::wire::{
    VideoCodec, VideoFrameMeta, VIDEO_FLAG_BIT_DEPTH_10, VIDEO_FLAG_CHROMA_444,
    VIDEO_FLAG_FULL_RANGE, VIDEO_FLAG_KEYFRAME,
};
use fastdesk_host_proto::control::HostInputEvent;
use fastdesk_host_proto::rtsp::NegotiatedStreamParams;
use fastdesk_host_proto::video_rtp::MediaRtpSender;
use fastdesk_host_proto::{
    HostMediaBackend, NativeHostHandle, SCM_H264, SCM_HEVC, SCM_HEVC_MAIN10, SCM_HEVC_REXT10_444,
};
use fastdesk_proto::{DisplayMode, OsKind, RemoteDisplayInfo};
#[cfg(target_os = "macos")]
use std::ffi::{c_char, c_void};
use std::sync::Arc;
#[cfg(target_os = "macos")]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

pub const DEFAULT_MAC_HOST_PORT: u16 = fastdesk_host_proto::DEFAULT_NATIVE_HOST_PORT;

/// Fit requested encode dimensions to the target Mac display's exact aspect ratio (even dimensions,
/// never upscaling above native pixels, and capped safely to `max_w x max_h` e.g. 3840x2400 HEVC
/// or 2560x1600 H.264) so cross-aspect clients (e.g. 16:9 Windows -> 16:10 Mac) never get baked-in
/// black pillarboxes or 4-sided windowboxing.
fn fit_aspect_even(
    req_w: u32,
    req_h: u32,
    disp_w: u32,
    disp_h: u32,
    max_w: u32,
    max_h: u32,
) -> (u32, u32) {
    let cap_w = (max_w & !1).max(64);
    let cap_h = (max_h & !1).max(64);
    if disp_w < 64 || disp_h < 64 {
        let w = (if req_w == 0 { 1920 } else { req_w }.clamp(640, cap_w)) & !1;
        let h = (if req_h == 0 { 1080 } else { req_h }.clamp(480, cap_h)) & !1;
        return (w.max(64), h.max(64));
    }
    let eff_req_w = if req_w == 0 { disp_w } else { req_w.max(640) };
    let eff_req_h = if req_h == 0 { disp_h } else { req_h.max(480) };
    let box_w = eff_req_w.min(disp_w).min(cap_w) as f64;
    let box_h = eff_req_h.min(disp_h).min(cap_h) as f64;
    let scale = (box_w / disp_w as f64).min(box_h / disp_h as f64).min(1.0);
    let out_w = ((((disp_w as f64 * scale) / 2.0).round() as u32) * 2).clamp(64, cap_w);
    let out_h = ((((disp_h as f64 * scale) / 2.0).round() as u32) * 2).clamp(64, cap_h);
    (out_w, out_h)
}

#[cfg(target_os = "macos")]
unsafe fn send_mac_special_combo(combo_id: u8) {
    fd_host_mac_reset_input();
    match combo_id {
        // 0 = Ctrl+Alt+Del / 1 = Task Manager -> Cmd+Opt+Esc (Force Quit) on macOS
        0 | 1 => {
            fd_host_mac_key(0x5B, true, 0x08);  // Left Cmd down
            fd_host_mac_key(0xA4, true, 0x0C);  // Left Opt down
            fd_host_mac_key(0x1B, true, 0x0C);  // Esc down
            fd_host_mac_key(0x1B, false, 0x0C); // Esc up
            fd_host_mac_key(0xA4, false, 0x08); // Left Opt up
            fd_host_mac_key(0x5B, false, 0x00); // Left Cmd up
        }
        // 2 = Show Desktop -> F11 on macOS
        2 => {
            fd_host_mac_key(0x7A, true, 0x00);  // F11 down
            fd_host_mac_key(0x7A, false, 0x00); // F11 up
        }
        // 3 = Lock Screen -> Ctrl+Cmd+Q on macOS
        3 => {
            fd_host_mac_key(0xA2, true, 0x02);  // Left Ctrl down
            fd_host_mac_key(0x5B, true, 0x0A);  // Left Cmd down
            fd_host_mac_key(0x51, true, 0x0A);  // Q down
            fd_host_mac_key(0x51, false, 0x0A); // Q up
            fd_host_mac_key(0x5B, false, 0x02); // Left Cmd up
            fd_host_mac_key(0xA2, false, 0x00); // Left Ctrl up
        }
        _ => {}
    }
}

#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy)]
struct FdMacDisplayInfo {
    display_id: u32,
    name: [c_char; 128],
    width: i32,
    height: i32,
    fps: i32,
    left: i32,
    top: i32,
    is_primary: i32,
}

#[cfg(target_os = "macos")]
impl Default for FdMacDisplayInfo {
    fn default() -> Self {
        Self {
            display_id: 0,
            name: [0; 128],
            width: 0,
            height: 0,
            fps: 60,
            left: 0,
            top: 0,
            is_primary: 0,
        }
    }
}

#[cfg(target_os = "macos")]
extern "C" {
    fn fd_host_mac_capture_start(
        width: i32,
        height: i32,
        fps: i32,
        bitrate_kbps: i32,
        codec_mode: i32,
        video_cb: extern "C" fn(*mut c_void, *const u8, usize, bool, u32, u16),
        audio_cb: extern "C" fn(*mut c_void, *const u8, usize),
        ctx: *mut c_void,
    ) -> *mut c_void;
    fn fd_host_mac_capture_start_ex(
        width: i32,
        height: i32,
        fps: i32,
        bitrate_kbps: i32,
        codec_mode: i32,
        target_display_id: u32,
        capture_audio: bool,
        video_cb: extern "C" fn(*mut c_void, *const u8, usize, bool, u32, u16),
        audio_cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
        ctx: *mut c_void,
    ) -> *mut c_void;
    fn fd_host_mac_list_displays(out_arr: *mut FdMacDisplayInfo, max_count: i32) -> i32;
    fn fd_host_mac_capture_force_idr(handle: *mut c_void);
    fn fd_host_mac_capture_set_bitrate(handle: *mut c_void, bitrate_kbps: i32);
    fn fd_host_mac_capture_stop(handle: *mut c_void);
    fn fd_host_mac_probe_hevc444() -> bool;
    fn fd_host_mac_has_screen_permission() -> bool;
    fn fd_host_mac_has_accessibility_permission() -> bool;
    fn fd_host_mac_mic_start(
        out_name: *mut c_char,
        out_name_cap: usize,
        out_err: *mut c_char,
        out_err_cap: usize,
    ) -> i32;
    fn fd_host_mac_mic_push(
        sample_rate: u32,
        channels: u8,
        pcm: *const i16,
        sample_count: usize,
    );
    fn fd_host_mac_mic_stop();

    fn fd_host_mac_vdisplay_supported() -> bool;
    fn fd_host_mac_vdisplay_id() -> u32;
    fn fd_host_mac_vdisplay_is_mirroring() -> bool;
    fn fd_host_mac_vdisplay_saved_physical(out_arr: *mut FdMacDisplayInfo, max_count: i32) -> i32;
    fn fd_host_mac_vdisplay_ensure(width: i32, height: i32, fps: i32, mirror_physical: bool) -> u32;
    fn fd_host_mac_vdisplay_teardown();
    fn fd_host_mac_vdisplay_schedule_teardown(delay_ms: u32);

    fn fd_host_mac_mouse_move_abs_for_display(
        display_id: u32,
        x: i16,
        y: i16,
        ref_w: i16,
        ref_h: i16,
    );
    fn fd_host_mac_mouse_move_abs(x: i16, y: i16, ref_w: i16, ref_h: i16);
    fn fd_host_mac_mouse_move_rel_for_display(
        display_id: u32,
        dx: i16,
        dy: i16,
        ref_w: i32,
        ref_h: i32,
    );
    fn fd_host_mac_mouse_move_rel(dx: i16, dy: i16);
    fn fd_host_mac_mouse_button(ml_button: u8, down: bool);
    fn fd_host_mac_scroll(vertical: i16, horizontal: i16);
    fn fd_host_mac_key(vk: u16, down: bool, ml_mods: u8);
    fn fd_host_mac_reset_input();
    #[allow(clippy::too_many_arguments)]
    fn fd_host_mac_pointer(
        display: u32, left: *mut f64, top: *mut f64, width: *mut f64, height: *mut f64,
        x: *mut f64, y: *mut f64, cx: *mut f64, cy: *mut f64,
    ) -> i32;
}

#[cfg(target_os = "macos")]
struct CaptureHandle {
    raw: *mut c_void,
    _media_keepalive: Arc<MediaRtpSender>,
}

#[cfg(target_os = "macos")]
unsafe impl Send for CaptureHandle {}
#[cfg(target_os = "macos")]
unsafe impl Sync for CaptureHandle {}

#[cfg(target_os = "macos")]
impl Drop for CaptureHandle {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { fd_host_mac_capture_stop(self.raw) };
            self.raw = std::ptr::null_mut();
        }
    }
}

#[cfg(target_os = "macos")]
extern "C" fn on_encoded_video_frame(
    ctx: *mut c_void,
    data: *const u8,
    len: usize,
    is_idr: bool,
    pts_90khz: u32,
    encode_tenths_ms: u16,
) {
    if ctx.is_null() || data.is_null() || len == 0 {
        return;
    }
    let sender = unsafe { &*(ctx as *const MediaRtpSender) };
    let slice = unsafe { std::slice::from_raw_parts(data, len) };
    sender.send_video_frame(slice, is_idr, pts_90khz, encode_tenths_ms);
}

#[cfg(target_os = "macos")]
extern "C" fn on_encoded_audio_frame(ctx: *mut c_void, data: *const u8, len: usize) {
    if ctx.is_null() || data.is_null() || len == 0 {
        return;
    }
    let sender = unsafe { &*(ctx as *const MediaRtpSender) };
    let slice = unsafe { std::slice::from_raw_parts(data, len) };
    sender.send_audio_opus_frame(slice);
}

struct MacMediaBackend {
    codec_mask: u32,
    #[cfg(target_os = "macos")]
    capture_slot: Mutex<Option<CaptureHandle>>,
}

impl MacMediaBackend {
    fn new() -> Self {
        #[cfg(target_os = "macos")]
        let supports_444 = unsafe { fd_host_mac_probe_hevc444() };
        #[cfg(not(target_os = "macos"))]
        let supports_444 = false;

        let codec_mask = SCM_H264
            | SCM_HEVC
            | SCM_HEVC_MAIN10
            | if supports_444 { SCM_HEVC_REXT10_444 } else { 0 };
        Self {
            codec_mask,
            #[cfg(target_os = "macos")]
            capture_slot: Mutex::new(None),
        }
    }
}

impl HostMediaBackend for MacMediaBackend {
    fn codec_mask(&self) -> u32 {
        self.codec_mask
    }

    fn check_ready(&self) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        if !unsafe { fd_host_mac_has_screen_permission() } {
            return Err(
                "目标 Mac 尚未授予「屏幕录制」权限，请在 Mac 上打开系统设置 → 隐私与安全性 → 屏幕录制，勾选 FastDesk 并重启应用"
                    .into(),
            );
        }
        Ok(())
    }

    fn start_stream(&self, params: NegotiatedStreamParams, media_tx: Arc<MediaRtpSender>) {
        #[cfg(target_os = "macos")]
        {
            // Take & drop any previous CaptureHandle outside the lock to prevent AB-BA deadlock
            // with force_idr() invoked from in-flight encoder callbacks.
            let old = self
                .capture_slot
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            drop(old);
            let ctx_ptr = Arc::as_ptr(&media_tx) as *mut c_void;
            let raw = unsafe {
                fd_host_mac_capture_start(
                    params.width as i32,
                    params.height as i32,
                    params.fps as i32,
                    params.bitrate_kbps as i32,
                    params.codec_mode,
                    on_encoded_video_frame,
                    on_encoded_audio_frame,
                    ctx_ptr,
                )
            };
            if !raw.is_null() {
                let mut g = self.capture_slot.lock().unwrap_or_else(|e| e.into_inner());
                *g = Some(CaptureHandle {
                    raw,
                    _media_keepalive: media_tx,
                });
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (params, media_tx);
        }
    }

    fn force_idr(&self) {
        #[cfg(target_os = "macos")]
        if let Ok(g) = self.capture_slot.lock() {
            if let Some(ref h) = *g {
                unsafe { fd_host_mac_capture_force_idr(h.raw) };
            }
        }
    }

    fn stop_stream(&self) {
        #[cfg(target_os = "macos")]
        {
            let old = self.capture_slot.lock().ok().and_then(|mut g| g.take());
            drop(old);
        }
    }

    fn inject_input(&self, event: HostInputEvent) {
        #[cfg(target_os = "macos")]
        unsafe {
            match event {
                HostInputEvent::MouseMoveAbs { x, y, ref_w, ref_h } => {
                    fd_host_mac_mouse_move_abs(x, y, ref_w, ref_h);
                }
                HostInputEvent::MouseMoveRel { dx, dy } => {
                    fd_host_mac_mouse_move_rel(dx, dy);
                }
                HostInputEvent::MouseButton { ml_button, down } => {
                    fd_host_mac_mouse_button(ml_button, down);
                }
                HostInputEvent::Scroll { vertical, horizontal } => {
                    fd_host_mac_scroll(vertical, horizontal);
                }
                HostInputEvent::Key { vk, down, ml_mods } => {
                    fd_host_mac_key(vk, down, ml_mods);
                }
                HostInputEvent::Reset => {
                    fd_host_mac_reset_input();
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = event;
    }
}

pub fn has_screen_recording_permission() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        fd_host_mac_has_screen_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

pub fn has_accessibility_permission() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        fd_host_mac_has_accessibility_permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

pub struct MacHostHandle(NativeHostHandle);

impl MacHostHandle {
    pub fn start(hostname: String, base_port: u16) -> Result<Self, String> {
        Self::start_with_pin_token(hostname, base_port, None)
    }

    pub fn start_with_pin_token(
        hostname: String,
        base_port: u16,
        pin_token: Option<String>,
    ) -> Result<Self, String> {
        let backend = Arc::new(MacMediaBackend::new());
        Ok(Self(NativeHostHandle::start_with_pin_token(
            hostname,
            base_port,
            pin_token,
            backend,
        )?))
    }

    pub fn approve_pin(&self, pin: &str) {
        self.0.approve_pin(pin);
    }

    pub fn media_port(&self) -> u16 {
        self.0.media_port()
    }

    pub fn codec_mask(&self) -> u32 {
        self.0.codec_mask()
    }
}

// ================= FastDesk Core v1 Native Backend (Single-QUIC, Live Bitrate) =================

#[cfg(target_os = "macos")]
struct CoreMacCallbackCtx {
    sink: CoreFrameSink,
    codec: VideoCodec,
    base_flags: u8,
}

#[cfg(target_os = "macos")]
extern "C" fn on_core_video_frame(
    ctx: *mut c_void,
    data: *const u8,
    len: usize,
    is_idr: bool,
    pts_90khz: u32,
    _encode_tenths_ms: u16,
) {
    if ctx.is_null() || data.is_null() || len == 0 {
        return;
    }
    let cb = unsafe { &*(ctx as *const CoreMacCallbackCtx) };
    let slice = unsafe { std::slice::from_raw_parts(data, len) };
    let flags = cb.base_flags | if is_idr { VIDEO_FLAG_KEYFRAME } else { 0 };
    let ts_us = ((pts_90khz as u64) * 1_000_000 / 90_000) as u32;
    let _ = cb.sink.send_video_frame(
        VideoFrameMeta {
            frame_id: 0,
            codec: cb.codec,
            flags,
            capture_ts_us: ts_us,
        },
        slice,
    );
}

#[cfg(target_os = "macos")]
extern "C" fn on_core_audio_frame(ctx: *mut c_void, data: *const u8, len: usize) {
    if ctx.is_null() || data.is_null() || len == 0 {
        return;
    }
    let cb = unsafe { &*(ctx as *const CoreMacCallbackCtx) };
    let slice = unsafe { std::slice::from_raw_parts(data, len) };
    let _ = cb
        .sink
        .send_audio_packet(48_000, 0, bytes::Bytes::copy_from_slice(slice));
}

#[cfg(target_os = "macos")]
fn list_mac_displays() -> Vec<RemoteDisplayInfo> {
    let mut arr = [FdMacDisplayInfo::default(); 16];
    let n = unsafe { fd_host_mac_list_displays(arr.as_mut_ptr(), arr.len() as i32) };
    let vdisp_id = unsafe { fd_host_mac_vdisplay_id() };
    let mut out = Vec::with_capacity(n.max(0) as usize);
    for item in arr.iter().take(n.max(0) as usize) {
        let bytes: Vec<u8> = item
            .name
            .iter()
            .take_while(|&&c| c != 0)
            .map(|&c| c as u8)
            .collect();
        let raw_name = String::from_utf8_lossy(&bytes).trim().to_string();
        let is_virtual = vdisp_id != 0 && item.display_id == vdisp_id;
        out.push(RemoteDisplayInfo {
            id: format!("cg:{}", item.display_id),
            name: if is_virtual {
                "虚拟显示器".into()
            } else if raw_name.is_empty() {
                format!("显示器 {}", out.len() + 1)
            } else {
                raw_name
            },
            width: item.width.max(320) as u32,
            height: item.height.max(240) as u32,
            fps: item.fps.clamp(30, 240) as u32,
            left: item.left,
            top: item.top,
            is_primary: item.is_primary != 0,
            is_virtual,
            enabled: true,
        });
    }
    if unsafe { fd_host_mac_vdisplay_is_mirroring() } {
        let mut saved = [FdMacDisplayInfo::default(); 16];
        let sn = unsafe { fd_host_mac_vdisplay_saved_physical(saved.as_mut_ptr(), saved.len() as i32) };
        for item in saved.iter().take(sn.max(0) as usize) {
            let sid = format!("cg:{}", item.display_id);
            if out.iter().any(|d| d.id == sid) {
                continue;
            }
            let bytes: Vec<u8> = item
                .name
                .iter()
                .take_while(|&&c| c != 0)
                .map(|&c| c as u8)
                .collect();
            let raw_name = String::from_utf8_lossy(&bytes).trim().to_string();
            out.push(RemoteDisplayInfo {
                id: sid,
                name: if raw_name.is_empty() {
                    format!("显示器 {}", out.len() + 1)
                } else {
                    raw_name
                },
                width: item.width.max(320) as u32,
                height: item.height.max(240) as u32,
                fps: item.fps.clamp(30, 240) as u32,
                left: item.left,
                top: item.top,
                is_primary: item.is_primary != 0,
                is_virtual: false,
                enabled: false,
            });
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn parse_cg_display_id(id: Option<&str>) -> u32 {
    let Some(s) = id else { return 0 };
    let trimmed = s.trim();
    if let Some(rest) = trimmed.strip_prefix("cg:") {
        rest.parse::<u32>().unwrap_or(0)
    } else {
        trimmed.parse::<u32>().unwrap_or(0)
    }
}

#[cfg(target_os = "macos")]
struct MacInputCmd {
    display_id: Option<u32>,
    ref_size: Option<(u32, u32)>,
    event: CoreInputEvent,
}

#[cfg(target_os = "macos")]
unsafe fn inject_mac_input_cmd(cmd: &MacInputCmd) {
    match cmd.event {
        CoreInputEvent::MouseMoveAbs { x, y, ref_w, ref_h } => {
            if let Some(did) = cmd.display_id {
                fd_host_mac_mouse_move_abs_for_display(did, x, y, ref_w as i16, ref_h as i16);
            } else {
                fd_host_mac_mouse_move_abs(x, y, ref_w as i16, ref_h as i16);
            }
        }
        CoreInputEvent::MouseMoveRel { dx, dy } => {
            let (rw, rh) = cmd.ref_size.unwrap_or((0, 0));
            fd_host_mac_mouse_move_rel_for_display(
                cmd.display_id.unwrap_or(0),
                dx,
                dy,
                rw as i32,
                rh as i32,
            );
        }
        CoreInputEvent::MouseButton { button, down } => {
            fd_host_mac_mouse_button(button, down);
        }
        CoreInputEvent::MouseScroll { vertical, horizontal } => {
            fd_host_mac_scroll(vertical, horizontal);
        }
        CoreInputEvent::Key { vk, down, mods, .. } => {
            fd_host_mac_key(vk, down, mods);
        }
        CoreInputEvent::SpecialCombo { combo_id } => {
            send_mac_special_combo(combo_id);
        }
        CoreInputEvent::ResetInput => {
            fd_host_mac_reset_input();
        }
    }
}

#[cfg(target_os = "macos")]
fn spawn_mac_input_worker() -> std::sync::mpsc::Sender<MacInputCmd> {
    let (tx, rx) = std::sync::mpsc::channel::<MacInputCmd>();
    let _ = std::thread::Builder::new()
        .name("fastdesk-mac-input".into())
        .spawn(move || {
            use fastdesk_core_proto::input_queue::{coalesce_host_queue, HostInputPacer};
            use std::collections::VecDeque;
            use std::time::Instant;

            let mut queue: VecDeque<MacInputCmd> = VecDeque::with_capacity(64);
            let mut pacer = HostInputPacer::default();

            let coalesce_mac = |q: &mut VecDeque<MacInputCmd>| {
                coalesce_host_queue(
                    q,
                    |cmd| match cmd.event {
                        CoreInputEvent::MouseMoveAbs { .. } if cmd.display_id.is_some() => {
                            CoreInputEvent::ResetInput
                        }
                        other => other,
                    },
                    |dst, ev| {
                        dst.event = ev;
                    },
                );
            };

            while let Ok(first) = rx.recv() {
                queue.push_back(first);
                while let Ok(more) = rx.try_recv() {
                    queue.push_back(more);
                    if queue.len() >= 256 {
                        break;
                    }
                }
                coalesce_mac(&mut queue);

                while let Some(cmd) = queue.pop_front() {
                    let delay = pacer.delay_before_event(&cmd.event, queue.len(), Instant::now());
                    if !delay.is_zero() {
                        std::thread::sleep(delay);
                        while let Ok(more) = rx.try_recv() {
                            queue.push_back(more);
                            if queue.len() >= 256 {
                                break;
                            }
                        }
                        coalesce_mac(&mut queue);
                    }
                    let now = Instant::now();
                    unsafe { inject_mac_input_cmd(&cmd) };
                    pacer.record_injected(&cmd.event, now);
                }
            }
        });
    tx
}

#[cfg(target_os = "macos")]
const KEEP_DISPLAY_MS: u32 = 10_000;

#[cfg(target_os = "macos")]
struct MacCoreEncoderSession {
    reconfig_lock: Mutex<()>,
    stopped: AtomicBool,
    raw: Mutex<*mut c_void>,
    ctx_keepalive: Arc<CoreMacCallbackCtx>,
    codec_mode: i32,
    bitrate_kbps: Mutex<u32>,
    active_cg_id: Mutex<u32>,
    cur_mode: Mutex<DisplayMode>,
    cur_dims: Mutex<(u32, u32, u32)>,
    capture_audio: bool,
    input_tx: std::sync::mpsc::Sender<MacInputCmd>,
    mic_owned: AtomicBool,
}

#[cfg(target_os = "macos")]
unsafe impl Send for MacCoreEncoderSession {}
#[cfg(target_os = "macos")]
unsafe impl Sync for MacCoreEncoderSession {}

#[cfg(target_os = "macos")]
impl CoreEncoderSession for MacCoreEncoderSession {
    fn set_bitrate(&self, bitrate_kbps: u32) -> Result<(), String> {
        if let Ok(mut b) = self.bitrate_kbps.lock() {
            *b = bitrate_kbps;
        }
        let g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
        if !g.is_null() {
            unsafe { fd_host_mac_capture_set_bitrate(*g, bitrate_kbps as i32) };
            Ok(())
        } else {
            Err("capture session stopped".into())
        }
    }

    fn force_idr(&self) {
        let g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
        if !g.is_null() {
            unsafe { fd_host_mac_capture_force_idr(*g) };
        }
    }

    fn pointer(&self) -> Option<PointerSpot> {
        let id = self.active_cg_id.lock().map(|g| *g).unwrap_or(0);
        let (mut l, mut t, mut w, mut h) = (0.0, 0.0, 0.0, 0.0);
        let (mut x, mut y, mut cx, mut cy) = (0.0, 0.0, 0.0, 0.0);
        let found = unsafe {
            fd_host_mac_pointer(id, &mut l, &mut t, &mut w, &mut h, &mut x, &mut y, &mut cx, &mut cy)
        };
        if found == 0 {
            return None;
        }
        let area = (l, t, w, h);
        Some(PointerSpot {
            at: PointerSpot::fraction((x, y), area)?,
            caret: if found > 1 { PointerSpot::fraction((cx, cy), area) } else { None },
        })
    }

    fn active_display_id(&self) -> String {
        let id = self.active_cg_id.lock().map(|g| *g).unwrap_or(0);
        if id != 0 {
            format!("cg:{id}")
        } else {
            list_mac_displays()
                .into_iter()
                .find(|d| d.is_primary)
                .map(|d| d.id)
                .unwrap_or_default()
        }
    }

    fn handle_input(&self, ev: CoreInputEvent) -> bool {
        match ev {
            CoreInputEvent::MouseMoveAbs { .. } => {
                let did = self.active_cg_id.lock().map(|g| *g).unwrap_or(0);
                let _ = self.input_tx.send(MacInputCmd {
                    display_id: Some(did),
                    ref_size: None,
                    event: ev,
                });
                true
            }
            CoreInputEvent::MouseMoveRel { .. } => {
                let did = self.active_cg_id.lock().map(|g| *g).unwrap_or(0);
                let (w, h, _) = self.cur_dims.lock().map(|g| *g).unwrap_or((0, 0, 0));
                let _ = self.input_tx.send(MacInputCmd {
                    display_id: Some(did),
                    ref_size: (w > 0 && h > 0).then_some((w, h)),
                    event: ev,
                });
                true
            }
            _ => false,
        }
    }

    fn set_display(
        &self,
        width: u32,
        height: u32,
        fps: u32,
        display_mode: DisplayMode,
        dpi_percent: Option<u32>,
        target_display_id: Option<String>,
    ) -> Result<(u32, u32, u32, DisplayMode, Option<u32>, String, Vec<RemoteDisplayInfo>), String> {
        let _reconfig = self.reconfig_lock.lock().unwrap_or_else(|e| e.into_inner());
        if self.stopped.load(Ordering::Acquire) {
            return Err("capture session stopped".into());
        }

        let prev_mode = self.cur_mode.lock().map(|g| *g).unwrap_or(DisplayMode::Physical);
        let wanted_cg = parse_cg_display_id(target_display_id.as_deref());
        let cur_cg = self.active_cg_id.lock().map(|g| *g).unwrap_or(0);
        let enc_fps = fps.clamp(30, 120);

        let (eff_mode, vid) = if display_mode.uses_virtual_display() && unsafe { fd_host_mac_vdisplay_supported() } {
            let mirror = display_mode == DisplayMode::SuperScreen;
            let v = unsafe { fd_host_mac_vdisplay_ensure(width as i32, height as i32, enc_fps as i32, mirror) };
            if v != 0 {
                (display_mode, v)
            } else {
                (DisplayMode::Physical, 0)
            }
        } else {
            unsafe { fd_host_mac_vdisplay_teardown() };
            (DisplayMode::Physical, 0)
        };

        let displays = list_mac_displays();
        let eff_cg = if eff_mode == DisplayMode::SuperScreen && vid != 0 {
            vid
        } else if eff_mode == DisplayMode::VirtualExtended && vid != 0 && wanted_cg == 0 {
            vid
        } else if wanted_cg != 0 {
            wanted_cg
        } else if cur_cg != 0 {
            cur_cg
        } else {
            vid
        };

        if eff_cg != 0
            && !displays.is_empty()
            && !displays
                .iter()
                .any(|d| parse_cg_display_id(Some(&d.id)) == eff_cg)
        {
            if should_error_missing_target_display(wanted_cg, prev_mode, eff_mode) {
                if eff_mode != prev_mode && !prev_mode.uses_virtual_display() {
                    unsafe { fd_host_mac_vdisplay_teardown() };
                }
                return Err(format!("目标 macOS 显示器 cg:{wanted_cg} 不存在或已断开"));
            }
        }

        let target_disp = if eff_cg != 0 {
            displays
                .iter()
                .find(|d| parse_cg_display_id(Some(&d.id)) == eff_cg)
        } else {
            None
        }
        .or_else(|| displays.iter().find(|d| d.is_primary))
        .or_else(|| displays.first());

        let resolved_cg = target_disp
            .map(|d| parse_cg_display_id(Some(&d.id)))
            .filter(|&id| id != 0)
            .unwrap_or(eff_cg);
        let (disp_w, disp_h) = target_disp.map(|d| (d.width, d.height)).unwrap_or((0, 0));
        let (max_w, max_h) = if self.codec_mode != 0 {
            (3840u32, 2400u32)
        } else {
            (2560u32, 1600u32)
        };
        let (enc_w, enc_h) = fit_aspect_even(width, height, disp_w, disp_h, max_w, max_h);
        let br = self.bitrate_kbps.lock().map(|g| *g).unwrap_or(40_000);
        let (prev_w, prev_h, prev_fps) = self
            .cur_dims
            .lock()
            .map(|g| *g)
            .unwrap_or((enc_w, enc_h, enc_fps));

        // Take old capture pointer and DROP `self.raw` guard BEFORE stopping SCStream/VT so
        // in-flight VT callbacks calling `force_idr()` can never AB-BA deadlock on `self.raw`.
        let old_ptr = {
            let mut g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
            let ptr = *g;
            *g = std::ptr::null_mut();
            ptr
        };
        if !old_ptr.is_null() {
            unsafe { fd_host_mac_capture_stop(old_ptr) };
        }

        let next = unsafe {
            fd_host_mac_capture_start_ex(
                enc_w as i32,
                enc_h as i32,
                enc_fps as i32,
                br as i32,
                self.codec_mode,
                resolved_cg,
                self.capture_audio,
                on_core_video_frame,
                if self.capture_audio {
                    Some(on_core_audio_frame)
                } else {
                    None
                },
                Arc::as_ptr(&self.ctx_keepalive) as *mut c_void,
            )
        };
        if next.is_null() {
            // Roll back cleanly to the previously active display so the session stays alive.
            let rb = unsafe {
                fd_host_mac_capture_start_ex(
                    prev_w as i32,
                    prev_h as i32,
                    prev_fps as i32,
                    br as i32,
                    self.codec_mode,
                    cur_cg,
                    self.capture_audio,
                    on_core_video_frame,
                    if self.capture_audio {
                        Some(on_core_audio_frame)
                    } else {
                        None
                    },
                    Arc::as_ptr(&self.ctx_keepalive) as *mut c_void,
                )
            };
            if !rb.is_null() {
                let mut g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
                *g = rb;
            }
            return Err("切换 macOS 显示器失败".into());
        }

        {
            let mut g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
            *g = next;
        }
        if let Ok(mut cg) = self.active_cg_id.lock() {
            *cg = resolved_cg;
        }
        if let Ok(mut m) = self.cur_mode.lock() {
            *m = eff_mode;
        }
        if let Ok(mut dims) = self.cur_dims.lock() {
            *dims = (enc_w, enc_h, enc_fps);
        }
        let resolved_id = if resolved_cg != 0 {
            format!("cg:{resolved_cg}")
        } else {
            displays
                .iter()
                .find(|d| d.is_primary)
                .or_else(|| displays.first())
                .map(|d| d.id.clone())
                .unwrap_or_default()
        };
        Ok((
            enc_w,
            enc_h,
            enc_fps,
            eff_mode,
            dpi_percent,
            resolved_id,
            displays,
        ))
    }

    fn set_privacy_screen(&self, _enabled: bool) -> Result<(), String> {
        Ok(())
    }

    fn set_microphone(&self, enabled: bool) -> Result<String, String> {
        if enabled {
            let mut name = [0 as c_char; 256];
            let mut err = [0 as c_char; 512];
            let ok = unsafe {
                fd_host_mac_mic_start(name.as_mut_ptr(), name.len(), err.as_mut_ptr(), err.len())
            };
            if ok != 0 {
                self.mic_owned.store(true, Ordering::Release);
                let s = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) }
                    .to_string_lossy()
                    .into_owned();
                Ok(s)
            } else {
                let msg = unsafe { std::ffi::CStr::from_ptr(err.as_ptr()) }
                    .to_string_lossy()
                    .into_owned();
                Err(if msg.is_empty() {
                    "无法启动虚拟麦克风".into()
                } else {
                    msg
                })
            }
        } else {
            if self.mic_owned.swap(false, Ordering::AcqRel) {
                unsafe { fd_host_mac_mic_stop() };
            }
            Ok(String::new())
        }
    }

    fn push_mic_audio(&self, sample_rate: u32, channels: u8, pcm16: &[i16]) {
        if self.mic_owned.load(Ordering::Acquire) && !pcm16.is_empty() {
            unsafe {
                fd_host_mac_mic_push(sample_rate, channels, pcm16.as_ptr(), pcm16.len());
            }
        }
    }

    fn stop(&self) {
        let _reconfig = self.reconfig_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.stopped.store(true, Ordering::Release);
        if self.mic_owned.swap(false, Ordering::AcqRel) {
            unsafe { fd_host_mac_mic_stop() };
        }
        // Take old capture pointer and DROP `self.raw` guard BEFORE calling `fd_host_mac_capture_stop`
        // to break the AB-BA deadlock with in-flight VT callbacks invoking `force_idr()`.
        let old_ptr = {
            let mut g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
            let ptr = *g;
            *g = std::ptr::null_mut();
            ptr
        };
        if !old_ptr.is_null() {
            unsafe { fd_host_mac_capture_stop(old_ptr) };
        }
        unsafe { fd_host_mac_vdisplay_teardown() };
    }

    fn stop_keeping_display(&self) {
        let _reconfig = self.reconfig_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.stopped.store(true, Ordering::Release);
        if self.mic_owned.swap(false, Ordering::AcqRel) {
            unsafe { fd_host_mac_mic_stop() };
        }
        let old_ptr = {
            let mut g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
            let ptr = *g;
            *g = std::ptr::null_mut();
            ptr
        };
        if !old_ptr.is_null() {
            unsafe { fd_host_mac_capture_stop(old_ptr) };
        }
        let uses_virtual = self.cur_mode.lock().map(|g| g.uses_virtual_display()).unwrap_or(false);
        if uses_virtual {
            unsafe { fd_host_mac_vdisplay_schedule_teardown(KEEP_DISPLAY_MS) };
        } else {
            unsafe { fd_host_mac_vdisplay_teardown() };
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for MacCoreEncoderSession {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Native macOS ScreenCaptureKit + VideoToolbox backend plugged directly into `fastdesk-core-proto`.
pub struct MacCoreBackend {
    hostname: String,
    supports_444: bool,
    #[cfg(target_os = "macos")]
    input_tx: std::sync::mpsc::Sender<MacInputCmd>,
}

impl MacCoreBackend {
    pub fn new(hostname: String) -> Self {
        #[cfg(target_os = "macos")]
        let supports_444 = unsafe { fd_host_mac_probe_hevc444() };
        #[cfg(not(target_os = "macos"))]
        let supports_444 = false;
        Self {
            hostname,
            supports_444,
            #[cfg(target_os = "macos")]
            input_tx: spawn_mac_input_worker(),
        }
    }
}

impl CoreMediaBackend for MacCoreBackend {
    fn host_name(&self) -> String {
        self.hostname.clone()
    }

    fn host_os(&self) -> OsKind {
        OsKind::MacOS
    }

    fn capabilities(&self) -> HostCapabilities {
        #[cfg(target_os = "macos")]
        let supports_virtual_display = unsafe { fd_host_mac_vdisplay_supported() };
        #[cfg(not(target_os = "macos"))]
        let supports_virtual_display = false;
        HostCapabilities {
            codecs: vec![VideoCodec::Hevc, VideoCodec::H264],
            supports_444: self.supports_444,
            supports_10bit: true,
            supports_virtual_display,
            supports_privacy_screen: false,
            supports_dynamic_bitrate: true,
            supports_vfr: true,
            supports_input_seq: true,
            supports_clipboard: true,
            supports_pointer: true,
            supports_microphone: true,
        }
    }

    fn list_displays(&self) -> Vec<RemoteDisplayInfo> {
        #[cfg(target_os = "macos")]
        {
            list_mac_displays()
        }
        #[cfg(not(target_os = "macos"))]
        {
            Vec::new()
        }
    }

    fn start_session(
        &self,
        spec: StreamSpec,
        sink: CoreFrameSink,
    ) -> Result<(StreamSpec, Box<dyn CoreEncoderSession>), String> {
        #[cfg(target_os = "macos")]
        {
            if !unsafe { fd_host_mac_has_screen_permission() } {
                return Err(
                    "目标 Mac 尚未授予「屏幕录制」权限，请在系统设置 → 隐私与安全性 → 屏幕录制中勾选 FastDesk"
                        .into(),
                );
            }
            let use_hevc = spec.codec != VideoCodec::H264;
            let use_444 = use_hevc && spec.chroma444 && self.supports_444;
            let use_10bit = use_hevc && (spec.ten_bit || use_444);
            let codec_mode = if !use_hevc {
                0
            } else if use_444 {
                3
            } else if use_10bit {
                2
            } else {
                1
            };
            let codec = if use_hevc {
                VideoCodec::Hevc
            } else {
                VideoCodec::H264
            };
            let mut base_flags = VIDEO_FLAG_FULL_RANGE;
            if use_444 {
                base_flags |= VIDEO_FLAG_CHROMA_444;
            }
            if use_10bit {
                base_flags |= VIDEO_FLAG_BIT_DEPTH_10;
            }

            let ctx = Arc::new(CoreMacCallbackCtx {
                sink,
                codec,
                base_flags,
            });
            let enc_fps = spec.fps.clamp(30, 120);
            let want_virtual = !spec.secondary_display
                && spec.display_mode.uses_virtual_display()
                && unsafe { fd_host_mac_vdisplay_supported() };
            let (eff_mode, vid) = if want_virtual {
                let mirror = spec.display_mode == DisplayMode::SuperScreen;
                let v = unsafe {
                    fd_host_mac_vdisplay_ensure(
                        spec.width as i32,
                        spec.height as i32,
                        enc_fps as i32,
                        mirror,
                    )
                };
                if v != 0 {
                    (spec.display_mode, v)
                } else {
                    (DisplayMode::Physical, 0)
                }
            } else {
                if !spec.secondary_display {
                    unsafe { fd_host_mac_vdisplay_teardown() };
                }
                (DisplayMode::Physical, 0)
            };

            let displays = list_mac_displays();
            let target_cg = if eff_mode == DisplayMode::SuperScreen && vid != 0 {
                vid
            } else if eff_mode == DisplayMode::VirtualExtended && vid != 0 && parse_cg_display_id(spec.target_display_id.as_deref()) == 0 {
                vid
            } else {
                parse_cg_display_id(spec.target_display_id.as_deref())
            };
            let target_disp = if target_cg != 0 {
                displays
                    .iter()
                    .find(|d| parse_cg_display_id(Some(&d.id)) == target_cg)
            } else {
                None
            }
            .or_else(|| displays.iter().find(|d| d.is_primary))
            .or_else(|| displays.first());
            let resolved_cg = if target_cg != 0 {
                target_cg
            } else {
                target_disp
                    .map(|d| parse_cg_display_id(Some(&d.id)))
                    .unwrap_or(0)
            };
            let (disp_w, disp_h) = target_disp.map(|d| (d.width, d.height)).unwrap_or((0, 0));
            let (max_w, max_h) = if use_hevc {
                (3840u32, 2400u32)
            } else {
                (2560u32, 1600u32)
            };
            let (enc_w, enc_h) =
                fit_aspect_even(spec.width, spec.height, disp_w, disp_h, max_w, max_h);
            let capture_audio = !spec.secondary_display;
            let raw = unsafe {
                fd_host_mac_capture_start_ex(
                    enc_w as i32,
                    enc_h as i32,
                    enc_fps as i32,
                    spec.bitrate_kbps as i32,
                    codec_mode,
                    resolved_cg,
                    capture_audio,
                    on_core_video_frame,
                    if capture_audio {
                        Some(on_core_audio_frame)
                    } else {
                        None
                    },
                    Arc::as_ptr(&ctx) as *mut c_void,
                )
            };
            if raw.is_null() {
                if eff_mode.uses_virtual_display() {
                    unsafe { fd_host_mac_vdisplay_teardown() };
                }
                return Err("启动 macOS 硬件采集编码器失败".into());
            }
            let resolved_id = if resolved_cg != 0 {
                format!("cg:{resolved_cg}")
            } else {
                displays
                    .iter()
                    .find(|d| d.is_primary)
                    .or_else(|| displays.first())
                    .map(|d| d.id.clone())
                    .unwrap_or_default()
            };
            let mut negotiated = spec.clone();
            negotiated.width = enc_w;
            negotiated.height = enc_h;
            negotiated.fps = enc_fps;
            negotiated.codec = codec;
            negotiated.chroma444 = use_444;
            negotiated.ten_bit = use_10bit;
            negotiated.color_full_range = true;
            negotiated.display_mode = eff_mode;
            negotiated.virtual_display = eff_mode.uses_virtual_display();
            negotiated.privacy_screen = false;
            negotiated.target_display_id = if resolved_id.is_empty() {
                None
            } else {
                Some(resolved_id)
            };
            Ok((
                negotiated,
                Box::new(MacCoreEncoderSession {
                    reconfig_lock: Mutex::new(()),
                    stopped: AtomicBool::new(false),
                    raw: Mutex::new(raw),
                    ctx_keepalive: ctx,
                    codec_mode,
                    bitrate_kbps: Mutex::new(spec.bitrate_kbps),
                    active_cg_id: Mutex::new(resolved_cg),
                    cur_mode: Mutex::new(eff_mode),
                    cur_dims: Mutex::new((enc_w, enc_h, enc_fps)),
                    capture_audio,
                    input_tx: self.input_tx.clone(),
                    mic_owned: AtomicBool::new(false),
                }),
            ))
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (spec, sink);
            Err("MacCoreBackend is only available on macOS".into())
        }
    }

    fn handle_input(&self, event: CoreInputEvent) {
        #[cfg(target_os = "macos")]
        {
            let _ = self.input_tx.send(MacInputCmd {
                display_id: None,
                ref_size: None,
                event,
            });
        }
        #[cfg(not(target_os = "macos"))]
        let _ = event;
    }

    fn lock_host_screen(&self) {
        #[cfg(target_os = "macos")]
        {
            unsafe { fd_host_mac_vdisplay_teardown() };
            if unsafe { fd_host_mac_has_accessibility_permission() } {
                unsafe { send_mac_special_combo(3) };
            } else {
                let _ = std::process::Command::new("/usr/bin/pmset")
                    .arg("displaysleepnow")
                    .status();
            }
        }
    }

    fn release_idle_display(&self) {
        #[cfg(target_os = "macos")]
        unsafe {
            fd_host_mac_vdisplay_teardown();
        }
    }

    fn host_clipboard_seq(&self) -> Option<u64> {
        fastdesk_clipboard::clipboard_change_seq()
    }

    fn read_host_clipboard(&self) -> Option<(u8, [u8; 32], Vec<u8>, Option<u64>)> {
        fastdesk_clipboard::read_clipboard_raw()
            .map(|raw| (raw.kind, raw.sha256, raw.bytes, raw.change_seq))
    }

    fn write_host_clipboard(
        &self,
        kind: u8,
        data: &[u8],
    ) -> Result<([u8; 32], Option<u64>), String> {
        let receipt = fastdesk_clipboard::write_clipboard_raw(kind, data)?;
        Ok((receipt.sha256_bytes, receipt.change_seq))
    }
}

/// Leaving a virtual display mode can carry the just-removed virtual display ID;
/// fall back to the primary physical display instead of failing the switch.
fn should_error_missing_target_display(
    wanted_cg: u32,
    prev_mode: DisplayMode,
    eff_mode: DisplayMode,
) -> bool {
    wanted_cg != 0 && !(prev_mode.uses_virtual_display() && !eff_mode.uses_virtual_display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_virtual_id_falls_back_when_returning_to_physical() {
        assert!(!should_error_missing_target_display(
            99,
            DisplayMode::SuperScreen,
            DisplayMode::Physical
        ));
        assert!(should_error_missing_target_display(
            99,
            DisplayMode::Physical,
            DisplayMode::Physical
        ));
        assert!(!should_error_missing_target_display(
            0,
            DisplayMode::Physical,
            DisplayMode::Physical
        ));
    }

    #[test]
    fn fit_aspect_even_eliminates_pillarbox_and_caps_5k_6k() {
        // 16:9 Windows client -> 16:10 MacBook: fits cleanly to 16:10 with zero black bars
        assert_eq!(fit_aspect_even(1920, 1080, 2560, 1600, 3840, 2400), (1728, 1080));
        // 16:10 Mac client -> 5K 16:9 iMac: fits cleanly to 16:9
        assert_eq!(fit_aspect_even(2560, 1600, 5120, 2880, 3840, 2400), (2560, 1440));
        // 5K native display capped to HEVC 3840x2400 -> 3840x2160 exact 16:9
        assert_eq!(fit_aspect_even(5120, 2880, 5120, 2880, 3840, 2400), (3840, 2160));
        // 6K Pro Display XDR capped to H.264 2560x1600 -> 2560x1440 exact 16:9
        assert_eq!(fit_aspect_even(6016, 3384, 6016, 3384, 2560, 1600), (2560, 1440));
        // Portrait 4K display capped to HEVC 3840x2400 -> 1350x2400 exact 9:16
        assert_eq!(fit_aspect_even(2160, 3840, 2160, 3840, 3840, 2400), (1350, 2400));
        // Never upscales smaller native display
        assert_eq!(fit_aspect_even(3840, 2160, 1920, 1080, 3840, 2400), (1920, 1080));
        // Fallback when display dims are unknown
        let (fw, fh) = fit_aspect_even(1921, 1081, 0, 0, 3840, 2400);
        assert_eq!((fw % 2, fh % 2), (0, 0));
        assert_eq!((fw, fh), (1920, 1080));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn mac_backend_advertises_virtual_display_capability() {
        let caps = MacCoreBackend::new("test".into()).capabilities();
        assert!(caps.supports_virtual_display);
        assert!(caps.supports_microphone);
    }
}
