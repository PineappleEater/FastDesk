#[cfg(windows)]
pub mod gamepad;
pub mod mic_host;

#[cfg(target_os = "windows")]
use fastdesk_core_proto::control::DesktopState;
use fastdesk_core_proto::control::{CoreInputEvent, HostCapabilities, StreamSpec};
#[cfg(target_os = "windows")]
use fastdesk_core_proto::cursor::CursorBitmap;
use fastdesk_core_proto::cursor::CursorShape;
use fastdesk_core_proto::session::{CoreEncoderSession, CoreFrameSink, CoreMediaBackend};
use fastdesk_core_proto::wire::VideoCodec;
#[cfg(target_os = "windows")]
use fastdesk_core_proto::wire::{
    VideoFrameMeta, VIDEO_FLAG_BIT_DEPTH_10, VIDEO_FLAG_CHROMA_444, VIDEO_FLAG_FULL_RANGE,
    VIDEO_FLAG_KEYFRAME,
};
use fastdesk_host_proto::control::HostInputEvent;
use fastdesk_host_proto::rtsp::NegotiatedStreamParams;
use fastdesk_host_proto::video_rtp::MediaRtpSender;
use fastdesk_host_proto::{
    HostMediaBackend, NativeHostHandle, SCM_H264, SCM_HEVC, SCM_HEVC_MAIN10, SCM_HEVC_REXT10_444,
    SCM_HEVC_REXT8_444,
};
#[cfg(target_os = "windows")]
use fastdesk_proto::DisplayMode;
use fastdesk_proto::{OsKind, RemoteDisplayInfo};
use std::ffi::c_void;
#[cfg(target_os = "windows")]
use std::ffi::{c_char, CString};
use std::sync::Arc;
#[cfg(target_os = "windows")]
use std::sync::Mutex;

pub const DEFAULT_WIN_HOST_PORT: u16 = fastdesk_host_proto::DEFAULT_NATIVE_HOST_PORT;

#[cfg(target_os = "windows")]
#[repr(C)]
struct FdWinCursorShape {
    rgba: *const u8,
    rgba_len: usize,
    width: u16,
    height: u16,
    hot_x: u16,
    hot_y: u16,
    dpi: u16,
    id: u8,
}

#[cfg(target_os = "windows")]
type FdWinCursorCallback = extern "C" fn(*mut c_void, *const FdWinCursorShape) -> bool;

#[cfg(target_os = "windows")]
impl FdWinCursorShape {
    // C++ owns the pixel memory for the duration of the native cursor callback.
    unsafe fn to_owned_shape(&self) -> Option<CursorShape> {
        match self.id {
            0 => Some(CursorShape::Hidden),
            id @ 1..=14 => Some(CursorShape::Standard(id)),
            255 if (1..=256).contains(&self.width)
                && (1..=256).contains(&self.height)
                && self.hot_x < self.width
                && self.hot_y < self.height
                && (48..=960).contains(&self.dpi)
                && self.rgba_len == usize::from(self.width) * usize::from(self.height) * 4
                && !self.rgba.is_null() =>
            {
                let rgba = unsafe { std::slice::from_raw_parts(self.rgba, self.rgba_len) }.to_vec();
                Some(CursorShape::Custom(Arc::new(CursorBitmap {
                    width: self.width,
                    height: self.height,
                    hot_x: self.hot_x,
                    hot_y: self.hot_y,
                    dpi: self.dpi,
                    rgba,
                })))
            }
            _ => None,
        }
    }
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Clone, Copy)]
struct FdWinDisplayInfo {
    id: [c_char; 64],
    name: [c_char; 128],
    width: i32,
    height: i32,
    fps: i32,
    left: i32,
    top: i32,
    is_primary: i32,
    is_virtual: i32,
    is_enabled: i32,
}

#[cfg(target_os = "windows")]
impl Default for FdWinDisplayInfo {
    fn default() -> Self {
        Self {
            id: [0; 64],
            name: [0; 128],
            width: 0,
            height: 0,
            fps: 60,
            left: 0,
            top: 0,
            is_primary: 0,
            is_virtual: 0,
            is_enabled: 1,
        }
    }
}

#[cfg(target_os = "windows")]
extern "C" {
    fn fd_host_win_capture_start(
        width: i32,
        height: i32,
        fps: i32,
        bitrate_kbps: i32,
        codec_mode: i32,
        video_cb: extern "C" fn(*mut c_void, *const u8, usize, bool, u32, u16),
        audio_cb: extern "C" fn(*mut c_void, *const u8, usize),
        ctx: *mut c_void,
    ) -> *mut c_void;
    fn fd_host_win_capture_start_ex(
        width: i32,
        height: i32,
        fps: i32,
        bitrate_kbps: i32,
        codec_mode: i32,
        target_device_utf8: *const c_char,
        video_cb: extern "C" fn(*mut c_void, *const u8, usize, bool, u32, u16),
        audio_cb: Option<extern "C" fn(*mut c_void, *const u8, usize)>,
        cursor_cb: Option<FdWinCursorCallback>,
        cursor_epoch_cb: Option<extern "C" fn(*mut c_void, *mut bool) -> u64>,
        ctx: *mut c_void,
    ) -> *mut c_void;
    fn fd_host_win_probe_cursor(
        standard_id: u8,
        callback: FdWinCursorCallback,
        ctx: *mut c_void,
    ) -> bool;
    #[cfg(test)]
    fn fd_host_win_check_cursor_logic() -> *const c_char;
    fn fd_host_win_capture_reconfigure_display(
        handle: *mut c_void,
        width: i32,
        height: i32,
        fps: i32,
        target_device_utf8: *const c_char,
    );
    fn fd_host_win_capture_force_idr(handle: *mut c_void);
    fn fd_host_win_capture_set_bitrate(handle: *mut c_void, bitrate_kbps: i32);
    fn fd_host_win_capture_desktop_state(handle: *mut c_void) -> i32;
    fn fd_host_win_capture_encoder_paths(handle: *mut c_void) -> u32;
    fn fd_host_win_primary_display_size(out_w: *mut i32, out_h: *mut i32);
    fn fd_host_win_capture_stop(handle: *mut c_void);
    fn fd_host_win_clipboard_probe_active() -> i32;
    fn fd_host_win_clipboard_seq_delta() -> u64;
    fn fd_host_win_probe_codecs() -> u32;
    fn fd_host_win_test_nvenc_same_gpu_pattern(
        callback: extern "C" fn(*mut c_void, *const u8, usize, bool),
        ctx: *mut c_void,
    ) -> *const c_char;

    fn fd_host_win_vdd_is_available() -> i32;
    fn fd_host_win_vdd_recover_if_needed();
    fn fd_host_win_vdd_teardown();
    fn fd_host_win_set_privacy_curtain(enabled: i32);
    fn fd_host_win_desktop_controls_ready() -> i32;
    fn fd_host_win_vdd_apply_mode(
        mode: i32,
        width: i32,
        height: i32,
        fps: i32,
        dpi_percent: i32,
        strict_mobile: i32,
        out_device_utf8: *mut c_char,
        out_device_cap: i32,
        out_rect_left: *mut i32,
        out_rect_top: *mut i32,
        out_width: *mut i32,
        out_height: *mut i32,
        out_fps: *mut i32,
        out_dpi: *mut i32,
    ) -> i32;
    fn fd_host_win_query_display_rect(
        device_utf8: *const c_char,
        out_left: *mut i32,
        out_top: *mut i32,
        out_w: *mut i32,
        out_h: *mut i32,
        out_fps: *mut i32,
    ) -> i32;
    fn fd_host_win_list_displays(out_arr: *mut FdWinDisplayInfo, max_count: i32) -> i32;
    fn fd_host_win_set_display_enabled(id_utf8: *const c_char, enabled: i32) -> i32;
    fn fd_host_win_vdd_active_mode() -> i32;

    fn fd_host_win_set_input_monitor_rect(left: i32, top: i32, width: i32, height: i32);
    fn fd_host_win_mouse_move_abs_in_rect(
        x: i16,
        y: i16,
        ref_w: i16,
        ref_h: i16,
        ml: i32,
        mt: i32,
        mw: i32,
        mh: i32,
    );
    fn fd_host_win_mouse_move_abs(x: i16, y: i16, ref_w: i16, ref_h: i16);
    fn fd_host_win_mouse_move_rel(dx: i16, dy: i16);
    fn fd_host_win_mouse_button(ml_button: u8, down: bool);
    fn fd_host_win_scroll(vertical: i16, horizontal: i16);
    fn fd_host_win_key(vk: u16, down: bool, ml_mods: u8);
    fn fd_host_win_reset_input();
    fn fd_host_win_lock_workstation();
    fn fd_host_win_unlock_desktop(utf16_pass: *const u16, len: usize) -> bool;
    fn fd_host_win_is_session_locked() -> i32;
    fn fd_host_win_wake_display();
    fn fd_win_run_service() -> bool;
    fn fd_win_active_console_username(out_buf: *mut u8, out_cap: usize) -> bool;
    fn fd_win_assign_kill_on_close(process_handle: *mut c_void) -> bool;
    fn fd_win_is_running_as_system() -> bool;
    fn fd_win_create_private_dir(path: *const u16) -> bool;
    fn fd_win_spawn_detached_helper(
        exe_path: *const u16,
        cmdline: *const u16,
        work_dir: *const u16,
    ) -> bool;
    fn fd_win_kill_other_processes_by_name(exe_name: *const u16) -> u32;
    fn fd_win_launch_as_console_user(
        exe_path: *const u16,
        cmdline: *const u16,
        work_dir: *const u16,
    ) -> bool;
    fn fd_win_schedule_delete_on_reboot(path: *const u16) -> bool;
}

pub fn unlock_windows_desktop(password: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let utf16: Vec<u16> = password.encode_utf16().collect();
        if utf16.is_empty() {
            return Err("解锁密码为空".into());
        }
        let ok = unsafe { fd_host_win_unlock_desktop(utf16.as_ptr(), utf16.len()) };
        if ok {
            Ok(())
        } else {
            Err("未能自动解锁 Windows 锁屏，请检查保存的密码/PIN 是否正确".into())
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = password;
        Err("仅 Windows 主机支持锁屏一键解锁".into())
    }
}

pub fn assign_kill_on_close(process_handle: *mut c_void) -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        fd_win_assign_kill_on_close(process_handle)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = process_handle;
        false
    }
}

pub fn run_windows_service() -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        fd_win_run_service()
    }
    #[cfg(not(target_os = "windows"))]
    false
}

pub fn active_console_username() -> Option<String> {
    #[cfg(target_os = "windows")]
    unsafe {
        let mut buf = [0u8; 256];
        if fd_win_active_console_username(buf.as_mut_ptr(), buf.len()) {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            let s = String::from_utf8_lossy(&buf[..end]).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    None
}

#[cfg(any(target_os = "windows", test))]
fn quote_win_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c == ' ' || c == '\t' || c == '"') {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => slashes += 1,
            '"' => {
                out.extend(std::iter::repeat('\\').take(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                if slashes > 0 {
                    out.extend(std::iter::repeat('\\').take(slashes));
                    slashes = 0;
                }
                out.push(ch);
            }
        }
    }
    if slashes > 0 {
        out.extend(std::iter::repeat('\\').take(slashes * 2));
    }
    out.push('"');
    out
}

#[cfg(any(target_os = "windows", test))]
fn build_win_command_line(exe: &std::path::Path, args: &[String]) -> String {
    let mut cmd = quote_win_arg(&exe.to_string_lossy());
    for a in args {
        cmd.push(' ');
        cmd.push_str(&quote_win_arg(a));
    }
    cmd
}

#[cfg(target_os = "windows")]
fn to_wide_nul(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(std::iter::once(0)).collect()
}

pub fn is_running_as_system() -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        fd_win_is_running_as_system()
    }
    #[cfg(not(target_os = "windows"))]
    false
}

