//! Shared native window controls. Feeders are obtained before type erasure,
//! so frame delivery uses a concrete native decoder without a window lock.
use fastdesk_core_proto::control::CoreInputEvent;
use fastdesk_moonlight_client::LaunchSessionInfo;
use fastdesk_proto::{DisplayMode, KeymapMode, MouseMode, StreamTelemetry};
use std::sync::Arc;

pub use fastdesk_core_proto::held_input::HeldInput;

pub trait NativeVideoFeeder: Clone + Send + Sync + 'static {
    /// Return true if the decoder needs a keyframe.
    fn submit_video(&self, annexb: &[u8], is_idr: bool, frame_id: u32, pts_us: u64) -> bool;
}

pub trait NativeMediaFeeder: NativeVideoFeeder {
    fn submit_audio(&self, opus_payload: &[u8]);
}

pub trait NativeAuxStreamHandle: Send + Sync + 'static {
    type Feeder: NativeVideoFeeder
    where
        Self: Sized;
    fn feeder(&self) -> Self::Feeder
    where
        Self: Sized;
    /// Suppress the local close hook and close this window at most once.
    fn close(&self);
}

pub trait NativeStreamHandle: Send + Sync + 'static {
    type Feeder: NativeMediaFeeder
    where
        Self: Sized;
    fn core_feeder(&self) -> Self::Feeder
    where
        Self: Sized;

    fn resize_orb(&self, expanded: bool, width: f64, height: f64);
    fn toggle_fullscreen(&self);
    fn set_topbar_dragging(&self, _dragging: bool);
    fn move_stream_by(&self, dx: f64, dy: f64);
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
    );
    fn set_hud_prefs(&self, show_hud: Option<bool>, opacity: Option<f32>);
    fn set_display_filter(&self, mode: i32, strength: f32);
    fn set_appearance(&self, theme_mode: i32);
    fn set_window_options(
        &self,
        scale_mode: i32,
        always_on_top: bool,
        mini_mode: bool,
        read_only: bool,
        fs_pin_topbar: bool,
    );
    fn set_topbar_hover(&self, hovered: bool);
    fn restart_stream(
        &self,
        virtual_display: bool,
        chroma444: bool,
        target_fps: u32,
        target_bitrate_kbps: u32,
        launch: &LaunchSessionInfo,
    );
    fn set_route_info(
        &self,
        link_mode: String,
        relay_region: String,
        route_kind: String,
        route_label: String,
        rtt_ms: Option<u32>,
    );
    fn set_target_bitrate_kbps(&self, bitrate_kbps: u32);
    fn set_display_mode(&self, display_mode: DisplayMode);
    fn set_stream_engine(&self, engine: &str);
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
    );
    fn update_core_rtt(&self, rtt_ms: u32);
    fn set_on_closed_hook(&self, hook: Arc<dyn Fn() + Send + Sync>);
    fn set_display_shortcut_hook(&self, hook: Arc<dyn Fn(usize) -> bool + Send + Sync>);
    fn set_orb_state_hook(&self, hook: Arc<dyn Fn(bool, bool) + Send + Sync>);
    fn set_hide_local_cursor(&self, hide: bool);
    fn update_video_size(&self, width: u32, height: u32);
    fn set_core_color_full_range(&self, full_range: bool);
    fn take_cancel_on_close(&self) -> Option<(String, u16)>;
    fn telemetry(&self) -> StreamTelemetry;
}
