use fastdesk_input_map::{KeyAction, Modifiers, ShortcutMapper};
use fastdesk_proto::{KeymapMode, MouseMode, OsKind, StreamTelemetry};
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::{Arc, Mutex};

#[repr(C)]
#[derive(Default)]
struct FastDeskMacStats {
    active: bool,
    measured_fps: f64,
    frame_time_ms: f64,
    width: u32,
    height: u32,
    mouse_inside: bool,
    mouse_norm_x: f64,
    mouse_norm_y: f64,
    elapsed_secs: u64,
}

#[cfg(target_os = "macos")]
extern "C" {
    fn fastdesk_mac_open_stream(
        title: *const c_char,
        width: f64,
        height: f64,
        orb_ns_window: *mut c_void,
        key_cb: extern "C" fn(*mut c_void, *const c_char, bool, bool, bool, bool),
        closed_cb: extern "C" fn(*mut c_void),
        cb_ctx: *mut c_void,
    ) -> *mut c_void;
    fn fastdesk_mac_resize_orb(handle: *mut c_void, expanded: bool, width: f64, height: f64);
    fn fastdesk_mac_toggle_fullscreen(handle: *mut c_void);
    fn fastdesk_mac_move_stream_by(handle: *mut c_void, dx: f64, dy: f64);
    fn fastdesk_mac_set_visual_flags(
        handle: *mut c_void,
        privacy: bool,
        chroma444: bool,
        show_hud: bool,
    );
    fn fastdesk_mac_get_stats(handle: *mut c_void, out: *mut FastDeskMacStats);
    fn fastdesk_mac_close_stream(
        handle: *mut c_void,
        release_cb: extern "C" fn(*mut c_void),
        cb_ctx: *mut c_void,
    );
}

struct SharedCallbackState {
    host_name: String,
    host_os: OsKind,
    keymap_mode: KeymapMode,
    mouse_mode: MouseMode,
    privacy_screen: bool,
    virtual_display: bool,
    chroma444: bool,
    show_hud: bool,
    last_shortcut: String,
    closed: bool,
}

extern "C" fn on_native_key(
    ctx: *mut c_void,
    key: *const c_char,
    shift: bool,
    ctrl: bool,
    opt: bool,
    cmd: bool,
) {
    if ctx.is_null() || key.is_null() {
        return;
    }
    let state = unsafe { &*(ctx as *const Mutex<SharedCallbackState>) };
    let key_str = unsafe { CStr::from_ptr(key) }.to_string_lossy();
    if let Ok(mut guard) = state.lock() {
        let mapper = ShortcutMapper::new(OsKind::MacOS, guard.host_os, guard.keymap_mode);
        let mods = Modifiers {
            shift,
            ctrl,
            alt_or_opt: opt,
            meta_or_cmd: cmd,
        };
        guard.last_shortcut = match mapper.map_key(&key_str, mods) {
            KeyAction::LocalGuard { reason } => format!("[本地保护] {reason}"),
            KeyAction::Forward { label, .. } => format!("[远端转发] {label}"),
        };
    }
}

extern "C" fn on_native_closed(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let state = unsafe { &*(ctx as *const Mutex<SharedCallbackState>) };
    if let Ok(mut guard) = state.lock() {
        guard.closed = true;
    }
}

extern "C" fn release_cb_state(ctx: *mut c_void) {
    if !ctx.is_null() {
        unsafe {
            let _ = Arc::from_raw(ctx as *const Mutex<SharedCallbackState>);
        }
    }
}

pub struct MacStreamHandle {
    raw: *mut c_void,
    cb_state: Arc<Mutex<SharedCallbackState>>,
    cb_state_ptr: *const Mutex<SharedCallbackState>,
}

unsafe impl Send for MacStreamHandle {}
unsafe impl Sync for MacStreamHandle {}

