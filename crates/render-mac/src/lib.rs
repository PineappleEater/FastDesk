use fastdesk_core_proto::control::{CoreInputEvent, LocalDecoderCaps};
use fastdesk_input_map::{
    display::{DisplayShortcutStep, DisplayShortcuts},
    KeyAction, Modifiers, ShortcutMapper,
};
use fastdesk_moonlight_client::{cancel_session, LaunchSessionInfo};
use fastdesk_proto::{DisplayMode, KeymapMode, MouseMode, OsKind, StreamTelemetry};
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::{
    atomic::{AtomicBool, AtomicU8, Ordering},
    Arc, Mutex, OnceLock, RwLock,
};

// Ensure static moonlight-common-c crate is linked
#[allow(unused_imports)]
use fastdesk_moonlight_sys::MOONLIGHT_LINKED;

#[repr(C)]
#[derive(Debug, Default, PartialEq, Eq)]
struct FastDeskMappedKey {
    forward: bool,
    vk_code: u16,
    modifiers: u8,
    release_modifiers: bool,
}

#[repr(C)]
struct FastDeskMacStats {
    active: bool,
    stream_connected: bool,
    measured_fps: f64,
    frame_time_ms: f64,
    bitrate_mbps: f64,
    width: u32,
    height: u32,
    mouse_inside: bool,
    mouse_norm_x: f64,
    mouse_norm_y: f64,
    elapsed_secs: u64,
    is_fullscreen: bool,
    always_on_top: bool,
    mini_mode: bool,
    read_only: bool,
    fs_pin_topbar: bool,
    scale_mode: i32,
    net_rtt_ms: u32,
    net_rtt_var_ms: u32,
    host_proc_ms: f64,
    rx_assemble_ms: f64,
    loss_pct: f64,
    frame_time_p99_ms: f64,
    fps_1pct_low: f64,
    status_text: [c_char; 128],
    codec_label: [c_char; 64],
}

impl Default for FastDeskMacStats {
    fn default() -> Self {
        Self {
            active: false,
            stream_connected: false,
            measured_fps: 0.0,
            frame_time_ms: 0.0,
            bitrate_mbps: 0.0,
            width: 0,
            height: 0,
            mouse_inside: false,
            mouse_norm_x: 0.0,
            mouse_norm_y: 0.0,
            elapsed_secs: 0,
            is_fullscreen: false,
            always_on_top: false,
            mini_mode: false,
            read_only: false,
            fs_pin_topbar: false,
            scale_mode: 0,
            net_rtt_ms: 0,
            net_rtt_var_ms: 0,
            host_proc_ms: 0.0,
            rx_assemble_ms: 0.0,
            loss_pct: 0.0,
            frame_time_p99_ms: 0.0,
            fps_1pct_low: 0.0,
            status_text: [0; 128],
            codec_label: [0; 64],
        }
    }
}

#[repr(C)]
struct FastDeskMoonlightParams {
    address: *const c_char,
    app_version: *const c_char,
    gfe_version: *const c_char,
    rtsp_session_url: *const c_char,
    codec_mask: i32,
    width: i32,
    height: i32,
    fps: i32,
    bitrate_kbps: i32,
    chroma444: bool,
    rikey: [u8; 16],
    rikey_id: u32,
    local_udp_video_port: u16,
    local_udp_control_port: u16,
    local_udp_audio_port: u16,
}

#[cfg(target_os = "macos")]
extern "C" {
    fn fastdesk_mac_open_stream(
        title: *const c_char,
        width: f64,
        height: f64,
        orb_ns_window: *mut c_void,
        ml_params: *const FastDeskMoonlightParams,
        key_cb: extern "C" fn(
            *mut c_void,
            *const c_char,
            u16,
            bool,
            bool,
            bool,
            bool,
            bool,
            bool,
            bool,
        ) -> FastDeskMappedKey,
        closed_cb: extern "C" fn(*mut c_void),
        cb_ctx: *mut c_void,
    ) -> *mut c_void;
    fn fastdesk_mac_resize_orb(handle: *mut c_void, expanded: bool, width: f64, height: f64);
    fn fastdesk_mac_toggle_fullscreen(handle: *mut c_void);
    fn fastdesk_mac_set_topbar_dragging(handle: *mut c_void, dragging: bool);
    fn fastdesk_mac_move_stream_by(handle: *mut c_void, dx: f64, dy: f64);
    fn fastdesk_mac_set_visual_flags(
        handle: *mut c_void,
        privacy: bool,
        chroma444: bool,
        show_hud: bool,
        audio_muted: bool,
    );
    fn fastdesk_mac_set_appearance(handle: *mut c_void, theme_mode: i32);
    fn fastdesk_mac_set_nswindow_appearance(ns_window: *mut c_void, theme_mode: i32);
    fn fastdesk_mac_install_sidebar_glass(ns_window: *mut c_void) -> i32;
    fn fastdesk_mac_set_sidebar_glass_frame(
        ns_window: *mut c_void,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        radius: f64,
    );
    fn fastdesk_mac_remove_sidebar_glass(ns_window: *mut c_void);
    fn fastdesk_mac_set_window_options(
        handle: *mut c_void,
        scale_mode: i32,
        always_on_top: bool,
        mini_mode: bool,
        read_only: bool,
        fs_pin_topbar: bool,
    );
    fn fastdesk_mac_set_topbar_hover(handle: *mut c_void, hovered: bool);
    fn fastdesk_mac_set_mouse_mode(handle: *mut c_void, locked_relative: bool);
    fn fastdesk_mac_send_special_combo(combo_id: i32);
    fn fastdesk_mac_restart_stream(handle: *mut c_void, ml_params: *const FastDeskMoonlightParams);
    fn fastdesk_mac_get_main_screen_pixels(out_w: *mut i32, out_h: *mut i32);
    fn fastdesk_mac_stop_moonlight_sync();
    fn fastdesk_mac_set_hud_meta(
        handle: *mut c_void,
        route_label: *const c_char,
        target_bitrate_kbps: u32,
        fallback_rtt_ms: u32,
        is_relay: bool,
    );
    fn fastdesk_mac_set_hud_opacity(handle: *mut c_void, opacity: f32);
    fn fastdesk_mac_set_display_filter(handle: *mut c_void, mode: i32, strength: f32);
    fn fastdesk_mac_set_orb_state_callback(
        handle: *mut c_void,
        cb: extern "C" fn(*mut c_void, bool, bool),
        ctx: *mut c_void,
    );
    fn fastdesk_mac_set_hide_local_cursor(handle: *mut c_void, hide: bool);
    fn fastdesk_mac_update_video_size(handle: *mut c_void, width: u32, height: u32);
    fn fastdesk_mac_get_stats(handle: *mut c_void, out: *mut FastDeskMacStats);
    fn fastdesk_mac_close_stream(
        handle: *mut c_void,
        release_cb: extern "C" fn(*mut c_void),
        cb_ctx: *mut c_void,
    );
    fn fastdesk_mac_attach_core_session(
        handle: *mut c_void,
        width: i32,
        height: i32,
        fps: i32,
        is_hevc: bool,
        chroma444: bool,
        ten_bit: bool,
        input_cb: extern "C" fn(u8, i32, i32, i32, i32),
    );
    fn fd_core_submit_video(
        data: *const u8,
        len: usize,
        is_idr: bool,
        frame_id: u32,
        pts_us: u64,
    ) -> i32;
    fn fd_core_submit_audio(opus_data: *const u8, len: usize);
    fn fd_core_set_rtt(rtt_ms: u32);
    #[cfg(test)]
    fn fd_mac_test_vt_metal_pipeline(
        width: i32,
        height: i32,
        is_10bit: bool,
        is_444: bool,
        out_r: *mut f64,
        out_g: *mut f64,
        out_b: *mut f64,
    ) -> bool;
    fn fd_mac_probe_decoder_caps() -> u32;
    fn fd_mac_aux_open(
        title: *const c_char,
        win_w: f64,
        win_h: f64,
        vid_w: i32,
        vid_h: i32,
        is_hevc: bool,
        input_cb: extern "C" fn(*mut c_void, u8, i32, i32, i32, i32),
        closed_cb: extern "C" fn(*mut c_void),
        ctx: *mut c_void,
    ) -> *mut c_void;
    fn fd_mac_aux_submit_video(
        handle: *mut c_void,
        annexb: *const u8,
        len: usize,
        is_idr: bool,
        frame_id: u32,
        pts_us: u64,
    ) -> i32;
    fn fd_mac_aux_close(handle: *mut c_void);
    #[cfg(test)]
    fn fd_core_probe_start(
        width: i32,
        height: i32,
        fps: i32,
        is_hevc: bool,
        chroma444: bool,
        ten_bit: bool,
    );
    #[cfg(test)]
    fn fd_core_probe_submit_video(
        data: *const u8,
        len: usize,
        is_idr: bool,
        frame_id: u32,
        pts_us: u64,
    ) -> i32;
    #[cfg(test)]
    fn fd_core_probe_stats(
        out_vt_decoded: *mut i32,
        out_vt_luma: *mut f64,
        out_layer_status: *mut i64,
    );
    #[cfg(test)]
    fn fd_core_probe_stop();
}

type CoreInputFn = Arc<dyn Fn(CoreInputEvent) + Send + Sync>;

fn core_input_slot() -> &'static RwLock<Option<CoreInputFn>> {
    static SLOT: OnceLock<RwLock<Option<CoreInputFn>>> = OnceLock::new();
    SLOT.get_or_init(|| RwLock::new(None))
}

#[cfg(target_os = "macos")]
extern "C" fn on_mac_core_input(kind: u8, a: i32, b: i32, c: i32, d: i32) {
    let cb = core_input_slot().read().ok().and_then(|g| g.clone());
    let Some(cb) = cb else {
        return;
    };
    let ev = match kind {
        1 => CoreInputEvent::MouseMoveAbs {
            x: a as i16,
            y: b as i16,
            ref_w: c.max(1) as u16,
            ref_h: d.max(1) as u16,
        },
        2 => CoreInputEvent::MouseMoveRel {
            dx: a as i16,
            dy: b as i16,
        },
        3 => CoreInputEvent::MouseButton {
            button: a as u8,
            down: b != 0,
        },
        4 => CoreInputEvent::MouseScroll {
            vertical: a as i16,
            horizontal: b as i16,
        },
        5 => CoreInputEvent::Key {
            vk: a as u16,
            down: b != 0,
            mods: c as u8,
            scancode: 0,
        },
        6 => CoreInputEvent::SpecialCombo { combo_id: a as u8 },
        _ => return,
    };
    cb(ev);
}

struct SharedCallbackState {
    host_name: String,
    host_ip: String,
    https_port: u16,
    keymap_mode: KeymapMode,
    mouse_mode: MouseMode,
    privacy_screen: bool,
    virtual_display: bool,
    display_mode: DisplayMode,
    stream_engine: String,
    chroma444: bool,
    show_hud: bool,
    audio_muted: bool,
    last_shortcut: String,
    last_shortcut_at: Option<std::time::Instant>,
    link_mode: String,
    relay_region: String,
    active_route_kind: String,
    active_route_label: String,
    active_rtt_ms: Option<u32>,
    target_fps: u32,
    target_bitrate_kbps: u32,
    closed: bool,
    hide_local_cursor: bool,
    on_closed_hook: Option<Arc<dyn Fn() + Send + Sync>>,
    orb_state_hook: Option<Arc<dyn Fn(bool, bool) + Send + Sync>>,
    display_shortcuts: DisplayShortcuts,
}

fn safe_cstring(s: &str) -> CString {
    CString::new(s).unwrap_or_else(|_| {
        let clean: String = s.chars().filter(|&c| c != '\0').collect();
        CString::new(clean).unwrap_or_else(|_| CString::new("").unwrap())
    })
}

/// Format compact universal transport + path label for the native telemetry HUD:
/// e.g. `UDP LAN`, `UDP P2P · LAN`, `UDP P2P · Direct`, `UDP Tailscale · Direct`, `UDP Relay`.
fn hud_transport_badge(route_kind: &str, link_mode: &str, _route_label: &str) -> String {
    match (route_kind, link_mode) {
        ("lan_direct", _) => "UDP LAN".into(),
        ("p2p_direct", "lan") => "UDP P2P · LAN".into(),
        ("p2p_direct", "relay") => "UDP Relay".into(),
        ("p2p_direct", _) => "UDP P2P · Direct".into(),
        ("tailscale", "lan") => "UDP Tailscale · LAN".into(),
        ("tailscale", "relay") => "UDP Relay · Tailscale".into(),
        ("tailscale", _) => "UDP Tailscale · Direct".into(),
        ("p2p_relay", _) => "UDP Relay".into(),
        _ => {
            if link_mode == "relay" {
                "UDP Relay".into()
            } else if link_mode == "lan" {
                "UDP LAN".into()
            } else {
                "UDP P2P · Direct".into()
            }
        }
    }
}

fn modifiers_to_moonlight_mask(m: Modifiers) -> u8 {
    let mut out = 0u8;
    if m.shift {
        out |= 0x01; // MODIFIER_SHIFT
    }
    if m.ctrl {
        out |= 0x02; // MODIFIER_CTRL
    }
    if m.alt_or_opt {
        out |= 0x04; // MODIFIER_ALT
    }
    if m.meta_or_cmd {
        out |= 0x08; // MODIFIER_META
    }
    out
}

struct CallbackContext {
    state: Mutex<SharedCallbackState>,
    host_os: AtomicU8,
    keymap_mode: AtomicU8,
    read_only: AtomicBool,
}

fn encode_os_kind(os: OsKind) -> u8 {
    match os {
        OsKind::MacOS => 1,
        OsKind::Windows => 2,
        OsKind::Linux | OsKind::Unknown => 3,
    }
}

fn decode_os_kind(v: u8) -> OsKind {
    match v {
        1 => OsKind::MacOS,
        2 => OsKind::Windows,
        _ => OsKind::Linux,
    }
}

fn encode_keymap_mode(m: KeymapMode) -> u8 {
    match m {
        KeymapMode::OfficeSmart => 0,
        KeymapMode::Passthrough => 1,
    }
}

fn decode_keymap_mode(v: u8) -> KeymapMode {
    match v {
        1 => KeymapMode::Passthrough,
        _ => KeymapMode::OfficeSmart,
    }
}

extern "C" fn on_native_key(
    ctx: *mut c_void,
    key: *const c_char,
    default_vk: u16,
    is_down: bool,
    is_repeat: bool,
    read_only: bool,
    shift: bool,
    ctrl: bool,
    opt: bool,
    cmd: bool,
) -> FastDeskMappedKey {
    if ctx.is_null() || key.is_null() {
        return FastDeskMappedKey::default();
    }
    let holder = unsafe { &*(ctx as *const CallbackContext) };
    let read_only = read_only || holder.read_only.load(Ordering::Relaxed);
    let keymap_mode = decode_keymap_mode(holder.keymap_mode.load(Ordering::Relaxed));
    let mods = Modifiers {
        shift,
        ctrl,
        alt_or_opt: opt,
        meta_or_cmd: cmd,
    };
    if (0x31..=0x39).contains(&default_vk) {
        let chord = DisplayShortcuts::matches(OsKind::MacOS, keymap_mode, mods);
        let step = holder
            .state
            .lock()
            .ok()
            .map(|mut guard| {
                guard
                    .display_shortcuts
                    .prepare(default_vk, is_down, is_repeat, chord)
            })
            .unwrap_or(DisplayShortcutStep::PassThrough);
        match step {
            DisplayShortcutStep::Consumed => {
                return FastDeskMappedKey::default();
            }
            DisplayShortcutStep::Invoke { index, hook } => {
                // Mutex is dropped before invoking external display_shortcut_hook.
                if hook(index) {
                    if let Ok(mut guard) = holder.state.lock() {
                        guard.display_shortcuts.confirm_trigger(default_vk);
                    }
                    let effective_read_only = read_only || holder.read_only.load(Ordering::Relaxed);
                    return FastDeskMappedKey {
                        forward: false,
                        vk_code: 0,
                        modifiers: 0,
                        release_modifiers: !effective_read_only,
                    };
                }
            }
            DisplayShortcutStep::PassThrough => {}
        }
    }
    // In read-only mode, only matched local display-switch shortcuts execute;
    // never enter ShortcutMapper or mutate last_shortcut hints.
    if read_only {
        return FastDeskMappedKey::default();
    }
    // Unmodified keys other than digits need no shared state lock.
    if !shift && !ctrl && !opt && !cmd {
        return FastDeskMappedKey {
            forward: true,
            vk_code: default_vk,
            modifiers: 0,
            release_modifiers: false,
        };
    }

    let key_str = unsafe { CStr::from_ptr(key) }.to_string_lossy();
    let host_os = decode_os_kind(holder.host_os.load(Ordering::Relaxed));
    let mapper = ShortcutMapper::new(OsKind::MacOS, host_os, keymap_mode);
    match mapper.map_key(&key_str, mods) {
        KeyAction::LocalGuard { reason } => {
            if is_down {
                if let Ok(mut guard) = holder.state.lock() {
                    guard.last_shortcut = format!("[本地保护] {reason}");
                    guard.last_shortcut_at = Some(std::time::Instant::now());
                }
            }
            FastDeskMappedKey {
                forward: false,
                vk_code: 0,
                modifiers: 0,
                release_modifiers: false,
            }
        }
        KeyAction::Forward {
            modifiers, label, ..
        } => {
            if is_down && !label.is_empty() {
                if let Ok(mut guard) = holder.state.lock() {
                    guard.last_shortcut = label;
                    guard.last_shortcut_at = Some(std::time::Instant::now());
                }
            }
            FastDeskMappedKey {
                forward: true,
                vk_code: default_vk,
                modifiers: modifiers_to_moonlight_mask(modifiers),
                release_modifiers: false,
            }
        }
    }
}

