/* Stands in for the native side, so that the desktop app's own interface runs in a page. Every device here is made up. */
const query = new URLSearchParams(location.search);
const en = query.get("lang") === "en";
const theme = query.get("theme") === "dark" ? "dark" : "light";
const t = (zh: string, english: string) => (en ? english : zh);

// The app keeps its settings in localStorage. Give it a store of its own.
const kept = new Map<string, string>([
  ["fastdesk_lang_v1", en ? "en" : "zh-CN"],
  ["fastdesk_lang_system_v1", "0"],
  ["fastdesk_theme", theme],
]);
Object.defineProperty(window, "localStorage", {
  configurable: true,
  value: {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => void kept.set(k, String(v)),
    removeItem: (k: string) => void kept.delete(k),
    clear: () => kept.clear(),
    key: (i: number) => [...kept.keys()][i] ?? null,
    get length() { return kept.size; },
  },
});

const route = (mode: "lan" | "direct", rtt: number) => ({
  id: mode, kind: mode === "lan" ? "lan_direct" : "p2p_direct", label: mode === "lan" ? t("局域网", "LAN") : t("直连", "Direct"),
  target: "", detail: "", link_mode: mode, available: true, rtt_ms: rtt, media_port: 1, sidecar_port: 1,
});
const device = (id: string, name: string, os: string, rtt: number | null, mode: "lan" | "direct" | "local" | "offline", more = {}) => ({
  id, name, os, ip: "", media_port: 1, sidecar_port: 1, online: mode !== "offline", is_self: false, host_ready: true,
  codec_summary: "HEVC 10-bit 4:4:4", transport_kind: mode === "lan" ? "LAN" : mode === "direct" ? "P2P" : "", link_mode: mode,
  relay_region: "", rtt_ms: rtt, endpoint_id: id, direct_addrs: [], relay_url: null,
  routes: rtt && (mode === "lan" || mode === "direct") ? [route(mode, rtt)] : [], ...more,
});
const devices = [
  device("self", t("我的 MacBook", "My MacBook"), "macos", null, "local", { is_self: true }),
  device("pc", t("工作室电脑", "Studio PC"), "windows", 2, "lan"),
  device("home", t("家里的 Mac mini", "Mac mini at home"), "macos", 18, "direct"),
  device("lab", t("实验室电脑", "Lab PC"), "windows", null, "offline"),
];
let config: Record<string, unknown> = {
  passphrase: "x-y-z", rendezvous_url: "", relay_url: "", invite_code: "", device_name: devices[0].name, enable_lan_mdns: true,
  enable_tailscale_fallback: false, host_mode_enabled: true, direct_only: false, strict_peer_allowlist: true,
  trusted_endpoint_ids: ["pc", "home", "lab"], device_group_id: "g", known_peers: [], hidden_peers: [],
  default_display_mode: "super_screen", auto_unlock_on_connect: true, mute_host_on_connect: false,
};

async function preview() {
  const file = await (await fetch(`/shots/desk-${en ? "en" : "zh"}-${theme}.webp`)).arrayBuffer();
  let text = "";
  for (const byte of new Uint8Array(file)) text += String.fromCharCode(byte);
  return { ok: true, source: "live", mime: "image/webp", data_base64: btoa(text), sha256: "a" };
}

type Args = Record<string, unknown>;
const answers: Record<string, unknown> = {
  get_workspace_config: () => config,
  save_workspace_config: (a: Args) => (config = { ...config, ...(a.config as object) }),
  discover_devices: devices,
  get_screen_resolution: [2560, 1600],
  local_os: "macos",
  set_console_glass: 0x1ff,
  // The native side stores these and hands them back.
  set_app_accent: (a: Args) => a.accent,
  set_app_surface: (a: Args) => a.surface,
  set_app_language: (a: Args) => a.language ?? a.lang,
  set_app_zoom: (a: Args) => {
    document.documentElement.style.setProperty("zoom", String(a.zoom));
    return a.zoom;
  },
  get_local_host_status: { host_mode_enabled: true, os: "macos", endpoint_id: "self", direct_addrs: [], sidecar_ready: true, media_ready: true, media_engine: "core", media_port: 1, screen_recording_granted: true, accessibility_granted: true, autostart_enabled: true },
  get_app_version_info: { version: __APP_VERSION__, os: "macos", arch: "arm64", install_kind: "app", install_target: "", is_installed_app: true },
  get_clipboard_history: { paused: false, items: [] },
  list_relay_servers: { mode: "auto", selected_relay_url: "", direct_only: false, servers: [] },
  list_port_forwards: [],
  probe_peer_routes: (a: Args) => (devices.find((d) => [a.peerId, a.id, a.endpointId].includes(d.id)) ?? devices[1]).routes,
  fetch_host_preview: preview,
  device_group_status: { id: "g", state: "ready", devices: [], members: [], requests: [], pending: [] },
  agent_access: ["pc", "home"],
  get_stream_telemetry: { active: false },
};

let calls = 0;
const page = window as unknown as Record<string, unknown>;
page.__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
  transformCallback: (f: unknown) => { page[`_${++calls}`] = f; return calls; },
  unregisterCallback() {},
  convertFileSrc: (path: string) => path,
  invoke: async (name: string, args: Args = {}) => {
    if (name.startsWith("plugin:")) return name.endsWith("listen") ? 1 : null;
    const answer = answers[name];
    if (typeof answer === "function") return structuredClone(await answer(args));
    return answer === undefined ? null : structuredClone(answer);
  },
};
page.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
export {};
