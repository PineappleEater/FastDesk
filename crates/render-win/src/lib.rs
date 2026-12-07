#[cfg(target_os = "windows")]
use fastdesk_moonlight_sys as _;

pub mod keymap;
#[cfg(target_os = "windows")]
mod mf_d3d11;
pub mod state;
#[cfg(target_os = "windows")]
mod wasapi_audio;
#[cfg(target_os = "windows")]
mod win32_native;

use fastdesk_moonlight_client::LaunchSessionInfo;
use fastdesk_proto::{KeymapMode, MouseMode, OsKind, StreamTelemetry};
use state::WinSharedState;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct WinStreamHandle {
    state: Arc<Mutex<WinSharedState>>,
    #[cfg(target_os = "windows")]
    native: win32_native::NativeWinHost,
}

unsafe impl Send for WinStreamHandle {}
unsafe impl Sync for WinStreamHandle {}

impl WinStreamHandle {
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        title: &str,
        host_name: String,
        host_os: OsKind,
        width: f64,
        height: f64,
        orb_hwnd: *mut c_void,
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
        let (host_ip, https_port, vw, vh) = launch
            .map(|l| (l.ip.clone(), l.https_port, l.width, l.height))
            .unwrap_or_else(|| (String::new(), 0, 2560, 1600));

        let shared = Arc::new(Mutex::new(WinSharedState {
            active: true,
            stream_connected: false,
            host_name,
            host_ip,
            https_port,
            host_os,
            keymap_mode,
            mouse_mode,
            privacy_screen,
            virtual_display,
            chroma444,
            codec_label: String::new(),
            show_hud: true,
            hud_opacity: 0.88,
            audio_muted: false,
            audio_muted_flag: Arc::new(AtomicBool::new(false)),
            last_shortcut: String::new(),
            last_shortcut_at: None,
            link_mode,
            relay_region,
            active_route_kind: String::new(),
            active_route_label: String::new(),
            active_rtt_ms: None,
            live_net_rtt_ms: None,
            target_fps,
            target_bitrate_kbps,
            measured_fps: 0.0,
            frame_time_ms: 0.0,
            bitrate_mbps: 0.0,
            video_w: vw,
            video_h: vh,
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
            orb_height: 38,
            orb_expanded: false,
            hover_topbar: false,
            closed: false,
            on_closed_hook: None,
        }));

        #[cfg(target_os = "windows")]
        let native = win32_native::NativeWinHost::open(
            title,
            width,
            height,
            orb_hwnd,
            Arc::clone(&shared),
            chroma444,
            launch,
        );
        #[cfg(not(target_os = "windows"))]
        let _ = (title, width, height, orb_hwnd);