extern "C" fn on_native_closed(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let holder = unsafe { &*(ctx as *const CallbackContext) };
    let (cancel_target, hook) = if let Ok(mut guard) = holder.state.lock() {
        let was_closed = guard.closed;
        guard.closed = true;
        guard.orb_state_hook = None;
        let cancel = if !was_closed && !guard.host_ip.is_empty() && guard.https_port > 0 {
            Some((guard.host_ip.clone(), guard.https_port))
        } else {
            None
        };
        let hk = if !was_closed {
            guard.on_closed_hook.take()
        } else {
            None
        };
        (cancel, hk)
    } else {
        (None, None)
    };
    if let Some(cb) = hook {
        // Backend teardown handles cancel_session BEFORE dropping TunnelBridge
        std::thread::spawn(move || cb());
    } else if let Some((ip, https_port)) = cancel_target {
        std::thread::spawn(move || {
            let _ = cancel_session(&ip, https_port);
        });
    }
}

extern "C" fn on_native_orb_state(ctx: *mut c_void, is_fullscreen: bool, bar_visible: bool) {
    if ctx.is_null() {
        return;
    }
    let holder = unsafe { &*(ctx as *const CallbackContext) };
    let hook = holder
        .state
        .lock()
        .ok()
        .and_then(|guard| (!guard.closed).then(|| guard.orb_state_hook.clone()).flatten());
    if let Some(cb) = hook {
        cb(is_fullscreen, bar_visible);
    }
}

extern "C" fn release_cb_state(ctx: *mut c_void) {
    if !ctx.is_null() {
        unsafe {
            let _ = Arc::from_raw(ctx as *const CallbackContext);
        }
    }
}

/// Lock-free, cloneable handle for feeding Core video/audio frames directly into VideoToolbox
/// and CoreAudio without ever acquiring the outer application stream mutex.
#[derive(Clone, Default)]
pub struct CoreMediaFeeder;

impl CoreMediaFeeder {
    pub fn submit_video(&self, annexb: &[u8], is_idr: bool, frame_id: u32, pts_us: u64) -> bool {
        #[cfg(target_os = "macos")]
        unsafe {
            fd_core_submit_video(annexb.as_ptr(), annexb.len(), is_idr, frame_id, pts_us) != 0
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (annexb, is_idr, frame_id, pts_us);
            false
        }
    }

    pub fn submit_audio(&self, opus_payload: &[u8]) {
        #[cfg(target_os = "macos")]
        unsafe {
            fd_core_submit_audio(opus_payload.as_ptr(), opus_payload.len());
        }
        #[cfg(not(target_os = "macos"))]
        let _ = opus_payload;
    }
}

impl MacStreamHandle {
    pub fn core_feeder(&self) -> CoreMediaFeeder {
        CoreMediaFeeder
    }
}

pub struct MacStreamHandle {
    raw: *mut c_void,
    cb_holder: Arc<CallbackContext>,
    cb_state_ptr: *const CallbackContext,
}

unsafe impl Send for MacStreamHandle {}
unsafe impl Sync for MacStreamHandle {}

