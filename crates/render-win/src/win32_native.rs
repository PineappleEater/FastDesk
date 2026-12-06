use crate::keymap::map_win_key;
use crate::mf_d3d11::D3d11MfDecoder;
use crate::state::{compute_video_rect, WinSharedState};
use crate::wasapi_audio::WasapiOut;
use fastdesk_input_map::Modifiers;
use fastdesk_moonlight_client::LaunchSessionInfo;
use std::ffi::{c_void, CString};
use std::os::raw::{c_char, c_int, c_short, c_uchar};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowPlacement,
    GetWindowRect, LoadCursorW, MoveWindow, PostMessageW, RegisterClassW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos,
    ShowWindow, TranslateMessage, CREATESTRUCTW, CW_USEDEFAULT, GWLP_USERDATA, GWL_EXSTYLE,
    GWL_STYLE, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, LWA_ALPHA, MSG, SM_CXSCREEN, SM_CYSCREEN,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOW, WINDOWPLACEMENT,
    WM_APP, WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVE,
    WM_NCCREATE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SIZE, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
    WNDCLASSW, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};

const WM_FD_LAYOUT: u32 = WM_APP + 10;
const WM_FD_CLOSE: u32 = WM_APP + 11;
const TOPBAR_HEIGHT: i32 = 38;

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
    rikey: [u8; 16],
    rikey_id: u32,
}

#[repr(C)]
struct FastDeskWinMlCallbacks {
    ctx: *mut c_void,
    on_setup: extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int),
    on_video: extern "C" fn(*mut c_void, *const u8, usize, u64, bool),
    on_audio_init: extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_int, *const u8),
    on_audio_pcm: extern "C" fn(*mut c_void, *const i16, c_int),
    on_state: extern "C" fn(*mut c_void, bool, c_int),
}

extern "C" {
    fn fd_win_ml_start(
        params: *const FastDeskWinMlParams,
        cbs: *const FastDeskWinMlCallbacks,
    ) -> c_int;
    fn fd_win_ml_stop();
    fn LiSendMousePositionEvent(x: c_short, y: c_short, ref_w: c_short, ref_h: c_short) -> c_int;
    fn LiSendMouseButtonEvent(action: c_char, button: c_int) -> c_int;
    fn LiSendHighResScrollEvent(scroll_amount: c_short) -> c_int;
    fn LiSendHighResHScrollEvent(scroll_amount: c_short) -> c_int;
    fn LiSendKeyboardEvent(vk: c_short, action: c_char, mods: c_char) -> c_int;
}

static ML_GATE: OnceLock<Mutex<bool>> = OnceLock::new();
static ML_CONNECTED: AtomicBool = AtomicBool::new(false);

fn ml_gate() -> &'static Mutex<bool> {
    ML_GATE.get_or_init(|| Mutex::new(false))
}

pub fn stop_moonlight_sync() {
    let mut active = ml_gate().lock().unwrap();
    ML_CONNECTED.store(false, Ordering::SeqCst);
    if *active {
        unsafe { fd_win_ml_stop() };
        *active = false;
    }
}

pub fn primary_screen_pixels() -> (u32, u32) {
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN).max(640) as u32;
        let h = GetSystemMetrics(SM_CYSCREEN).max(480) as u32;
        (w - (w % 2), h - (h % 2))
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
            LiSendKeyboardEvent(0x2E, 0x04, 0x06);
            LiSendKeyboardEvent(0xA4, 0x04, 0x02);
            LiSendKeyboardEvent(0xA2, 0x04, 0);
        } else if combo_id == 1 {
            LiSendKeyboardEvent(0xA2, 0x03, 0x02);
            LiSendKeyboardEvent(0xA0, 0x03, 0x03);
            LiSendKeyboardEvent(0x1B, 0x03, 0x03);
            std::thread::sleep(std::time::Duration::from_millis(25));
            LiSendKeyboardEvent(0x1B, 0x04, 0x03);
            LiSendKeyboardEvent(0xA0, 0x04, 0x02);
            LiSendKeyboardEvent(0xA2, 0x04, 0);
        } else if combo_id == 2 {
            LiSendKeyboardEvent(0x5B, 0x03, 0x08);
            LiSendKeyboardEvent(0x44, 0x03, 0x08);
            std::thread::sleep(std::time::Duration::from_millis(25));
            LiSendKeyboardEvent(0x44, 0x04, 0x08);
            LiSendKeyboardEvent(0x5B, 0x04, 0);
        } else if combo_id == 3 {
            LiSendKeyboardEvent(0x5B, 0x03, 0x08);
            LiSendKeyboardEvent(0x4C, 0x03, 0x08);
            std::thread::sleep(std::time::Duration::from_millis(25));
            LiSendKeyboardEvent(0x4C, 0x04, 0x08);
            LiSendKeyboardEvent(0x5B, 0x04, 0);
        }
    });
}

