use fastdesk_core_proto::control::CoreInputEvent;
use fastdesk_proto::{DisplayMode, KeymapMode, MouseMode, OsKind, StreamTelemetry};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoViewportRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Compute aspect-ratio video placement for Win32/D3D11 rendering:
/// `scale_mode`: `0 = fit`, `1 = actual 1:1`, `2 = fill`.
pub fn compute_video_rect(
    client_w: i32,
    client_h: i32,
    video_w: u32,
    video_h: u32,
    scale_mode: i32,
) -> VideoViewportRect {
    let cw = client_w.max(1);
    let ch = client_h.max(1);
    let vw = video_w.max(1) as i32;
    let vh = video_h.max(1) as i32;

    if scale_mode == 1 {
        return VideoViewportRect {
            x: (cw - vw) / 2,
            y: (ch - vh) / 2,
            width: vw,
            height: vh,
        };
    }

    let c_ratio = cw as f64 / ch as f64;
    let v_ratio = vw as f64 / vh as f64;

    if (scale_mode == 2 && c_ratio > v_ratio) || (scale_mode != 2 && c_ratio < v_ratio) {
        let scaled_h = ((cw as f64) / v_ratio).round() as i32;
        VideoViewportRect {
            x: 0,
            y: (ch - scaled_h) / 2,
            width: cw,
            height: scaled_h.max(1),
        }
    } else {
        let scaled_w = ((ch as f64) * v_ratio).round() as i32;
        VideoViewportRect {
            x: (cw - scaled_w) / 2,
            y: 0,
            width: scaled_w.max(1),
            height: ch,
        }
    }
}

pub struct WinSharedState {
    pub active: bool,
    pub stream_connected: bool,
    pub host_name: String,
    pub host_ip: String,
    pub https_port: u16,
    pub host_os: OsKind,
    pub keymap_mode: KeymapMode,
    pub mouse_mode: MouseMode,
    pub privacy_screen: bool,
    pub virtual_display: bool,
    pub display_mode: DisplayMode,
    pub stream_engine: String,
    pub chroma444: bool,
    pub codec_label: String,
    pub show_hud: bool,
    pub hud_opacity: f32,
    pub display_filter_mode: i32,
    pub display_filter_strength: f32,
    pub audio_muted: bool,
    pub audio_muted_flag: Arc<AtomicBool>,
    pub last_shortcut: String,
    pub last_shortcut_at: Option<Instant>,
    pub link_mode: String,
    pub relay_region: String,
    pub active_route_kind: String,
    pub active_route_label: String,
    pub active_rtt_ms: Option<u32>,
    pub live_net_rtt_ms: Option<u32>,
    pub target_fps: u32,
    pub target_bitrate_kbps: u32,
    pub measured_fps: f64,
    pub frame_time_ms: f64,
    pub frame_time_p99_ms: f64,
    pub fps_1pct_low: f64,
    pub bitrate_mbps: f64,
    pub last_video_frame_at: Option<Instant>,
    pub video_w: u32,
    pub video_h: u32,
    pub mouse_inside: bool,
    pub mouse_norm_x: f64,
    pub mouse_norm_y: f64,
    pub elapsed_secs: u64,
    pub is_fullscreen: bool,
    pub always_on_top: bool,
    pub mini_mode: bool,
    pub read_only: bool,
    pub fs_pin_topbar: bool,
    pub scale_mode: i32,
    pub orb_height: i32,
    pub orb_expanded: bool,
    pub hover_topbar: bool,
    pub closed: bool,
    pub on_closed_hook: Option<Arc<dyn Fn() + Send + Sync>>,
    pub dismiss_menu: Option<Arc<dyn Fn() + Send + Sync>>,
    pub orb_state_hook: Option<Arc<dyn Fn(bool, bool) + Send + Sync>>,
    pub display_shortcuts: fastdesk_input_map::display::DisplayShortcuts,
    pub hide_local_cursor: bool,
    pub core_full_range: bool,
    pub is_aux_window: bool,
    pub core_mode_active: Arc<AtomicBool>,
    pub core_input_cb: Option<Arc<dyn Fn(CoreInputEvent) + Send + Sync>>,
}

