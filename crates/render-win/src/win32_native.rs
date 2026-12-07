use crate::keymap::map_win_key;
use crate::mf_d3d11::{probe_hevc_decoder_available, D3d11MfDecoder};
use crate::state::{compute_video_rect, WinSharedState};
use crate::wasapi_audio::WasapiOut;
use fastdesk_input_map::Modifiers;
use fastdesk_moonlight_client::{cancel_session, LaunchSessionInfo};
use std::ffi::{c_void, CString};
use std::os::raw::{c_char, c_int, c_short, c_uchar};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, GetStockObject, MonitorFromWindow, BLACK_BRUSH, HBRUSH,
    MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowPlacement,
    GetWindowRect, IsIconic, IsWindow, KillTimer, LoadCursorW, MoveWindow, PostMessageW,
    PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    SetWindowPlacement, SetWindowPos, ShowWindowAsync, TranslateMessage, CREATESTRUCTW,
    CW_USEDEFAULT, GWLP_USERDATA, GWL_STYLE, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, MSG,
    SM_CXSCREEN, SM_CYSCREEN, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WM_APP, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE,
    WM_NCCREATE, WM_NCDESTROY, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETFOCUS, WM_SIZE, WM_SYSKEYDOWN,
    WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP, WNDCLASSW, WS_EX_APPWINDOW,
    WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_FD_LAYOUT: u32 = WM_APP + 10;
const WM_FD_CLOSE: u32 = WM_APP + 11;
const WM_FD_CLEAR_NEAR_TOP: u32 = WM_APP + 12;
const WM_FD_FOCUS_STREAM: u32 = WM_APP + 13;
const TOPBAR_LOGICAL_HEIGHT: i32 = 38;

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
    rikey: [u8; 16],
    rikey_id: u32,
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
}

static ML_GATE: OnceLock<Mutex<Option<(u64, usize)>>> = OnceLock::new();
static ML_GEN: AtomicU64 = AtomicU64::new(1);
static ML_CONNECTED: AtomicBool = AtomicBool::new(false);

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

pub fn apply_dwm_appearance(hwnd_ptr: *mut c_void, theme_mode: i32) {
    if hwnd_ptr.is_null() {
        return;
    }
    let hwnd = HWND(hwnd_ptr);
    let dark: i32 = if theme_mode == 2 { 1 } else { 0 };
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
    if !ML_CONNECTED.load(Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || unsafe {
        if combo_id == 0 {
            LiSendKeyboardEvent(0xA2, 0x03, 0x02);
            LiSendKeyboardEvent(0xA4, 0x03, 0x06);
            LiSendKeyboardEvent(0x2E, 0x03, 0x06);
            std::thread::sleep(std::time::Duration::from_millis(25));
            if !ML_CONNECTED.load(Ordering::Relaxed) {
                return;
            }
            LiSendKeyboardEvent(0x2E, 0x04, 0x06);
            LiSendKeyboardEvent(0xA4, 0x04, 0x02);
            LiSendKeyboardEvent(0xA2, 0x04, 0);
        } else if combo_id == 1 {
            LiSendKeyboardEvent(0xA2, 0x03, 0x02);
            LiSendKeyboardEvent(0xA0, 0x03, 0x03);
            LiSendKeyboardEvent(0x1B, 0x03, 0x03);
            std::thread::sleep(std::time::Duration::from_millis(25));
            if !ML_CONNECTED.load(Ordering::Relaxed) {
                return;
            }
            LiSendKeyboardEvent(0x1B, 0x04, 0x03);
            LiSendKeyboardEvent(0xA0, 0x04, 0x02);
            LiSendKeyboardEvent(0xA2, 0x04, 0);
        } else if combo_id == 2 {
            LiSendKeyboardEvent(0x5B, 0x03, 0x08);
            LiSendKeyboardEvent(0x44, 0x03, 0x08);
            std::thread::sleep(std::time::Duration::from_millis(25));
            if !ML_CONNECTED.load(Ordering::Relaxed) {
                return;
            }
            LiSendKeyboardEvent(0x44, 0x04, 0x08);
            LiSendKeyboardEvent(0x5B, 0x04, 0);
        } else if combo_id == 3 {
            LiSendKeyboardEvent(0x5B, 0x03, 0x08);
            LiSendKeyboardEvent(0x4C, 0x03, 0x08);
            std::thread::sleep(std::time::Duration::from_millis(25));
            if !ML_CONNECTED.load(Ordering::Relaxed) {
                return;
            }
            LiSendKeyboardEvent(0x4C, 0x04, 0x08);
            LiSendKeyboardEvent(0x5B, 0x04, 0);
        }
    });
}

