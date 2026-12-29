export type OsKind = "macos" | "windows" | "linux" | "unknown";
export type QualityPreset = "true_color_office" | "smooth_low_bandwidth" | "low_latency_gaming";
export type MouseMode = "free_absolute" | "locked_relative";
export type KeymapMode = "office_smart" | "passthrough";
export type ThemeMode = "system" | "light" | "dark";
export type AppLang = "zh-CN" | "en";
export type ScaleMode = "fit" | "actual" | "fill";
export type RouteKind =
  | "auto"
  | "lan_direct"
  | "p2p_direct"
  | "tailscale"
  | "p2p_relay";

export interface RouteCandidate {
  id: string;
  kind: RouteKind;
  label: string;
  target: string;
  detail: string;
  link_mode: string;
  available: boolean;
  rtt_ms: number | null;
  media_port: number;
  sidecar_port: number;
  relay_url?: string | null;
  relay_region?: string;
  direct_addrs?: string[];
}

/** Live route latencies of one peer, pushed by the backend once per second. */
export interface RouteLatencyUpdate {
  name: string;
  routes: RouteCandidate[];
  /** Kind of the route the backend picked: "LAN" | "P2P" | "Tailscale" | "Relay". */
  transport_kind: string;
  link_mode: string;
  rtt_ms: number | null;
  relay_url?: string | null;
  ip: string;
}

export interface BetterRouteEvent {
  route_kind: RouteKind;
  route_label: string;
  link_mode: string;
  rtt_ms: number | null;
  current_label: string;
  current_rtt_ms: number | null;
  detail: string;
}

export interface RouteSwitchedEvent {
  route_kind: RouteKind;
  route_label: string;
  link_mode: string;
  rtt_ms: number | null;
  relay_url?: string | null;
  bitrate_kbps: number;
  auto_triggered: boolean;
  seamless: boolean;
}

export interface RelayServerEntry {
  id: string;
  label: string;
  url: string;
  region: string;
  enabled: boolean;
  builtin: boolean;
  invite_code: string;
}

export interface RelayServerStatus {
  id: string;
  label: string;
  url: string;
  region: string;
  enabled: boolean;
  builtin: boolean;
  available: boolean;
  rtt_ms: number | null;
  detail: string;
  active: boolean;
  selected: boolean;
  has_invite: boolean;
}

export interface RelayServersResponse {
  mode: "auto" | "manual" | string;
  selected_relay_url: string;
  direct_only: boolean;
  servers: RelayServerStatus[];
}

export interface PeerDevice {
  id: string;
  name: string;
  os: OsKind;
  ip: string;
  media_port: number;
  sidecar_port: number;
  online: boolean;
  is_self: boolean;
  host_ready: boolean;
  codec_summary: string;
  transport_kind: string;
  link_mode: string; // "lan" | "direct" | "tailscale" | "relay" | "local" | "offline"
  relay_region: string;
  rtt_ms: number | null;
  endpoint_id?: string | null;
  direct_addrs?: string[];
  relay_url?: string | null;
  ssh_user?: string | null;
  routes?: RouteCandidate[];
  preferred_route?: RouteKind;
  preferred_relay_url?: string | null;
  mac_addrs?: string[];
}

export interface KnownPeer {
  endpoint_id: string;
  name: string;
  os: OsKind;
  direct_addrs: string[];
  relay_url?: string | null;
  media_port: number;
  sidecar_port: number;
  ssh_user?: string | null;
  mac_addrs?: string[];
}

export interface HiddenPeer {
  id: string;
  name: string;
  endpoint_id?: string | null;
}

export type DisplayMode =
  | "super_screen"
  | "physical"
  | "virtual_extended"
  | "physical_privacy";

export interface WorkspaceConfig {
  passphrase: string;
  rendezvous_url: string;
  relay_url: string;
  invite_code: string;
  device_name: string;
  enable_lan_mdns: boolean;
  enable_tailscale_fallback: boolean;
  host_mode_enabled: boolean;
  direct_only: boolean;
  strict_peer_allowlist: boolean;
  trusted_endpoint_ids: string[];
  device_group_id?: string;
  known_peers: KnownPeer[];
  hidden_peers?: HiddenPeer[];
  auto_switch_better_route?: boolean;
  default_display_mode?: DisplayMode;
  auto_unlock_on_connect?: boolean;
  mute_host_on_connect?: boolean;
  peer_unlock_secrets?: Record<string, string>;
  peer_route_prefs?: Record<string, RouteKind>;
  peer_relay_prefs?: Record<string, string>;
  peer_aliases?: Record<string, string>;
  relay_servers?: RelayServerEntry[];
  disabled_builtin_relays?: string[];
  relay_selection_mode?: "auto" | "manual" | string;
  selected_relay_url?: string;
  preferred_codec?: "auto" | "hevc" | "h264" | "av1" | string;
  chroma_profile?: "auto" | "444_10" | "444_8" | "420_10" | "420_8" | string;
  color_full_range?: boolean;
  fec_group_size?: number;
  vfr_enabled?: boolean;
  accent_color?: string;
  surface_color?: string;
  language?: AppLang | string;
  ui_zoom?: number;
}

export interface PassphraseStrength {
  entropy_bits: number;
  level: "weak" | "moderate" | "strong" | string;
  collision_safe: boolean;
  warning: string | null;
}

