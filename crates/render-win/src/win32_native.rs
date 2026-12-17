mod cursor_inbox;
mod synced_cursor;

use crate::keymap::{map_win_key, pressed_modifier_release_plan, ALL_MODIFIER_RELEASE_VKS};
use crate::mf_d3d11::{
    probe_hevc_444_decoder_available, probe_hevc_decoder_available, D3d11MfDecoder,
};
use crate::state::{compute_video_rect, WinSharedState};
use crate::wasapi_audio::WasapiOut;
use cursor_inbox::CursorInbox;
use fastdesk_core_proto::control::CoreInputEvent;
use fastdesk_input_map::{
    display::{DisplayShortcutStep, DisplayShortcuts},
    Modifiers,
};
use fastdesk_moonlight_client::{cancel_session, LaunchSessionInfo};
use fastdesk_proto::OsKind;
use std::collections::{HashSet, VecDeque};
use std::ffi::{c_void, CString};
use std::os::raw::{c_char, c_int, c_short, c_uchar};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, GetStockObject, MonitorFromWindow, ScreenToClient,
    BLACK_BRUSH, HBRUSH, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetCursorPos, GetMessageW, GetSystemMetrics, GetWindowLongPtrW,
    GetWindowPlacement, GetWindowRect, IsIconic, IsWindow, KillTimer, LoadCursorW, MoveWindow,
    PostMessageW, PostQuitMessage, RegisterClassW, SetCursor, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, ShowWindowAsync, TranslateMessage,
    CREATESTRUCTW, CW_USEDEFAULT, GWLP_USERDATA, GWL_EXSTYLE, GWL_STYLE, HTCLIENT, HWND_NOTOPMOST,
    HWND_TOPMOST, IDC_ARROW, MSG, SM_CXSCREEN, SM_CYSCREEN, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WM_APP,
    WM_CANCELMODE, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_KEYUP,
    WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE, WM_NCCREATE, WM_NCDESTROY, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SETFOCUS, WM_SIZE, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN,
    WM_XBUTTONUP, WNDCLASSW, WS_EX_APPWINDOW, WS_EX_TRANSPARENT, WS_OVERLAPPEDWINDOW, WS_POPUP,
    WS_VISIBLE,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_FD_LAYOUT: u32 = WM_APP + 10;
const WM_FD_CLOSE: u32 = WM_APP + 11;
const WM_FD_CLEAR_NEAR_TOP: u32 = WM_APP + 12;
const WM_FD_FOCUS_STREAM: u32 = WM_APP + 13;
const WM_FD_REFRESH_CURSOR: u32 = WM_APP + 14;
const WM_FD_RESET_CORE_INPUT: u32 = WM_APP + 15;
const TOPBAR_LOGICAL_HEIGHT: i32 = 38;
const ORB_TOOLTIP_MAX_HEIGHT: i32 = 96;
const TIMER_ELAPSED: usize = 1;
const TIMER_ORB_DEBOUNCE: usize = 2;
const TIMER_ORB_HIDE_DELAY: usize = 3;
const ORB_HIDE_DEBOUNCE_MS: u32 = 350;
const ORB_SW_HIDE_DELAY_MS: u32 = 210;

#[repr(C)]
struct FastDeskWinMlParams {
    address: *const c_char,
    app_version: *const c_char,
    gfe_version: *const c_char,
    rtsp_session_url: *const c_char,
    codec_mask: c_int,
    width: c_int,
    height: c_int,
    fps: c_int,
    bitrate_kbps: c_int,
    chroma444: bool,
    has_hevc_decoder: bool,
    has_hevc_444_decoder: bool,
    rikey: [u8; 16],
    rikey_id: u32,
    local_udp_video_port: u16,
    local_udp_control_port: u16,
    local_udp_audio_port: u16,
}

#[repr(C)]
struct FastDeskWinMlCallbacks {
    ctx: *mut c_void,
    on_setup: extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int) -> c_int,
    on_video: extern "C" fn(*mut c_void, *const u8, usize, u64, bool) -> c_int,
    on_audio_init: extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_int, *const u8),
    on_audio_pcm: extern "C" fn(*mut c_void, *const i16, c_int),
    on_audio_cleanup: extern "C" fn(*mut c_void),
    on_state: extern "C" fn(*mut c_void, bool, c_int),
}

extern "C" {
    fn fd_win_ml_start(
        params: *const FastDeskWinMlParams,
        cbs: *const FastDeskWinMlCallbacks,
    ) -> c_int;
    fn fd_win_ml_interrupt();
    fn fd_win_ml_stop();
    fn fd_win_ml_get_rtt(rtt_ms: *mut u32, rtt_var_ms: *mut u32) -> bool;
    fn LiSendMousePositionEvent(x: c_short, y: c_short, ref_w: c_short, ref_h: c_short) -> c_int;
    fn LiSendMouseButtonEvent(action: c_char, button: c_int) -> c_int;
    fn LiSendHighResScrollEvent(scroll_amount: c_short) -> c_int;
    fn LiSendHighResHScrollEvent(scroll_amount: c_short) -> c_int;
    fn LiSendKeyboardEvent(vk: c_short, action: c_char, mods: c_char) -> c_int;
    fn fd_win_core_audio_init(sample_rate: c_int, channels: c_int, spf: c_int);
    fn fd_win_core_audio_decode(
        opus_data: *const u8,
        opus_len: c_int,
        out_pcm: *mut i16,
        max_frame_samples: c_int,
    ) -> c_int;
    fn fd_win_core_audio_cleanup();
}

static ML_GATE: OnceLock<Mutex<Option<(u64, usize)>>> = OnceLock::new();
static ML_GEN: AtomicU64 = AtomicU64::new(1);
static ML_CONNECTED: AtomicBool = AtomicBool::new(false);
static CORE_ACTIVE: AtomicBool = AtomicBool::new(false);
static PRIMARY_HOST_OS: AtomicU8 = AtomicU8::new(0);

fn encode_os_kind(os: OsKind) -> u8 {
    match os {
        OsKind::Windows => 0,
        OsKind::MacOS => 1,
        OsKind::Linux => 2,
        OsKind::Unknown => 3,
    }
}

fn decode_os_kind(raw: u8) -> OsKind {
    match raw {
        1 => OsKind::MacOS,
        2 => OsKind::Linux,
        3 => OsKind::Unknown,
        _ => OsKind::Windows,
    }
}

type CoreInputFn = Arc<dyn Fn(CoreInputEvent) + Send + Sync>;
static CORE_INPUT_CB: OnceLock<Mutex<Option<CoreInputFn>>> = OnceLock::new();

thread_local! {
    static WND_LOCAL_CORE_INPUT: std::cell::RefCell<Option<CoreInputFn>> = const { std::cell::RefCell::new(None) };
}

fn core_input_slot() -> &'static Mutex<Option<CoreInputFn>> {
    CORE_INPUT_CB.get_or_init(|| Mutex::new(None))
}

fn dispatch_core_input(ev: CoreInputEvent) -> bool {
    let local_cb = WND_LOCAL_CORE_INPUT.with(|cell| cell.borrow().clone());
    if let Some(f) = local_cb {
        f(ev);
        return true;
    }
    if !CORE_ACTIVE.load(Ordering::Relaxed) {
        return false;
    }
    let cb = core_input_slot().lock().ok().and_then(|g| g.clone());
    if let Some(f) = cb {
        f(ev);
    }
    true
}

unsafe fn send_mouse_abs(x: i16, y: i16, rw: i16, rh: i16) {
    if dispatch_core_input(CoreInputEvent::MouseMoveAbs {
        x,
        y,
        ref_w: rw.max(1) as u16,
        ref_h: rh.max(1) as u16,
    }) {
        return;
    }
    LiSendMousePositionEvent(x, y, rw, rh);
}

unsafe fn send_mouse_btn(down: bool, btn: i32) {
    if dispatch_core_input(CoreInputEvent::MouseButton {
        button: btn as u8,
        down,
    }) {
        return;
    }
    LiSendMouseButtonEvent(if down { 0x07 } else { 0x08 }, btn);
}

unsafe fn send_scroll_v(delta: i16) {
    if dispatch_core_input(CoreInputEvent::MouseScroll {
        vertical: delta,
        horizontal: 0,
    }) {
        return;
    }
    LiSendHighResScrollEvent(delta);
}

unsafe fn send_scroll_h(delta: i16) {
    if dispatch_core_input(CoreInputEvent::MouseScroll {
        vertical: 0,
        horizontal: delta,
    }) {
        return;
    }
    LiSendHighResHScrollEvent(delta);
}

unsafe fn send_key(vk: c_short, down: bool, mods: u8) {
    if dispatch_core_input(CoreInputEvent::Key {
        vk: vk as u16,
        down,
        mods,
        scancode: 0,
    }) {
        return;
    }
    LiSendKeyboardEvent(vk, if down { 0x03 } else { 0x04 }, mods as c_uchar as c_char);
}

fn ml_gate() -> &'static Mutex<Option<(u64, usize)>> {
    ML_GATE.get_or_init(|| Mutex::new(None))
}

fn safe_cstring(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|_| {
        let clean: String = s.chars().filter(|&c| c != '\0').collect();
        CString::new(clean).unwrap_or_else(|_| CString::new("").unwrap())
    })
}

pub fn stop_moonlight_sync() {
    // Advance generation and interrupt any blocked handshake BEFORE acquiring ml_gate
    ML_GEN.fetch_add(1, Ordering::SeqCst);
    ML_CONNECTED.store(false, Ordering::SeqCst);
    if CORE_ACTIVE.swap(false, Ordering::SeqCst) {
        if let Ok(mut slot) = core_input_slot().lock() {
            *slot = None;
        }
        unsafe { fd_win_core_audio_cleanup() };
    }
    unsafe { fd_win_ml_interrupt() };
    let mut active = ml_gate().lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, raw_ctx)) = active.take() {
        unsafe {
            fd_win_ml_stop();
            if raw_ctx != 0 {
                drop(Box::from_raw(raw_ctx as *mut StreamPipelineCtx));
            }
        }
    }
}

