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
#[cfg(all(test, target_os = "windows"))]
mod win_lab_stream;

use fastdesk_core_proto::control::{CoreInputEvent, LocalDecoderCaps};
pub use fastdesk_render_api::{
    NativeAuxStreamHandle, NativeMediaFeeder, NativeStreamHandle, NativeVideoFeeder,
};
use fastdesk_moonlight_client::LaunchSessionInfo;
use fastdesk_proto::{DisplayMode, KeymapMode, MouseMode, OsKind, StreamTelemetry};
use state::WinSharedState;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct CoreMediaFeeder {
    #[cfg(target_os = "windows")]
    inner: win32_native::WinCoreMediaFeeder,
}

impl NativeVideoFeeder for CoreMediaFeeder {
    fn submit_video(&self, annexb: &[u8], is_idr: bool, frame_id: u32, pts_us: u64) -> bool {
        #[cfg(target_os = "windows")]
        {
            self.inner.submit_video(annexb, is_idr, frame_id, pts_us)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (annexb, is_idr, frame_id, pts_us);
            false
        }
    }
}

impl NativeMediaFeeder for CoreMediaFeeder {
    fn submit_audio(&self, opus_payload: &[u8]) {
        #[cfg(target_os = "windows")]
        self.inner.submit_audio(opus_payload);
        #[cfg(not(target_os = "windows"))]
        let _ = opus_payload;
    }
}

pub struct WinStreamHandle {
    state: Arc<Mutex<WinSharedState>>,
    #[cfg(target_os = "windows")]
    native: win32_native::NativeWinHost,
}

unsafe impl Send for WinStreamHandle {}
unsafe impl Sync for WinStreamHandle {}

impl WinStreamHandle {
    /// Only the primary Core window in free absolute mode owns a shape stream.
    #[cfg(target_os = "windows")]
    pub fn attach_cursor(
        &self,
        rx: tokio::sync::watch::Receiver<Option<fastdesk_core_proto::cursor_stream::WindowCursor>>,
    ) {
        self.native.attach_cursor(rx);
    }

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
            codec_label: String::new(),
            show_hud: true,
            hud_opacity: 0.88,
            display_filter_mode: 0,
            display_filter_strength: 0.65,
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
            frame_time_p99_ms: 0.0,
            fps_1pct_low: 0.0,
            bitrate_mbps: 0.0,
            last_video_frame_at: None,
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
            orb_state_hook: None,
            display_shortcuts: Default::default(),
            hide_local_cursor: true,
            core_full_range: true,
            is_aux_window: false,
            core_mode_active: Arc::new(AtomicBool::new(false)),
            core_input_cb: None,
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

    pub fn submit_core_video(
        &self,
        annexb: &[u8],
        is_idr: bool,
        frame_id: u32,
        pts_us: u64,
    ) -> bool {
        #[cfg(target_os = "windows")]
        {
            self.native
                .submit_core_video(annexb, is_idr, frame_id, pts_us)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (annexb, is_idr, frame_id, pts_us);
            false
        }
    }

    pub fn submit_core_audio(&self, opus_payload: &[u8]) {
        #[cfg(target_os = "windows")]
        self.native.submit_core_audio(opus_payload);
        #[cfg(not(target_os = "windows"))]
        let _ = opus_payload;
    }
}

impl NativeStreamHandle for WinStreamHandle {
    type Feeder = CoreMediaFeeder;

    fn resize_orb(&self, expanded: bool, width: f64, height: f64) {
        #[cfg(target_os = "windows")]
        self.native.resize_orb(expanded, width, height);
        #[cfg(not(target_os = "windows"))]
        let _ = (expanded, width, height);
    }