impl WinSharedState {
    // Only Control Center takes over pointer input. Tooltips (84) and
    // route offers (136) leave the remote desktop interactive.
    #[cfg(target_os = "windows")]
    pub(crate) fn menu_open(&self) -> bool {
        self.orb_expanded && self.orb_height > 136
    }

    pub fn to_telemetry(&self) -> StreamTelemetry {
        let scale_mode = match self.scale_mode {
            1 => "actual",
            2 => "fill",
            _ => "fit",
        }
        .to_string();
        let fresh_shortcut = self
            .last_shortcut_at
            .map(|t| t.elapsed() < Duration::from_millis(1800))
            .unwrap_or(false);
        let stale_video = self
            .last_video_frame_at
            .map(|t| t.elapsed() > Duration::from_millis(1200))
            .unwrap_or(false);
        StreamTelemetry {
            active: self.active && !self.closed,
            host_name: self.host_name.clone(),
            measured_fps: if stale_video {
                0.0
            } else {
                (self.measured_fps * 10.0).round() / 10.0
            },
            frame_time_ms: (self.frame_time_ms * 100.0).round() / 100.0,
            frame_time_p99_ms: (self.frame_time_p99_ms * 100.0).round() / 100.0,
            fps_1pct_low: if stale_video {
                0.0
            } else {
                (self.fps_1pct_low * 10.0).round() / 10.0
            },
            bitrate_mbps: if stale_video {
                0.0
            } else {
                (self.bitrate_mbps * 10.0).round() / 10.0
            },
            width: self.video_w,
            height: self.video_h,
            chroma: if !self.codec_label.is_empty() {
                self.codec_label.clone()
            } else if self.chroma444 {
                "HEVC 10-bit 4:4:4".into()
            } else {
                "HEVC 4:2:0".into()
            },
            mouse_inside: self.mouse_inside,
            mouse_norm_x: (self.mouse_norm_x * 1000.0).round() / 1000.0,
            mouse_norm_y: (self.mouse_norm_y * 1000.0).round() / 1000.0,
            elapsed_secs: self.elapsed_secs,
            show_hud: self.show_hud,
            last_shortcut: if fresh_shortcut {
                self.last_shortcut.clone()
            } else {
                String::new()
            },
            mouse_mode: format!("{:?}", self.mouse_mode),
            keymap_mode: format!("{:?}", self.keymap_mode),
            privacy_screen: self.privacy_screen,
            virtual_display: self.virtual_display,
            display_mode: self.display_mode,
            stream_engine: self.stream_engine.clone(),
            is_fullscreen: self.is_fullscreen,
            always_on_top: self.always_on_top,
            mini_mode: self.mini_mode,
            read_only: self.read_only,
            scale_mode,
            fs_pin_topbar: self.fs_pin_topbar,
            link_mode: self.link_mode.clone(),
            relay_region: self.relay_region.clone(),
            target_fps: self.target_fps,
            target_bitrate_kbps: self.target_bitrate_kbps,
            active_route_kind: self.active_route_kind.clone(),
            active_route_label: self.active_route_label.clone(),
            active_rtt_ms: self.live_net_rtt_ms.or(self.active_rtt_ms),
            auto_switch_better_route: false,
            audio_muted: self.audio_muted,
            host_muted: false,
            auto_lock_on_disconnect: false,
            hide_local_cursor: self.hide_local_cursor,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_fit_preserves_aspect_ratio() {
        let r = compute_video_rect(1920, 1080, 2560, 1600, 0);
        assert_eq!(r.height, 1080);
        assert_eq!(r.width, 1728);
        assert_eq!(r.x, 96);
        assert_eq!(r.y, 0);
    }

    #[test]
    fn viewport_actual_centers_unscaled() {
        let r = compute_video_rect(1920, 1080, 1280, 800, 1);
        assert_eq!(r.width, 1280);
        assert_eq!(r.height, 800);
        assert_eq!(r.x, 320);
        assert_eq!(r.y, 140);
    }
}
