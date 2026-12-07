import type { PeerDevice, QrPairingPayload, RemoteFileEntry } from "./types";

const BASE32_ALPHABET = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

export function generatePassphrase(): string {
  const bytes = new Uint32Array(25);
  crypto.getRandomValues(bytes);
  const chars = Array.from(bytes, (b) => BASE32_ALPHABET[b % BASE32_ALPHABET.length]);
  return [0, 5, 10, 15, 20].map((i) => chars.slice(i, i + 5).join("")).join("-");
}

function toBase64UrlNoPad(bytes: Uint8Array): string {
  let bin = "";
  for (let i = 0; i < bytes.length; i++) {
    bin += String.fromCharCode(bytes[i]);
  }
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function fromBase64UrlNoPad(b64url: string): Uint8Array {
  const norm = b64url.replace(/-/g, "+").replace(/_/g, "/");
  const pad = norm.length % 4 === 0 ? "" : "=".repeat(4 - (norm.length % 4));
  const bin = atob(norm + pad);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) {
    out[i] = bin.charCodeAt(i);
  }
  return out;
}

export function buildQrUri(payload: QrPairingPayload): string {
  const json = JSON.stringify({
    v: 1,
    passphrase: payload.passphrase.trim(),
    rendezvous_url: payload.rendezvous_url.trim(),
    relay_url: payload.relay_url.trim(),
    invite_code: payload.invite_code.trim(),
    ...(payload.peer_endpoint_id ? { peer_endpoint_id: payload.peer_endpoint_id.trim() } : {}),
    ...(payload.peer_name ? { peer_name: payload.peer_name.trim() } : {}),
    ...(payload.peer_os ? { peer_os: payload.peer_os.trim() } : {}),
    ...(payload.peer_direct_addrs?.length ? { peer_direct_addrs: payload.peer_direct_addrs } : {}),
    ...(payload.peer_media_port ? { peer_media_port: payload.peer_media_port } : {}),
    ...(payload.peer_sidecar_port ? { peer_sidecar_port: payload.peer_sidecar_port } : {}),
  });
  const encoded = toBase64UrlNoPad(new TextEncoder().encode(json));
  return `fastdesk://join?data=${encoded}`;
}

export function parseQrUri(uri: string): QrPairingPayload {
  const trimmed = uri.trim();
  if (!trimmed.startsWith("fastdesk://join?")) {
    throw new Error("链接必须以 fastdesk://join? 开头");
  }
  const queryPart = trimmed.slice("fastdesk://join?".length);
  const params = new URLSearchParams(queryPart);
  const data = params.get("data");
  if (!data) {
    throw new Error("缺少 data 参数");
  }
  const decoded = new TextDecoder().decode(fromBase64UrlNoPad(data.trim()));
  const parsed = JSON.parse(decoded) as QrPairingPayload;
  if (parsed.v !== 1 || !parsed.passphrase) {
    throw new Error("无效的 FastDesk 二维码载荷");
  }
  return parsed;
}

export interface RelayConfigPayload {
  v: number;
  relay_url: string;
  rendezvous_url: string;
  access_token: string;
  region_label: string;
}

export function parseRelayUri(uri: string): RelayConfigPayload {
  const trimmed = uri.trim();
  if (!trimmed.startsWith("fastdesk://relay?")) {
    throw new Error("链接必须以 fastdesk://relay? 开头");
  }
  const queryPart = trimmed.slice("fastdesk://relay?".length);
  const params = new URLSearchParams(queryPart);
  const data = params.get("data");
  if (!data) {
    throw new Error("缺少 data 参数");
  }
  const decoded = new TextDecoder().decode(fromBase64UrlNoPad(data.trim()));
  const parsed = JSON.parse(decoded) as RelayConfigPayload;
  if (parsed.v !== 1 || !parsed.relay_url) {
    throw new Error("无效的中继配置链接");
  }
  return parsed;
}

/**
 * Runs genuine PBKDF2-HMAC-SHA256 (100,000 iterations, salt="fastdesk-zk-workspace-v1")
 * via WebCrypto to produce a 64-byte master key and a deterministic fingerprint in browser.
 */