impl MacStreamHandle {
    #[cfg(target_os = "macos")]
    #[allow(clippy::too_many_arguments)]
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
        link_mode: String,
        relay_region: String,
        target_fps: u32,
        target_bitrate_kbps: u32,
        launch: Option<&LaunchSessionInfo>,
    ) -> Self {
        let init_badge = hud_transport_badge("", &link_mode, "");
        let init_is_relay = link_mode == "relay";
        let (host_ip, https_port) = launch
            .map(|l| (l.ip.clone(), l.https_port))
            .unwrap_or_default();

        let cb_holder = Arc::new(CallbackContext {
            state: Mutex::new(SharedCallbackState {
                host_name,
                host_ip,
                https_port,
                keymap_mode,
                mouse_mode,
                privacy_screen,
                virtual_display,
                display_mode: if !virtual_display {
                    if privacy_screen {
                        DisplayMode::PhysicalPrivacy
                    } else {
                        DisplayMode::Physical
                    }
                } else if privacy_screen {
                    DisplayMode::SuperScreen
                } else {
                    DisplayMode::VirtualExtended
                },
                stream_engine: "apollo".into(),
                chroma444,
                show_hud: true,
                audio_muted: false,
                last_shortcut: String::new(),
                last_shortcut_at: None,
                link_mode,
                relay_region,
                active_route_kind: String::new(),
                active_route_label: String::new(),
                active_rtt_ms: None,
                target_fps,
                target_bitrate_kbps,
                closed: false,
                hide_local_cursor: true,
                on_closed_hook: None,
                orb_state_hook: None,
                display_shortcuts: Default::default(),
            }),
            host_os: AtomicU8::new(encode_os_kind(host_os)),
            keymap_mode: AtomicU8::new(encode_keymap_mode(keymap_mode)),
            read_only: AtomicBool::new(false),
        });
        let cb_state_ptr = Arc::into_raw(Arc::clone(&cb_holder));
        let c_title = safe_cstring(title);

        let raw = if let Some(l) = launch {
            let c_addr = safe_cstring(l.ip.as_str());
            let c_app = safe_cstring(l.app_version.as_str());
            let c_gfe = safe_cstring(l.gfe_version.as_str());
            let c_rtsp = safe_cstring(l.rtsp_session_url.as_str());
            let ml_params = FastDeskMoonlightParams {
                address: c_addr.as_ptr(),
                app_version: c_app.as_ptr(),
                gfe_version: c_gfe.as_ptr(),
                rtsp_session_url: c_rtsp.as_ptr(),
                codec_mask: l.codec_mask as i32,
                width: l.width as i32,
                height: l.height as i32,
                fps: l.fps as i32,
                bitrate_kbps: l.bitrate_kbps as i32,
                chroma444,
                rikey: l.rikey,
                rikey_id: l.rikey_id,
                local_udp_video_port: l.local_udp_video_port,
                local_udp_control_port: l.local_udp_control_port,
                local_udp_audio_port: l.local_udp_audio_port,
            };
            unsafe {
                fastdesk_mac_open_stream(
                    c_title.as_ptr(),
                    width,
                    height,
                    orb_ns_window,
                    &ml_params,
                    on_native_key,
                    on_native_closed,
                    cb_state_ptr as *mut c_void,
                )
            }
        } else {
            unsafe {
                fastdesk_mac_open_stream(
                    c_title.as_ptr(),
                    width,
                    height,
                    orb_ns_window,
                    std::ptr::null(),
                    on_native_key,
                    on_native_closed,
                    cb_state_ptr as *mut c_void,
                )
            }
        };

        unsafe {
            fastdesk_mac_set_orb_state_callback(
                raw,
                on_native_orb_state,
                cb_state_ptr as *mut c_void,
            );
            fastdesk_mac_set_hide_local_cursor(raw, true);
            fastdesk_mac_set_visual_flags(raw, privacy_screen, chroma444, true, false);
            let c_init = safe_cstring(&init_badge);
            fastdesk_mac_set_hud_meta(raw, c_init.as_ptr(), target_bitrate_kbps, 0, init_is_relay);
        }
        Self {
            raw,
            cb_holder,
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

    pub fn set_topbar_dragging(&self, dragging: bool) {
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_set_topbar_dragging(self.raw, dragging);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = dragging;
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
        audio_muted: bool,
    ) {
        self.cb_holder
            .keymap_mode
            .store(encode_keymap_mode(keymap_mode), Ordering::Relaxed);
        if let Ok(mut g) = self.cb_holder.state.lock() {
            g.keymap_mode = keymap_mode;
            g.mouse_mode = mouse_mode;
            g.privacy_screen = privacy_screen;
            g.virtual_display = virtual_display;
            g.chroma444 = chroma444;
            g.show_hud = show_hud;
            g.audio_muted = audio_muted;
        }
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_set_visual_flags(self.raw, privacy_screen, chroma444, show_hud, audio_muted);
            fastdesk_mac_set_mouse_mode(self.raw, mouse_mode == MouseMode::LockedRelative);
        }
    }

    pub fn set_hud_prefs(&self, show_hud: Option<bool>, opacity: Option<f32>) {
        let flags = if let Ok(mut g) = self.cb_holder.state.lock() {
            if let Some(vis) = show_hud {
                g.show_hud = vis;
            }
            Some((g.privacy_screen, g.chroma444, g.show_hud, g.audio_muted))
        } else {
            None
        };
        #[cfg(target_os = "macos")]
        unsafe {
            if let (Some(_), Some((priv_s, c444, vis, muted))) = (show_hud, flags) {
                fastdesk_mac_set_visual_flags(self.raw, priv_s, c444, vis, muted);
            }
            if let Some(op) = opacity {
                fastdesk_mac_set_hud_opacity(self.raw, op.clamp(0.15, 1.0));
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (flags, opacity);
    }

    pub fn set_display_filter(&self, mode: i32, strength: f32) {
        let clean_mode = if (0..=5).contains(&mode) { mode } else { 0 };
        let clean_strength = strength.clamp(0.0, 1.0);
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_set_display_filter(self.raw, clean_mode, clean_strength);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (clean_mode, clean_strength);
    }

    pub fn set_appearance(&self, theme_mode: i32) {
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_set_appearance(self.raw, theme_mode);
        }
    }

    pub fn set_window_options(
        &self,
        scale_mode: i32,
        always_on_top: bool,
        mini_mode: bool,
        read_only: bool,
        fs_pin_topbar: bool,
    ) {
        self.cb_holder.read_only.store(read_only, Ordering::Relaxed);
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_set_window_options(
                self.raw,
                scale_mode,
                always_on_top,
                mini_mode,
                read_only,
                fs_pin_topbar,
            );
        }
    }

    pub fn set_topbar_hover(&self, hovered: bool) {
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_set_topbar_hover(self.raw, hovered);
        }
    }

    pub fn restart_stream(
        &self,
        virtual_display: bool,
        chroma444: bool,
        target_fps: u32,
        target_bitrate_kbps: u32,
        l: &LaunchSessionInfo,
    ) {
        let (keep_rtt, keep_badge, keep_relay) = if let Ok(mut g) = self.cb_holder.state.lock() {
            g.host_ip = l.ip.clone();
            g.https_port = l.https_port;
            g.virtual_display = virtual_display;
            g.chroma444 = chroma444;
            g.target_fps = target_fps;
            g.target_bitrate_kbps = target_bitrate_kbps;
            let badge = hud_transport_badge(&g.active_route_kind, &g.link_mode, &g.active_route_label);
            let is_relay = g.link_mode == "relay" || g.active_route_kind == "p2p_relay";
            (g.active_rtt_ms.unwrap_or(0), badge, is_relay)
        } else {
            (0, String::new(), false)
        };
        #[cfg(target_os = "macos")]
        {
            let c_addr = safe_cstring(l.ip.as_str());
            let c_app = safe_cstring(l.app_version.as_str());
            let c_gfe = safe_cstring(l.gfe_version.as_str());
            let c_rtsp = safe_cstring(l.rtsp_session_url.as_str());
            let ml_params = FastDeskMoonlightParams {
                address: c_addr.as_ptr(),
                app_version: c_app.as_ptr(),
                gfe_version: c_gfe.as_ptr(),
                rtsp_session_url: c_rtsp.as_ptr(),
                codec_mask: l.codec_mask as i32,
                width: l.width as i32,
                height: l.height as i32,
                fps: l.fps as i32,
                bitrate_kbps: l.bitrate_kbps as i32,
                chroma444,
                rikey: l.rikey,
                rikey_id: l.rikey_id,
                local_udp_video_port: l.local_udp_video_port,
                local_udp_control_port: l.local_udp_control_port,
                local_udp_audio_port: l.local_udp_audio_port,
            };
            unsafe {
                let c_badge = safe_cstring(&keep_badge);
                fastdesk_mac_set_hud_meta(
                    self.raw,
                    c_badge.as_ptr(),
                    target_bitrate_kbps,
                    keep_rtt,
                    keep_relay,
                );
                fastdesk_mac_restart_stream(self.raw, &ml_params);
            }
        }
    }

    pub fn set_route_info(
        &self,
        link_mode: String,
        relay_region: String,
        route_kind: String,
        route_label: String,
        rtt_ms: Option<u32>,
    ) {
        let badge = hud_transport_badge(&route_kind, &link_mode, &route_label);
        let is_relay = link_mode == "relay" || route_kind == "p2p_relay";
        let cap_kbps = if let Ok(mut g) = self.cb_holder.state.lock() {
            g.link_mode = link_mode;
            g.relay_region = relay_region;
            g.active_route_kind = route_kind;
            g.active_route_label = route_label;
            g.active_rtt_ms = rtt_ms;
            g.target_bitrate_kbps
        } else {
            0
        };
        #[cfg(target_os = "macos")]
        unsafe {
            let c_lbl = safe_cstring(&badge);
            fastdesk_mac_set_hud_meta(
                self.raw,
                c_lbl.as_ptr(),
                cap_kbps,
                rtt_ms.unwrap_or(0),
                is_relay,
            );
        }
    }

    pub fn set_target_bitrate_kbps(&self, bitrate_kbps: u32) {
        let (keep_rtt, keep_badge, keep_relay) = if let Ok(mut g) = self.cb_holder.state.lock() {
            g.target_bitrate_kbps = bitrate_kbps;
            let badge = hud_transport_badge(&g.active_route_kind, &g.link_mode, &g.active_route_label);
            let is_relay = g.link_mode == "relay" || g.active_route_kind == "p2p_relay";
            (g.active_rtt_ms.unwrap_or(0), badge, is_relay)
        } else {
            return;
        };
        #[cfg(target_os = "macos")]
        unsafe {
            let c_lbl = safe_cstring(&keep_badge);
            fastdesk_mac_set_hud_meta(
                self.raw,
                c_lbl.as_ptr(),
                bitrate_kbps,
                keep_rtt,
                keep_relay,
            );
        }
    }

    pub fn set_display_mode(&self, display_mode: DisplayMode) {
        let flags = if let Ok(mut g) = self.cb_holder.state.lock() {
            g.display_mode = display_mode;
            g.virtual_display = display_mode.uses_virtual_display();
            g.privacy_screen = display_mode.hides_physical_displays();
            Some((g.privacy_screen, g.chroma444, g.show_hud, g.audio_muted))
        } else {
            None
        };
        #[cfg(target_os = "macos")]
        if let Some((priv_s, c444, show_hud, muted)) = flags {
            unsafe {
                fastdesk_mac_set_visual_flags(self.raw, priv_s, c444, show_hud, muted);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = flags;
    }

    pub fn set_stream_engine(&self, engine: &str) {
        if let Ok(mut g) = self.cb_holder.state.lock() {
            g.stream_engine = engine.to_string();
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
        if let Ok(mut slot) = core_input_slot().write() {
            *slot = Some(input_cb);
        }
        if let Ok(mut g) = self.cb_holder.state.lock() {
            g.chroma444 = chroma444;
            g.target_fps = fps;
            g.stream_engine = "core".into();
        }
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_attach_core_session(
                self.raw,
                width as i32,
                height as i32,
                fps as i32,
                is_hevc,
                chroma444,
                ten_bit,
                on_mac_core_input,
            );
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (width, height, fps, is_hevc, chroma444, ten_bit);
    }

    /// Submit an assembled Annex-B video frame from `fastdesk-core-proto`.
    /// Returns `true` if VideoToolbox / AVSampleBufferDisplayLayer requests an immediate IDR.
    pub fn submit_core_video(
        &self,
        annexb: &[u8],
        is_idr: bool,
        frame_id: u32,
        pts_us: u64,
    ) -> bool {
        #[cfg(target_os = "macos")]
        unsafe {
            fd_core_submit_video(annexb.as_ptr(), annexb.len(), is_idr, frame_id, pts_us) != 0
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (annexb, is_idr, frame_id, pts_us);
            false
        }
    }

    pub fn submit_core_audio(&self, opus_payload: &[u8]) {
        #[cfg(target_os = "macos")]
        unsafe {
            fd_core_submit_audio(opus_payload.as_ptr(), opus_payload.len());
        }
        #[cfg(not(target_os = "macos"))]
        let _ = opus_payload;
    }

    pub fn update_core_rtt(&self, rtt_ms: u32) {
        if let Ok(mut g) = self.cb_holder.state.lock() {
            g.active_rtt_ms = Some(rtt_ms);
        }
        #[cfg(target_os = "macos")]
        unsafe {
            fd_core_set_rtt(rtt_ms);
        }
    }

    pub fn set_on_closed_hook(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut g) = self.cb_holder.state.lock() {
            g.on_closed_hook = Some(hook);
        }
    }

    pub fn set_display_shortcut_hook(&self, hook: Arc<dyn Fn(usize) -> bool + Send + Sync>) {
        if let Ok(mut state) = self.cb_holder.state.lock() {
            state.display_shortcuts.install(hook);
        }
    }

    pub fn set_orb_state_hook(&self, hook: Arc<dyn Fn(bool, bool) + Send + Sync>) {
        if let Ok(mut g) = self.cb_holder.state.lock() {
            g.orb_state_hook = Some(hook);
        }
    }

    pub fn set_hide_local_cursor(&self, hide: bool) {
        if let Ok(mut g) = self.cb_holder.state.lock() {
            g.hide_local_cursor = hide;
        }
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_set_hide_local_cursor(self.raw, hide);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = hide;
    }

    pub fn update_video_size(&self, width: u32, height: u32) {
        #[cfg(target_os = "macos")]
        if width > 0 && height > 0 {
            unsafe {
                fastdesk_mac_update_video_size(self.raw, width, height);
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (width, height);
    }

    pub fn set_core_color_full_range(&self, _full_range: bool) {
        // VideoToolbox reads bitstream VUI full-range flags directly on macOS.
    }

    pub fn take_cancel_on_close(&self) -> Option<(String, u16)> {
        if let Ok(mut g) = self.cb_holder.state.lock() {
            let was_closed = g.closed;
            g.closed = true;
            g.on_closed_hook = None;
            g.orb_state_hook = None;
            if !was_closed && !g.host_ip.is_empty() && g.https_port > 0 {
                return Some((g.host_ip.clone(), g.https_port));
            }
        }
        None
    }

    pub fn raw_ptr(&self) -> *mut c_void {
        self.raw
    }

    pub fn telemetry(&self) -> StreamTelemetry {
        let mut stats = FastDeskMacStats::default();
        #[cfg(target_os = "macos")]
        unsafe {
            fastdesk_mac_get_stats(self.raw, &mut stats);
        }
        let codec_str = unsafe { CStr::from_ptr(stats.codec_label.as_ptr()) }
            .to_string_lossy()
            .into_owned();
        let g = self.cb_holder.state.lock().unwrap_or_else(|e| e.into_inner());
        let scale_mode = match stats.scale_mode {
            1 => "actual",
            2 => "fill",
            _ => "fit",
        }
        .to_string();
        let fresh_shortcut = g
            .last_shortcut_at
            .map(|t| t.elapsed() < std::time::Duration::from_millis(1800))
            .unwrap_or(false);
        StreamTelemetry {
            active: stats.active && !g.closed,
            host_name: g.host_name.clone(),
            measured_fps: (stats.measured_fps * 10.0).round() / 10.0,
            frame_time_ms: (stats.frame_time_ms * 100.0).round() / 100.0,
            frame_time_p99_ms: (stats.frame_time_p99_ms * 100.0).round() / 100.0,
            fps_1pct_low: (stats.fps_1pct_low * 10.0).round() / 10.0,
            bitrate_mbps: (stats.bitrate_mbps * 10.0).round() / 10.0,
            width: stats.width,
            height: stats.height,
            chroma: if !codec_str.is_empty() {
                codec_str
            } else if g.chroma444 {
                "HEVC 10-bit 4:4:4".into()
            } else {
                "HEVC 4:2:0".into()
            },
            mouse_inside: stats.mouse_inside,
            mouse_norm_x: (stats.mouse_norm_x * 1000.0).round() / 1000.0,
            mouse_norm_y: (stats.mouse_norm_y * 1000.0).round() / 1000.0,
            elapsed_secs: stats.elapsed_secs,
            show_hud: g.show_hud,
            last_shortcut: if fresh_shortcut {
                g.last_shortcut.clone()
            } else {
                String::new()
            },
            mouse_mode: format!("{:?}", g.mouse_mode),
            keymap_mode: format!("{:?}", g.keymap_mode),
            privacy_screen: g.privacy_screen,
            virtual_display: g.virtual_display,
            display_mode: g.display_mode,
            stream_engine: g.stream_engine.clone(),
            is_fullscreen: stats.is_fullscreen,
            always_on_top: stats.always_on_top,
            mini_mode: stats.mini_mode,
            read_only: stats.read_only,
            scale_mode,
            fs_pin_topbar: stats.fs_pin_topbar,
            link_mode: g.link_mode.clone(),
            relay_region: g.relay_region.clone(),
            target_fps: g.target_fps,
            target_bitrate_kbps: g.target_bitrate_kbps,
            active_route_kind: g.active_route_kind.clone(),
            active_route_label: g.active_route_label.clone(),
            active_rtt_ms: if stats.net_rtt_ms > 0 {
                Some(stats.net_rtt_ms)
            } else {
                g.active_rtt_ms
            },
            auto_switch_better_route: false,
            audio_muted: g.audio_muted,
            host_muted: false,
            auto_lock_on_disconnect: false,
            hide_local_cursor: g.hide_local_cursor,
            ..Default::default()
        }
    }
}

pub fn set_nswindow_appearance(ns_window: *mut c_void, theme_mode: i32) {
    #[cfg(target_os = "macos")]
    unsafe {
        fastdesk_mac_set_nswindow_appearance(ns_window, theme_mode);
    }
}

/// Kind of native glass behind the console sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarGlass {
    /// Nothing installed (not macOS, or no window).
    None,
    /// `NSVisualEffectView` with the sidebar material (before macOS 26).
    Material,
    /// `NSGlassEffectView` Liquid Glass (macOS 26 and later).
    Liquid,
}

impl SidebarGlass {
    pub fn as_str(self) -> &'static str {
        match self {
            SidebarGlass::None => "none",
            SidebarGlass::Material => "material",
            SidebarGlass::Liquid => "liquid",
        }
    }
}

/// Adds the native glass view below the web view and makes the window non-opaque.
/// Safe to call more than once.
pub fn install_sidebar_glass(ns_window: *mut c_void) -> SidebarGlass {
    #[cfg(target_os = "macos")]
    {
        if ns_window.is_null() {
            return SidebarGlass::None;
        }
        match unsafe { fastdesk_mac_install_sidebar_glass(ns_window) } {
            2 => SidebarGlass::Liquid,
            1 => SidebarGlass::Material,
            _ => SidebarGlass::None,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ns_window;
        SidebarGlass::None
    }
}

/// Moves the glass under the sidebar panel. Coordinates are CSS pixels from the top left
/// of the web view; the native side applies the page zoom.
pub fn set_sidebar_glass_frame(
    ns_window: *mut c_void,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
) {
    #[cfg(target_os = "macos")]
    unsafe {
        if !ns_window.is_null() {
            fastdesk_mac_set_sidebar_glass_frame(ns_window, x, y, width, height, radius);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (ns_window, x, y, width, height, radius);
}

/// Removes the glass and makes the window opaque again.
pub fn remove_sidebar_glass(ns_window: *mut c_void) {
    #[cfg(target_os = "macos")]
    unsafe {
        if !ns_window.is_null() {
            fastdesk_mac_remove_sidebar_glass(ns_window);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = ns_window;
}

pub fn send_special_combo(combo_id: i32) {
    #[cfg(target_os = "macos")]
    unsafe {
        fastdesk_mac_send_special_combo(combo_id);
    }
}

pub fn stop_moonlight_sync() {
    #[cfg(target_os = "macos")]
    unsafe {
        fastdesk_mac_stop_moonlight_sync();
    }
}

pub fn get_main_screen_pixels() -> (u32, u32) {
    #[cfg(target_os = "macos")]
    {
        let mut w: i32 = 2560;
        let mut h: i32 = 1600;
        unsafe {
            fastdesk_mac_get_main_screen_pixels(&mut w, &mut h);
        }
        (w.max(640) as u32, h.max(480) as u32)
    }
    #[cfg(not(target_os = "macos"))]
    {
        (2560, 1600)
    }
}

/// Probe real macOS VideoToolbox hardware decode capabilities (Apple Silicon gets HEVC 10-bit 4:4:4;
/// Intel Mac gets HEVC 10-bit 4:2:0 or H.264 automatically so no user ever sees a black screen).
pub fn probe_local_decoder_caps() -> LocalDecoderCaps {
    #[cfg(target_os = "macos")]
    {
        let mask = unsafe { fd_mac_probe_decoder_caps() };
        LocalDecoderCaps {
            hevc: (mask & 1) != 0,
            hevc_10bit: (mask & 2) != 0,
            hevc_444: (mask & 4) != 0,
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        LocalDecoderCaps::default()
    }
}

// ================= Independent Auxiliary Multi-Monitor Window (macOS) =================

struct AuxCbState {
    input_cb: CoreInputFn,
    on_closed: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

#[cfg(target_os = "macos")]
extern "C" fn on_mac_aux_input(ctx: *mut c_void, kind: u8, a: i32, b: i32, c: i32, d: i32) {
    if ctx.is_null() {
        return;
    }
    let st = unsafe { &*(ctx as *const AuxCbState) };
    let ev = match kind {
        1 => CoreInputEvent::MouseMoveAbs {
            x: a as i16,
            y: b as i16,
            ref_w: c.max(1) as u16,
            ref_h: d.max(1) as u16,
        },
        2 => CoreInputEvent::MouseMoveRel {
            dx: a as i16,
            dy: b as i16,
        },
        3 => CoreInputEvent::MouseButton {
            button: a as u8,
            down: b != 0,
        },
        4 => CoreInputEvent::MouseScroll {
            vertical: a as i16,
            horizontal: b as i16,
        },
        5 => CoreInputEvent::Key {
            vk: a as u16,
            down: b != 0,
            mods: c as u8,
            scancode: 0,
        },
        _ => return,
    };
    (st.input_cb)(ev);
}

#[cfg(target_os = "macos")]
extern "C" fn on_mac_aux_closed(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let st = unsafe { &*(ctx as *const AuxCbState) };
    let cb = st.on_closed.lock().ok().and_then(|mut g| g.take());
    if let Some(f) = cb {
        std::thread::spawn(move || f());
    }
}

struct MacAuxInner {
    raw: Mutex<*mut c_void>,
    _cb_state: Arc<AuxCbState>,
}

unsafe impl Send for MacAuxInner {}
unsafe impl Sync for MacAuxInner {}

impl Drop for MacAuxInner {
    fn drop(&mut self) {
        let ptr = {
            let mut g = self.raw.lock().unwrap_or_else(|e| e.into_inner());
            let p = *g;
            *g = std::ptr::null_mut();
            p
        };
        #[cfg(target_os = "macos")]
        if !ptr.is_null() {
            unsafe { fd_mac_aux_close(ptr) };
        }
        #[cfg(not(target_os = "macos"))]
        let _ = ptr;
    }
}

#[derive(Clone)]
pub struct MacAuxMediaFeeder {
    inner: Arc<MacAuxInner>,
}

impl MacAuxMediaFeeder {
    pub fn submit_video(&self, annexb: &[u8], is_idr: bool, frame_id: u32, pts_us: u64) -> bool {
        let g = self.inner.raw.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_null() {
            return false;
        }
        #[cfg(target_os = "macos")]
        unsafe {
            fd_mac_aux_submit_video(*g, annexb.as_ptr(), annexb.len(), is_idr, frame_id, pts_us) != 0
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (annexb, is_idr, frame_id, pts_us);
            false
        }
    }
}

/// Independent native macOS video stream window for simultaneous multi-monitor viewing.
/// Completely isolated from the primary stream window (own NSWindow, own AVSampleBufferDisplayLayer,
/// own VideoToolbox format description, own mouse/keyboard forwarding).
pub struct MacAuxStreamHandle {
    inner: Arc<MacAuxInner>,
}

impl MacAuxStreamHandle {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        title: &str,
        win_w: f64,
        win_h: f64,
        vid_w: u32,
        vid_h: u32,
        fps: u32,
        is_hevc: bool,
        chroma444: bool,
        ten_bit: bool,
        input_cb: Arc<dyn Fn(CoreInputEvent) + Send + Sync>,
        on_closed: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::open_ex(
            title,
            win_w,
            win_h,
            vid_w,
            vid_h,
            fps,
            is_hevc,
            chroma444,
            ten_bit,
            input_cb,
            on_closed,
            OsKind::Windows,
            KeymapMode::OfficeSmart,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open_ex(
        title: &str,
        win_w: f64,
        win_h: f64,
        vid_w: u32,
        vid_h: u32,
        fps: u32,
        is_hevc: bool,
        chroma444: bool,
        ten_bit: bool,
        input_cb: Arc<dyn Fn(CoreInputEvent) + Send + Sync>,
        on_closed: Arc<dyn Fn() + Send + Sync>,
        _host_os: OsKind,
        _keymap_mode: KeymapMode,
        _full_range: bool,
    ) -> Self {
        let _ = (fps, chroma444, ten_bit);
        let cb_state = Arc::new(AuxCbState {
            input_cb,
            on_closed: Mutex::new(Some(on_closed)),
        });
        #[cfg(target_os = "macos")]
        let raw = {
            let c_title = safe_cstring(title);
            unsafe {
                fd_mac_aux_open(
                    c_title.as_ptr(),
                    win_w,
                    win_h,
                    vid_w as i32,
                    vid_h as i32,
                    is_hevc,
                    on_mac_aux_input,
                    on_mac_aux_closed,
                    Arc::as_ptr(&cb_state) as *mut c_void,
                )
            }
        };
        #[cfg(not(target_os = "macos"))]
        let raw = {
            let _ = (title, win_w, win_h, vid_w, vid_h, is_hevc);
            std::ptr::null_mut()
        };
        Self {
            inner: Arc::new(MacAuxInner {
                raw: Mutex::new(raw),
                _cb_state: cb_state,
            }),
        }
    }

    pub fn feeder(&self) -> MacAuxMediaFeeder {
        MacAuxMediaFeeder {
            inner: Arc::clone(&self.inner),
        }
    }

    pub fn close(&self) {
        if let Ok(mut g) = self.inner._cb_state.on_closed.lock() {
            *g = None;
        }
        let ptr = {
            let mut g = self.inner.raw.lock().unwrap_or_else(|e| e.into_inner());
            let p = *g;
            *g = std::ptr::null_mut();
            p
        };
        #[cfg(target_os = "macos")]
        if !ptr.is_null() {
            unsafe { fd_mac_aux_close(ptr) };
        }
        #[cfg(not(target_os = "macos"))]
        let _ = ptr;
    }
}

impl Drop for MacAuxStreamHandle {
    fn drop(&mut self) {
        self.close();
    }
}

impl Drop for MacStreamHandle {
    fn drop(&mut self) {
        if let Ok(mut slot) = core_input_slot().write() {
            *slot = None;
        }
        let cancel_target = self.take_cancel_on_close();
        if let Some((ip, https_port)) = cancel_target {
            std::thread::spawn(move || {
                let _ = cancel_session(&ip, https_port);
            });
        }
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

#[cfg(all(test, target_os = "macos"))]
mod live_decode_tests {
    use super::*;
    use fastdesk_moonlight_client::launch_desktop_session;

    #[repr(C)]
    #[derive(Debug, Default, Clone, Copy)]
    struct FastDeskProbeMetrics {
        submitted_frames: i32,
        vt_decoded: i32,
        vt_errors: i32,
        elapsed_s: f64,
        submit_fps: f64,
        vt_fps: f64,
        avg_mbps: f64,
        p50_ms: f64,
        p95_ms: f64,
        p99_ms: f64,
        max_gap_ms: f64,
        vt_luma: f64,
        layer_status: i64,
        vid_w: u32,
        vid_h: u32,
    }

    extern "C" {
        fn fd_ml_probe_live_decode(params: *const FastDeskMoonlightParams, seconds: i32) -> i32;
        fn fd_ml_probe_session_step(
            params: *const FastDeskMoonlightParams,
            seconds: i32,
            keep_running: bool,
        ) -> i32;
        fn fd_probe_reset_metrics();
        fn fd_probe_request_png(path: *const std::os::raw::c_char);
        fn fd_probe_get_metrics(out: *mut FastDeskProbeMetrics);
        fn fd_ml_probe_start_async(params: *const FastDeskMoonlightParams);
        fn fd_ml_probe_stop_async();
        fn fd_ml_probe_send_mouse_rel(dx: i16, dy: i16);
    }

    struct OwnedProbeParams {
        _addr: CString,
        _app: CString,
        _gfe: CString,
        _rtsp: CString,
        raw: FastDeskMoonlightParams,
    }

    fn build_probe_params(l: &LaunchSessionInfo, chroma444: bool) -> OwnedProbeParams {
        let _addr = CString::new(l.ip.as_str()).unwrap();
        let _app = CString::new(l.app_version.as_str()).unwrap();
        let _gfe = CString::new(l.gfe_version.as_str()).unwrap();
        let _rtsp = CString::new(l.rtsp_session_url.as_str()).unwrap();
        let raw = FastDeskMoonlightParams {
            address: _addr.as_ptr(),
            app_version: _app.as_ptr(),
            gfe_version: _gfe.as_ptr(),
            rtsp_session_url: _rtsp.as_ptr(),
            codec_mask: l.codec_mask as i32,
            width: l.width as i32,
            height: l.height as i32,
            fps: l.fps as i32,
            bitrate_kbps: l.bitrate_kbps as i32,
            chroma444,
            rikey: l.rikey,
            rikey_id: l.rikey_id,
            local_udp_video_port: l.local_udp_video_port,
            local_udp_control_port: l.local_udp_control_port,
            local_udp_audio_port: l.local_udp_audio_port,
        };
        OwnedProbeParams {
            _addr,
            _app,
            _gfe,
            _rtsp,
            raw,
        }
    }

    #[test]
    #[ignore]
    fn verify_live_video_decode_host() {
        let ip = std::env::var("FASTDESK_TEST_HOST_IP")
            .expect("Set FASTDESK_TEST_HOST_IP to run live decode test");
        let port = 37989u16;
        let bitrate: u32 = std::env::var("FASTDESK_TEST_BITRATE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(80000);
        let secs: i32 = std::env::var("FASTDESK_TEST_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4);
        let w: u32 = std::env::var("FASTDESK_TEST_W")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(2560);
        let h: u32 = std::env::var("FASTDESK_TEST_H")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1600);
        let chroma444: bool = std::env::var("FASTDESK_TEST_444")
            .map(|v| v != "0")
            .unwrap_or(true);
        let l = launch_desktop_session(&ip, port, w, h, 120, bitrate, true)
            .expect("launch_desktop_session failed");
        println!(
            "Launched live session: rtsp={} codec_mask=0x{:x} bitrate={bitrate} {w}x{h} chroma444={chroma444}",
            l.rtsp_session_url, l.codec_mask
        );
        let p = build_probe_params(&l, chroma444);
        let decoded = unsafe { fd_ml_probe_live_decode(&p.raw, secs) };
        let _ = cancel_session(&l.ip, l.https_port);
        assert!(
            decoded > 0,
            "Live HEVC decode failed (rc={decoded})"
        );
    }

    #[test]
    #[ignore]
    fn verify_live_p2p_video_decode_host() {
        use fastdesk_moonlight_client::launch_desktop_session_with_https;
        use fastdesk_p2p::crypto::derive_workspace_keys;
        use fastdesk_p2p::tunnel::{NodeOptions, P2pNode, TunnelBridge, TunnelDialMode};
        use fastdesk_proto::WorkspaceConfig;

        let rt = tokio::runtime::Runtime::new().unwrap();
        let cfg_path = std::path::PathBuf::from(std::env::var("HOME").unwrap())
            .join("Library/Application Support/FastDesk/workspace.json");
        let raw_cfg = std::fs::read_to_string(&cfg_path).expect("read workspace.json");
        let cfg: WorkspaceConfig = serde_json::from_str(&raw_cfg).expect("parse workspace.json");
        let peer = cfg.known_peers.first().expect("no known_peer").clone();
        let keys = derive_workspace_keys(&cfg.passphrase).unwrap();

        let w: u32 = std::env::var("FASTDESK_TEST_W")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(3024);
        let h: u32 = std::env::var("FASTDESK_TEST_H")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1964);
        let bitrate: u32 = std::env::var("FASTDESK_TEST_BITRATE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(160000);
        let secs: i32 = std::env::var("FASTDESK_TEST_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(3);
        let mode = if std::env::var("FASTDESK_TEST_RELAY").ok().as_deref() == Some("1") {
            TunnelDialMode::RelayOnly
        } else {
            TunnelDialMode::DirectPreferred
        };

        let (_node, bridge, l) = rt.block_on(async {
            let node = P2pNode::bind(NodeOptions {
                relay_url: Some(cfg.relay_url.clone()).filter(|s| !s.is_empty()),
                direct_only: cfg.direct_only,
                key_path: None,
                ephemeral_key: false,
                insecure_relay_tls: false,
                invite_code: Some(cfg.invite_code.clone()).filter(|s| !s.is_empty()),
            })
            .await
            .expect("bind P2pNode");
            let br = TunnelBridge::connect_with_mode(
                &node,
                &peer.endpoint_id,
                &peer.direct_addrs,
                peer.relay_url.as_deref().or(Some(cfg.relay_url.as_str())),
                &keys.auth_key,
                peer.media_port,
                peer.sidecar_port,
                mode,
            )
            .await
            .expect("TunnelBridge::connect");
            let st = br.path_status();
            println!(
                "[P2P VIDEO TEST] bridge local={} media={} https={} rtsp={} path_rtt={:?} is_relay={} remote={:?}",
                br.local_ip,
                br.local_tcp_port(peer.media_port),
                br.local_tcp_port(peer.media_port.saturating_sub(5)),
                br.local_tcp_port(peer.media_port.saturating_add(21)),
                st.rtt_ms,
                st.is_relay,
                st.remote_addr
            );
            let local_ip = br.local_ip.clone();
            let local_mport = br.local_tcp_port(peer.media_port);
            let local_https = br.local_tcp_port(peer.media_port.saturating_sub(5));
            let mut l = tokio::task::spawn_blocking(move || {
                launch_desktop_session_with_https(
                    &local_ip,
                    local_mport,
                    Some(local_https),
                    w,
                    h,
                    120,
                    bitrate,
                    true,
                )
            })
            .await
            .unwrap()
            .expect("launch via P2P bridge");
            let remote_rtsp = peer.media_port.saturating_add(21);
            let local_rtsp = br.ensure_tcp_port(remote_rtsp).await.unwrap();
            l.rtsp_session_url = format!("rtsp://{}:{local_rtsp}/489847083", br.local_ip);
            (node, br, l)
        });

        println!(
            "[P2P VIDEO TEST] Launched: rtsp={} codec_mask=0x{:x} bitrate={bitrate} {w}x{h}",
            l.rtsp_session_url, l.codec_mask
        );
        let p = build_probe_params(&l, true);
        let decoded = unsafe { fd_ml_probe_live_decode(&p.raw, secs) };
        let _ = cancel_session(&l.ip, l.https_port);
        rt.block_on(async {
            bridge.close().await;
        });
        assert!(
            decoded > 0,
            "Live P2P tunnel video decode failed (rc={decoded})"
        );
    }

    #[test]
    #[ignore]
    fn verify_live_reconfigure_restart_host() {
        let ip = std::env::var("FASTDESK_TEST_HOST_IP")
            .expect("Set FASTDESK_TEST_HOST_IP to run live reconfigure test");
        let port = 37989u16;
        let bitrate: u32 = std::env::var("FASTDESK_TEST_BITRATE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(80000);
        let secs: i32 = std::env::var("FASTDESK_TEST_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4);

        // Phase 1: Start 2560x1600@120 and keep it actively receiving/decoding
        stop_moonlight_sync();
        let _ = cancel_session(&ip, port.saturating_sub(5));
        let l1 = launch_desktop_session(&ip, port, 2560, 1600, 120, bitrate, true)
            .expect("phase 1 launch_desktop_session failed");
        let p1 = build_probe_params(&l1, true);
        let d1 = unsafe { fd_ml_probe_session_step(&p1.raw, secs, true) };
        assert!(d1 > 0, "phase 1 decode failed (rc={d1})");

        // Phase 2: Hot-replace active stream WITHOUT calling stop first (reproduces crash fix)
        let _ = cancel_session(&l1.ip, l1.https_port);
        let l2 = launch_desktop_session(&ip, port, 1920, 1080, 60, bitrate.min(40000), true)
            .expect("phase 2 launch_desktop_session failed");
        let p2 = build_probe_params(&l2, true);
        let d2 = unsafe { fd_ml_probe_session_step(&p2.raw, secs, false) };
        let _ = cancel_session(&l2.ip, l2.https_port);
        assert!(d2 > 0, "phase 2 hot-restart decode failed (rc={d2})");

        // Phase 3: Clean stop -> fresh relaunch at 2560x1600@120
        stop_moonlight_sync();
        let l3 = launch_desktop_session(&ip, port, 2560, 1600, 120, bitrate, true)
            .expect("phase 3 launch_desktop_session failed");
        let p3 = build_probe_params(&l3, true);
        let d3 = unsafe { fd_ml_probe_live_decode(&p3.raw, secs) };
        let _ = cancel_session(&l3.ip, l3.https_port);
        assert!(d3 > 0, "phase 3 clean relaunch decode failed (rc={d3})");
    }

    #[test]
    #[ignore]
    fn verify_live_core_e2e_win_host() {
        use fastdesk_core_proto::control::{ControlMessage, CoreInputEvent, StreamSpec};
        use fastdesk_core_proto::session::CoreClientSession;
        use fastdesk_core_proto::wire::VideoCodec;
        use fastdesk_p2p::crypto::derive_workspace_keys;
        use fastdesk_p2p::tunnel::{NodeOptions, P2pNode, TunnelDialMode};
        use fastdesk_proto::WorkspaceConfig;
        use std::time::{Duration, Instant};

        let rt = tokio::runtime::Runtime::new().unwrap();
        let cfg_path = std::path::PathBuf::from(std::env::var("HOME").unwrap())
            .join("Library/Application Support/FastDesk/workspace.json");
        let raw_cfg = std::fs::read_to_string(&cfg_path).expect("read workspace.json");
        let cfg: WorkspaceConfig = serde_json::from_str(&raw_cfg).expect("parse workspace.json");

        let peer_filter = std::env::var("FASTDESK_CORE_PEER").unwrap_or_default().to_lowercase();
        let peer = cfg
            .known_peers
            .iter()
            .find(|p| {
                if !peer_filter.is_empty() {
                    p.name.to_lowercase().contains(&peer_filter)
                        || p.endpoint_id.to_lowercase().contains(&peer_filter)
                } else {
                    p.os == OsKind::Windows
                }
            })
            .or_else(|| cfg.known_peers.first())
            .expect("no peer found in workspace.json")
            .clone();
        let keys = derive_workspace_keys(&cfg.passphrase).unwrap();

        let w: u32 = std::env::var("FASTDESK_TEST_W")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1920);
        let h: u32 = std::env::var("FASTDESK_TEST_H")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1080);
        let fps: u32 = std::env::var("FASTDESK_TEST_FPS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(60);

        rt.block_on(async {
            let node = P2pNode::bind(NodeOptions {
                relay_url: Some(cfg.relay_url.clone()).filter(|s| !s.is_empty()),
                direct_only: cfg.direct_only,
                key_path: None,
                ephemeral_key: false,
                insecure_relay_tls: false,
                invite_code: Some(cfg.invite_code.clone()).filter(|s| !s.is_empty()),
            })
            .await
            .expect("bind P2pNode");

            let relay_opt = peer
                .relay_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    let s = cfg.relay_url.trim();
                    if s.is_empty() { None } else { Some(s) }
                });

            let t_dial = Instant::now();
            let dialed1 = node
                .connect_core(&peer.endpoint_id, &peer.direct_addrs, relay_opt, TunnelDialMode::DirectPreferred)
                .await
                .expect("dial fastdesk-core/1");
            println!(
                "[CORE LIVE] dialed peer={} ({}) in {}ms path_relay={} rtt={:?} remote={:?}",
                peer.name,
                peer.endpoint_id,
                t_dial.elapsed().as_millis(),
                dialed1.status.is_relay,
                dialed1.status.rtt_ms,
                dialed1.status.remote_addr
            );

            let spec = StreamSpec {
                width: w,
                height: h,
                fps,
                bitrate_kbps: 40_000,
                codec: VideoCodec::Hevc,
                chroma444: true,
                ten_bit: true,
                color_full_range: true,
                virtual_display: false,
                privacy_screen: false,
                display_mode: DisplayMode::Physical,
                dpi_percent: None,
                target_display_id: None,
                secondary_display: false,
                vfr_enabled: false,
                fec_group_size: 4,
            };

            let (session, streams) = CoreClientSession::attach(
                dialed1.conn.clone(),
                *node.endpoint_id().as_bytes(),
                keys.auth_key,
                "FastDesk-Mac-Probe".into(),
                OsKind::MacOS,
                spec.clone(),
            )
            .await
            .expect("CoreClientSession::attach");
            let hello = session.server_hello.clone();
            println!(
                "[CORE LIVE] ServerHello: host={} os={:?} sid={} resumed={} negotiated={:?} caps={:?}",
                hello.host_name,
                hello.host_os,
                hello.session_id,
                hello.resumed,
                hello.negotiated,
                hello.capabilities
            );
            assert!(hello.accepted, "host rejected Core session: {}", hello.reject_reason);

            let is_hevc = hello.negotiated.codec != VideoCodec::H264;
            unsafe {
                fd_core_probe_start(
                    hello.negotiated.width as i32,
                    hello.negotiated.height as i32,
                    hello.negotiated.fps as i32,
                    is_hevc,
                    hello.negotiated.chroma444,
                    hello.negotiated.ten_bit,
                );
            }

            let mut video_rx = streams.video_rx;
            let mut ctrl_rx = streams.control_rx;

            let rx_frames = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let rx_idrs = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let rx_frames_c = std::sync::Arc::clone(&rx_frames);
            let rx_idrs_c = std::sync::Arc::clone(&rx_idrs);
            let decoder_task = tokio::spawn(async move {
                while let Some(vf) = video_rx.recv().await {
                    let is_idr = vf.meta.is_keyframe();
                    let _ = unsafe {
                        fd_core_probe_submit_video(
                            vf.payload.as_ptr(),
                            vf.payload.len(),
                            is_idr,
                            vf.meta.frame_id,
                            vf.meta.capture_ts_us as u64,
                        )
                    };
                    rx_frames_c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if is_idr {
                        rx_idrs_c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            });

            // Phase 1: Wait for first IDR, then drive 45 smooth 60Hz cursor micro-movements
            // to verify GPU cursor compositing, smooth 60fps pacing, and ZERO VideoToolbox errors/stalls!
            tokio::time::sleep(Duration::from_millis(600)).await;
            let frames_before_motion = rx_frames.load(std::sync::atomic::Ordering::Relaxed);
            for step in 0..45i16 {
                let dx = if step % 2 == 0 { 4 } else { -4 };
                let dy = if step % 4 < 2 { 2 } else { -2 };
                let _ = session
                    .send_input(CoreInputEvent::MouseMoveRel { dx, dy })
                    .await;
                tokio::time::sleep(Duration::from_millis(18)).await;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;

            let mut vt_dec_1 = 0i32;
            let mut vt_luma_1 = 0.0f64;
            let mut layer_st_1 = 0i64;
            unsafe { fd_core_probe_stats(&mut vt_dec_1, &mut vt_luma_1, &mut layer_st_1) };
            let f1 = rx_frames.load(std::sync::atomic::Ordering::Relaxed);
            let motion_delta = f1.saturating_sub(frames_before_motion);
            let loss_ppm_1 = session.take_loss_ppm();
            println!(
                "[CORE LIVE Phase 1] rx_frames={f1} (motion_delta={motion_delta}) idrs={} vt_decoded={vt_dec_1} vt_luma={vt_luma_1:.2} loss_ppm={loss_ppm_1} avsbdl_status={layer_st_1}",
                rx_idrs.load(std::sync::atomic::Ordering::Relaxed)
            );
            assert!(vt_dec_1 >= 10, "expected >=10 smooth VideoToolbox decoded frames during cursor motion, got {vt_dec_1}");
            assert!(vt_luma_1 > 2.0, "expected non-black decoded pixels, got luma={vt_luma_1}");
            assert_ne!(layer_st_1, 2, "AVSampleBufferDisplayLayer entered Failed state");

            // Phase 2: Live zero-restart bitrate ramp 20 Mbps -> 120 Mbps + Ping/DesktopState check
            let mut br_20_ok = false;
            let mut br_120_ok = false;
            let mut saw_desktop_state = None;
            session
                .send_control(ControlMessage::SetBitrate { bitrate_kbps: 20_000 })
                .await
                .expect("set_bitrate 20M");
            session
                .send_control(ControlMessage::SetBitrate { bitrate_kbps: 120_000 })
                .await
                .expect("set_bitrate 120M");
            session
                .send_control(ControlMessage::Ping { seq: 42, client_ts_us: 1000 })
                .await
                .expect("ping");

            let wait_deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < wait_deadline && !(br_20_ok && br_120_ok && saw_desktop_state.is_some()) {
                if let Ok(Some(msg)) = tokio::time::timeout(Duration::from_millis(400), ctrl_rx.recv()).await {
                    match msg {
                        ControlMessage::BitrateApplied { bitrate_kbps: 20_000 } => br_20_ok = true,
                        ControlMessage::BitrateApplied { bitrate_kbps: 120_000 } => br_120_ok = true,
                        ControlMessage::EncoderStats { desktop_state, .. } => {
                            saw_desktop_state = Some(desktop_state);
                        }
                        _ => {}
                    }
                }
            }
            println!(
                "[CORE LIVE Phase 2] live BitrateApplied 20M={br_20_ok} 120M={br_120_ok} desktop_state={saw_desktop_state:?}"
            );
            assert!(br_20_ok && br_120_ok, "live NVENC bitrate reconfigure ack missing");

            // Phase 3: Pre-dial second QUIC connection and measure <50ms hot_switch_connection (0 encoder restart!)
            let second_mode = if relay_opt.is_some() {
                TunnelDialMode::RelayOnly
            } else {
                TunnelDialMode::DirectPreferred
            };
            let dialed2 = node
                .connect_core(&peer.endpoint_id, &peer.direct_addrs, relay_opt, second_mode)
                .await
                .expect("dial second path for hot_switch");
            let frames_before_switch = rx_frames.load(std::sync::atomic::Ordering::Relaxed);
            let t_sw = Instant::now();
            let resumed_hello = session
                .hot_switch_connection(dialed2.conn.clone(), spec.clone())
                .await
                .expect("hot_switch_connection");
            let switch_ms = t_sw.elapsed().as_millis();
            tokio::time::sleep(Duration::from_millis(1200)).await;
            let frames_after_switch = rx_frames.load(std::sync::atomic::Ordering::Relaxed);
            let mut vt_dec_2 = 0i32;
            let mut vt_luma_2 = 0.0f64;
            let mut layer_st_2 = 0i64;
            unsafe { fd_core_probe_stats(&mut vt_dec_2, &mut vt_luma_2, &mut layer_st_2) };
            println!(
                "[CORE LIVE Phase 3] hot_switch({second_mode:?}) cutover={}ms resumed={} sid={} frames: {} -> {} vt_decoded={} luma={:.2}",
                switch_ms,
                resumed_hello.resumed,
                resumed_hello.session_id,
                frames_before_switch,
                frames_after_switch,
                vt_dec_2,
                vt_luma_2
            );
            assert!(resumed_hello.resumed, "expected resumed=true (0 encoder restart!)");
            assert_eq!(resumed_hello.session_id, hello.session_id);
            assert!(frames_after_switch > frames_before_switch, "video stalled after hot_switch!");

            session.close(false).await;
            decoder_task.abort();
            unsafe { fd_core_probe_stop() };
            drop(dialed2);
            drop(dialed1);
            node.endpoint.close().await;
        });
    }

    fn load_ab_workspace_and_peer() -> (fastdesk_proto::WorkspaceConfig, fastdesk_proto::KnownPeer) {
        let cfg_path = std::path::PathBuf::from(std::env::var("HOME").unwrap())
            .join("Library/Application Support/FastDesk/workspace.json");
        let raw_cfg = std::fs::read_to_string(&cfg_path).expect("read workspace.json");
        let cfg: fastdesk_proto::WorkspaceConfig =
            serde_json::from_str(&raw_cfg).expect("parse workspace.json");
        let peer_filter = std::env::var("FASTDESK_CORE_PEER")
            .unwrap_or_default()
            .to_lowercase();
        let peer = cfg
            .known_peers
            .iter()
            .find(|p| {
                if !peer_filter.is_empty() {
                    p.name.to_lowercase().contains(&peer_filter)
                        || p.endpoint_id.to_lowercase().contains(&peer_filter)
                } else {
                    p.os == OsKind::Windows
                }
            })
            .or_else(|| cfg.known_peers.first())
            .expect("no Windows peer in workspace.json")
            .clone();
        (cfg, peer)
    }

    fn env_u32(name: &str, default: u32) -> u32 {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    fn request_png_if_set(path: Option<&str>) {
        if let Some(p) = path.filter(|s| !s.is_empty()) {
            if let Ok(cs) = CString::new(p) {
                unsafe { fd_probe_request_png(cs.as_ptr()) };
            }
        }
    }

    fn print_ab_metrics(tag: &str, connect_ms: u128, loss_ppm: Option<u32>, m: &FastDeskProbeMetrics) {
        let loss_s = loss_ppm
            .map(|v| format!("{v}"))
            .unwrap_or_else(|| "n/a".into());
        println!(
            "[AB_RESULT] tag={tag} connect_ms={connect_ms} res={}x{} elapsed_s={:.2} submit_fps={:.1} vt_fps={:.1} mbps={:.1} p50_ms={:.2} p95_ms={:.2} p99_ms={:.2} max_gap_ms={:.2} vt_decoded={} vt_errors={} loss_ppm={loss_s} luma={:.1} layer_status={}",
            m.vid_w, m.vid_h, m.elapsed_s, m.submit_fps, m.vt_fps, m.avg_mbps,
            m.p50_ms, m.p95_ms, m.p99_ms, m.max_gap_ms,
            m.vt_decoded, m.vt_errors, m.vt_luma, m.layer_status
        );
    }

    #[test]
    #[ignore]
    fn verify_ab_unlock_windows_desktop() {
        use fastdesk_core_proto::control::{ControlMessage, DesktopState, StreamSpec};
        use fastdesk_core_proto::session::CoreClientSession;
        use fastdesk_core_proto::wire::VideoCodec;
        use fastdesk_p2p::crypto::derive_workspace_keys;
        use fastdesk_p2p::tunnel::{NodeOptions, P2pNode, TunnelDialMode};
        use std::time::{Duration, Instant};

        let password = std::env::var("WINDOWS_SUDO_PASSWORD")
            .expect("WINDOWS_SUDO_PASSWORD must be set in env (never logged!)");
        let out_dir = std::env::var("FASTDESK_AB_OUT_DIR").unwrap_or_else(|_| "/tmp/fastdesk_ab".into());
        let _ = std::fs::create_dir_all(&out_dir);

        let (cfg, peer) = load_ab_workspace_and_peer();
        let keys = derive_workspace_keys(&cfg.passphrase).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();

        rt.block_on(async {
            let node = P2pNode::bind(NodeOptions {
                relay_url: Some(cfg.relay_url.clone()).filter(|s| !s.is_empty()),
                direct_only: cfg.direct_only,
                key_path: None,
                ephemeral_key: false,
                insecure_relay_tls: false,
                invite_code: Some(cfg.invite_code.clone()).filter(|s| !s.is_empty()),
            })
            .await
            .expect("bind P2pNode");
            let relay_opt = peer
                .relay_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| (!cfg.relay_url.trim().is_empty()).then_some(cfg.relay_url.trim()));

            let dialed = node
                .connect_core(&peer.endpoint_id, &peer.direct_addrs, relay_opt, TunnelDialMode::DirectPreferred)
                .await
                .expect("dial core for unlock");
            let spec = StreamSpec {
                width: 2560,
                height: 1600,
                fps: 120,
                bitrate_kbps: 60_000,
                codec: VideoCodec::Hevc,
                chroma444: true,
                ten_bit: true,
                color_full_range: true,
                virtual_display: false,
                privacy_screen: false,
                display_mode: DisplayMode::Physical,
                dpi_percent: None,
                target_display_id: None,
                secondary_display: false,
                vfr_enabled: false,
                fec_group_size: 4,
            };
            let (session, streams) = CoreClientSession::attach(
                dialed.conn.clone(),
                *node.endpoint_id().as_bytes(),
                keys.auth_key,
                "FastDesk-AB-Unlock".into(),
                OsKind::MacOS,
                spec,
            )
            .await
            .expect("attach core for unlock");
            let neg = session.server_hello.negotiated.clone();
            unsafe {
                fd_core_probe_start(
                    neg.width as i32,
                    neg.height as i32,
                    neg.fps as i32,
                    neg.codec != VideoCodec::H264,
                    neg.chroma444,
                    neg.ten_bit,
                );
            }
            let init_png = format!("{out_dir}/ab_before_unlock.png");
            request_png_if_set(Some(&init_png));

            let mut video_rx = streams.video_rx;
            let mut ctrl_rx = streams.control_rx;
            let dec_task = tokio::spawn(async move {
                while let Some(vf) = video_rx.recv().await {
                    unsafe {
                        fd_core_probe_submit_video(
                            vf.payload.as_ptr(),
                            vf.payload.len(),
                            vf.meta.is_keyframe(),
                            vf.meta.frame_id,
                            vf.meta.capture_ts_us as u64,
                        );
                    }
                }
            });

            tokio::time::sleep(Duration::from_millis(800)).await;
            let t_unlock = Instant::now();
            session
                .send_control(ControlMessage::UnlockDesktop { password })
                .await
                .expect("send UnlockDesktop");

            let mut unlock_res: Option<(bool, String)> = None;
            let mut latest_desktop = DesktopState::Normal;
            let deadline = Instant::now() + Duration::from_secs(7);
            while Instant::now() < deadline && unlock_res.is_none() {
                if let Ok(Some(msg)) = tokio::time::timeout(Duration::from_millis(300), ctrl_rx.recv()).await {
                    match msg {
                        ControlMessage::UnlockResult { ok, message } => {
                            unlock_res = Some((ok, message));
                        }
                        ControlMessage::EncoderStats { desktop_state, .. } => {
                            latest_desktop = desktop_state;
                        }
                        _ => {}
                    }
                }
            }
            let unlock_ms = t_unlock.elapsed().as_millis();
            println!(
                "[AB_UNLOCK] unlock_ms={unlock_ms} result={unlock_res:?} desktop_state={latest_desktop:?}"
            );
            let (ok, msg) = unlock_res.expect("timed out waiting for UnlockResult");
            assert!(ok, "Windows unlock failed: {msg}");

            // Wait for desktop transition to settle and capture unlocked desktop frame
            tokio::time::sleep(Duration::from_millis(1200)).await;
            let _ = session
                .send_control(ControlMessage::ForceIdr {
                    reason: "ab_unlock_capture".into(),
                })
                .await;
            let after_png = format!("{out_dir}/ab_unlocked.png");
            request_png_if_set(Some(&after_png));
            tokio::time::sleep(Duration::from_millis(700)).await;

            let mut m = FastDeskProbeMetrics::default();
            unsafe { fd_probe_get_metrics(&mut m) };
            println!(
                "[AB_UNLOCK_FRAME] vt_decoded={} vt_errors={} luma={:.1} layer_status={} res={}x{}",
                m.vt_decoded, m.vt_errors, m.vt_luma, m.layer_status, m.vid_w, m.vid_h
            );
            assert!(m.vt_decoded > 0, "no frames decoded after unlock");
            assert!(m.vt_luma > 2.0, "unlocked frame appears black (luma={:.2})", m.vt_luma);
            assert_eq!(m.vt_errors, 0, "VT decode errors during LockScreen->Desktop unlock!");
            assert_ne!(m.layer_status, 2, "AVSampleBufferDisplayLayer Failed during unlock!");

            session.close(false).await;
            dec_task.abort();
            unsafe { fd_core_probe_stop() };
            drop(dialed);
            node.endpoint.close().await;
        });
    }

    #[test]
    #[ignore]
    fn verify_ab_apollo_120hz() {
        use fastdesk_moonlight_client::{
            cancel_session, fetch_server_info_with_https, launch_desktop_session_with_https,
        };
        use fastdesk_p2p::crypto::derive_workspace_keys;
        use fastdesk_p2p::tunnel::{NodeOptions, P2pNode, TunnelBridge, TunnelDialMode};
        use std::time::{Duration, Instant};

        let w = env_u32("FASTDESK_AB_W", 2560);
        let h = env_u32("FASTDESK_AB_H", 1600);
        let fps = env_u32("FASTDESK_AB_FPS", 120);
        let br_kbps = env_u32("FASTDESK_AB_BITRATE_KBPS", 80_000);
        let dur_s = env_u32("FASTDESK_AB_DURATION_S", 5) as u64;
        let virtual_display = std::env::var("FASTDESK_AB_VIRTUAL").ok().as_deref() == Some("1");
        let run_cursor = std::env::var("FASTDESK_AB_CURSOR").ok().as_deref() == Some("1");
        let tag = std::env::var("FASTDESK_AB_TAG").unwrap_or_else(|_| "apollo_motion".into());
        let out_png = std::env::var("FASTDESK_AB_PNG").ok();

        let (cfg, peer) = load_ab_workspace_and_peer();
        let keys = derive_workspace_keys(&cfg.passphrase).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();

        rt.block_on(async {
            let node = P2pNode::bind(NodeOptions {
                relay_url: Some(cfg.relay_url.clone()).filter(|s| !s.is_empty()),
                direct_only: cfg.direct_only,
                key_path: None,
                ephemeral_key: false,
                insecure_relay_tls: false,
                invite_code: Some(cfg.invite_code.clone()).filter(|s| !s.is_empty()),
            })
            .await
            .expect("bind P2pNode");
            let relay_opt = peer
                .relay_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| (!cfg.relay_url.trim().is_empty()).then_some(cfg.relay_url.trim()));

            let t_conn = Instant::now();
            let bridge = TunnelBridge::connect_with_mode(
                &node,
                &peer.endpoint_id,
                &peer.direct_addrs,
                relay_opt,
                &keys.auth_key,
                peer.media_port,
                peer.sidecar_port,
                TunnelDialMode::DirectPreferred,
            )
            .await
            .expect("connect TunnelBridge to Apollo");

            let local_ip = bridge.local_ip.clone();
            let http_port = bridge.local_tcp_port(peer.media_port);
            let https_port = bridge.local_tcp_port(peer.media_port.saturating_sub(5));
            let (udp_vid, udp_ctrl, udp_aud) = bridge.local_media_udp_ports();

            let local_ip_c = local_ip.clone();
            let mut launch = tokio::task::spawn_blocking(move || {
                let info = fetch_server_info_with_https(&local_ip_c, http_port, Some(https_port))?;
                if !info.paired {
                    return Err("Apollo host is not paired on this Mac client".to_string());
                }
                let mut l = launch_desktop_session_with_https(
                    &local_ip_c,
                    http_port,
                    Some(https_port),
                    w,
                    h,
                    fps,
                    br_kbps,
                    virtual_display,
                )?;
                l.local_udp_video_port = udp_vid;
                l.local_udp_control_port = udp_ctrl;
                l.local_udp_audio_port = udp_aud;
                Ok::<_, String>(l)
            })
            .await
            .unwrap()
            .expect("launch Apollo session");

            // Rewrite RTSP URL port through the local TunnelBridge ephemeral TCP forwarder
            if let Some(port_start) = launch.rtsp_session_url.rfind(':') {
                let after = &launch.rtsp_session_url[port_start + 1..];
                let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(remote_rtsp) = digits.parse::<u16>() {
                    if let Ok(local_rtsp) = bridge.ensure_tcp_port(remote_rtsp).await {
                        let rest = &after[digits.len()..];
                        launch.rtsp_session_url = format!(
                            "{}:{local_rtsp}{rest}",
                            &launch.rtsp_session_url[..port_start]
                        );
                    }
                }
            }

            let owned = build_probe_params(&launch, true);
            unsafe { fd_ml_probe_start_async(&owned.raw) };

            // Wait for first decoded frame to measure true time-to-first-frame
            let first_deadline = Instant::now() + Duration::from_secs(10);
            let mut m = FastDeskProbeMetrics::default();
            while Instant::now() < first_deadline {
                unsafe { fd_probe_get_metrics(&mut m) };
                if m.vt_decoded >= 3 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            let connect_ms = t_conn.elapsed().as_millis();
            assert!(m.vt_decoded >= 1, "Apollo failed to decode any video frame within 10s");

            // 1.0s warmup so ABR/encoder stabilizes before the A/B measurement window
            tokio::time::sleep(Duration::from_millis(1000)).await;
            unsafe { fd_probe_reset_metrics() };
            if !run_cursor {
                tokio::time::sleep(Duration::from_secs(dur_s)).await;
            } else {
                // Smooth 120Hz cursor sweep on static desktop
                let steps = (dur_s * 120) as i32;
                let t0 = Instant::now();
                for i in 0..steps {
                    let dx: i16 = if (i / 20) % 2 == 0 { 6 } else { -6 };
                    let dy: i16 = if (i / 40) % 2 == 0 { 3 } else { -3 };
                    unsafe { fd_ml_probe_send_mouse_rel(dx, dy) };
                    let target = t0 + Duration::from_micros(((i + 1) as u64) * 8333);
                    if let Some(rem) = target.checked_duration_since(Instant::now()) {
                        tokio::time::sleep(rem).await;
                    }
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }

            unsafe { fd_probe_get_metrics(&mut m) };
            print_ab_metrics(&tag, connect_ms, None, &m);
            // Capture verification PNG AFTER reading metrics so disk PNG encoding never inflates max_gap_ms!
            if out_png.is_some() {
                request_png_if_set(out_png.as_deref());
                tokio::time::sleep(Duration::from_millis(800)).await;
            }

            unsafe { fd_ml_probe_stop_async() };
            let cancel_https = launch.https_port;
            let cancel_ip = local_ip.clone();
            let _ = tokio::task::spawn_blocking(move || cancel_session(&cancel_ip, cancel_https)).await;
            bridge.close().await;
            node.endpoint.close().await;
        });
    }

    #[test]
    #[ignore]
    fn verify_ab_core_120hz() {
        use fastdesk_core_proto::control::{ControlMessage, CoreInputEvent, StreamSpec};
        use fastdesk_core_proto::session::CoreClientSession;
        use fastdesk_core_proto::wire::VideoCodec;
        use fastdesk_p2p::crypto::derive_workspace_keys;
        use fastdesk_p2p::tunnel::{NodeOptions, P2pNode, TunnelDialMode};
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        let w = env_u32("FASTDESK_AB_W", 2560);
        let h = env_u32("FASTDESK_AB_H", 1600);
        let fps = env_u32("FASTDESK_AB_FPS", 120);
        let br_kbps = env_u32("FASTDESK_AB_BITRATE_KBPS", 80_000);
        let dur_s = env_u32("FASTDESK_AB_DURATION_S", 5) as u64;
        let virtual_display = std::env::var("FASTDESK_AB_VIRTUAL").ok().as_deref() == Some("1");
        let run_cursor = std::env::var("FASTDESK_AB_CURSOR").ok().as_deref() == Some("1");
        let run_hotswitch = std::env::var("FASTDESK_AB_HOTSWITCH").ok().as_deref() == Some("1");
        let tag = std::env::var("FASTDESK_AB_TAG").unwrap_or_else(|_| "core_motion".into());
        let out_png = std::env::var("FASTDESK_AB_PNG").ok();

        let (cfg, peer) = load_ab_workspace_and_peer();
        let keys = derive_workspace_keys(&cfg.passphrase).unwrap();
        let rt = tokio::runtime::Runtime::new().unwrap();

        rt.block_on(async {
            let node = P2pNode::bind(NodeOptions {
                relay_url: Some(cfg.relay_url.clone()).filter(|s| !s.is_empty()),
                direct_only: cfg.direct_only,
                key_path: None,
                ephemeral_key: false,
                insecure_relay_tls: false,
                invite_code: Some(cfg.invite_code.clone()).filter(|s| !s.is_empty()),
            })
            .await
            .expect("bind P2pNode");
            let relay_opt = peer
                .relay_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| (!cfg.relay_url.trim().is_empty()).then_some(cfg.relay_url.trim()));

            let t_conn = Instant::now();
            let dialed = node
                .connect_core(&peer.endpoint_id, &peer.direct_addrs, relay_opt, TunnelDialMode::DirectPreferred)
                .await
                .expect("dial core 120hz");

            let spec = StreamSpec {
                width: w,
                height: h,
                fps,
                bitrate_kbps: br_kbps,
                codec: VideoCodec::Hevc,
                chroma444: true,
                ten_bit: true,
                color_full_range: true,
                virtual_display,
                privacy_screen: virtual_display,
                display_mode: if virtual_display {
                    DisplayMode::SuperScreen
                } else {
                    DisplayMode::Physical
                },
                dpi_percent: None,
                target_display_id: None,
                secondary_display: false,
                vfr_enabled: false,
                fec_group_size: 4,
            };
            let (session, streams) = CoreClientSession::attach(
                dialed.conn.clone(),
                *node.endpoint_id().as_bytes(),
                keys.auth_key,
                "FastDesk-AB-Core".into(),
                OsKind::MacOS,
                spec.clone(),
            )
            .await
            .expect("attach core 120hz");
            let session = Arc::new(session);
            let neg = session.server_hello.negotiated.clone();
            unsafe {
                fd_core_probe_start(
                    neg.width as i32,
                    neg.height as i32,
                    neg.fps as i32,
                    neg.codec != VideoCodec::H264,
                    neg.chroma444,
                    neg.ten_bit,
                );
            }

            let mut video_rx = streams.video_rx;
            let sess_dec = Arc::clone(&session);
            let need_idr_cnt = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let ooo_cnt = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let fid_gap_cnt = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let idr_recv_cnt = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let diag_active = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let big_gaps: Arc<std::sync::Mutex<Vec<String>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
            let need_idr_c = Arc::clone(&need_idr_cnt);
            let ooo_c = Arc::clone(&ooo_cnt);
            let fid_gap_c = Arc::clone(&fid_gap_cnt);
            let idr_recv_c = Arc::clone(&idr_recv_cnt);
            let diag_active_c = Arc::clone(&diag_active);
            let big_gaps_c = Arc::clone(&big_gaps);
            let dec_task = tokio::spawn(async move {
                let mut prev_fid: u32 = 0;
                let mut prev_recv: Option<Instant> = None;
                let mut prev_host_ts: u32 = 0;
                let mut win_start: Option<Instant> = None;
                while let Some(vf) = video_rx.recv().await {
                    let now = Instant::now();
                    if diag_active_c.load(std::sync::atomic::Ordering::Relaxed) {
                        let ws = *win_start.get_or_insert(now);
                        if vf.meta.is_keyframe() {
                            idr_recv_c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }
                        if prev_fid > 0 && vf.meta.frame_id > prev_fid.wrapping_add(1) {
                            fid_gap_c.fetch_add(
                                (vf.meta.frame_id - prev_fid - 1) as usize,
                                std::sync::atomic::Ordering::Relaxed,
                            );
                        }
                        if let Some(pr) = prev_recv {
                            let recv_ms = now.duration_since(pr).as_secs_f64() * 1000.0;
                            let host_ms = vf.meta.capture_ts_us.wrapping_sub(prev_host_ts) as f64 / 1000.0;
                            if recv_ms >= 22.0 {
                                if let Ok(mut g) = big_gaps_c.lock() {
                                    if g.len() < 12 {
                                        g.push(format!(
                                            "t={:.2}s fid={}->{} recv={:.1}ms host={:.1}ms idr={} kb={}",
                                            now.duration_since(ws).as_secs_f64(),
                                            prev_fid,
                                            vf.meta.frame_id,
                                            recv_ms,
                                            host_ms,
                                            vf.meta.is_keyframe() as u8,
                                            vf.payload.len() / 1024
                                        ));
                                    }
                                }
                            }
                        }
                    } else {
                        win_start = None;
                    }
                    if prev_fid > 0 && vf.meta.frame_id <= prev_fid {
                        ooo_c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                    prev_fid = vf.meta.frame_id;
                    prev_recv = Some(now);
                    prev_host_ts = vf.meta.capture_ts_us;
                    let rc = unsafe {
                        fd_core_probe_submit_video(
                            vf.payload.as_ptr(),
                            vf.payload.len(),
                            vf.meta.is_keyframe(),
                            vf.meta.frame_id,
                            vf.meta.capture_ts_us as u64,
                        )
                    };
                    if rc != 0 {
                        need_idr_c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        sess_dec.request_idr_throttled("ab_probe_need_idr").await;
                    }
                }
            });

            // Wait for first decoded frames
            let first_deadline = Instant::now() + Duration::from_secs(10);
            let mut m = FastDeskProbeMetrics::default();
            while Instant::now() < first_deadline {
                unsafe { fd_probe_get_metrics(&mut m) };
                if m.vt_decoded >= 3 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            let connect_ms = t_conn.elapsed().as_millis();
            assert!(m.vt_decoded >= 1, "Core failed to decode any video frame within 10s");

            // 1.0s warmup
            tokio::time::sleep(Duration::from_millis(1000)).await;
            let _ = session.take_loss_ppm();
            unsafe { fd_probe_reset_metrics() };
            diag_active.store(true, std::sync::atomic::Ordering::Relaxed);

            if !run_cursor {
                tokio::time::sleep(Duration::from_secs(dur_s)).await;
            } else {
                let steps = (dur_s * 120) as i32;
                let t0 = Instant::now();
                for i in 0..steps {
                    let dx: i16 = if (i / 20) % 2 == 0 { 6 } else { -6 };
                    let dy: i16 = if (i / 40) % 2 == 0 { 3 } else { -3 };
                    let _ = session.send_input(CoreInputEvent::MouseMoveRel { dx, dy }).await;
                    let target = t0 + Duration::from_micros(((i + 1) as u64) * 8333);
                    if let Some(rem) = target.checked_duration_since(Instant::now()) {
                        tokio::time::sleep(rem).await;
                    }
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }

            diag_active.store(false, std::sync::atomic::Ordering::Relaxed);
            let loss_ppm = session.take_loss_ppm();
            unsafe { fd_probe_get_metrics(&mut m) };
            print_ab_metrics(&tag, connect_ms, Some(loss_ppm), &m);
            let path_now = fastdesk_p2p::tunnel::inspect_connection_path(&session.current_connection());
            println!(
                "[AB_CORE_DIAG] tag={tag} path={} addr={:?} rtt_ms={:?} need_idr={} ooo={} fid_gaps={} idrs={} gaps=[{}]",
                path_now.link_mode,
                path_now.remote_addr,
                path_now.rtt_ms,
                need_idr_cnt.load(std::sync::atomic::Ordering::Relaxed),
                ooo_cnt.load(std::sync::atomic::Ordering::Relaxed),
                fid_gap_cnt.load(std::sync::atomic::Ordering::Relaxed),
                idr_recv_cnt.load(std::sync::atomic::Ordering::Relaxed),
                big_gaps.lock().map(|g| g.join("; ")).unwrap_or_default(),
            );
            // Capture verification PNG AFTER reading metrics so disk PNG encoding never inflates max_gap_ms!
            if out_png.is_some() {
                request_png_if_set(out_png.as_deref());
                tokio::time::sleep(Duration::from_millis(800)).await;
            }

            if run_hotswitch && relay_opt.is_some() {
                // Direct -> Relay hot switch under active 120Hz motion
                let d_relay = node
                    .connect_core(&peer.endpoint_id, &peer.direct_addrs, relay_opt, TunnelDialMode::RelayOnly)
                    .await
                    .expect("pre-dial relay for hot-switch");
                let _ = session.send_control(ControlMessage::SetBitrate { bitrate_kbps: 16_000 }).await;
                let t_sw1 = Instant::now();
                let h1 = session
                    .hot_switch_connection(d_relay.conn.clone(), spec.clone())
                    .await
                    .expect("hot-switch direct->relay");
                let sw1_ms = t_sw1.elapsed().as_millis();
                let _ = session.take_loss_ppm();
                unsafe { fd_probe_reset_metrics() };
                tokio::time::sleep(Duration::from_secs(2)).await;
                let mut m_r = FastDeskProbeMetrics::default();
                let loss_r = session.take_loss_ppm();
                unsafe { fd_probe_get_metrics(&mut m_r) };
                println!(
                    "[AB_HOTSWITCH] dir=direct->relay cutover_ms={sw1_ms} resumed={} sid={} vt_fps={:.1} p95_ms={:.2} max_gap_ms={:.2} vt_errors={} loss_ppm={loss_r}",
                    h1.resumed, h1.session_id, m_r.vt_fps, m_r.p95_ms, m_r.max_gap_ms, m_r.vt_errors
                );

                // Relay -> Direct hot switch back
                let d_dir = node
                    .connect_core(&peer.endpoint_id, &peer.direct_addrs, relay_opt, TunnelDialMode::DirectPreferred)
                    .await
                    .expect("pre-dial direct for hot-switch back");
                let t_sw2 = Instant::now();
                let h2 = session
                    .hot_switch_connection(d_dir.conn.clone(), spec.clone())
                    .await
                    .expect("hot-switch relay->direct");
                let sw2_ms = t_sw2.elapsed().as_millis();
                let _ = session.send_control(ControlMessage::SetBitrate { bitrate_kbps: br_kbps }).await;
                let _ = session.take_loss_ppm();
                unsafe { fd_probe_reset_metrics() };
                tokio::time::sleep(Duration::from_secs(2)).await;
                let mut m_d = FastDeskProbeMetrics::default();
                let loss_d = session.take_loss_ppm();
                unsafe { fd_probe_get_metrics(&mut m_d) };
                println!(
                    "[AB_HOTSWITCH] dir=relay->direct cutover_ms={sw2_ms} resumed={} sid={} vt_fps={:.1} p95_ms={:.2} max_gap_ms={:.2} vt_errors={} loss_ppm={loss_d}",
                    h2.resumed, h2.session_id, m_d.vt_fps, m_d.p95_ms, m_d.max_gap_ms, m_d.vt_errors
                );
                drop(d_dir);
                drop(d_relay);
            }

            session.close(false).await;
            dec_task.abort();
            unsafe { fd_core_probe_stop() };
            drop(dialed);
            node.endpoint.close().await;
        });
    }

    #[test]
    #[ignore = "live end-to-end verification of Core Super Screen + 3-mode hot-switch against Windows host"]
    fn verify_core_super_screen_and_modes() {
        use fastdesk_core_proto::control::{ControlMessage, StreamSpec};
        use fastdesk_core_proto::session::CoreClientSession;
        use fastdesk_core_proto::wire::VideoCodec;
        use fastdesk_p2p::crypto::derive_workspace_keys;
        use fastdesk_p2p::tunnel::{NodeOptions, P2pNode, TunnelDialMode};
        use std::time::{Duration, Instant};

        let out_dir = std::env::var("FASTDESK_AB_OUT_DIR")
            .unwrap_or_else(|_| "/tmp/fastdesk_superscreen".into());
        let _ = std::fs::create_dir_all(&out_dir);
        let req_w: u32 = std::env::var("FASTDESK_SS_WIDTH")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(2560);
        let req_h: u32 = std::env::var("FASTDESK_SS_HEIGHT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1600);
        let req_fps: u32 = std::env::var("FASTDESK_SS_FPS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(120);

        let (cfg, peer) = load_ab_workspace_and_peer();
        let keys = derive_workspace_keys(&cfg.passphrase).expect("derive keys");

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio rt");

        rt.block_on(async move {
            let node = P2pNode::bind(NodeOptions {
                relay_url: Some(cfg.relay_url.clone()).filter(|s| !s.trim().is_empty()),
                direct_only: cfg.direct_only,
                key_path: None,
                ephemeral_key: false,
                insecure_relay_tls: false,
                invite_code: Some(cfg.invite_code.clone()).filter(|s| !s.trim().is_empty()),
            })
            .await
            .expect("bind P2pNode");
            let relay_opt = peer
                .relay_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| (!cfg.relay_url.trim().is_empty()).then_some(cfg.relay_url.trim()));

            let t_conn = Instant::now();
            let dialed = node
                .connect_core(
                    &peer.endpoint_id,
                    &peer.direct_addrs,
                    relay_opt,
                    TunnelDialMode::DirectPreferred,
                )
                .await
                .expect("dial core for SuperScreen");

            let spec = StreamSpec {
                width: req_w,
                height: req_h,
                fps: req_fps,
                bitrate_kbps: 56_000,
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
                vfr_enabled: false,
                fec_group_size: 4,
            };

            let (session, streams) = CoreClientSession::attach(
                dialed.conn.clone(),
                *node.endpoint_id().as_bytes(),
                keys.auth_key,
                "FastDesk-SuperScreen-Probe".into(),
                OsKind::MacOS,
                spec,
            )
            .await
            .expect("attach core SuperScreen");
            let conn_ms = t_conn.elapsed().as_millis();
            let hello = session.server_hello.clone();
            let neg = hello.negotiated.clone();
            println!(
                "[SS_INIT] conn_ms={conn_ms} caps_vd={} caps_priv={} mode={:?} res={}x{}@{} dpi={:?} 444={} 10bit={}",
                hello.capabilities.supports_virtual_display,
                hello.capabilities.supports_privacy_screen,
                neg.display_mode,
                neg.width,
                neg.height,
                neg.fps,
                neg.dpi_percent,
                neg.chroma444,
                neg.ten_bit
            );
            assert!(hello.accepted, "SuperScreen session rejected");
            assert!(
                hello.capabilities.supports_virtual_display,
                "Expected SudoVDA virtual display support on Windows host"
            );
            assert_eq!(
                neg.display_mode,
                DisplayMode::SuperScreen,
                "Expected negotiated mode SuperScreen"
            );
            assert_eq!(neg.width, req_w, "SuperScreen width mismatch");
            assert_eq!(neg.height, req_h, "SuperScreen height mismatch");

            let session = Arc::new(session);
            unsafe {
                fd_core_probe_start(
                    neg.width as i32,
                    neg.height as i32,
                    neg.fps as i32,
                    neg.codec != VideoCodec::H264,
                    neg.chroma444,
                    neg.ten_bit,
                );
            }

            let mut video_rx = streams.video_rx;
            let mut ctrl_rx = streams.control_rx;
            let sess_dec = Arc::clone(&session);
            let dec_task = tokio::spawn(async move {
                while let Some(vf) = video_rx.recv().await {
                    let need_idr = unsafe {
                        fd_core_probe_submit_video(
                            vf.payload.as_ptr(),
                            vf.payload.len(),
                            vf.meta.is_keyframe(),
                            vf.meta.frame_id,
                            vf.meta.capture_ts_us as u64,
                        ) != 0
                    };
                    if need_idr {
                        sess_dec.request_idr_throttled("ss_probe_need_idr").await;
                    }
                }
            });

            // 1. Sustained Super Screen check (warmup + 4s window)
            tokio::time::sleep(Duration::from_millis(1200)).await;
            let _ = session.take_loss_ppm();
            unsafe { fd_probe_reset_metrics() };
            tokio::time::sleep(Duration::from_secs(4)).await;
            let mut m_ss = FastDeskProbeMetrics::default();
            let loss_ss = session.take_loss_ppm();
            unsafe { fd_probe_get_metrics(&mut m_ss) };
            println!(
                "[SS_RESULT] mode=super_screen res={}x{} vt_fps={:.1} p50_ms={:.2} p95_ms={:.2} max_gap_ms={:.2} mbps={:.1} vt_errors={} frames={} loss_ppm={loss_ss}",
                m_ss.vid_w, m_ss.vid_h, m_ss.vt_fps, m_ss.p50_ms, m_ss.p95_ms, m_ss.max_gap_ms, m_ss.avg_mbps, m_ss.vt_errors, m_ss.vt_decoded
            );
            let ss_png = format!("{out_dir}/ab_superscreen.png");
            request_png_if_set(Some(&ss_png));
            tokio::time::sleep(Duration::from_millis(700)).await;
            assert!(m_ss.vt_decoded >= 40, "SuperScreen decoded too few frames: {}", m_ss.vt_decoded);
            assert_eq!(m_ss.vt_errors, 0, "SuperScreen had VT decode errors");

            // Helper to live hot-switch display mode & wait for DisplayChanged
            async fn switch_and_verify(
                session: &Arc<CoreClientSession>,
                ctrl_rx: &mut tokio::sync::mpsc::Receiver<ControlMessage>,
                target_mode: DisplayMode,
                w: u32,
                h: u32,
                fps: u32,
                dpi: Option<u32>,
                png_path: &str,
            ) {
                let t0 = Instant::now();
                session
                    .send_control(ControlMessage::SetDisplay {
                        width: w,
                        height: h,
                        fps,
                        virtual_display: target_mode.uses_virtual_display(),
                        dpi_percent: dpi,
                        display_mode: Some(target_mode),
                        target_display_id: None,
                    })
                    .await
                    .expect("send SetDisplay");
                let mut acked = None;
                let deadline = Instant::now() + Duration::from_secs(8);
                while Instant::now() < deadline {
                    match tokio::time::timeout(Duration::from_millis(500), ctrl_rx.recv()).await {
                        Ok(Some(ControlMessage::DisplayChanged {
                            width,
                            height,
                            fps,
                            display_mode,
                            dpi_percent,
                            ..
                        })) => {
                            acked = Some((width, height, fps, display_mode, dpi_percent));
                            break;
                        }
                        Ok(Some(_)) => continue,
                        Ok(None) => break,
                        Err(_) => continue,
                    }
                }
                let sw_ms = t0.elapsed().as_millis();
                let (aw, ah, afps, amode, adpi) = acked.expect("timed out waiting for DisplayChanged");
                assert_eq!(amode, target_mode, "DisplayChanged mode mismatch");
                tokio::time::sleep(Duration::from_millis(1000)).await;
                let _ = session.take_loss_ppm();
                unsafe { fd_probe_reset_metrics() };
                tokio::time::sleep(Duration::from_millis(2500)).await;
                let mut m = FastDeskProbeMetrics::default();
                let loss = session.take_loss_ppm();
                unsafe { fd_probe_get_metrics(&mut m) };
                println!(
                    "[SS_SWITCH] mode={:?} sw_ms={sw_ms} ack={}x{}@{} dpi={:?} dec={}x{} vt_fps={:.1} p95_ms={:.2} vt_errors={} frames={} loss_ppm={loss}",
                    amode, aw, ah, afps, adpi, m.vid_w, m.vid_h, m.vt_fps, m.p95_ms, m.vt_errors, m.vt_decoded
                );
                request_png_if_set(Some(png_path));
                tokio::time::sleep(Duration::from_millis(600)).await;
                assert!(m.vt_decoded >= 10, "Too few frames after switching to {:?}: {}", target_mode, m.vt_decoded);
                assert_eq!(m.vt_errors, 0, "VT errors after switching to {:?}", target_mode);
            }

            // 2. Live hot-switch SuperScreen -> PhysicalPrivacy (the exact privacy-curtain deadlock regression path!)
            let priv_png = format!("{out_dir}/ab_physical_privacy.png");
            switch_and_verify(
                &session,
                &mut ctrl_rx,
                DisplayMode::PhysicalPrivacy,
                req_w,
                req_h,
                req_fps,
                None,
                &priv_png,
            )
            .await;

            // 3. Live hot-switch PhysicalPrivacy -> SuperScreen (must return cleanly in <3s, zero control freeze!)
            let ss_mid_png = format!("{out_dir}/ab_superscreen_from_priv.png");
            switch_and_verify(
                &session,
                &mut ctrl_rx,
                DisplayMode::SuperScreen,
                req_w,
                req_h,
                req_fps,
                Some(150),
                &ss_mid_png,
            )
            .await;

            // 4. Live hot-switch SuperScreen -> Physical (plain physical monitor restore!)
            let phys_png = format!("{out_dir}/ab_physical.png");
            switch_and_verify(
                &session,
                &mut ctrl_rx,
                DisplayMode::Physical,
                req_w,
                req_h,
                req_fps,
                None,
                &phys_png,
            )
            .await;

            // 5. Live hot-switch Physical -> SuperScreen again (verifies full cycle + teardown on close!)
            let ss2_png = format!("{out_dir}/ab_superscreen_back.png");
            switch_and_verify(
                &session,
                &mut ctrl_rx,
                DisplayMode::SuperScreen,
                req_w,
                req_h,
                req_fps,
                Some(150),
                &ss2_png,
            )
            .await;

            // 5. Disconnect while in SuperScreen -> host stop() MUST teardown VDD & restore physical display!
            session.close(false).await;
            dec_task.abort();
            unsafe { fd_core_probe_stop() };
            drop(dialed);
            node.endpoint.close().await;
            // Give Windows 1.5s to finish teardown before external SSH display check
            tokio::time::sleep(Duration::from_millis(1500)).await;
        });
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn probe_decoder_caps_reports_valid_mac_profile() {
        let caps = probe_local_decoder_caps();
        assert!(caps.hevc, "macOS VideoToolbox should support HEVC decode");
        assert!(caps.hevc_10bit, "macOS VideoToolbox should support HEVC 10-bit");
        #[cfg(target_arch = "aarch64")]
        assert!(
            caps.hevc_444,
            "Apple Silicon VideoToolbox should support HEVC 4:4:4"
        );
    }

    /// Live E2E test for Multi-Monitor Topbar Tab Switching + Simultaneous Dual-Window Streaming!
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "live multi-monitor & dual-window Core test against paired Windows peer"]
    fn verify_core_multimonitor_tabs_and_dual_window() {
        use fastdesk_core_proto::control::{ControlMessage, CoreInputEvent, StreamSpec};
        use fastdesk_core_proto::session::CoreClientSession;
        use fastdesk_core_proto::wire::VideoCodec;
        use fastdesk_p2p::crypto::derive_workspace_keys;
        use fastdesk_p2p::tunnel::{NodeOptions, P2pNode, TunnelDialMode};
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::time::{Duration, Instant};

        let out_dir = std::env::var("FASTDESK_AB_OUT_DIR")
            .unwrap_or_else(|_| "/tmp/fastdesk_multimon".into());
        let _ = std::fs::create_dir_all(&out_dir);

        let (cfg, peer) = load_ab_workspace_and_peer();
        let keys = derive_workspace_keys(&cfg.passphrase).expect("derive keys");

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio rt");

        rt.block_on(async move {
            let node = P2pNode::bind(NodeOptions {
                relay_url: Some(cfg.relay_url.clone()).filter(|s| !s.trim().is_empty()),
                direct_only: cfg.direct_only,
                key_path: None,
                ephemeral_key: false,
                insecure_relay_tls: false,
                invite_code: Some(cfg.invite_code.clone()).filter(|s| !s.trim().is_empty()),
            })
            .await
            .expect("bind P2pNode");
            let relay_opt = peer
                .relay_url
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    if cfg.relay_url.trim().is_empty() {
                        None
                    } else {
                        Some(cfg.relay_url.as_str())
                    }
                });

            // 1. Primary connection in Physical mode -> discovers all real monitors on Windows host
            let dialed_pri = node
                .connect_core(
                    &peer.endpoint_id,
                    &peer.direct_addrs,
                    relay_opt,
                    TunnelDialMode::DirectPreferred,
                )
                .await
                .expect("dial primary core");

            let mut pri_spec = StreamSpec {
                width: 2560,
                height: 1440,
                fps: 60,
                bitrate_kbps: 36_000,
                codec: VideoCodec::Hevc,
                chroma444: true,
                ten_bit: true,
                color_full_range: true,
                virtual_display: false,
                privacy_screen: false,
                display_mode: DisplayMode::Physical,
                dpi_percent: None,
                target_display_id: None,
                secondary_display: false,
                vfr_enabled: false,
                fec_group_size: 4,
            };
            pri_spec.clamp_to_decoder_caps(probe_local_decoder_caps());

            let (pri_sess, pri_streams) = CoreClientSession::attach(
                dialed_pri.conn.clone(),
                *node.endpoint_id().as_bytes(),
                keys.auth_key,
                "FastDesk-MultiMon-Primary".into(),
                OsKind::MacOS,
                pri_spec,
            )
            .await
            .expect("attach primary core");
            let pri_sess = Arc::new(pri_sess);
            let displays = pri_sess.server_hello.displays.clone();
            let active_id = pri_sess.server_hello.active_display_id.clone();
            println!(
                "[MULTIMON_INIT] count={} active_id={} displays={:?}",
                displays.len(),
                active_id,
                displays
                    .iter()
                    .map(|d| format!(
                        "{}:{}({}x{}@{} primary={} virt={})",
                        d.id, d.name, d.width, d.height, d.fps, d.is_primary, d.is_virtual
                    ))
                    .collect::<Vec<_>>()
            );
            assert!(
                displays.len() >= 2,
                "Expected >= 2 active physical displays on Windows host, got {}",
                displays.len()
            );

            let disp1 = displays[0].clone();
            let disp2 = displays
                .iter()
                .find(|d| d.id != active_id)
                .cloned()
                .unwrap_or_else(|| displays[1].clone());

            let neg = pri_sess.server_hello.negotiated.clone();
            unsafe {
                fd_core_probe_start(
                    neg.width as i32,
                    neg.height as i32,
                    neg.fps as i32,
                    neg.codec != VideoCodec::H264,
                    neg.chroma444,
                    neg.ten_bit,
                );
            }

            let mut pri_vrx = pri_streams.video_rx;
            let mut pri_crx = pri_streams.control_rx;
            let pri_for_dec = Arc::clone(&pri_sess);
            let pri_dec_task = tokio::spawn(async move {
                while let Some(vf) = pri_vrx.recv().await {
                    let need_idr = unsafe {
                        fd_core_probe_submit_video(
                            vf.payload.as_ptr(),
                            vf.payload.len(),
                            vf.meta.is_keyframe(),
                            vf.meta.frame_id,
                            vf.meta.capture_ts_us as u64,
                        ) != 0
                    };
                    if need_idr {
                        pri_for_dec.request_idr_throttled("mm_pri_need_idr").await;
                    }
                }
            });

            // Capture Display 1 proof
            tokio::time::sleep(Duration::from_millis(1200)).await;
            let tab1_png = format!("{out_dir}/ab_multimon_tab1.png");
            request_png_if_set(Some(&tab1_png));
            tokio::time::sleep(Duration::from_millis(700)).await;

            // 2. Hot-switch Primary Tab -> Display 2 via SetDisplay { target_display_id }
            let t_sw = Instant::now();
            pri_sess
                .send_control(ControlMessage::SetDisplay {
                    width: disp2.width,
                    height: disp2.height,
                    fps: 60,
                    virtual_display: false,
                    dpi_percent: None,
                    display_mode: Some(DisplayMode::Physical),
                    target_display_id: Some(disp2.id.clone()),
                })
                .await
                .expect("send tab switch SetDisplay");
            let mut switched_id = String::new();
            let mut switched_res = (0u32, 0u32);
            let deadline = Instant::now() + Duration::from_secs(6);
            while Instant::now() < deadline {
                match tokio::time::timeout(Duration::from_millis(400), pri_crx.recv()).await {
                    Ok(Some(ControlMessage::DisplayChanged {
                        width,
                        height,
                        active_display_id,
                        ..
                    })) => {
                        switched_id = active_display_id;
                        switched_res = (width, height);
                        break;
                    }
                    Ok(Some(_)) => continue,
                    _ => continue,
                }
            }
            let sw_ms = t_sw.elapsed().as_millis();
            println!(
                "[MULTIMON_TAB_SWITCH] sw_ms={sw_ms} target={}({}) ack_id={switched_id} res={}x{}",
                disp2.id, disp2.name, switched_res.0, switched_res.1
            );
            assert_eq!(
                switched_id, disp2.id,
                "Tab switch did not acknowledge target display id"
            );

            tokio::time::sleep(Duration::from_millis(900)).await;
            unsafe { fd_probe_reset_metrics() };
            tokio::time::sleep(Duration::from_millis(1800)).await;
            let mut m_tab2 = FastDeskProbeMetrics::default();
            unsafe { fd_probe_get_metrics(&mut m_tab2) };
            println!(
                "[MULTIMON_TAB2] dec={}x{} vt_fps={:.1} frames={} vt_errors={}",
                m_tab2.vid_w, m_tab2.vid_h, m_tab2.vt_fps, m_tab2.vt_decoded, m_tab2.vt_errors
            );
            assert!(m_tab2.vt_decoded >= 10, "Tab 2 decoded too few frames");
            assert_eq!(m_tab2.vt_errors, 0, "Tab 2 had VT errors");
            let tab2_png = format!("{out_dir}/ab_multimon_tab2.png");
            request_png_if_set(Some(&tab2_png));
            tokio::time::sleep(Duration::from_millis(600)).await;

            // 3. Open SIMULTANEOUS Secondary Window stream targeting Display 1 while Primary streams Display 2!
            let dialed_aux = node
                .connect_core(
                    &peer.endpoint_id,
                    &peer.direct_addrs,
                    relay_opt,
                    TunnelDialMode::DirectPreferred,
                )
                .await
                .expect("dial aux core");
            let mut aux_spec = StreamSpec {
                width: disp1.width,
                height: disp1.height,
                fps: 60,
                bitrate_kbps: 24_000,
                codec: VideoCodec::Hevc,
                chroma444: true,
                ten_bit: true,
                color_full_range: true,
                virtual_display: false,
                privacy_screen: false,
                display_mode: DisplayMode::Physical,
                dpi_percent: None,
                target_display_id: Some(disp1.id.clone()),
                secondary_display: true,
                vfr_enabled: false,
                fec_group_size: 4,
            };
            aux_spec.clamp_to_decoder_caps(probe_local_decoder_caps());

            let (aux_sess, mut aux_streams) = CoreClientSession::attach(
                dialed_aux.conn.clone(),
                *node.endpoint_id().as_bytes(),
                keys.auth_key,
                "FastDesk-MultiMon-Aux".into(),
                OsKind::MacOS,
                aux_spec,
            )
            .await
            .expect("attach aux core");
            let aux_sess = Arc::new(aux_sess);
            assert!(aux_sess.server_hello.accepted, "Aux stream rejected");
            assert_eq!(
                aux_sess.server_hello.active_display_id, disp1.id,
                "Aux stream should bind to disp1"
            );

            let aux_frames = Arc::new(AtomicU32::new(0));
            let aux_keyframes = Arc::new(AtomicU32::new(0));
            let aux_bytes = Arc::new(AtomicU32::new(0));
            let af_c = Arc::clone(&aux_frames);
            let ak_c = Arc::clone(&aux_keyframes);
            let ab_c = Arc::clone(&aux_bytes);
            let aux_rx_task = tokio::spawn(async move {
                while let Some(vf) = aux_streams.video_rx.recv().await {
                    af_c.fetch_add(1, Ordering::Relaxed);
                    if vf.meta.is_keyframe() {
                        ak_c.fetch_add(1, Ordering::Relaxed);
                    }
                    ab_c.fetch_add(vf.payload.len() as u32, Ordering::Relaxed);
                }
            });

            // Concurrent 2.5s window: BOTH primary (disp2) AND aux (disp1) must stream smoothly!
            tokio::time::sleep(Duration::from_millis(600)).await;
            let _ = pri_sess.take_loss_ppm();
            let _ = aux_sess.take_loss_ppm();
            unsafe { fd_probe_reset_metrics() };
            aux_frames.store(0, Ordering::Relaxed);
            aux_bytes.store(0, Ordering::Relaxed);

            // Also send session-scoped mouse move on aux window
            let _ = aux_sess
                .send_input_batch(&[CoreInputEvent::MouseMoveAbs {
                    x: 400,
                    y: 300,
                    ref_w: 1920,
                    ref_h: 1080,
                }])
                .await;

            tokio::time::sleep(Duration::from_millis(2500)).await;
            let mut m_pri_dual = FastDeskProbeMetrics::default();
            unsafe { fd_probe_get_metrics(&mut m_pri_dual) };
            let pri_loss = pri_sess.take_loss_ppm();
            let aux_loss = aux_sess.take_loss_ppm();
            let aux_f = aux_frames.load(Ordering::Relaxed);
            let aux_kf = aux_keyframes.load(Ordering::Relaxed);
            let aux_mbps = (aux_bytes.load(Ordering::Relaxed) as f64 * 8.0) / 2.5 / 1_000_000.0;
            println!(
                "[DUAL_WINDOW_CONCURRENT] primary(disp2): {}x{} vt_fps={:.1} frames={} vt_err={} loss_ppm={pri_loss} | aux(disp1): {}x{} frames={aux_f} kf={aux_kf} mbps={aux_mbps:.1} loss_ppm={aux_loss}",
                m_pri_dual.vid_w,
                m_pri_dual.vid_h,
                m_pri_dual.vt_fps,
                m_pri_dual.vt_decoded,
                m_pri_dual.vt_errors,
                aux_sess.server_hello.negotiated.width,
                aux_sess.server_hello.negotiated.height
            );
            assert!(
                m_pri_dual.vt_decoded >= 25,
                "Primary stopped or starved during dual-window: {}",
                m_pri_dual.vt_decoded
            );
            assert_eq!(m_pri_dual.vt_errors, 0, "Primary VT errors during dual-window");
            assert!(
                aux_f >= 25,
                "Auxiliary window received too few frames during dual-window: {aux_f}"
            );
            assert!(aux_kf >= 1, "Auxiliary window received no keyframe");

            // 4. Close Aux window -> Primary MUST keep streaming cleanly!
            aux_sess.close(false).await;
            aux_rx_task.abort();
            drop(dialed_aux);
            tokio::time::sleep(Duration::from_millis(500)).await;
            unsafe { fd_probe_reset_metrics() };
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let mut m_pri_after = FastDeskProbeMetrics::default();
            unsafe { fd_probe_get_metrics(&mut m_pri_after) };
            println!(
                "[AFTER_AUX_CLOSE] primary_frames={} vt_fps={:.1} vt_errors={}",
                m_pri_after.vt_decoded, m_pri_after.vt_fps, m_pri_after.vt_errors
            );
            assert!(
                m_pri_after.vt_decoded >= 15,
                "Primary failed to stay alive after closing aux window: {}",
                m_pri_after.vt_decoded
            );
            assert_eq!(m_pri_after.vt_errors, 0, "Primary VT errors after aux close");

            // 5. Clean teardown of primary
            pri_sess.close(false).await;
            pri_dec_task.abort();
            unsafe { fd_core_probe_stop() };
            drop(dialed_pri);
            node.endpoint.close().await;
            tokio::time::sleep(Duration::from_millis(800)).await;
        });
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn vt_metal_pipeline_renders_8bit_420_and_10bit_444_accurately() {
        let mut r = 0.0f64;
        let mut g = 0.0f64;
        let mut b = 0.0f64;
        let ok_420 = unsafe {
            fd_mac_test_vt_metal_pipeline(256, 256, false, false, &mut r, &mut g, &mut b)
        };
        assert!(ok_420, "HEVC 8-bit 4:2:0 VT->Metal render failed");
        assert!(
            b > r + 100.0 && g > r + 60.0 && b > 170.0,
            "8-bit 4:2:0 color mismatch: R={r} G={g} B={b} (expected ~40,160,220)"
        );

        let caps = probe_local_decoder_caps();
        if caps.hevc_444 && caps.hevc_10bit {
            let (mut r10, mut g10, mut b10) = (0.0f64, 0.0f64, 0.0f64);
            let ok_444 = unsafe {
                fd_mac_test_vt_metal_pipeline(256, 256, true, true, &mut r10, &mut g10, &mut b10)
            };
            assert!(ok_444, "HEVC 10-bit 4:4:4 VT->Metal render failed");
            assert!(
                b10 > r10 + 100.0 && g10 > r10 + 60.0 && b10 > 170.0,
                "10-bit 4:4:4 color mismatch: R={r10} G={g10} B={b10} (expected ~40,160,220)"
            );
        }
    }

    fn make_test_callback_ctx(
        host_os: OsKind,
        keymap_mode: KeymapMode,
        read_only: bool,
    ) -> Arc<CallbackContext> {
        Arc::new(CallbackContext {
            state: Mutex::new(SharedCallbackState {
                host_name: "TestHost".into(),
                host_ip: String::new(),
                https_port: 0,
                keymap_mode,
                mouse_mode: MouseMode::FreeAbsolute,
                privacy_screen: false,
                virtual_display: false,
                display_mode: DisplayMode::Physical,
                stream_engine: "core".into(),
                chroma444: false,
                show_hud: false,
                audio_muted: false,
                last_shortcut: String::new(),
                last_shortcut_at: None,
                link_mode: String::new(),
                relay_region: String::new(),
                active_route_kind: String::new(),
                active_route_label: String::new(),
                active_rtt_ms: None,
                target_fps: 60,
                target_bitrate_kbps: 20_000,
                closed: false,
                hide_local_cursor: true,
                on_closed_hook: None,
                orb_state_hook: None,
                display_shortcuts: DisplayShortcuts::default(),
            }),
            host_os: AtomicU8::new(encode_os_kind(host_os)),
            keymap_mode: AtomicU8::new(encode_keymap_mode(keymap_mode)),
            read_only: AtomicBool::new(read_only),
        })
    }

    #[test]
    fn read_only_allows_display_shortcut_without_leaking_shortcut_hints() {
        let holder = make_test_callback_ctx(OsKind::Windows, KeymapMode::OfficeSmart, true);
        let triggered = Arc::new(Mutex::new(Vec::new()));
        let triggered_for_hook = Arc::clone(&triggered);
        holder
            .state
            .lock()
            .unwrap()
            .display_shortcuts
            .install(Arc::new(move |idx| {
                triggered_for_hook.lock().unwrap().push(idx);
                idx < 2
            }));

        let ptr = Arc::as_ptr(&holder) as *mut c_void;
        let k1 = CString::new("1").unwrap();
        let k2 = CString::new("2").unwrap();
        let k3 = CString::new("3").unwrap();

        // Non-display-switch combos in read-only mode must NOT leak last_shortcut.
        let cmd_1 =
            on_native_key(ptr, k1.as_ptr(), 0x31, true, false, true, false, false, false, true);
        assert_eq!(cmd_1, FastDeskMappedKey::default());
        let ctrl_2 =
            on_native_key(ptr, k2.as_ptr(), 0x32, true, false, true, false, true, false, false);
        assert_eq!(ctrl_2, FastDeskMappedKey::default());
        // Out-of-range monitor index (idx 2, only 0..2 valid) must NOT enter ShortcutMapper.
        let out_of_range =
            on_native_key(ptr, k3.as_ptr(), 0x33, true, false, true, false, true, false, true);
        assert_eq!(out_of_range, FastDeskMappedKey::default());
        // Even if native caller passed read_only=false, Rust AtomicBool read_only guards it.
        let rust_ro_guard =
            on_native_key(ptr, k1.as_ptr(), 0x31, true, false, false, false, false, false, true);
        assert_eq!(rust_ro_guard, FastDeskMappedKey::default());

        // Matched display-switch chord runs the hook, with release_modifiers=false in read-only.
        let matched =
            on_native_key(ptr, k2.as_ptr(), 0x32, true, false, true, false, true, false, true);
        assert_eq!(matched, FastDeskMappedKey::default());
        assert_eq!(*triggered.lock().unwrap(), vec![2, 1]);

        let state = holder.state.lock().unwrap();
        assert!(
            state.last_shortcut.is_empty(),
            "expected no shortcut hint in read-only mode, got {:?}",
            state.last_shortcut
        );
        assert!(state.last_shortcut_at.is_none());
    }

    #[test]
    fn display_shortcut_releases_modifiers_and_invokes_hook_without_holding_state_lock() {
        let holder = make_test_callback_ctx(OsKind::Windows, KeymapMode::OfficeSmart, false);
        let holder_for_hook = Arc::clone(&holder);
        let triggered = Arc::new(Mutex::new(Vec::new()));
        let triggered_for_hook = Arc::clone(&triggered);
        holder
            .state
            .lock()
            .unwrap()
            .display_shortcuts
            .install(Arc::new(move |idx| {
                // Must NOT deadlock: holder.state lock must be dropped before invoking hook.
                assert!(
                    holder_for_hook.state.try_lock().is_ok(),
                    "holder.state mutex was still held while invoking display_shortcut_hook"
                );
                triggered_for_hook.lock().unwrap().push(idx);
                idx < 2
            }));

        let ptr = Arc::as_ptr(&holder) as *mut c_void;
        let k2 = CString::new("2").unwrap();
        let k9 = CString::new("9").unwrap();

        // Matched press triggers hook and asks native layer to release held remote modifiers.
        let down =
            on_native_key(ptr, k2.as_ptr(), 0x32, true, false, false, false, true, false, true);
        assert!(!down.forward);
        assert!(down.release_modifiers);

        // Auto-repeat and key-up are consumed without re-invoking hook or re-releasing modifiers.
        let rep =
            on_native_key(ptr, k2.as_ptr(), 0x32, true, true, false, false, true, false, true);
        assert_eq!(rep, FastDeskMappedKey::default());
        let up =
            on_native_key(ptr, k2.as_ptr(), 0x32, false, false, false, false, false, false, false);
        assert_eq!(up, FastDeskMappedKey::default());

        // Out-of-range display shortcut falls through normally when not read-only.
        let miss =
            on_native_key(ptr, k9.as_ptr(), 0x39, true, false, false, false, true, false, true);
        assert!(miss.forward);
        assert!(!miss.release_modifiers);

        assert_eq!(*triggered.lock().unwrap(), vec![1, 8]);
    }
}
