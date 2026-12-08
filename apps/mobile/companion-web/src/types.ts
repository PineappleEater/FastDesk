export type ThemeMode = "light" | "dark";
export type TouchMode = "trackpad" | "direct";
export type FrameLayout = "portrait" | "landscape" | "responsive";
export type StreamPreset = "true_color_office" | "smooth_low_bandwidth" | "low_latency_gaming";

export interface WorkspaceConfig {
  passphrase: string;
  rendezvousUrl: string;
  relayUrl: string;
  inviteCode: string;
}

export interface QrPairingPayload {
  v: number;
  passphrase: string;
  rendezvous_url: string;
  relay_url: string;
  invite_code: string;
  peer_endpoint_id?: string;
  peer_name?: string;
  peer_os?: string;
  peer_direct_addrs?: string[];
  peer_media_port?: number;
  peer_sidecar_port?: number;
}

export interface PeerDevice {
  device_id: string;
  hostname: string;
  os: "Windows" | "MacOS" | "Linux";
  endpoint_id: string;
  direct_addrs: string[];
  relay_url: string;
  media_port: number;
  sidecar_port: number;
  codec_summary: string;
  ssh_user: string;
  online: boolean;
  link_mode: "lan" | "campus" | "direct" | "relay" | "offline";
  rtt_ms: number | null;
  preview_note: string;
}

export interface StreamOptions {
  preset: StreamPreset;
  resolution: string;
  fps: 60 | 120;
  chroma444: boolean;
  privacyScreen: boolean;
  localMuted: boolean;
  hostMuted: boolean;
  dpiPercent: number;
  touchMode: TouchMode;
  dragLock: boolean;
}

export interface RemoteFileEntry {
  name: string;
  path: string;
  dir: "::desktop" | "::downloads" | "::documents";
  is_dir: boolean;
  size: number;
  modified: string;
}

export interface ClipboardItem {
  id: string;
  direction: "手机 → 桌面" | "桌面 → 手机";
  kind: "text" | "image";
  content: string;
  time: string;
}