pub fn create_private_system_dir(path: &std::path::Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let w = to_wide_nul(path.as_os_str());
        let ok = unsafe { fd_win_create_private_dir(w.as_ptr()) };
        if ok {
            Ok(())
        } else {
            Err(format!(
                "create_private_system_dir failed for {}",
                path.display()
            ))
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        Err("create_private_system_dir is only available on Windows".into())
    }
}

pub fn spawn_detached_helper(
    exe: &std::path::Path,
    args: &[String],
    work_dir: &std::path::Path,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let cmdline = build_win_command_line(exe, args);
        let exe_w = to_wide_nul(exe.as_os_str());
        let cmd_w = to_wide_nul(std::ffi::OsStr::new(&cmdline));
        let dir_w = to_wide_nul(work_dir.as_os_str());
        let ok =
            unsafe { fd_win_spawn_detached_helper(exe_w.as_ptr(), cmd_w.as_ptr(), dir_w.as_ptr()) };
        if ok {
            Ok(())
        } else {
            Err(format!(
                "spawn_detached_helper failed: {}",
                std::io::Error::last_os_error()
            ))
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (exe, args, work_dir);
        Err("spawn_detached_helper is only available on Windows".into())
    }
}

pub fn kill_other_processes_by_name(exe_name: &str) -> u32 {
    #[cfg(target_os = "windows")]
    {
        let w = to_wide_nul(std::ffi::OsStr::new(exe_name));
        unsafe { fd_win_kill_other_processes_by_name(w.as_ptr()) }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = exe_name;
        0
    }
}

pub fn launch_as_active_console_user(
    exe: &std::path::Path,
    args: &[String],
    work_dir: &std::path::Path,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        let cmdline = build_win_command_line(exe, args);
        let exe_w = to_wide_nul(exe.as_os_str());
        let cmd_w = to_wide_nul(std::ffi::OsStr::new(&cmdline));
        let dir_w = to_wide_nul(work_dir.as_os_str());
        let ok = unsafe {
            fd_win_launch_as_console_user(exe_w.as_ptr(), cmd_w.as_ptr(), dir_w.as_ptr())
        };
        if ok {
            Ok(())
        } else {
            Err("launch_as_active_console_user failed".into())
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (exe, args, work_dir);
        Err("launch_as_active_console_user is only available on Windows".into())
    }
}

pub fn schedule_delete_on_reboot(path: &std::path::Path) -> bool {
    #[cfg(target_os = "windows")]
    {
        let w = to_wide_nul(path.as_os_str());
        unsafe { fd_win_schedule_delete_on_reboot(w.as_ptr()) }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = path;
        false
    }
}

#[cfg(target_os = "windows")]
struct CaptureHandle {
    raw: *mut c_void,
    _media_keepalive: Arc<MediaRtpSender>,
}

#[cfg(target_os = "windows")]
unsafe impl Send for CaptureHandle {}
#[cfg(target_os = "windows")]
unsafe impl Sync for CaptureHandle {}

#[cfg(target_os = "windows")]
impl Drop for CaptureHandle {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { fd_host_win_capture_stop(self.raw) };
            self.raw = std::ptr::null_mut();
        }
    }
}

#[cfg(target_os = "windows")]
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

#[cfg(target_os = "windows")]
extern "C" fn on_encoded_audio_frame(ctx: *mut c_void, data: *const u8, len: usize) {
    if ctx.is_null() || data.is_null() || len == 0 {
        return;
    }
    let sender = unsafe { &*(ctx as *const MediaRtpSender) };
    let slice = unsafe { std::slice::from_raw_parts(data, len) };
    sender.send_audio_opus_frame(slice);
}

struct WinMediaBackend {
    codec_mask: u32,
    #[cfg(target_os = "windows")]
    capture_slot: Mutex<Option<CaptureHandle>>,
}

impl WinMediaBackend {
    fn new() -> Self {
        #[cfg(target_os = "windows")]
        let probed = unsafe { fd_host_win_probe_codecs() };
        #[cfg(not(target_os = "windows"))]
        let probed = 0u32;

        let valid_mask =
            SCM_H264 | SCM_HEVC | SCM_HEVC_MAIN10 | SCM_HEVC_REXT8_444 | SCM_HEVC_REXT10_444;
        let codec_mask = SCM_H264 | (probed & valid_mask);
        Self {
            codec_mask,
            #[cfg(target_os = "windows")]
            capture_slot: Mutex::new(None),
        }
    }
}

impl HostMediaBackend for WinMediaBackend {
    fn codec_mask(&self) -> u32 {
        self.codec_mask
    }