impl MacStreamHandle {
    #[cfg(target_os = "macos")]
    pub fn open(
        title: &str,
        host_name: String,
        host_os: OsKind,
        width: f64,
        height: f64,
        orb_ns_window: *mut c_void,
        keymap_mode: KeymapMode,
        mouse_mode: MouseMode,
        privacy_screen: bool,
        virtual_display: bool,
        chroma444: bool,
    ) -> Self {
        let cb_state = Arc::new(Mutex::new(SharedCallbackState {
            host_name,
            host_os,
            keymap_mode,
            mouse_mode,
            privacy_screen,
            virtual_display,
            chroma444,
            show_hud: true,
            last_shortcut: String::new(),
            closed: false,
        }));
        let cb_state_ptr = Arc::into_raw(Arc::clone(&cb_state));
        let c_title = CString::new(title).unwrap_or_else(|_| CString::new("FastDesk").unwrap());
        let raw = unsafe {
            fastdesk_mac_open_stream(
                c_title.as_ptr(),
                width,
                height,
                orb_ns_window,
                on_native_key,
                on_native_closed,
                cb_state_ptr as *mut c_void,
            )
        };
        unsafe { fastdesk_mac_set_visual_flags(raw, privacy_screen, chroma444, true) };
        Self {
            raw,
            cb_state,
            cb_state_ptr,
        }
    }

    pub fn resize_orb(&self, expanded: bool, width: f64, height: f64) {
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_resize_orb(self.raw, expanded, width, height);
        }
    }

    pub fn toggle_fullscreen(&self) {
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_toggle_fullscreen(self.raw);
        }
    }

    pub fn move_stream_by(&self, dx: f64, dy: f64) {
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_move_stream_by(self.raw, dx, dy);
        }
    }

    pub fn update_options(
        &self,
        keymap_mode: KeymapMode,
        mouse_mode: MouseMode,
        privacy_screen: bool,
        virtual_display: bool,
        chroma444: bool,
        show_hud: bool,
    ) {
        if let Ok(mut g) = self.cb_state.lock() {
            g.keymap_mode = keymap_mode;
            g.mouse_mode = mouse_mode;
            g.privacy_screen = privacy_screen;
            g.virtual_display = virtual_display;
            g.chroma444 = chroma444;
            g.show_hud = show_hud;
        }
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_set_visual_flags(self.raw, privacy_screen, chroma444, show_hud);
        }
    }

    pub fn telemetry(&self) -> StreamTelemetry {
        let mut stats = FastDeskMacStats::default();
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_get_stats(self.raw, &mut stats);
        }
        let g = self.cb_state.lock().unwrap();
        StreamTelemetry {
            active: stats.active && !g.closed,
            host_name: g.host_name.clone(),
            measured_fps: (stats.measured_fps * 10.0).round() / 10.0,
            frame_time_ms: (stats.frame_time_ms * 100.0).round() / 100.0,
            width: stats.width,
            height: stats.height,
            chroma: if g.chroma444 {
                "HEVC 10-bit 4:4:4".into()
            } else {
                "HEVC 4:2:0".into()
            },
            mouse_inside: stats.mouse_inside,
            mouse_norm_x: (stats.mouse_norm_x * 1000.0).round() / 1000.0,
            mouse_norm_y: (stats.mouse_norm_y * 1000.0).round() / 1000.0,
            elapsed_secs: stats.elapsed_secs,
            show_hud: g.show_hud,
            last_shortcut: g.last_shortcut.clone(),
            mouse_mode: format!("{:?}", g.mouse_mode),
            keymap_mode: format!("{:?}", g.keymap_mode),
            privacy_screen: g.privacy_screen,
            virtual_display: g.virtual_display,
        }
    }
}

impl Drop for MacStreamHandle {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        if !self.raw.is_null() {
            let raw = self.raw;
            let ptr = self.cb_state_ptr as *mut c_void;
            self.raw = std::ptr::null_mut();
            self.cb_state_ptr = std::ptr::null();
            unsafe {
                fastdesk_mac_close_stream(raw, release_cb_state, ptr);
            }
            return;
        }
        if !self.cb_state_ptr.is_null() {
            unsafe {
                let _ = Arc::from_raw(self.cb_state_ptr);
            }
            self.cb_state_ptr = std::ptr::null();
        }
    }
}