struct VideoStatAccum {
    frame_cnt: u64,
    win_start: Instant,
    bytes_acc: u64,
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
                .configure(fmt, w.max(64) as u32, h.max(64) as u32, fps.max(1) as u32)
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
    if let Ok(mut dec_guard) = st.decoder.lock() {
        if let Some(ref mut dec) = *dec_guard {
            if dec.submit_annexb(data, pts_us).is_err() {
                err = true;
            }
        }
    }
    if let Ok(mut acc) = st.stats.lock() {
        acc.frame_cnt += 1;
        acc.bytes_acc += len as u64;
        let dt = acc.win_start.elapsed().as_secs_f64();
        if dt >= 0.5 {
            let mut rtt_val = 0u32;
            let mut rtt_var = 0u32;
            let live_rtt = if ML_CONNECTED.load(Ordering::Relaxed)
                && unsafe { fd_win_ml_get_rtt(&mut rtt_val, &mut rtt_var) }
                && rtt_val > 0
            {
                Some(rtt_val)
            } else {
                None
            };
            if let Ok(mut g) = st.shared.lock() {
                g.measured_fps = (acc.frame_cnt as f64) / dt;
                g.frame_time_ms = (dt * 1000.0) / (acc.frame_cnt.max(1) as f64);
                g.bitrate_mbps = (acc.bytes_acc as f64 * 8.0) / (dt * 1_000_000.0);
                if live_rtt.is_some() {
                    g.live_net_rtt_ms = live_rtt;
                }
            }
            acc.frame_cnt = 0;
            acc.bytes_acc = 0;
            acc.win_start = Instant::now();
        }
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
}

struct WindowCtx {
    shared: Arc<Mutex<WinSharedState>>,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    orb_hwnd: HWND,
    started_at: Instant,
    session_gen: Arc<AtomicU64>,
    closing: AtomicBool,
    freed_flag: Arc<AtomicBool>,
    layout: Mutex<WindowLayoutState>,
}

pub struct NativeWinHost {
    hwnd_raw: usize,
    shared: Arc<Mutex<WinSharedState>>,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    audio: Arc<Mutex<Option<WasapiOut>>>,
    session_gen: Arc<AtomicU64>,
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
        let decoder = Arc::new(Mutex::new(None));
        let audio = Arc::new(Mutex::new(None));
        let dec_clone = Arc::clone(&decoder);
        let shared_wnd = Arc::clone(&shared);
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
                }),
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
            let _ = SetTimer(Some(hwnd), 1, 250, None);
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
            shared: Arc::clone(&shared),
            decoder,
            audio,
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
        let was_expanded = self
            .shared
            .lock()
            .map(|mut g| {
                let prev = g.orb_expanded;
                g.orb_expanded = expanded;
                g.orb_height = if expanded {
                    (h as i32).max(TOPBAR_LOGICAL_HEIGHT)
                } else {
                    TOPBAR_LOGICAL_HEIGHT
                };
                prev
            })
            .unwrap_or(false);
        unsafe {
            if self.hwnd_raw != 0 && IsWindow(Some(self.hwnd())).as_bool() {
                let _ = PostMessageW(Some(self.hwnd()), WM_FD_LAYOUT, WPARAM(0), LPARAM(0));
                if was_expanded && !expanded {
                    let _ = PostMessageW(Some(self.hwnd()), WM_FD_FOCUS_STREAM, WPARAM(0), LPARAM(0));
                }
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
}

impl Drop for NativeWinHost {
    fn drop(&mut self) {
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
            rikey: info.rikey,
            rikey_id: info.rikey_id,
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
            stats: Mutex::new(VideoStatAccum {
                frame_cnt: 0,
                win_start: Instant::now(),
                bytes_acc: 0,
            }),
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

unsafe fn release_all_modifiers() {
    if !ML_CONNECTED.load(Ordering::Relaxed) {
        return;
    }
    for vk in [0xA0i16, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C] {
        LiSendKeyboardEvent(vk, 0x04, 0);
    }
}

unsafe fn hide_orb_async(orb_hwnd: HWND) {
    if !orb_hwnd.0.is_null() && IsWindow(Some(orb_hwnd)).as_bool() {
        let _ = ShowWindowAsync(orb_hwnd, SW_HIDE);
    }
}

unsafe fn sync_mouse_pos(hwnd: HWND, ctx: &WindowCtx, x: i32, y: i32) {
    let mut cr = RECT::default();
    let _ = GetClientRect(hwnd, &mut cr);
    let cw = (cr.right - cr.left).max(1);
    let ch = (cr.bottom - cr.top).max(1);
    let scale = window_dpi_scale(hwnd);
    let scaled_topbar = ((TOPBAR_LOGICAL_HEIGHT as f64) * scale).round() as i32;

    let (rw, rh, ro, scale_mode, fs) = ctx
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
            )
        })
        .unwrap_or((1920, 1080, false, 0, false));

    if fs {
        let near = y <= (scaled_topbar + 12);
        let changed = ctx
            .layout
            .lock()
            .map(|mut l| {
                let c = l.fs_near_top != near;
                l.fs_near_top = near;
                c
            })
            .unwrap_or(false);
        if changed {
            let _ = PostMessageW(Some(hwnd), WM_FD_LAYOUT, WPARAM(0), LPARAM(0));
        }
    }

    if !ro && ML_CONNECTED.load(Ordering::Relaxed) {
        let top_inset = if fs { 0 } else { scaled_topbar };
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
        LiSendMousePositionEvent(vx, vy, rw, rh);
    }
}