    fn start_stream(&self, params: NegotiatedStreamParams, media_tx: Arc<MediaRtpSender>) {
        #[cfg(target_os = "windows")]
        {
            let mut g = self.capture_slot.lock().unwrap_or_else(|e| e.into_inner());
            let _ = g.take();
            let ctx_ptr = Arc::as_ptr(&media_tx) as *mut c_void;
            let raw = unsafe {
                fd_host_win_capture_start(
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
                *g = Some(CaptureHandle {
                    raw,
                    _media_keepalive: media_tx,
                });
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (params, media_tx);
        }
    }

    fn force_idr(&self) {
        #[cfg(target_os = "windows")]
        if let Ok(g) = self.capture_slot.lock() {
            if let Some(ref h) = *g {
                unsafe { fd_host_win_capture_force_idr(h.raw) };
            }
        }
    }

    fn stop_stream(&self) {
        #[cfg(target_os = "windows")]
        if let Ok(mut g) = self.capture_slot.lock() {
            let _ = g.take();
        }
    }

    fn inject_input(&self, event: HostInputEvent) {
        #[cfg(target_os = "windows")]
        unsafe {
            match event {
                HostInputEvent::MouseMoveAbs { x, y, ref_w, ref_h } => {
                    fd_host_win_mouse_move_abs(x, y, ref_w, ref_h);
                }
                HostInputEvent::MouseMoveRel { dx, dy } => {
                    fd_host_win_mouse_move_rel(dx, dy);
                }
                HostInputEvent::MouseButton { ml_button, down } => {
                    fd_host_win_mouse_button(ml_button, down);
                }
                HostInputEvent::Scroll {
                    vertical,
                    horizontal,
                } => {
                    fd_host_win_scroll(vertical, horizontal);
                }
                HostInputEvent::Key { vk, down, ml_mods } => {
                    fd_host_win_key(vk, down, ml_mods);
                }
                HostInputEvent::Reset => {
                    fd_host_win_reset_input();
                }
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = event;
    }
}

pub struct WinHostHandle(NativeHostHandle);

impl WinHostHandle {
    pub fn start(hostname: String, base_port: u16) -> Result<Self, String> {
        let backend = Arc::new(WinMediaBackend::new());
        Ok(Self(NativeHostHandle::start(hostname, base_port, backend)?))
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

// ================= FastDesk Core v1 Native Backend (Single-QUIC, Live NVENC Bitrate) =================

#[cfg(target_os = "windows")]
struct CoreWinCallbackCtx {
    sink: CoreFrameSink,
    codec: VideoCodec,
    base_flags: u8,
}

#[cfg(target_os = "windows")]
extern "C" fn on_core_cursor_epoch(ctx: *mut c_void, client_ready: *mut bool) -> u64 {
    let cb = unsafe { (ctx as *const CoreWinCallbackCtx).as_ref() };
    cb.map_or(0, |cb| {
        let epoch = cb.sink.cursor_sync_epoch();
        if let Some(client_ready) = unsafe { client_ready.as_mut() } {
            *client_ready = epoch != 0 && cb.sink.cursor_client_ready();
        }
        epoch
    })
}

#[cfg(target_os = "windows")]
extern "C" fn on_core_cursor_shape(ctx: *mut c_void, shape: *const FdWinCursorShape) -> bool {
    let cb = unsafe { (ctx as *const CoreWinCallbackCtx).as_ref() };
    let shape = unsafe { shape.as_ref().and_then(|shape| shape.to_owned_shape()) };
    match (cb, shape) {
        (Some(cb), Some(shape)) => cb.sink.submit_cursor(shape),
        _ => false,
    }
}

/// Read the current Windows cursor, or classify an explicitly selected stock system cursor.
pub fn probe_cursor(standard_id: Option<u8>) -> Result<CursorShape, String> {
    #[cfg(target_os = "windows")]
    {
        extern "C" fn collect(ctx: *mut c_void, shape: *const FdWinCursorShape) -> bool {
            let result = unsafe { &mut *(ctx as *mut Option<CursorShape>) };
            *result = unsafe { shape.as_ref().and_then(|shape| shape.to_owned_shape()) };
            result.is_some()
        }

        if standard_id.is_some_and(|id| !(1..=14).contains(&id)) {
            return Err("Windows standard cursor ID must be 1 through 14".into());
        }
        let mut result: Option<CursorShape> = None;
        unsafe {
            fd_host_win_probe_cursor(
                standard_id.unwrap_or(0),
                collect,
                std::ptr::from_mut(&mut result).cast(),
            );
        }
        result.ok_or_else(|| "Could not read a supported Windows cursor shape".into())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = standard_id;
        Err("Windows cursor capture is only available on Windows".into())
    }
}

#[cfg(target_os = "windows")]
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
    let cb = unsafe { &*(ctx as *const CoreWinCallbackCtx) };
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

#[cfg(target_os = "windows")]
extern "C" fn on_core_audio_frame(ctx: *mut c_void, data: *const u8, len: usize) {
    if ctx.is_null() || data.is_null() || len == 0 {
        return;
    }
    let cb = unsafe { &*(ctx as *const CoreWinCallbackCtx) };
    let slice = unsafe { std::slice::from_raw_parts(data, len) };
    let _ = cb
        .sink
        .send_audio_packet(48_000, 0, bytes::Bytes::copy_from_slice(slice));
}

#[cfg(target_os = "windows")]
fn c_char_buf_to_string(buf: &[c_char]) -> String {
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).trim().to_string()
}

#[cfg(target_os = "windows")]
fn list_win_displays() -> Vec<RemoteDisplayInfo> {
    let mut arr = [FdWinDisplayInfo::default(); 16];
    let n = unsafe { fd_host_win_list_displays(arr.as_mut_ptr(), arr.len() as i32) };
    if n <= 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(n as usize);
    for item in arr.iter().take(n as usize) {
        let id = c_char_buf_to_string(&item.id);
        let name = c_char_buf_to_string(&item.name);
        let enabled = item.is_enabled != 0;
        if id.is_empty() || (enabled && (item.width < 320 || item.height < 240)) {
            continue;
        }
        out.push(RemoteDisplayInfo {
            id,
            name,
            width: if enabled { item.width as u32 } else { 0 },
            height: if enabled { item.height as u32 } else { 0 },
            fps: if enabled {
                item.fps.clamp(30, 240) as u32
            } else {
                0
            },
            left: item.left,
            top: item.top,
            is_primary: enabled && item.is_primary != 0,
            is_virtual: item.is_virtual != 0,
            enabled,
        });
    }
    out
}

#[cfg(target_os = "windows")]
fn query_win_display_rect(device_id: &str) -> Option<(i32, i32, i32, i32, i32)> {
    let c_dev = CString::new(device_id).ok()?;
    let mut l = 0i32;
    let mut t = 0i32;
    let mut w = 0i32;
    let mut h = 0i32;
    let mut fps = 60i32;
    let ok = unsafe {
        fd_host_win_query_display_rect(c_dev.as_ptr(), &mut l, &mut t, &mut w, &mut h, &mut fps)
    };
    if ok != 0 && w >= 320 && h >= 240 {
        Some((l, t, w, h, fps))
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
struct AppliedWinDisplay {
    mode: DisplayMode,
    device_name: String,
    rect: (i32, i32, i32, i32),
    width: u32,
    height: u32,
    fps: u32,
    dpi_percent: Option<u32>,
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn fit_aspect_even(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let sw = src_w.max(640);
    let sh = src_h.max(480);
    let mw = (max_w & !1).max(640);
    let mh = (max_h & !1).max(480);
    if sw <= mw && sh <= mh {
        return (sw & !1, sh & !1);
    }
    let scale = (mw as f64 / sw as f64).min(mh as f64 / sh as f64);
    let tw = (((sw as f64 * scale).round() as u32) & !1).clamp(640, mw);
    let th = (((sh as f64 * scale).round() as u32) & !1).clamp(480, mh);
    (tw, th)
}

#[cfg(target_os = "windows")]
fn apply_windows_display_mode(
    requested_mode: DisplayMode,
    req_w: u32,
    req_h: u32,
    req_fps: u32,
    dpi_percent: Option<u32>,
    mobile_super: bool,
) -> AppliedWinDisplay {
    let mode_int = match requested_mode {
        DisplayMode::Physical | DisplayMode::PhysicalPrivacy => 0,
        DisplayMode::SuperScreen => 1,
        DisplayMode::VirtualExtended => 2,
    };
    let mut dev_buf = [0u8; 128];
    let mut rl = 0i32;
    let mut rt = 0i32;
    let mut rw = req_w.max(640) as i32;
    let mut rh = req_h.max(480) as i32;
    let mut rfps = req_fps.clamp(30, 240) as i32;
    let mut rdpi = dpi_percent.unwrap_or(0) as i32;

    let ok = unsafe {
        fd_host_win_vdd_apply_mode(
            mode_int,
            rw,
            rh,
            rfps,
            rdpi,
            i32::from(mobile_super),
            dev_buf.as_mut_ptr() as *mut c_char,
            dev_buf.len() as i32,
            &mut rl,
            &mut rt,
            &mut rw,
            &mut rh,
            &mut rfps,
            &mut rdpi,
        )
    };
    if ok != 0 {
        let end = dev_buf
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(dev_buf.len());
        let dev_name = String::from_utf8_lossy(&dev_buf[..end]).trim().to_string();
        unsafe {
            fd_host_win_set_input_monitor_rect(rl, rt, rw, rh);
            fd_host_win_set_privacy_curtain(if requested_mode == DisplayMode::PhysicalPrivacy {
                1
            } else {
                0
            });
        }
        // Encode Physical monitors capped proportionally to client's requested resolution so
        // 4K physical panels still run at full 120 FPS instead of stalling NVENC at 4K.
        let (eff_w, eff_h) = if matches!(
            requested_mode,
            DisplayMode::Physical | DisplayMode::PhysicalPrivacy
        ) {
            fit_aspect_even(
                rw.max(640) as u32,
                rh.max(480) as u32,
                req_w.max(640),
                req_h.max(480),
            )
        } else {
            ((rw.max(640) as u32) & !1, (rh.max(480) as u32) & !1)
        };
        return AppliedWinDisplay {
            mode: requested_mode,
            device_name: dev_name,
            rect: (rl, rt, rw, rh),
            width: eff_w,
            height: eff_h,
            fps: (rfps.clamp(30, 240)) as u32,
            dpi_percent: if rdpi >= 100 {
                Some(rdpi as u32)
            } else {
                dpi_percent
            },
        };
    }

    if mobile_super {
        // A failed profile resize can leave the previous virtual monitor active.
        // Resolve the fallback only after restoring the physical topology.
        return apply_windows_display_mode(
            DisplayMode::Physical,
            req_w,
            req_h,
            req_fps,
            None,
            false,
        );
    }

    // Graceful fallback to primary physical display if SudoVDA is unavailable.
    // PhysicalPrivacy curtain uses WDA_EXCLUDEFROMCAPTURE and works independently of SudoVDA.
    let fallback_mode = if requested_mode == DisplayMode::PhysicalPrivacy {
        DisplayMode::PhysicalPrivacy
    } else {
        DisplayMode::Physical
    };
    unsafe {
        fd_host_win_set_input_monitor_rect(0, 0, 0, 0);
        fd_host_win_set_privacy_curtain(if fallback_mode == DisplayMode::PhysicalPrivacy {
            1
        } else {
            0
        });
    }
    let mut pw = 0i32;
    let mut ph = 0i32;
    unsafe { fd_host_win_primary_display_size(&mut pw, &mut ph) };
    let (eff_w, eff_h) = if pw >= 640 && ph >= 480 {
        fit_aspect_even(pw as u32, ph as u32, req_w.max(640), req_h.max(480))
    } else {
        (req_w.max(640) & !1, req_h.max(480) & !1)
    };
    AppliedWinDisplay {
        mode: fallback_mode,
        device_name: String::new(),
        rect: (0, 0, pw.max(eff_w as i32), ph.max(eff_h as i32)),
        width: eff_w,
        height: eff_h,
        fps: req_fps.clamp(30, 240),
        dpi_percent,
    }
}

#[cfg(target_os = "windows")]
struct WinInputCmd {
    rect: Option<(i32, i32, i32, i32)>,
    event: CoreInputEvent,
}

#[cfg(target_os = "windows")]
unsafe fn inject_win_input_cmd(cmd: &WinInputCmd) {
    match cmd.event {
        CoreInputEvent::MouseMoveAbs { x, y, ref_w, ref_h } => {
            if let Some((ml, mt, mw, mh)) = cmd.rect {
                fd_host_win_mouse_move_abs_in_rect(
                    x,
                    y,
                    ref_w as i16,
                    ref_h as i16,
                    ml,
                    mt,
                    mw,
                    mh,
                );
            } else {
                fd_host_win_mouse_move_abs(x, y, ref_w as i16, ref_h as i16);
            }
        }
        CoreInputEvent::MouseMoveRel { dx, dy } => {
            fd_host_win_mouse_move_rel(dx, dy);
        }
        CoreInputEvent::MouseButton { button, down } => {
            fd_host_win_mouse_button(button, down);
        }
        CoreInputEvent::MouseScroll {
            vertical,
            horizontal,
        } => {
            fd_host_win_scroll(vertical, horizontal);
        }
        CoreInputEvent::Key { vk, down, mods, .. } => {
            fd_host_win_key(vk, down, mods);
        }
        CoreInputEvent::SpecialCombo { combo_id } => match combo_id {
            3 => fd_host_win_lock_workstation(),
            0 => {
                fd_host_win_key(0xA2, true, 0x02);
                fd_host_win_key(0xA4, true, 0x06);
                fd_host_win_key(0x2E, true, 0x06);
                std::thread::sleep(std::time::Duration::from_millis(25));
                fd_host_win_key(0x2E, false, 0x06);
                fd_host_win_key(0xA4, false, 0x02);
                fd_host_win_key(0xA2, false, 0);
            }
            1 => {
                fd_host_win_key(0xA2, true, 0x02);
                fd_host_win_key(0xA0, true, 0x03);
                fd_host_win_key(0x1B, true, 0x03);
                std::thread::sleep(std::time::Duration::from_millis(25));
                fd_host_win_key(0x1B, false, 0x03);
                fd_host_win_key(0xA0, false, 0x02);
                fd_host_win_key(0xA2, false, 0);
            }
            2 => {
                fd_host_win_key(0x5B, true, 0x08);
                fd_host_win_key(0x44, true, 0x08);
                std::thread::sleep(std::time::Duration::from_millis(25));
                fd_host_win_key(0x44, false, 0x08);
                fd_host_win_key(0x5B, false, 0);
            }
            _ => fd_host_win_reset_input(),
        },
        CoreInputEvent::ResetInput => {
            fd_host_win_reset_input();
        }
    }
}

#[cfg(target_os = "windows")]
fn spawn_win_input_worker() -> std::sync::mpsc::Sender<WinInputCmd> {
    let (tx, rx) = std::sync::mpsc::channel::<WinInputCmd>();
    let _ = std::thread::Builder::new()
        .name("fastdesk-win-input".into())
        .spawn(move || {
            use fastdesk_core_proto::input_queue::{coalesce_host_queue, HostInputPacer};
            use std::collections::VecDeque;
            use std::time::Instant;

            let mut queue: VecDeque<WinInputCmd> = VecDeque::with_capacity(64);
            let mut pacer = HostInputPacer::default();

            let coalesce_win = |q: &mut VecDeque<WinInputCmd>| {
                coalesce_host_queue(
                    q,
                    |cmd| match cmd.event {
                        CoreInputEvent::MouseMoveAbs { .. } if cmd.rect.is_some() => {
                            // Preserve distinct monitor rects by keeping rect-scoped moves intact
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
                coalesce_win(&mut queue);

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
                        coalesce_win(&mut queue);
                    }
                    let now = Instant::now();
                    unsafe { inject_win_input_cmd(&cmd) };
                    pacer.record_injected(&cmd.event, now);
                }
            }
        });
    tx
}

#[cfg(target_os = "windows")]
struct WinCoreEncoderSession {
    raw: Mutex<*mut c_void>,
    _ctx_keepalive: Arc<CoreWinCallbackCtx>,
    cur_mode: Mutex<DisplayMode>,
    cur_fps: Mutex<u32>,
    cur_dpi: Mutex<Option<u32>>,
    active_display_id: Mutex<String>,
    input_rect: Mutex<(i32, i32, i32, i32)>,
    input_tx: std::sync::mpsc::Sender<WinInputCmd>,
    deferred_display: Mutex<Option<(DisplayMode, u32, u32, u32, Option<u32>)>>,
    secondary_display: bool,
}

#[cfg(target_os = "windows")]
const MOBILE_SUPER_TARGET: &str = "fastdesk:mobile-super";

#[cfg(target_os = "windows")]
struct WinDisplayActivity {
    secondary_sessions: usize,
    mobile_super: bool,
}

#[cfg(target_os = "windows")]
static WIN_DISPLAY_ACTIVITY: Mutex<WinDisplayActivity> = Mutex::new(WinDisplayActivity {
    secondary_sessions: 0,
    mobile_super: false,
});

#[cfg(any(test, target_os = "windows"))]
fn valid_mobile_super_size(w: u32, h: u32, dpi: Option<u32>) -> bool {
    let Some(dpi @ (200 | 225)) = dpi else {
        return false;
    };
    (640 * dpi / 100..=3840).contains(&w)
        && (480..=3840).contains(&h)
        && w.is_multiple_of(2)
        && h.is_multiple_of(2)
        && w * h <= 3840 * 2160
}

#[cfg(target_os = "windows")]
unsafe impl Send for WinCoreEncoderSession {}
#[cfg(target_os = "windows")]
unsafe impl Sync for WinCoreEncoderSession {}

#[cfg(target_os = "windows")]
impl CoreEncoderSession for WinCoreEncoderSession {
    fn set_bitrate(&self, bitrate_kbps: u32) -> Result<(), String> {
        let g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
        if !g.is_null() {
            unsafe { fd_host_win_capture_set_bitrate(*g, bitrate_kbps as i32) };
            Ok(())
        } else {
            Err("capture session stopped".into())
        }
    }

    fn force_idr(&self) {
        let g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
        if !g.is_null() {
            unsafe { fd_host_win_capture_force_idr(*g) };
        }
    }

    fn active_display_id(&self) -> String {
        self.active_display_id
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn handle_input(&self, ev: CoreInputEvent) -> bool {
        if let CoreInputEvent::MouseMoveAbs { .. } = ev {
            let rect = self.input_rect.lock().map(|g| *g).unwrap_or((0, 0, 0, 0));
            let _ = self.input_tx.send(WinInputCmd {
                rect: Some(rect),
                event: ev,
            });
            return true;
        }
        false
    }

    fn set_display(
        &self,
        width: u32,
        height: u32,
        fps: u32,
        display_mode: DisplayMode,
        dpi_percent: Option<u32>,
        target_display_id: Option<String>,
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
        let mut activity = WIN_DISPLAY_ACTIVITY
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.raw.lock().unwrap_or_else(|e| e.into_inner()).is_null() {
            return Err("capture session stopped".into());
        }
        let mobile_super = target_display_id.as_deref().map(str::trim) == Some(MOBILE_SUPER_TARGET);
        if mobile_super {
            if display_mode != DisplayMode::SuperScreen
                || !valid_mobile_super_size(width, height, dpi_percent)
            {
                return Err("手机大字屏分辨率或缩放无效".into());
            }
            if self.secondary_display || activity.secondary_sessions != 0 {
                return Err("请关闭辅助分窗后切换手机大字屏".into());
            }
            if unsafe { fd_host_win_desktop_controls_ready() } == 0 {
                return Err("请解锁远程桌面后切换手机大字屏".into());
            }
        }
        // Explicit user/deferred display change clears any pending lock-screen deferral
        if let Ok(mut dg) = self.deferred_display.lock() {
            *dg = None;
        }
        let cur_mode = self
            .cur_mode
            .lock()
            .map(|g| *g)
            .unwrap_or(DisplayMode::Physical);
        let prev_fps = self.cur_fps.lock().map(|g| *g).unwrap_or(60);
        let prev_dpi = self.cur_dpi.lock().map(|g| *g).unwrap_or(None);
        let prev_active_id = self.active_display_id();
        let prev_rect = self.input_rect.lock().map(|g| *g).unwrap_or((0, 0, 0, 0));

        // Fast-path monitor Tab switch: if user selected a specific active display ID without
        // requesting a conflicting topology change (e.g. switching between physical monitors,
        // or switching between physical & virtual screens while in VirtualExtended), switch
        // capture target + input rect in-place (<300ms) without recreating VDD!
        let explicit_tid = target_display_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != MOBILE_SUPER_TARGET);

        // Instant (<5ms, zero frame drop) Physical <-> PhysicalPrivacy curtain toggle on the same display!
        let same_target = match explicit_tid {
            None => true,
            Some(tid) => tid.eq_ignore_ascii_case(prev_active_id.trim()),
        };
        let same_fps = fps == 0 || fps.clamp(30, 240) == prev_fps;
        let same_dpi = dpi_percent.is_none() || dpi_percent == prev_dpi;
        if !self.secondary_display
            && matches!(
                cur_mode,
                DisplayMode::Physical | DisplayMode::PhysicalPrivacy
            )
            && matches!(
                display_mode,
                DisplayMode::Physical | DisplayMode::PhysicalPrivacy
            )
            && same_target
            && same_fps
            && same_dpi
            && prev_rect.2 >= 640
            && prev_rect.3 >= 480
        {
            unsafe {
                fd_host_win_set_privacy_curtain(if display_mode == DisplayMode::PhysicalPrivacy {
                    1
                } else {
                    0
                });
            }
            if let Ok(mut mg) = self.cur_mode.lock() {
                *mg = display_mode;
            }
            let nat_w = (prev_rect.2 as u32) & !1;
            let nat_h = (prev_rect.3 as u32) & !1;
            return Ok((
                nat_w,
                nat_h,
                prev_fps,
                display_mode,
                prev_dpi,
                prev_active_id,
                list_win_displays(),
            ));
        }

        let (eff_w, eff_h, eff_fps, eff_mode, eff_dpi, active_dev, rect) = if let Some(tid) =
            explicit_tid
        {
            // If leaving SuperScreen for a physical monitor ID, first restore physical displays
            if cur_mode == DisplayMode::SuperScreen
                && matches!(
                    display_mode,
                    DisplayMode::Physical | DisplayMode::PhysicalPrivacy
                )
            {
                let _ = apply_windows_display_mode(
                    display_mode,
                    width,
                    height,
                    fps,
                    dpi_percent,
                    false,
                );
            }
            if let Some((rl, rt, rw, rh, _rfps)) = query_win_display_rect(tid) {
                let (nat_w, nat_h) = if !self.secondary_display && width >= 640 && height >= 480 {
                    fit_aspect_even(rw.max(640) as u32, rh.max(480) as u32, width, height)
                } else {
                    ((rw.max(640) as u32) & !1, (rh.max(480) as u32) & !1)
                };
                let keep_mode = if self.secondary_display {
                    cur_mode
                } else if cur_mode == DisplayMode::VirtualExtended
                    && display_mode == DisplayMode::VirtualExtended
                {
                    DisplayMode::VirtualExtended
                } else {
                    display_mode
                };
                if !self.secondary_display {
                    unsafe {
                        fd_host_win_set_input_monitor_rect(rl, rt, rw, rh);
                        fd_host_win_set_privacy_curtain(
                            if keep_mode == DisplayMode::PhysicalPrivacy {
                                1
                            } else {
                                0
                            },
                        );
                    }
                }
                (
                    nat_w,
                    nat_h,
                    fps.clamp(30, 240),
                    keep_mode,
                    dpi_percent,
                    tid.to_string(),
                    (rl, rt, rw, rh),
                )
            } else {
                let applied = apply_windows_display_mode(
                    display_mode,
                    width,
                    height,
                    fps,
                    dpi_percent,
                    false,
                );
                (
                    applied.width,
                    applied.height,
                    applied.fps,
                    applied.mode,
                    applied.dpi_percent,
                    applied.device_name,
                    applied.rect,
                )
            }
        } else {
            let applied = apply_windows_display_mode(
                display_mode,
                width,
                height,
                fps,
                dpi_percent,
                mobile_super,
            );
            (
                applied.width,
                applied.height,
                applied.fps,
                applied.mode,
                applied.dpi_percent,
                applied.device_name,
                applied.rect,
            )
        };

        if !self.secondary_display {
            activity.mobile_super =
                (mobile_super || activity.mobile_super) && eff_mode == DisplayMode::SuperScreen;
        }
        // Note: apply_windows_display_mode() and the explicit_tid branch above already synchronized
        // fd_host_win_set_privacy_curtain(...) once — avoid redundant second curtain calls here.
        if let Ok(mut mg) = self.cur_mode.lock() {
            *mg = eff_mode;
        }
        if let Ok(mut fg) = self.cur_fps.lock() {
            *fg = eff_fps;
        }
        if let Ok(mut dg) = self.cur_dpi.lock() {
            *dg = eff_dpi;
        }
        if let Ok(mut rg) = self.input_rect.lock() {
            *rg = rect;
        }
        let displays = list_win_displays();
        let resolved_id = if !active_dev.is_empty() {
            active_dev.clone()
        } else {
            displays
                .iter()
                .find(|d| d.enabled && d.is_primary)
                .or_else(|| displays.iter().find(|d| d.enabled))
                .map(|d| d.id.clone())
                .unwrap_or_default()
        };
        if let Ok(mut dg) = self.active_display_id.lock() {
            *dg = resolved_id.clone();
        }

        let g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_null() {
            return Err("capture session stopped".into());
        }
        let target_dev_str = if !active_dev.is_empty() {
            active_dev.as_str()
        } else {
            resolved_id.as_str()
        };
        let c_dev = if target_dev_str.is_empty() {
            None
        } else {
            CString::new(target_dev_str).ok()
        };
        let dev_ptr = c_dev
            .as_ref()
            .map(|c| c.as_ptr())
            .unwrap_or(std::ptr::null());
        unsafe {
            fd_host_win_capture_reconfigure_display(
                *g,
                eff_w as i32,
                eff_h as i32,
                eff_fps as i32,
                dev_ptr,
            );
        }
        Ok((
            eff_w,
            eff_h,
            eff_fps,
            eff_mode,
            eff_dpi,
            resolved_id,
            displays,
        ))
    }

    fn set_display_enabled(
        &self,
        display_id: &str,
        enabled: bool,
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
        if self.secondary_display {
            return Err("辅助分窗会话不支持开关显示器".into());
        }
        let activity = WIN_DISPLAY_ACTIVITY
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if activity.mobile_super {
            return Err("退出手机大字屏后再开关显示器".into());
        }
        if self.raw.lock().unwrap_or_else(|e| e.into_inner()).is_null() {
            return Err("capture session stopped".into());
        }
        let target = display_id.trim();
        if target.is_empty() {
            return Err("显示器 ID 不能为空".into());
        }
        let c_id = CString::new(target).map_err(|_| "显示器 ID 包含非法字符".to_string())?;
        let ok =
            unsafe { fd_host_win_set_display_enabled(c_id.as_ptr(), if enabled { 1 } else { 0 }) };
        if ok == 0 {
            return Err(if enabled {
                format!("开启显示器 {target} 失败")
            } else {
                "无法关闭该显示器（至少需保留一个活跃屏幕）".into()
            });
        }

        let displays = list_win_displays();
        let prev_mode = self
            .cur_mode
            .lock()
            .map(|g| *g)
            .unwrap_or(DisplayMode::Physical);
        let vdd_mode = unsafe { fd_host_win_vdd_active_mode() };
        let eff_mode = match vdd_mode {
            1 => DisplayMode::SuperScreen,
            2 => DisplayMode::VirtualExtended,
            _ => {
                if prev_mode == DisplayMode::PhysicalPrivacy {
                    DisplayMode::PhysicalPrivacy
                } else {
                    DisplayMode::Physical
                }
            }
        };
        if let Ok(mut mg) = self.cur_mode.lock() {
            *mg = eff_mode;
        }
        unsafe {
            fd_host_win_set_privacy_curtain(if eff_mode == DisplayMode::PhysicalPrivacy {
                1
            } else {
                0
            });
        }

        let prev_active_id = self.active_display_id();
        let prev_fps = self.cur_fps.lock().map(|g| *g).unwrap_or(120);
        let prev_dpi = self.cur_dpi.lock().map(|g| *g).unwrap_or(None);

        let still_active = displays
            .iter()
            .find(|d| d.enabled && d.id.eq_ignore_ascii_case(prev_active_id.trim()));
        let chosen = still_active
            .or_else(|| displays.iter().find(|d| d.enabled && d.is_primary))
            .or_else(|| displays.iter().find(|d| d.enabled));

        let resolved_id = chosen.map(|d| d.id.clone()).unwrap_or_default();
        let (rl, rt, rw, rh, _rfps) = if !resolved_id.is_empty() {
            query_win_display_rect(&resolved_id).unwrap_or_else(|| {
                chosen
                    .map(|d| (d.left, d.top, d.width as i32, d.height as i32, d.fps as i32))
                    .unwrap_or((0, 0, 1920, 1080, prev_fps as i32))
            })
        } else {
            let mut pw = 1920;
            let mut ph = 1080;
            unsafe { fd_host_win_primary_display_size(&mut pw, &mut ph) };
            (0, 0, pw.max(640), ph.max(480), prev_fps as i32)
        };
        let eff_w = (rw.max(640) as u32) & !1;
        let eff_h = (rh.max(480) as u32) & !1;
        let eff_fps = prev_fps.clamp(30, 240);

        if let Ok(mut rg) = self.input_rect.lock() {
            *rg = (rl, rt, rw, rh);
        }
        unsafe {
            fd_host_win_set_input_monitor_rect(rl, rt, rw, rh);
        }
        let target_changed = !resolved_id.eq_ignore_ascii_case(prev_active_id.trim());
        if let Ok(mut dg) = self.active_display_id.lock() {
            *dg = resolved_id.clone();
        }

        // Reconfigure capture whenever the active target changed or Windows reset DXGI outputs
        let g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
        if !g.is_null() {
            if target_changed {
                let c_dev = CString::new(resolved_id.as_str()).ok();
                let dev_ptr = c_dev
                    .as_ref()
                    .map(|c| c.as_ptr())
                    .unwrap_or(std::ptr::null());
                unsafe {
                    fd_host_win_capture_reconfigure_display(
                        *g,
                        eff_w as i32,
                        eff_h as i32,
                        eff_fps as i32,
                        dev_ptr,
                    );
                }
            } else {
                unsafe { fd_host_win_capture_force_idr(*g) };
            }
        }

        Ok((
            eff_w,
            eff_h,
            eff_fps,
            eff_mode,
            prev_dpi,
            resolved_id,
            displays,
        ))
    }

    fn set_privacy_screen(&self, enabled: bool) -> Result<(), String> {
        if !self.secondary_display {
            let cur = self
                .cur_mode
                .lock()
                .map(|g| *g)
                .unwrap_or(DisplayMode::Physical);
            if matches!(cur, DisplayMode::Physical | DisplayMode::PhysicalPrivacy) {
                unsafe {
                    fd_host_win_set_privacy_curtain(if enabled { 1 } else { 0 });
                }
                if let Ok(mut mg) = self.cur_mode.lock() {
                    *mg = if enabled {
                        DisplayMode::PhysicalPrivacy
                    } else {
                        DisplayMode::Physical
                    };
                }
            }
        }
        Ok(())
    }

    fn desktop_state(&self) -> DesktopState {
        let g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_null() {
            return DesktopState::Normal;
        }
        match unsafe { fd_host_win_capture_desktop_state(*g) } {
            1 => DesktopState::LockScreen,
            2 => DesktopState::UacSecureDesktop,
            3 => DesktopState::Reattaching,
            _ => DesktopState::Normal,
        }
    }

    fn has_deferred_display(&self) -> bool {
        self.deferred_display
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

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
        if self.secondary_display {
            return None;
        }
        if unsafe { fd_host_win_is_session_locked() != 0 } {
            return None;
        }
        let pending = self
            .deferred_display
            .lock()
            .ok()
            .and_then(|mut g| g.take())?;
        let (mode, w, h, fps, dpi) = pending;
        eprintln!(
            "[FastDesk WinCore] Windows unlocked — promoting deferred display mode {:?} ({}x{}@{})",
            mode, w, h, fps
        );
        Some(self.set_display(w, h, fps, mode, dpi, None))
    }

    fn stop(&self) {
        let mut activity = WIN_DISPLAY_ACTIVITY
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let ptr = {
            let mut g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
            let p = *g;
            *g = std::ptr::null_mut();
            p
        };
        if ptr.is_null() {
            return;
        }
        unsafe { fd_host_win_capture_stop(ptr) };
        // Only the primary session owns virtual display & privacy curtain lifecycle; closing an
        // auxiliary monitor window MUST NEVER disturb VDD or primary display topology!
        if self.secondary_display {
            activity.secondary_sessions -= 1;
        } else {
            activity.mobile_super = false;
            unsafe {
                fd_host_win_set_privacy_curtain(0);
                fd_host_win_set_input_monitor_rect(0, 0, 0, 0);
                fd_host_win_vdd_teardown();
            }
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for WinCoreEncoderSession {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Native Windows DXGI + NVENC/MF + SudoVDA Super Screen + WASAPI + SendInput backend plugged directly into `fastdesk-core-proto`.
pub struct WinCoreBackend {
    hostname: String,
    allow_unlock: bool,
    codec_mask: u32,
    vdd_available: bool,
    #[cfg(target_os = "windows")]
    input_tx: std::sync::mpsc::Sender<WinInputCmd>,
}

impl WinCoreBackend {
    /// A per-user host cannot broker credentials to the secure desktop.
    pub fn interactive_user(hostname: String) -> Self {
        let mut backend = Self::new(hostname);
        backend.allow_unlock = false;
        backend
    }

    pub fn new(hostname: String) -> Self {
        #[cfg(target_os = "windows")]
        let (probed, vdd_available) = unsafe {
            let activity = WIN_DISPLAY_ACTIVITY
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if !activity.mobile_super && activity.secondary_sessions == 0 {
                fd_host_win_vdd_recover_if_needed();
            }
            (
                fd_host_win_probe_codecs(),
                fd_host_win_vdd_is_available() != 0,
            )
        };
        #[cfg(not(target_os = "windows"))]
        let (probed, vdd_available) = (0u32, false);

        let valid_mask =
            SCM_H264 | SCM_HEVC | SCM_HEVC_MAIN10 | SCM_HEVC_REXT8_444 | SCM_HEVC_REXT10_444;
        let codec_mask = SCM_H264 | (probed & valid_mask);
        Self {
            hostname,
            allow_unlock: true,
            codec_mask,
            vdd_available,
            #[cfg(target_os = "windows")]
            input_tx: spawn_win_input_worker(),
        }
    }
}

impl CoreMediaBackend for WinCoreBackend {
    fn host_name(&self) -> String {
        self.hostname.clone()
    }

    fn host_os(&self) -> OsKind {
        OsKind::Windows
    }

    fn capabilities(&self) -> HostCapabilities {
        let mut codecs = Vec::new();
        if (self.codec_mask
            & (SCM_HEVC | SCM_HEVC_MAIN10 | SCM_HEVC_REXT8_444 | SCM_HEVC_REXT10_444))
            != 0
        {
            codecs.push(VideoCodec::Hevc);
        }
        codecs.push(VideoCodec::H264);
        let gamepad_ready = {
            #[cfg(target_os = "windows")]
            {
                std::env::var_os("FASTDESK_DISABLE_GAMEPAD").is_none()
                    && matches!(
                        gamepad::vigembus_status(),
                        Ok(gamepad::VigembusStatus::Running)
                    )
            }
            #[cfg(not(target_os = "windows"))]
            {
                false
            }
        };
        HostCapabilities {
            extensions: fastdesk_core_proto::control::ExtensionCapabilities {
                supports_cursor_sync: cfg!(target_os = "windows"),
                supports_mic_passthrough: cfg!(target_os = "windows")
                    && std::env::var_os("FASTDESK_DISABLE_MIC").is_none(),
                supports_gamepad: gamepad_ready,
                ..Default::default()
            },
            codecs,
            supports_444: (self.codec_mask & (SCM_HEVC_REXT10_444 | SCM_HEVC_REXT8_444)) != 0,
            supports_10bit: (self.codec_mask & (SCM_HEVC_MAIN10 | SCM_HEVC_REXT10_444)) != 0,
            supports_virtual_display: self.vdd_available,
            supports_privacy_screen: true,
            supports_dynamic_bitrate: true,
            supports_vfr: false,
            supports_input_seq: true,
            supports_clipboard: true,
        }
    }

    fn open_gamepad_backend(
        &self,
    ) -> Option<Box<dyn fastdesk_core_proto::gamepad::VirtualGamepadBackend>> {
        #[cfg(target_os = "windows")]
        {
            gamepad::open_win_gamepad_backend()
        }
        #[cfg(not(target_os = "windows"))]
        {
            None
        }
    }

    fn open_mic_sink(
        &self,
    ) -> Option<tokio::sync::mpsc::Sender<fastdesk_core_proto::mic::MicPacket>> {
        mic_host::open_win_mic_sink()
    }

    fn pre_unlock_if_locked(&self, password: &str) -> Result<bool, String> {
        #[cfg(target_os = "windows")]
        {
            unsafe { fd_host_win_wake_display() };
            if unsafe { fd_host_win_is_session_locked() == 0 } {
                return Ok(false);
            }
            self.unlock_host_desktop(password)?;
            // Give Windows 11 DWM & LogonUI teardown time to finish settling onto Default desktop
            // before start_session probes `fd_host_win_is_session_locked()` and applies SuperScreen.
            std::thread::sleep(std::time::Duration::from_millis(120));
            for _ in 0..14 {
                if unsafe { fd_host_win_is_session_locked() == 0 } {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Ok(true)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = password;
            Ok(false)
        }
    }

    fn list_displays(&self) -> Vec<RemoteDisplayInfo> {
        #[cfg(target_os = "windows")]
        {
            list_win_displays()
        }
        #[cfg(not(target_os = "windows"))]
        {
            Vec::new()
        }
    }

    fn start_session(
        &self,
        spec: StreamSpec,
        sink: CoreFrameSink,
    ) -> Result<(StreamSpec, Box<dyn CoreEncoderSession>), String> {
        #[cfg(target_os = "windows")]
        {
            let mut activity = WIN_DISPLAY_ACTIVITY
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if activity.mobile_super {
                return Err("手机大字屏会话正在独占显示配置".into());
            }
            if spec.target_display_id.as_deref().map(str::trim) == Some(MOBILE_SUPER_TARGET) {
                return Err("手机大字屏需要在已连接的会话上配置".into());
            }
            let has_hevc = (self.codec_mask
                & (SCM_HEVC | SCM_HEVC_MAIN10 | SCM_HEVC_REXT8_444 | SCM_HEVC_REXT10_444))
                != 0;
            let use_hevc = spec.codec != VideoCodec::H264 && has_hevc;
            let has_10_444 = (self.codec_mask & SCM_HEVC_REXT10_444) != 0;
            let has_8_444 = (self.codec_mask & SCM_HEVC_REXT8_444) != 0;
            let has_main10 = (self.codec_mask & SCM_HEVC_MAIN10) != 0;

            let (codec_mode, use_444, use_10bit) = if !use_hevc {
                (0, false, false)
            } else if spec.chroma444 && spec.ten_bit && has_10_444 {
                (3, true, true)
            } else if spec.chroma444 && has_10_444 {
                (3, true, true)
            } else if spec.chroma444 && has_8_444 {
                (4, true, false)
            } else if spec.ten_bit && has_main10 {
                (2, false, true)
            } else {
                (1, false, false)
            };

            let codec = if use_hevc {
                VideoCodec::Hevc
            } else {
                VideoCodec::H264
            };
            let mut base_flags = 0u8;
            if use_444 {
                base_flags |= VIDEO_FLAG_CHROMA_444;
            }
            if use_10bit {
                base_flags |= VIDEO_FLAG_BIT_DEPTH_10;
            }
            if spec.color_full_range {
                base_flags |= VIDEO_FLAG_FULL_RANGE;
            }

            // Secondary auxiliary monitor window: capture the requested display directly WITHOUT
            // altering VDD topology or duplicating audio!
            if spec.secondary_display {
                let displays = list_win_displays();
                let target_id = spec
                    .target_display_id
                    .clone()
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| {
                        displays
                            .iter()
                            .find(|d| d.enabled && !d.is_primary)
                            .or_else(|| displays.iter().find(|d| d.enabled))
                            .map(|d| d.id.clone())
                    })
                    .ok_or_else(|| "未找到可用于辅助窗口的活跃显示器".to_string())?;
                let (rl, rt, rw, rh, _rfps) = query_win_display_rect(&target_id)
                    .ok_or_else(|| format!("目标显示器 {target_id} 当前不可用"))?;
                // Always preserve the secondary monitor's exact native aspect ratio
                let eff_w = (rw.max(640) as u32) & !1;
                let eff_h = (rh.max(480) as u32) & !1;
                let eff_fps = spec.fps.clamp(30, 120);
                let c_dev = CString::new(target_id.as_str()).ok();
                let dev_ptr = c_dev
                    .as_ref()
                    .map(|c| c.as_ptr())
                    .unwrap_or(std::ptr::null());

                let ctx = Arc::new(CoreWinCallbackCtx {
                    sink,
                    codec,
                    base_flags,
                });
                let raw = unsafe {
                    fd_host_win_capture_start_ex(
                        eff_w as i32,
                        eff_h as i32,
                        eff_fps as i32,
                        spec.bitrate_kbps.clamp(4_000, 60_000) as i32,
                        codec_mode,
                        dev_ptr,
                        on_core_video_frame,
                        None, // No duplicate audio on secondary monitor window!
                        Some(on_core_cursor_shape),
                        Some(on_core_cursor_epoch),
                        Arc::as_ptr(&ctx) as *mut c_void,
                    )
                };
                if raw.is_null() {
                    return Err(format!("启动辅助屏幕 ({target_id}) 硬件采集编码器失败"));
                }
                let mut negotiated = spec;
                negotiated.width = eff_w;
                negotiated.height = eff_h;
                negotiated.fps = eff_fps;
                negotiated.codec = codec;
                negotiated.chroma444 = use_444;
                negotiated.ten_bit = use_10bit;
                negotiated.target_display_id = Some(target_id.clone());
                activity.secondary_sessions += 1;
                return Ok((
                    negotiated,
                    Box::new(WinCoreEncoderSession {
                        raw: Mutex::new(raw),
                        _ctx_keepalive: ctx,
                        cur_mode: Mutex::new(DisplayMode::Physical),
                        cur_fps: Mutex::new(eff_fps),
                        cur_dpi: Mutex::new(None),
                        active_display_id: Mutex::new(target_id),
                        input_rect: Mutex::new((rl, rt, rw, rh)),
                        input_tx: self.input_tx.clone(),
                        deferred_display: Mutex::new(None),
                        secondary_display: true,
                    }),
                ));
            }

            // Primary session: wake Modern Standby display first, and if Windows is currently
            // locked (Winlogon / LockApp), defer SuperScreen / VirtualExtended / PrivacyCurtain
            // topology changes until AFTER unlock! Changing SetDisplayConfig while locked causes
            // ERROR_BAD_CONFIGURATION (rc=1610) or freezes Windows 11 LogonUI during unlock.
            unsafe { fd_host_win_wake_display() };
            let locked_on_start = unsafe { fd_host_win_is_session_locked() != 0 };
            let (init_mode, deferred_display) = if locked_on_start
                && spec.display_mode != DisplayMode::Physical
            {
                eprintln!(
                    "[FastDesk WinCore] Windows is locked on connect — starting on Physical lock screen and deferring {:?} until unlock",
                    spec.display_mode
                );
                (
                    DisplayMode::Physical,
                    Some((
                        spec.display_mode,
                        spec.width,
                        spec.height,
                        spec.fps,
                        spec.dpi_percent,
                    )),
                )
            } else {
                (spec.display_mode, None)
            };
            let mut applied = apply_windows_display_mode(
                init_mode,
                spec.width,
                spec.height,
                spec.fps,
                if deferred_display.is_some() {
                    None
                } else {
                    spec.dpi_percent
                },
                false,
            );
            // Honor explicit target_display_id on initial Physical / PhysicalPrivacy connect if specified
            if matches!(
                applied.mode,
                DisplayMode::Physical | DisplayMode::PhysicalPrivacy
            ) {
                if let Some(ref tid) = spec.target_display_id {
                    if !tid.trim().is_empty() {
                        if let Some((rl, rt, rw, rh, _)) = query_win_display_rect(tid.trim()) {
                            let (fit_w, fit_h) = fit_aspect_even(
                                rw.max(640) as u32,
                                rh.max(480) as u32,
                                spec.width.max(640),
                                spec.height.max(480),
                            );
                            applied.device_name = tid.trim().to_string();
                            applied.rect = (rl, rt, rw, rh);
                            applied.width = fit_w;
                            applied.height = fit_h;
                            unsafe { fd_host_win_set_input_monitor_rect(rl, rt, rw, rh) };
                        }
                    }
                }
            }
            let displays_now = list_win_displays();
            let resolved_active_id = if !applied.device_name.is_empty() {
                applied.device_name.clone()
            } else {
                displays_now
                    .iter()
                    .find(|d| d.enabled && d.is_primary)
                    .or_else(|| displays_now.iter().find(|d| d.enabled))
                    .map(|d| d.id.clone())
                    .unwrap_or_default()
            };

            let c_dev = if applied.device_name.is_empty() {
                None
            } else {
                CString::new(applied.device_name.as_str()).ok()
            };
            let dev_ptr = c_dev
                .as_ref()
                .map(|c| c.as_ptr())
                .unwrap_or(std::ptr::null());

            let ctx = Arc::new(CoreWinCallbackCtx {
                sink,
                codec,
                base_flags,
            });
            let raw = unsafe {
                fd_host_win_capture_start_ex(
                    applied.width as i32,
                    applied.height as i32,
                    applied.fps as i32,
                    spec.bitrate_kbps as i32,
                    codec_mode,
                    dev_ptr,
                    on_core_video_frame,
                    Some(on_core_audio_frame),
                    Some(on_core_cursor_shape),
                    Some(on_core_cursor_epoch),
                    Arc::as_ptr(&ctx) as *mut c_void,
                )
            };
            if raw.is_null() {
                unsafe {
                    fd_host_win_set_privacy_curtain(0);
                    fd_host_win_set_input_monitor_rect(0, 0, 0, 0);
                    fd_host_win_vdd_teardown();
                }
                return Err("启动 Windows 硬件采集编码器失败".into());
            }

            let mut negotiated = spec;
            negotiated.width = applied.width;
            negotiated.height = applied.height;
            negotiated.fps = applied.fps;
            negotiated.codec = codec;
            negotiated.chroma444 = use_444;
            negotiated.ten_bit = use_10bit;
            negotiated.display_mode = applied.mode;
            negotiated.virtual_display = applied.mode.uses_virtual_display();
            negotiated.privacy_screen = applied.mode.hides_physical_displays();
            negotiated.dpi_percent = applied.dpi_percent;
            negotiated.target_display_id = if resolved_active_id.is_empty() {
                None
            } else {
                Some(resolved_active_id.clone())
            };
            Ok((
                negotiated,
                Box::new(WinCoreEncoderSession {
                    raw: Mutex::new(raw),
                    _ctx_keepalive: ctx,
                    cur_mode: Mutex::new(applied.mode),
                    cur_fps: Mutex::new(applied.fps),
                    cur_dpi: Mutex::new(applied.dpi_percent),
                    active_display_id: Mutex::new(resolved_active_id),
                    input_rect: Mutex::new(applied.rect),
                    input_tx: self.input_tx.clone(),
                    deferred_display: Mutex::new(deferred_display),
                    secondary_display: false,
                }),
            ))
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (spec, sink);
            Err("WinCoreBackend is only available on Windows".into())
        }
    }

    fn handle_input(&self, event: CoreInputEvent) {
        #[cfg(target_os = "windows")]
        {
            let _ = self.input_tx.send(WinInputCmd { rect: None, event });
        }
        #[cfg(not(target_os = "windows"))]
        let _ = event;
    }

    fn lock_host_screen(&self) {
        #[cfg(target_os = "windows")]
        unsafe {
            fd_host_win_lock_workstation();
        }
    }

    fn unlock_host_desktop(&self, password: &str) -> Result<(), String> {
        if !self.allow_unlock {
            return Err("Desktop unlock requires the installed host".into());
        }
        unlock_windows_desktop(password)
    }

    fn host_clipboard_seq(&self) -> Option<u64> {
        #[cfg(target_os = "windows")]
        if unsafe { fd_host_win_clipboard_probe_active() } != 0 {
            return None;
        }
        let seq = fastdesk_clipboard::clipboard_change_seq()?;
        #[cfg(target_os = "windows")]
        {
            let delta = unsafe { fd_host_win_clipboard_seq_delta() };
            Some(seq.saturating_sub(delta))
        }
        #[cfg(not(target_os = "windows"))]
        {
            Some(seq)
        }
    }

    fn read_host_clipboard(&self) -> Option<(u8, [u8; 32], Vec<u8>, Option<u64>)> {
        #[cfg(target_os = "windows")]
        if unsafe { fd_host_win_clipboard_probe_active() } != 0 {
            return None;
        }
        fastdesk_clipboard::read_clipboard_raw().map(|raw| {
            #[cfg(target_os = "windows")]
            let adj_seq = raw
                .change_seq
                .map(|s| s.saturating_sub(unsafe { fd_host_win_clipboard_seq_delta() }));
            #[cfg(not(target_os = "windows"))]
            let adj_seq = raw.change_seq;
            (raw.kind, raw.sha256, raw.bytes, adj_seq)
        })
    }

    fn write_host_clipboard(
        &self,
        kind: u8,
        data: &[u8],
    ) -> Result<([u8; 32], Option<u64>), String> {
        let receipt = fastdesk_clipboard::write_clipboard_raw(kind, data)?;
        #[cfg(target_os = "windows")]
        let adj_seq = receipt
            .change_seq
            .map(|s| s.saturating_sub(unsafe { fd_host_win_clipboard_seq_delta() }));
        #[cfg(not(target_os = "windows"))]
        let adj_seq = receipt.change_seq;
        Ok((receipt.sha256_bytes, adj_seq))
    }
}

/// Probe hardware video encoder codec bitmask on Windows (honors `FASTDESK_FORCE_MF_ENCODER`
/// and `FASTDESK_MF_ENCODER_VENDOR` for automated Intel/AMD/SW validation).
#[cfg(target_os = "windows")]
pub fn probe_win_codecs_mask() -> u32 {
    unsafe { fd_host_win_probe_codecs() }
}

/// Toggle the Windows `WDA_EXCLUDEFROMCAPTURE` blackout privacy curtain directly (for live tests).
#[cfg(target_os = "windows")]
pub fn set_win_privacy_curtain(enabled: bool) {
    unsafe {
        fd_host_win_set_privacy_curtain(if enabled { 1 } else { 0 });
    }
}

// These bits are set by WinCaptureSession at frame delivery, not by codec probing.
#[cfg(target_os = "windows")]
fn capture_backend(paths: u32) -> &'static str {
    match paths {
        0 => "none",
        1 => "mf",
        2 => "nvenc_same_gpu",
        4 => "nvenc_cross_gpu",
        6 => "nvenc_both",
        _ => "mixed_or_unknown",
    }
}

#[cfg(target_os = "windows")]
fn check_capture_backend(codec_mode: i32, paths: u32) -> Result<(), String> {
    println!(
        "[WIN_CAPTURE] backend={} paths={paths} mode={codec_mode}",
        capture_backend(paths)
    );
    // The MF fallback uses NV12 input even if a 4:4:4 session was requested.
    if matches!(codec_mode, 3 | 4) && !matches!(paths, 2 | 4 | 6) {
        return Err(format!(
            "4:4:4 requires actual NVENC output, got {}",
            capture_backend(paths)
        ));
    }
    Ok(())
}

/// Encode eight synthetic 1280×720 BGRA frames on one hardware NVIDIA device in
/// NVENC HEVC mode 3 (10-bit 4:4:4). The first frame has red, green, blue, and
/// yellow quadrants in raster order, which rotate each frame. Returns Annex B
/// access units and their keyframe flags for hardware decoder verification.
#[cfg(target_os = "windows")]
pub fn test_nvenc_same_gpu_pattern() -> Result<Vec<(Vec<u8>, bool)>, String> {
    extern "C" fn on_frame(ctx: *mut c_void, data: *const u8, len: usize, idr: bool) {
        // The native probe calls back synchronously while both buffers are live.
        let frames = unsafe { &mut *ctx.cast::<Vec<(Vec<u8>, bool)>>() };
        let data = unsafe { std::slice::from_raw_parts(data, len) };
        frames.push((data.to_vec(), idr));
    }

    let mut frames: Vec<(Vec<u8>, bool)> = Vec::with_capacity(8);
    let error = unsafe {
        fd_host_win_test_nvenc_same_gpu_pattern(on_frame, (&mut frames as *mut Vec<_>).cast())
    };
    if !error.is_null() {
        return Err(unsafe { std::ffi::CStr::from_ptr(error) }
            .to_string_lossy()
            .into_owned());
    }
    if frames.len() != 8 {
        return Err(format!(
            "expected 8 synthetic NVENC frames, got {}",
            frames.len()
        ));
    }
    let (first, is_idr) = &frames[0];
    // Unlike the normal transport keyframe flag, accept only literal HEVC IDR
    // NAL types here, not other intra random-access frame types.
    let has_idr = first
        .windows(5)
        .any(|bytes| bytes[..3] == [0, 0, 1] && matches!((bytes[3] >> 1) & 0x3f, 19 | 20));
    if !*is_idr || !has_idr {
        return Err("first synthetic NVENC frame has no HEVC IDR NAL unit".into());
    }
    if frames[1..].iter().all(|(_, idr)| *idr) {
        return Err("expected a non-keyframe after the synthetic NVENC IDR".into());
    }
    let keyframes = frames.iter().filter(|(_, idr)| *idr).count();
    println!(
        "[WIN_NVENC_PATTERN] source=synthetic_nvidia_d3d11 backend=nvenc_same_gpu mode=3 size=1280x720 frames={} keyframes={keyframes}",
        frames.len()
    );
    Ok(frames)
}

/// Capture live desktop frames through the native Windows DXGI + NVENC/MF encoder pipeline and
/// return `(annexb_bytes, is_idr)` frames for cross-crate hardware encoder/decoder verification.
#[cfg(target_os = "windows")]
pub fn test_capture_encoded_frames(
    width: u32,
    height: u32,
    fps: u32,
    bitrate_kbps: u32,
    codec_mode: i32,
    duration_ms: u64,
    reconfig_bitrate_kbps: Option<u32>,
) -> Result<Vec<(Vec<u8>, bool)>, String> {
    struct Collector {
        frames: Mutex<Vec<(Vec<u8>, bool)>>,
    }
    extern "C" fn on_vid(
        ctx: *mut c_void,
        data: *const u8,
        len: usize,
        is_idr: bool,
        _pts: u32,
        _enc_tenths: u16,
    ) {
        if ctx.is_null() || data.is_null() || len == 0 {
            return;
        }
        let col = unsafe { &*(ctx as *const Collector) };
        let slice = unsafe { std::slice::from_raw_parts(data, len) };
        if let Ok(mut g) = col.frames.lock() {
            if g.len() < 120 {
                g.push((slice.to_vec(), is_idr));
            }
        }
    }
    extern "C" fn on_aud(_ctx: *mut c_void, _data: *const u8, _len: usize) {}

    let col = Box::new(Collector {
        frames: Mutex::new(Vec::new()),
    });
    let ctx_ptr = (&*col as *const Collector) as *mut c_void;
    let h = unsafe {
        fd_host_win_capture_start(
            width as i32,
            height as i32,
            fps as i32,
            bitrate_kbps as i32,
            codec_mode,
            on_vid,
            on_aud,
            ctx_ptr,
        )
    };
    if h.is_null() {
        return Err("fd_host_win_capture_start returned null".into());
    }
    let half = (duration_ms / 2).max(150);
    std::thread::sleep(std::time::Duration::from_millis(half));
    if let Some(new_br) = reconfig_bitrate_kbps {
        unsafe { fd_host_win_capture_set_bitrate(h, new_br as i32) };
    }
    std::thread::sleep(std::time::Duration::from_millis(half));
    let paths = unsafe { fd_host_win_capture_encoder_paths(h) };
    unsafe { fd_host_win_capture_stop(h) };
    check_capture_backend(codec_mode, paths)?;

    let frames = col.frames.lock().map(|g| g.clone()).unwrap_or_default();
    Ok(frames)
}

#[cfg(test)]
mod aspect_tests {
    use super::fit_aspect_even;

    #[test]
    fn mobile_super_rejects_dimensions_that_could_break_the_desktop_layout() {
        use super::valid_mobile_super_size;

        assert!(valid_mobile_super_size(1440, 3200, Some(225)));
        assert!(valid_mobile_super_size(1280, 3800, Some(200)));
        assert!(!valid_mobile_super_size(1438, 3200, Some(225)));
        assert!(!valid_mobile_super_size(1441, 3200, Some(225)));
        assert!(!valid_mobile_super_size(3840, 3840, Some(200)));
        assert!(!valid_mobile_super_size(1920, 1080, Some(150)));
        assert!(!valid_mobile_super_size(u32::MAX, 3200, Some(225)));
    }

    #[test]
    fn fit_aspect_even_preserves_aspect_and_caps_4k_fallback() {
        assert_eq!(fit_aspect_even(3840, 2160, 2560, 1600), (2560, 1440));
        assert_eq!(fit_aspect_even(3840, 2160, 3840, 2400), (3840, 2160));
        assert_eq!(fit_aspect_even(2160, 3840, 2560, 1600), (900, 1600));
        assert_eq!(fit_aspect_even(1920, 1080, 2560, 1600), (1920, 1080));
    }

    #[test]
    fn build_win_command_line_quotes_paths_with_spaces() {
        let cmd = crate::build_win_command_line(
            std::path::Path::new(r"C:\Program Files\FastDesk\fastdesk-sidecar.exe"),
            &[
                "--apply-staged-update".into(),
                "--target".into(),
                r"C:\Users\Alex\AppData\Local\Programs\FastDesk".into(),
            ],
        );
        assert_eq!(
            cmd,
            r#""C:\Program Files\FastDesk\fastdesk-sidecar.exe" --apply-staged-update --target C:\Users\Alex\AppData\Local\Programs\FastDesk"#
        );
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static FRAME_COUNT: AtomicUsize = AtomicUsize::new(0);
    static IDR_COUNT: AtomicUsize = AtomicUsize::new(0);

    #[test]
    #[ignore = "requires a hardware NVIDIA device capable of HEVC 10-bit 4:4:4 encoding"]
    fn synthetic_nvenc_same_gpu_mode3_produces_idr_and_following_frames() {
        let frames =
            test_nvenc_same_gpu_pattern().expect("synthetic NVIDIA same-device encoding failed");
        assert_eq!(frames.len(), 8);
        assert!(frames[0].1);
        assert!(frames[1..].iter().any(|(_, idr)| !idr));
    }

    #[test]
    fn windows_cursor_conversion_and_delivery() {
        let error = unsafe { fd_host_win_check_cursor_logic() };
        if !error.is_null() {
            panic!(
                "{}",
                unsafe { std::ffi::CStr::from_ptr(error) }.to_string_lossy()
            );
        }
    }

    extern "C" fn test_video_cb(
        _ctx: *mut c_void,
        data: *const u8,
        len: usize,
        is_idr: bool,
        _pts: u32,
        _enc_tenths: u16,
    ) {
        if !data.is_null() && len > 16 {
            FRAME_COUNT.fetch_add(1, Ordering::Relaxed);
            if is_idr {
                IDR_COUNT.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    extern "C" fn test_audio_cb(_ctx: *mut c_void, _data: *const u8, _len: usize) {}

    #[test]
    fn capture_evidence_distinguishes_fallback_from_nvenc() {
        for paths in [0, 1, 3, 5, 7, 8] {
            assert!(check_capture_backend(3, paths).is_err());
            assert!(check_capture_backend(4, paths).is_err());
        }
        for paths in [2, 4, 6] {
            assert!(check_capture_backend(3, paths).is_ok());
        }
        assert_eq!(capture_backend(1), "mf");
        assert!(check_capture_backend(1, 1).is_ok());
        assert_eq!(capture_backend(2), "nvenc_same_gpu");
        assert_eq!(capture_backend(4), "nvenc_cross_gpu");
    }

    #[test]
    fn windows_native_capture_and_hw_encode_produces_real_idr_frames() {
        let mask = unsafe { fd_host_win_probe_codecs() };
        println!("windows host hardware codec mask: 0x{mask:x}");
        let mode = if (mask & SCM_HEVC_REXT10_444) != 0 {
            3
        } else if (mask & SCM_HEVC_MAIN10) != 0 {
            2
        } else if (mask & SCM_HEVC) != 0 {
            1
        } else {
            0
        };
        println!("testing windows native capture+encode with codec_mode={mode}");
        FRAME_COUNT.store(0, Ordering::Relaxed);
        IDR_COUNT.store(0, Ordering::Relaxed);

        let h = unsafe {
            fd_host_win_capture_start(
                1920,
                1080,
                60,
                40_000,
                mode,
                test_video_cb,
                test_audio_cb,
                std::ptr::null_mut(),
            )
        };
        assert!(!h.is_null(), "fd_host_win_capture_start returned null");
        std::thread::sleep(std::time::Duration::from_millis(600));
        unsafe { fd_host_win_capture_set_bitrate(h, 80_000) };
        let ds = unsafe { fd_host_win_capture_desktop_state(h) };
        println!("live desktop_state={ds}");
        std::thread::sleep(std::time::Duration::from_millis(600));
        // Driver initialization can exceed 1.2 s on a cold start. Bound the
        // extra wait and sample the live handle before stop destroys it.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while IDR_COUNT.load(Ordering::Relaxed) == 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let paths = unsafe { fd_host_win_capture_encoder_paths(h) };
        unsafe { fd_host_win_capture_stop(h) };

        let frames = FRAME_COUNT.load(Ordering::Relaxed);
        let idrs = IDR_COUNT.load(Ordering::Relaxed);
        println!("captured+encoded frames={frames}, idrs={idrs}");
        check_capture_backend(mode, paths).expect("wrong 4:4:4 encoder");
        assert_ne!(paths, 0, "no live encoder delivery was observed");
        assert!(
            frames >= 1,
            "expected >=1 encoded frame from DXGI/GDI + MF encoder"
        );
        assert!(idrs >= 1, "expected >=1 IDR keyframe");
    }

    #[test]
    #[ignore = "live Windows host test: Intel iGPU MF capture+encode + ICodecAPI bitrate reconfig + PhysicalPrivacy curtain"]
    fn verify_win_intel_igpu_mf_encode_and_privacy_curtain() {
        std::env::set_var("FASTDESK_FORCE_MF_ENCODER", "1");
        std::env::set_var("FASTDESK_MF_ENCODER_VENDOR", "intel");
        let mask = probe_win_codecs_mask();
        println!("[HOST_WIN_INTEL] probed codec_mask=0x{mask:x}");
        assert_ne!(mask & SCM_H264, 0);
        assert_eq!(
            mask & SCM_HEVC_REXT10_444,
            0,
            "NVENC 4:4:4 must be skipped under FASTDESK_FORCE_MF_ENCODER=1"
        );
        let mode = if (mask & SCM_HEVC) != 0 { 1 } else { 0 };

        set_win_privacy_curtain(true);
        let frames = test_capture_encoded_frames(1280, 720, 30, 12_000, mode, 1800, Some(24_000))
            .expect("Intel MF capture+encode failed");
        set_win_privacy_curtain(false);

        std::env::remove_var("FASTDESK_FORCE_MF_ENCODER");
        std::env::remove_var("FASTDESK_MF_ENCODER_VENDOR");

        let idrs = frames.iter().filter(|(_, idr)| *idr).count();
        println!(
            "[HOST_WIN_INTEL] mode={mode} frames={} idrs={idrs}",
            frames.len()
        );
        assert!(frames.len() >= 2, "expected >=2 Intel MF encoded frames");
        assert!(idrs >= 1, "expected >=1 IDR keyframe from Intel MF encoder");
    }

    #[test]
    fn custom_non_uia_window_ocr_selection_and_whitespace_rejection() {
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default)]
        struct FdDesktopRect {
            x: f64,
            y: f64,
            w: f64,
            h: f64,
        }

        #[repr(C)]
        struct PaintSTRUCT {
            hdc: *mut c_void,
            erase: i32,
            rc_paint: [i32; 4],
            restore: i32,
            inc_update: i32,
            rgb_reserved: [u8; 32],
        }

        #[repr(C)]
        struct WndClassW {
            style: u32,
            wnd_proc: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize,
            cls_extra: i32,
            wnd_extra: i32,
            instance: *mut c_void,
            icon: *mut c_void,
            cursor: *mut c_void,
            background: *mut c_void,
            menu_name: *const u16,
            class_name: *const u16,
        }

        #[repr(C)]
        struct Msg {
            hwnd: *mut c_void,
            message: u32,
            wparam: usize,
            lparam: isize,
            time: u32,
            pt: [i32; 2],
        }

        extern "C" {
            fn fd_desktop_active(id: *const c_char, display: *mut FdDesktopRect) -> i32;
            fn fd_desktop_selection(
                action: i32,
                has_point: i32,
                x: f64,
                y: f64,
                display: *const FdDesktopRect,
                rect: *mut FdDesktopRect,
                out: *mut u8,
                capacity: i32,
            ) -> i32;
        }

        extern "system" {
            fn GetModuleHandleW(name: *const u16) -> *mut c_void;
            fn RegisterClassW(wc: *const WndClassW) -> u16;
            fn CreateWindowExW(
                ex_style: u32,
                class_name: *const u16,
                window_name: *const u16,
                style: u32,
                x: i32,
                y: i32,
                w: i32,
                h: i32,
                parent: *mut c_void,
                menu: *mut c_void,
                instance: *mut c_void,
                param: *mut c_void,
            ) -> *mut c_void;
            fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
            fn UpdateWindow(hwnd: *mut c_void) -> i32;
            fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
            fn DestroyWindow(hwnd: *mut c_void) -> i32;
            fn DefWindowProcW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
            fn BeginPaint(hwnd: *mut c_void, ps: *mut PaintSTRUCT) -> *mut c_void;
            fn EndPaint(hwnd: *mut c_void, ps: *const PaintSTRUCT) -> i32;
            fn FillRect(hdc: *mut c_void, rc: *const [i32; 4], brush: *mut c_void) -> i32;
            fn GetStockObject(idx: i32) -> *mut c_void;
            fn CreateFontW(
                h: i32,
                w: i32,
                esc: i32,
                ori: i32,
                weight: i32,
                italic: u32,
                underline: u32,
                strike: u32,
                charset: u32,
                out_prec: u32,
                clip_prec: u32,
                quality: u32,
                pitch_family: u32,
                face: *const u16,
            ) -> *mut c_void;
            fn SelectObject(hdc: *mut c_void, obj: *mut c_void) -> *mut c_void;
            fn DeleteObject(obj: *mut c_void) -> i32;
            fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
            fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
            fn TextOutW(hdc: *mut c_void, x: i32, y: i32, s: *const u16, len: i32) -> i32;
            fn PeekMessageW(
                msg: *mut Msg,
                hwnd: *mut c_void,
                min: u32,
                max: u32,
                remove: u32,
            ) -> i32;
            fn TranslateMessage(msg: *const Msg) -> i32;
            fn DispatchMessageW(msg: *const Msg) -> isize;
            fn ClientToScreen(hwnd: *mut c_void, pt: *mut [i32; 2]) -> i32;
            fn SetThreadDpiAwarenessContext(ctx: isize) -> isize;
            fn GetDC(hwnd: *mut c_void) -> *mut c_void;
            fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
            fn GetPixel(hdc: *mut c_void, x: i32, y: i32) -> u32;
        }
        extern "C" {
            fn fd_win_ocr_available() -> i32;
        }

        unsafe extern "system" fn wnd_proc(
            hwnd: *mut c_void,
            msg: u32,
            wparam: usize,
            lparam: isize,
        ) -> isize {
            const WM_PAINT: u32 = 0x000F;
            if msg == WM_PAINT {
                let mut ps = std::mem::zeroed::<PaintSTRUCT>();
                let hdc = BeginPaint(hwnd, &mut ps);
                let white_brush = GetStockObject(0);
                let rc = [0, 0, 760, 260];
                FillRect(hdc, &rc, white_brush);
                let face: Vec<u16> = "Consolas\0".encode_utf16().collect();
                let font = CreateFontW(-28, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
                let old = SelectObject(hdc, font);
                SetBkMode(hdc, 1);
                SetTextColor(hdc, 0x00181818);
                let w1: Vec<u16> = "cobalt".encode_utf16().collect();
                let w2: Vec<u16> = "juniper".encode_utf16().collect();
                TextOutW(hdc, 40, 50, w1.as_ptr(), w1.len() as i32);
                TextOutW(hdc, 280, 50, w2.as_ptr(), w2.len() as i32);
                SelectObject(hdc, old);
                DeleteObject(font);
                EndPaint(hwnd, &ps);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        if unsafe { fd_host_win_desktop_controls_ready() } == 0 {
            println!("skipping live OCR selection test: interactive unlocked desktop unavailable");
            return;
        }
        if unsafe { fd_win_ocr_available() } == 0 {
            println!("skipping live OCR selection test: Windows.Media.Ocr language pack unavailable on this runner");
            return;
        }

        let mut display = FdDesktopRect::default();
        let empty_id = CString::new("").unwrap();
        if unsafe { fd_desktop_active(empty_id.as_ptr(), &mut display) } != 0 {
            return;
        }

        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let ui_thread = std::thread::spawn(move || unsafe {
            SetThreadDpiAwarenessContext(-4);
            let cls: Vec<u16> = "FastDeskOcrSelTestWnd\0".encode_utf16().collect();
            let title: Vec<u16> = "FastDesk OCR Selection Test\0".encode_utf16().collect();
            let hinst = GetModuleHandleW(std::ptr::null());
            let wc = WndClassW {
                style: 3,
                wnd_proc,
                cls_extra: 0,
                wnd_extra: 0,
                instance: hinst,
                icon: std::ptr::null_mut(),
                cursor: std::ptr::null_mut(),
                background: GetStockObject(0),
                menu_name: std::ptr::null(),
                class_name: cls.as_ptr(),
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0x0000_0008, // WS_EX_TOPMOST
                cls.as_ptr(),
                title.as_ptr(),
                0x9000_0000, // WS_POPUP | WS_VISIBLE
                (display.x as i32) + 80,
                (display.y as i32) + 80,
                640,
                220,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinst,
                std::ptr::null_mut(),
            );
            ShowWindow(hwnd, 5);
            UpdateWindow(hwnd);
            SetForegroundWindow(hwnd);
            let mut origin = [0i32, 0i32];
            ClientToScreen(hwnd, &mut origin);
            let _ = ready_tx.send(origin);

            let mut msg = std::mem::zeroed::<Msg>();
            while done_rx.try_recv().is_err() {
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, 1) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
            DestroyWindow(hwnd);
        });

        let origin = ready_rx.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(180));

        let screen_bg = unsafe {
            let dc = GetDC(std::ptr::null_mut());
            let px = if dc.is_null() {
                u32::MAX
            } else {
                let c = GetPixel(dc, origin[0] + 200, origin[1] + 175);
                ReleaseDC(std::ptr::null_mut(), dc);
                c
            };
            px
        };
        if screen_bg != 0x00FF_FFFF {
            let _ = done_tx.send(());
            let _ = ui_thread.join();
            println!(
                "skipping live OCR selection test: headless runner did not composite GDI canvas onto screen DC (bg=0x{screen_bg:08x})"
            );
            return;
        }

        let call_sel = |action: i32, pt: Option<(f64, f64)>| -> (i32, String, FdDesktopRect) {
            let mut rect = FdDesktopRect::default();
            let mut buf = vec![0u8; 1024];
            let (has_pt, x, y) = match pt {
                Some((px, py)) => (1, px, py),
                None => (0, 0.0, 0.0),
            };
            let code = unsafe {
                fd_desktop_selection(
                    action,
                    has_pt,
                    x,
                    y,
                    &display,
                    &mut rect,
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                )
            };
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            let txt = String::from_utf8_lossy(&buf[..end]).into_owned();
            (code, txt, rect)
        };

        // Hit "cobalt" at client (75, 64)
        let (code1, txt1, rect1) = call_sel(
            0,
            Some((f64::from(origin[0] + 75), f64::from(origin[1] + 64))),
        );
        // Hit "juniper" at client (320, 64)
        let (code2, txt2, rect2) = call_sel(
            0,
            Some((f64::from(origin[0] + 320), f64::from(origin[1] + 64))),
        );
        // Hit whitespace gap between "cobalt" and "juniper" at client (200, 64)
        let (code_gap, _, _) = call_sel(
            0,
            Some((f64::from(origin[0] + 200), f64::from(origin[1] + 64))),
        );
        // Hit blank bottom area at client (200, 175)
        let (code_blank, _, _) = call_sel(
            0,
            Some((f64::from(origin[0] + 200), f64::from(origin[1] + 175))),
        );
        // Clear selection
        let (code_clear, _, _) = call_sel(6, None);

        let _ = done_tx.send(());
        let _ = ui_thread.join();

        println!(
            "[OCR_SEL_TEST] w1=({code1}, '{txt1}', {rect1:?}) w2=({code2}, '{txt2}', {rect2:?}) gap={code_gap} blank={code_blank} clear={code_clear}"
        );
        assert_eq!(code1, 0, "expected Ok on custom GDI word 'cobalt'");
        assert_eq!(txt1.to_ascii_lowercase(), "cobalt");
        assert!(rect1.w > 10.0 && rect1.h > 8.0);
        assert_eq!(code2, 0, "expected Ok on custom GDI word 'juniper'");
        assert_eq!(txt2.to_ascii_lowercase(), "juniper");
        assert!(rect2.w > 10.0 && rect2.h > 8.0);
        assert_eq!(
            code_gap, -4,
            "expected NoTarget (-4) on inter-word whitespace"
        );
        assert_eq!(
            code_blank, -4,
            "expected NoTarget (-4) on empty canvas region"
        );
        assert_eq!(code_clear, 0);
    }
}