export interface LocalHostStatus {
  host_mode_enabled: boolean;
  os: string;
  endpoint_id: string | null;
  direct_addrs: string[];
  sidecar_ready: boolean;
  media_ready: boolean;
  media_engine: string;
  media_port: number;
  screen_recording_granted?: boolean;
  accessibility_granted?: boolean;
  tailscale_detected?: boolean;
  autostart_enabled?: boolean;
  vpn_active?: boolean;
  vpn_ifaces?: string[];
  bound_physical_nic?: string | null;
  bound_physical_ip?: string | null;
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
  display_mode?: DisplayMode;
  dpi_percent?: number | null;
  preferred_route?: RouteKind;
  preferred_codec?: "auto" | "hevc" | "h264" | "av1" | string;
  chroma_profile?: "auto" | "444_10" | "444_8" | "420_10" | "420_8" | string;
  color_full_range?: boolean;
  fec_group_size?: number;
  vfr_enabled?: boolean;
  frame_time_p99_ms?: number;
  fps_1pct_low?: number;
  nack_recovered?: number;
  idr_count?: number;
  accent_color?: string;
  surface_color?: string;
  language?: AppLang | string;
  ui_zoom?: number;
}

export interface RemoteDisplayInfo {
  id: string;
  name: string;
  width: number;
  height: number;
  fps: number;
  left: number;
  top: number;
  bounds_width?: number;
  bounds_height?: number;
  is_primary: boolean;
  is_virtual: boolean;
  enabled?: boolean;
}

export interface StreamTelemetry {
  active: boolean;
  host_name: string;
  measured_fps: number;
  /** Complete frames waiting for decoder submission, null when the queue cannot be sampled. */
  decode_queue_frames?: number | null;
  frame_time_ms: number;
  bitrate_mbps: number;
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
  is_fullscreen: boolean;
  always_on_top: boolean;
  mini_mode: boolean;
  read_only: boolean;
  scale_mode: string;
  fs_pin_topbar: boolean;
  link_mode: string;
  relay_region: string;
  target_fps: number;
  target_bitrate_kbps: number;
  active_route_kind?: string;
  active_route_label?: string;
  active_relay_url?: string | null;
  active_rtt_ms?: number | null;
  auto_switch_better_route?: boolean;
  audio_muted?: boolean;
  host_muted?: boolean;
  auto_lock_on_disconnect?: boolean;
  host_os?: OsKind;
  configured_bitrate_kbps?: number;
  supports_virtual_display?: boolean;
  supports_privacy_screen?: boolean;
  display_mode?: DisplayMode;
  stream_engine?: string;
  displays?: RemoteDisplayInfo[];
  active_display_id?: string;
  open_aux_display_ids?: string[];
  hide_local_cursor?: boolean;
  preferred_codec?: "auto" | "hevc" | "h264" | "av1" | string;
  chroma_profile?: "auto" | "444_10" | "444_8" | "420_10" | "420_8" | string;
  color_full_range?: boolean;
  fec_group_size?: number;
  vfr_enabled?: boolean;
  frame_time_p99_ms?: number;
  fps_1pct_low?: number;
  nack_recovered?: number;
  idr_count?: number;
  accent_color?: string;
  surface_color?: string;
  language?: AppLang | string;
  ui_zoom?: number;
}

export interface RemoteFileEntry {
  name: string;
  path: string;
  is_dir: boolean;
  size: number;
  modified_ts: number;
}

export interface RemoteDirListing {
  ok: boolean;
  current_dir: string;
  parent_dir: string | null;
  entries: RemoteFileEntry[];
}

export interface PreviewResponse {
  ok: boolean;
  source: "live" | "wallpaper";
  mime: string;
  data_base64: string;
  sha256: string;
}

export interface ClipHistoryItem {
  id: string;
  direction: "local->remote" | "remote->local";
  kind: "text" | "image";
  preview: string;
  sha256: string;
  timestamp: string;
  size_bytes?: number;
  char_count?: number | null;
  thumbnail_data_url?: string | null;
}

export interface NetworkStatus {
  relay_region: string;
  relay_label: string;
  relay_ip: string;
  active: boolean;
}

export interface AppVersionInfo {
  local_revision?: string | null;
  version: string;
  os: string;
  arch: string;
  install_kind: string;
  install_target: string;
  is_installed_app: boolean;
}

export interface AppUpdateInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_url: string;
  release_notes: string;
  release_notes_by_lang?: Record<string, string>;
  published_at: string;
  asset_name: string;
  download_url: string;
  asset_size: number;
  asset_sha256: string | null;
  install_kind: string;
  install_target: string;
  is_installed_app: boolean;
}

export interface UpdateProgressEvent {
  phase: "checking" | "downloading" | "verifying" | "installing" | "restarting" | "error" | string;
  downloaded_bytes: number;
  total_bytes: number;
  percent: number;
  message: string;
}

export interface ConnectStepItem {
  idx: number;
  label: string;
  state: "pending" | "active" | "done" | "error";
  ms: number | null;
  meta: string;
}

export interface ConnectStageEvent {
  milestone: string;
  session_seq: number;
  stage: number;
  status: "running" | "done" | "error";
  percent: number;
  elapsed_ms: number;
  host_name: string;
  local_name: string;
  link_mode: string;
  rtt_ms: number | null;
  protocol_line: string;
  steps: ConnectStepItem[];
}

export interface StreamHealthEvent {
  status: "connected" | "reconnecting" | "disconnected" | "taken_over";
  attempt: number;
  max_attempts: number;
  /** For "taken_over", the name of the device now in control. */
  message: string;
}


export interface AgentStatus {
  /** False on a guest connection, whose owner did not agree to AI. */
  available: boolean;
  allowed: boolean;
  activity: "idle" | "working" | "waiting" | "paused";
}