unsafe fn layout_orb(hwnd: HWND, ctx: &WindowCtx) {
    if ctx.closing.load(Ordering::SeqCst) {
        hide_orb_async(ctx.orb_hwnd);
        return;
    }
    let (fs, mini, top, scale_mode, orb_logical_h, orb_expanded, fs_pin, hover_topbar) = {
        let Ok(g) = ctx.shared.lock() else { return };
        if !g.active || g.closed {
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
    let (fs_changed, mini_changed, fs_near_top) = {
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
        if let Ok(mut l) = ctx.layout.lock() {
            l.was_fullscreen = fs;
            l.fs_near_top = false;
        }
        if let Ok(mut g) = ctx.shared.lock() {
            g.hover_topbar = false;
            g.orb_expanded = false;
            g.orb_height = TOPBAR_LOGICAL_HEIGHT;
        }
        hide_orb_async(ctx.orb_hwnd);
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
        hide_orb_async(ctx.orb_hwnd);
        return;
    }

    let scale = window_dpi_scale(hwnd);
    let scaled_topbar = ((TOPBAR_LOGICAL_HEIGHT as f64) * scale).round() as i32;
    let scaled_orb_h = ((orb_logical_h as f64) * scale).round() as i32;

    let mut cr = RECT::default();
    let _ = GetClientRect(hwnd, &mut cr);
    let cw = (cr.right - cr.left).max(64) as u32;
    let ch = (cr.bottom - cr.top).max(64) as u32;
    let top_inset = if fs { 0 } else { scaled_topbar };
    if let Ok(mut dguard) = ctx.decoder.lock() {
        if let Some(ref mut dec) = *dguard {
            dec.resize(cw, ch, scale_mode, top_inset);
        }
    }

    if !ctx.orb_hwnd.0.is_null() && IsWindow(Some(ctx.orb_hwnd)).as_bool() {
        let show_orb = !fs || fs_pin || orb_expanded || hover_topbar || fs_near_top;
        if !show_orb {
            hide_orb_async(ctx.orb_hwnd);
            return;
        }
        let mut pt = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(hwnd, &mut pt);
        let client_w = (cr.right - cr.left).max(400);
        // When showing a compact capsule/banner (<= 140 logical px) in fullscreen, center width cleanly
        let (ox, ow) = if fs && (!orb_expanded || orb_logical_h <= 140) {
            let cap_w = ((760.0 * scale).round() as i32).min(client_w);
            (pt.x + (client_w - cap_w) / 2, cap_w)
        } else {
            (pt.x, client_w)
        };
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
                let _ = KillTimer(Some(hwnd), 1);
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

                let gen = ctx.session_gen.load(Ordering::SeqCst);
                if is_user_close {
                    if let Some(cb) = hook {
                        std::thread::spawn(move || {
                            stop_moonlight_if_gen(gen);
                            cb();
                        });
                    } else if let Some((ip, hp)) = cancel_info {
                        std::thread::spawn(move || {
                            stop_moonlight_if_gen(gen);
                            let _ = cancel_session(&ip, hp);
                        });
                    } else {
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
            release_all_modifiers();
            let _ = ReleaseCapture();
            LRESULT(0)
        }
        WM_DESTROY => {
            ctx.closing.store(true, Ordering::SeqCst);
            let _ = KillTimer(Some(hwnd), 1);
            hide_orb_async(ctx.orb_hwnd);
            PostQuitMessage(0);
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
                let _ = ReleaseCapture();
            }
            let ro = ctx.shared.lock().map(|g| g.read_only).unwrap_or(false);
            if !ro && ML_CONNECTED.load(Ordering::Relaxed) {
                let xbtn = ((wparam.0 >> 16) & 0xFFFF) as u16;
                let (action, btn) = match msg {
                    WM_LBUTTONDOWN => (0x07, 0x01),
                    WM_LBUTTONUP => (0x08, 0x01),
                    WM_RBUTTONDOWN => (0x07, 0x03),
                    WM_RBUTTONUP => (0x08, 0x03),
                    WM_MBUTTONDOWN => (0x07, 0x02),
                    WM_MBUTTONUP => (0x08, 0x02),
                    WM_XBUTTONDOWN => (0x07, if xbtn == 1 { 0x04 } else { 0x05 }),
                    _ => (0x08, if xbtn == 1 { 0x04 } else { 0x05 }),
                };
                LiSendMouseButtonEvent(action, btn);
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
            if !ro && ML_CONNECTED.load(Ordering::Relaxed) {
                LiSendHighResScrollEvent(delta);
            }
            LRESULT(0)
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let ro = ctx.shared.lock().map(|g| g.read_only).unwrap_or(false);
            if !ro && ML_CONNECTED.load(Ordering::Relaxed) {
                LiSendHighResHScrollEvent(delta);
            }
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let vk = (wparam.0 & 0xFFFF) as u16;
            let mods = read_modifiers();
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
            if ML_CONNECTED.load(Ordering::Relaxed) {
                if remapped_to_meta && is_down {
                    // Temporarily release physical Ctrl on Mac host, press Cmd (0x5B) around shortcut,
                    // then restore Ctrl so holding Ctrl for subsequent non-office combos still works.
                    LiSendKeyboardEvent(0xA2, 0x04, 0);
                    LiSendKeyboardEvent(0x5B, 0x03, 0x08);
                    LiSendKeyboardEvent(mapped_vk as c_short, 0x03, mapped_mods as c_uchar as c_char);
                    LiSendKeyboardEvent(mapped_vk as c_short, 0x04, mapped_mods as c_uchar as c_char);
                    LiSendKeyboardEvent(0x5B, 0x04, 0);
                    LiSendKeyboardEvent(0xA2, 0x03, 0x02);
                } else if !(remapped_to_meta && !is_down) {
                    LiSendKeyboardEvent(
                        mapped_vk as c_short,
                        if is_down { 0x03 } else { 0x04 },
                        mapped_mods as c_uchar as c_char,
                    );
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if let Ok(mut g) = ctx.shared.lock() {
                g.elapsed_secs = ctx.started_at.elapsed().as_secs();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