struct StreamPipelineCtx {
    shared: Arc<Mutex<WinSharedState>>,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    audio: Arc<Mutex<Option<WasapiOut>>>,
    frame_cnt: u64,
    win_start: Instant,
    bytes_acc: u64,
}

extern "C" fn cb_setup(ctx: *mut c_void, fmt: c_int, w: c_int, h: c_int, fps: c_int) {
    if ctx.is_null() {
        return;
    }
    let st = unsafe { &*(ctx as *const StreamPipelineCtx) };
    if let Ok(mut dec_guard) = st.decoder.lock() {
        if let Some(ref mut dec) = *dec_guard {
            let _ = dec.configure(fmt, w.max(64) as u32, h.max(64) as u32, fps.max(1) as u32);
        }
    }
    if let Ok(mut g) = st.shared.lock() {
        g.video_w = w.max(64) as u32;
        g.video_h = h.max(64) as u32;
    }
}

extern "C" fn cb_video(
    ctx: *mut c_void,
    annexb: *const u8,
    len: usize,
    pts_us: u64,
    _is_idr: bool,
) {
    if ctx.is_null() || annexb.is_null() || len == 0 {
        return;
    }
    let st = unsafe { &mut *(ctx as *mut StreamPipelineCtx) };
    let data = unsafe { std::slice::from_raw_parts(annexb, len) };
    if let Ok(mut dec_guard) = st.decoder.lock() {
        if let Some(ref mut dec) = *dec_guard {
            let _ = dec.submit_annexb(data, pts_us);
        }
    }
    st.frame_cnt += 1;
    st.bytes_acc += len as u64;
    let dt = st.win_start.elapsed().as_secs_f64();
    if dt >= 0.5 {
        if let Ok(mut g) = st.shared.lock() {
            g.measured_fps = (st.frame_cnt as f64) / dt;
            g.frame_time_ms = (dt * 1000.0) / (st.frame_cnt.max(1) as f64);
            g.bitrate_mbps = (st.bytes_acc as f64 * 8.0) / (dt * 1_000_000.0);
        }
        st.frame_cnt = 0;
        st.bytes_acc = 0;
        st.win_start = Instant::now();
    }
}