export async function deriveMasterFingerprint(passphrase: string): Promise<string> {
  const trimmed = passphrase.trim();
  if (!trimmed) return "";
  const enc = new TextEncoder();
  const baseKey = await crypto.subtle.importKey(
    "raw",
    enc.encode(trimmed),
    "PBKDF2",
    false,
    ["deriveBits"]
  );
  const bits = await crypto.subtle.deriveBits(
    {
      name: "PBKDF2",
      salt: enc.encode("fastdesk-zk-workspace-v1"),
      iterations: 100_000,
      hash: "SHA-256",
    },
    baseKey,
    512
  );
  const digest = await crypto.subtle.digest("SHA-256", bits);
  return Array.from(new Uint8Array(digest))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

export const SAMPLE_PEERS: PeerDevice[] = [
  {
    device_id: "win-workstation",
    hostname: "STUDIO-WORKSTATION",
    os: "Windows",
    endpoint_id: "5a8f0c32d917e6b2441c80f9b27a11498bc5f7230d4e61289b3f74d1a2c89304",
    direct_addrs: ["192.168.50.10:27989"],
    relay_url: "",
    media_port: 27989,
    sidecar_port: 27995,
    codec_summary: "HEVC 10-bit 4:4:4 · NVENC",
    ssh_user: "demo",
    online: true,
    link_mode: "lan",
    rtt_ms: 2,
    preview_note: "Visual Studio Code + Terminal",
  },
  {
    device_id: "campus-gpu-node",
    hostname: "CAMPUS-WORKSTATION",
    os: "Windows",
    endpoint_id: "91d42e66a8130fc89b2d3478c9a120ff33902c7d88b1234aa09182c7d4190e22",
    direct_addrs: ["10.20.4.18:27989"],
    relay_url: "",
    media_port: 27989,
    sidecar_port: 27995,
    codec_summary: "HEVC 10-bit 4:4:4 · AV1",
    ssh_user: "demo",
    online: true,
    link_mode: "campus",
    rtt_ms: 8,
    preview_note: "Workbench / Analytics",
  },
  {
    device_id: "mac-studio-home",
    hostname: "MacBook-Pro-M4",
    os: "MacOS",
    endpoint_id: "c834f92014bd22e770c4189d5a012ee87f49102bc3391d2234ab56789cd01234",
    direct_addrs: ["203.0.113.44:27989"],
    relay_url: "",
    media_port: 27989,
    sidecar_port: 27995,
    codec_summary: "HEVC 10-bit 4:4:4 · VideoToolbox",
    ssh_user: "demo",
    online: true,
    link_mode: "direct",
    rtt_ms: 19,
    preview_note: "Xcode + Keynote",
  },
  {
    device_id: "relay-node-01",
    hostname: "REMOTE-RELAY-HOST",
    os: "Windows",
    endpoint_id: "742bc019938fa104e2b911c330d409e27f84122b9801d2e33488a9b01c2d3e4f",
    direct_addrs: [],
    relay_url: "https://relay.example.com",
    media_port: 27989,
    sidecar_port: 27995,
    codec_summary: "HEVC 4:2:0 · 60 Hz",
    ssh_user: "demo",
    online: true,
    link_mode: "relay",
    rtt_ms: 46,
    preview_note: "端到端加密中继通道",
  },
  {
    device_id: "linux-rack-04",
    hostname: "LAB-UBUNTU-04",
    os: "Linux",
    endpoint_id: "1102aabbccddeeff223344556677889900112233445566778899aabbccddeeff",
    direct_addrs: [],
    relay_url: "",
    media_port: 27989,
    sidecar_port: 27995,
    codec_summary: "H.264",
    ssh_user: "ubuntu",
    online: false,
    link_mode: "offline",
    rtt_ms: null,
    preview_note: "离线主机",
  },
];

export const INITIAL_REMOTE_FILES: RemoteFileEntry[] = [
  { name: "Benchmarks", path: "C:\\Users\\demo\\Desktop\\Benchmarks", dir: "::desktop", is_dir: true, size: 0, modified: "今天 14:20" },
  { name: "FastDesk_Benchmark_v2.xlsx", path: "C:\\Users\\demo\\Desktop\\FastDesk_Benchmark_v2.xlsx", dir: "::desktop", is_dir: false, size: 1_842_190, modified: "今天 15:42" },
  { name: "Design_Spec_v2.pdf", path: "C:\\Users\\demo\\Desktop\\Design_Spec_v2.pdf", dir: "::desktop", is_dir: false, size: 6_410_240, modified: "昨天 22:10" },
  { name: "sidecar_config_notes.txt", path: "C:\\Users\\demo\\Desktop\\sidecar_config_notes.txt", dir: "::desktop", is_dir: false, size: 4_820, modified: "12-05 18:05" },
  { name: "iroh_relay_trace.log", path: "C:\\Users\\demo\\Downloads\\iroh_relay_trace.log", dir: "::downloads", is_dir: false, size: 328_400, modified: "今天 11:30" },
  { name: "apollo-2026-build.zip", path: "C:\\Users\\demo\\Downloads\\apollo-2026-build.zip", dir: "::downloads", is_dir: false, size: 42_900_120, modified: "12-04 09:15" },
  { name: "Release_Notes.md", path: "C:\\Users\\demo\\Documents\\Release_Notes.md", dir: "::documents", is_dir: false, size: 18_432, modified: "今天 09:00" },
];
