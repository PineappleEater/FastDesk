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
    pub link_mode: String, // "lan" | "campus" | "direct" | "tailscale" | "relay"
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
    pub apollo_ready: bool,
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
    pub auto_switch_better_route: bool,
    #[serde(default)]
    pub peer_route_prefs: HashMap<String, RouteKind>,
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
            auto_switch_better_route: false,
            peer_route_prefs: HashMap::new(),
        }
    }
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
    pub preferred_route: RouteKind,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
}