extern "C" fn cb_audio_init(
    ctx: *mut c_void,
    _sr: c_int,
    _ch: c_int,
    _streams: c_int,
    _coupled: c_int,
    _spf: c_int,
    _mapping: *const u8,
) {
    if ctx.is_null() {
        return;
    }
    let st = unsafe { &*(ctx as *const StreamPipelineCtx) };
    let muted = Arc::new(AtomicBool::new(false));
    if let Ok(out) = WasapiOut::open(muted) {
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

extern "C" fn cb_state(ctx: *mut c_void, connected: bool, _err: c_int) {
    ML_CONNECTED.store(connected, Ordering::SeqCst);
    if !ctx.is_null() {
        let st = unsafe { &*(ctx as *const StreamPipelineCtx) };
        if let Ok(mut g) = st.shared.lock() {
            g.stream_connected = connected;
        }
    }
}

struct WindowCtx {
    shared: Arc<Mutex<WinSharedState>>,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    orb_hwnd: HWND,
    orb_height: i32,
    saved_placement: WINDOWPLACEMENT,
    started_at: Instant,
    was_fullscreen: bool,
    hover_topbar: bool,
}

pub struct NativeWinHost {
    hwnd_raw: usize,
    ctx_ptr: *mut WindowCtx,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    audio: Arc<Mutex<Option<WasapiOut>>>,
}

impl NativeWinHost {
    pub fn open(
        title: &str,
        width: f64,
        height: f64,
        orb_ptr: *mut c_void,
        shared: Arc<Mutex<WinSharedState>>,
        launch: Option<&LaunchSessionInfo>,
    ) -> Self {
        let title_owned = title.to_string();
        let orb_addr = orb_ptr as usize;
        let decoder = Arc::new(Mutex::new(None));
        let audio = Arc::new(Mutex::new(None));
        let dec_clone = Arc::clone(&decoder);
        let shared_wnd = Arc::clone(&shared);
        let (tx, rx) = std::sync::mpsc::channel::<(usize, usize)>();

        std::thread::spawn(move || unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name = w!("FastDeskWinStreamWindow");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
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
            let ctx = Box::into_raw(Box::new(WindowCtx {
                shared: shared_wnd,
                decoder: Arc::clone(&dec_clone),
                orb_hwnd: HWND(orb_addr as *mut c_void),
                orb_height: TOPBAR_HEIGHT,
                saved_placement: WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                },
                started_at: Instant::now(),
                was_fullscreen: false,
                hover_topbar: false,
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

            let _ = SetTimer(Some(hwnd), 1, 250, None);
            if let Ok(d) = D3d11MfDecoder::new(hwnd, width as u32, height as u32) {
                if let Ok(mut g) = dec_clone.lock() {
                    *g = Some(d);
                }
            }
            let _ = tx.send((hwnd.0 as usize, ctx as usize));

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).into() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

        let (hwnd_raw, ctx_raw) = rx.recv().unwrap_or((0, 0));
        let host = Self {
            hwnd_raw,
            ctx_ptr: ctx_raw as *mut WindowCtx,
            decoder,
            audio,
        };
        if let Some(l) = launch {
            start_moonlight_session(
                l,
                shared,
                Arc::clone(&host.decoder),
                Arc::clone(&host.audio),
                true,
            );
        }
        host
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd_raw as *mut c_void)
    }

    pub fn resize_orb(&self, _expanded: bool, _w: f64, h: f64) {
        if !self.ctx_ptr.is_null() {
            unsafe {
                (*self.ctx_ptr).orb_height = (h as i32).max(TOPBAR_HEIGHT);
                let _ = PostMessageW(Some(self.hwnd()), WM_FD_LAYOUT, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn sync_window_mode(&self) {
        unsafe {
            let _ = PostMessageW(Some(self.hwnd()), WM_FD_LAYOUT, WPARAM(0), LPARAM(0));
        }
    }

    pub fn move_by(&self, dx: f64, dy: f64) {
        unsafe {
            let mut r = RECT::default();
            if GetWindowRect(self.hwnd(), &mut r).is_ok() {
                let _ = MoveWindow(
                    self.hwnd(),
                    r.left + dx as i32,
                    r.top + dy as i32,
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
        if !self.ctx_ptr.is_null() {
            unsafe {
                (*self.ctx_ptr).hover_topbar = hovered;
            }
        }
    }

    pub fn restart_moonlight(&self, chroma444: bool, launch: &LaunchSessionInfo) {
        if !self.ctx_ptr.is_null() {
            let shared = unsafe { Arc::clone(&(*self.ctx_ptr).shared) };
            start_moonlight_session(
                launch,
                shared,
                Arc::clone(&self.decoder),
                Arc::clone(&self.audio),
                chroma444,
            );
        }
    }
}

impl Drop for NativeWinHost {
    fn drop(&mut self) {
        if self.hwnd_raw != 0 {
            unsafe {
                let _ = PostMessageW(Some(self.hwnd()), WM_FD_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        stop_moonlight_sync();
    }
}

fn start_moonlight_session(
    l: &LaunchSessionInfo,
    shared: Arc<Mutex<WinSharedState>>,
    decoder: Arc<Mutex<Option<D3d11MfDecoder>>>,
    audio: Arc<Mutex<Option<WasapiOut>>>,
    chroma444: bool,
) {
    let info = l.clone();
    std::thread::spawn(move || {
        stop_moonlight_sync();
        let mut gate = ml_gate().lock().unwrap();
        let c_addr = CString::new(info.ip.as_str()).unwrap();
        let c_app = CString::new(info.app_version.as_str()).unwrap();
        let c_gfe = CString::new(info.gfe_version.as_str()).unwrap();
        let c_rtsp = CString::new(info.rtsp_session_url.as_str()).unwrap();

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
            rikey: info.rikey,
            rikey_id: info.rikey_id,
        };

        let pipe = Box::into_raw(Box::new(StreamPipelineCtx {
            shared,
            decoder,
            audio,
            frame_cnt: 0,
            win_start: Instant::now(),
            bytes_acc: 0,
        }));
        let cbs = FastDeskWinMlCallbacks {
            ctx: pipe as *mut c_void,
            on_setup: cb_setup,
            on_video: cb_video,
            on_audio_init: cb_audio_init,
            on_audio_pcm: cb_audio_pcm,
            on_state: cb_state,
        };

        let rc = unsafe { fd_win_ml_start(&params, &cbs) };
        *gate = rc == 0;
        if rc != 0 {
            ML_CONNECTED.store(false, Ordering::SeqCst);
        }
    });
}

fn read_modifiers() -> Modifiers {
    unsafe {
        Modifiers {
            shift: (GetKeyState(0x10) as u16 & 0x8000) != 0,
            ctrl: (GetKeyState(0x11) as u16 & 0x8000) != 0,
            alt_or_opt: (GetKeyState(0x12) as u16 & 0x8000) != 0,
            meta_or_cmd: (GetKeyState(0x5B) as u16 & 0x8000) != 0,
        }
    }
}

unsafe fn smooth_animate_rect(hwnd: HWND, from: RECT, to: RECT, topmost: bool) {
    let steps = 9;
    let z = Some(if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST });
    for i in 1..=steps {
        let t = (i as f64) / (steps as f64);
        let ease = 1.0 - (1.0 - t).powi(3);
        let x = (from.left as f64 + (to.left - from.left) as f64 * ease).round() as i32;
        let y = (from.top as f64 + (to.top - from.top) as f64 * ease).round() as i32;
        let w = ((from.right - from.left) as f64
            + ((to.right - to.left) - (from.right - from.left)) as f64 * ease)
            .round() as i32;
        let h = ((from.bottom - from.top) as f64
            + ((to.bottom - to.top) - (from.bottom - from.top)) as f64 * ease)
            .round() as i32;
        let _ = SetWindowPos(hwnd, z, x, y, w.max(200), h.max(150), SWP_NOACTIVATE);
        std::thread::sleep(std::time::Duration::from_millis(14));
    }
}

unsafe fn smooth_fade_and_destroy(hwnd: HWND) {
    let mut r = RECT::default();
    let has_rect = GetWindowRect(hwnd, &mut r).is_ok();
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | (WS_EX_LAYERED.0 as isize));
    for step in 1..=7 {
        let t = (step as f64) / 7.0;
        let alpha = ((1.0 - t) * 255.0).round().clamp(0.0, 255.0) as u8;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        if has_rect && step == 4 {
            let w = r.right - r.left;
            let h = r.bottom - r.top;
            let dx = (w as f64 * 0.01) as i32;
            let dy = (h as f64 * 0.01) as i32;
            let _ = MoveWindow(hwnd, r.left + dx, r.top + dy, w - dx * 2, h - dy * 2, false);
        }
        std::thread::sleep(std::time::Duration::from_millis(14));
    }
    let _ = DestroyWindow(hwnd);
}

unsafe fn layout_orb(hwnd: HWND, ctx: &mut WindowCtx) {
    let (fs, top, scale_mode) = {
        let Ok(g) = ctx.shared.lock() else { return };
        (
            g.is_fullscreen,
            g.always_on_top || g.mini_mode,
            g.scale_mode,
        )
    };

    if fs != ctx.was_fullscreen {
        ctx.was_fullscreen = fs;
        if !ctx.orb_hwnd.0.is_null() {
            let _ = ShowWindow(ctx.orb_hwnd, SW_HIDE);
        }
        if fs {
            let _ = GetWindowPlacement(hwnd, &mut ctx.saved_placement);
            let mut from_r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut from_r);
            let (sw, sh) = primary_screen_pixels();
            let to_r = RECT {
                left: 0,
                top: 0,
                right: sw as i32,
                bottom: sh as i32,
            };
            let _ = SetWindowLongPtrW(
                hwnd,
                GWL_STYLE,
                WS_POPUP.0 as isize | WS_VISIBLE.0 as isize,
            );
            smooth_animate_rect(hwnd, from_r, to_r, true);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                sw as i32,
                sh as i32,
                SWP_FRAMECHANGED,
            );
        } else {
            let mut from_r = RECT::default();
            let _ = GetWindowRect(hwnd, &mut from_r);
            let to_r = ctx.saved_placement.rcNormalPosition;
            if to_r.right - to_r.left > 100 {
                smooth_animate_rect(hwnd, from_r, to_r, top);
            }
            let _ = SetWindowLongPtrW(
                hwnd,
                GWL_STYLE,
                WS_OVERLAPPEDWINDOW.0 as isize | WS_VISIBLE.0 as isize,
            );
            let _ = SetWindowPlacement(hwnd, &ctx.saved_placement);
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
    } else if !fs {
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

    let mut cr = RECT::default();
    let _ = GetClientRect(hwnd, &mut cr);
    let cw = (cr.right - cr.left).max(64) as u32;
    let ch = (cr.bottom - cr.top).max(64) as u32;
    if let Ok(mut dguard) = ctx.decoder.lock() {
        if let Some(ref mut dec) = *dguard {
            dec.resize(cw, ch, scale_mode);
        }
    }

    if !ctx.orb_hwnd.0.is_null() {
        let mut pt = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(hwnd, &mut pt);
        let w = (cr.right - cr.left).max(400);
        let _ = MoveWindow(ctx.orb_hwnd, pt.x, pt.y, w, ctx.orb_height, true);
        let _ = ShowWindow(ctx.orb_hwnd, SW_SHOW);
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
    let ctx = &mut *ptr;

    match msg {
        WM_SIZE | WM_MOVE | WM_FD_LAYOUT => {
            layout_orb(hwnd, ctx);
            LRESULT(0)
        }
        WM_FD_CLOSE => {
            if !ctx.orb_hwnd.0.is_null() {
                let _ = ShowWindow(ctx.orb_hwnd, SW_HIDE);
            }
            smooth_fade_and_destroy(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            if let Ok(mut g) = ctx.shared.lock() {
                g.active = false;
                g.closed = true;
            }
            if !ctx.orb_hwnd.0.is_null() {
                let _ = ShowWindow(ctx.orb_hwnd, SW_HIDE);
            }
            smooth_fade_and_destroy(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            stop_moonlight_sync();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let cw = (cr.right - cr.left).max(1);
            let ch = (cr.bottom - cr.top).max(1);
            let (rw, rh, ro) = ctx
                .shared
                .lock()
                .map(|mut g| {
                    g.mouse_inside = true;
                    g.mouse_norm_x = (x as f64 / cw as f64).clamp(0.0, 1.0);
                    g.mouse_norm_y = (y as f64 / ch as f64).clamp(0.0, 1.0);
                    (g.video_w.max(1) as i16, g.video_h.max(1) as i16, g.read_only)
                })
                .unwrap_or((1920, 1080, false));
            if !ro && ML_CONNECTED.load(Ordering::Relaxed) {
                let vr = compute_video_rect(cw, ch - TOPBAR_HEIGHT, rw as u32, rh as u32, 0);
                let vx =
                    (((x - vr.x) as f64 / vr.width.max(1) as f64).clamp(0.0, 1.0) * rw as f64)
                        as i16;
                let vy = (((y - TOPBAR_HEIGHT - vr.y) as f64 / vr.height.max(1) as f64)
                    .clamp(0.0, 1.0)
                    * rh as f64) as i16;
                LiSendMousePositionEvent(vx, vy, rw, rh);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
        | WM_MBUTTONUP => {
            let _ = SetForegroundWindow(hwnd);
            let ro = ctx.shared.lock().map(|g| g.read_only).unwrap_or(false);
            if !ro && ML_CONNECTED.load(Ordering::Relaxed) {
                let (action, btn) = match msg {
                    WM_LBUTTONDOWN => (0x07, 0x01),
                    WM_LBUTTONUP => (0x08, 0x01),
                    WM_RBUTTONDOWN => (0x07, 0x03),
                    WM_RBUTTONUP => (0x08, 0x03),
                    WM_MBUTTONDOWN => (0x07, 0x02),
                    _ => (0x08, 0x02),
                };
                LiSendMouseButtonEvent(action, btn);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            if ML_CONNECTED.load(Ordering::Relaxed) {
                LiSendHighResScrollEvent(delta);
            }
            LRESULT(0)
        }
        WM_MOUSEHWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            if ML_CONNECTED.load(Ordering::Relaxed) {
                LiSendHighResHScrollEvent(delta);
            }
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => {
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let vk = (wparam.0 & 0xFFFF) as u16;
            let mods = read_modifiers();
            if let Ok(mut g) = ctx.shared.lock() {
                if !g.read_only {
                    let (mapped, note) = map_win_key(vk, g.host_os, g.keymap_mode, mods);
                    if let Some(n) = note {
                        if is_down {
                            g.last_shortcut = n;
                        }
                    }
                    if mapped.forward && ML_CONNECTED.load(Ordering::Relaxed) {
                        LiSendKeyboardEvent(
                            mapped.vk_code as c_short,
                            if is_down { 0x03 } else { 0x04 },
                            mapped.modifiers as c_uchar as c_char,
                        );
                    }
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
