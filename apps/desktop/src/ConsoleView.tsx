import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import QRCode from "qrcode";
import {
  Monitor,
  Laptop,
  ArrowRight,
  ArrowUpCircle,
  CheckCircle2,
  RefreshCw,
  SlidersHorizontal,
  Sun,
  Moon,
  SunMoon,
  FolderUp,
  Terminal,
  ClipboardList,
  Network,
  ChevronUp,
  ChevronDown,
  Check,
  Grid,
  X,
  Folder,
  FileText,
  Upload,
  Download,
  CornerUpLeft,
  ExternalLink,
  Pause,
  Play,
  Send,
  Trash2,
  ShieldCheck,
  QrCode,
  Copy,
  KeyRound,
} from "lucide-react";
import type {
  ClipHistoryItem,
  KeymapMode,
  MouseMode,
  NetworkStatus,
  PeerDevice,
  PortForwardInfo,
  PreviewResponse,
  QualityPreset,
  RemoteDirListing,
  StreamConfig,
  StreamTelemetry,
  ThemeMode,
  WorkspaceConfig,
  PassphraseStrength,
  LocalHostStatus,
  AppVersionInfo,
  AppUpdateInfo,
  UpdateProgressEvent,
  ConnectStageEvent,
  RouteCandidate,
  RouteKind,
} from "./types";

interface ConsoleViewProps {
  themeMode: ThemeMode;
  resolvedTheme: "light" | "dark";
  onChangeTheme: (next: ThemeMode) => void;
}

type DrawerKind = null | "settings" | "files" | "clipboard" | "ports" | "workspace" | "update";

function WindowsFourPaneIcon() {
  return (
    <svg width="11" height="11" viewBox="0 0 12 12" fill="currentColor">
      <rect x="0.8" y="0.8" width="4.6" height="4.6" rx="0.6" />
      <rect x="6.6" y="0.8" width="4.6" height="4.6" rx="0.6" />
      <rect x="0.8" y="6.6" width="4.6" height="4.6" rx="0.6" />
      <rect x="6.6" y="6.6" width="4.6" height="4.6" rx="0.6" />
    </svg>
  );
}

/** Minimal fallback backdrop shown only before first real screenshot/wallpaper loads */
function HeroFallbackBackdrop() {
  return (
    <svg
      className="fd-hero-photo"
      viewBox="0 0 800 320"
      preserveAspectRatio="xMidYMid slice"
      aria-hidden="true"
    >
      <defs>
        <linearGradient id="fdSky" x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor="#14171d" />
          <stop offset="100%" stopColor="#0d0f14" />
        </linearGradient>
      </defs>
      <rect width="800" height="320" fill="url(#fdSky)" />
      <g stroke="rgba(255,255,255,0.045)" strokeWidth="1" fill="none">
        <line x1="0" y1="210" x2="800" y2="210" />
        <line x1="160" y1="0" x2="360" y2="320" />
        <line x1="640" y1="0" x2="440" y2="320" />
      </g>
    </svg>
  );
}

function linkLabel(dev: PeerDevice): string {
  if (!dev.online) return "离线";
  if (dev.is_self) return "本机";
  if (dev.link_mode === "relay") {
    return dev.rtt_ms ? `加密中继 ${dev.rtt_ms}ms` : "加密中继";
  }
  if (dev.link_mode === "lan") return dev.rtt_ms ? `局域网 ${dev.rtt_ms}ms` : "局域网直连";
  if (dev.link_mode === "campus") return dev.rtt_ms ? `校园直连 ${dev.rtt_ms}ms` : "校园网直连";
  return dev.rtt_ms ? `P2P ${dev.rtt_ms}ms` : "P2P 直连";
}

function routeKindShortName(kind: RouteKind): string {
  switch (kind) {
    case "lan_direct":
      return "局域网直连";
    case "p2p_direct":
      return "FastDesk P2P";
    case "tailscale":
      return "Tailscale";
    case "p2p_relay":
      return "加密中继";
    default:
      return "自动优选";
  }
}

function quickCardRouteSummary(dev: PeerDevice): string {
  if (!dev.online) return "设备离线";
  if (dev.is_self) return "本机服务就绪";
  const pref = dev.preferred_route || "auto";
  const active =
    (pref !== "auto" && dev.routes?.find((r) => r.kind === pref && r.available)) ||
    dev.routes?.find((r) => r.available) ||
    null;
  const rtt = active?.rtt_ms ?? dev.rtt_ms;
  const rttTxt = rtt != null ? ` ${rtt}ms` : "";
  const lm = active?.link_mode || dev.link_mode;
  const kind = active?.kind;
  if (kind === "lan_direct") {
    return `${lm === "campus" ? "UDP LAN · 校园直连" : "UDP LAN · 局域网"}${rttTxt}`;
  }
  if (kind === "tailscale") {
    if (lm === "relay") return `UDP Relay · DERP中继${rttTxt}`;
    return `${lm === "campus" ? "UDP Tailscale · 校园" : "UDP Tailscale · 直连"}${rttTxt}`;
  }
  if (kind === "p2p_relay" || lm === "relay") {
    return `UDP Relay · 加密中继${rttTxt}`;
  }
  if (kind === "p2p_direct") {
    if (lm === "lan") return `UDP P2P · 局域网${rttTxt}`;
    if (lm === "campus") return `UDP P2P · 校园直连${rttTxt}`;
    return `UDP P2P · 直连${rttTxt}`;
  }
  return linkLabel(dev);
}

function formatPeerEndpoint(ip: string, port: number): string {
  if (ip.length > 24 && !ip.includes(".")) {
    return `${ip.slice(0, 6)}…${ip.slice(-4)}:${port}`;
  }
  return `${ip}:${port}`;
}

function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}

function formatClipTime(ts: string): string {
  const num = Number(ts);
  if (!Number.isNaN(num) && num > 1_000_000_000) {
    return new Date(num).toLocaleTimeString([], { hour12: false });
  }
  return ts;
}

function cachePreviewKey(deviceId: string): string {
  return `fastdesk_preview_${deviceId}`;
}

/** Apple Shortcuts / Instruments style rounded-elbow orthogonal bus path */
function buildFilletedBusPath(midY: number, laneY: number): string {
  const xStart = 112;
  const xTurn1 = 142;
  const xTurn2 = 378;
  const xEnd = 408;
  const dy = laneY - midY;
  const absDy = Math.abs(dy);
  if (absDy < 1) {
    return `M ${xStart} ${midY} L ${xEnd} ${midY}`;
  }
  const r = Math.min(7, absDy / 2);
  const s = dy > 0 ? 1 : -1;
  return [
    `M ${xStart} ${midY}`,
    `L ${xTurn1 - r} ${midY}`,
    `Q ${xTurn1} ${midY} ${xTurn1} ${midY + s * r}`,
    `L ${xTurn1} ${laneY - s * r}`,
    `Q ${xTurn1} ${laneY} ${xTurn1 + r} ${laneY}`,
    `L ${xTurn2 - r} ${laneY}`,
    `Q ${xTurn2} ${laneY} ${xTurn2} ${laneY - s * r}`,
    `L ${xTurn2} ${midY + s * r}`,
    `Q ${xTurn2} ${midY} ${xTurn2 + r} ${midY}`,
    `L ${xEnd} ${midY}`,
  ].join(" ");
}