    fn toggle_fullscreen(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.is_fullscreen = !g.is_fullscreen;
        }
        #[cfg(target_os = "windows")]
        {
            self.native.reset_core_input();
            self.native.sync_window_mode();
        }
    }

    fn set_topbar_dragging(&self, _dragging: bool) {}

    fn move_stream_by(&self, dx: f64, dy: f64) {
        #[cfg(target_os = "windows")]
        self.native.move_by(dx, dy);
        #[cfg(not(target_os = "windows"))]
        let _ = (dx, dy);
    }

    #[allow(clippy::too_many_arguments)]
    fn update_options(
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
            #[cfg(target_os = "windows")]
            let input_mode_changed = g.keymap_mode != keymap_mode || g.mouse_mode != mouse_mode;
            g.keymap_mode = keymap_mode;
            g.mouse_mode = mouse_mode;
            g.privacy_screen = privacy_screen;
            g.virtual_display = virtual_display;
            g.chroma444 = chroma444;
            g.show_hud = show_hud;
            g.audio_muted = audio_muted;
            g.audio_muted_flag.store(audio_muted, Ordering::Relaxed);
            #[cfg(target_os = "windows")]
            if input_mode_changed {
                drop(g);
                if mouse_mode != MouseMode::FreeAbsolute {
                    self.native.withdraw_cursor();
                }
                self.native.reset_core_input();
            }
        }
    }

    fn set_hud_prefs(&self, show_hud: Option<bool>, opacity: Option<f32>) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(vis) = show_hud {
                g.show_hud = vis;
            }
            if let Some(op) = opacity {
                g.hud_opacity = op.clamp(0.15, 1.0);
            }
        }
    }

    fn set_display_filter(&self, mode: i32, strength: f32) {
        let clean_mode = if (0..=5).contains(&mode) { mode } else { 0 };
        let clean_strength = strength.clamp(0.0, 1.0);
        if let Ok(mut g) = self.state.lock() {
            g.display_filter_mode = clean_mode;
            g.display_filter_strength = clean_strength;
        }
        #[cfg(target_os = "windows")]
        self.native.set_display_filter(clean_mode, clean_strength);
    }

    fn set_appearance(&self, theme_mode: i32) {
        #[cfg(target_os = "windows")]
        self.native.set_appearance(theme_mode);
        #[cfg(not(target_os = "windows"))]
        let _ = theme_mode;
    }

    fn set_window_options(
        &self,
        scale_mode: i32,
        always_on_top: bool,
        mini_mode: bool,
        read_only: bool,
        fs_pin_topbar: bool,
    ) {
        if let Ok(mut g) = self.state.lock() {
            #[cfg(target_os = "windows")]
            let input_mode_changed = g.mini_mode != mini_mode
                || g.read_only != read_only
                || (mini_mode && g.is_fullscreen);
            g.scale_mode = scale_mode;
            g.always_on_top = always_on_top;
            g.mini_mode = mini_mode;
            if mini_mode && g.is_fullscreen {
                g.is_fullscreen = false;
            }
            g.read_only = read_only;
            g.fs_pin_topbar = fs_pin_topbar;
            #[cfg(target_os = "windows")]
            if input_mode_changed {
                drop(g);
                if read_only || mini_mode {
                    self.native.withdraw_cursor();
                }
                self.native.reset_core_input();
            }
        }
        #[cfg(target_os = "windows")]
        self.native.sync_window_mode();
    }

    fn set_topbar_hover(&self, hovered: bool) {
        #[cfg(target_os = "windows")]
        self.native.set_topbar_hover(hovered);
        #[cfg(not(target_os = "windows"))]
        let _ = hovered;
    }

    fn restart_stream(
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

    fn set_route_info(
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

    fn set_target_bitrate_kbps(&self, bitrate_kbps: u32) {
        if let Ok(mut g) = self.state.lock() {
            g.target_bitrate_kbps = bitrate_kbps;
        }
    }

    fn set_display_mode(&self, display_mode: DisplayMode) {
        if let Ok(mut g) = self.state.lock() {
            g.display_mode = display_mode;
            g.virtual_display = display_mode.uses_virtual_display();
            g.privacy_screen = display_mode.hides_physical_displays();
        }
    }

    fn set_stream_engine(&self, engine: &str) {
        if let Ok(mut g) = self.state.lock() {
            g.stream_engine = engine.to_string();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn attach_core_session(
        &self,
        width: u32,
        height: u32,
        fps: u32,
        is_hevc: bool,
        chroma444: bool,
        ten_bit: bool,
        input_cb: Arc<dyn Fn(CoreInputEvent) + Send + Sync>,
    ) {
        if let Ok(mut g) = self.state.lock() {
            g.video_w = width;
            g.video_h = height;
            g.target_fps = fps;
            g.chroma444 = chroma444;
            g.stream_engine = "core".into();
        }
        #[cfg(target_os = "windows")]
        self.native
            .attach_core_session(width, height, fps, is_hevc, chroma444, ten_bit, input_cb);
        #[cfg(not(target_os = "windows"))]
        let _ = (is_hevc, ten_bit, input_cb);
    }

    fn core_feeder(&self) -> Self::Feeder {
        CoreMediaFeeder {
            #[cfg(target_os = "windows")]
            inner: self.native.core_feeder(),
        }
    }

    fn update_core_rtt(&self, rtt_ms: u32) {
        if let Ok(mut g) = self.state.lock() {
            g.active_rtt_ms = Some(rtt_ms);
            g.live_net_rtt_ms = Some(rtt_ms);
        }
    }

    fn set_on_closed_hook(&self, hook: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut g) = self.state.lock() {
            g.on_closed_hook = Some(hook);
        }
    }

    fn set_display_shortcut_hook(&self, hook: Arc<dyn Fn(usize) -> bool + Send + Sync>) {
        if let Ok(mut state) = self.state.lock() {
            state.display_shortcuts.install(hook);
        }
    }

    fn set_orb_state_hook(&self, hook: Arc<dyn Fn(bool, bool) + Send + Sync>) {
        if let Ok(mut g) = self.state.lock() {
            g.orb_state_hook = Some(hook);
        }
        #[cfg(target_os = "windows")]
        self.native.sync_window_mode();
    }

    fn set_hide_local_cursor(&self, hide: bool) {
        if let Ok(mut g) = self.state.lock() {
            g.hide_local_cursor = hide;
        }
        #[cfg(target_os = "windows")]
        self.native.refresh_cursor();
    }

    fn update_video_size(&self, width: u32, height: u32) {
        let w = width.max(64);
        let h = height.max(64);
        if let Ok(mut g) = self.state.lock() {
            g.video_w = w;
            g.video_h = h;
        }
        #[cfg(target_os = "windows")]
        self.native.update_video_size(w, h);
    }

    fn set_core_color_full_range(&self, full_range: bool) {
        if let Ok(mut g) = self.state.lock() {
            g.core_full_range = full_range;
        }
        #[cfg(target_os = "windows")]
        self.native.set_core_color_full_range(full_range);
    }

    fn take_cancel_on_close(&self) -> Option<(String, u16)> {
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

    fn telemetry(&self) -> StreamTelemetry {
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

/// Probe real Windows MediaFoundation D3D11 hardware decode capabilities.
/// Verifies both synchronous HEVC MFT activation and DXVA2/D3D11 `Main444_10` (`Y410`) /
/// `Main444` (`AYUV`) + D3D11 VideoProcessor input support on the selected DXGI adapter.
pub fn probe_local_decoder_caps() -> LocalDecoderCaps {
    #[cfg(target_os = "windows")]
    {
        let hevc = mf_d3d11::probe_hevc_decoder_available();
        let hevc_444 = hevc && mf_d3d11::probe_hevc_444_decoder_available();
        LocalDecoderCaps {
            hevc,
            hevc_10bit: hevc,
            hevc_444,
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        LocalDecoderCaps::default()
    }
}

#[derive(Clone)]
pub struct WinAuxMediaFeeder {
    inner: CoreMediaFeeder,
}

impl NativeVideoFeeder for WinAuxMediaFeeder {
    fn submit_video(&self, annexb: &[u8], is_idr: bool, frame_id: u32, pts_us: u64) -> bool {
        self.inner.submit_video(annexb, is_idr, frame_id, pts_us)
    }
}

/// Independent native Windows secondary stream window for simultaneous multi-monitor viewing.
pub struct WinAuxStreamHandle {
    inner: Mutex<Option<WinStreamHandle>>,
    feeder: WinAuxMediaFeeder,
}

impl WinAuxStreamHandle {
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
        host_os: OsKind,
        keymap_mode: KeymapMode,
        full_range: bool,
    ) -> Self {
        let handle = WinStreamHandle::open(
            title,
            title.to_string(),
            host_os,
            win_w,
            win_h,
            std::ptr::null_mut(),
            keymap_mode,
            MouseMode::FreeAbsolute,
            false,
            false,
            chroma444,
            "direct".into(),
            "p2p-direct".into(),
            fps,
            24_000,
            None,
        );
        if let Ok(mut g) = handle.state.lock() {
            g.is_aux_window = true;
            g.show_hud = false;
        }
        handle.set_core_color_full_range(full_range);
        handle.set_on_closed_hook(on_closed);
        handle.attach_core_session(vid_w, vid_h, fps, is_hevc, chroma444, ten_bit, input_cb);
        let feeder = WinAuxMediaFeeder {
            inner: handle.core_feeder(),
        };
        Self {
            inner: Mutex::new(Some(handle)),
            feeder,
        }
    }
}

impl NativeAuxStreamHandle for WinAuxStreamHandle {
    type Feeder = WinAuxMediaFeeder;

    fn feeder(&self) -> Self::Feeder {
        self.feeder.clone()
    }

    fn close(&self) {
        // Native shutdown may wait for the window thread. Never hold the slot lock then.
        let handle = self.inner.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(h) = handle {
            let _ = h.take_cancel_on_close();
        }
    }
}

impl Drop for WinAuxStreamHandle {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastdesk_core_proto::control::StreamSpec;
    use fastdesk_core_proto::wire::VideoCodec;
    use fastdesk_proto::DisplayMode;

    #[test]
    fn win_decoder_caps_never_requests_unsupported_444() {
        let make_spec = || StreamSpec {
            width: 2560,
            height: 1600,
            fps: 60,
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

        let caps = probe_local_decoder_caps();
        let mut spec = make_spec();
        spec.clamp_to_decoder_caps(caps);
        if caps.hevc_444 {
            assert_eq!(spec.codec, VideoCodec::Hevc);
            assert!(
                spec.chroma444,
                "4:4:4-capable Windows hardware decoder must preserve HEVC 4:4:4"
            );
            assert_eq!(spec.ten_bit, caps.hevc_10bit);
        } else if caps.hevc {
            assert_eq!(spec.codec, VideoCodec::Hevc);
            assert!(
                !spec.chroma444,
                "Non-4:4:4 Windows decoder must clamp 4:4:4 -> 4:2:0"
            );
        } else {
            assert_eq!(spec.codec, VideoCodec::H264);
            assert!(!spec.chroma444);
            assert!(!spec.ten_bit);
        }

        // Verify explicit clamping matrix across all capability tiers
        let mut s_full = make_spec();
        s_full.clamp_to_decoder_caps(LocalDecoderCaps {
            hevc: true,
            hevc_10bit: true,
            hevc_444: true,
        });
        assert_eq!(s_full.codec, VideoCodec::Hevc);
        assert!(s_full.chroma444 && s_full.ten_bit);

        let mut s_420 = make_spec();
        s_420.clamp_to_decoder_caps(LocalDecoderCaps {
            hevc: true,
            hevc_10bit: true,
            hevc_444: false,
        });
        assert_eq!(s_420.codec, VideoCodec::Hevc);
        assert!(!s_420.chroma444 && s_420.ten_bit);

        let mut s_h264 = make_spec();
        s_h264.clamp_to_decoder_caps(LocalDecoderCaps {
            hevc: false,
            hevc_10bit: false,
            hevc_444: false,
        });
        assert_eq!(s_h264.codec, VideoCodec::H264);
        assert!(!s_h264.chroma444 && !s_h264.ten_bit);
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "live Win client -> Mac Core host E2E negotiation & video frame test"]
    fn verify_win_client_to_mac_core_420_negotiation() {
        use fastdesk_core_proto::session::CoreClientSession;
        use fastdesk_p2p::crypto::derive_workspace_keys;
        use fastdesk_p2p::tunnel::{NodeOptions, P2pNode, TunnelDialMode};
        use fastdesk_proto::WorkspaceConfig;
        use std::time::Duration;

        let cfg_path = dirs::config_dir()
            .expect("config_dir")
            .join("FastDesk")
            .join("workspace.json");
        let raw = std::fs::read_to_string(&cfg_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", cfg_path.display()));
        let cfg: WorkspaceConfig =
            serde_json::from_str(raw.trim_start_matches('\u{feff}')).expect("parse workspace.json");
        let peer = cfg
            .known_peers
            .iter()
            .find(|p| p.os == OsKind::MacOS)
            .cloned()
            .expect("no paired macOS peer found in Windows workspace.json");
        let keys = derive_workspace_keys(&cfg.passphrase).expect("derive keys");

        let caps = probe_local_decoder_caps();
        println!(
            "[WIN_TO_MAC] local_caps={caps:?} target={} ep={}",
            peer.name, peer.endpoint_id
        );

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio rt");

        rt.block_on(async move {
            let node = P2pNode::bind(NodeOptions {
                relay_url: Some(cfg.relay_url.clone()).filter(|s| !s.trim().is_empty()),
                direct_only: cfg.direct_only,
                key_path: None,
                ephemeral_key: true,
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

            let dialed = node
                .connect_core(
                    &peer.endpoint_id,
                    &peer.direct_addrs,
                    relay_opt,
                    TunnelDialMode::DirectPreferred,
                )
                .await
                .expect("dial Mac Core host");

            let mut spec = StreamSpec {
                width: 1920,
                height: 1200,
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
                target_display_id: None,
                secondary_display: false,
                vfr_enabled: false,
                fec_group_size: 4,
            };
            spec.clamp_to_decoder_caps(caps);

            let (session, mut streams) = CoreClientSession::attach(
                dialed.conn.clone(),
                *node.endpoint_id().as_bytes(),
                keys.auth_key,
                "FastDesk-Win-Probe".into(),
                OsKind::Windows,
                spec,
            )
            .await
            .expect("attach to Mac Core host");

            let hello = session.server_hello.clone();
            println!(
                "[WIN_TO_MAC] accepted={} codec={:?} 444={} 10bit={} res={}x{}@{} displays={} active_id={}",
                hello.accepted,
                hello.negotiated.codec,
                hello.negotiated.chroma444,
                hello.negotiated.ten_bit,
                hello.negotiated.width,
                hello.negotiated.height,
                hello.negotiated.fps,
                hello.displays.len(),
                hello.active_display_id
            );
            assert!(hello.accepted, "Mac host rejected Win client");
            if !caps.hevc_444 {
                assert!(
                    !hello.negotiated.chroma444,
                    "Mac host must honor Win client 4:2:0 clamp"
                );
            }
            assert!(
                !hello.displays.is_empty(),
                "Mac host should report >= 1 active display"
            );

            let neg = hello.negotiated.clone();
            let vfmt = if neg.codec == VideoCodec::H264 {
                0x0001
            } else if neg.chroma444 && neg.ten_bit {
                0x0800
            } else if neg.chroma444 {
                0x0400
            } else if neg.ten_bit {
                0x0200
            } else {
                0x0100
            };

            // Test bidirectional Win -> Mac input injection (safe 2px gentle nudge + return)
            let _ = session
                .send_input_batch(&[
                    CoreInputEvent::MouseMoveRel { dx: 2, dy: 0 },
                    CoreInputEvent::MouseMoveRel { dx: -2, dy: 0 },
                ])
                .await;

            let mut received: Vec<(Vec<u8>, u64, bool)> = Vec::new();
            let mut keyframes = 0u32;
            let mut total_bytes = 0usize;
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            while tokio::time::Instant::now() < deadline && received.len() < 45 {
                match tokio::time::timeout(Duration::from_millis(500), streams.video_rx.recv())
                    .await
                {
                    Ok(Some(vf)) => {
                        let is_kf = vf.meta.is_keyframe();
                        if is_kf {
                            keyframes += 1;
                        }
                        total_bytes += vf.payload.len();
                        received.push((vf.payload.to_vec(), vf.meta.capture_ts_us as u64, is_kf));
                    }
                    Ok(None) => break,
                    Err(_) => continue,
                }
            }
            let loss_ppm = session.take_loss_ppm();
            let frames = received.len() as u32;
            assert!(frames >= 20, "Too few frames from Mac Core host: {frames}");
            assert!(keyframes >= 1, "No keyframe received from Mac Core host");

            let first_kf = received.iter().position(|(_, _, kf)| *kf).unwrap_or(0);
            let mut bgras: Vec<(String, Vec<u8>)> = Vec::new();
            for adapter_pref in ["nvidia", "intel"] {
                let mut dec =
                    mf_d3d11::D3d11MfDecoder::new_offscreen(adapter_pref, neg.width, neg.height)
                        .unwrap_or_else(|e| panic!("init Win offscreen({adapter_pref}) failed: {e}"));
                dec.configure(vfmt, neg.width, neg.height, neg.fps, neg.color_full_range)
                    .unwrap_or_else(|e| panic!("configure({adapter_pref}) failed: {e}"));
                let t0 = std::time::Instant::now();
                let mut decoded = 0u32;
                for (payload, ts, _) in &received[first_kf..] {
                    if dec.submit_annexb(payload, *ts).unwrap_or(false) {
                        decoded += 1;
                    }
                }
                if dec.drain_remaining() {
                    decoded += 1;
                }
                let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / (decoded.max(1) as f64);
                let bgra = dec.readback_bgra().expect("readback_bgra");
                let mut sum = 0u64;
                let mut cnt = 0u64;
                let mut non_zero = 0usize;
                for px in bgra.chunks_exact(4).step_by(16) {
                    let y = (px[2] as u64 * 21 + px[1] as u64 * 72 + px[0] as u64 * 7) / 100;
                    sum += y;
                    cnt += 1;
                    if px[0] > 4 || px[1] > 4 || px[2] > 4 {
                        non_zero += 1;
                    }
                }
                let mean_luma = sum as f64 / cnt.max(1) as f64;
                println!(
                    "[WIN_TO_MAC_RESULT] pref={adapter_pref} adapter='{}' fmt={:?} full_range={} frames={frames} keyframes={keyframes} decoded={decoded} avg_ms={avg_ms:.2} bytes={total_bytes} loss_ppm={loss_ppm} mean_luma={mean_luma:.1} non_zero={non_zero}",
                    dec.adapter_name(),
                    dec.pixel_fmt(),
                    dec.stream_full_range()
                );
                assert!(decoded >= 1, "{adapter_pref} decoded 0 frames from Mac Core stream");
                if caps.hevc_444 && hello.negotiated.chroma444 {
                    assert_eq!(
                        dec.pixel_fmt(),
                        mf_d3d11::MftPixelFmt::Y410,
                        "{adapter_pref} must decode Mac 10-bit 4:4:4 stream directly to Y410!"
                    );
                }
                assert!(non_zero > 100, "{adapter_pref} decoded Mac frame appears black");
                bgras.push((adapter_pref.to_string(), bgra));
            }
            if bgras.len() == 2 {
                let mut diff = 0u64;
                let mut cnt = 0u64;
                for (a, b) in bgras[0].1.chunks_exact(4).zip(bgras[1].1.chunks_exact(4)).step_by(16) {
                    diff += (a[0] as i32 - b[0] as i32).unsigned_abs() as u64
                        + (a[1] as i32 - b[1] as i32).unsigned_abs() as u64
                        + (a[2] as i32 - b[2] as i32).unsigned_abs() as u64;
                    cnt += 3;
                }
                let mad = diff as f64 / cnt.max(1) as f64;
                println!("[WIN_TO_MAC_DUAL_GPU_XCHECK] nvidia vs intel Y410 MAD={mad:.2}");
                assert!(mad < 5.0, "NVIDIA vs Intel Y410 decoded Mac frame MAD too high: {mad:.2}");
            }

            session.close(false).await;
            drop(dialed);
            node.endpoint.close().await;
        });
    }

    #[cfg(target_os = "windows")]
    const NVENC_REXT10_444_MASK: u32 = 0x0010_0000;

    #[cfg(target_os = "windows")]
    static WINDOWS_GPU_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[cfg(target_os = "windows")]
    struct Win444Readiness {
        mft: bool,
        nvidia_y410: bool,
        intel_y410: bool,
        host_mask: u32,
    }

    #[cfg(target_os = "windows")]
    impl Win444Readiness {
        fn nvenc_mode3(&self) -> bool {
            (self.host_mask & NVENC_REXT10_444_MASK) != 0
        }

        fn ready(&self) -> bool {
            self.mft && self.nvidia_y410 && self.intel_y410 && self.nvenc_mode3()
        }
    }

    #[cfg(target_os = "windows")]
    fn report_win_444_readiness() -> Win444Readiness {
        let readiness = Win444Readiness {
            mft: mf_d3d11::probe_hevc_decoder_available(),
            nvidia_y410: mf_d3d11::probe_hevc_444_test_adapter("nvidia"),
            intel_y410: mf_d3d11::probe_hevc_444_test_adapter("intel"),
            host_mask: fastdesk_host_win::probe_win_codecs_mask(),
        };
        println!(
            "[WIN_444_GATE] ready={} mft={} nvidia_y410={} intel_y410={} nvenc_mode3={} host_mask=0x{:x}",
            u8::from(readiness.ready()),
            u8::from(readiness.mft),
            u8::from(readiness.nvidia_y410),
            u8::from(readiness.intel_y410),
            u8::from(readiness.nvenc_mode3()),
            readiness.host_mask,
        );
        readiness
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn win_444_readiness_requires_mft_y410_on_both_adapters_and_nvenc_mode3() {
        let ready = Win444Readiness {
            mft: true,
            nvidia_y410: true,
            intel_y410: true,
            host_mask: NVENC_REXT10_444_MASK | 0x0000_0101,
        };
        assert!(ready.ready());
        assert!(!Win444Readiness {
            mft: false,
            ..ready
        }
        .ready());
        assert!(!Win444Readiness {
            nvidia_y410: false,
            ..ready
        }
        .ready());
        assert!(!Win444Readiness {
            intel_y410: false,
            ..ready
        }
        .ready());
        // HEVC Main, Main10, or 8-bit 4:4:4 cannot provide a 10-bit 4:4:4 stream.
        assert!(!Win444Readiness {
            host_mask: 0x0008_0301,
            ..ready
        }
        .ready());
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "Windows GPU capability probe without desktop capture"]
    fn probe_win_444_test_readiness() {
        let _test_lock = WINDOWS_GPU_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        report_win_444_readiness();
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "requires NVIDIA NVENC mode 3 and a Windows HEVC decoder with Y410 output"]
    fn verify_win_nvidia_pattern_y410() {
        use std::time::Instant;

        const WIDTH: u32 = 1280;
        const HEIGHT: u32 = 720;
        const FPS: u32 = 60;
        // The synthetic source is red, green, blue, yellow in raster order on
        // the IDR, and cycles those four colors on consecutive frames.
        const EXPECTED_RGB: [[f64; 3]; 4] = [
            [230.0, 26.0, 26.0],
            [26.0, 217.0, 26.0],
            [26.0, 26.0, 230.0],
            [217.0, 217.0, 26.0],
        ];

        let _test_lock = WINDOWS_GPU_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let frames = fastdesk_host_win::test_nvenc_same_gpu_pattern()
            .expect("NVIDIA synthetic same-device encoding failed");
        let mut decoder = mf_d3d11::D3d11MfDecoder::new_offscreen("nvidia", WIDTH, HEIGHT)
            .expect("NVIDIA offscreen decoder init failed");
        decoder
            .configure(0x0800, WIDTH, HEIGHT, FPS, true)
            .expect("configure NVIDIA offscreen decoder for HEVC 10-bit 4:4:4");

        let width = WIDTH as usize;
        let height = HEIGHT as usize;
        let mut rotations = [false; 4];
        let mut worst_mean_error = 0.0_f64;
        let mut worst_channel_error = 0.0_f64;
        let mut check_output = |decoder: &mf_d3d11::D3d11MfDecoder, output: usize| {
            assert_eq!(decoder.pixel_fmt(), mf_d3d11::MftPixelFmt::Y410);
            let bgra = decoder.readback_bgra().expect("NVIDIA Y410 BGRA readback");
            assert_eq!(bgra.len(), width * height * 4);

            let mut observed = [[0.0; 3]; 4];
            for (region, rgb) in observed.iter_mut().enumerate() {
                let center_x = width * (1 + 2 * (region % 2)) / 4;
                let center_y = height * (1 + 2 * (region / 2)) / 4;
                let mut samples = 0;
                // Stay inside the color blocks so the metric excludes their edges.
                for y in (center_y - 48..center_y + 48).step_by(8) {
                    for x in (center_x - 64..center_x + 64).step_by(8) {
                        let index = (y * width + x) * 4;
                        rgb[0] += f64::from(bgra[index + 2]);
                        rgb[1] += f64::from(bgra[index + 1]);
                        rgb[2] += f64::from(bgra[index]);
                        samples += 1;
                    }
                }
                for channel in rgb {
                    *channel /= f64::from(samples);
                }
            }

            // ProcessOutput may lag ProcessInput. Match colors against the
            // four valid rotations independent of the submission index.
            let (rotation, mean_error, channel_error) = (0..4)
                .map(|rotation| {
                    let mut total = 0.0;
                    let mut max_channel = 0.0_f64;
                    for (region, rgb) in observed.iter().enumerate() {
                        for (actual, expected) in
                            rgb.iter().zip(EXPECTED_RGB[(region + rotation) % 4])
                        {
                            let delta = (actual - expected).abs();
                            total += delta;
                            max_channel = max_channel.max(delta);
                        }
                    }
                    (rotation, total / 12.0, max_channel)
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .expect("at least one candidate color rotation");
            println!(
                "[WIN_NVENC_PATTERN_Y410] output={output} rotation={rotation} rgb={observed:.1?} mean_error={mean_error:.2} max_channel_error={channel_error:.2}"
            );
            assert!(
                mean_error < 24.0 && channel_error < 42.0,
                "synthetic Y410 color blocks were outside tolerance"
            );
            rotations[rotation] = true;
            worst_mean_error = worst_mean_error.max(mean_error);
            worst_channel_error = worst_channel_error.max(channel_error);
        };

        let started = Instant::now();
        let mut output_updates = 0;
        for (index, (annexb, _)) in frames.iter().enumerate() {
            let pts_us = index as u64 * 1_000_000 / u64::from(FPS);
            if decoder
                .submit_annexb(annexb, pts_us)
                .unwrap_or_else(|e| panic!("submit synthetic NVENC frame {index}: {e}"))
            {
                output_updates += 1;
                check_output(&decoder, output_updates);
            }
        }
        if decoder.drain_remaining() {
            output_updates += 1;
            check_output(&decoder, output_updates);
        }
        let distinct_rotations = rotations.iter().filter(|rotation| **rotation).count();
        println!(
            "[WIN_NVENC_PATTERN_Y410] adapter='{}' fmt={:?} full_range={} encoded={} output_updates={output_updates} distinct_rotations={distinct_rotations} worst_mean_error={worst_mean_error:.2} worst_channel_error={worst_channel_error:.2} decode_readback_ms={:.1}",
            decoder.adapter_name(),
            decoder.pixel_fmt(),
            decoder.stream_full_range(),
            frames.len(),
            started.elapsed().as_secs_f64() * 1000.0,
        );
        assert!(output_updates >= 2 && distinct_rotations >= 2);
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "live Windows Intel iGPU capture, Media Foundation encode and decode"]
    fn verify_win_intel_igpu_mf_encode_and_decode() {
        let _test_lock = WINDOWS_GPU_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        struct RestoreEnv([(&'static str, Option<std::ffi::OsString>); 2]);
        impl Drop for RestoreEnv {
            fn drop(&mut self) {
                for (name, previous_value) in &self.0 {
                    if let Some(value) = previous_value {
                        std::env::set_var(name, value);
                    } else {
                        std::env::remove_var(name);
                    }
                }
            }
        }
        let vars = [
            ("FASTDESK_FORCE_MF_ENCODER", "1"),
            ("FASTDESK_MF_ENCODER_VENDOR", "intel"),
        ];
        let _restore_env = RestoreEnv(vars.map(|(name, _)| (name, std::env::var_os(name))));
        for (name, value) in vars {
            std::env::set_var(name, value);
        }

        let mf_mask = fastdesk_host_win::probe_win_codecs_mask();
        println!("[INTEL_MF_PROBE] codec_mask=0x{mf_mask:x}");
        assert_ne!(mf_mask & 0x0000_0001, 0, "expected H.264 support");
        assert_eq!(
            mf_mask & NVENC_REXT10_444_MASK,
            0,
            "FASTDESK_FORCE_MF_ENCODER=1 must bypass NVENC 4:4:4 probe"
        );
        let mf_is_hevc = (mf_mask & 0x0000_0100) != 0;
        let mf_mode = if mf_is_hevc { 1 } else { 0 };
        let mf_frames = fastdesk_host_win::test_capture_encoded_frames(
            1280,
            720,
            30,
            12_000,
            mf_mode,
            1800,
            Some(24_000),
        )
        .expect("Intel MF capture+encode failed");
        let mf_idrs = mf_frames.iter().filter(|(_, idr)| *idr).count();
        println!(
            "[INTEL_MF_ENC] codec={} frames={} idrs={}",
            if mf_is_hevc { "HEVC" } else { "H.264" },
            mf_frames.len(),
            mf_idrs
        );
        assert!(mf_frames.len() >= 2, "Intel MF produced too few frames");
        assert!(mf_idrs >= 1, "Intel MF produced no IDR frame");

        // Decode Intel MF frames on Intel iGPU offscreen decoder
        {
            let mut dec = mf_d3d11::D3d11MfDecoder::new_offscreen("intel", 1280, 720)
                .expect("Intel offscreen decoder init failed");
            let vfmt = if mf_is_hevc { 0x0100 } else { 0x0001 };
            dec.configure(vfmt, 1280, 720, 30, false)
                .expect("Intel offscreen configure failed");
            let first_idr = mf_frames.iter().position(|(_, idr)| *idr).unwrap_or(0);
            let mut decoded = 0usize;
            for (i, (bytes, _)) in mf_frames[first_idr..].iter().enumerate() {
                if dec
                    .submit_annexb(bytes, (i as u64) * 33_333)
                    .expect("Intel MF decode failed")
                {
                    decoded += 1;
                }
            }
            if dec.drain_remaining() {
                decoded += 1;
            }
            println!(
                "[INTEL_MF_DEC] adapter={} fmt={:?} decoded={decoded}",
                dec.adapter_name(),
                dec.pixel_fmt()
            );
            assert!(decoded >= 1, "Intel iGPU failed to decode Intel MF frames");
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "live Windows NVENC 10-bit 4:4:4 capture and dual-GPU Y410 decode"]
    fn verify_win_intel_igpu_encode_and_444_decode() {
        use std::time::Instant;

        let _test_lock = WINDOWS_GPU_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        assert!(
            report_win_444_readiness().ready(),
            "Requires a synchronous HEVC MFT, Y410 on both GPU adapters and NVENC mode 3; see [WIN_444_GATE]"
        );

        let frames_444 = fastdesk_host_win::test_capture_encoded_frames(
            1280, 720, 60, 40_000, 3, // HEVC 10-bit 4:4:4 (RExt)
            1800, None,
        )
        .expect("NVENC 10-bit 4:4:4 capture+encode failed");
        let first_idr = frames_444
            .iter()
            .position(|(_, idr)| *idr)
            .expect("No 10-bit 4:4:4 IDR frame captured");
        let stream_slice = &frames_444[first_idr..];
        assert!(
            stream_slice.len() >= 3,
            "Too few 10-bit 4:4:4 frames captured: {}",
            stream_slice.len()
        );

        let mut readbacks: Vec<(String, Vec<u8>)> = Vec::new();
        for adapter in ["nvidia", "intel"] {
            let mut dec = mf_d3d11::D3d11MfDecoder::new_offscreen(adapter, 1280, 720)
                .unwrap_or_else(|e| panic!("new_offscreen({adapter}) failed: {e}"));
            dec.configure(0x0800, 1280, 720, 60, true)
                .unwrap_or_else(|e| panic!("configure 10-bit 4:4:4 on {adapter} failed: {e}"));
            let t0 = Instant::now();
            let mut decoded = 0usize;
            for (i, (bytes, _)) in stream_slice.iter().enumerate() {
                if dec
                    .submit_annexb(bytes, (i as u64) * 16_667)
                    .unwrap_or_else(|e| panic!("submit_annexb on {adapter} failed: {e}"))
                {
                    decoded += 1;
                }
            }
            if dec.drain_remaining() {
                decoded += 1;
            }
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let avg_ms = elapsed_ms / (decoded.max(1) as f64);
            let bgra = dec
                .readback_bgra()
                .unwrap_or_else(|e| panic!("readback_bgra({adapter}) failed: {e}"));
            assert_eq!(bgra.len(), 1280 * 720 * 4);
            let mut sum_luma = 0u64;
            let mut non_zero = 0usize;
            for px in bgra.chunks_exact(4).step_by(16) {
                let y = (px[2] as u64 * 21 + px[1] as u64 * 72 + px[0] as u64 * 7) / 100;
                sum_luma += y;
                if px[0] > 4 || px[1] > 4 || px[2] > 4 {
                    non_zero += 1;
                }
            }
            let samples = (1280 * 720 / 16) as u64;
            let mean_luma = sum_luma as f64 / samples as f64;
            println!(
                "[WIN_444_DEC] pref={adapter} adapter='{}' fmt={:?} full_range={} decoded={decoded} avg_ms={avg_ms:.2} mean_luma={mean_luma:.1} non_zero={non_zero}",
                dec.adapter_name(),
                dec.pixel_fmt(),
                dec.stream_full_range(),
            );
            assert!(decoded >= 1, "{adapter} decoded 0 10-bit 4:4:4 frames");
            assert_eq!(
                dec.pixel_fmt(),
                mf_d3d11::MftPixelFmt::Y410,
                "{adapter} must decode HEVC 10-bit 4:4:4 directly to Y410"
            );
            // Note: in headless Session 0 (SSH), the captured source desktop may be solid black;
            // non-black Y410 pixel accuracy on both NVIDIA & Intel is verified against the live Mac desktop.
            readbacks.push((adapter.to_string(), bgra));
        }

        // Cross-check NVIDIA vs Intel decoded BGRA frames agree closely
        if readbacks.len() == 2 {
            let mut abs_diff_sum = 0u64;
            let mut cnt = 0u64;
            for (a, b) in readbacks[0]
                .1
                .chunks_exact(4)
                .zip(readbacks[1].1.chunks_exact(4))
                .step_by(16)
            {
                abs_diff_sum += (a[0] as i32 - b[0] as i32).unsigned_abs() as u64;
                abs_diff_sum += (a[1] as i32 - b[1] as i32).unsigned_abs() as u64;
                abs_diff_sum += (a[2] as i32 - b[2] as i32).unsigned_abs() as u64;
                cnt += 3;
            }
            let mad = abs_diff_sum as f64 / cnt.max(1) as f64;
            println!("[WIN_444_XCHECK] nvidia vs intel BGRA MAD={mad:.2}");
            assert!(
                mad < 15.0,
                "NVIDIA vs Intel 10-bit 4:4:4 decoded BGRA diverged too much: MAD={mad:.2}"
            );
        }
    }
}
