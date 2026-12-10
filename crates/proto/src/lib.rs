use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RouteKind {
    #[default]
    Auto,
    LanDirect,
    P2pDirect,
    Tailscale,
    P2pRelay,
}

impl RouteKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            RouteKind::Auto => "auto",
            RouteKind::LanDirect => "lan_direct",
            RouteKind::P2pDirect => "p2p_direct",
            RouteKind::Tailscale => "tailscale",
            RouteKind::P2pRelay => "p2p_relay",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            RouteKind::Auto => "自动优选",
            RouteKind::LanDirect => "局域网直连",
            RouteKind::P2pDirect => "FastDesk P2P",
            RouteKind::Tailscale => "Tailscale 直连",
            RouteKind::P2pRelay => "加密中继",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouteCandidate {
    pub id: String,
    pub kind: RouteKind,
    pub label: String,
    pub target: String,
    pub detail: String,
    pub link_mode: String, // "lan" | "direct" | "tailscale" | "relay"
    pub available: bool,
    pub rtt_ms: Option<u32>,
    #[serde(default)]
    pub media_port: u16,
    #[serde(default)]
    pub sidecar_port: u16,
    #[serde(default)]
    pub relay_url: Option<String>,
    #[serde(default)]
    pub relay_region: String,
    #[serde(default)]
    pub direct_addrs: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OsKind {
    MacOS,
    Windows,
    Linux,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QualityPreset {
    /// HEVC 10-bit 4:4:4, 120 FPS, 80 Mbps, SDR Full Range
    TrueColorOffice,
    /// HEVC/AV1 4:2:0, 60 FPS, 20 Mbps
    SmoothLowBandwidth,
    /// 120 FPS, relative mouse lock, minimal jitter buffer
    LowLatencyGaming,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseMode {
    /// Absolute desktop pointer: mouse enters/leaves window freely
    FreeAbsolute,
    /// Relative locked pointer for 3D games
    LockedRelative,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeymapMode {
    /// Smart cross-OS office mapping (e.g. Mac Cmd+C -> Win Ctrl+C while preserving terminal Ctrl)
    OfficeSmart,
    /// Raw physical key passthrough
    Passthrough,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisplayMode {
    /// UU-style Super Screen: match client resolution/refresh/DPI on a dedicated virtual display
    /// and turn off physical displays (built-in privacy + multi-monitor aggregation + dGPU zero-copy).
    SuperScreen,
    /// Keep physical monitors lit and create an independent extended virtual display to stream.
    VirtualExtended,
    /// Stream the host's physical monitor directly (mirroring physical output).
    Physical,
    /// Keep the host's physical monitor layout & resolution intact while covering the local
    /// physical display(s) with a hardware capture-excluded blackout curtain (`WDA_EXCLUDEFROMCAPTURE`).
    PhysicalPrivacy,
}

impl Default for DisplayMode {
    fn default() -> Self {
        Self::SuperScreen
    }
}

impl DisplayMode {
    pub fn uses_virtual_display(self) -> bool {
        matches!(self, Self::SuperScreen | Self::VirtualExtended)
    }

    pub fn hides_physical_displays(self) -> bool {
        matches!(self, Self::SuperScreen | Self::PhysicalPrivacy)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::SuperScreen => "super_screen",
            Self::VirtualExtended => "virtual_extended",
            Self::Physical => "physical",
            Self::PhysicalPrivacy => "physical_privacy",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: u32,
    pub scale_percent: u32,
    pub is_primary: bool,
    pub is_virtual: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostCapabilities {
    pub hevc_444_10bit: bool,
    pub hevc_444_8bit: bool,
    pub av1_10bit: bool,
    pub virtual_display: bool,
    pub privacy_screen: bool,
    #[serde(default)]
    pub display_mode: DisplayMode,
    #[serde(default)]
    pub dpi_percent: Option<u32>,
    #[serde(default)]
    pub preferred_route: RouteKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerDevice {
    pub id: String,
    pub name: String,
    pub os: OsKind,
    pub ip: String,
    pub media_port: u16,
    pub sidecar_port: u16,
    pub online: bool,
    pub is_self: bool,
    #[serde(alias = "apollo_ready")]
    pub host_ready: bool,
    pub codec_summary: String,
    pub transport_kind: String,
    #[serde(default)]
    pub link_mode: String,
    #[serde(default)]
    pub relay_region: String,
    #[serde(default)]
    pub rtt_ms: Option<u32>,
    #[serde(default)]
    pub endpoint_id: Option<String>,
    #[serde(default)]
    pub direct_addrs: Vec<String>,
    #[serde(default)]
    pub relay_url: Option<String>,
    #[serde(default)]
    pub ssh_user: Option<String>,
    #[serde(default)]
    pub routes: Vec<RouteCandidate>,
    #[serde(default)]
    pub preferred_route: RouteKind,
    #[serde(default)]
    pub mac_addrs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct KnownPeer {
    pub endpoint_id: String,
    pub name: String,
    pub os: OsKind,
    #[serde(default)]
    pub direct_addrs: Vec<String>,
    #[serde(default)]
    pub relay_url: Option<String>,
    pub media_port: u16,
    pub sidecar_port: u16,
    #[serde(default)]
    pub ssh_user: Option<String>,
    #[serde(default)]
    pub mac_addrs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HiddenPeer {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub endpoint_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceConfig {
    pub passphrase: String,
    pub rendezvous_url: String,
    pub relay_url: String,
    pub invite_code: String,
    pub device_name: String,
    pub enable_lan_mdns: bool,
    pub enable_tailscale_fallback: bool,
    pub host_mode_enabled: bool,
    #[serde(default)]
    pub direct_only: bool,
    #[serde(default)]
    pub strict_peer_allowlist: bool,
    #[serde(default)]
    pub trusted_endpoint_ids: Vec<String>,
    #[serde(default)]
    pub known_peers: Vec<KnownPeer>,
    #[serde(default)]
    pub hidden_peers: Vec<HiddenPeer>,
    #[serde(default)]
    pub auto_switch_better_route: bool,
    /// When false (default), FastDesk uses its native FastDesk Core (`fastdesk-core/1`) engine
    /// and only falls back to Apollo if the remote peer does not support Core.
    /// When true, forces the legacy Apollo (`fastdesk-engine.exe`) fallback engine.
    #[serde(default)]
    pub use_apollo_fallback: bool,
    /// Default display mode when connecting to a host supporting virtual displays.
    #[serde(default)]
    pub default_display_mode: DisplayMode,
    #[serde(default)]
    pub auto_unlock_on_connect: bool,
    /// Automatically mute remote host physical speakers when connecting (and restore on disconnect).
    #[serde(default = "default_true")]
    pub mute_host_on_connect: bool,
    #[serde(default)]
    pub peer_unlock_secrets: HashMap<String, String>,
    #[serde(default)]
    pub peer_route_prefs: HashMap<String, RouteKind>,
    #[serde(default)]
    pub peer_aliases: HashMap<String, String>,
    /// Preferred video codec: "auto" | "hevc" | "h264" | "av1".
    #[serde(default = "default_auto_string")]
    pub preferred_codec: String,
    /// Preferred chroma / bit-depth profile: "auto" | "444_10" | "444_8" | "420_10" | "420_8".
    #[serde(default = "default_auto_string")]
    pub chroma_profile: String,
    /// Video color range: true = Full (0-255, sharper text/UI), false = Limited (16-235).
    #[serde(default = "default_true")]
    pub color_full_range: bool,
    /// XOR-FEC parity stripe group size: 0 = off/lowest latency, 8 = light, 4 = balanced, 2 = strong.
    #[serde(default = "default_fec_group_size")]
    pub fec_group_size: u8,
    /// Variable framerate on idle desktop to save encoder power & bandwidth.
    #[serde(default)]
    pub vfr_enabled: bool,
    /// Personalized UI accent preset ID (`"blue"`, `"indigo"`, etc.) or `#RRGGBB` hex.
    #[serde(default = "default_accent_color")]
    pub accent_color: String,
    /// Personalized window surface/background preset ID (`"default"`, `"paper"`, `"mist"`, `"sage"`, `"lavender"`, `"blush"`, `"obsidian"`) or `#RRGGBB` hex.
    #[serde(default = "default_surface_color")]
    pub surface_color: String,
    /// Preferred desktop UI language (`"zh-CN"` or `"en"`).
    #[serde(default = "default_language")]
    pub language: String,
    /// Desktop console overall zoom scale factor (`0.8..=1.5`, default `1.0`).
    #[serde(default = "default_ui_zoom")]
    pub ui_zoom: f64,
}

impl Default for WorkspaceConfig {
    fn default() -> Self {
        Self {
            passphrase: String::new(),
            rendezvous_url: String::new(),
            relay_url: String::new(),
            invite_code: String::new(),
            device_name: default_device_name(),
            enable_lan_mdns: true,
            enable_tailscale_fallback: true,
            host_mode_enabled: true,
            direct_only: false,
            strict_peer_allowlist: false,
            trusted_endpoint_ids: Vec::new(),
            known_peers: Vec::new(),
            hidden_peers: Vec::new(),
            auto_switch_better_route: false,
            use_apollo_fallback: false,
            default_display_mode: DisplayMode::SuperScreen,
            auto_unlock_on_connect: true,
            mute_host_on_connect: true,
            peer_unlock_secrets: HashMap::new(),
            peer_route_prefs: HashMap::new(),
            peer_aliases: HashMap::new(),
            preferred_codec: default_auto_string(),
            chroma_profile: default_auto_string(),
            color_full_range: true,
            fec_group_size: default_fec_group_size(),
            vfr_enabled: false,
            accent_color: default_accent_color(),
            surface_color: default_surface_color(),
            language: default_language(),
            ui_zoom: default_ui_zoom(),
        }
    }
}

fn default_accent_color() -> String {
    "blue".into()
}

fn default_surface_color() -> String {
    "default".into()
}

fn default_ui_zoom() -> f64 {
    1.0
}

pub const DEFAULT_PUBLIC_RELAY_URL: &str = "https://relay.alex-liang.com";
pub const DEFAULT_PUBLIC_RENDEZVOUS_URL: &str = "https://rv.alex-liang.com";

impl WorkspaceConfig {
    pub fn has_custom_relay(&self) -> bool {
        !self.relay_url.trim().is_empty()
    }

    pub fn has_custom_rendezvous(&self) -> bool {
        !self.rendezvous_url.trim().is_empty()
    }

    pub fn effective_relay_url(&self) -> Option<&str> {
        if self.direct_only {
            None
        } else {
            let trimmed = self.relay_url.trim();
            if trimmed.is_empty() {
                Some(DEFAULT_PUBLIC_RELAY_URL)
            } else {
                Some(trimmed)
            }
        }
    }

    pub fn effective_rendezvous_url(&self) -> &str {
        let trimmed = self.rendezvous_url.trim();
        if trimmed.is_empty() {
            DEFAULT_PUBLIC_RENDEZVOUS_URL
        } else {
            trimmed
        }
    }
}

fn default_language() -> String {
    "zh-CN".into()
}

fn default_auto_string() -> String {
    "auto".into()
}

fn default_true() -> bool {
    true
}

fn default_fec_group_size() -> u8 {
    4
}

fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "FastDesk-Device".into())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceAnnouncement {
    pub device_id: String,
    pub hostname: String,
    pub os: OsKind,
    pub endpoint_id: String,
    #[serde(default)]
    pub direct_addrs: Vec<String>,
    #[serde(default)]
    pub relay_url: Option<String>,
    pub media_port: u16,
    pub sidecar_port: u16,
    #[serde(default)]
    pub codec_summary: String,
    #[serde(default)]
    pub media_ready: Option<bool>,
    #[serde(default)]
    pub media_engine: String,
    #[serde(default)]
    pub ssh_user: Option<String>,
    #[serde(default)]
    pub mac_addrs: Vec<String>,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamConfig {
    pub host_name: String,
    pub host_ip: String,
    pub host_os: OsKind,
    pub media_port: u16,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub preset: QualityPreset,
    pub mouse_mode: MouseMode,
    pub keymap_mode: KeymapMode,
    pub virtual_display: bool,
    pub privacy_screen: bool,
    #[serde(default)]
    pub display_mode: DisplayMode,
    #[serde(default)]
    pub dpi_percent: Option<u32>,
    #[serde(default)]
    pub preferred_route: RouteKind,
    /// Per-launch preferred video codec override: "auto" | "hevc" | "h264" | "av1".
    #[serde(default = "default_auto_string")]
    pub preferred_codec: String,
    /// Per-launch chroma / bit-depth override: "auto" | "444_10" | "444_8" | "420_10" | "420_8".
    #[serde(default = "default_auto_string")]
    pub chroma_profile: String,
    /// Per-launch color range: true = Full (0-255), false = Limited (16-235).
    #[serde(default = "default_true")]
    pub color_full_range: bool,
    /// Per-launch XOR-FEC parity stripe group size: 0 = off, 8 = light, 4 = balanced, 2 = strong.
    #[serde(default = "default_fec_group_size")]
    pub fec_group_size: u8,
    /// Per-launch variable framerate on idle desktop.
    #[serde(default)]
    pub vfr_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RemoteDisplayInfo {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub left: i32,
    pub top: i32,
    pub is_primary: bool,
    pub is_virtual: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamTelemetry {
    pub active: bool,
    pub host_name: String,
    pub measured_fps: f64,
    pub frame_time_ms: f64,
    #[serde(default)]
    pub bitrate_mbps: f64,
    pub width: u32,
    pub height: u32,
    pub chroma: String,
    pub mouse_inside: bool,
    pub mouse_norm_x: f64,
    pub mouse_norm_y: f64,
    pub elapsed_secs: u64,
    pub show_hud: bool,
    pub last_shortcut: String,
    pub mouse_mode: String,
    pub keymap_mode: String,
    pub privacy_screen: bool,
    pub virtual_display: bool,
    #[serde(default)]
    pub is_fullscreen: bool,
    #[serde(default)]
    pub always_on_top: bool,
    #[serde(default)]
    pub mini_mode: bool,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub scale_mode: String,
    #[serde(default)]
    pub fs_pin_topbar: bool,
    #[serde(default)]
    pub link_mode: String,
    #[serde(default)]
    pub relay_region: String,
    #[serde(default)]
    pub target_fps: u32,
    #[serde(default)]
    pub target_bitrate_kbps: u32,
    #[serde(default)]
    pub active_route_kind: String,
    #[serde(default)]
    pub active_route_label: String,
    #[serde(default)]
    pub active_rtt_ms: Option<u32>,
    #[serde(default)]
    pub auto_switch_better_route: bool,
    #[serde(default)]
    pub audio_muted: bool,
    #[serde(default)]
    pub host_muted: bool,
    #[serde(default)]
    pub auto_lock_on_disconnect: bool,
    #[serde(default)]
    pub host_os: Option<OsKind>,
    #[serde(default)]
    pub configured_bitrate_kbps: Option<u32>,
    #[serde(default)]
    pub supports_virtual_display: bool,
    #[serde(default)]
    pub supports_privacy_screen: bool,
    #[serde(default)]
    pub display_mode: DisplayMode,
    #[serde(default)]
    pub stream_engine: String,
    #[serde(default)]
    pub displays: Vec<RemoteDisplayInfo>,
    #[serde(default)]
    pub active_display_id: String,
    #[serde(default)]
    pub open_aux_display_ids: Vec<String>,
    #[serde(default)]
    pub hide_local_cursor: bool,
    #[serde(default = "default_auto_string")]
    pub preferred_codec: String,
    #[serde(default = "default_auto_string")]
    pub chroma_profile: String,
    #[serde(default = "default_true")]
    pub color_full_range: bool,
    #[serde(default = "default_fec_group_size")]
    pub fec_group_size: u8,
    #[serde(default)]
    pub vfr_enabled: bool,
    /// 99th percentile rendered/decoded frame interval (ms).
    #[serde(default)]
    pub frame_time_p99_ms: f64,
    /// 1% Low FPS computed from the slowest 1% frame intervals.
    #[serde(default)]
    pub fps_1pct_low: f64,
    /// Total frames recovered cleanly via per-shard UDP NACK without waiting for an IDR.
    #[serde(default)]
    pub nack_recovered: u64,
    /// Total IDR keyframes requested/decoded due to unrecoverable loss or startup.
    #[serde(default)]
    pub idr_count: u64,
}

impl Default for StreamTelemetry {
    fn default() -> Self {
        Self {
            active: false,
            host_name: String::new(),
            measured_fps: 0.0,
            frame_time_ms: 0.0,
            bitrate_mbps: 0.0,
            width: 0,
            height: 0,
            chroma: String::new(),
            mouse_inside: false,
            mouse_norm_x: 0.0,
            mouse_norm_y: 0.0,
            elapsed_secs: 0,
            show_hud: false,
            last_shortcut: String::new(),
            mouse_mode: String::new(),
            keymap_mode: String::new(),
            privacy_screen: false,
            virtual_display: false,
            is_fullscreen: false,
            always_on_top: false,
            mini_mode: false,
            read_only: false,
            scale_mode: String::new(),
            fs_pin_topbar: false,
            link_mode: String::new(),
            relay_region: String::new(),
            target_fps: 0,
            target_bitrate_kbps: 0,
            active_route_kind: String::new(),
            active_route_label: String::new(),
            active_rtt_ms: None,
            auto_switch_better_route: false,
            audio_muted: false,
            host_muted: false,
            auto_lock_on_disconnect: false,
            host_os: None,
            configured_bitrate_kbps: None,
            supports_virtual_display: false,
            supports_privacy_screen: false,
            display_mode: DisplayMode::default(),
            stream_engine: String::new(),
            displays: Vec::new(),
            active_display_id: String::new(),
            open_aux_display_ids: Vec::new(),
            hide_local_cursor: false,
            preferred_codec: default_auto_string(),
            chroma_profile: default_auto_string(),
            color_full_range: true,
            fec_group_size: default_fec_group_size(),
            vfr_enabled: false,
            frame_time_p99_ms: 0.0,
            fps_1pct_low: 0.0,
            nack_recovered: 0,
            idr_count: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SidecarRequest {
    Hello {
        client_id: String,
        client_os: OsKind,
    },
    ListDisplays,
    SwitchDisplay {
        target: String,
        width: Option<u32>,
        height: Option<u32>,
        fps: Option<u32>,
        scale_percent: Option<u32>,
    },
    SetPrivacy {
        enabled: bool,
        block_local_input: bool,
    },
    ClipboardSync {
        kind: String,
        mime: String,
        sha256: String,
        size: u64,
    },
    RecoverHost {
        action: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_request_roundtrip() {
        let req = SidecarRequest::SwitchDisplay {
            target: "virtual".into(),
            width: Some(2560),
            height: Some(1600),
            fps: Some(120),
            scale_percent: Some(150),
        };
        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains("\"type\":\"switch_display\""));
        let parsed: SidecarRequest = serde_json::from_str(&json).unwrap();
        match parsed {
            SidecarRequest::SwitchDisplay { width, fps, .. } => {
                assert_eq!(width, Some(2560));
                assert_eq!(fps, Some(120));
            }
            _ => panic!("unexpected variant"),
        }
    }

    #[test]
    fn encoding_rule_defaults_are_backward_compatible() {
        // Legacy workspace.json missing all 5 new encoding preference fields
        let ws: WorkspaceConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(ws.preferred_codec, "auto");
        assert_eq!(ws.chroma_profile, "auto");
        assert!(ws.color_full_range);
        assert_eq!(ws.fec_group_size, 4);
        assert!(!ws.vfr_enabled);
        assert!(ws.peer_aliases.is_empty());
        assert_eq!(ws.accent_color, "blue");
        assert_eq!(ws.surface_color, "default");
        assert_eq!(ws.language, "zh-CN");
        assert!(ws.mute_host_on_connect);
        assert!((ws.ui_zoom - 1.0).abs() < 1e-9);
        assert_eq!(ws.effective_relay_url(), Some(DEFAULT_PUBLIC_RELAY_URL));
        assert_eq!(ws.effective_rendezvous_url(), DEFAULT_PUBLIC_RENDEZVOUS_URL);
        assert!(!ws.has_custom_relay());
        assert!(!ws.has_custom_rendezvous());

        let mut ws_direct = ws.clone();
        ws_direct.direct_only = true;
        assert_eq!(ws_direct.effective_relay_url(), None);

        let mut ws_custom = ws.clone();
        ws_custom.relay_url = " https://custom-relay.example ".into();
        ws_custom.rendezvous_url = " https://custom-rv.example ".into();
        assert!(ws_custom.has_custom_relay());
        assert!(ws_custom.has_custom_rendezvous());
        assert_eq!(ws_custom.effective_relay_url(), Some("https://custom-relay.example"));
        assert_eq!(ws_custom.effective_rendezvous_url(), "https://custom-rv.example");

        let ws_alias: WorkspaceConfig = serde_json::from_str(
            r#"{"peer_aliases":{"ep-123":"Studio Mac"}}"#,
        )
        .unwrap();
        assert_eq!(
            ws_alias.peer_aliases.get("ep-123").map(String::as_str),
            Some("Studio Mac")
        );

        // Legacy StreamConfig JSON missing all 5 new encoding fields
        let sc: StreamConfig = serde_json::from_str(
            r#"{
                "host_name": "win-pc",
                "host_ip": "192.168.1.10",
                "host_os": "windows",
                "media_port": 37989,
                "width": 2560,
                "height": 1600,
                "fps": 120,
                "bitrate_kbps": 0,
                "preset": "true_color_office",
                "mouse_mode": "free_absolute",
                "keymap_mode": "office_smart",
                "virtual_display": true,
                "privacy_screen": true
            }"#,
        )
        .unwrap();
        assert_eq!(sc.preferred_codec, "auto");
        assert_eq!(sc.chroma_profile, "auto");
        assert!(sc.color_full_range);
        assert_eq!(sc.fec_group_size, 4);
        assert!(!sc.vfr_enabled);

        // Explicit non-default values round-trip faithfully
        let sc_custom: StreamConfig = serde_json::from_str(
            r#"{
                "host_name": "win-pc",
                "host_ip": "192.168.1.10",
                "host_os": "windows",
                "media_port": 37989,
                "width": 1920,
                "height": 1080,
                "fps": 60,
                "bitrate_kbps": 20000,
                "preset": "smooth_low_bandwidth",
                "mouse_mode": "free_absolute",
                "keymap_mode": "office_smart",
                "virtual_display": false,
                "privacy_screen": false,
                "preferred_codec": "h264",
                "chroma_profile": "420_8",
                "color_full_range": false,
                "fec_group_size": 0,
                "vfr_enabled": true
            }"#,
        )
        .unwrap();
        assert_eq!(sc_custom.preferred_codec, "h264");
        assert_eq!(sc_custom.chroma_profile, "420_8");
        assert!(!sc_custom.color_full_range);
        assert_eq!(sc_custom.fec_group_size, 0);
        assert!(sc_custom.vfr_enabled);

        let tel = StreamTelemetry::default();
        assert_eq!(tel.preferred_codec, "auto");
        assert_eq!(tel.chroma_profile, "auto");
        assert!(tel.color_full_range);
        assert_eq!(tel.fec_group_size, 4);
        assert!(!tel.vfr_enabled);
    }

    #[test]
    fn mac_addrs_defaults_are_backward_compatible() {
        let ann: DeviceAnnouncement = serde_json::from_str(
            r#"{
                "device_id": "ep-1",
                "hostname": "MacBook",
                "os": "macos",
                "endpoint_id": "ep-1",
                "media_port": 37989,
                "sidecar_port": 27995
            }"#,
        )
        .unwrap();
        assert!(ann.mac_addrs.is_empty());

        let kp: KnownPeer = serde_json::from_str(
            r#"{
                "endpoint_id": "ep-1",
                "name": "MacBook",
                "os": "macos",
                "media_port": 37989,
                "sidecar_port": 27995
            }"#,
        )
        .unwrap();
        assert!(kp.mac_addrs.is_empty());

        let peer: PeerDevice = serde_json::from_str(
            r#"{
                "id": "ep-1",
                "name": "MacBook",
                "os": "macos",
                "ip": "ep-1",
                "media_port": 37989,
                "sidecar_port": 27995,
                "online": true,
                "is_self": false,
                "host_ready": true,
                "codec_summary": "HEVC",
                "transport_kind": "P2P"
            }"#,
        )
        .unwrap();
        assert!(peer.mac_addrs.is_empty());

        let ann_with_mac: DeviceAnnouncement = serde_json::from_str(
            r#"{
                "device_id": "ep-2",
                "hostname": "Win-PC",
                "os": "windows",
                "endpoint_id": "ep-2",
                "media_port": 37989,
                "sidecar_port": 27995,
                "mac_addrs": ["AA:BB:CC:DD:EE:FF"]
            }"#,
        )
        .unwrap();
        assert_eq!(ann_with_mac.mac_addrs, vec!["AA:BB:CC:DD:EE:FF"]);
    }
}