        Self {
            state: shared,
            #[cfg(target_os = "windows")]
            native,
        }
    }

    pub fn resize_orb(&self, expanded: bool, width: f64, height: f64) {
        #[cfg(target_os = "windows")]
        self.native.resize_orb(expanded, width, height);
        #[cfg(not(target_os = "windows"))]
        let _ = (expanded, width, height);
    }

    pub fn toggle_fullscreen(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.is_fullscreen = !g.is_fullscreen;
        }
        #[cfg(target_os = "windows")]
        self.native.sync_window_mode();
    }

    pub fn move_stream_by(&self, dx: f64, dy: f64) {
        #[cfg(target_os = "windows")]
        self.native.move_by(dx, dy);
        #[cfg(not(target_os = "windows"))]
        let _ = (dx, dy);
    }

    #[allow(clippy::too_many_arguments)]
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
        if let Ok(mut g) = self.state.lock() {
            g.keymap_mode = keymap_mode;
            g.mouse_mode = mouse_mode;
            g.privacy_screen = privacy_screen;
            g.virtual_display = virtual_display;
            g.chroma444 = chroma444;
            g.show_hud = show_hud;
            g.audio_muted = audio_muted;
            g.audio_muted_flag.store(audio_muted, Ordering::Relaxed);
        }
    }

    pub fn set_hud_prefs(&self, show_hud: Option<bool>, opacity: Option<f32>) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(vis) = show_hud {
                g.show_hud = vis;
            }
            if let Some(op) = opacity {
                g.hud_opacity = op.clamp(0.15, 1.0);
            }
        }
    }

    pub fn set_appearance(&self, theme_mode: i32) {
        #[cfg(target_os = "windows")]
        self.native.set_appearance(theme_mode);
        #[cfg(not(target_os = "windows"))]
        let _ = theme_mode;
    }

    pub fn set_window_options(
        &self,
        scale_mode: i32,
        always_on_top: bool,
        mini_mode: bool,
        read_only: bool,
        fs_pin_topbar: bool,
    ) {
        if let Ok(mut g) = self.state.lock() {
            g.scale_mode = scale_mode;
            g.always_on_top = always_on_top;
            g.mini_mode = mini_mode;
            if mini_mode && g.is_fullscreen {
                g.is_fullscreen = false;
            }
            g.read_only = read_only;
            g.fs_pin_topbar = fs_pin_topbar;
        }
        #[cfg(target_os = "windows")]
        self.native.sync_window_mode();
    }

    pub fn set_topbar_hover(&self, hovered: bool) {
        #[cfg(target_os = "windows")]
        self.native.set_topbar_hover(hovered);
        #[cfg(not(target_os = "windows"))]
        let _ = hovered;
    }

    pub fn restart_stream(
        &self,
        virtual_display: bool,
        chroma444: bool,
        target_fps: u32,
        target_bitrate_kbps: u32,
        launch: &LaunchSessionInfo,
    ) {
        if let Ok(mut g) = self.state.lock() {
            g.host_ip = launch.ip.clone();
            g.https_port = launch.https_port;
            g.virtual_display = virtual_display;
            g.chroma444 = chroma444;
            g.target_fps = target_fps;
            g.target_bitrate_kbps = target_bitrate_kbps;
            g.video_w = launch.width;
            g.video_h = launch.height;
        }
        #[cfg(target_os = "windows")]
        self.native.restart_moonlight(chroma444, launch);
    }

    pub fn set_route_info(
        &self,
        link_mode: String,
        relay_region: String,
        route_kind: String,
        route_label: String,
        rtt_ms: Option<u32>,
    ) {
        if let Ok(mut g) = self.state.lock() {
            g.link_mode = link_mode;
            g.relay_region = relay_region;
            g.active_route_kind = route_kind;
            g.active_route_label = route_label;
            g.active_rtt_ms = rtt_ms;
            g.live_net_rtt_ms = None;
        }
    }

    pub fn set_on_closed_hook(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut g) = self.state.lock() {
            g.on_closed_hook = Some(hook);
        }
    }

    pub fn take_cancel_on_close(&self) -> Option<(String, u16)> {
        if let Ok(mut g) = self.state.lock() {
            let was = g.closed;
            g.closed = true;
            g.on_closed_hook = None;
            if !was && !g.host_ip.is_empty() && g.https_port > 0 {
                return Some((g.host_ip.clone(), g.https_port));
            }
        }
        None
    }

    pub fn telemetry(&self) -> StreamTelemetry {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .to_telemetry()
    }
}

pub fn set_native_window_appearance(hwnd_ptr: *mut c_void, theme_mode: i32) {
    #[cfg(target_os = "windows")]
    win32_native::apply_dwm_appearance(hwnd_ptr, theme_mode);
    #[cfg(not(target_os = "windows"))]
    let _ = (hwnd_ptr, theme_mode);
}

pub fn send_special_combo(combo_id: i32) {
    #[cfg(target_os = "windows")]
    win32_native::send_special_combo(combo_id);
    #[cfg(not(target_os = "windows"))]
    let _ = combo_id;
}

pub fn stop_moonlight_sync() {
    #[cfg(target_os = "windows")]
    win32_native::stop_moonlight_sync();
}

pub fn get_main_screen_pixels() -> (u32, u32) {
    #[cfg(target_os = "windows")]
    {
        win32_native::primary_screen_pixels()
    }
    #[cfg(not(target_os = "windows"))]
    {
        (2560, 1600)
    }
}
