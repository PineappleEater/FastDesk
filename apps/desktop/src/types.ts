export type OsKind = "macos" | "windows" | "linux" | "unknown";
export type QualityPreset = "true_color_office" | "smooth_low_bandwidth" | "low_latency_gaming";
export type MouseMode = "free_absolute" | "locked_relative";
export type KeymapMode = "office_smart" | "passthrough";

export interface PeerDevice {
  id: string;
  name: string;
  os: OsKind;
  ip: string;
  media_port: number;
  sidecar_port: number;
  online: boolean;
  is_self: boolean;
  apollo_ready: boolean;
  codec_summary: string;
  transport_kind: string;
}

export interface StreamConfig {
  host_name: string;
  host_ip: string;
  host_os: OsKind;
  media_port: number;
  width: number;
  height: number;
  fps: number;
  bitrate_kbps: number;
  preset: QualityPreset;
  mouse_mode: MouseMode;
  keymap_mode: KeymapMode;
  virtual_display: boolean;
  privacy_screen: boolean;
}

export interface StreamTelemetry {
  active: boolean;
  host_name: string;
  measured_fps: number;
  frame_time_ms: number;
  width: number;
  height: number;
  chroma: string;
  mouse_inside: boolean;
  mouse_norm_x: number;
  mouse_norm_y: number;
  elapsed_secs: number;
  show_hud: boolean;
  last_shortcut: string;
  mouse_mode: string;
  keymap_mode: string;
  privacy_screen: boolean;
  virtual_display: boolean;
}