fn stop_moonlight_if_gen(session_gen: u64) {
    if ML_GEN
        .compare_exchange(
            session_gen,
            session_gen.wrapping_add(1),
            Ordering::SeqCst,
            Ordering::SeqCst,
        )
        .is_ok()
    {
        ML_CONNECTED.store(false, Ordering::SeqCst);
        unsafe { fd_win_ml_interrupt() };
    }
    let mut active = ml_gate().lock().unwrap_or_else(|e| e.into_inner());
    if matches!(*active, Some((g, _)) if g == session_gen) {
        if let Some((_, raw_ctx)) = active.take() {
            ML_CONNECTED.store(false, Ordering::SeqCst);
            unsafe {
                fd_win_ml_stop();
                if raw_ctx != 0 {
                    drop(Box::from_raw(raw_ctx as *mut StreamPipelineCtx));
                }
            }
        }
    }
}

pub fn primary_screen_pixels() -> (u32, u32) {
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN).max(640) as u32;
        let h = GetSystemMetrics(SM_CYSCREEN).max(480) as u32;
        (w - (w % 2), h - (h % 2))
    }
}

fn window_dpi_scale(hwnd: HWND) -> f64 {
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        if dpi >= 96 {
            (dpi as f64) / 96.0
        } else {
            1.0
        }
    }
}

fn monitor_rect_for_window(hwnd: HWND) -> RECT {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return mi.rcMonitor;
        }
        let (sw, sh) = primary_screen_pixels();
        RECT {
            left: 0,
            top: 0,
            right: sw as i32,
            bottom: sh as i32,
        }
    }
}

#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(
        hkey: isize,
        lp_sub_key: *const u16,
        lp_value: *const u16,
        dw_flags: u32,
        pdw_type: *mut u32,
        pv_data: *mut c_void,
        pcb_data: *mut u32,
    ) -> i32;
}

fn is_windows_system_dark() -> bool {
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const RRF_RT_REG_DWORD: u32 = 0x0000_0010;
    let sub_key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let val_name = w!("AppsUseLightTheme");
    let mut val: u32 = 1;
    let mut cb: u32 = std::mem::size_of::<u32>() as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            sub_key.as_ptr(),
            val_name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut val as *mut u32 as *mut c_void,
            &mut cb,
        )
    };
    rc == 0 && val == 0
}

