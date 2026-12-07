use fastdesk_input_map::{KeyAction, Modifiers, ShortcutMapper};
use fastdesk_moonlight_client::{cancel_session, LaunchSessionInfo};
use fastdesk_proto::{KeymapMode, MouseMode, OsKind, StreamTelemetry};
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::{Arc, Mutex};

// Ensure static moonlight-common-c crate is linked
#[allow(unused_imports)]
use fastdesk_moonlight_sys::MOONLIGHT_LINKED;

#[repr(C)]
#[derive(Default)]
struct FastDeskMappedKey {
    forward: bool,
    vk_code: u16,
    modifiers: u8,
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
}

#[cfg(target_os = "macos")]
extern "C" {
    fn fastdesk_mac_open_stream(
        title: *const c_char,
        width: f64,
        height: f64,
        orb_ns_window: *mut c_void,
        ml_params: *const FastDeskMoonlightParams,
        key_cb: extern "C" fn(*mut c_void, *const c_char, u16, bool, bool, bool, bool, bool) -> FastDeskMappedKey,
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
        audio_muted: bool,
    );
    fn fastdesk_mac_set_appearance(handle: *mut c_void, theme_mode: i32);
    fn fastdesk_mac_set_nswindow_appearance(ns_window: *mut c_void, theme_mode: i32);
    fn fastdesk_mac_set_window_options(
        handle: *mut c_void,
        scale_mode: i32,
        always_on_top: bool,
        mini_mode: bool,
        read_only: bool,
        fs_pin_topbar: bool,
    );
    fn fastdesk_mac_set_topbar_hover(handle: *mut c_void, hovered: bool);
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
    fn fastdesk_mac_get_stats(handle: *mut c_void, out: *mut FastDeskMacStats);
    fn fastdesk_mac_close_stream(
        handle: *mut c_void,
        release_cb: extern "C" fn(*mut c_void),
        cb_ctx: *mut c_void,
    );
}

struct SharedCallbackState {
    host_name: String,
    host_ip: String,
    https_port: u16,
    host_os: OsKind,
    keymap_mode: KeymapMode,
    mouse_mode: MouseMode,
    privacy_screen: bool,
    virtual_display: bool,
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
    on_closed_hook: Option<Arc<dyn Fn() + Send + Sync>>,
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
        ("tailscale", "relay") => "UDP Relay · DERP".into(),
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

extern "C" fn on_native_key(
    ctx: *mut c_void,
    key: *const c_char,
    default_vk: u16,
    is_down: bool,
    shift: bool,
    ctrl: bool,
    opt: bool,
    cmd: bool,
) -> FastDeskMappedKey {
    if ctx.is_null() || key.is_null() {
        return FastDeskMappedKey::default();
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
        match mapper.map_key(&key_str, mods) {
            KeyAction::LocalGuard { reason } => {
                if is_down {
                    guard.last_shortcut = format!("[本地保护] {reason}");
                    guard.last_shortcut_at = Some(std::time::Instant::now());
                }
                return FastDeskMappedKey {
                    forward: false,
                    vk_code: 0,
                    modifiers: 0,
                };
            }
            KeyAction::Forward {
                modifiers, label, ..
            } => {
                if is_down && (shift || ctrl || opt || cmd) {
                    guard.last_shortcut = label;
                    guard.last_shortcut_at = Some(std::time::Instant::now());
                }
                return FastDeskMappedKey {
                    forward: true,
                    vk_code: default_vk,
                    modifiers: modifiers_to_moonlight_mask(modifiers),
                };
            }
        }
    }
    FastDeskMappedKey {
        forward: true,
        vk_code: default_vk,
        modifiers: 0,
    }
}

extern "C" fn on_native_closed(ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    let state = unsafe { &*(ctx as *const Mutex<SharedCallbackState>) };
    let (cancel_target, hook) = if let Ok(mut guard) = state.lock() {
        let was_closed = guard.closed;
        guard.closed = true;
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

        let cb_state = Arc::new(Mutex::new(SharedCallbackState {
            host_name,
            host_ip,
            https_port,
            host_os,
            keymap_mode,
            mouse_mode,
            privacy_screen,
            virtual_display,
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
            on_closed_hook: None,
        }));
        let cb_state_ptr = Arc::into_raw(Arc::clone(&cb_state));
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
            fastdesk_mac_set_visual_flags(raw, privacy_screen, chroma444, true, false);
            let c_init = safe_cstring(&init_badge);
            fastdesk_mac_set_hud_meta(raw, c_init.as_ptr(), target_bitrate_kbps, 0, init_is_relay);
        }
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
        audio_muted: bool,
    ) {
        if let Ok(mut g) = self.cb_state.lock() {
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
        }
    }

    pub fn set_hud_prefs(&self, show_hud: Option<bool>, opacity: Option<f32>) {
        let flags = if let Ok(mut g) = self.cb_state.lock() {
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
        let (keep_rtt, keep_badge, keep_relay) = if let Ok(mut g) = self.cb_state.lock() {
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
        let cap_kbps = if let Ok(mut g) = self.cb_state.lock() {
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

    pub fn set_on_closed_hook(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut g) = self.cb_state.lock() {
            g.on_closed_hook = Some(hook);
        }
    }

    pub fn take_cancel_on_close(&self) -> Option<(String, u16)> {
        if let Ok(mut g) = self.cb_state.lock() {
            let was_closed = g.closed;
            g.closed = true;
            g.on_closed_hook = None;
            if !was_closed && !g.host_ip.is_empty() && g.https_port > 0 {
                return Some((g.host_ip.clone(), g.https_port));
            }
        }
        None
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
        let g = self.cb_state.lock().unwrap_or_else(|e| e.into_inner());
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
        }
    }
}

pub fn set_nswindow_appearance(ns_window: *mut c_void, theme_mode: i32) {
    #[cfg(target_os = "macos")]
    unsafe {
        fastdesk_mac_set_nswindow_appearance(ns_window, theme_mode);
    }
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

impl Drop for MacStreamHandle {
    fn drop(&mut self) {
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

    extern "C" {
        fn fd_ml_probe_live_decode(params: *const FastDeskMoonlightParams, seconds: i32) -> i32;
        fn fd_ml_probe_session_step(
            params: *const FastDeskMoonlightParams,
            seconds: i32,
            keep_running: bool,
        ) -> i32;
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
        let port = 27989u16;
        let bitrate: u32 = std::env::var("FASTDESK_TEST_BITRATE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(80000);
        let secs: i32 = std::env::var("FASTDESK_TEST_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4);
        let l = launch_desktop_session(&ip, port, 2560, 1600, 120, bitrate, true)
            .expect("launch_desktop_session failed");
        println!(
            "Launched live session: rtsp={} codec_mask=0x{:x} bitrate={bitrate}",
            l.rtsp_session_url, l.codec_mask
        );
        let p = build_probe_params(&l, true);
        let decoded = unsafe { fd_ml_probe_live_decode(&p.raw, secs) };
        let _ = cancel_session(&l.ip, l.https_port);
        assert!(
            decoded > 0,
            "Live HEVC 10-bit 4:4:4 decode failed (rc={decoded})"
        );
    }

    #[test]
    #[ignore]
    fn verify_live_reconfigure_restart_host() {
        let ip = std::env::var("FASTDESK_TEST_HOST_IP")
            .expect("Set FASTDESK_TEST_HOST_IP to run live reconfigure test");
        let port = 27989u16;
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
}