export default function ConsoleView({
  themeMode,
  resolvedTheme,
  onChangeTheme,
}: ConsoleViewProps) {
  const [devices, setDevices] = useState<PeerDevice[]>([]);
  const [selectedId, setSelectedId] = useState<string>("");
  const [navSection, setNavSection] = useState<"device" | "all">("device");
  const [myDevOpen, setMyDevOpen] = useState(true);
  const [quickOpen, setQuickOpen] = useState(true);

  const [drawer, setDrawer] = useState<DrawerKind>(null);
  const [terminalPopover, setTerminalPopover] = useState(false);
  const [routePopoverOpen, setRoutePopoverOpen] = useState(false);
  const [probingRoutes, setProbingRoutes] = useState(false);

  const [preset, setPreset] = useState<QualityPreset>("true_color_office");
  const [resOption, setResOption] = useState<string>("2560x1600");
  const [dpiOption, setDpiOption] = useState<number>(0); // 0 = keep remote current
  const [bitrateOption, setBitrateOption] = useState<number>(0); // 0 = auto (160M direct 4:4:4 / 20M relay)
  const [mouseMode, setMouseMode] = useState<MouseMode>("free_absolute");
  const [keymapMode, setKeymapMode] = useState<KeymapMode>("office_smart");
  const [virtualDisplay, setVirtualDisplay] = useState(true);
  const [privacyScreen, setPrivacyScreen] = useState(true);
  const [screenPx, setScreenPx] = useState<[number, number]>([3024, 1890]);

  const [networkStatus, setNetworkStatus] = useState<NetworkStatus>({
    relay_region: "p2p-direct",
    relay_label: "P2P 直连",
    relay_ip: "",
    active: true,
  });

  const [previewMap, setPreviewMap] = useState<
    Record<string, { url: string; source: "live" | "wallpaper" | "cached" }>
  >({});
  const [previewLoading, setPreviewLoading] = useState(false);
  const [refreshingNodes, setRefreshingNodes] = useState(false);
  const [probingLatency, setProbingLatency] = useState(false);
  const [latencyUpdatedBadge, setLatencyUpdatedBadge] = useState(false);
  const latencyBadgeTimer = useRef<number | null>(null);
  const refreshSeqRef = useRef(0);
  const lastConnectSeqRef = useRef(0);
  const pairSeqRef = useRef(0);
  const probeSeqRef = useRef(0);
  const receivedErrorStageRef = useRef(false);

  const [telemetry, setTelemetry] = useState<StreamTelemetry | null>(null);
  const [toast, setToast] = useState("");
  const [connecting, setConnecting] = useState(false);
  const [pairModal, setPairModal] = useState<{
    dev: PeerDevice;
    pin: string;
    webUrl: string;
    status: string;
  } | null>(null);

  // File transfer drawer state
  const [dirListing, setDirListing] = useState<RemoteDirListing | null>(null);
  const [filesLoading, setFilesLoading] = useState(false);
  const [draggingFile, setDraggingFile] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  // Clipboard drawer state
  const [clipPaused, setClipPaused] = useState(false);
  const [clipItems, setClipItems] = useState<ClipHistoryItem[]>([]);

  // Port forward drawer state
  const [forwards, setForwards] = useState<PortForwardInfo[]>([]);
  const [pfRemotePort, setPfRemotePort] = useState("8888");
  const [pfLocalPort, setPfLocalPort] = useState("18888");
  const [pfStarting, setPfStarting] = useState(false);

  // Zero-Knowledge Workspace & QR state
  const [wsConfig, setWsConfig] = useState<WorkspaceConfig>({
    passphrase: "",
    rendezvous_url: "",
    relay_url: "",
    invite_code: "",
    device_name: "FastDesk-Client",
    enable_lan_mdns: true,
    enable_tailscale_fallback: true,
    host_mode_enabled: true,
    direct_only: false,
    strict_peer_allowlist: false,
    trusted_endpoint_ids: [],
    known_peers: [],
    auto_switch_better_route: false,
    peer_route_prefs: {},
  });
  const [wsSaving, setWsSaving] = useState(false);
  const [wsQrUri, setWsQrUri] = useState("");
  const [wsQrSvg, setWsQrSvg] = useState("");
  const [wsImportText, setWsImportText] = useState("");
  const [relayImportText, setRelayImportText] = useState("");
  const [wsQuotaMsg, setWsQuotaMsg] = useState("");
  const [showPassphrase, setShowPassphrase] = useState(false);
  const [keyStrength, setKeyStrength] = useState<PassphraseStrength | null>(null);
  const [hostStatus, setHostStatus] = useState<LocalHostStatus | null>(null);

  // Self-Update state
  const [appVer, setAppVer] = useState<AppVersionInfo | null>(null);
  const [updateInfo, setUpdateInfo] = useState<AppUpdateInfo | null>(null);
  const [updateChecking, setUpdateChecking] = useState(false);
  const [updateInstalling, setUpdateInstalling] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgressEvent | null>(null);
  const [updateError, setUpdateError] = useState<string>("");
  const [lastCheckedTime, setLastCheckedTime] = useState<string>("");

  // Scheme C Apple-Style Connection Topology & Dock state
  const [connectProbe, setConnectProbe] = useState<ConnectStageEvent | null>(null);
  const [probeVisible, setProbeVisible] = useState(false);
  const probeHideTimer = useRef<number | null>(null);

  useEffect(() => {
    setProbeVisible(false);
    setDirListing(null);
  }, [selectedId]);

  async function checkAppUpdate(manual = false) {
    if (updateChecking || updateInstalling) return;
    setUpdateChecking(true);
    setUpdateError("");
    try {
      const res = await invoke<AppUpdateInfo>("check_app_update");
      setUpdateInfo(res);
      setLastCheckedTime(new Date().toLocaleTimeString([], { hour12: false }));
      if (manual) {
        if (res.update_available) {
          showToast(`发现新版本 v${res.latest_version}`);
        } else {
          showToast(`当前已是最新版本 v${res.current_version}`);
        }
      }
    } catch (e) {
      const errMsg = String(e);
      setUpdateError(errMsg);
      if (manual) {
        showToast(`检查更新失败: ${errMsg}`);
      }
    } finally {
      setUpdateChecking(false);
    }
  }

  async function handleInstallUpdate() {
    if (updateInstalling) return;
    setUpdateInstalling(true);
    setUpdateError("");
    setUpdateProgress({
      phase: "checking",
      downloaded_bytes: 0,
      total_bytes: 0,
      percent: 1,
      message: "正在准备下载更新包...",
    });
    try {
      await invoke("install_app_update");
    } catch (e) {
      setUpdateInstalling(false);
      setUpdateError(String(e));
      showToast(`更新失败: ${String(e)}`);
    }
  }

  function showToast(msg: string) {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? "" : cur)), 2400);
  }

  async function refreshDevices() {
    const seq = ++refreshSeqRef.current;
    setRefreshingNodes(true);
    try {
      const prevSelectedName = devices
        .find((d) => d.id === selectedId)
        ?.name?.toLowerCase();
      const [list, net, scr] = await Promise.all([
        invoke<PeerDevice[]>("discover_devices"),
        invoke<NetworkStatus>("get_network_status").catch(() => null),
        invoke<[number, number]>("get_screen_resolution").catch(() => null),
      ]);
      if (seq !== refreshSeqRef.current) return;
      setDevices(list);
      if (net) setNetworkStatus(net);
      if (scr) setScreenPx(scr);
      const keepExact = selectedId ? list.find((d) => d.id === selectedId) : undefined;
      const keepByName =
        !keepExact && prevSelectedName
          ? list.find((d) => d.name.toLowerCase() === prevSelectedName)
          : undefined;
      if (keepByName) {
        setSelectedId(keepByName.id);
      } else if (!keepExact) {
        const preferred =
          list.find((d) => !d.is_self && d.online) ??
          list.find((d) => !d.is_self) ??
          list[0];
        if (preferred) {
          setSelectedId(preferred.id);
        }
      }
    } catch (e) {
      if (seq === refreshSeqRef.current) {
        showToast(`设备扫描失败: ${String(e)}`);
      }
    } finally {
      if (seq === refreshSeqRef.current) {
        setRefreshingNodes(false);
      }
    }
  }

  function routeTierRank(r: RouteCandidate): number {
    if (r.kind === "lan_direct") return 0;
    if (r.kind === "p2p_direct") return 1;
    if (r.kind === "tailscale") return r.link_mode === "relay" ? 2 : 1;
    if (r.kind === "p2p_relay") return 3;
    return 4;
  }

  async function probeAllPeerRoutes(dev: PeerDevice, silent = false) {
    if (probingRoutes) return;
    const pSeq = ++probeSeqRef.current;
    setProbingRoutes(true);
    try {
      const routes = await invoke<RouteCandidate[]>("probe_peer_routes", {
        peerKey: dev.name,
      });
      if (pSeq !== probeSeqRef.current) return;
      setDevices((prev) =>
        prev.map((item) => {
          if (item.name.toLowerCase() !== dev.name.toLowerCase()) return item;
          const pref = item.preferred_route ?? "auto";
          const avail = routes.filter((r) => r.available);
          const chosen =
            (pref !== "auto" ? avail.find((r) => r.kind === pref) : undefined) ??
            [...avail].sort(
              (a, b) =>
                routeTierRank(a) - routeTierRank(b) ||
                (a.rtt_ms ?? 9999) - (b.rtt_ms ?? 9999)
            )[0];
          return {
            ...item,
            routes,
            link_mode: chosen?.link_mode ?? item.link_mode,
            rtt_ms: chosen?.rtt_ms ?? item.rtt_ms,
            ip: chosen?.target || item.ip,
          };
        })
      );
      if (!silent) {
        showToast("已刷新全部候选链路延迟");
      }
    } catch (e) {
      if (!silent) showToast(`链路探测失败: ${String(e)}`);
    } finally {
      if (pSeq === probeSeqRef.current) {
        setProbingRoutes(false);
      }
    }
  }

  async function selectPeerRoute(dev: PeerDevice, kind: RouteKind) {
    try {
      const updated = await invoke<WorkspaceConfig>("set_peer_route_preference", {
        peerName: dev.name,
        routeKind: kind,
      });
      setWsConfig((cur) => ({
        ...cur,
        peer_route_prefs: updated.peer_route_prefs,
      }));
      await refreshDevices();
      setRoutePopoverOpen(false);
      showToast(
        kind === "auto"
          ? `${dev.name} 已恢复自动优选链路`
          : `${dev.name} 已选择：${routeKindShortName(kind)}`
      );
    } catch (e) {
      showToast(`设置链路失败: ${String(e)}`);
    }
  }

  async function toggleAutoSwitchBetterRoute(nextVal: boolean) {
    try {
      const updated = await invoke<WorkspaceConfig>("set_auto_switch_better_route", {
        enabled: nextVal,
      });
      setWsConfig((cur) => ({
        ...cur,
        auto_switch_better_route: updated.auto_switch_better_route,
      }));
      showToast(
        nextVal
          ? "已开启：发现更优直连链路时自动热切换"
          : "已关闭自动切换：发现更优链路时在顶栏弹出提示"
      );
    } catch (e) {
      showToast(`保存失败: ${String(e)}`);
    }
  }

  async function probeCurrentDeviceLatency(dev: PeerDevice) {
    if (probingLatency) return;
    setProbingLatency(true);
    const t0 = performance.now();
    try {
      await probeAllPeerRoutes(dev, true);
      // Align spin stop to a full 650ms cycle so RefreshCw never snaps abruptly mid-turn
      const elapsed = performance.now() - t0;
      const rem = 650 - (elapsed % 650);
      if (elapsed < 650 || rem < 280) {
        const waitMs = elapsed < 650 ? 650 - elapsed : rem;
        await new Promise((r) => setTimeout(r, waitMs));
      }
      if (latencyBadgeTimer.current) {
        window.clearTimeout(latencyBadgeTimer.current);
      }
      setLatencyUpdatedBadge(true);
      latencyBadgeTimer.current = window.setTimeout(() => {
        setLatencyUpdatedBadge(false);
      }, 1500);
    } finally {
      setProbingLatency(false);
    }
  }

  async function refreshLocalHostStatus() {
    try {
      const hs = await invoke<LocalHostStatus>("get_local_host_status");
      setHostStatus(hs);
    } catch {
      // ignore outside tauri
    }
  }

  // Clear focus on underlying buttons whenever drawers/popovers open or close to prevent stuck pressed states
  useEffect(() => {
    const active = document.activeElement as HTMLElement | null;
    if (active && active.tagName === "BUTTON") {
      active.blur();
    }
  }, [drawer, routePopoverOpen, terminalPopover]);

  useEffect(() => {
    invoke<WorkspaceConfig>("get_workspace_config")
      .then((c) => {
        if (c) setWsConfig(c);
      })
      .catch(() => {});
    invoke<AppVersionInfo>("get_app_version_info")
      .then(setAppVer)
      .catch(() => {});
    refreshLocalHostStatus();
    refreshDevices();

    let unlistenUpdate: (() => void) | null = null;
    listen<UpdateProgressEvent>("fastdesk-update-progress", (ev) => {
      setUpdateProgress(ev.payload);
      if (ev.payload.phase === "error") {
        setUpdateInstalling(false);
        setUpdateError(ev.payload.message);
      }
    })
      .then((fn) => {
        unlistenUpdate = fn;
      })
      .catch(() => {});

    let unlistenConnect: (() => void) | null = null;
    listen<ConnectStageEvent>("fastdesk-connect-stage", (ev) => {
      const p = ev.payload;
      if (!p) return;
      if (p.session_seq > 0) {
        if (p.session_seq < lastConnectSeqRef.current) return;
        lastConnectSeqRef.current = p.session_seq;
      }
      if (probeHideTimer.current) {
        window.clearTimeout(probeHideTimer.current);
        probeHideTimer.current = null;
      }
      setConnectProbe(p);
      setProbeVisible(true);
      if (p.status === "done") {
        probeHideTimer.current = window.setTimeout(() => {
          setProbeVisible(false);
        }, 420);
      } else if (p.status === "error") {
        receivedErrorStageRef.current = true;
        // Keep error state visible until user explicitly dismisses or retries!
      }
    })
      .then((fn) => {
        unlistenConnect = fn;
      })
      .catch(() => {});

    let unlistenAutoSwitch: (() => void) | null = null;
    listen<boolean>("fastdesk-auto-switch-changed", (ev) => {
      setWsConfig((cur) => ({ ...cur, auto_switch_better_route: Boolean(ev.payload) }));
    })
      .then((fn) => {
        unlistenAutoSwitch = fn;
      })
      .catch(() => {});

    const bgCheckTimer = setTimeout(() => {
      checkAppUpdate(false);
    }, 2200);

    const t = setInterval(async () => {
      try {
        const res = await invoke<StreamTelemetry>("get_stream_telemetry");
        setTelemetry(res);
      } catch {
        // ignore outside tauri
      }
    }, 600);
    return () => {
      clearInterval(t);
      clearTimeout(bgCheckTimer);
      if (probeHideTimer.current) window.clearTimeout(probeHideTimer.current);
      if (latencyBadgeTimer.current) window.clearTimeout(latencyBadgeTimer.current);
      if (unlistenUpdate) unlistenUpdate();
      if (unlistenConnect) unlistenConnect();
      if (unlistenAutoSwitch) unlistenAutoSwitch();
    };
  }, []);

  useEffect(() => {
    invoke<PassphraseStrength>("assess_passphrase", {
      passphrase: wsConfig.passphrase,
    })
      .then(setKeyStrength)
      .catch(() => {});
  }, [wsConfig.passphrase]);

  async function renderWorkspaceQr() {
    try {
      const uri = await invoke<string>("get_workspace_qr");
      setWsQrUri(uri);
      const svg = await QRCode.toString(uri, {
        type: "svg",
        margin: 1,
        width: 176,
        color: { dark: "#111827", light: "#ffffff" },
      });
      setWsQrSvg(svg);
    } catch {
      setWsQrUri("");
      setWsQrSvg("");
    }
  }

  async function saveWorkspace(nextCfg: WorkspaceConfig) {
    setWsSaving(true);
    try {
      const saved = await invoke<WorkspaceConfig>("save_workspace_config", {
        config: nextCfg,
      });
      setWsConfig(saved);
      await renderWorkspaceQr();
      await refreshLocalHostStatus();
      await refreshDevices();
      showToast("私密工作区已更新，正在搜索同组设备");
    } catch (e) {
      showToast(`保存工作区失败: ${String(e)}`);
    } finally {
      setWsSaving(false);
    }
  }

  const currentDevice =
    devices.find((d) => d.id === selectedId) ?? devices[0] ?? null;

  async function loadDevicePreview(dev: PeerDevice, forceRefresh: boolean) {
    if (!dev || dev.is_self) return;
    // Populate cached thumbnail immediately if not in memory yet
    if (!previewMap[dev.id]) {
      try {
        const raw = localStorage.getItem(cachePreviewKey(dev.id));
        if (raw) {
          const parsed = JSON.parse(raw) as { url: string };
          if (parsed.url) {
            setPreviewMap((m) => ({
              ...m,
              [dev.id]: { url: parsed.url, source: "cached" },
            }));
          }
        }
      } catch {
        // ignore storage errors
      }
    }
    if (!dev.online) return;

    setPreviewLoading(true);
    try {
      const res = await invoke<PreviewResponse>("fetch_host_preview", {
        ip: dev.ip,
        sidecarPort: dev.sidecar_port,
        refresh: forceRefresh,
      });
      if (res?.ok && res.data_base64) {
        const dataUrl = `data:${res.mime || "image/jpeg"};base64,${res.data_base64}`;
        setPreviewMap((m) => ({
          ...m,
          [dev.id]: { url: dataUrl, source: res.source },
        }));
        try {
          localStorage.setItem(
            cachePreviewKey(dev.id),
            JSON.stringify({ url: dataUrl })
          );
        } catch {
          // ignore quota overflow
        }
      }
    } catch {
      // Sidecar offline or host locked without wallpaper fallback; keep cache or SVG
    } finally {
      setPreviewLoading(false);
    }
  }

  useEffect(() => {
    if (currentDevice && !currentDevice.is_self) {
      loadDevicePreview(currentDevice, false);
    }
  }, [currentDevice?.id, currentDevice?.online]);

  function parseSelectedDims(): [number, number] {
    if (resOption === "match") return [0, 0];
    const [w, h] = resOption.split("x").map(Number);
    return [w || 2560, h || 1600];
  }

  async function launchDesktop(dev: PeerDevice) {
    if (dev.is_self) {
      showToast("当前为本机，请从左侧选择其他远端设备进行连接");
      return;
    }
    if (!dev.online) {
      showToast(`${dev.name} 当前离线`);
      return;
    }
    if (connecting) return;
    receivedErrorStageRef.current = false;
    setConnecting(true);
    setProbeVisible(true);
    setConnectProbe({
      session_seq: 0,
      stage: 1,
      status: "running",
      percent: 12,
      elapsed_ms: 0,
      host_name: dev.name,
      local_name: wsConfig.device_name || "本机",
      link_mode: "probing",
      rtt_ms: dev.rtt_ms,
      protocol_line: "正在探测可用网络路径...",
      steps: [
        { idx: 1, label: "网络探测", state: "active", ms: null, meta: "探测中" },
        { idx: 2, label: "设备鉴权", state: "pending", ms: null, meta: "" },
        { idx: 3, label: "显示配置", state: "pending", ms: null, meta: "" },
        { idx: 4, label: "硬件解码", state: "pending", ms: null, meta: "" },
      ],
    });
    setTerminalPopover(false);
    const [rw, rh] = parseSelectedDims();
    const usePreset: QualityPreset = preset;
    const useFps = usePreset === "smooth_low_bandwidth" ? 60 : 120;
    const useBitrate = bitrateOption;

    const cfg: StreamConfig = {
      host_name: dev.name,
      host_ip: dev.ip,
      host_os: dev.os,
      media_port: dev.media_port,
      width: rw,
      height: rh,
      fps: useFps,
      bitrate_kbps: useBitrate,
      preset: usePreset,
      mouse_mode: mouseMode,
      keymap_mode: keymapMode,
      virtual_display: virtualDisplay,
      privacy_screen: privacyScreen,
      preferred_route: dev.preferred_route ?? "auto",
    };

    try {
      const mode = await invoke<string>("open_stream_window", { config: cfg });
      if (mode === "live_stream") {
        if (dpiOption > 0 && dev.os === "windows") {
          invoke("set_host_display_scale", {
            ip: dev.ip,
            sidecarPort: dev.sidecar_port,
            percent: dpiOption,
          }).catch(() => {});
        }
        const modeLabel = dev.link_mode === "relay" ? "加密中继" : "直连";
        showToast(`已连接 ${dev.name} · ${useFps}Hz (${modeLabel})`);
      }
    } catch (e) {
      const err = String(e);
      if (err.includes("NOT_PAIRED")) {
        setProbeVisible(false);
        try {
          const myPairSeq = ++pairSeqRef.current;
          const pin = await invoke<string>("generate_pair_pin");
          if (myPairSeq !== pairSeqRef.current) return;
          const webUrl = `https://${dev.ip}:${dev.media_port + 1}/pin`;
          setPairModal({
            dev,
            pin,
            webUrl,
            status: "等待被控端完成配对...",
          });
          invoke<string>("pair_host", {
            ip: dev.ip,
            mediaPort: dev.media_port,
            pin,
          })
            .then(async () => {
              if (myPairSeq !== pairSeqRef.current) return;
              setPairModal(null);
              showToast("配对成功，正在进入桌面...");
              setConnecting(false);
              await launchDesktop(dev);
            })
            .catch((pe) => {
              if (myPairSeq !== pairSeqRef.current) return;
              setPairModal((cur) =>
                cur ? { ...cur, status: `配对失败：${String(pe)}` } : null
              );
            });
        } catch (pinErr) {
          showToast(`生成配对码失败: ${String(pinErr)}`);
        }
      } else {
        if (!receivedErrorStageRef.current) {
          setConnectProbe((prev) => ({
            session_seq: prev?.session_seq ?? 0,
            stage: prev?.stage ?? 1,
            status: "error",
            percent: prev?.percent ?? 20,
            elapsed_ms: prev?.elapsed_ms ?? 0,
            host_name: dev.name,
            local_name: wsConfig.device_name || "本机",
            link_mode: prev?.link_mode ?? "probing",
            rtt_ms: dev.rtt_ms,
            protocol_line: err,
            steps: prev?.steps ?? [
              { idx: 1, label: "网络探测", state: "error", ms: null, meta: "失败" },
              { idx: 2, label: "设备鉴权", state: "pending", ms: null, meta: "" },
              { idx: 3, label: "显示配置", state: "pending", ms: null, meta: "" },
              { idx: 4, label: "硬件解码", state: "pending", ms: null, meta: "" },
            ],
          }));
          setProbeVisible(true);
        }
      }
    } finally {
      setConnecting(false);
    }
  }

  function cycleTheme() {
    const order: ThemeMode[] = ["system", "light", "dark"];
    const next = order[(order.indexOf(themeMode) + 1) % order.length];
    onChangeTheme(next);
    const labels: Record<ThemeMode, string> = {
      system: "主题：跟随系统",
      light: "主题：浅色",
      dark: "主题：深色",
    };
    showToast(labels[next]);
  }

  // ---- File Transfer Actions ----
  async function loadRemoteDir(path?: string, targetDev?: PeerDevice) {
    const dev = targetDev ?? currentDevice;
    if (!dev || dev.is_self) return;
    setFilesLoading(true);
    try {
      const res = await invoke<RemoteDirListing>("list_remote_files", {
        ip: dev.ip,
        sidecarPort: dev.sidecar_port,
        path: path ?? "::desktop",
      });
      setDirListing(res);
    } catch (e) {
      showToast(`读取远端目录失败: ${String(e)}`);
    } finally {
      setFilesLoading(false);
    }
  }

  async function uploadBrowserFiles(fileList: FileList | null) {
    if (!fileList || fileList.length === 0 || !currentDevice) return;
    const targetDir = dirListing?.current_dir || "::desktop";
    for (const file of Array.from(fileList)) {
      if (file.size > 100 * 1024 * 1024) {
        showToast(`${file.name} 超过 100MB 浏览器缓冲限制`);
        continue;
      }
      try {
        showToast(`正在上传 ${file.name}...`);
        const buf = new Uint8Array(await file.arrayBuffer());
        await invoke("upload_file_bytes", {
          ip: currentDevice.ip,
          sidecarPort: currentDevice.sidecar_port,
          remoteDir: targetDir,
          filename: file.name,
          bytes: Array.from(buf),
        });
        showToast(`已上传至远端: ${file.name}`);
      } catch (e) {
        showToast(`上传失败: ${String(e)}`);
      }
    }
    loadRemoteDir(targetDir);
  }

  async function handleDownloadFile(remotePath: string) {
    if (!currentDevice) return;
    try {
      showToast("正在拉取文件...");
      const saved = await invoke<string>("download_remote_file", {
        ip: currentDevice.ip,
        sidecarPort: currentDevice.sidecar_port,
        remotePath,
      });
      showToast(`已保存到 ${saved}`);
    } catch (e) {
      showToast(`下载失败: ${String(e)}`);
    }
  }

  // ---- Clipboard History Actions ----
  async function loadClipboardDrawer() {
    try {
      const res = await invoke<{ paused: boolean; items: ClipHistoryItem[] }>(
        "get_clipboard_history"
      );
      setClipPaused(res.paused);
      setClipItems(res.items);
    } catch (e) {
      showToast(`读取剪贴板历史失败: ${String(e)}`);
    }
  }

  async function toggleClipPaused() {
    const next = !clipPaused;
    setClipPaused(next);
    await invoke("set_clipboard_paused", { paused: next });
    showToast(next ? "已暂停跨机剪贴板同步" : "已恢复跨机剪贴板同步");
  }

  async function resendClipItem(sha256: string) {
    const targetDev =
      currentDevice && !currentDevice.is_self
        ? currentDevice
        : devices.find((d) => !d.is_self && d.online);
    if (!targetDev) {
      showToast("请先选择一台在线远端设备后再推送剪贴板");
      return;
    }
    try {
      await invoke("push_clipboard_item", {
        ip: targetDev.ip,
        sidecarPort: targetDev.sidecar_port,
        sha256,
      });
      showToast(`已重新推送到 ${targetDev.name} 剪贴板`);
    } catch (e) {
      showToast(`推送失败: ${String(e)}`);
    }
  }

  // ---- Port Forward Actions ----
  async function loadPortForwards() {
    try {
      const list = await invoke<PortForwardInfo[]>("list_port_forwards");
      setForwards(list);
    } catch {
      // ignore
    }
  }

  async function handleStartForward(remoteP?: number, localP?: number) {
    if (!currentDevice || pfStarting) return;
    const rPort = remoteP ?? Number(pfRemotePort);
    const lPort = localP ?? Number(pfLocalPort);
    if (!rPort || !lPort) {
      showToast("请输入有效的端口号 (1-65535)");
      return;
    }
    setPfStarting(true);
    try {
      await invoke("start_port_forward", {
        ip: currentDevice.ip,
        remotePort: rPort,
        localPort: lPort,
      });
      showToast(`已映射 127.0.0.1:${lPort} → 远端:${rPort}`);
      loadPortForwards();
    } catch (e) {
      showToast(String(e));
    } finally {
      setPfStarting(false);
    }
  }

  async function handleStopForward(localPort: number) {
    await invoke("stop_port_forward", { localPort });
    loadPortForwards();
    showToast(`已关闭本地端口 ${localPort}`);
  }

  async function openTerminalShell(shell: "powershell" | "wsl2" | "ssh") {
    if (!currentDevice) return;
    setTerminalPopover(false);
    try {
      await invoke("open_remote_terminal", {
        ip: currentDevice.ip,
        hostOs: currentDevice.os,
        shell,
      });
      showToast(`已在 Terminal 打开 ${currentDevice.name}`);
    } catch (e) {
      showToast(String(e));
    }
  }

  const sortedDevices = [...devices].sort(
    (a, b) => Number(a.is_self) - Number(b.is_self) || Number(b.online) - Number(a.online)
  );

  function resolveRemoteTarget(): PeerDevice | null {
    if (currentDevice && !currentDevice.is_self) return currentDevice;
    const peer =
      devices.find((d) => !d.is_self && d.online) ??
      devices.find((d) => !d.is_self) ??
      null;
    if (peer) {
      setSelectedId(peer.id);
      setNavSection("device");
    }
    return peer;
  }

  async function copyPairLinkFromSelf() {
    try {
      const uri = wsQrUri || (await invoke<string>("get_workspace_qr"));
      if (!uri) {
        showToast("请先生成或配置工作区密钥");
        setDrawer("workspace");
        refreshLocalHostStatus();
        return;
      }
      await navigator.clipboard.writeText(uri);
      showToast("已复制端到端配对链接");
    } catch (e) {
      showToast(`复制失败: ${String(e)}`);
    }
  }

  const activePreview = currentDevice ? previewMap[currentDevice.id] : undefined;

  return (
    <div
      className="fd-shell"
      onClick={() => {
        setTerminalPopover(false);
        setRoutePopoverOpen(false);
      }}
    >
      {/* Left Sidebar */}
      <aside className="fd-sidebar">
        <div className="fd-drag-spacer" data-tauri-drag-region />
        <div className="fd-sidebar-scroll">
          <div>
            <button
              className="fd-group-header"
              onClick={() => setMyDevOpen((v) => !v)}
            >
              <span className="fd-group-left">
                <Monitor size={14} strokeWidth={1.7} />
                <span>我的设备</span>
              </span>
              <span className={`fd-chevron ${myDevOpen ? "" : "collapsed"}`}>
                <ChevronUp size={13.5} />
              </span>
            </button>

            <div className={`fd-collapse ${myDevOpen ? "" : "closed"}`}>
              <div className="fd-collapse-inner">
                <div className="fd-nav-items">
                  {sortedDevices.map((dev) => (
                    <button
                      key={dev.id}
                      className={`fd-nav-row ${
                        navSection === "device" && selectedId === dev.id
                          ? "active"
                          : ""
                      }`}
                      onClick={() => {
                        setSelectedId(dev.id);
                        setNavSection("device");
                        setRoutePopoverOpen(false);
                        setTerminalPopover(false);
                        setDirListing(null);
                        if (dev.is_self && (drawer === "files" || drawer === "ports")) {
                          setDrawer(null);
                        }
                        if (!connecting) {
                          setProbeVisible(false);
                        }
                      }}
                    >
                      <span
                        className={`fd-status-dot ${
                          dev.online ? "online" : "offline"
                        }`}
                      />
                      <span
                        className={`fd-os-badge ${
                          dev.os === "macos" ? "mac" : ""
                        }`}
                      >
                        {dev.os === "macos" ? (
                          <Laptop size={11} />
                        ) : (
                          <WindowsFourPaneIcon />
                        )}
                      </span>
                      <span className="fd-device-label">{dev.name}</span>
                      <span
                        className={`fd-rtt-chip ${
                          dev.is_self
                            ? "self"
                            : dev.link_mode === "relay"
                            ? "relay"
                            : ""
                        }`}
                      >
                        {linkLabel(dev)}
                      </span>
                    </button>
                  ))}

                  <button
                    className={`fd-nav-row ${
                      navSection === "all" ? "active" : ""
                    }`}
                    onClick={() => setNavSection("all")}
                  >
                    <span className="fd-icon-slot">
                      <Grid size={14} />
                    </span>
                    <span className="fd-device-label">全部设备</span>
                    <span className="fd-rtt-chip">{devices.length}</span>
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div>
            <button
              className="fd-group-header"
              onClick={() => setQuickOpen((v) => !v)}
            >
              <span className="fd-group-left">
                <SlidersHorizontal size={14} strokeWidth={1.7} />
                <span>常用工具</span>
              </span>
              <span className={`fd-chevron ${quickOpen ? "" : "collapsed"}`}>
                <ChevronUp size={13.5} />
              </span>
            </button>

            <div className={`fd-collapse ${quickOpen ? "" : "closed"}`}>
              <div className="fd-collapse-inner">
                <div className="fd-nav-items">
                  <button
                    className={`fd-nav-row ${drawer === "files" ? "active" : ""}`}
                    onClick={() => {
                      const target = resolveRemoteTarget();
                      if (!target) {
                        showToast("暂未发现可连接的远端主机");
                        return;
                      }
                      setTerminalPopover(false);
                      setDrawer("files");
                      loadRemoteDir("::desktop", target);
                    }}
                  >
                    <span className="fd-icon-slot">
                      <FolderUp size={13.5} />
                    </span>
                    <span className="fd-device-label">文件快传</span>
                  </button>
                  <button
                    className={`fd-nav-row ${drawer === "clipboard" ? "active" : ""}`}
                    onClick={() => {
                      setTerminalPopover(false);
                      setDrawer("clipboard");
                      loadClipboardDrawer();
                    }}
                  >
                    <span className="fd-icon-slot">
                      <ClipboardList size={13.5} />
                    </span>
                    <span className="fd-device-label">剪贴板同步</span>
                    {clipPaused && <span className="fd-rtt-chip">已暂停</span>}
                  </button>
                  <button
                    className={`fd-nav-row ${drawer === "ports" ? "active" : ""}`}
                    onClick={() => {
                      const target = resolveRemoteTarget();
                      if (!target) {
                        showToast("暂未发现可连接的远端主机");
                        return;
                      }
                      setTerminalPopover(false);
                      setDrawer("ports");
                      loadPortForwards();
                    }}
                  >
                    <span className="fd-icon-slot">
                      <Network size={13.5} />
                    </span>
                    <span className="fd-device-label">端口映射</span>
                    {forwards.length > 0 && (
                      <span className="fd-rtt-chip">{forwards.length}</span>
                    )}
                  </button>
                  <button
                    className={`fd-nav-row ${drawer === "workspace" ? "active" : ""}`}
                    onClick={() => {
                      setTerminalPopover(false);
                      setDrawer("workspace");
                      refreshLocalHostStatus();
                      if (wsConfig.passphrase) renderWorkspaceQr();
                    }}
                  >
                    <span className="fd-icon-slot">
                      <QrCode size={13.5} />
                    </span>
                    <span className="fd-device-label">添加 / 配对设备</span>
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>

        {/* Workspace & Direct-First P2P Footer */}
        <div
          className="fd-sidebar-footer"
          title="工作区密钥、被控权限与中继设置"
          onClick={() => {
            setDrawer((cur) => (cur === "workspace" ? null : "workspace"));
            refreshLocalHostStatus();
            if (wsConfig.passphrase) renderWorkspaceQr();
          }}
          style={{ cursor: "pointer" }}
        >
          <span style={{ display: "flex", alignItems: "center", gap: 7 }}>
            <span
              className={`fd-relay-dot ${
                wsConfig.passphrase || networkStatus.active ? "" : "down"
              }`}
            />
            <span>
              {wsConfig.direct_only
                ? "仅点对点直连"
                : wsConfig.relay_url.trim()
                ? "P2P + 自建中继"
                : "P2P 直连"}
            </span>
          </span>
          <span className="fd-mono" style={{ color: "var(--text-3)" }}>
            {wsConfig.host_mode_enabled ? "允许连入" : "仅主控"}
          </span>
        </div>
      </aside>

      {/* Right Main Pane */}
      <main className="fd-main">
        <header className="fd-header" data-tauri-drag-region>
          <div className="fd-header-left">
            {navSection === "device" && currentDevice ? (
              <>
                <span
                  className={`fd-online-pill ${
                    currentDevice.online ? "" : "offline"
                  }`}
                >
                  <span
                    className={`fd-status-dot ${
                      currentDevice.online ? "online" : "offline"
                    }`}
                  />
                  {currentDevice.is_self
                    ? "当前本机"
                    : currentDevice.online
                    ? "在线"
                    : "离线"}
                </span>
                <span className="fd-header-title">{currentDevice.name}</span>
                {currentDevice.online && !currentDevice.is_self && (() => {
                  const lockedKind =
                    currentDevice.preferred_route &&
                    currentDevice.preferred_route !== "auto"
                      ? currentDevice.preferred_route
                      : null;
                  const lockedCand = lockedKind
                    ? (currentDevice.routes || []).find((r) => r.kind === lockedKind)
                    : undefined;
                  const lockedUnavailable = Boolean(lockedKind && lockedCand && !lockedCand.available);
                  const isRelayPill =
                    lockedUnavailable ||
                    (lockedCand ? lockedCand.link_mode === "relay" : currentDevice.link_mode === "relay");
                  return (
                  <div
                    className="fd-route-picker-anchor"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <button
                      className={`fd-route-pill ${
                        isRelayPill ? "relay" : ""
                      } ${routePopoverOpen ? "open" : ""}`}
                      title="点击选择或测试连接链路（连接前/连接中均可切换）"
                      onClick={() => {
                        const opening = !routePopoverOpen;
                        setRoutePopoverOpen(opening);
                        if (opening && !probingRoutes) {
                          probeAllPeerRoutes(currentDevice, true);
                        }
                      }}
                    >
                      <span
                        className={`fd-route-dot ${
                          lockedUnavailable
                            ? "off"
                            : isRelayPill
                            ? "relay"
                            : "direct"
                        }`}
                      />
                      <span>
                        {lockedKind
                          ? lockedUnavailable
                            ? `锁定 · ${routeKindShortName(lockedKind)}（不可用）`
                            : `锁定 · ${routeKindShortName(lockedKind)}${
                                lockedCand?.rtt_ms != null
                                  ? ` ${lockedCand.rtt_ms}ms`
                                  : currentDevice.rtt_ms != null
                                  ? ` ${currentDevice.rtt_ms}ms`
                                  : ""
                              }`
                          : `自动 · ${linkLabel(currentDevice)}`}
                      </span>
                      <ChevronDown size={11.5} strokeWidth={2} />
                    </button>

                    {routePopoverOpen && (
                      <div className="fd-route-popover">
                        <div className="fd-route-pop-head">
                          <span>连接链路策略</span>
                          <button
                            className="fd-route-reprobe-btn"
                            disabled={probingRoutes}
                            onClick={() => probeAllPeerRoutes(currentDevice, false)}
                          >
                            <RefreshCw
                              size={11}
                              className={probingRoutes ? "fd-spin" : ""}
                            />
                            <span>{probingRoutes ? "测速中" : "全部测速"}</span>
                          </button>
                        </div>

                        <button
                          className={`fd-route-row ${
                            !currentDevice.preferred_route ||
                            currentDevice.preferred_route === "auto"
                              ? "selected"
                              : ""
                          }`}
                          onClick={() => selectPeerRoute(currentDevice, "auto")}
                        >
                          <div className="fd-route-row-left">
                            <span className="fd-route-dot auto" />
                            <div className="fd-route-row-copy">
                              <span className="fd-route-row-title">
                                自动优选（推荐）
                              </span>
                              <span className="fd-route-row-sub">
                                按实测延迟自动选路 · 当前命中 {linkLabel(currentDevice)}
                              </span>
                            </div>
                          </div>
                          {(!currentDevice.preferred_route ||
                            currentDevice.preferred_route === "auto") && (
                            <Check size={13.5} className="fd-route-check" />
                          )}
                        </button>

                        <div className="fd-route-divider" />

                        {(currentDevice.routes || []).map((r) => {
                          const isLocked = currentDevice.preferred_route === r.kind;
                          return (
                            <button
                              key={r.id}
                              className={`fd-route-row ${isLocked ? "selected" : ""} ${
                                !r.available ? "disabled" : ""
                              }`}
                              disabled={!r.available}
                              onClick={() => selectPeerRoute(currentDevice, r.kind)}
                            >
                              <div className="fd-route-row-left">
                                <span
                                  className={`fd-route-dot ${
                                    !r.available
                                      ? "off"
                                      : r.link_mode === "relay"
                                      ? "relay"
                                      : "direct"
                                  }`}
                                />
                                <div className="fd-route-row-copy">
                                  <span className="fd-route-row-title">{r.label}</span>
                                  <span className="fd-route-row-sub">{r.detail}</span>
                                </div>
                              </div>
                              <div className="fd-route-row-right">
                                <span className="fd-route-rtt fd-mono">
                                  {!r.available
                                    ? "不可用"
                                    : r.rtt_ms != null
                                    ? `${r.rtt_ms} ms`
                                    : "就绪"}
                                </span>
                                {isLocked && (
                                  <Check size={13.5} className="fd-route-check" />
                                )}
                              </div>
                            </button>
                          );
                        })}
                      </div>
                    )}
                  </div>
                  );
                })()}
                {telemetry?.active && telemetry.host_name === currentDevice.name && (
                  <span className="fd-link-badge">
                    串流中 · {telemetry.measured_fps.toFixed(0)} fps
                  </span>
                )}
              </>
            ) : (
              <span className="fd-header-title">全部设备</span>
            )}
          </div>

          {/* FastDesk Header: Workspace / Theme / Refresh / Settings */}
          <div className="fd-header-actions">
            <button
              className={`fd-circle-btn ${
                drawer === "workspace" ? "active" : ""
              }`}
              title="工作区与设备配对设置"
              onClick={() => {
                setDrawer((cur) => (cur === "workspace" ? null : "workspace"));
                refreshLocalHostStatus();
                if (wsConfig.passphrase) renderWorkspaceQr();
              }}
            >
              <ShieldCheck size={14.5} strokeWidth={1.7} />
            </button>

            <button
              className="fd-circle-btn"
              title={`切换外观（当前：${
                themeMode === "system"
                  ? "跟随系统"
                  : themeMode === "light"
                  ? "浅色"
                  : "深色"
              }）`}
              onClick={cycleTheme}
            >
              {themeMode === "system" ? (
                <SunMoon size={15} strokeWidth={1.7} />
              ) : resolvedTheme === "dark" ? (
                <Moon size={14.5} strokeWidth={1.7} />
              ) : (
                <Sun size={15} strokeWidth={1.7} />
              )}
            </button>

            <button
              className="fd-circle-btn"
              title="刷新节点状态与桌面预览"
              onClick={async () => {
                await refreshDevices();
                if (currentDevice && currentDevice.online && !currentDevice.is_self) {
                  await loadDevicePreview(currentDevice, true);
                }
                showToast("已更新设备链路与封面");
              }}
            >
              <RefreshCw
                size={14}
                strokeWidth={1.7}
                className={refreshingNodes || previewLoading ? "fd-spin" : ""}
              />
            </button>

            <button
              className={`fd-circle-btn fd-update-btn ${
                drawer === "update" ? "active" : ""
              }`}
              title={
                updateInfo?.update_available
                  ? `发现新版本 v${updateInfo.latest_version} · 点击一键更新`
                  : `检查软件更新（当前 v${appVer?.version || "0.2.5"}）`
              }
              onClick={() => {
                const opening = drawer !== "update";
                setDrawer(opening ? "update" : null);
                if (opening && !updateInstalling) {
                  checkAppUpdate(false);
                }
              }}
            >
              <ArrowUpCircle size={14.5} strokeWidth={1.7} />
              {updateInfo?.update_available && <span className="fd-update-dot" />}
            </button>

            <button
              className={`fd-circle-btn ${
                drawer === "settings" ? "active" : ""
              }`}
              title="默认串流与连接偏好"
              onClick={() =>
                setDrawer((cur) => (cur === "settings" ? null : "settings"))
              }
            >
              <SlidersHorizontal size={14.5} strokeWidth={1.7} />
            </button>
          </div>
        </header>

        <div className="fd-content">
          {navSection === "device" && currentDevice ? (
            <div className="fd-stage" key={currentDevice.id}>
              {currentDevice.is_self ? (
                <>
                  {/* Non-clickable Local Self Hero Card */}
                  <section className="fd-hero-card">
                    <div className="fd-self-hero">
                      <div className="fd-self-toprow">
                        <div className="fd-self-id-group">
                          <span className="fd-self-badge">
                            当前本机
                          </span>
                          <span className="fd-mono fd-self-ip">
                            {currentDevice.ip}
                          </span>
                        </div>
                        <div className="fd-self-host-toggle">
                          <span>允许其他设备连入本机</span>
                          <button
                            className={`fd-switch ${
                              wsConfig.host_mode_enabled ? "on" : ""
                            }`}
                            onClick={() =>
                              saveWorkspace({
                                ...wsConfig,
                                host_mode_enabled: !wsConfig.host_mode_enabled,
                              })
                            }
                          />
                        </div>
                      </div>

                      <div className="fd-self-copy">
                        <strong style={{ fontSize: 16 }}>
                          {currentDevice.name}
                        </strong>
                        <span style={{ fontSize: 12.5, color: "var(--text-2)" }}>
                          从左侧列表选择另一台电脑发起远控，或用手机 / 其他电脑扫码连接当前设备。
                        </span>
                      </div>

                      <div className="fd-chip-row">
                        <span
                          className={`fd-status-chip ${
                            hostStatus?.sidecar_ready ? "ok" : ""
                          }`}
                        >
                          Sidecar {hostStatus?.sidecar_ready ? "运行中" : "待启动"}
                        </span>
                        <span
                          className={`fd-status-chip ${
                            hostStatus?.media_ready ? "ok" : ""
                          }`}
                        >
                          {hostStatus?.media_ready
                            ? `${hostStatus.media_engine} 就绪 :${hostStatus.media_port}`
                            : hostStatus?.os === "macos"
                            ? "需启动 Sunshine 画面端"
                            : "未检测到 Apollo 画面端"}
                        </span>
                        <span className="fd-status-chip ok">
                          {wsConfig.direct_only
                            ? "仅点对点直连"
                            : wsConfig.relay_url.trim()
                            ? "P2P + 自建中继"
                            : "P2P 直连"}
                        </span>
                      </div>

                      <div className="fd-self-actions">
                        <button
                          className="fd-btn-primary"
                          onClick={() => {
                            setDrawer("workspace");
                            refreshLocalHostStatus();
                            if (wsConfig.passphrase) renderWorkspaceQr();
                          }}
                        >
                          <QrCode size={14} />
                          <span>扫码配对新设备</span>
                        </button>
                        <button
                          className="fd-btn-sm"
                          onClick={() => copyPairLinkFromSelf()}
                        >
                          <Copy size={13.5} />
                          <span>复制配对链接</span>
                        </button>
                      </div>
                    </div>

                    <div
                      className="fd-action-strip"
                      onClick={(e) => e.stopPropagation()}
                    >
                      <button
                        className={`fd-action-btn ${
                          drawer === "clipboard" ? "active" : ""
                        }`}
                        onClick={() => {
                          setTerminalPopover(false);
                          setDrawer("clipboard");
                          loadClipboardDrawer();
                        }}
                      >
                        <ClipboardList size={14.5} strokeWidth={1.7} />
                        <span>剪贴板历史</span>
                      </button>

                      <button
                        className={`fd-action-btn ${
                          drawer === "workspace" ? "active" : ""
                        }`}
                        onClick={() => {
                          setTerminalPopover(false);
                          setDrawer("workspace");
                          refreshLocalHostStatus();
                          if (wsConfig.passphrase) renderWorkspaceQr();
                        }}
                      >
                        <ShieldCheck size={14.5} strokeWidth={1.7} />
                        <span>私密工作区</span>
                      </button>

                      <button
                        className={`fd-action-btn ${
                          drawer === "settings" ? "active" : ""
                        }`}
                        onClick={() => {
                          setTerminalPopover(false);
                          setDrawer("settings");
                        }}
                      >
                        <SlidersHorizontal size={14.5} strokeWidth={1.7} />
                        <span>默认串流偏好</span>
                      </button>

                      <button
                        className={`fd-action-btn ${
                          drawer === "update" ? "active" : ""
                        }`}
                        onClick={() => {
                          setTerminalPopover(false);
                          setDrawer("update");
                          if (!updateInstalling) checkAppUpdate(false);
                        }}
                      >
                        <ArrowUpCircle size={14.5} strokeWidth={1.7} />
                        <span>检查更新</span>
                      </button>
                    </div>
                  </section>

                  {/* Local Self Host Readiness Cards */}
                  <section>
                    <div className="fd-section-head">
                      <div className="fd-section-title">本机被控就绪检查</div>
                      <span style={{ fontSize: 12, color: "var(--text-3)" }}>
                        {currentDevice.codec_summary}
                      </span>
                    </div>
                    <div className="fd-quick-grid">
                      <button
                        className="fd-quick-item"
                        onClick={async () => {
                          await Promise.all([
                            refreshDevices(),
                            refreshLocalHostStatus(),
                          ]);
                          showToast("已刷新节点与本机状态");
                        }}
                      >
                        <strong style={{ fontSize: 13 }}>本机网络与发现</strong>
                        <span style={{ fontSize: 12, color: "var(--text-2)" }}>
                          {currentDevice.ip} ·{" "}
                          {wsConfig.enable_lan_mdns ? "mDNS 开启" : "mDNS 关闭"} ·
                          点击刷新
                        </span>
                      </button>

                      <div
                        className="fd-quick-item"
                        onClick={() => {
                          setDrawer("workspace");
                          refreshLocalHostStatus();
                        }}
                      >
                        <strong style={{ fontSize: 13 }}>权限与画面服务</strong>
                        {hostStatus?.os === "macos" ? (
                          <div
                            className="fd-self-perm-row"
                            onClick={(e) => e.stopPropagation()}
                          >
                            <button
                              className="fd-btn-sm"
                              onClick={() =>
                                invoke("open_system_permission", {
                                  kind: "screen",
                                }).catch(() => {})
                              }
                            >
                              屏幕录制
                            </button>
                            <button
                              className="fd-btn-sm"
                              onClick={() =>
                                invoke("open_system_permission", {
                                  kind: "accessibility",
                                }).catch(() => {})
                              }
                            >
                              辅助功能
                            </button>
                          </div>
                        ) : (
                          <span style={{ fontSize: 12, color: "var(--text-2)" }}>
                            {hostStatus?.media_ready
                              ? `${hostStatus.media_engine} 运行中`
                              : "前往工作区配置服务"}
                          </span>
                        )}
                      </div>

                      <button
                        className="fd-quick-item"
                        onClick={() => {
                          setDrawer("workspace");
                          refreshLocalHostStatus();
                          if (wsConfig.passphrase) renderWorkspaceQr();
                        }}
                      >
                        <strong style={{ fontSize: 13 }}>私密工作区隔离</strong>
                        <span style={{ fontSize: 12, color: "var(--text-2)" }}>
                          {keyStrength
                            ? `${keyStrength.entropy_bits}-bit 密钥`
                            : "本地 125-bit 密钥"}{" "}
                          ·{" "}
                          {wsConfig.strict_peer_allowlist
                            ? "白名单严格校验"
                            : "同组自动互认"}
                        </span>
                      </button>
                    </div>
                  </section>
                </>
              ) : (
                <>
                  {/* Real Live Screenshot / Wallpaper Hero Card + Scheme C Apple Frosted Blueprint */}
                  <section className="fd-hero-card">
                    <div
                      className={`fd-hero-banner ${
                        connecting || probeVisible ? "probing" : ""
                      }`}
                      onClick={() => {
                        if (currentDevice.online) {
                          launchDesktop(currentDevice);
                        }
                      }}
                    >
                      {activePreview ? (
                        <img
                          src={activePreview.url}
                          alt={currentDevice.name}
                          className={`fd-hero-photo ${
                            currentDevice.online ? "" : "dimmed"
                          }`}
                        />
                      ) : (
                        <HeroFallbackBackdrop />
                      )}
                      <div className="fd-hero-vignette" />

                      <div
                        className={`fd-hero-topmeta ${
                          connecting || probeVisible ? "hidden-meta" : ""
                        }`}
                      >
                        <span className="fd-preview-tag">
                          {!currentDevice.online
                            ? "离线缓存"
                            : activePreview?.source === "live"
                            ? "实时桌面"
                            : activePreview?.source === "wallpaper"
                            ? "系统壁纸"
                            : `${currentDevice.ip}:${currentDevice.media_port}`}
                        </span>
                        {currentDevice.online && (
                          <button
                            className="fd-preview-refresh"
                            title="立即刷新远端预览图"
                            onClick={(e) => {
                              e.stopPropagation();
                              loadDevicePreview(currentDevice, true);
                            }}
                          >
                            <RefreshCw
                              size={13}
                              className={previewLoading ? "fd-spin" : ""}
                            />
                          </button>
                        )}
                      </div>

                      <div
                        className={`fd-enter-cta ${
                          connecting || probeVisible ? "cta-hidden" : ""
                        }`}
                      >
                        <span>
                          {!currentDevice.online
                            ? "设备离线"
                            : !currentDevice.apollo_ready
                            ? "未启桌面推流 · 查看指引"
                            : "进入桌面"}
                        </span>
                        {currentDevice.online && (
                          <span className="fd-enter-arrow">
                            <ArrowRight size={19} strokeWidth={1.6} />
                          </span>
                        )}
                      </div>

                      {/* Scheme C: Full-Canvas Apple Frosted Blueprint Topology (Always-mounted smooth crossfade) */}
                      <div
                        className={`fd-canvas-c ${
                          (connecting || probeVisible) &&
                          connectProbe &&
                          (!connectProbe.host_name || connectProbe.host_name === currentDevice.name)
                            ? "open"
                            : ""
                        }`}
                        onClick={(e) => e.stopPropagation()}
                      >
                        <div className="fd-c-header">
                          <div className="fd-c-title-group">
                            <span
                              className={`fd-c-live-dot ${
                                connectProbe?.status === "done"
                                  ? "done"
                                  : connectProbe?.status === "error"
                                  ? "err"
                                  : ""
                              }`}
                            />
                            <span className="fd-c-title">
                              {connectProbe?.status === "error"
                                ? `无法接入 ${connectProbe?.host_name || currentDevice.name}`
                                : `正在接入 ${connectProbe?.host_name || currentDevice.name}`}
                            </span>
                          </div>
                          <span className="fd-c-route-summary fd-mono">
                            {!connectProbe || connectProbe.link_mode === "probing"
                              ? "正在探测路由"
                              : connectProbe.link_mode === "lan"
                              ? `局域网直连${
                                  connectProbe.rtt_ms != null ? ` · ${connectProbe.rtt_ms} ms` : ""
                                }`
                              : connectProbe.link_mode === "campus"
                              ? `校园网直连${
                                  connectProbe.rtt_ms != null ? ` · ${connectProbe.rtt_ms} ms` : ""
                                }`
                              : connectProbe.link_mode === "relay"
                              ? `加密中继${
                                  connectProbe.rtt_ms != null ? ` · ${connectProbe.rtt_ms} ms` : ""
                                }`
                              : `P2P 直连${
                                  connectProbe.rtt_ms != null ? ` · ${connectProbe.rtt_ms} ms` : ""
                                }`}
                          </span>
                        </div>

                        {connectProbe?.status === "error" ? (
                          <div className="fd-c-error-box">
                            <p className="fd-c-error-text">
                              {connectProbe.protocol_line || "连接远端桌面失败"}
                            </p>
                            <div className="fd-c-error-actions">
                              <button
                                className="fd-btn-sm primary"
                                onClick={() => launchDesktop(currentDevice)}
                              >
                                重试连接
                              </button>
                              <button
                                className="fd-btn-sm"
                                onClick={() => {
                                  setProbeVisible(false);
                                  setDrawer("files");
                                  loadRemoteDir("::desktop");
                                }}
                              >
                                <FolderUp size={12.5} />
                                <span>使用文件快传</span>
                              </button>
                              <button
                                className="fd-btn-sm"
                                onClick={() => setProbeVisible(false)}
                              >
                                关闭
                              </button>
                            </div>
                          </div>
                        ) : (
                        <div className="fd-c-topo-stage">
                          <svg
                            viewBox="0 0 520 118"
                            className="fd-c-topo-svg"
                            aria-hidden="true"
                          >
                            {/* Left Local Endpoint Card */}
                            <rect
                              x="4"
                              y="38"
                              width="108"
                              height="42"
                              rx="8"
                              className="fd-c-node-rect"
                            />
                            <text x="58" y="56" textAnchor="middle" className="fd-c-node-title">
                              {(connectProbe?.local_name || wsConfig.device_name || "本机").slice(0, 13)}
                            </text>
                            <text x="58" y="70" textAnchor="middle" className="fd-c-node-sub">
                              本机控制端
                            </text>

                            {/* 4 Filleted Orthogonal Route Tracks */}
                            {[
                              { id: "lan", label: "局域网 mDNS", y: 15, match: ["lan"] },
                              { id: "campus", label: "校园网三层", y: 44, match: ["campus"] },
                              { id: "direct", label: "QUIC 直连", y: 74, match: ["direct", "p2p"] },
                              {
                                id: "tailscale",
                                label: "组网 / 中继",
                                y: 103,
                                match: ["tailscale", "relay"],
                              },
                            ].map((lane) => {
                              const mode = connectProbe?.link_mode || "probing";
                              const isProbing = mode === "probing";
                              const isWinner = !isProbing && lane.match.includes(mode);
                              const d = buildFilletedBusPath(59, lane.y);
                              const pillLabel =
                                isWinner && connectProbe?.rtt_ms != null
                                  ? `${lane.label} · ${connectProbe.rtt_ms} ms`
                                  : lane.label;
                              const pillW = isWinner && connectProbe?.rtt_ms != null ? 116 : 84;
                              return (
                                <g key={lane.id}>
                                  <path
                                    d={d}
                                    className={`fd-c-wire ${
                                      isProbing ? "probing" : isWinner ? "winner" : "muted"
                                    }`}
                                  />
                                  {isWinner && (
                                    <circle r="2.4" className="fd-c-signal-dot">
                                      <animateMotion
                                        dur="0.85s"
                                        repeatCount="indefinite"
                                        keyPoints="0;1"
                                        keyTimes="0;1"
                                        calcMode="spline"
                                        keySplines="0.22 1 0.36 1"
                                        path={d}
                                      />
                                    </circle>
                                  )}
                                  <rect
                                    x={260 - pillW / 2}
                                    y={lane.y - 8.5}
                                    width={pillW}
                                    height={17}
                                    rx="8.5"
                                    className={`fd-c-lane-pill ${
                                      isWinner ? "winner" : isProbing ? "probing" : "muted"
                                    }`}
                                  />
                                  <text
                                    x="260"
                                    y={lane.y + 3.2}
                                    textAnchor="middle"
                                    className={`fd-c-lane-txt ${
                                      isWinner ? "winner" : isProbing ? "" : "muted"
                                    }`}
                                  >
                                    {pillLabel}
                                  </text>
                                </g>
                              );
                            })}

                            {/* Right Remote Endpoint Card */}
                            <rect
                              x="408"
                              y="38"
                              width="108"
                              height="42"
                              rx="8"
                              className="fd-c-node-rect"
                            />
                            <text x="462" y="56" textAnchor="middle" className="fd-c-node-title">
                              {(connectProbe?.host_name || currentDevice.name).slice(0, 13)}
                            </text>
                            <text x="462" y="70" textAnchor="middle" className="fd-c-node-sub">
                              {currentDevice.os === "macos" ? "macOS 远端" : "Windows 远端"}
                            </text>
                          </svg>
                        </div>
                        )}

                        {/* Apple Segmented 4-Step Track */}
                        <div className="fd-c-step-well">
                          {(
                            connectProbe?.steps || [
                              { idx: 1, label: "网络探测", state: "active", ms: null, meta: "" },
                              { idx: 2, label: "设备鉴权", state: "pending", ms: null, meta: "" },
                              { idx: 3, label: "显示配置", state: "pending", ms: null, meta: "" },
                              { idx: 4, label: "硬件解码", state: "pending", ms: null, meta: "" },
                            ]
                          ).map((st) => (
                            <div
                              key={st.idx}
                              className={`fd-c-step-pill ${st.state}`}
                            >
                              <div className="fd-c-step-left">
                                {st.state === "done" ? (
                                  <span className="fd-c-check">✓</span>
                                ) : (
                                  <span className="fd-c-step-dot" />
                                )}
                                <span className="fd-c-step-name">{st.label}</span>
                              </div>
                              <span className="fd-c-step-ms fd-mono">
                                {st.ms != null
                                  ? `${st.ms} ms`
                                  : st.state === "active"
                                  ? st.meta || "..."
                                  : "--"}
                              </span>
                            </div>
                          ))}
                        </div>
                      </div>
                    </div>

                    {/* Morphing Bottom 44px Strip: Crossfades between 4 Tools and Scheme C Progress Dock */}
                    <div
                      className={`fd-action-strip ${
                        connecting || probeVisible ? "dock-active" : ""
                      }`}
                      onClick={(e) => e.stopPropagation()}
                    >
                      <div
                        className={`fd-dock-progress-line ${
                          connectProbe?.status === "error" ? "err" : ""
                        }`}
                        style={{
                          width: `${
                            connecting || probeVisible ? connectProbe?.percent ?? 12 : 0
                          }%`,
                        }}
                      />

                      <div className="fd-action-tools-layer">
                        <button
                          className={`fd-action-btn ${
                            drawer === "files" ? "active" : ""
                          }`}
                          onClick={() => {
                            setTerminalPopover(false);
                            setDrawer("files");
                            loadRemoteDir("::desktop");
                          }}
                        >
                          <FolderUp size={14.5} strokeWidth={1.7} />
                          <span>文件快传</span>
                        </button>

                        <button
                          className={`fd-action-btn ${
                            terminalPopover ? "active" : ""
                          }`}
                          onClick={() => {
                            if (currentDevice.os === "windows") {
                              setTerminalPopover((v) => !v);
                            } else {
                              openTerminalShell("ssh");
                            }
                          }}
                        >
                          <Terminal size={14.5} strokeWidth={1.7} />
                          <span>远程终端</span>
                        </button>

                        <button
                          className={`fd-action-btn ${
                            drawer === "clipboard" ? "active" : ""
                          }`}
                          onClick={() => {
                            setTerminalPopover(false);
                            setDrawer("clipboard");
                            loadClipboardDrawer();
                          }}
                        >
                          <ClipboardList size={14.5} strokeWidth={1.7} />
                          <span>剪贴板历史</span>
                        </button>

                        <button
                          className={`fd-action-btn ${
                            drawer === "ports" ? "active" : ""
                          }`}
                          onClick={() => {
                            setTerminalPopover(false);
                            setDrawer("ports");
                            loadPortForwards();
                          }}
                        >
                          <Network size={14.5} strokeWidth={1.7} />
                          <span>端口映射</span>
                        </button>
                      </div>

                      <div className="fd-dock-status-layer">
                        <span className="fd-dock-msg">
                          {connectProbe?.protocol_line || "正在建立远控连接..."}
                        </span>
                        <span className="fd-dock-metrics fd-mono">
                          {preset === "smooth_low_bandwidth" ? "60Hz" : "120Hz · 4:4:4"} ·{" "}
                          <strong>{connectProbe?.percent ?? 0}%</strong>
                          {connectProbe ? ` (${connectProbe.elapsed_ms} ms)` : ""}
                        </span>
                      </div>

                      {terminalPopover && !(connecting || probeVisible) && (
                        <div className="fd-terminal-popover">
                          <button
                            className="cc-item"
                            onClick={() => openTerminalShell("powershell")}
                          >
                            <span className="cc-item-left">
                              <Terminal size={13.5} />
                              <span>Windows PowerShell</span>
                            </span>
                          </button>
                          <button
                            className="cc-item"
                            onClick={() => openTerminalShell("wsl2")}
                          >
                            <span className="cc-item-left">
                              <Terminal size={13.5} />
                              <span>WSL2 Linux 终端</span>
                            </span>
                          </button>
                        </div>
                      )}
                    </div>
                  </section>

                  {/* Link Status & Actionable Config Cards */}
                  <section>
                    <div className="fd-section-head">
                      <div className="fd-section-title">链路状态与快捷配置</div>
                      <span style={{ fontSize: 12, color: "var(--text-3)" }}>
                        {currentDevice.codec_summary}
                      </span>
                    </div>
                    <div className="fd-quick-grid">
                      <button
                        className="fd-quick-item"
                        onClick={() => probeCurrentDeviceLatency(currentDevice)}
                      >
                        <div className="fd-quick-head">
                          <strong style={{ fontSize: 13 }}>链路与实时延迟</strong>
                          <span className="fd-quick-meta">
                            <span
                              className={`fd-quick-updated ${
                                latencyUpdatedBadge && !probingLatency ? "visible" : ""
                              }`}
                            >
                              已测速
                            </span>
                            <RefreshCw
                              size={12}
                              strokeWidth={1.8}
                              className={`fd-quick-refresh-icon ${
                                probingLatency ? "fd-spin active" : ""
                              }`}
                            />
                          </span>
                        </div>
                        <span className="fd-quick-sub">
                          {telemetry?.active &&
                          telemetry.host_name === currentDevice.name
                            ? `串流中 · ${telemetry.measured_fps.toFixed(0)} fps`
                            : quickCardRouteSummary(currentDevice)}
                        </span>
                      </button>
                      <button
                        className="fd-quick-item"
                        onClick={() => setDrawer("settings")}
                      >
                        <div className="fd-quick-head">
                          <strong style={{ fontSize: 13 }}>默认画质与防窥</strong>
                        </div>
                        <span className="fd-quick-sub">
                          {resOption === "match"
                            ? `${screenPx[0]}×${screenPx[1]}`
                            : resOption.replace("x", "×")}{" "}
                          ·{" "}
                          {preset === "smooth_low_bandwidth"
                            ? "60Hz 4:2:0"
                            : "120Hz 4:4:4"}{" "}
                          · {privacyScreen ? "防窥" : "无防窥"}
                        </span>
                      </button>
                      <button
                        className="fd-quick-item"
                        onClick={() => {
                          setDrawer("ports");
                          loadPortForwards();
                        }}
                      >
                        <div className="fd-quick-head">
                          <strong style={{ fontSize: 13 }}>开发端口隧道</strong>
                        </div>
                        <span className="fd-quick-sub">
                          {forwards.length > 0
                            ? `已活跃 ${forwards.length} 条本地转发`
                            : "Jupyter / TensorBoard / SSH 转发"}
                        </span>
                      </button>
                    </div>
                  </section>
                </>
              )}
            </div>
          ) : (
            <section className="fd-stage">
              <div className="fd-section-head">
                <div className="fd-section-title">全部设备</div>
              </div>
              <div className="fd-all-grid">
                {sortedDevices.map((dev) => (
                  <div
                    key={dev.id}
                    className={`fd-all-card ${dev.is_self ? "is-self" : ""}`}
                    onClick={() => {
                      setProbeVisible(false);
                      setDirListing(null);
                      setSelectedId(dev.id);
                      setNavSection("device");
                    }}
                  >
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "space-between",
                      }}
                    >
                      <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                        <span
                          className={`fd-status-dot ${
                            dev.online ? "online" : "offline"
                          }`}
                        />
                        <strong style={{ fontSize: 14 }}>{dev.name}</strong>
                      </div>
                      <span
                        className={`fd-link-badge ${
                          dev.is_self
                            ? "self"
                            : dev.link_mode === "relay"
                            ? "relay"
                            : ""
                        }`}
                      >
                        {dev.is_self ? "本机 · 当前设备" : linkLabel(dev)}
                      </span>
                    </div>
                    <div
                      className="fd-mono"
                      style={{ fontSize: 12, color: "var(--text-2)" }}
                    >
                      {dev.ip}:{dev.media_port}
                    </div>
                    <div style={{ fontSize: 12, color: "var(--text-3)" }}>
                      {dev.codec_summary}
                    </div>
                  </div>
                ))}
              </div>
            </section>
          )}
        </div>

        {/* Slide-Over Drawers */}
        <div
          className={`fd-drawer-mask ${drawer ? "open" : ""}`}
          onClick={() => setDrawer(null)}
        >
          <div className="fd-drawer" onClick={(e) => e.stopPropagation()}>
            {drawer === "settings" && (
              <>
                <div className="fd-drawer-header">
                  <span className="fd-drawer-title">默认串流与界面设置</span>
                  <button className="fd-btn-sm" onClick={() => setDrawer(null)}>
                    <X size={13} />
                  </button>
                </div>

                <div className="fd-setting-row">
                  <span>界面外观</span>
                  <select
                    className="fd-select"
                    value={themeMode}
                    onChange={(e) => onChangeTheme(e.target.value as ThemeMode)}
                  >
                    <option value="system">跟随系统</option>
                    <option value="light">浅色模式</option>
                    <option value="dark">深色模式</option>
                  </select>
                </div>

                <div className="fd-setting-row">
                  <span>默认分辨率</span>
                  <select
                    className="fd-select"
                    value={resOption}
                    onChange={(e) => setResOption(e.target.value)}
                  >
                    <option value="match">
                      匹配本机 ({screenPx[0]}×{screenPx[1]})
                    </option>
                    <option value="2560x1600">2560×1600</option>
                    <option value="2560x1440">2560×1440 (2K)</option>
                    <option value="3840x2160">3840×2160 (4K)</option>
                    <option value="1920x1080">1920×1080 (FHD)</option>
                  </select>
                </div>

                <div className="fd-setting-row">
                  <span>远端系统缩放 (DPI)</span>
                  <select
                    className="fd-select"
                    value={dpiOption}
                    onChange={(e) => setDpiOption(Number(e.target.value))}
                  >
                    <option value={0}>保持被控端当前</option>
                    <option value={100}>100% (原生小字体)</option>
                    <option value={125}>125%</option>
                    <option value={150}>150% (推荐 Retina 清晰)</option>
                    <option value={175}>175%</option>
                    <option value={200}>200%</option>
                  </select>
                </div>

                <div className="fd-setting-row">
                  <span>色彩与编码档</span>
                  <select
                    className="fd-select"
                    value={preset}
                    onChange={(e) => setPreset(e.target.value as QualityPreset)}
                  >
                    <option value="true_color_office">4:4:4 原生色度 (10-bit · 120Hz)</option>
                    <option value="smooth_low_bandwidth">4:2:0 标准色度 (60Hz)</option>
                  </select>
                </div>

                <div className="fd-setting-row">
                  <span>目标码率</span>
                  <select
                    className="fd-select"
                    value={bitrateOption}
                    onChange={(e) => setBitrateOption(Number(e.target.value))}
                  >
                    <option value={0}>自动（直连 160M / 中继 20M）</option>
                    <option value={200000}>200 Mbps（无损极限）</option>
                    <option value={160000}>160 Mbps（推荐 4:4:4）</option>
                    <option value={120000}>120 Mbps</option>
                    <option value={80000}>80 Mbps</option>
                    <option value={40000}>40 Mbps</option>
                    <option value={20000}>20 Mbps</option>
                  </select>
                </div>

                <div className="fd-setting-row">
                  <span>独立虚拟显示器</span>
                  <button
                    className={`fd-switch ${virtualDisplay ? "on" : ""}`}
                    onClick={() => setVirtualDisplay((v) => !v)}
                  />
                </div>

                <div className="fd-setting-row">
                  <span>远端屏幕防窥（关闭物理显示）</span>
                  <button
                    className={`fd-switch ${privacyScreen ? "on" : ""}`}
                    onClick={() => setPrivacyScreen((v) => !v)}
                  />
                </div>

                <div className="fd-setting-row">
                  <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                    <span>发现更优链路时自动切换</span>
                    <span style={{ fontSize: 11, color: "var(--text-3)" }}>
                      中继恢复直连或发现更快内网时自动热切，关闭则在顶栏弹出提示
                    </span>
                  </div>
                  <button
                    className={`fd-switch ${
                      wsConfig.auto_switch_better_route ? "on" : ""
                    }`}
                    onClick={() =>
                      toggleAutoSwitchBetterRoute(!wsConfig.auto_switch_better_route)
                    }
                  />
                </div>

                <div className="fd-setting-row">
                  <span>鼠标模式</span>
                  <select
                    className="fd-select"
                    value={mouseMode}
                    onChange={(e) => setMouseMode(e.target.value as MouseMode)}
                  >
                    <option value="free_absolute">自由绝对鼠标</option>
                    <option value="locked_relative">相对锁定 (3D 游戏)</option>
                  </select>
                </div>

                <div className="fd-setting-row">
                  <span>键位映射</span>
                  <select
                    className="fd-select"
                    value={keymapMode}
                    onChange={(e) => setKeymapMode(e.target.value as KeymapMode)}
                  >
                    <option value="office_smart">办公智能 (Cmd↔Ctrl)</option>
                    <option value="passthrough">物理键位直通</option>
                  </select>
                </div>

                <div className="fd-setting-row">
                  <div style={{ display: "flex", flexDirection: "column", gap: 2 }}>
                    <span>软件版本</span>
                    <span className="fd-mono" style={{ fontSize: 11, color: "var(--text-3)" }}>
                      FastDesk v{appVer?.version || "0.2.5"}
                    </span>
                  </div>
                  <button
                    className={updateInfo?.update_available ? "fd-btn-primary" : "fd-btn-sm"}
                    onClick={() => {
                      setDrawer("update");
                      checkAppUpdate(true);
                    }}
                  >
                    <ArrowUpCircle size={12.5} />
                    <span>
                      {updateInfo?.update_available
                        ? `升级至 v${updateInfo.latest_version}`
                        : "检查更新"}
                    </span>
                  </button>
                </div>
              </>
            )}

            {drawer === "files" && currentDevice && (
              <>
                <div className="fd-drawer-header">
                  <span className="fd-drawer-title">
                    文件快传 · {currentDevice.name}
                  </span>
                  <button className="fd-btn-sm" onClick={() => setDrawer(null)}>
                    <X size={13} />
                  </button>
                </div>

                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <button
                    className="fd-btn-sm"
                    onClick={() => loadRemoteDir("::desktop")}
                  >
                    桌面
                  </button>
                  <button
                    className="fd-btn-sm"
                    onClick={() => loadRemoteDir("::downloads")}
                  >
                    下载
                  </button>
                  <button
                    className="fd-btn-sm"
                    onClick={() => loadRemoteDir("::home")}
                  >
                    用户目录
                  </button>
                  {dirListing?.parent_dir && (
                    <button
                      className="fd-btn-sm"
                      onClick={() =>
                        loadRemoteDir(dirListing.parent_dir || "::desktop")
                      }
                    >
                      <CornerUpLeft size={12} />
                      上级
                    </button>
                  )}
                </div>

                <div
                  className="fd-mono"
                  style={{
                    fontSize: 11,
                    color: "var(--text-2)",
                    wordBreak: "break-all",
                  }}
                >
                  {dirListing?.current_dir || "正在加载远端目录..."}
                </div>

                <div
                  className={`fd-dropzone ${draggingFile ? "dragging" : ""}`}
                  onClick={() => fileInputRef.current?.click()}
                  onDragOver={(e) => {
                    e.preventDefault();
                    setDraggingFile(true);
                  }}
                  onDragLeave={() => setDraggingFile(false)}
                  onDrop={(e) => {
                    e.preventDefault();
                    setDraggingFile(false);
                    uploadBrowserFiles(e.dataTransfer.files);
                  }}
                >
                  <Upload size={16} color="var(--text-2)" />
                  <span style={{ fontSize: 12.5, fontWeight: 500 }}>
                    拖拽文件到此处或点击选择上传
                  </span>
                  <span style={{ fontSize: 11, color: "var(--text-3)" }}>
                    将保存到当前打开的远端目录
                  </span>
                  <input
                    ref={fileInputRef}
                    type="file"
                    multiple
                    style={{ display: "none" }}
                    onChange={(e) => uploadBrowserFiles(e.target.files)}
                  />
                </div>

                <div className="fd-list-col">
                  {filesLoading && (
                    <span style={{ fontSize: 12, color: "var(--text-3)" }}>
                      加载目录中...
                    </span>
                  )}
                  {!filesLoading &&
                    dirListing?.entries.map((entry) => (
                      <div key={entry.path} className="fd-file-row">
                        <div
                          className="fd-file-row-left"
                          style={{ cursor: entry.is_dir ? "pointer" : "default" }}
                          onClick={() => entry.is_dir && loadRemoteDir(entry.path)}
                        >
                          {entry.is_dir ? (
                            <Folder size={14} color="var(--accent)" />
                          ) : (
                            <FileText size={14} color="var(--text-2)" />
                          )}
                          <span className="fd-file-name" title={entry.name}>
                            {entry.name}
                          </span>
                        </div>
                        {entry.is_dir ? (
                          <button
                            className="fd-btn-sm"
                            onClick={() => loadRemoteDir(entry.path)}
                          >
                            打开
                          </button>
                        ) : (
                          <div
                            style={{
                              display: "flex",
                              alignItems: "center",
                              gap: 8,
                            }}
                          >
                            <span
                              className="fd-mono"
                              style={{ fontSize: 11, color: "var(--text-3)" }}
                            >
                              {formatBytes(entry.size)}
                            </span>
                            <button
                              className="fd-btn-sm"
                              title="下载到本机 Downloads"
                              onClick={() => handleDownloadFile(entry.path)}
                            >
                              <Download size={12} />
                            </button>
                          </div>
                        )}
                      </div>
                    ))}
                </div>
              </>
            )}

            {drawer === "clipboard" && (
              <>
                <div className="fd-drawer-header">
                  <span className="fd-drawer-title">跨机剪贴板同步记录</span>
                  <button className="fd-btn-sm" onClick={() => setDrawer(null)}>
                    <X size={13} />
                  </button>
                </div>

                <div className="fd-setting-row">
                  <span>
                    状态：{clipPaused ? "已暂停同步" : "每 450ms 自动同步图文"}
                  </span>
                  <button className="fd-btn-sm" onClick={toggleClipPaused}>
                    {clipPaused ? <Play size={12} /> : <Pause size={12} />}
                    <span>{clipPaused ? "恢复" : "暂停"}</span>
                  </button>
                </div>

                <div className="fd-list-col">
                  {clipItems.length === 0 ? (
                    <span
                      style={{
                        fontSize: 12,
                        color: "var(--text-3)",
                        padding: "10px 4px",
                      }}
                    >
                      本次会话暂无同步记录；进入桌面后，Mac 与远端复制的文字或截图会显示在这里。
                    </span>
                  ) : (
                    clipItems.map((item) => (
                      <div key={item.id} className="fd-file-row">
                        <div
                          style={{
                            display: "flex",
                            flexDirection: "column",
                            gap: 2,
                            minWidth: 0,
                            flex: 1,
                          }}
                        >
                          <div
                            style={{
                              display: "flex",
                              gap: 6,
                              fontSize: 11,
                              color: "var(--text-3)",
                            }}
                          >
                            <span>
                              {item.direction === "local->remote"
                                ? "本机 → 远端"
                                : "远端 → 本机"}
                            </span>
                            <span className="fd-mono">
                              {formatClipTime(item.timestamp)}
                            </span>
                          </div>
                          <div className="fd-file-name" title={item.preview}>
                            {item.preview}
                          </div>
                        </div>
                        <button
                          className="fd-btn-sm"
                          title="再次发送到远端剪贴板"
                          onClick={() => resendClipItem(item.sha256)}
                        >
                          <Send size={12} />
                        </button>
                      </div>
                    ))
                  )}
                </div>
              </>
            )}

            {drawer === "workspace" && (
              <>
                <div className="fd-drawer-header">
                  <span className="fd-drawer-title">工作区与设备配对</span>
                  <button className="fd-btn-sm" onClick={() => setDrawer(null)}>
                    <X size={13} />
                  </button>
                </div>

                <div className="fd-zk-note">
                  设备间优先通过局域网或点对点加密直连；设备名称与会话密钥均在本地派生，不上传明文信息。
                </div>

                <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                  <div className="fd-strength-row">
                    <span className="fd-field-label">
                      工作区密钥
                    </span>
                    {keyStrength && (
                      <span className={`fd-strength-badge ${keyStrength.level}`}>
                        {keyStrength.entropy_bits}-bit ·{" "}
                        {keyStrength.collision_safe
                          ? "高强度"
                          : keyStrength.level === "moderate"
                          ? "中等"
                          : "较弱"}
                      </span>
                    )}
                  </div>
                  <div style={{ display: "flex", gap: 6 }}>
                    <input
                      className="fd-input fd-mono"
                      type={showPassphrase ? "text" : "password"}
                      value={wsConfig.passphrase}
                      onChange={(e) =>
                        setWsConfig((c) => ({ ...c, passphrase: e.target.value }))
                      }
                      placeholder="点击右侧随机生成 125-bit 密钥"
                    />
                    <button
                      className="fd-btn-sm"
                      title="显示或隐藏密钥"
                      onClick={() => setShowPassphrase((v) => !v)}
                    >
                      {showPassphrase ? "隐藏" : "显示"}
                    </button>
                    <button
                      className="fd-btn-sm"
                      onClick={async () => {
                        const gen = await invoke<string>("generate_workspace_passphrase");
                        setWsConfig((c) => ({ ...c, passphrase: gen }));
                        setShowPassphrase(true);
                      }}
                    >
                      <KeyRound size={12} />
                      生成
                    </button>
                  </div>
                  {keyStrength?.warning && (
                    <span style={{ fontSize: 11, color: "var(--amber)" }}>
                      {keyStrength.warning}
                    </span>
                  )}
                </div>

                <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
                  <span className="fd-field-label">本机显示名称</span>
                  <input
                    className="fd-input"
                    value={wsConfig.device_name}
                    onChange={(e) =>
                      setWsConfig((c) => ({ ...c, device_name: e.target.value }))
                    }
                  />
                </div>

                {/* Dual-Role Local Host Card */}
                <div className="fd-host-card">
                  <div className="fd-setting-row">
                    <span>允许其他已配对设备连接本机</span>
                    <button
                      className={`fd-switch ${wsConfig.host_mode_enabled ? "on" : ""}`}
                      onClick={() =>
                        setWsConfig((c) => ({
                          ...c,
                          host_mode_enabled: !c.host_mode_enabled,
                        }))
                      }
                    />
                  </div>
                  {hostStatus && (
                    <div className="fd-chip-row">
                      <span
                        className={`fd-status-chip ${hostStatus.sidecar_ready ? "ok" : ""}`}
                      >
                        Sidecar {hostStatus.sidecar_ready ? "运行中" : "待启动"}
                      </span>
                      <span
                        className={`fd-status-chip ${hostStatus.media_ready ? "ok" : ""}`}
                      >
                        {hostStatus.media_ready
                          ? `${hostStatus.media_engine} 就绪 :${hostStatus.media_port}`
                          : hostStatus.os === "macos"
                          ? "需启动 Sunshine 画面端"
                          : "未检测到 Apollo 画面端"}
                      </span>
                    </div>
                  )}
                  {hostStatus && hostStatus.os === "macos" && !hostStatus.media_ready && (
                    <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                      <button
                        className="fd-btn-sm"
                        onClick={async () => {
                          await navigator.clipboard.writeText(
                            "brew tap LizardByte/homebrew && brew install sunshine"
                          );
                          showToast("已复制 macOS Sunshine 安装命令");
                        }}
                      >
                        <Copy size={11} />
                        {hostStatus.sunshine_installed
                          ? "复制 Homebrew 命令"
                          : "复制安装 Sunshine 命令"}
                      </button>
                      <button
                        className="fd-btn-sm"
                        onClick={() =>
                          invoke("open_system_permission", { kind: "screen" }).catch(() => {})
                        }
                      >
                        屏幕录制权限
                      </button>
                      <button
                        className="fd-btn-sm"
                        onClick={() =>
                          invoke("open_system_permission", { kind: "accessibility" }).catch(
                            () => {}
                          )
                        }
                      >
                        辅助功能权限
                      </button>
                    </div>
                  )}
                </div>

                <div className="fd-setting-row">
                  <span>仅使用点对点直连（禁用中继）</span>
                  <button
                    className={`fd-switch ${wsConfig.direct_only ? "on" : ""}`}
                    onClick={() =>
                      setWsConfig((c) => ({
                        ...c,
                        direct_only: !c.direct_only,
                      }))
                    }
                  />
                </div>

                <div className="fd-setting-row">
                  <span>仅允许已配对设备连入</span>
                  <button
                    className={`fd-switch ${wsConfig.strict_peer_allowlist ? "on" : ""}`}
                    onClick={() =>
                      setWsConfig((c) => ({
                        ...c,
                        strict_peer_allowlist: !c.strict_peer_allowlist,
                      }))
                    }
                  />
                </div>

                <div className="fd-setting-row">
                  <span>同局域网 mDNS 自动发现</span>
                  <button
                    className={`fd-switch ${wsConfig.enable_lan_mdns ? "on" : ""}`}
                    onClick={() =>
                      setWsConfig((c) => ({
                        ...c,
                        enable_lan_mdns: !c.enable_lan_mdns,
                      }))
                    }
                  />
                </div>

                <div className="fd-setting-row">
                  <span>兼容本机 Tailscale 节点</span>
                  <button
                    className={`fd-switch ${
                      wsConfig.enable_tailscale_fallback ? "on" : ""
                    }`}
                    onClick={() =>
                      setWsConfig((c) => ({
                        ...c,
                        enable_tailscale_fallback: !c.enable_tailscale_fallback,
                      }))
                    }
                  />
                </div>

                <details className="fd-advanced-details">
                  <summary>自建中继服务器（可选）</summary>
                  <div className="fd-advanced-body">
                    <span style={{ fontSize: 11.5, color: "var(--text-2)", lineHeight: 1.45 }}>
                      默认采用点对点直连。若网络受防火墙限制无法直连，可填入自建中继服务器地址。
                    </span>
                    <div style={{ display: "flex", gap: 6 }}>
                      <input
                        className="fd-input fd-mono"
                        value={relayImportText}
                        onChange={(e) => setRelayImportText(e.target.value)}
                        placeholder="粘贴 fastdesk://relay?data=... 导入配置"
                      />
                      <button
                        className="fd-btn-sm"
                        onClick={async () => {
                          if (!relayImportText.trim()) return;
                          try {
                            const updated = await invoke<WorkspaceConfig>("import_relay_uri", {
                              uri: relayImportText.trim(),
                            });
                            setWsConfig(updated);
                            setRelayImportText("");
                            if (updated.passphrase) {
                              await renderWorkspaceQr();
                            }
                            await refreshDevices();
                            showToast("已导入私有中继配置");
                          } catch (e) {
                            showToast(`导入失败: ${String(e)}`);
                          }
                        }}
                      >
                        导入
                      </button>
                    </div>
                    <span className="fd-field-label">Rendezvous 信令地址（可选）</span>
                    <input
                      className="fd-input fd-mono"
                      value={wsConfig.rendezvous_url}
                      onChange={(e) =>
                        setWsConfig((c) => ({ ...c, rendezvous_url: e.target.value }))
                      }
                      placeholder="留空使用点对点直连"
                    />
                    <span className="fd-field-label">Relay 中继地址（可选）</span>
                    <input
                      className="fd-input fd-mono"
                      value={wsConfig.relay_url}
                      onChange={(e) =>
                        setWsConfig((c) => ({ ...c, relay_url: e.target.value }))
                      }
                      placeholder="留空不使用中继"
                    />
                    <span className="fd-field-label">中继访问令牌（可选）</span>
                    <div style={{ display: "flex", gap: 6 }}>
                      <input
                        className="fd-input fd-mono"
                        value={wsConfig.invite_code}
                        onChange={(e) =>
                          setWsConfig((c) => ({ ...c, invite_code: e.target.value }))
                        }
                        placeholder="未启用令牌校验可留空"
                      />
                      <button
                        className="fd-btn-sm"
                        onClick={async () => {
                          try {
                            const res = await invoke<{
                              valid: boolean;
                              quota_limit_gb: number;
                              used_bytes: number;
                            }>("verify_server_invite", {
                              rendezvousUrl: wsConfig.rendezvous_url,
                              inviteCode: wsConfig.invite_code,
                            });
                            const mb = (res.used_bytes / (1024 * 1024)).toFixed(1);
                            setWsQuotaMsg(
                              res.valid
                                ? `令牌有效 · 已用中继 ${mb} MB / ${res.quota_limit_gb} GB`
                                : "令牌无效或已超出本月限额"
                            );
                          } catch (e) {
                            setWsQuotaMsg(`校验失败: ${String(e)}`);
                          }
                        }}
                      >
                        校验
                      </button>
                    </div>
                    {wsQuotaMsg && (
                      <span style={{ fontSize: 11.5, color: "var(--text-2)" }}>
                        {wsQuotaMsg}
                      </span>
                    )}
                  </div>
                </details>

                <div style={{ display: "flex", gap: 8 }}>
                  <button
                    className="fd-btn-primary"
                    style={{ flex: 1 }}
                    disabled={wsSaving}
                    onClick={() => saveWorkspace(wsConfig)}
                  >
                    {wsSaving ? "连接组网中..." : "保存并应用"}
                  </button>
                  <button
                    className="fd-btn-sm"
                    onClick={() => renderWorkspaceQr()}
                  >
                    <QrCode size={13} />
                    刷新二维码
                  </button>
                </div>

                {wsQrSvg && (
                  <div className="fd-qr-box">
                    <div
                      className="fd-qr-svg"
                      dangerouslySetInnerHTML={{ __html: wsQrSvg }}
                    />
                    <div style={{ fontSize: 11.5, color: "var(--text-2)", textAlign: "center" }}>
                      使用手机端或另一台电脑扫描二维码即可完成配对
                    </div>
                    <button
                      className="fd-btn-sm"
                      onClick={async () => {
                        await navigator.clipboard.writeText(wsQrUri);
                        showToast("已复制端到端配对链接");
                      }}
                    >
                      <Copy size={12} />
                      复制配对链接
                    </button>
                  </div>
                )}

                <div style={{ display: "flex", gap: 6, paddingTop: 4 }}>
                  <input
                    className="fd-input fd-mono"
                    value={wsImportText}
                    onChange={(e) => setWsImportText(e.target.value)}
                    placeholder="粘贴 fastdesk://join?data=... 添加设备/工作区"
                  />
                  <button
                    className="fd-btn-sm"
                    onClick={async () => {
                      if (!wsImportText.trim()) return;
                      try {
                        const imported = await invoke<WorkspaceConfig>(
                          "import_workspace_qr",
                          { uri: wsImportText.trim() }
                        );
                        setWsConfig(imported);
                        setWsImportText("");
                        await renderWorkspaceQr();
                        await refreshDevices();
                        showToast("已导入并激活工作区");
                      } catch (e) {
                        showToast(`导入失败: ${String(e)}`);
                      }
                    }}
                  >
                    导入
                  </button>
                </div>
              </>
            )}

            {drawer === "ports" && currentDevice && (
              <>
                <div className="fd-drawer-header">
                  <span className="fd-drawer-title">
                    端口映射 · {currentDevice.name}
                  </span>
                  <button className="fd-btn-sm" onClick={() => setDrawer(null)}>
                    <X size={13} />
                  </button>
                </div>

                <div
                  style={{
                    display: "grid",
                    gridTemplateColumns: "1fr 1fr auto",
                    gap: 6,
                    alignItems: "center",
                  }}
                >
                  <input
                    className="fd-input fd-mono"
                    value={pfRemotePort}
                    onChange={(e) => setPfRemotePort(e.target.value)}
                    placeholder="远端端口"
                  />
                  <input
                    className="fd-input fd-mono"
                    value={pfLocalPort}
                    onChange={(e) => setPfLocalPort(e.target.value)}
                    placeholder="本机端口"
                  />
                  <button
                    className="fd-btn-primary"
                    disabled={pfStarting}
                    onClick={() => handleStartForward()}
                  >
                    {pfStarting ? "建立中" : "映射"}
                  </button>
                </div>

                <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
                  <button
                    className="fd-btn-sm"
                    onClick={() => handleStartForward(8888, 18888)}
                  >
                    Jupyter (8888→18888)
                  </button>
                  <button
                    className="fd-btn-sm"
                    onClick={() => handleStartForward(6006, 16006)}
                  >
                    TensorBoard (6006)
                  </button>
                  <button
                    className="fd-btn-sm"
                    onClick={() => handleStartForward(27990, 27990)}
                  >
                    Apollo 面板 (27990)
                  </button>
                </div>

                <div className="fd-list-col">
                  {forwards.length === 0 ? (
                    <span
                      style={{
                        fontSize: 12,
                        color: "var(--text-3)",
                        padding: "10px 4px",
                      }}
                    >
                      暂无活跃转发，可将远端端口映射至本机 127.0.0.1。
                    </span>
                  ) : (
                    forwards.map((f) => (
                      <div key={f.id} className="fd-file-row">
                        <span className="fd-mono" style={{ fontSize: 12 }}>
                          127.0.0.1:{f.local_port} → :{f.remote_port}
                        </span>
                        <div style={{ display: "flex", gap: 6 }}>
                          <button
                            className="fd-btn-sm"
                            onClick={() =>
                              invoke("open_external_url", {
                                url: `http://127.0.0.1:${f.local_port}`,
                              })
                            }
                          >
                            <ExternalLink size={12} />
                            打开
                          </button>
                          <button
                            className="fd-btn-sm"
                            onClick={() => handleStopForward(f.local_port)}
                          >
                            <Trash2 size={12} />
                          </button>
                        </div>
                      </div>
                    ))
                  )}
                </div>
              </>
            )}

            {drawer === "update" && (
              <>
                <div className="fd-drawer-header">
                  <span className="fd-drawer-title">软件更新</span>
                  <button className="fd-btn-sm" onClick={() => setDrawer(null)}>
                    <X size={13} />
                  </button>
                </div>

                <div className="fd-update-card">
                  <div className="fd-update-brand">
                    <div className="fd-update-logo" aria-hidden="true">
                      <svg width="26" height="26" viewBox="0 0 64 64" fill="none">
                        <path
                          d="M12 18L36 10V46L12 54V18Z"
                          fill="#2563EB"
                          fillOpacity="0.92"
                        />
                        <path
                          d="M22 20L52 14V44L22 50V20Z"
                          fill="#0EA5E9"
                          fillOpacity="0.82"
                        />
                        <path
                          d="M22 20L36 17.2V46L22 50V20Z"
                          fill="#1E3A8A"
                        />
                      </svg>
                    </div>
                    <div style={{ display: "flex", flexDirection: "column", gap: 3, minWidth: 0 }}>
                      <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
                        <strong style={{ fontSize: 14 }}>FastDesk</strong>
                        <span className="fd-status-chip fd-mono">
                          v{appVer?.version || updateInfo?.current_version || "0.2.5"}
                        </span>
                        <span className={`fd-status-chip ${appVer?.is_installed_app ? "ok" : ""}`}>
                          {appVer?.is_installed_app ? "已安装应用" : "独立运行"}
                        </span>
                      </div>
                      <span
                        className="fd-mono"
                        style={{
                          fontSize: 11,
                          color: "var(--text-3)",
                          overflow: "hidden",
                          textOverflow: "ellipsis",
                          whiteSpace: "nowrap",
                        }}
                        title={appVer?.install_target || ""}
                      >
                        {appVer?.install_target || "Applications / FastDesk"}
                      </span>
                    </div>
                  </div>
                </div>

                <div className="fd-update-status-box">
                  {updateChecking && !updateInstalling ? (
                    <div className="fd-update-row">
                      <RefreshCw size={14} className="fd-spin" />
                      <span>正在连接 GitHub Releases 检查最新版本...</span>
                    </div>
                  ) : updateInfo?.update_available ? (
                    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                      <div className="fd-update-row" style={{ justifyContent: "space-between" }}>
                        <div style={{ display: "flex", alignItems: "center", gap: 7 }}>
                          <span className="fd-status-dot online" />
                          <strong style={{ fontSize: 13.5 }}>
                            发现新版本 v{updateInfo.latest_version}
                          </strong>
                        </div>
                        {updateInfo.asset_size > 0 && (
                          <span className="fd-mono" style={{ fontSize: 11.5, color: "var(--text-2)" }}>
                            {formatBytes(updateInfo.asset_size)}
                          </span>
                        )}
                      </div>

                      <div className="fd-chip-row">
                        <span className="fd-status-chip">
                          保留本地配置
                        </span>
                        {updateInfo.asset_sha256 && (
                          <span className="fd-status-chip ok">
                            SHA-256 校验
                          </span>
                        )}
                      </div>

                      {updateInfo.release_notes && (
                        <div className="fd-release-notes">
                          {updateInfo.release_notes}
                        </div>
                      )}

                      {updateInstalling && updateProgress ? (
                        <div className="fd-progress-wrap">
                          <div className="fd-progress-meta">
                            <span>{updateProgress.message}</span>
                            <span className="fd-mono">
                              {updateProgress.percent.toFixed(0)}%
                            </span>
                          </div>
                          <div className="fd-progress-track">
                            <div
                              className="fd-progress-fill"
                              style={{ width: `${Math.max(3, updateProgress.percent)}%` }}
                            />
                          </div>
                        </div>
                      ) : (
                        <button
                          className="fd-btn-primary"
                          style={{ height: 34, width: "100%" }}
                          onClick={handleInstallUpdate}
                        >
                          <Download size={13.5} />
                          <span>下载并重启更新至 v{updateInfo.latest_version}</span>
                        </button>
                      )}
                    </div>
                  ) : (
                    <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                      <div className="fd-update-row">
                        <CheckCircle2 size={15} color="#10b981" />
                        <span style={{ fontWeight: 550 }}>
                          当前已是最新版本（v{updateInfo?.latest_version || appVer?.version || "0.2.5"}）
                        </span>
                      </div>
                      <span style={{ fontSize: 12, color: "var(--text-3)", lineHeight: 1.45 }}>
                        发现新版本时顶栏将显示提示，可在此直接完成下载校验并重启更新。
                      </span>
                      {lastCheckedTime && (
                        <span className="fd-mono" style={{ fontSize: 11, color: "var(--text-3)" }}>
                          上次检查：{lastCheckedTime}
                        </span>
                      )}
                    </div>
                  )}

                  {updateError && (
                    <div className="fd-update-error">
                      {updateError}
                    </div>
                  )}
                </div>

                <div style={{ display: "flex", gap: 8 }}>
                  <button
                    className="fd-btn-sm"
                    style={{ flex: 1, justifyContent: "center", height: 30 }}
                    disabled={updateChecking || updateInstalling}
                    onClick={() => checkAppUpdate(true)}
                  >
                    <RefreshCw size={12} className={updateChecking ? "fd-spin" : ""} />
                    <span>重新检查更新</span>
                  </button>
                  <button
                    className="fd-btn-sm"
                    style={{ justifyContent: "center", height: 30 }}
                    onClick={() =>
                      invoke("open_external_url", {
                        url:
                          updateInfo?.release_url ||
                          "https://github.com/PineappleEater/FastDesk/releases",
                      })
                    }
                  >
                    <ExternalLink size={12} />
                    <span>发行说明</span>
                  </button>
                </div>
              </>
            )}
          </div>
        </div>

        {/* Fallback Pairing Modal (only if target host runs without Sidecar) */}
        {pairModal && (
          <div className="fd-modal-mask">
            <div className="fd-modal">
              <div style={{ display: "flex", justifyContent: "space-between" }}>
                <strong style={{ fontSize: 14 }}>首次配对 {pairModal.dev.name}</strong>
                <button
                  className="fd-btn-sm"
                  onClick={() => {
                    pairSeqRef.current += 1;
                    setPairModal(null);
                  }}
                >
                  取消
                </button>
              </div>
              <div style={{ fontSize: 12.5, color: "var(--text-2)" }}>
                该主机未检测到 Sidecar 自动配对服务，请在远端输入以下 4 位 PIN：
              </div>
              <div className="fd-pin-code fd-mono">{pairModal.pin}</div>
              {pairModal.webUrl && (
                <button
                  className="fd-btn-sm"
                  style={{ justifyContent: "center" }}
                  onClick={() =>
                    invoke("open_external_url", { url: pairModal.webUrl }).catch(() => {})
                  }
                >
                  <ExternalLink size={12} />
                  <span>打开远端配对页 ({pairModal.webUrl})</span>
                </button>
              )}
              <div style={{ fontSize: 11.5, color: "var(--text-3)" }}>
                {pairModal.status}
              </div>
            </div>
          </div>
        )}

        {toast && <div className="fd-toast">{toast}</div>}
      </main>
    </div>
  );
}