pub fn apply_dwm_appearance(hwnd_ptr: *mut c_void, theme_mode: i32) {
    if hwnd_ptr.is_null() {
        return;
    }
    let hwnd = HWND(hwnd_ptr);
    let dark: i32 = match theme_mode {
        2 => 1,
        1 => 0,
        _ => {
            if is_windows_system_dark() {
                1
            } else {
                0
            }
        }
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

pub fn send_special_combo(combo_id: i32) {
    let core_active = CORE_ACTIVE.load(Ordering::Relaxed);
    let ml_connected = ML_CONNECTED.load(Ordering::Relaxed);
    if !core_active && !ml_connected {
        return;
    }

    // In FastDesk Core mode, route directly as structured SpecialCombo so both Windows and macOS
    // hosts execute their native OS-appropriate action (e.g. Lock Screen / Activity Monitor / Task Manager).
    if core_active {
        if (0..=255).contains(&combo_id) {
            dispatch_core_input(CoreInputEvent::SpecialCombo {
                combo_id: combo_id as u8,
            });
        }
        return;
    }

    let host_os = decode_os_kind(PRIMARY_HOST_OS.load(Ordering::Relaxed));
    std::thread::spawn(move || unsafe {
        let still_connected = || {
            CORE_ACTIVE.load(Ordering::Relaxed) || ML_CONNECTED.load(Ordering::Relaxed)
        };
        if host_os == OsKind::MacOS {
            match combo_id {
                // Force Quit Applications on macOS: Cmd+Opt+Esc
                0 | 1 => {
                    send_key(0x5B, true, 0x08);
                    send_key(0xA4, true, 0x0C);
                    send_key(0x1B, true, 0x0C);
                    std::thread::sleep(std::time::Duration::from_millis(25));
                    if !still_connected() {
                        return;
                    }
                    send_key(0x1B, false, 0x0C);
                    send_key(0xA4, false, 0x08);
                    send_key(0x5B, false, 0);
                }
                // Show Desktop on macOS: Cmd+F3
                2 => {
                    send_key(0x5B, true, 0x08);
                    send_key(0x72, true, 0x08);
                    std::thread::sleep(std::time::Duration::from_millis(25));
                    if !still_connected() {
                        return;
                    }
                    send_key(0x72, false, 0x08);
                    send_key(0x5B, false, 0);
                }
                // Lock Screen on macOS: Ctrl+Cmd+Q
                3 => {
                    send_key(0xA2, true, 0x02);
                    send_key(0x5B, true, 0x0A);
                    send_key(0x51, true, 0x0A);
                    std::thread::sleep(std::time::Duration::from_millis(25));
                    if !still_connected() {
                        return;
                    }
                    send_key(0x51, false, 0x0A);
                    send_key(0x5B, false, 0x02);
                    send_key(0xA2, false, 0);
                }
                _ => {}
            }
            return;
        }

        if combo_id == 0 {
            send_key(0xA2, true, 0x02);
            send_key(0xA4, true, 0x06);
            send_key(0x2E, true, 0x06);
            std::thread::sleep(std::time::Duration::from_millis(25));
            if !still_connected() {
                return;
            }
            send_key(0x2E, false, 0x06);
            send_key(0xA4, false, 0x02);
            send_key(0xA2, false, 0);
        } else if combo_id == 1 {
            send_key(0xA2, true, 0x02);
            send_key(0xA0, true, 0x03);
            send_key(0x1B, true, 0x03);
            std::thread::sleep(std::time::Duration::from_millis(25));
            if !still_connected() {
                return;
            }
            send_key(0x1B, false, 0x03);
            send_key(0xA0, false, 0x02);
            send_key(0xA2, false, 0);
        } else if combo_id == 2 {
            send_key(0x5B, true, 0x08);
            send_key(0x44, true, 0x08);
            std::thread::sleep(std::time::Duration::from_millis(25));
            if !still_connected() {
                return;
            }
            send_key(0x44, false, 0x08);
            send_key(0x5B, false, 0);
        } else if combo_id == 3 {
            send_key(0x5B, true, 0x08);
            send_key(0x4C, true, 0x08);
            std::thread::sleep(std::time::Duration::from_millis(25));
            if !still_connected() {
                return;
            }
            send_key(0x4C, false, 0x08);
            send_key(0x5B, false, 0);
        }
    });
}

struct VideoStatAccum {
    frame_cnt: u64,
    win_start: Instant,
    last_frame_at: Option<Instant>,
    frame_deltas_ms: VecDeque<f64>,
    bytes_acc: u64,
}

impl VideoStatAccum {
    fn new() -> Self {
        Self {
            frame_cnt: 0,
            win_start: Instant::now(),
            last_frame_at: None,
            frame_deltas_ms: VecDeque::with_capacity(128),
            bytes_acc: 0,
        }
    }

    fn record_frame(&mut self, bytes: usize, shared: &Mutex<WinSharedState>, live_rtt: Option<u32>) {
        let now = Instant::now();
        if let Some(prev) = self.last_frame_at {
            let delta_ms = now.duration_since(prev).as_secs_f64() * 1000.0;
            if (0.5..=120.0).contains(&delta_ms) {
                if self.frame_deltas_ms.len() >= 120 {
                    self.frame_deltas_ms.pop_front();
                }
                self.frame_deltas_ms.push_back(delta_ms);
            }
        }
        self.last_frame_at = Some(now);
        self.frame_cnt += 1;
        self.bytes_acc += bytes as u64;
        let dt = now.duration_since(self.win_start).as_secs_f64();
        if dt >= 0.5 {
            let (p99_ms, low1_fps) = if self.frame_deltas_ms.len() >= 8 {
                let mut sorted: Vec<f64> = self.frame_deltas_ms.iter().copied().collect();
                sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let idx = ((sorted.len() as f64) * 0.99)
                    .floor()
                    .clamp(0.0, (sorted.len() - 1) as f64) as usize;
                let p99 = sorted[idx];
                (p99, if p99 > 0.0 { 1000.0 / p99 } else { 0.0 })
            } else {
                (0.0, 0.0)
            };
            if let Ok(mut g) = shared.lock() {
                g.measured_fps = (self.frame_cnt as f64) / dt;
                g.frame_time_ms = (dt * 1000.0) / (self.frame_cnt.max(1) as f64);
                g.frame_time_p99_ms = p99_ms;
                g.fps_1pct_low = low1_fps;
                g.bitrate_mbps = (self.bytes_acc as f64 * 8.0) / (dt * 1_000_000.0);
                g.last_video_frame_at = Some(now);
                if live_rtt.is_some() {
                    g.live_net_rtt_ms = live_rtt;
                }
            }
            self.frame_cnt = 0;
            self.bytes_acc = 0;
            self.win_start = now;
        } else if let Ok(mut g) = shared.lock() {
            g.last_video_frame_at = Some(now);
        }
    }
}

struct StreamPipelineCtx {
    shared: Arc<Mutex<WinSharedState>>,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    audio: Arc<Mutex<Option<WasapiOut>>>,
    audio_muted: Arc<AtomicBool>,
    stats: Mutex<VideoStatAccum>,
}

extern "C" fn cb_setup(ctx: *mut c_void, fmt: c_int, w: c_int, h: c_int, fps: c_int) -> c_int {
    if ctx.is_null() {
        return -1;
    }
    let st = unsafe { &*(ctx as *const StreamPipelineCtx) };
    let mut setup_ok = false;
    if let Ok(mut dec_guard) = st.decoder.lock() {
        if let Some(ref mut dec) = *dec_guard {
            setup_ok = dec
                .configure(
                    fmt,
                    w.max(64) as u32,
                    h.max(64) as u32,
                    fps.max(1) as u32,
                    true,
                )
                .is_ok();
        }
    }
    if let Ok(mut g) = st.shared.lock() {
        g.video_w = w.max(64) as u32;
        g.video_h = h.max(64) as u32;
        g.codec_label = match fmt {
            0x0200 => "HEVC 10-bit 4:2:0".into(),
            0x0400 => "HEVC 8-bit 4:4:4".into(),
            0x0800 => "HEVC 10-bit 4:4:4".into(),
            f if (f & 0x0F00) != 0 => "HEVC 8-bit 4:2:0".into(),
            f if (f & 0xF000) != 0 => "AV1".into(),
            _ => "H.264".into(),
        };
    }
    if setup_ok { 0 } else { -1 }
}

extern "C" fn cb_video(
    ctx: *mut c_void,
    annexb: *const u8,
    len: usize,
    pts_us: u64,
    _is_idr: bool,
) -> c_int {
    if ctx.is_null() || annexb.is_null() || len == 0 {
        return 0;
    }
    let st = unsafe { &*(ctx as *const StreamPipelineCtx) };
    let data = unsafe { std::slice::from_raw_parts(annexb, len) };
    let mut err = false;
    let mut resized_to = None;
    if let Ok(mut dec_guard) = st.decoder.lock() {
        if let Some(ref mut dec) = *dec_guard {
            if dec.submit_annexb(data, pts_us).is_err() {
                err = true;
            }
            resized_to = dec.take_size_changed();
        }
    }
    if let Some((dw, dh)) = resized_to {
        if let Ok(mut g) = st.shared.lock() {
            g.video_w = dw;
            g.video_h = dh;
        }
    }
    if let Ok(mut acc) = st.stats.lock() {
        let live_rtt = if acc.win_start.elapsed().as_secs_f64() >= 0.5
            && ML_CONNECTED.load(Ordering::Relaxed)
        {
            let mut rtt_val = 0u32;
            let mut rtt_var = 0u32;
            if unsafe { fd_win_ml_get_rtt(&mut rtt_val, &mut rtt_var) } && rtt_val > 0 {
                Some(rtt_val)
            } else {
                None
            }
        } else {
            None
        };
        acc.record_frame(len, &st.shared, live_rtt);
    }
    if err { -1 } else { 0 }
}

extern "C" fn cb_audio_init(
    ctx: *mut c_void,
    sr: c_int,
    ch: c_int,
    _streams: c_int,
    _coupled: c_int,
    _spf: c_int,
    _mapping: *const u8,
) {
    if ctx.is_null() {
        return;
    }
    let st = unsafe { &*(ctx as *const StreamPipelineCtx) };
    if let Ok(out) = WasapiOut::open(Arc::clone(&st.audio_muted), sr.max(8000) as u32, ch.clamp(1, 2) as u16) {
        if let Ok(mut g) = st.audio.lock() {
            *g = Some(out);
        }
    }
}

extern "C" fn cb_audio_pcm(ctx: *mut c_void, pcm: *const i16, total_samples: c_int) {
    if ctx.is_null() || pcm.is_null() || total_samples <= 0 {
        return;
    }
    let st = unsafe { &*(ctx as *const StreamPipelineCtx) };
    let samples = unsafe { std::slice::from_raw_parts(pcm, total_samples as usize) };
    if let Ok(guard) = st.audio.lock() {
        if let Some(ref out) = *guard {
            out.write_pcm_i16(samples);
        }
    }
}

extern "C" fn cb_audio_cleanup(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let st = unsafe { &*(ctx as *const StreamPipelineCtx) };
    if let Ok(mut guard) = st.audio.lock() {
        *guard = None;
    }
}

extern "C" fn cb_state(ctx: *mut c_void, connected: bool, _err: c_int) {
    ML_CONNECTED.store(connected, Ordering::SeqCst);
    if !ctx.is_null() {
        let st = unsafe { &*(ctx as *const StreamPipelineCtx) };
        if let Ok(mut g) = st.shared.lock() {
            g.stream_connected = connected;
        }
    }
}

struct WindowLayoutState {
    saved_placement: WINDOWPLACEMENT,
    saved_normal_rect: RECT,
    was_fullscreen: bool,
    was_mini: bool,
    fs_near_top: bool,
    in_layout: bool,
    orb_bar_visible: bool,
    orb_debounce_pending: bool,
    orb_hide_delay_pending: bool,
    last_emitted_orb_state: Option<(bool, bool)>,
}

struct WindowCtx {
    cursor_inbox: Arc<Mutex<CursorInbox>>,
    cursor: std::cell::RefCell<synced_cursor::SyncedCursor>,
    shared: Arc<Mutex<WinSharedState>>,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    orb_hwnd: HWND,
    started_at: Instant,
    session_gen: Arc<AtomicU64>,
    closing: AtomicBool,
    freed_flag: Arc<AtomicBool>,
    layout: Mutex<WindowLayoutState>,
    remapped_vks: Mutex<HashSet<u16>>,
    releasing_capture: std::cell::Cell<bool>,
}

fn opens_orb_panel(previous_height: i32, height: i32) -> bool {
    height > previous_height.max(ORB_TOOLTIP_MAX_HEIGHT)
}

pub struct NativeWinHost {
    hwnd_raw: usize,
    cursor_inbox: Arc<Mutex<CursorInbox>>,
    shared: Arc<Mutex<WinSharedState>>,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    audio: Arc<Mutex<Option<WasapiOut>>>,
    core_stats: Arc<Mutex<VideoStatAccum>>,
    session_gen: Arc<AtomicU64>,
}

#[derive(Clone)]
pub struct WinCoreMediaFeeder {
    shared: Arc<Mutex<WinSharedState>>,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    audio: Arc<Mutex<Option<WasapiOut>>>,
    core_stats: Arc<Mutex<VideoStatAccum>>,
    core_mode_active: Arc<AtomicBool>,
}

impl WinCoreMediaFeeder {
    pub fn submit_video(&self, annexb: &[u8], _is_idr: bool, _frame_id: u32, pts_us: u64) -> bool {
        if !self.core_mode_active.load(Ordering::Relaxed) || annexb.is_empty() {
            return false;
        }
        let mut need_idr = false;
        let mut resized_to = None;
        if let Ok(mut dec_g) = self.decoder.lock() {
            if let Some(ref mut dec) = *dec_g {
                if dec.submit_annexb(annexb, pts_us).is_err() {
                    need_idr = true;
                }
                resized_to = dec.take_size_changed();
            }
        }
        if let Some((dw, dh)) = resized_to {
            if let Ok(mut g) = self.shared.lock() {
                g.video_w = dw;
                g.video_h = dh;
            }
        }
        if let Ok(mut acc) = self.core_stats.lock() {
            acc.record_frame(annexb.len(), &self.shared, None);
        }
        need_idr
    }

    pub fn submit_audio(&self, opus_payload: &[u8]) {
        if !self.core_mode_active.load(Ordering::Relaxed) || opus_payload.is_empty() {
            return;
        }
        let mut pcm = [0i16; 960 * 2];
        let total = unsafe {
            fd_win_core_audio_decode(
                opus_payload.as_ptr(),
                opus_payload.len() as c_int,
                pcm.as_mut_ptr(),
                960,
            )
        };
        if total > 0 {
            let n = (total as usize).min(pcm.len());
            if let Ok(ag) = self.audio.lock() {
                if let Some(ref out) = *ag {
                    out.write_pcm_i16(&pcm[..n]);
                }
            }
        }
    }
}

impl NativeWinHost {
    pub fn open(
        title: &str,
        width: f64,
        height: f64,
        orb_ptr: *mut c_void,
        shared: Arc<Mutex<WinSharedState>>,
        chroma444: bool,
        launch: Option<&LaunchSessionInfo>,
    ) -> Self {
        let title_owned = title.to_string();
        let orb_addr = orb_ptr as usize;
        if let Ok(g) = shared.lock() {
            if !g.is_aux_window {
                PRIMARY_HOST_OS.store(encode_os_kind(g.host_os), Ordering::Relaxed);
            }
        }
        let decoder = Arc::new(Mutex::new(None));
        let audio = Arc::new(Mutex::new(None));
        let dec_clone = Arc::clone(&decoder);
        let shared_wnd = Arc::clone(&shared);
        let cursor_inbox = Arc::new(Mutex::new(CursorInbox::default()));
        let window_inbox = Arc::clone(&cursor_inbox);
        let initial_gen = ML_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        let session_gen = Arc::new(AtomicU64::new(initial_gen));
        let session_gen_wnd = Arc::clone(&session_gen);
        let (tx, rx) = std::sync::mpsc::channel::<usize>();

        std::thread::spawn(move || unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name = w!("FastDeskWinStreamWindow");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            };
            RegisterClassW(&wc);

            let mut rect = RECT {
                left: 0,
                top: 0,
                right: (width as i32).max(900),
                bottom: (height as i32).max(580),
            };
            let _ = AdjustWindowRectEx(&mut rect, WS_OVERLAPPEDWINDOW, false, WS_EX_APPWINDOW);

            let wide_title: Vec<u16> = title_owned.encode_utf16().chain(Some(0)).collect();
            let ctx_freed = Arc::new(AtomicBool::new(false));
            let ctx = Box::into_raw(Box::new(WindowCtx {
                cursor_inbox: window_inbox,
                cursor: Default::default(),
                shared: shared_wnd,
                decoder: Arc::clone(&dec_clone),
                orb_hwnd: HWND(orb_addr as *mut c_void),
                started_at: Instant::now(),
                session_gen: session_gen_wnd,
                closing: AtomicBool::new(false),
                freed_flag: Arc::clone(&ctx_freed),
                layout: Mutex::new(WindowLayoutState {
                    saved_placement: WINDOWPLACEMENT {
                        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                        ..Default::default()
                    },
                    saved_normal_rect: RECT::default(),
                    was_fullscreen: false,
                    was_mini: false,
                    fs_near_top: false,
                    in_layout: false,
                    orb_bar_visible: true,
                    orb_debounce_pending: false,
                    orb_hide_delay_pending: false,
                    last_emitted_orb_state: None,
                }),
                remapped_vks: Mutex::new(HashSet::new()),
                releasing_capture: std::cell::Cell::new(false),
            }));

            let hwnd = CreateWindowExW(
                WS_EX_APPWINDOW,
                class_name,
                PCWSTR(wide_title.as_ptr()),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rect.right - rect.left,
                rect.bottom - rect.top,
                None,
                None,
                Some(hinst.into()),
                Some(ctx as *const c_void),
            )
            .unwrap_or_default();

            if hwnd.0.is_null() {
                if !ctx_freed.swap(true, Ordering::SeqCst) {
                    drop(Box::from_raw(ctx));
                }
                let _ = tx.send(0);
                return;
            }

            // Scale initial window size by per-monitor DPI so logical 1280x820 looks crisp on 150%/200% displays
            let scale = window_dpi_scale(hwnd);
            if (scale - 1.0).abs() > 0.05 {
                let mut dpi_rect = RECT {
                    left: 0,
                    top: 0,
                    right: ((width.max(900.0) * scale).round() as i32),
                    bottom: ((height.max(580.0) * scale).round() as i32),
                };
                let _ = AdjustWindowRectEx(&mut dpi_rect, WS_OVERLAPPEDWINDOW, false, WS_EX_APPWINDOW);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    dpi_rect.right - dpi_rect.left,
                    dpi_rect.bottom - dpi_rect.top,
                    SWP_NOMOVE | SWP_NOACTIVATE,
                );
            }

            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let init_w = (cr.right - cr.left).max(64) as u32;
            let init_h = (cr.bottom - cr.top).max(64) as u32;
            let _ = SetTimer(Some(hwnd), TIMER_ELAPSED, 250, None);
            if let Ok(d) = D3d11MfDecoder::new(hwnd, init_w, init_h) {
                if let Ok(mut g) = dec_clone.lock() {
                    *g = Some(d);
                }
            }
            let _ = PostMessageW(Some(hwnd), WM_FD_LAYOUT, WPARAM(0), LPARAM(0));
            let _ = tx.send(hwnd.0 as usize);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

        let hwnd_raw = rx.recv().unwrap_or(0);
        let host = Self {
            hwnd_raw,
            cursor_inbox,
            shared: Arc::clone(&shared),
            decoder,
            audio,
            core_stats: Arc::new(Mutex::new(VideoStatAccum::new())),
            session_gen,
        };
        if let Some(l) = launch {
            start_moonlight_session(
                l,
                shared,
                Arc::clone(&host.decoder),
                Arc::clone(&host.audio),
                chroma444,
                initial_gen,
            );
        }
        host
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd_raw as *mut c_void)
    }

    pub fn resize_orb(&self, expanded: bool, _w: f64, h: f64) {
        let (was_full_menu, menu_opening) = self
            .shared
            .lock()
            .map(|mut g| {
                let prev_full = g.orb_expanded && g.orb_height > ORB_TOOLTIP_MAX_HEIGHT;
                let prev_height = g.orb_height;
                g.orb_expanded = expanded;
                g.orb_height = if expanded {
                    (h as i32).max(TOPBAR_LOGICAL_HEIGHT)
                } else {
                    TOPBAR_LOGICAL_HEIGHT
                };
                (prev_full, opens_orb_panel(prev_height, g.orb_height))
            })
            .unwrap_or_default();
        if menu_opening {
            self.reset_core_input();
        }
        unsafe {
            if self.hwnd_raw != 0 && IsWindow(Some(self.hwnd())).as_bool() {
                let _ = PostMessageW(Some(self.hwnd()), WM_FD_LAYOUT, WPARAM(0), LPARAM(0));
                if was_full_menu && (!expanded || (h as i32) <= ORB_TOOLTIP_MAX_HEIGHT) {
                    let _ = PostMessageW(Some(self.hwnd()), WM_FD_FOCUS_STREAM, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    pub fn reset_core_input(&self) {
        // Serialize with native key and mouse messages for this window.
        unsafe {
            if self.hwnd_raw != 0 && IsWindow(Some(self.hwnd())).as_bool() {
                let _ = PostMessageW(
                    Some(self.hwnd()),
                    WM_FD_RESET_CORE_INPUT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn sync_window_mode(&self) {
        unsafe {
            if self.hwnd_raw != 0 && IsWindow(Some(self.hwnd())).as_bool() {
                let _ = PostMessageW(Some(self.hwnd()), WM_FD_LAYOUT, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn move_by(&self, dx: f64, dy: f64) {
        unsafe {
            if self.hwnd_raw == 0 || !IsWindow(Some(self.hwnd())).as_bool() {
                return;
            }
            let scale = window_dpi_scale(self.hwnd());
            let mut r = RECT::default();
            if GetWindowRect(self.hwnd(), &mut r).is_ok() {
                let _ = MoveWindow(
                    self.hwnd(),
                    r.left + (dx * scale).round() as i32,
                    r.top + (dy * scale).round() as i32,
                    r.right - r.left,
                    r.bottom - r.top,
                    true,
                );
            }
        }
    }

    pub fn set_appearance(&self, theme_mode: i32) {
        apply_dwm_appearance(self.hwnd_raw as *mut c_void, theme_mode);
    }

    pub fn set_topbar_hover(&self, hovered: bool) {
        if let Ok(mut g) = self.shared.lock() {
            g.hover_topbar = hovered;
        }
        if !hovered {
            unsafe {
                if self.hwnd_raw != 0 && IsWindow(Some(self.hwnd())).as_bool() {
                    let _ = PostMessageW(
                        Some(self.hwnd()),
                        WM_FD_CLEAR_NEAR_TOP,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
        self.sync_window_mode();
    }

    pub fn restart_moonlight(&self, chroma444: bool, launch: &LaunchSessionInfo) {
        let next_gen = ML_GEN.fetch_add(1, Ordering::SeqCst) + 1;
        // Shared Arc<AtomicU64> with WindowCtx — zero unsafe GWLP_USERDATA dereference across threads!
        self.session_gen.store(next_gen, Ordering::SeqCst);
        start_moonlight_session(
            launch,
            Arc::clone(&self.shared),
            Arc::clone(&self.decoder),
            Arc::clone(&self.audio),
            chroma444,
            next_gen,
        );
    }

    pub fn update_video_size(&self, width: u32, height: u32) {
        if let Ok(mut dec_g) = self.decoder.lock() {
            if let Some(ref mut dec) = *dec_g {
                dec.set_video_size(width, height);
            }
        }
        self.sync_window_mode();
    }

    pub fn set_core_color_full_range(&self, full_range: bool) {
        if let Ok(mut dec_g) = self.decoder.lock() {
            if let Some(ref mut dec) = *dec_g {
                dec.set_color_full_range(full_range);
            }
        }
    }

    pub fn set_display_filter(&self, mode: i32, strength: f32) {
        if let Ok(mut dec_g) = self.decoder.lock() {
            if let Some(ref mut dec) = *dec_g {
                dec.set_display_filter(mode, strength);
            }
        }
    }

    pub fn refresh_cursor(&self) {
        unsafe {
            if self.hwnd_raw != 0 && IsWindow(Some(self.hwnd())).as_bool() {
                let _ = PostMessageW(
                    Some(self.hwnd()),
                    WM_FD_REFRESH_CURSOR,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn attach_core_session(
        &self,
        width: u32,
        height: u32,
        fps: u32,
        is_hevc: bool,
        chroma444: bool,
        ten_bit: bool,
        input_cb: Arc<dyn Fn(CoreInputEvent) + Send + Sync>,
    ) {
        let (is_aux, host_os, full_range) = self
            .shared
            .lock()
            .map(|g| (g.is_aux_window, g.host_os, g.core_full_range))
            .unwrap_or((false, OsKind::Windows, true));
        if !is_aux {
            stop_moonlight_sync();
            PRIMARY_HOST_OS.store(encode_os_kind(host_os), Ordering::Relaxed);
        }
        let vfmt: i32 = if !is_hevc {
            0x0001
        } else if chroma444 && ten_bit {
            0x0800
        } else if chroma444 {
            0x0400
        } else if ten_bit {
            0x0200
        } else {
            0x0100
        };
        if let Ok(mut dec_g) = self.decoder.lock() {
            if let Some(ref mut dec) = *dec_g {
                let _ = dec.configure(vfmt, width.max(64), height.max(64), fps.max(1), full_range);
            }
        }
        if !is_aux {
            let muted_flag = self
                .shared
                .lock()
                .map(|g| Arc::clone(&g.audio_muted_flag))
                .unwrap_or_else(|_| Arc::new(AtomicBool::new(false)));
            if let Ok(out) = WasapiOut::open(muted_flag, 48_000, 2) {
                if let Ok(mut ag) = self.audio.lock() {
                    *ag = Some(out);
                }
            }
            unsafe { fd_win_core_audio_init(48_000, 2, 240) };
            if let Ok(mut slot) = core_input_slot().lock() {
                *slot = Some(Arc::clone(&input_cb));
            }
        }
        if let Ok(mut g) = self.shared.lock() {
            g.stream_connected = true;
            g.video_w = width.max(64);
            g.video_h = height.max(64);
            g.core_input_cb = Some(input_cb);
            g.core_mode_active.store(true, Ordering::SeqCst);
            g.codec_label = match vfmt {
                0x0800 => "HEVC 10-bit 4:4:4 · Core".into(),
                0x0400 => "HEVC 8-bit 4:4:4 · Core".into(),
                0x0200 => "HEVC 10-bit 4:2:0 · Core".into(),
                0x0100 => "HEVC 8-bit 4:2:0 · Core".into(),
                _ => "H.264 · Core".into(),
            };
        }
        if !is_aux {
            CORE_ACTIVE.store(true, Ordering::SeqCst);
            ML_CONNECTED.store(true, Ordering::SeqCst);
        }
    }

    pub fn core_feeder(&self) -> WinCoreMediaFeeder {
        let active_flag = self
            .shared
            .lock()
            .map(|g| Arc::clone(&g.core_mode_active))
            .unwrap_or_else(|_| Arc::new(AtomicBool::new(false)));
        WinCoreMediaFeeder {
            shared: Arc::clone(&self.shared),
            decoder: Arc::clone(&self.decoder),
            audio: Arc::clone(&self.audio),
            core_stats: Arc::clone(&self.core_stats),
            core_mode_active: active_flag,
        }
    }

    pub fn submit_core_video(
        &self,
        annexb: &[u8],
        _is_idr: bool,
        _frame_id: u32,
        pts_us: u64,
    ) -> bool {
        if !CORE_ACTIVE.load(Ordering::Relaxed) || annexb.is_empty() {
            return false;
        }
        let mut need_idr = false;
        let mut resized_to = None;
        if let Ok(mut dec_g) = self.decoder.lock() {
            if let Some(ref mut dec) = *dec_g {
                if dec.submit_annexb(annexb, pts_us).is_err() {
                    need_idr = true;
                }
                resized_to = dec.take_size_changed();
            }
        }
        if let Some((dw, dh)) = resized_to {
            if let Ok(mut g) = self.shared.lock() {
                g.video_w = dw;
                g.video_h = dh;
            }
        }
        if let Ok(mut acc) = self.core_stats.lock() {
            acc.record_frame(annexb.len(), &self.shared, None);
        }
        need_idr
    }

    pub fn submit_core_audio(&self, opus_payload: &[u8]) {
        if !CORE_ACTIVE.load(Ordering::Relaxed) || opus_payload.is_empty() {
            return;
        }
        let mut pcm = [0i16; 960 * 2];
        let total = unsafe {
            fd_win_core_audio_decode(
                opus_payload.as_ptr(),
                opus_payload.len() as c_int,
                pcm.as_mut_ptr(),
                960,
            )
        };
        if total > 0 {
            let n = (total as usize).min(pcm.len());
            if let Ok(ag) = self.audio.lock() {
                if let Some(ref out) = *ag {
                    out.write_pcm_i16(&pcm[..n]);
                }
            }
        }
    }
}

impl Drop for NativeWinHost {
    fn drop(&mut self) {
        let is_aux = if let Ok(mut g) = self.shared.lock() {
            g.core_mode_active.store(false, Ordering::SeqCst);
            g.core_input_cb = None;
            g.is_aux_window
        } else {
            false
        };
        if !is_aux && CORE_ACTIVE.swap(false, Ordering::SeqCst) {
            ML_CONNECTED.store(false, Ordering::SeqCst);
            if let Ok(mut slot) = core_input_slot().lock() {
                *slot = None;
            }
            if let Ok(mut ag) = self.audio.lock() {
                *ag = None;
            }
            unsafe { fd_win_core_audio_cleanup() };
        }
        let gen = self.session_gen.load(Ordering::SeqCst);
        if self.hwnd_raw != 0 {
            let hwnd = self.hwnd();
            unsafe {
                if IsWindow(Some(hwnd)).as_bool() {
                    let _ = PostMessageW(Some(hwnd), WM_FD_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            self.hwnd_raw = 0;
        }
        if is_aux {
            return;
        }
        // Interrupt Moonlight non-blockingly and finalize on a background OS thread
        // so Drop never stalls async Tokio workers.
        if ML_GEN
            .compare_exchange(
                gen,
                gen.wrapping_add(1),
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_ok()
        {
            ML_CONNECTED.store(false, Ordering::SeqCst);
            unsafe {
                fd_win_ml_interrupt();
            }
        }
        std::thread::spawn(move || stop_moonlight_if_gen(gen));
    }
}

fn start_moonlight_session(
    l: &LaunchSessionInfo,
    shared: Arc<Mutex<WinSharedState>>,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    audio: Arc<Mutex<Option<WasapiOut>>>,
    chroma444: bool,
    expected_gen: u64,
) {
    let info = l.clone();
    std::thread::spawn(move || {
        unsafe { fd_win_ml_interrupt() };
        let mut gate = ml_gate().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, prev_ctx)) = gate.take() {
            ML_CONNECTED.store(false, Ordering::SeqCst);
            unsafe {
                fd_win_ml_stop();
                if prev_ctx != 0 {
                    drop(Box::from_raw(prev_ctx as *mut StreamPipelineCtx));
                }
            }
        }
        if ML_GEN.load(Ordering::SeqCst) != expected_gen {
            return;
        }

        let has_hevc = probe_hevc_decoder_available();
        let has_hevc_444 = has_hevc && probe_hevc_444_decoder_available();
        let c_addr = safe_cstring(info.ip.as_str());
        let c_app = safe_cstring(info.app_version.as_str());
        let c_gfe = safe_cstring(info.gfe_version.as_str());
        let c_rtsp = safe_cstring(info.rtsp_session_url.as_str());

        let params = FastDeskWinMlParams {
            address: c_addr.as_ptr(),
            app_version: c_app.as_ptr(),
            gfe_version: c_gfe.as_ptr(),
            rtsp_session_url: c_rtsp.as_ptr(),
            codec_mask: info.codec_mask as c_int,
            width: info.width as c_int,
            height: info.height as c_int,
            fps: info.fps as c_int,
            bitrate_kbps: info.bitrate_kbps as c_int,
            chroma444,
            has_hevc_decoder: has_hevc,
            has_hevc_444_decoder: has_hevc_444,
            rikey: info.rikey,
            rikey_id: info.rikey_id,
            local_udp_video_port: info.local_udp_video_port,
            local_udp_control_port: info.local_udp_control_port,
            local_udp_audio_port: info.local_udp_audio_port,
        };

        let audio_muted = shared
            .lock()
            .map(|g| Arc::clone(&g.audio_muted_flag))
            .unwrap_or_else(|_| Arc::new(AtomicBool::new(false)));

        let pipe = Box::into_raw(Box::new(StreamPipelineCtx {
            shared,
            decoder,
            audio,
            audio_muted,
            stats: Mutex::new(VideoStatAccum::new()),
        }));
        let cbs = FastDeskWinMlCallbacks {
            ctx: pipe as *mut c_void,
            on_setup: cb_setup,
            on_video: cb_video,
            on_audio_init: cb_audio_init,
            on_audio_pcm: cb_audio_pcm,
            on_audio_cleanup: cb_audio_cleanup,
            on_state: cb_state,
        };

        let rc = unsafe { fd_win_ml_start(&params, &cbs) };
        if rc == 0 {
            if ML_GEN.load(Ordering::SeqCst) != expected_gen {
                // Window closed while LiStartConnection was handshaking — tear down cleanly
                ML_CONNECTED.store(false, Ordering::SeqCst);
                unsafe {
                    fd_win_ml_stop();
                    drop(Box::from_raw(pipe));
                }
                *gate = None;
            } else {
                *gate = Some((expected_gen, pipe as usize));
            }
        } else {
            ML_CONNECTED.store(false, Ordering::SeqCst);
            unsafe {
                drop(Box::from_raw(pipe));
            }
            *gate = None;
        }
    });
}

fn read_modifiers() -> Modifiers {
    unsafe {
        Modifiers {
            shift: (GetKeyState(0x10) as u16 & 0x8000) != 0,
            ctrl: (GetKeyState(0x11) as u16 & 0x8000) != 0,
            alt_or_opt: (GetKeyState(0x12) as u16 & 0x8000) != 0,
            meta_or_cmd: ((GetKeyState(0x5B) as u16 & 0x8000) != 0)
                || ((GetKeyState(0x5C) as u16 & 0x8000) != 0),
        }
    }
}

fn is_session_input_ready(ctx: &WindowCtx) -> bool {
    let core_active = ctx
        .shared
        .lock()
        .map(|g| g.core_mode_active.load(Ordering::Relaxed))
        .unwrap_or(false);
    core_active || ML_CONNECTED.load(Ordering::Relaxed)
}

fn effective_top_inset(fs: bool, orb_hwnd: HWND, scaled_topbar: i32) -> i32 {
    if fs || orb_hwnd.0.is_null() {
        0
    } else {
        scaled_topbar
    }
}

unsafe fn release_apollo_modifiers(ctx: &WindowCtx) {
    if let Ok(mut rv) = ctx.remapped_vks.lock() {
        rv.clear();
    }
    if CORE_ACTIVE.load(Ordering::Relaxed) || !ML_CONNECTED.load(Ordering::Relaxed) {
        return;
    }
    for vk in ALL_MODIFIER_RELEASE_VKS {
        LiSendKeyboardEvent(vk as c_short, 0x04, 0);
    }
}

unsafe fn release_pressed_modifiers(ctx: &WindowCtx, mods: Modifiers) {
    if !is_session_input_ready(ctx) {
        return;
    }
    let plan = pressed_modifier_release_plan(mods);
    if plan.is_empty() {
        return;
    }
    for &(vk, remaining_mods) in &plan {
        send_key(vk as c_short, false, remaining_mods);
    }
    if let Ok(mut rv) = ctx.remapped_vks.lock() {
        for &(vk, _) in &plan {
            rv.insert(vk);
        }
    }
}

fn reset_window_core_input(ctx: &WindowCtx) -> bool {
    // The thread-local dispatcher can fall back to the primary Core callback.
    let callback = ctx.shared.lock().ok().and_then(|g| g.core_input_cb.clone());
    let Some(callback) = callback else {
        return false;
    };
    if let Ok(mut remapped) = ctx.remapped_vks.lock() {
        remapped.clear();
    }
    callback(CoreInputEvent::ResetInput);
    true
}

unsafe fn release_mouse_capture(ctx: &WindowCtx) {
    // ReleaseCapture can synchronously re-enter wndproc with WM_CAPTURECHANGED.
    let previous = ctx.releasing_capture.replace(true);
    let _ = ReleaseCapture();
    ctx.releasing_capture.set(previous);
}

unsafe fn set_orb_click_through(orb_hwnd: HWND, pass_through: bool) {
    if orb_hwnd.0.is_null() || !IsWindow(Some(orb_hwnd)).as_bool() {
        return;
    }
    let cur = GetWindowLongPtrW(orb_hwnd, GWL_EXSTYLE);
    let bit = WS_EX_TRANSPARENT.0 as isize;
    let next = if pass_through { cur | bit } else { cur & !bit };
    if next != cur {
        let _ = SetWindowLongPtrW(orb_hwnd, GWL_EXSTYLE, next);
    }
}

unsafe fn hide_orb_async(orb_hwnd: HWND) {
    if !orb_hwnd.0.is_null() && IsWindow(Some(orb_hwnd)).as_bool() {
        let _ = ShowWindowAsync(orb_hwnd, SW_HIDE);
    }
}

fn emit_orb_state_if_changed(ctx: &WindowCtx, is_fs: bool, bar_visible: bool) {
    let hook = ctx.shared.lock().ok().and_then(|g| g.orb_state_hook.clone());
    let Some(cb) = hook else {
        return;
    };
    let changed = ctx
        .layout
        .lock()
        .map(|mut l| {
            if l.last_emitted_orb_state != Some((is_fs, bar_visible)) {
                l.last_emitted_orb_state = Some((is_fs, bar_visible));
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
    if changed {
        cb(is_fs, bar_visible);
    }
}

unsafe fn update_cursor_for_client_point(hwnd: HWND, ctx: &WindowCtx, pt: POINT) {
    let mut cr = RECT::default();
    let _ = GetClientRect(hwnd, &mut cr);
    let cw = (cr.right - cr.left).max(1);
    let ch = (cr.bottom - cr.top).max(1);
    let scale = window_dpi_scale(hwnd);
    let scaled_topbar = ((TOPBAR_LOGICAL_HEIGHT as f64) * scale).round() as i32;

    let (hide_cursor, ro, rw, rh, scale_mode, fs) = ctx
        .shared
        .lock()
        .map(|g| {
            (
                g.hide_local_cursor,
                g.read_only,
                g.video_w.max(1),
                g.video_h.max(1),
                g.scale_mode,
                g.is_fullscreen,
            )
        })
        .unwrap_or((true, false, 1920, 1080, 0, false));

    let top_inset = effective_top_inset(fs, ctx.orb_hwnd, scaled_topbar);
    let vr = compute_video_rect(cw, (ch - top_inset).max(1), rw, rh, scale_mode);
    let inside_video = pt.x >= vr.x
        && pt.x < vr.x + vr.width
        && pt.y >= top_inset + vr.y
        && pt.y < top_inset + vr.y + vr.height;

    if !ro && inside_video {
        if ctx.cursor.borrow().apply() {
            return;
        }
        if hide_cursor {
            SetCursor(None);
            return;
        }
    }
    if let Ok(arrow) = LoadCursorW(None, IDC_ARROW) {
        SetCursor(Some(arrow));
    }
}

unsafe fn sync_mouse_pos(hwnd: HWND, ctx: &WindowCtx, x: i32, y: i32) {
    let mut cr = RECT::default();
    let _ = GetClientRect(hwnd, &mut cr);
    let cw = (cr.right - cr.left).max(1);
    let ch = (cr.bottom - cr.top).max(1);
    let scale = window_dpi_scale(hwnd);
    let scaled_topbar = ((TOPBAR_LOGICAL_HEIGHT as f64) * scale).round() as i32;

    let (rw, rh, ro, scale_mode, fs, core_active) = ctx
        .shared
        .lock()
        .map(|mut g| {
            g.mouse_inside = true;
            g.mouse_norm_x = (x as f64 / cw as f64).clamp(0.0, 1.0);
            g.mouse_norm_y = (y as f64 / ch as f64).clamp(0.0, 1.0);
            (
                g.video_w.max(1) as i16,
                g.video_h.max(1) as i16,
                g.read_only,
                g.scale_mode,
                g.is_fullscreen,
                g.core_mode_active.load(Ordering::Relaxed),
            )
        })
        .unwrap_or((1920, 1080, false, 0, false, false));

    if fs && !ctx.orb_hwnd.0.is_null() {
        let trigger_near = (y as f64) <= 8.0 * scale
            && ((x as f64) - (cw as f64) * 0.5).abs() <= 460.0 * scale;
        let away_from_top = (y as f64) > ((TOPBAR_LOGICAL_HEIGHT as f64) + 16.0) * scale;
        let changed = ctx
            .layout
            .lock()
            .map(|mut l| {
                let next = if l.fs_near_top {
                    !away_from_top
                } else {
                    trigger_near
                };
                let c = l.fs_near_top != next;
                l.fs_near_top = next;
                c
            })
            .unwrap_or(false);
        if changed {
            let _ = PostMessageW(Some(hwnd), WM_FD_LAYOUT, WPARAM(0), LPARAM(0));
        }
    }

    if !ro && (core_active || ML_CONNECTED.load(Ordering::Relaxed)) {
        let top_inset = effective_top_inset(fs, ctx.orb_hwnd, scaled_topbar);
        let vr = compute_video_rect(
            cw,
            (ch - top_inset).max(1),
            rw as u32,
            rh as u32,
            scale_mode,
        );
        let vx =
            (((x - vr.x) as f64 / vr.width.max(1) as f64).clamp(0.0, 1.0) * rw as f64) as i16;
        let vy = (((y - top_inset - vr.y) as f64 / vr.height.max(1) as f64).clamp(0.0, 1.0)
            * rh as f64) as i16;
        send_mouse_abs(vx, vy, rw, rh);
    }
}

unsafe fn layout_orb(hwnd: HWND, ctx: &WindowCtx) {
    if ctx.closing.load(Ordering::SeqCst) {
        set_orb_click_through(ctx.orb_hwnd, false);
        hide_orb_async(ctx.orb_hwnd);
        return;
    }
    let (fs, mini, top, scale_mode, mut orb_logical_h, mut orb_expanded, fs_pin, mut hover_topbar) = {
        let Ok(g) = ctx.shared.lock() else { return };
        if !g.active || g.closed {
            set_orb_click_through(ctx.orb_hwnd, false);
            hide_orb_async(ctx.orb_hwnd);
            return;
        }
        (
            g.is_fullscreen,
            g.mini_mode,
            g.always_on_top || g.mini_mode,
            g.scale_mode,
            g.orb_height.max(TOPBAR_LOGICAL_HEIGHT),
            g.orb_expanded,
            g.fs_pin_topbar,
            g.hover_topbar,
        )
    };

    // Guard against recursive WM_SIZE/WM_MOVE re-entry while changing window styles/rects
    let (fs_changed, mini_changed, mut fs_near_top) = {
        let Ok(mut l) = ctx.layout.lock() else { return };
        if l.in_layout {
            return;
        }
        l.in_layout = true;
        (fs != l.was_fullscreen, mini != l.was_mini, l.fs_near_top)
    };

    struct LayoutExitGuard<'a>(&'a Mutex<WindowLayoutState>);
    impl<'a> Drop for LayoutExitGuard<'a> {
        fn drop(&mut self) {
            if let Ok(mut l) = self.0.lock() {
                l.in_layout = false;
            }
        }
    }
    let _exit_guard = LayoutExitGuard(&ctx.layout);

    if fs_changed {
        let _ = KillTimer(Some(hwnd), TIMER_ORB_DEBOUNCE);
        let _ = KillTimer(Some(hwnd), TIMER_ORB_HIDE_DELAY);
        if let Ok(mut l) = ctx.layout.lock() {
            l.was_fullscreen = fs;
            l.fs_near_top = false;
            l.orb_debounce_pending = false;
            l.orb_hide_delay_pending = false;
            l.orb_bar_visible = !fs;
        }
        fs_near_top = false;
        hover_topbar = false;
        orb_expanded = false;
        orb_logical_h = TOPBAR_LOGICAL_HEIGHT;
        if let Ok(mut g) = ctx.shared.lock() {
            g.hover_topbar = false;
            g.orb_expanded = false;
            g.orb_height = TOPBAR_LOGICAL_HEIGHT;
        }
        if fs {
            set_orb_click_through(ctx.orb_hwnd, true);
            hide_orb_async(ctx.orb_hwnd);
        } else {
            set_orb_click_through(ctx.orb_hwnd, false);
        }
        if fs {
            if let Ok(mut l) = ctx.layout.lock() {
                let _ = GetWindowPlacement(hwnd, &mut l.saved_placement);
            }
            let mon = monitor_rect_for_window(hwnd);
            let _ = SetWindowLongPtrW(
                hwnd,
                GWL_STYLE,
                WS_POPUP.0 as isize | WS_VISIBLE.0 as isize,
            );
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                mon.left,
                mon.top,
                mon.right - mon.left,
                mon.bottom - mon.top,
                SWP_FRAMECHANGED,
            );
        } else {
            let _ = SetWindowLongPtrW(
                hwnd,
                GWL_STYLE,
                WS_OVERLAPPEDWINDOW.0 as isize | WS_VISIBLE.0 as isize,
            );
            if let Ok(l) = ctx.layout.lock() {
                let _ = SetWindowPlacement(hwnd, &l.saved_placement);
            }
            let _ = SetWindowPos(
                hwnd,
                Some(if top { HWND_TOPMOST } else { HWND_NOTOPMOST }),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
            );
        }
    }
    if !fs && mini_changed {
        let scale = window_dpi_scale(hwnd);
        if mini {
            let mut cur = RECT::default();
            let _ = GetWindowRect(hwnd, &mut cur);
            if let Ok(mut l) = ctx.layout.lock() {
                l.saved_normal_rect = cur;
                l.was_mini = true;
            }
            let mw = (520.0 * scale).round() as i32;
            let mh = (340.0 * scale).round() as i32;
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), cur.left, cur.top, mw, mh, SWP_NOACTIVATE);
        } else {
            let restore = ctx
                .layout
                .lock()
                .map(|mut l| {
                    l.was_mini = false;
                    l.saved_normal_rect
                })
                .unwrap_or_default();
            if restore.right - restore.left > 200 {
                let _ = SetWindowPos(
                    hwnd,
                    Some(if top { HWND_TOPMOST } else { HWND_NOTOPMOST }),
                    restore.left,
                    restore.top,
                    restore.right - restore.left,
                    restore.bottom - restore.top,
                    SWP_NOACTIVATE,
                );
            }
        }
    } else if !fs && !fs_changed {
        let _ = SetWindowPos(
            hwnd,
            Some(if top { HWND_TOPMOST } else { HWND_NOTOPMOST }),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }

    if IsIconic(hwnd).as_bool() {
        let _ = KillTimer(Some(hwnd), TIMER_ORB_DEBOUNCE);
        let _ = KillTimer(Some(hwnd), TIMER_ORB_HIDE_DELAY);
        hide_orb_async(ctx.orb_hwnd);
        return;
    }

    let scale = window_dpi_scale(hwnd);
    let scaled_topbar = ((TOPBAR_LOGICAL_HEIGHT as f64) * scale).round() as i32;
    // Collapsed fullscreen floating capsule uses 74 logical px height so pill + drop shadow
    // and multi-display pills are never clipped at the bottom edge.
    let effective_orb_h = if fs && !orb_expanded {
        orb_logical_h.max(74)
    } else {
        orb_logical_h
    };
    let scaled_orb_h = ((effective_orb_h as f64) * scale).round() as i32;

    let mut cr = RECT::default();
    let _ = GetClientRect(hwnd, &mut cr);
    let cw = (cr.right - cr.left).max(64) as u32;
    let ch = (cr.bottom - cr.top).max(64) as u32;
    let top_inset = effective_top_inset(fs, ctx.orb_hwnd, scaled_topbar);
    if let Ok(mut dguard) = ctx.decoder.lock() {
        if let Some(ref mut dec) = *dguard {
            dec.resize(cw, ch, scale_mode, top_inset);
        }
    }

    if !ctx.orb_hwnd.0.is_null() && IsWindow(Some(ctx.orb_hwnd)).as_bool() {
        let want_show_orb = !fs || fs_pin || orb_expanded || hover_topbar || fs_near_top;
        if !want_show_orb {
            let (should_start_debounce, already_hidden) = ctx
                .layout
                .lock()
                .map(|mut l| {
                    if fs_changed {
                        l.orb_bar_visible = false;
                        l.orb_debounce_pending = false;
                        l.orb_hide_delay_pending = false;
                        (false, true)
                    } else if l.orb_bar_visible && !l.orb_debounce_pending {
                        l.orb_debounce_pending = true;
                        (true, false)
                    } else {
                        (false, !l.orb_bar_visible && !l.orb_hide_delay_pending)
                    }
                })
                .unwrap_or((false, true));

            if should_start_debounce {
                let _ = SetTimer(Some(hwnd), TIMER_ORB_DEBOUNCE, ORB_HIDE_DEBOUNCE_MS, None);
            } else if already_hidden {
                set_orb_click_through(ctx.orb_hwnd, true);
                hide_orb_async(ctx.orb_hwnd);
                emit_orb_state_if_changed(ctx, fs, false);
            }
            return;
        }

        // Showing orb (windowed mode or fullscreen hover/pin/expanded): cancel any hide timers
        let _ = KillTimer(Some(hwnd), TIMER_ORB_DEBOUNCE);
        let _ = KillTimer(Some(hwnd), TIMER_ORB_HIDE_DELAY);
        if let Ok(mut l) = ctx.layout.lock() {
            l.orb_debounce_pending = false;
            l.orb_hide_delay_pending = false;
            l.orb_bar_visible = true;
        }
        set_orb_click_through(ctx.orb_hwnd, false);

        let mut pt = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(hwnd, &mut pt);
        let client_w = (cr.right - cr.left).max(400);
        // Keep fullscreen orb_hwnd width fixed at full screen width (client_w, ox = pt.x) in both
        // collapsed (74 logical px) and expanded states for zero horizontal jump and full submenu room.
        let (ox, ow) = (pt.x, client_w);
        // CRITICAL: Use HWND_NOTOPMOST when returning to normal windowed mode so WS_EX_TOPMOST is cleared!
        let z_insert = if fs || top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(
            ctx.orb_hwnd,
            Some(z_insert),
            ox,
            pt.y,
            ow,
            scaled_orb_h,
            SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE,
        );
        let _ = ShowWindowAsync(ctx.orb_hwnd, SW_SHOWNOACTIVATE);
        emit_orb_state_if_changed(ctx, fs, true);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowCtx;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    if msg == WM_NCDESTROY {
        let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let boxed = Box::from_raw(ptr);
        boxed.freed_flag.store(true, Ordering::SeqCst);
        drop(boxed);
        return LRESULT(0);
    }
    if msg == WM_FD_CLOSE || msg == WM_CLOSE {
        let should_destroy = {
            let ctx: &WindowCtx = &*ptr;
            if ctx.closing.swap(true, Ordering::SeqCst) {
                false
            } else {
                reset_window_core_input(ctx);
                let _ = KillTimer(Some(hwnd), TIMER_ELAPSED);
                let _ = KillTimer(Some(hwnd), TIMER_ORB_DEBOUNCE);
                let _ = KillTimer(Some(hwnd), TIMER_ORB_HIDE_DELAY);
                set_orb_click_through(ctx.orb_hwnd, false);
                hide_orb_async(ctx.orb_hwnd);

                let is_user_close = msg == WM_CLOSE;
                let (cancel_info, hook) = if let Ok(mut g) = ctx.shared.lock() {
                    let was_closed = g.closed;
                    g.active = false;
                    g.closed = true;
                    let cancel = if is_user_close && !was_closed && !g.host_ip.is_empty() && g.https_port > 0 {
                        Some((g.host_ip.clone(), g.https_port))
                    } else {
                        None
                    };
                    let hk = if is_user_close && !was_closed {
                        g.on_closed_hook.take()
                    } else {
                        None
                    };
                    (cancel, hk)
                } else {
                    (None, None)
                };

                let is_aux = ctx.shared.lock().map(|g| g.is_aux_window).unwrap_or(false);
                let gen = ctx.session_gen.load(Ordering::SeqCst);
                if is_user_close {
                    if let Some(cb) = hook {
                        std::thread::spawn(move || {
                            if !is_aux {
                                stop_moonlight_if_gen(gen);
                            }
                            cb();
                        });
                    } else if let Some((ip, hp)) = cancel_info {
                        std::thread::spawn(move || {
                            if !is_aux {
                                stop_moonlight_if_gen(gen);
                            }
                            let _ = cancel_session(&ip, hp);
                        });
                    } else if !is_aux {
                        std::thread::spawn(move || stop_moonlight_if_gen(gen));
                    }
                }
                true
            }
        };
        if should_destroy {
            let _ = DestroyWindow(hwnd);
        }
        return LRESULT(0);
    }
    // Immutable shared reference only — never create &mut WindowCtx across re-entrant Win32 calls!
    let ctx: &WindowCtx = &*ptr;
    let wnd_cb = ctx.shared.lock().ok().and_then(|g| g.core_input_cb.clone());
    WND_LOCAL_CORE_INPUT.with(|cell| *cell.borrow_mut() = wnd_cb);

    match msg {
        WM_SIZE | WM_MOVE | WM_FD_LAYOUT => {
            layout_orb(hwnd, ctx);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let suggested = lparam.0 as *const RECT;
            if !suggested.is_null() {
                let r = *suggested;
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE,
                );
            }
            layout_orb(hwnd, ctx);
            LRESULT(0)
        }
        WM_SETFOCUS => {
            layout_orb(hwnd, ctx);
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            if !reset_window_core_input(ctx)
                && ctx
                    .shared
                    .lock()
                    .is_ok_and(|g| !g.is_aux_window && g.stream_engine == "apollo")
            {
                release_apollo_modifiers(ctx);
            }
            release_mouse_capture(ctx);
            LRESULT(0)
        }
        WM_CANCELMODE | WM_FD_RESET_CORE_INPUT => {
            if reset_window_core_input(ctx) && GetCapture() == hwnd {
                release_mouse_capture(ctx);
            }
            if msg == WM_CANCELMODE {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            } else {
                LRESULT(0)
            }
        }
        WM_CAPTURECHANGED => {
            if !ctx.releasing_capture.get() {
                reset_window_core_input(ctx);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            ctx.closing.store(true, Ordering::SeqCst);
            ctx.cursor_inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .withdraw();
            let _ = KillTimer(Some(hwnd), TIMER_ELAPSED);
            let _ = KillTimer(Some(hwnd), TIMER_ORB_DEBOUNCE);
            let _ = KillTimer(Some(hwnd), TIMER_ORB_HIDE_DELAY);
            set_orb_click_through(ctx.orb_hwnd, false);
            hide_orb_async(ctx.orb_hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let hit = (lparam.0 & 0xFFFF) as u32;
            if hit == HTCLIENT {
                ctx.consume_cursor();
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() && ScreenToClient(hwnd, &mut pt).as_bool() {
                    update_cursor_for_client_point(hwnd, ctx, pt);
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_FD_REFRESH_CURSOR => {
            ctx.consume_cursor();
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok()
                && windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(pt) == hwnd
                && ScreenToClient(hwnd, &mut pt).as_bool()
            {
                let mut cr = RECT::default();
                let _ = GetClientRect(hwnd, &mut cr);
                if pt.x >= cr.left && pt.x < cr.right && pt.y >= cr.top && pt.y < cr.bottom {
                    update_cursor_for_client_point(hwnd, ctx, pt);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            sync_mouse_pos(hwnd, ctx, x, y);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if let Ok(mut g) = ctx.shared.lock() {
                g.mouse_inside = false;
            }
            let changed = ctx
                .layout
                .lock()
                .map(|mut l| {
                    let c = l.fs_near_top;
                    l.fs_near_top = false;
                    c
                })
                .unwrap_or(false);
            if changed {
                layout_orb(hwnd, ctx);
            }
            LRESULT(0)
        }
        WM_FD_CLEAR_NEAR_TOP => {
            if let Ok(mut l) = ctx.layout.lock() {
                l.fs_near_top = false;
            }
            layout_orb(hwnd, ctx);
            LRESULT(0)
        }
        WM_FD_FOCUS_STREAM => {
            let _ = SetForegroundWindow(hwnd);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
        | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            sync_mouse_pos(hwnd, ctx, x, y);
            let is_down = matches!(
                msg,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
            );
            if is_down {
                let _ = SetForegroundWindow(hwnd);
                let _ = SetCapture(hwnd);
                // Re-raise orb above stream window without activating orb
                layout_orb(hwnd, ctx);
            } else if (wparam.0 & 0x0073) == 0 {
                // Only release capture when no other mouse buttons remain held
                release_mouse_capture(ctx);
            }
            let ro = ctx.shared.lock().map(|g| g.read_only).unwrap_or(false);
            if !ro && is_session_input_ready(ctx) {
                let xbtn = ((wparam.0 >> 16) & 0xFFFF) as u16;
                let (down, btn) = match msg {
                    WM_LBUTTONDOWN => (true, 0x01),
                    WM_LBUTTONUP => (false, 0x01),
                    WM_RBUTTONDOWN => (true, 0x03),
                    WM_RBUTTONUP => (false, 0x03),
                    WM_MBUTTONDOWN => (true, 0x02),
                    WM_MBUTTONUP => (false, 0x02),
                    WM_XBUTTONDOWN => (true, if xbtn == 1 { 0x04 } else { 0x05 }),
                    _ => (false, if xbtn == 1 { 0x04 } else { 0x05 }),
                };
                send_mouse_btn(down, btn);
            }
            if matches!(msg, WM_XBUTTONDOWN | WM_XBUTTONUP) {
                LRESULT(1)
            } else {
                LRESULT(0)
            }
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let ro = ctx.shared.lock().map(|g| g.read_only).unwrap_or(false);
            if !ro && is_session_input_ready(ctx) {
                send_scroll_v(delta);
            }
            LRESULT(0)
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let ro = ctx.shared.lock().map(|g| g.read_only).unwrap_or(false);
            if !ro && is_session_input_ready(ctx) {
                send_scroll_h(delta);
            }
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let vk = (wparam.0 & 0xFFFF) as u16;
            let repeat = (lparam.0 >> 30) & 1 != 0;
            let mods = read_modifiers();
            // Local fullscreen toggle hotkey: Ctrl+Alt+F (parity with macOS Cmd+Ctrl+F / Ctrl+Opt+F)
            if vk == 0x46 && mods.ctrl && mods.alt_or_opt && !mods.shift && !mods.meta_or_cmd {
                if is_down && !repeat {
                    if let Ok(mut g) = ctx.shared.lock() {
                        g.is_fullscreen = !g.is_fullscreen;
                        g.last_shortcut = if g.is_fullscreen {
                            "已切换至全屏 (Ctrl+Alt+F)".into()
                        } else {
                            "已退出全屏 (Ctrl+Alt+F)".into()
                        };
                        g.last_shortcut_at = Some(Instant::now());
                    }
                    if reset_window_core_input(ctx) && GetCapture() == hwnd {
                        release_mouse_capture(ctx);
                    }
                    let _ = PostMessageW(Some(hwnd), WM_FD_LAYOUT, WPARAM(0), LPARAM(0));
                }
                return LRESULT(0);
            }
            if (0x31..=0x39).contains(&vk) {
                // Right Alt can be AltGr, reported as Ctrl+Alt on international layouts.
                let right_alt_down = (GetKeyState(0xA5) as u16 & 0x8000) != 0;
                let (step, mut read_only) = if let Ok(mut g) = ctx.shared.lock() {
                    let chord = DisplayShortcuts::matches(OsKind::Windows, g.keymap_mode, mods)
                        && !right_alt_down;
                    (
                        g.display_shortcuts.prepare(vk, is_down, repeat, chord),
                        g.read_only,
                    )
                } else {
                    (DisplayShortcutStep::PassThrough, false)
                };
                match step {
                    DisplayShortcutStep::Consumed => {
                        return LRESULT(0);
                    }
                    DisplayShortcutStep::Invoke { index, hook } => {
                        // Mutex is dropped before invoking external display_shortcut_hook.
                        if hook(index) {
                            if let Ok(mut g) = ctx.shared.lock() {
                                g.display_shortcuts.confirm_trigger(vk);
                                read_only = read_only || g.read_only;
                            }
                            if !read_only {
                                release_pressed_modifiers(ctx, mods);
                            }
                            return LRESULT(0);
                        }
                    }
                    DisplayShortcutStep::PassThrough => {}
                }
            }
            let mut forward = false;
            let mut mapped_vk = vk;
            let mut mapped_mods = 0u8;
            let mut remapped_to_meta = false;
            if let Ok(mut g) = ctx.shared.lock() {
                if !g.read_only {
                    let (mapped, note) = map_win_key(vk, g.host_os, g.keymap_mode, mods);
                    if let Some(n) = note {
                        if is_down {
                            g.last_shortcut = n;
                            g.last_shortcut_at = Some(Instant::now());
                        }
                    }
                    forward = mapped.forward;
                    mapped_vk = mapped.vk_code;
                    mapped_mods = mapped.modifiers;
                    remapped_to_meta = mods.ctrl && !mods.meta_or_cmd && (mapped_mods & 0x08) != 0;
                }
            }
            if !forward {
                // Allow Windows OS to handle locally guarded combos (Alt+Tab, Alt+F4, Alt+Space)
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            if is_session_input_ready(ctx) {
                if remapped_to_meta && is_down {
                    // Temporarily release physical Ctrl on Mac host while preserving Shift|Alt,
                    // press Cmd (0x5B) around shortcut, then restore Ctrl so holding Ctrl for
                    // subsequent non-office combos still works. Track vk so releasing Ctrl before
                    // the letter never emits a stray duplicate key-up.
                    if let Ok(mut rv) = ctx.remapped_vks.lock() {
                        rv.insert(mapped_vk);
                    }
                    let other_mods = mapped_mods & 0x05; // Shift (0x01) | Alt (0x04)
                    send_key(0xA2, false, other_mods);
                    send_key(0x5B, true, other_mods | 0x08);
                    send_key(mapped_vk as c_short, true, mapped_mods);
                    send_key(mapped_vk as c_short, false, mapped_mods);
                    send_key(0x5B, false, other_mods);
                    send_key(0xA2, true, other_mods | 0x02);
                } else if !is_down {
                    let was_remapped = ctx
                        .remapped_vks
                        .lock()
                        .map(|mut rv| rv.remove(&mapped_vk))
                        .unwrap_or(false);
                    if !was_remapped && !remapped_to_meta {
                        send_key(mapped_vk as c_short, false, mapped_mods);
                    }
                } else {
                    let suppressed_repeat = ctx
                        .remapped_vks
                        .lock()
                        .map(|mut rv| {
                            if repeat {
                                rv.contains(&mapped_vk)
                            } else {
                                rv.remove(&mapped_vk);
                                false
                            }
                        })
                        .unwrap_or(false);
                    if !suppressed_repeat {
                        send_key(mapped_vk as c_short, true, mapped_mods);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_ELAPSED => {
                    // A full message queue can reject the cursor wakeup. Recover
                    // even when the mouse remains stationary on a static desktop.
                    if ctx
                        .cursor_inbox
                        .lock()
                        .is_ok_and(|inbox| inbox.has_pending())
                    {
                        let _ =
                            PostMessageW(Some(hwnd), WM_FD_REFRESH_CURSOR, WPARAM(0), LPARAM(0));
                    }
                    if let Ok(mut g) = ctx.shared.lock() {
                        g.elapsed_secs = ctx.started_at.elapsed().as_secs();
                    }
                }
                TIMER_ORB_DEBOUNCE => {
                    let _ = KillTimer(Some(hwnd), TIMER_ORB_DEBOUNCE);
                    let (fs, fs_pin, orb_expanded, hover_topbar) = ctx
                        .shared
                        .lock()
                        .map(|g| (g.is_fullscreen, g.fs_pin_topbar, g.orb_expanded, g.hover_topbar))
                        .unwrap_or((false, false, false, false));
                    let should_hide = ctx
                        .layout
                        .lock()
                        .map(|mut l| {
                            l.orb_debounce_pending = false;
                            let still_away =
                                fs && !fs_pin && !orb_expanded && !hover_topbar && !l.fs_near_top;
                            if still_away && l.orb_bar_visible {
                                l.orb_bar_visible = false;
                                l.orb_hide_delay_pending = true;
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if should_hide {
                        // Set click-through IMMEDIATELY so mouse clicks pass to the stream during fade-out
                        set_orb_click_through(ctx.orb_hwnd, true);
                        emit_orb_state_if_changed(ctx, true, false);
                        let _ = SetTimer(
                            Some(hwnd),
                            TIMER_ORB_HIDE_DELAY,
                            ORB_SW_HIDE_DELAY_MS,
                            None,
                        );
                    }
                }
                TIMER_ORB_HIDE_DELAY => {
                    let _ = KillTimer(Some(hwnd), TIMER_ORB_HIDE_DELAY);
                    let should_sw_hide = ctx
                        .layout
                        .lock()
                        .map(|mut l| {
                            if l.orb_hide_delay_pending && !l.orb_bar_visible {
                                l.orb_hide_delay_pending = false;
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if should_sw_hide {
                        hide_orb_async(ctx.orb_hwnd);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::opens_orb_panel;

    #[test]
    fn resets_input_only_when_an_interactive_orb_panel_opens_or_expands() {
        assert!(!opens_orb_panel(38, 84));
        assert!(opens_orb_panel(84, 136));
        assert!(opens_orb_panel(136, 620));
        assert!(!opens_orb_panel(620, 620));
        assert!(!opens_orb_panel(620, 136));
        assert!(!opens_orb_panel(620, 38));
    }
}
